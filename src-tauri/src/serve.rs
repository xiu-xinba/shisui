//! `--serve`：本机 HTTP 服务（P1a）。
//!
//! 同一进程提供 src/ 静态页与 /api/invoke；只绑 127.0.0.1，启动生成随机 token，
//! 静态页注入 token meta，API 校验 token/Host/Origin；不做 CORS。
//! 业务命令统一走 [`crate::commands::dispatch`]。

use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::stream;
use http_body_util::{BodyExt, Full, StreamBody};
use hyper::body::{Bytes, Frame, Incoming};
use hyper::header::{CACHE_CONTROL, CONNECTION, CONTENT_TYPE, EXPECT, HOST, ORIGIN};
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::net::TcpListener;
use tokio::sync::mpsc;

const MAX_BODY: usize = 2 * 1024 * 1024;
/// 早拒响应最多后台排空的请求体；超出即停止，避免早拒路径变成无上限读取。
const EARLY_REJECT_DRAIN_LIMIT: usize = 64 * 1024;
/// 早拒响应后台排空的总超时；超时后放弃并关闭连接。
const EARLY_REJECT_DRAIN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);
const TOKEN_HEADER: &str = "x-shisui-token";
/// 网页版 presence 全部断开后的重连宽限（2–5s：刷新/页内跳转不误退）。
const WEB_PRESENCE_GRACE: Duration = Duration::from_millis(2500);
/// presence 流心跳间隔；客户端崩溃/静默断开后，下一次写入失败触发连接释放。
const WEB_PRESENCE_HEARTBEAT: Duration = Duration::from_millis(500);
/// 统一响应体：普通响应是 `Full`，presence 路由是 SSE 流式 body。
type ServeBody = http_body_util::combinators::BoxBody<Bytes, Infallible>;

/// 网页模式的内嵌静态资源来源（生产为 Tauri context 内嵌的 `src/`）。
pub trait EmbeddedAssetSource: Send + Sync {
    fn get(&self, path: &str) -> Option<Vec<u8>>;
}

/// Tauri `generate_context!()` 内嵌的前端资源；不依赖安装目录旁边的 `src/`。
pub struct TauriEmbeddedAssets {
    context: Arc<tauri::Context<tauri::Wry>>,
}

impl TauriEmbeddedAssets {
    pub fn new() -> Result<Self, String> {
        let context = tauri::generate_context!();
        Ok(Self {
            context: Arc::new(context),
        })
    }
}

impl EmbeddedAssetSource for TauriEmbeddedAssets {
    fn get(&self, path: &str) -> Option<Vec<u8>> {
        let key = tauri::utils::assets::AssetKey::from(Path::new(path));
        self.context
            .assets()
            .get(&key)
            .map(|content| content.into_owned())
    }
}

/// 校验网页模式启动所必需的内嵌/静态资源。
pub fn validate_web_assets(assets: &dyn EmbeddedAssetSource) -> Result<(), String> {
    if assets.get("index.html").is_none() {
        return Err("WEB_ASSETS_MISSING_INDEX：内嵌前端资源缺少 index.html".to_string());
    }
    if assets.get("serve-presence.js").is_none() {
        return Err("WEB_ASSETS_MISSING_PRESENCE_SCRIPT：内嵌前端资源缺少 serve-presence.js".to_string());
    }
    Ok(())
}

/// 活跃网页连接状态：首次连接前不退出；归零后经过宽限期只请求退出一次。
struct PresenceState {
    active: usize,
    zero_since: Option<Instant>,
    shutdown: bool,
}

pub struct ServePresence {
    state: Mutex<PresenceState>,
    grace: Duration,
    heartbeat: Duration,
}

impl ServePresence {
    pub fn new(grace: Duration, heartbeat: Duration) -> Self {
        Self {
            state: Mutex::new(PresenceState {
                active: 0,
                zero_since: None,
                shutdown: false,
            }),
            grace,
            heartbeat,
        }
    }

    pub fn connect(self: &Arc<Self>) -> PresenceGuard {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let tracked = !state.shutdown;
        if tracked {
            state.active += 1;
            state.zero_since = None;
        }
        PresenceGuard {
            tracker: self.clone(),
            tracked,
        }
    }

    fn disconnect(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.shutdown {
            return;
        }
        state.active = state.active.saturating_sub(1);
        if state.active == 0 {
            state.zero_since = Some(Instant::now());
        }
    }

    /// 仅当至少出现过连接、当前活跃数为 0 且超过宽限期时返回一次 true。
    pub fn should_exit_at(&self, now: Instant) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.shutdown || state.active != 0 {
            return false;
        }
        let Some(since) = state.zero_since else {
            return false;
        };
        if now.saturating_duration_since(since) >= self.grace {
            state.shutdown = true;
            true
        } else {
            false
        }
    }

    pub fn heartbeat_interval(&self) -> Duration {
        self.heartbeat
    }

    #[cfg(test)]
    fn active(&self) -> usize {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).active
    }
}

/// presence 连接守卫：响应流或连接结束时 Drop，归还活跃计数。
pub struct PresenceGuard {
    tracker: Arc<ServePresence>,
    tracked: bool,
}

impl Drop for PresenceGuard {
    fn drop(&mut self) {
        if self.tracked {
            self.tracker.disconnect();
        }
    }
}

pub struct ServeConfig {
    pub web_dir: PathBuf,
    /// Some：从 Tauri 内嵌资源服务网页（--serve-web）；None：普通 --serve 读 web_dir。
    pub embedded_assets: Option<Arc<dyn EmbeddedAssetSource>>,
    /// Some：启用浏览器 presence 自动退出（仅 --serve-web）；普通 --serve 必须为 None。
    pub presence: Option<Arc<ServePresence>>,
    pub token: String,
    pub port: u16,
    /// 同时存活的连接上限；超出直接关闭，避免本机进程用空闲连接占满任务与 fd。
    pub max_connections: usize,
    /// 读取请求头的超时；hyper 只有在设置了 timer 时才启用任何超时。
    pub header_read_timeout: std::time::Duration,
}

pub fn random_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).map_err(|e| format!("生成 serve token 失败：{e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

/// 与桌面端 tauri.conf.json 同口径的 CSP；serve 走同源 HTTP，不需要 ipc:/asset:。
/// script-src 不放宽：任何注入的 HTML 都不能变成脚本执行。
const SERVE_CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self'; object-src 'none'; base-uri 'self'; frame-ancestors 'none'";

/// 与 commands::pick 一致：必须跳过 null 字段，防止 `{"pack_dir": null, "packDir": "..."}` 绕过拦截。
fn has_external_pack_dir(args: &serde_json::Value) -> bool {
    ["pack_dir", "packDir"].iter().any(|key| {
        args.get(*key)
            .filter(|v| !v.is_null())
            .is_some_and(|v| match v.as_str() {
                Some(s) => !s.trim().is_empty(),
                None => true,
            })
    })
}

fn with_security_headers(
    builder: hyper::http::response::Builder,
) -> hyper::http::response::Builder {
    builder
        .header("Content-Security-Policy", SERVE_CSP)
        .header("X-Frame-Options", "DENY")
}

fn text(status: StatusCode, msg: &str) -> Response<ServeBody> {
    with_security_headers(Response::builder())
        .status(status)
        .header(CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(CACHE_CONTROL, "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(Full::new(Bytes::from(msg.to_string())).boxed())
        .unwrap()
}

fn json_response(status: StatusCode, body: String) -> Response<ServeBody> {
    with_security_headers(Response::builder())
        .status(status)
        .header(CONTENT_TYPE, "application/json; charset=utf-8")
        .header(CACHE_CONTROL, "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(Full::new(Bytes::from(body)).boxed())
        .unwrap()
}

fn percent_decode(input: &str) -> Option<Vec<u8>> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = (bytes[i + 1] as char).to_digit(16)?;
            let lo = (bytes[i + 2] as char).to_digit(16)?;
            out.push((hi * 16 + lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(out)
}

fn mime_for(ext: &str) -> &'static str {
    match ext {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

fn allowed_ext(ext: &str) -> bool {
    matches!(ext, "html" | "css" | "js" | "png" | "ico" | "svg" | "json" | "woff2")
}

async fn static_file(cfg: &ServeConfig, path: &str) -> Response<ServeBody> {
    let raw_path = path.split(['?', '#']).next().unwrap_or("/");
    if raw_path.contains('\\') || raw_path.contains('\0') {
        return text(StatusCode::NOT_FOUND, "文件不存在");
    }
    let decoded = match percent_decode(raw_path) {
        Some(v) => v,
        None => return text(StatusCode::NOT_FOUND, "文件不存在"),
    };
    let decoded = match String::from_utf8(decoded) {
        Ok(s) => s,
        Err(_) => return text(StatusCode::NOT_FOUND, "文件不存在"),
    };
    if decoded.contains('\0') || decoded.contains('\\') {
        return text(StatusCode::NOT_FOUND, "文件不存在");
    }
    let rel = decoded.trim_start_matches('/');
    if rel.split('/').any(|seg| seg == "..") {
        return text(StatusCode::NOT_FOUND, "文件不存在");
    }
    // 目录请求（含根路径）落到 index.html。
    let rel = if rel.is_empty() || rel.ends_with('/') {
        format!("{rel}index.html")
    } else {
        rel.to_string()
    };
    let (mut body, ext) = if let Some(assets) = &cfg.embedded_assets {
        // 内嵌资源同样先做扩展名白名单与路径清理；AssetKey 只按静态资源表查找。
        let ext = Path::new(&rel)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !allowed_ext(&ext) {
            return text(StatusCode::NOT_FOUND, "文件不存在");
        }
        let Some(body) = assets.get(&rel) else {
            return text(StatusCode::NOT_FOUND, "文件不存在");
        };
        (body, ext)
    } else {
        let candidate = cfg.web_dir.join(&rel);
        let canonical = match tokio::fs::canonicalize(&candidate).await {
            Ok(p) => p,
            Err(_) => return text(StatusCode::NOT_FOUND, "文件不存在"),
        };
        if !canonical.starts_with(&cfg.web_dir) {
            return text(StatusCode::NOT_FOUND, "文件不存在");
        }
        let is_file = tokio::fs::metadata(&canonical).await.map(|m| m.is_file()).unwrap_or(false);
        if !is_file {
            return text(StatusCode::NOT_FOUND, "文件不存在");
        }
        let ext = canonical
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !allowed_ext(&ext) {
            return text(StatusCode::NOT_FOUND, "文件不存在");
        }
        let body = match tokio::fs::read(&canonical).await {
            Ok(b) => b,
            Err(_) => return text(StatusCode::NOT_FOUND, "文件不存在"),
        };
        (body, ext)
    };
    // GET /：index.html 注入 token meta（Windows 路径大小写不敏感）。
    if rel.is_empty() || rel.eq_ignore_ascii_case("index.html") {
        let mut html = String::from_utf8_lossy(&body).into_owned();
        let mut meta = format!(
            "<meta name=\"shisui-serve-token\" content=\"{}\">",
            cfg.token
        );
        if cfg.presence.is_some() {
            // 不启用 defer：bridge.js 在 body 末尾加载时会先读取并删除 token meta；
            // presence 必须在它之前同步执行并捕获 token，否则真实浏览器中永不连接、服务无法自动退出。
            meta.push_str("<meta name=\"shisui-serve-presence\" content=\"1\"><script src=\"/serve-presence.js\"></script>");
        }
        html = match html.find("</head>") {
            Some(idx) => {
                let mut out = String::with_capacity(html.len() + meta.len());
                out.push_str(&html[..idx]);
                out.push_str(&meta);
                out.push_str(&html[idx..]);
                out
            }
            None => format!("{meta}{html}"),
        };
        body = html.into_bytes();
    }
    with_security_headers(Response::builder())
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, mime_for(&ext))
        .header(CACHE_CONTROL, "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(Full::new(Bytes::from(body)).boxed())
        .unwrap()
}

fn host_ok(cfg: &ServeConfig, host: Option<&str>) -> bool {
    let Some(host) = host else { return false };
    let v4 = format!("127.0.0.1:{}", cfg.port);
    let name = format!("localhost:{}", cfg.port);
    host.eq_ignore_ascii_case(&v4) || host.eq_ignore_ascii_case(&name)
}

fn origin_ok(cfg: &ServeConfig, origin: Option<&str>) -> bool {
    let Some(origin) = origin else { return true };
    origin == format!("http://127.0.0.1:{}", cfg.port) || origin == format!("http://localhost:{}", cfg.port)
}

/// 早拒响应返回前启动有界请求体排空。
///
/// hyper 在请求体接收端被丢弃时只排空已缓冲数据，否则 `close_read()`；客户端晚到的
/// 请求体会触发 RST，.NET 把它记成 KeepAliveFailure。这里把 `Incoming` 交给后台任务，
/// 响应仍立即返回；任务在 64KiB/2s 内读完（或放弃），连接随后干净关闭。
///
/// `Expect: 100-continue` 时不能轮询请求体，否则 hyper 可能在最终 401/403 之后才发
/// 100 Continue；客户端尚未发送请求体，直接关闭即可。
fn early_reject(
    req: Request<Incoming>,
    mut response: Response<ServeBody>,
) -> Response<ServeBody> {
    let expects_continue = req
        .headers()
        .get(EXPECT)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.to_ascii_lowercase().contains("100-continue"));
    if !expects_continue {
        let incoming = req.into_body();
        tokio::spawn(async move {
            let drain = async move {
                let mut incoming = incoming;
                let mut size = 0usize;
                while let Some(frame) = incoming.frame().await {
                    let Ok(frame) = frame else { break };
                    if let Some(data) = frame.data_ref() {
                        size += data.len();
                        if size > EARLY_REJECT_DRAIN_LIMIT {
                            break;
                        }
                    }
                }
            };
            let _ = tokio::time::timeout(EARLY_REJECT_DRAIN_TIMEOUT, drain).await;
        });
    }
    response
        .headers_mut()
        .insert(CONNECTION, hyper::header::HeaderValue::from_static("close"));
    response
}

/// 严格读取至多一条且为合法 UTF-8 的请求头：
/// - 缺失：Ok(None)
/// - 恰好一条且 UTF-8 合法：Ok(Some(value))
/// - 重复多条或含非 UTF-8 字节：Err(())（绝不 fail-open 为 None）
fn single_utf8_header(
    headers: &hyper::HeaderMap,
    name: hyper::header::HeaderName,
) -> Result<Option<&str>, ()> {
    let mut iter = headers.get_all(name).iter();
    let Some(first) = iter.next() else {
        return Ok(None);
    };
    if iter.next().is_some() {
        return Err(());
    }
    first.to_str().map(Some).map_err(|_| ())
}

async fn handle(
    req: Request<Incoming>,
    cfg: Arc<ServeConfig>,
) -> Result<Response<ServeBody>, hyper::Error> {
    let Ok(host) = single_utf8_header(req.headers(), HOST) else {
        return Ok(early_reject(req, text(StatusCode::FORBIDDEN, "来源被拒绝")));
    };
    if !host_ok(&cfg, host) {
        return Ok(early_reject(req, text(StatusCode::FORBIDDEN, "来源被拒绝")));
    }
    let Ok(origin) = single_utf8_header(req.headers(), ORIGIN) else {
        return Ok(early_reject(req, text(StatusCode::FORBIDDEN, "来源被拒绝")));
    };
    if !origin_ok(&cfg, origin) {
        return Ok(early_reject(req, text(StatusCode::FORBIDDEN, "来源被拒绝")));
    }
    let path = req.uri().path().to_string();
    if req.method() == Method::OPTIONS {
        return Ok(early_reject(
            req,
            text(StatusCode::METHOD_NOT_ALLOWED, "不支持的请求方法"),
        ));
    }
    if path == "/api/advisor-stream" {
        if req.method() != Method::GET {
            return Ok(early_reject(
                req,
                text(StatusCode::METHOD_NOT_ALLOWED, "不支持的请求方法"),
            ));
        }
        let token = req
            .headers()
            .get(TOKEN_HEADER)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !constant_time_eq(token, &cfg.token) {
            return Ok(early_reject(req, text(StatusCode::UNAUTHORIZED, "未授权")));
        }
        return Ok(advisor_stream_response());
    }
    if path == "/api/serve-presence" {
        if req.method() != Method::GET {
            return Ok(early_reject(
                req,
                text(StatusCode::METHOD_NOT_ALLOWED, "不支持的请求方法"),
            ));
        }
        let token = req
            .headers()
            .get(TOKEN_HEADER)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !constant_time_eq(token, &cfg.token) {
            return Ok(early_reject(req, text(StatusCode::UNAUTHORIZED, "未授权")));
        }
        if cfg.presence.is_none() {
            return Ok(early_reject(req, text(StatusCode::NOT_FOUND, "未找到")));
        }
        return Ok(presence_response(&cfg));
    }
    if path.starts_with("/api/") {
        if req.method() != Method::POST || path != "/api/invoke" {
            return Ok(early_reject(
                req,
                text(StatusCode::METHOD_NOT_ALLOWED, "不支持的请求方法"),
            ));
        }
        let token = req
            .headers()
            .get(TOKEN_HEADER)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !constant_time_eq(token, &cfg.token) {
            return Ok(early_reject(req, text(StatusCode::UNAUTHORIZED, "未授权")));
        }
        let content_type = req
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let media_type = content_type.split(';').next().unwrap_or("").trim();
        if !media_type.eq_ignore_ascii_case("application/json") {
            return Ok(early_reject(
                req,
                text(StatusCode::UNSUPPORTED_MEDIA_TYPE, "仅接受 application/json"),
            ));
        }
        let (mut body, mut size) = (Vec::new(), 0usize);
        let mut incoming = req.into_body();
        let read_res = tokio::time::timeout(std::time::Duration::from_secs(15), async {
            while let Some(frame) = incoming.frame().await {
                let frame = frame.map_err(|_| (StatusCode::BAD_REQUEST, "读取请求体失败"))?;
                if let Some(data) = frame.data_ref() {
                    size += data.len();
                    if size > MAX_BODY {
                        return Err((StatusCode::PAYLOAD_TOO_LARGE, "请求体超过 2MB"));
                    }
                    body.extend_from_slice(data);
                }
            }
            Ok::<(), (StatusCode, &str)>(())
        })
        .await;
        match read_res {
            Ok(Ok(())) => {}
            Ok(Err((code, msg))) => return Ok(text(code, msg)),
            Err(_) => return Ok(text(StatusCode::REQUEST_TIMEOUT, "读取请求体超时")),
        }
        let text_body = match String::from_utf8(body) {
            Ok(s) => s,
            Err(_) => return Ok(text(StatusCode::BAD_REQUEST, "请求体必须是 UTF-8 JSON")),
        };
        let parsed: serde_json::Value = match serde_json::from_str(&text_body) {
            Ok(v) => v,
            Err(e) => {
                return Ok(json_response(
                    StatusCode::OK,
                    format!("{{\"ok\":false,\"error\":{}}}", serde_json::to_string(&format!("请求 JSON 无效：{e}")).unwrap()),
                ))
            }
        };
        let cmd = match parsed.get("cmd").and_then(|v| v.as_str()) {
            Some(c) if !c.is_empty() => c.to_string(),
            _ => {
                return Ok(json_response(
                    StatusCode::OK,
                    "{\"ok\":false,\"error\":\"缺少 cmd\"}".to_string(),
                ))
            }
        };
        let args = parsed.get("args").cloned().unwrap_or(serde_json::Value::Null);
        // P1a.1：serve 不操作真实计划任务；桌面端 dispatch 分支保持可用。
        // P1-01：serve 只接受带 revision 的保存；未受检的 save_holdings 会静默覆盖
        // 另一个标签页刚写入的持仓。
        let has_external_pack_dir = cmd == "import_pack_to_db" && has_external_pack_dir(&args);
        let has_privileged_advisor_mutation = if cmd == "save_advisor_config" {
            match args.get("config").cloned().and_then(|v| {
                serde_json::from_value::<crate::core::advisor_profile::AdvisorConfig>(v).ok()
            }) {
                Some(incoming) => {
                    let existing = crate::core::advisor_profile::load_advisor_config_at(
                        &crate::core::store::data_dir(),
                    )
                    .unwrap_or_default();
                    crate::core::advisor_profile::has_privileged_engine_mutation(
                        &existing, &incoming,
                    )
                }
                None => false,
            }
        } else {
            false
        };
        let result = if matches!(
            cmd.as_str(),
            "set_daily_task"
                | "save_holdings"
                | "open_folder"
                | "reveal_report"
                | "run_report_now"
                | "check_update"
                | "prepare_update"
                | "install_update"
                | "install_advisor_engine"
                | "import_advisor_engine_local"
                | "uninstall_advisor_engine"
                | "pick_advisor_engine_file"
        ) {
            Err(format!("--serve 模式暂不支持：{cmd}"))
        } else if has_external_pack_dir {
            Err("--serve 模式暂不支持：import_pack_to_db 外部目录".to_string())
        } else if has_privileged_advisor_mutation {
            Err("--serve 模式暂不支持：修改本地 CLI 路径、参数模板或外部 CLI 风险确认".to_string())
        } else {
            crate::commands::dispatch(&cmd, args).await
        };
        let payload = match result {
            Ok(data) => serde_json::json!({ "ok": true, "data": data }),
            Err(error) => serde_json::json!({ "ok": false, "error": error }),
        };
        return Ok(json_response(StatusCode::OK, payload.to_string()));
    }
    if req.method() != Method::GET {
        return Ok(early_reject(
            req,
            text(StatusCode::METHOD_NOT_ALLOWED, "不支持的请求方法"),
        ));
    }
    Ok(static_file(&cfg, &path).await)
}

/// 投顾流式 SSE 通道：经 token/Host/Origin 校验后订阅进程内投顾事件广播。
fn advisor_stream_response() -> Response<ServeBody> {
    let mut rx = crate::core::advisor_session::subscribe_stream();
    let (tx, stream_rx) = mpsc::channel::<Result<Frame<Bytes>, Infallible>>(64);
    tokio::spawn(async move {
        if tx
            .send(Ok(Frame::data(Bytes::from_static(b": connected\n\n"))))
            .await
            .is_err()
        {
            return;
        }
        loop {
            match tokio::time::timeout(Duration::from_secs(20), rx.recv()).await {
                Err(_) => {
                    if tx.send(Ok(Frame::data(Bytes::from_static(b": ping\n\n")))).await.is_err() {
                        break;
                    }
                }
                Ok(Ok(ev)) => {
                    if let Ok(json) = serde_json::to_string(&ev) {
                        let chunk = format!("event: advisor\ndata: {json}\n\n");
                        if tx.send(Ok(Frame::data(Bytes::from(chunk)))).await.is_err() {
                            break;
                        }
                    }
                }
                Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
                Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) => break,
            }
        }
    });
    let stream = stream::unfold(stream_rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    });
    with_security_headers(Response::builder())
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "text/event-stream; charset=utf-8")
        .header(CACHE_CONTROL, "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .header("X-Accel-Buffering", "no")
        .body(StreamBody::new(stream).boxed())
        .unwrap()
}

/// SSE presence 流：响应体存活即浏览器页面存活；客户端关闭后下一次心跳写失败，
/// 响应体被 drop，PresenceGuard 归还计数。仅 `--serve-web` 配置了 presence。
fn presence_response(cfg: &Arc<ServeConfig>) -> Response<ServeBody> {
    let presence = cfg.presence.as_ref().expect("presence route requires presence");
    let guard = presence.connect();
    let heartbeat = presence.heartbeat_interval();
    let (tx, rx) = mpsc::channel::<Result<Frame<Bytes>, Infallible>>(8);
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(heartbeat);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            if tx
                .send(Ok(Frame::data(Bytes::from_static(b": ping\n\n"))))
                .await
                .is_err()
            {
                break;
            }
        }
    });
    let stream = stream::unfold((rx, guard), |(mut rx, guard)| async move {
        rx.recv().await.map(|item| (item, (rx, guard)))
    });
    with_security_headers(Response::builder())
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "text/event-stream; charset=utf-8")
        .header(CACHE_CONTROL, "no-store")
        .header(CONNECTION, "keep-alive")
        .header("X-Content-Type-Options", "nosniff")
        .body(StreamBody::new(stream).boxed())
        .unwrap()
}

/// 连接计数守卫：连接结束（正常、报错或 panic）时归还名额。
struct ConnectionGuard(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}

pub async fn serve(listener: TcpListener, cfg: Arc<ServeConfig>) {
    let active = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    loop {
        // 网页模式：最后一个 presence 连接断开的宽限期结束后退出 accept 循环。
        // 普通 --serve 没有 presence，行为与之前一致（永久监听直到进程被停止）。
        let accepted = if let Some(presence) = cfg.presence.as_ref() {
            if presence.should_exit_at(Instant::now()) {
                break;
            }
            match tokio::time::timeout(Duration::from_millis(50), listener.accept()).await {
                Ok(result) => result,
                Err(_) => continue,
            }
        } else {
            listener.accept().await
        };
        let (stream, peer) = match accepted {
            Ok(v) => v,
            Err(e) => {
                eprintln!("serve accept 失败：{e}");
                continue;
            }
        };
        // 连接上限：超出直接关闭，避免本机进程靠空闲连接长期占用任务与 fd。
        if active.load(std::sync::atomic::Ordering::Relaxed) >= cfg.max_connections {
            drop(stream);
            continue;
        }
        active.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let cfg = cfg.clone();
        let active = active.clone();
        tokio::spawn(async move {
            let _guard = ConnectionGuard(active);
            // 同用户/会话校验移出 accept 循环并放进阻塞池：GetExtendedTcpTable 是
            // 全系统表转储，放在监听循环里会让单个连接卡住整个 accept 任务。
            let same_user = match stream.local_addr() {
                Ok(local) => tokio::task::spawn_blocking(move || peer_is_current_user(local, peer))
                    .await
                    .unwrap_or(false),
                Err(_) => false,
            };
            // S6-3 / P2-03：非当前用户/会话立即断开，不进入 HTTP/1.1 keep-alive 服务，
            // 防止共享主机其他用户占满 max_connections 槽位。
            if !same_user {
                drop(stream);
                return;
            }
            let header_read_timeout = cfg.header_read_timeout;
            let io = TokioIo::new(stream);
            let svc = service_fn(move |req| {
                let cfg = cfg.clone();
                async move { handle(req, cfg).await }
            });
            let mut builder = hyper::server::conn::http1::Builder::new();
            builder
                .timer(hyper_util::rt::TokioTimer::default())
                .header_read_timeout(header_read_timeout);
            if let Err(e) = builder.serve_connection(io, svc).await {
                eprintln!("[serve] connection error: {e}");
            }
        });
    }
}

/// 仅允许当前 Windows 用户/会话的进程连接；非 Windows 环境无系统级同用户/会话校验，
/// 默认拒绝（fail-closed），仅在显式设置 `SHISUI_SERVE_ALLOW_UNVERIFIED_PEER=1` 时放行。
fn peer_is_current_user(local: std::net::SocketAddr, peer: std::net::SocketAddr) -> bool {
    #[cfg(windows)]
    {
        win_peer::same_user_session(local, peer)
    }
    #[cfg(not(windows))]
    {
        let _ = (local, peer);
        unverified_peer_allowed(
            std::env::var("SHISUI_SERVE_ALLOW_UNVERIFIED_PEER")
                .ok()
                .as_deref(),
        )
    }
}

#[cfg(any(not(windows), test))]
fn unverified_peer_allowed(flag: Option<&str>) -> bool {
    flag == Some("1")
}

#[cfg(windows)]
mod win_peer {
    use std::net::{Ipv4Addr, SocketAddr};
    use windows::Win32::Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, HANDLE};
    use windows::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPTABLE_OWNER_PID, MIB_TCP_STATE_ESTAB,
        TCP_TABLE_OWNER_PID_ALL,
    };
    use windows::Win32::Networking::WinSock::AF_INET;
    use windows::Win32::Security::{
        GetLengthSid, GetTokenInformation, TokenSessionId, TokenUser, TOKEN_QUERY, TOKEN_USER,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    struct HandleGuard(HANDLE);

    impl Drop for HandleGuard {
        fn drop(&mut self) {
            // SAFETY：句柄由 OpenProcess/OpenProcessToken 返回，且仅在此处关闭一次。
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    fn process_identity(pid: u32) -> Option<(Vec<u8>, u32)> {
        // SAFETY：OpenProcess 只查询进程，不写内存；句柄由 guard 关闭。
        let process = unsafe {
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?
        };
        let _guard = HandleGuard(process);
        token_identity(process)
    }

    fn token_identity(process: HANDLE) -> Option<(Vec<u8>, u32)> {
        let mut token = HANDLE(std::ptr::null_mut());
        // SAFETY：process 是有效进程句柄；成功后 token 由 guard 关闭。
        unsafe {
            OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        }
        let _guard = HandleGuard(token);

        let mut needed = 0u32;
        // SAFETY：第一次调用只查询所需缓冲区大小。
        unsafe {
            let _ = GetTokenInformation(token, TokenUser, None, 0, &mut needed);
        }
        if needed == 0 {
            return None;
        }
        // u64 缓冲区保证 TOKEN_USER 的 8 字节对齐。
        let mut buf = vec![0u64; (needed as usize).div_ceil(8)];
        // SAFETY：缓冲区按 needed 向上取整分配；TokenUser 写回后在同一缓冲区内读取 SID。
        let user = unsafe {
            GetTokenInformation(
                token,
                TokenUser,
                Some(buf.as_mut_ptr() as *mut _),
                needed,
                &mut needed,
            )
            .ok()?;
            &*(buf.as_ptr() as *const TOKEN_USER)
        };
        let sid = user.User.Sid;
        // SAFETY：sid 指向上述仍存活的 TOKEN_USER 缓冲区。
        let sid_len = unsafe { GetLengthSid(sid) };
        if sid_len == 0 {
            return None;
        }
        // SAFETY：SID 长度由 GetLengthSid 给出，且缓冲区仍在作用域内。
        let sid_bytes = unsafe {
            std::slice::from_raw_parts(sid.0 as *const u8, sid_len as usize).to_vec()
        };

        let mut session = 0u32;
        let mut returned = 0u32;
        // SAFETY：TokenSessionId 输出固定为 u32。
        unsafe {
            GetTokenInformation(
                token,
                TokenSessionId,
                Some(&mut session as *mut _ as *mut _),
                std::mem::size_of::<u32>() as u32,
                &mut returned,
            )
            .ok()?;
        }
        Some((sid_bytes, session))
    }

    fn current_identity() -> Option<&'static (Vec<u8>, u32)> {
        static ID: std::sync::OnceLock<Option<(Vec<u8>, u32)>> = std::sync::OnceLock::new();
        ID.get_or_init(|| {
            // SAFETY：GetCurrentProcess 返回伪句柄，仅用于 OpenProcessToken。
            unsafe { token_identity(GetCurrentProcess()) }
        })
        .as_ref()
    }

    /// 在 IPv4 TCP 所有权表中定位这条连接的**客户端方向**行，返回客户端 PID。
    ///
    /// 服务端视角：local=服务地址/端口，peer=客户端地址/端口。
    /// 客户端行则是 local=peer、remote=local；不能反过来匹配，否则永远拿到服务端 PID。
    fn connection_owner_pid(local: SocketAddr, peer: SocketAddr) -> Option<u32> {
        let (std::net::IpAddr::V4(local_ip), std::net::IpAddr::V4(peer_ip)) =
            (local.ip(), peer.ip())
        else {
            return None;
        };
        let mut size = 0u32;
        // SAFETY：第一次调用只查询表大小。
        let first = unsafe {
            GetExtendedTcpTable(
                None,
                &mut size,
                false,
                AF_INET.0 as u32,
                TCP_TABLE_OWNER_PID_ALL,
                0,
            )
        };
        if first != ERROR_INSUFFICIENT_BUFFER.0 || size == 0 {
            return None;
        }
        let mut buf = vec![0u32; (size as usize).div_ceil(4)];
        // SAFETY：缓冲区按返回的字节数向上取整为 u32；成功后按 MIB_TCPTABLE_OWNER_PID 读取。
        let ret = unsafe {
            GetExtendedTcpTable(
                Some(buf.as_mut_ptr() as *mut _),
                &mut size,
                false,
                AF_INET.0 as u32,
                TCP_TABLE_OWNER_PID_ALL,
                0,
            )
        };
        if ret != 0 || (size as usize) < std::mem::size_of::<u32>() {
            return None;
        }
        let dw_num_entries = buf[0] as usize;
        if dw_num_entries == 0 {
            return None;
        }
        let table_offset = std::mem::offset_of!(MIB_TCPTABLE_OWNER_PID, table);
        let row_size = std::mem::size_of::<windows::Win32::NetworkManagement::IpHelper::MIB_TCPROW_OWNER_PID>();
        let needed = dw_num_entries
            .checked_mul(row_size)
            .and_then(|n| n.checked_add(table_offset))?;
        let byte_len = buf.len() * std::mem::size_of::<u32>();
        if needed > byte_len || (size as usize) < needed {
            return None;
        }
        // SAFETY：table_offset + dw_num_entries * size_of::<MIB_TCPROW_OWNER_PID>() <= byte_len，
        // 且 buf 为 u32 对齐，满足 MIB_TCPROW_OWNER_PID 对齐与边界要求。
        let rows_ptr = unsafe {
            (buf.as_ptr() as *const u8).add(table_offset)
                as *const windows::Win32::NetworkManagement::IpHelper::MIB_TCPROW_OWNER_PID
        };
        let rows = unsafe { std::slice::from_raw_parts(rows_ptr, dw_num_entries) };
        rows.iter()
            .find(|row| {
                // 端口/地址在该结构中以网络字节序存放；这里匹配客户端方向：
                // dwLocalPort=peer.port、dwRemotePort=local.port，
                // dwLocalAddr=peer.ip、dwRemoteAddr=local.ip。
                row.dwState == MIB_TCP_STATE_ESTAB.0 as u32
                    && u16::from_be(row.dwLocalPort as u16) == peer.port()
                    && u16::from_be(row.dwRemotePort as u16) == local.port()
                    && Ipv4Addr::from(u32::from_be(row.dwLocalAddr)) == peer_ip
                    && Ipv4Addr::from(u32::from_be(row.dwRemoteAddr)) == local_ip
            })
            .map(|row| row.dwOwningPid)
    }

    pub(super) fn same_user_session(local: SocketAddr, peer: SocketAddr) -> bool {
        if !local.ip().is_loopback() || !peer.ip().is_loopback() {
            return false;
        }
        let Some((server_sid, server_session)) = current_identity() else {
            return false;
        };
        // 连接刚建立时 TCP 表可能尚未落行，短暂重试后仍失败则 fail closed。
        let mut owner = None;
        for _ in 0..5 {
            owner = connection_owner_pid(local, peer);
            if owner.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let Some(pid) = owner else { return false };
        let Some((peer_sid, peer_session)) = process_identity(pid) else {
            return false;
        };
        // SAFETY：两个 SID 都是本进程内仍存活的字节缓冲。
        let same_sid = unsafe {
            windows::Win32::Security::EqualSid(
                windows::Win32::Security::PSID(server_sid.as_ptr() as *mut _),
                windows::Win32::Security::PSID(peer_sid.as_ptr() as *mut _),
            )
            .is_ok()
        };
        same_sid && *server_session == peer_session
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::process::Command;
        use std::time::{Duration, Instant};

        #[test]
        fn connection_owner_is_independent_client_process() {
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("bind");
            listener.set_nonblocking(true).expect("nonblocking");
            let addr = listener.local_addr().expect("addr");
            let script = format!(
                "$c = New-Object System.Net.Sockets.TcpClient; $c.Connect('127.0.0.1', {}); Start-Sleep -Milliseconds 1500; $c.Close()",
                addr.port()
            );
            let mut child = Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                .spawn()
                .expect("spawn independent client");
            assert_ne!(child.id(), std::process::id(), "必须是独立客户端进程");

            let deadline = Instant::now() + Duration::from_secs(10);
            let mut server = None;
            while Instant::now() < deadline {
                match listener.accept() {
                    Ok((stream, _)) => {
                        server = Some(stream);
                        break;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        if let Ok(Some(status)) = child.try_wait() {
                            panic!("客户端进程在连接前退出：{status}");
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(e) => panic!("accept 失败：{e}"),
                }
            }
            let server = server.unwrap_or_else(|| {
                let _ = child.kill();
                panic!("独立客户端未在 10 秒内连接");
            });
            let local = server.local_addr().expect("local");
            let peer = server.peer_addr().expect("peer");
            let mut pid = None;
            for _ in 0..20 {
                pid = connection_owner_pid(local, peer);
                if pid.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(pid, Some(child.id()), "必须返回客户端进程 PID");
            assert_ne!(pid, Some(std::process::id()), "不得返回服务端自身 PID");
            assert!(same_user_session(local, peer), "同用户/同会话客户端应放行");
            drop(server);
            let _ = child.wait();
        }

        #[test]
        fn missing_row_open_process_and_non_loopback_fail_closed() {
            let a = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("listener a");
            let b = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("listener b");
            let local = a.local_addr().expect("local");
            let peer = b.local_addr().expect("peer");
            // 两条监听 socket 没有对应 ESTABLISHED 客户端行 → 拒绝。
            assert_eq!(connection_owner_pid(local, peer), None);
            assert!(!same_user_session(local, peer));
            // OpenProcess 失败（不存在的 PID）→ 拒绝身份查询。
            assert!(process_identity(u32::MAX).is_none());
            assert!(
                !same_user_session(
                    SocketAddr::from(([192, 168, 1, 10], local.port())),
                    peer
                ),
                "非环回来源必须拒绝"
            );
        }
    }
}


struct ServeArgs {
    port: u16,
    web_dir: PathBuf,
    data_dir: Option<PathBuf>,
    open: bool,
}

#[derive(Debug)]
struct WebServeArgs {
    port: u16,
    open: bool,
}

/// `--serve-web` 是独立的本机网页版入口：默认真实用户数据目录与内嵌前端资源，
/// 不接受 --data-dir / --web-dir 绕过隔离或资源边界；默认自动打开浏览器。
fn parse_web_args(raw: &[String]) -> Result<WebServeArgs, String> {
    if !raw.iter().skip(1).any(|a| a == "--serve-web") {
        return Err("缺少 --serve-web".to_string());
    }
    let mut port = 0u16;
    let mut open = true;
    let mut i = 1;
    while i < raw.len() {
        match raw[i].as_str() {
            "--serve-web" => i += 1,
            "--open" => {
                open = true;
                i += 1;
            }
            "--no-open" => {
                open = false;
                i += 1;
            }
            "--port" => {
                let value = raw.get(i + 1).ok_or("--port 缺少参数")?;
                port = value
                    .parse::<u16>()
                    .map_err(|_| format!("--port 无效：{value}"))?;
                i += 2;
            }
            "--data-dir" => {
                return Err(
                    "--serve-web 不接受 --data-dir：固定使用真实用户数据目录 %APPDATA%\\ashare-quant"
                        .to_string(),
                )
            }
            "--web-dir" => {
                return Err("--serve-web 使用内嵌前端资源，不接受 --web-dir".to_string())
            }
            other => return Err(format!("--serve-web 未知参数：{other}")),
        }
    }
    Ok(WebServeArgs { port, open })
}

fn parse_args(raw: &[String]) -> Result<ServeArgs, String> {
    let mut port = 0u16;
    let mut web_dir = std::env::current_dir()
        .map_err(|e| format!("读取当前目录失败：{e}"))?
        .join("src");
    let mut data_dir = None;
    let mut open = false;
    let mut i = raw.iter().position(|a| a == "--serve").map(|i| i + 1).unwrap_or(raw.len());
    while i < raw.len() {
        match raw[i].as_str() {
            "--port" => {
                let value = raw.get(i + 1).ok_or("--port 缺少参数")?;
                port = value.parse::<u16>().map_err(|_| format!("--port 无效：{value}"))?;
                i += 2;
            }
            "--web-dir" => {
                let value = raw.get(i + 1).ok_or("--web-dir 缺少参数")?;
                web_dir = PathBuf::from(value);
                i += 2;
            }
            "--data-dir" => {
                let value = raw.get(i + 1).ok_or("--data-dir 缺少参数")?;
                data_dir = Some(PathBuf::from(value));
                i += 2;
            }
            "--open" => {
                open = true;
                i += 1;
            }
            other => return Err(format!("未知参数：{other}")),
        }
    }
    Ok(ServeArgs { port, web_dir, data_dir, open })
}

fn open_browser(url: &str) {
    #[cfg(windows)]
    {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| std::ffi::OsString::from(r"C:\Windows"));
        let explorer = std::path::PathBuf::from(root).join("explorer.exe");
        let _ = std::process::Command::new(explorer).arg(url).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(
        hwnd: *mut std::ffi::c_void,
        text: *const u16,
        caption: *const u16,
        utype: u32,
    ) -> i32;
}

/// 无控制台 release exe 的原生错误提示（不依赖 PowerShell/终端窗口）。
#[cfg(windows)]
pub fn show_native_error(title: &str, message: &str) {
    use std::os::windows::ffi::OsStrExt;
    let wide = |s: &str| -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    };
    let message = wide(message);
    let title = wide(title);
    // MB_OK | MB_ICONERROR：错误图标与单个确定按钮。
    const MB_OK_ICONERROR: u32 = 0x0000_0010;
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
pub fn show_native_error(title: &str, message: &str) {
    eprintln!("{title}：{message}");
}

/// 网页版启动失败：始终写 stderr；正常桌面启动显示原生 MessageBox。
/// 自动化进程可用 SHISUI_SERVE_WEB_NO_DIALOG=1 跳过模态框以免测试挂起。
pub fn report_web_error(message: &str) {
    eprintln!("--serve-web 启动失败：{message}");
    if std::env::var_os("SHISUI_SERVE_WEB_NO_DIALOG").is_none() {
        show_native_error("拾穗 · 网页版启动失败", message);
    }
}

/// P1-01：serve 必须使用隔离数据目录，禁止省略或指向真实桌面 APPDATA；
/// 并对数据目录加跨进程单实例锁，拒绝与另一个 `--serve` 实例并发写同一份数据。
fn resolve_data_dir(
    selected: Option<&Path>,
    real_app: &Path,
) -> Result<(PathBuf, crate::core::store::ServeDataDirLock), String> {
    let Some(selected) = selected else {
        return Err(
            "--serve 必须显式指定 --data-dir；拒绝使用真实 %APPDATA%\\ashare-quant（桌面端与 serve 会并发写同一份数据）"
                .to_string(),
        );
    };
    if crate::core::store::is_same_or_inside_dir(selected, real_app) {
        return Err(
            "SERVE_DATA_DIR_IS_REAL_APPDATA：--serve 不得使用真实 %APPDATA%\\ashare-quant 或其子目录；请指定隔离目录"
                .to_string(),
        );
    }
    std::fs::create_dir_all(selected)
        .map_err(|e| format!("创建 --data-dir 失败：{e}"))?;
    let dir = std::fs::canonicalize(selected)
        .map_err(|e| format!("canonicalize --data-dir 失败：{e}"))?;
    if crate::core::store::is_same_or_inside_dir(&dir, real_app) {
        return Err(
            "SERVE_DATA_DIR_IS_REAL_APPDATA：--serve 不得使用真实 %APPDATA%\\ashare-quant 或其子目录；请指定隔离目录"
                .to_string(),
        );
    }
    let lock = crate::core::store::acquire_serve_data_dir_lock(&dir)?;
    Ok((dir, lock))
}

/// `--serve-web` 固定使用真实用户数据目录，并复用与桌面版相同的单写者锁。
/// 不接受外部 data-dir：隔离目录仍只能走普通 `--serve --data-dir`。
pub fn resolve_web_data_dir(
    real_app: &Path,
) -> Result<(PathBuf, crate::core::store::ServeDataDirLock), String> {
    let dir = crate::core::store::normalize_path_for_compare(real_app);
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建真实用户数据目录失败：{e}"))?;
    let canonical = std::fs::canonicalize(&dir)
        .map_err(|e| format!("canonicalize 真实用户数据目录失败：{e}"))?;
    let lock = crate::core::store::acquire_serve_data_dir_lock(&canonical).map_err(|e| {
        if e.starts_with("SERVE_DATA_DIR_IN_USE") {
            "桌面版拾穗正在运行，请先退出后再打开网页版（若已有网页版窗口，请先关闭全部网页版页面）。"
                .to_string()
        } else {
            e
        }
    })?;
    Ok((canonical, lock))
}

/// 桌面壳启动时获取同一把数据目录锁并全程持有；被网页版占用时给出明确提示。
pub fn acquire_desktop_data_dir_lock(
    real_app: &Path,
) -> Result<(PathBuf, crate::core::store::ServeDataDirLock), String> {
    let dir = crate::core::store::normalize_path_for_compare(real_app);
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建桌面数据目录失败：{e}"))?;
    let canonical = std::fs::canonicalize(&dir)
        .map_err(|e| format!("canonicalize 桌面数据目录失败：{e}"))?;
    let lock = crate::core::store::acquire_serve_data_dir_lock(&canonical).map_err(|e| {
        if e.starts_with("SERVE_DATA_DIR_IN_USE") {
            "网页版拾穗正在运行，请先关闭浏览器中的网页版页面后再打开桌面版。".to_string()
        } else {
            e
        }
    })?;
    Ok((canonical, lock))
}

/// 命令行入口：解析参数、设置数据目录、绑定 127.0.0.1、进入服务循环。
pub fn run_from_args(raw: &[String]) -> Result<(), String> {
    let args = parse_args(raw)?;
    if !args.web_dir.exists() || !args.web_dir.is_dir() {
        return Err(format!("--web-dir 不存在或不是目录：{}", args.web_dir.display()));
    }
    let web_dir = std::fs::canonicalize(&args.web_dir)
        .map_err(|e| format!("canonicalize --web-dir 失败：{e}"))?;
    // 锁必须持有到 serve 退出；用具名绑定而不是 `_`，否则会立即释放。
    let (data_dir, _data_dir_lock) = resolve_data_dir(
        args.data_dir.as_deref(),
        &crate::core::store::default_app_data_dir(),
    )?;
    if !crate::core::store::set_data_dir_override(data_dir) {
        return Err("数据目录覆盖已被设置，不能重复指定".to_string());
    }
    let _ = crate::core::db::maybe_seed_db_at(&crate::core::store::data_dir());
    let token = random_token()?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("创建 tokio 运行时失败：{e}"))?;
    rt.block_on(async move {
        let listener = TcpListener::bind(("127.0.0.1", args.port))
            .await
            .map_err(|e| format!("绑定 127.0.0.1:{} 失败：{e}", args.port))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let cfg = Arc::new(ServeConfig {
            web_dir,
            embedded_assets: None,
            presence: None,
            token,
            port,
            max_connections: 64,
            header_read_timeout: std::time::Duration::from_secs(10),
        });
        let url = format!("http://127.0.0.1:{port}/");
        println!("SHISUI_SERVE_READY {url}");
        if args.open {
            open_browser(&url);
        }
        serve(listener, cfg).await;
        Ok::<(), String>(())
    })
}

/// 网页版模式入口：真实用户数据目录 + 同一把单写者锁 + 内嵌前端 + presence 自动退出。
pub fn run_web_from_args(raw: &[String]) -> Result<(), String> {
    let args = parse_web_args(raw)?;
    let (data_dir, _data_dir_lock) =
        resolve_web_data_dir(&crate::core::store::default_app_data_dir())?;
    let _ = data_dir; // 锁持有到 serve 退出；真实数据目录由默认解析保持一致
    let assets = TauriEmbeddedAssets::new()?;
    validate_web_assets(&assets)?;
    let assets: Arc<dyn EmbeddedAssetSource> = Arc::new(assets);
    let _ = crate::core::db::maybe_seed_db_at(&crate::core::store::data_dir());
    let token = random_token()?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("创建 tokio 运行时失败：{e}"))?;
    rt.block_on(async move {
        let listener = TcpListener::bind(("127.0.0.1", args.port))
            .await
            .map_err(|e| format!("绑定 127.0.0.1:{} 失败：{e}", args.port))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let presence = Arc::new(ServePresence::new(
            WEB_PRESENCE_GRACE,
            WEB_PRESENCE_HEARTBEAT,
        ));
        let cfg = Arc::new(ServeConfig {
            web_dir: PathBuf::new(),
            embedded_assets: Some(assets),
            presence: Some(presence),
            token,
            port,
            max_connections: 64,
            header_read_timeout: std::time::Duration::from_secs(10),
        });
        let url = format!("http://127.0.0.1:{port}/");
        println!("SHISUI_SERVE_READY {url}");
        if args.open {
            open_browser(&url);
        }
        serve(listener, cfg).await;
        Ok::<(), String>(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::sync::OnceLock;

    static TEST_DIR: OnceLock<PathBuf> = OnceLock::new();

    fn init_data_dir() {
        let dir = TEST_DIR.get_or_init(|| {
            let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("target/test-tmp")
                .join(format!("serve-p1a-{}", std::process::id()));
            std::fs::create_dir_all(&dir).expect("创建 serve 测试数据目录");
            dir
        });
        let _ = crate::core::store::set_data_dir_override(dir.clone());
    }

    #[test]
    fn serve_requires_isolated_data_dir() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("serve-isolation-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let real = root.join("real-appdata");
        let isolated = root.join("isolated");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::create_dir_all(&isolated).unwrap();

        let err = resolve_data_dir(None, &real).unwrap_err();
        assert!(err.contains("--data-dir"), "{err}");
        assert!(err.contains("真实"), "{err}");

        let err = resolve_data_dir(Some(&real), &real).unwrap_err();
        assert!(err.contains("SERVE_DATA_DIR_IS_REAL_APPDATA"), "{err}");

        let (resolved, _lock) = resolve_data_dir(Some(&isolated), &real).unwrap();
        assert_eq!(resolved, isolated.canonicalize().unwrap());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn serve_refuses_a_data_dir_locked_by_another_instance() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("serve-instance-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let real = root.join("real-appdata");
        let isolated = root.join("isolated");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::create_dir_all(&isolated).unwrap();

        let (held_tx, held_rx) = std::sync::mpsc::channel::<()>();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let holder_dir = isolated.clone();
        let holder = std::thread::spawn(move || {
            let lock = crate::core::store::acquire_serve_data_dir_lock(&holder_dir)
                .expect("持有者应加锁成功");
            held_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            drop(lock);
        });
        held_rx.recv().unwrap();

        let err = match resolve_data_dir(Some(&isolated), &real) {
            Err(err) => err,
            Ok(_) => panic!("已被另一个实例占用的数据目录必须被拒绝"),
        };
        assert!(err.starts_with("SERVE_DATA_DIR_IN_USE"), "{err}");

        release_tx.send(()).unwrap();
        holder.join().unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    fn start_server() -> (Arc<ServeConfig>, SocketAddr) {
        start_server_with(8, std::time::Duration::from_secs(5))
    }

    fn start_server_with(
        max_connections: usize,
        header_read_timeout: std::time::Duration,
    ) -> (Arc<ServeConfig>, SocketAddr) {
        init_data_dir();
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("绑定测试端口");
        listener.set_nonblocking(true).expect("nonblocking");
        let addr = listener.local_addr().expect("本地地址");
        let web_dir = std::fs::canonicalize(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("src"),
        )
        .expect("src 目录");
        let cfg = Arc::new(ServeConfig {
            web_dir,
            embedded_assets: None,
            presence: None,
            token: random_token().expect("测试 token"),
            port: addr.port(),
            max_connections,
            header_read_timeout,
        });
        let cfg2 = cfg.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(async move {
                let listener = TcpListener::from_std(listener).expect("tokio listener");
                serve(listener, cfg2).await;
            });
        });
        (cfg, addr)
    }

    fn read_until_headers(stream: &mut TcpStream) -> String {
        let mut buf = Vec::new();
        let mut byte = [0u8; 1];
        loop {
            let n = stream.read(&mut byte).expect("读取响应头");
            if n == 0 {
                break;
            }
            buf.push(byte[0]);
            if buf.ends_with(b"\r\n\r\n") {
                break;
            }
            assert!(buf.len() < 16 * 1024, "响应头过大");
        }
        String::from_utf8_lossy(&buf).into_owned()
    }

    fn read_full_response(stream: &mut TcpStream) -> String {
        let headers = read_until_headers(stream);
        let content_length = headers
            .lines()
            .find(|line| line.to_ascii_lowercase().starts_with("content-length:"))
            .and_then(|line| line.split_once(':').map(|(_, v)| v.trim()))
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(0);
        let mut body = vec![0u8; content_length];
        if content_length > 0 {
            stream.read_exact(&mut body).expect("读取响应体");
        }
        headers + &String::from_utf8_lossy(&body)
    }

    fn raw_request(
        addr: SocketAddr,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Option<&str>,
        host: Option<&str>,
    ) -> (u16, String) {
        let mut stream = TcpStream::connect(addr).expect("连接测试服务");
        let host = host.map(str::to_string).unwrap_or_else(|| format!("127.0.0.1:{}", addr.port()));
        let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
        for (k, v) in headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        if let Some(body) = body {
            req.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
        } else {
            req.push_str("\r\n");
        }
        stream.write_all(req.as_bytes()).expect("写入请求");
        stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).ok();
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).expect("读取响应");
        let text = String::from_utf8_lossy(&buf).into_owned();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
        (status, body)
    }

    fn invoke(addr: SocketAddr, cfg: &ServeConfig, cmd: &str, args: serde_json::Value) -> (u16, String) {
        let body = serde_json::json!({ "cmd": cmd, "args": args }).to_string();
        raw_request(
            addr,
            "POST",
            "/api/invoke",
            &[
                ("Content-Type", "application/json"),
                (TOKEN_HEADER, &cfg.token),
            ],
            Some(&body),
            None,
        )
    }

    #[test]
    fn api_requires_token_and_load_holdings_returns_array() {
        let (cfg, addr) = start_server();
        let body = r#"{"cmd":"load_holdings","args":{}}"#;
        let (status, _) = raw_request(
            addr,
            "POST",
            "/api/invoke",
            &[("Content-Type", "application/json")],
            Some(body),
            None,
        );
        assert_eq!(status, 401, "无 token 必须 401");

        let (status, body) = invoke(addr, &cfg, "load_holdings", serde_json::json!({}));
        assert_eq!(status, 200);
        let value: serde_json::Value = serde_json::from_str(&body).expect("JSON 响应");
        assert_eq!(value["ok"], true);
        assert!(value["data"].is_array(), "load_holdings 必须返回数组：{body}");
    }

    #[cfg(windows)]
    #[test]
    fn independent_client_process_can_invoke_with_token() {
        let (cfg, addr) = start_server();
        let body = r#"{"cmd":"load_holdings","args":{}}"#;
        let script = format!(
            "$wc = New-Object System.Net.WebClient; $wc.Headers['x-shisui-token'] = '{}'; $wc.Headers['Content-Type'] = 'application/json'; try {{ $r = $wc.UploadString('http://127.0.0.1:{}/api/invoke', 'POST', '{}') }} catch {{ exit 3 }}; if ($r -notmatch '\"ok\":true') {{ exit 4 }}",
            cfg.token,
            addr.port(),
            body
        );
        let output = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .expect("run independent API client");
        assert!(
            output.status.success(),
            "独立客户端调用失败：stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn early_reject_reads_late_body_and_closes_without_reset() {
        let (_cfg, addr) = start_server();
        let mut stream = TcpStream::connect(addr).expect("连接测试服务");
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let host = format!("127.0.0.1:{}", addr.port());

        let get = format!("GET / HTTP/1.1\r\nHost: {host}\r\nConnection: keep-alive\r\n\r\n");
        stream.write_all(get.as_bytes()).expect("写入 GET");
        let first = read_full_response(&mut stream);
        assert!(first.starts_with("HTTP/1.1 200"), "{first}");

        // 只发早拒请求头，不立刻发请求体；必须能先读到 401。
        let late_body = "x".repeat(64);
        let post = format!(
            "POST /api/invoke HTTP/1.1\r\nHost: {host}\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n",
            late_body.len()
        );
        stream.write_all(post.as_bytes()).expect("写入 POST 头");
        let rejected = read_full_response(&mut stream);
        assert!(rejected.starts_with("HTTP/1.1 401"), "{rejected}");

        // 401 已完整读出后间隔 50ms 再发请求体；服务端必须继续读完并有界关闭。
        std::thread::sleep(std::time::Duration::from_millis(50));
        stream
            .write_all(late_body.as_bytes())
            .expect("写入迟到请求体");
        let mut buf = [0u8; 16];
        match stream.read(&mut buf) {
            Ok(0) => {}
            Ok(n) => panic!("期望干净 EOF，实际读到 {n} 字节"),
            Err(e) => panic!("期望干净 EOF，实际错误：{e}"),
        }
    }

    #[test]
    fn early_reject_with_expect_continue_does_not_send_100_after_401() {
        let (_cfg, addr) = start_server();
        let mut stream = TcpStream::connect(addr).expect("连接测试服务");
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let post = format!(
            "POST /api/invoke HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Length: 16\r\nContent-Type: application/json\r\nExpect: 100-continue\r\nConnection: close\r\n\r\n",
            addr.port()
        );
        stream.write_all(post.as_bytes()).expect("写入 POST 头");
        let rejected = read_full_response(&mut stream);
        assert!(
            rejected.starts_with("HTTP/1.1 401"),
            "必须直接返回最终 401，而不是 100 Continue：{rejected}"
        );
        assert!(!rejected.contains("100 Continue"), "{rejected}");
    }

    #[test]
    fn bad_host_and_origin_are_forbidden() {
        let (cfg, addr) = start_server();
        let body = r#"{"cmd":"load_holdings","args":{}}"#;
        let (status, _) = raw_request(
            addr,
            "POST",
            "/api/invoke",
            &[
                ("Content-Type", "application/json"),
                (TOKEN_HEADER, &cfg.token),
            ],
            Some(body),
            Some("evil.example"),
        );
        assert_eq!(status, 403, "错误 Host 必须 403");

        let (status, _) = raw_request(
            addr,
            "POST",
            "/api/invoke",
            &[
                ("Content-Type", "application/json"),
                (TOKEN_HEADER, &cfg.token),
                ("Origin", "http://evil.example"),
            ],
            Some(body),
            None,
        );
        assert_eq!(status, 403, "错误 Origin 必须 403");
    }

    fn raw_response_text(addr: SocketAddr, path: &str) -> String {
        let mut stream = TcpStream::connect(addr).expect("连接测试服务");
        let host = format!("127.0.0.1:{}", addr.port());
        let req = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).expect("写入请求");
        stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).ok();
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).expect("读取响应");
        String::from_utf8_lossy(&buf).into_owned()
    }

    #[test]
    fn connections_beyond_the_cap_are_closed() {
        let (_cfg, addr) = start_server_with(1, std::time::Duration::from_secs(5));
        let _held = TcpStream::connect(addr).expect("占满唯一名额");
        std::thread::sleep(std::time::Duration::from_millis(400));

        let mut second = TcpStream::connect(addr).expect("第二条连接");
        second
            .set_read_timeout(Some(std::time::Duration::from_secs(3)))
            .ok();
        let mut buf = [0u8; 16];
        match second.read(&mut buf) {
            Ok(0) => {}
            Ok(n) => panic!("超出上限的连接不应返回数据：{n}"),
            Err(e) => panic!("超出上限的连接应被直接关闭，实际 {e}"),
        }
    }

    #[test]
    fn idle_connection_is_closed_after_the_header_timeout() {
        let (_cfg, addr) = start_server_with(8, std::time::Duration::from_millis(300));
        let mut stream = TcpStream::connect(addr).expect("连接");
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(3)))
            .ok();
        // 只发半个请求头，永不完成。
        stream
            .write_all(b"GET / HTTP/1.1
Host: 127.0.0.1
")
            .expect("写入半个请求头");
        let mut buf = [0u8; 16];
        match stream.read(&mut buf) {
            Ok(0) => {}
            Ok(n) => panic!("未完成的请求头不应返回数据：{n}"),
            Err(e) => panic!("应在请求头超时后被关闭，实际 {e}"),
        }
    }

    #[test]
    fn every_response_carries_csp_and_frame_ancestors() {
        let (_cfg, addr) = start_server();
        let head = raw_response_text(addr, "/").to_ascii_lowercase();
        assert!(
            head.contains("content-security-policy:"),
            "静态响应缺少 CSP：{head}"
        );
        assert!(head.contains("frame-ancestors 'none'"), "缺少 frame-ancestors");
        assert!(head.contains("script-src 'self'"), "script-src 不得放宽");
        assert!(head.contains("x-frame-options: deny"), "缺少 X-Frame-Options");

        for resp in [
            text(StatusCode::OK, "x"),
            json_response(StatusCode::OK, "{}".into()),
        ] {
            let csp = resp
                .headers()
                .get("content-security-policy")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            assert!(csp.contains("frame-ancestors 'none'"), "JSON/文本响应缺少 CSP：{csp}");
            assert!(csp.contains("script-src 'self'"), "script-src 不得放宽：{csp}");
            assert_eq!(
                resp.headers().get("x-frame-options").and_then(|v| v.to_str().ok()),
                Some("DENY")
            );
        }
    }

    #[test]
    fn static_index_has_token_and_traversal_is_rejected() {
        let (cfg, addr) = start_server();
        let (status, body) = raw_request(addr, "GET", "/", &[], None, None);
        assert_eq!(status, 200);
        assert!(
            body.contains(&format!(
                "<meta name=\"shisui-serve-token\" content=\"{}\">",
                cfg.token
            )),
            "index 必须注入 token meta"
        );
        let (status, _) = raw_request(addr, "GET", "/../Cargo.toml", &[], None, None);
        assert!(status == 404 || status == 403, "明文穿越必须拒绝，实际 {status}");
        let (status, _) = raw_request(addr, "GET", "/%2e%2e/Cargo.toml", &[], None, None);
        assert!(status == 404 || status == 403, "编码穿越必须拒绝，实际 {status}");
    }

    #[test]
    fn unchecked_save_holdings_is_rejected_by_serve() {
        let (cfg, addr) = start_server();
        let (status, body) = invoke(
            addr,
            &cfg,
            "save_holdings",
            serde_json::json!({ "holdings": [] }),
        );
        assert_eq!(status, 200);
        let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
        assert_eq!(value["ok"], false, "serve 不得接受不带 revision 的保存：{body}");
        assert_eq!(
            value["error"].as_str(),
            Some("--serve 模式暂不支持：save_holdings")
        );
    }

    #[test]
    fn save_and_load_use_override_data_dir() {
        let (cfg, addr) = start_server();
        let holdings = serde_json::json!([
            { "code": "510300", "name": "沪深300ETF", "cost": 4.0, "shares": 100.0 }
        ]);
        let (status, body) = invoke(addr, &cfg, "load_holdings_state", serde_json::json!({}));
        assert_eq!(status, 200);
        let state: serde_json::Value = serde_json::from_str(&body).expect("JSON");
        let revision = state["data"]["revision"].as_str().expect("revision").to_string();

        let (status, body) = invoke(
            addr,
            &cfg,
            "save_holdings_checked",
            serde_json::json!({ "holdings": holdings, "expected_revision": revision }),
        );
        assert_eq!(status, 200);
        let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
        assert_eq!(value["ok"], true, "{body}");
        let file = TEST_DIR.get().unwrap().join("holdings.json");
        assert!(file.is_file(), "必须写入 --data-dir 覆盖目录");

        let (status, body) = invoke(addr, &cfg, "load_holdings", serde_json::json!({}));
        assert_eq!(status, 200);
        let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
        assert_eq!(value["ok"], true);
        assert_eq!(value["data"].as_array().map(|a| a.len()), Some(1));
    }

    #[test]
    fn content_type_and_options_are_enforced() {
        let (cfg, addr) = start_server();
        let body = r#"{"cmd":"load_holdings","args":{}}"#;
        let (status, _) = raw_request(
            addr,
            "POST",
            "/api/invoke",
            &[(TOKEN_HEADER, &cfg.token), ("Content-Type", "text/plain")],
            Some(body),
            None,
        );
        assert_eq!(status, 415, "非 JSON Content-Type 必须 415");
        let (status, _) = raw_request(addr, "OPTIONS", "/api/invoke", &[], None, None);
        assert_eq!(status, 405, "OPTIONS 必须 405");
    }

    #[test]
    fn pack_status_is_available_through_serve() {
        let (cfg, addr) = start_server();
        let (status, body) = invoke(addr, &cfg, "get_pack_status", serde_json::json!({}));
        assert_eq!(status, 200);
        let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
        assert_eq!(value["ok"], true, "{body}");
        assert!(value["data"]["initialized"].is_boolean(), "{body}");
        assert!(value["data"]["current_valid"].is_boolean(), "{body}");
    }

    #[test]
    fn compass_readiness_and_not_run_report_are_available_through_serve() {
        let (cfg, addr) = start_server();
        let (status, body) = invoke(addr, &cfg, "get_compass_readiness", serde_json::json!({}));
        assert_eq!(status, 200);
        let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
        assert_eq!(value["ok"], true, "{body}");
        assert_eq!(value["data"]["indices"].as_array().map(Vec::len), Some(6));
        assert!(value["data"]["gaps"]
            .as_array()
            .is_some_and(|g| !g.is_empty()));
        assert_eq!(
            value["data"]["indices"][0]["rows"][0]["license_status"].as_str(),
            Some("unverified")
        );

        let (status, body) = invoke(
            addr,
            &cfg,
            "get_compass_walkforward_report",
            serde_json::json!({}),
        );
        assert_eq!(status, 200);
        let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
        assert_eq!(value["ok"], true, "{body}");
        assert_eq!(value["data"]["status"], "not_run", "{body}");
        assert_eq!(value["data"]["error_code"], "NO_WALKFORWARD", "{body}");
        assert_eq!(value["data"]["conclusion_allowed"], false, "{body}");

        let report_path = TEST_DIR
            .get()
            .expect("测试数据目录")
            .join("compass_walkforward_report.json");
        std::fs::write(
            &report_path,
            serde_json::json!({
                "rule_version": crate::core::compass::analysis::ANALYSIS_RULE_VERSION,
                "price_basis": crate::core::compass::analysis::PRICE_BASIS,
                "indices": [],
                "global_gaps": [],
                "notes": []
            })
            .to_string(),
        )
        .expect("写测试报告");
        let (status, body) = invoke(
            addr,
            &cfg,
            "get_compass_walkforward_report",
            serde_json::json!({}),
        );
        assert_eq!(status, 200);
        let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
        assert_eq!(value["ok"], true, "{body}");
        assert_eq!(value["data"]["status"], "valid", "{body}");
        assert_eq!(
            value["data"]["rule_version"],
            crate::core::compass::analysis::ANALYSIS_RULE_VERSION,
            "{body}"
        );
        let _ = std::fs::remove_file(&report_path);

        let (status, body) = invoke(
            addr,
            &cfg,
            "get_compass_assessment",
            serde_json::json!({ "index_code": "999999" }),
        );
        assert_eq!(status, 200);
        let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
        assert_eq!(value["ok"], false, "{body}");
        assert!(value["error"]
            .as_str()
            .is_some_and(|e| e.starts_with("FEATURE_UNKNOWN_INDEX")));
    }

    #[test]
    fn set_daily_task_is_rejected_by_serve() {
        let (cfg, addr) = start_server();
        let (status, body) = invoke(addr, &cfg, "set_daily_task", serde_json::json!({ "enabled": true }));
        assert_eq!(status, 200);
        let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
        assert_eq!(value["ok"], false);
        assert_eq!(
            value["error"].as_str(),
            Some("--serve 模式暂不支持：set_daily_task")
        );
    }

    #[test]
    fn non_windows_unverified_peer_defaults_closed_and_requires_exact_opt_in() {
        assert!(!unverified_peer_allowed(None));
        assert!(!unverified_peer_allowed(Some("")));
        assert!(!unverified_peer_allowed(Some("0")));
        assert!(!unverified_peer_allowed(Some("true")));
        assert!(unverified_peer_allowed(Some("1")));
    }

    #[cfg(not(windows))]
    #[test]
    fn non_windows_peer_is_current_user_defaults_closed() {
        let addr: SocketAddr = "127.0.0.1:12345".parse().unwrap();
        if std::env::var_os("SHISUI_SERVE_ALLOW_UNVERIFIED_PEER").is_none() {
            assert!(!peer_is_current_user(addr, addr));
        }
    }

    #[test]
    fn serve_rejects_external_pack_dir_in_import_pack_to_db() {
        let (cfg, addr) = start_server();
        let (status, body) = invoke(
            addr,
            &cfg,
            "import_pack_to_db",
            serde_json::json!({ "pack_dir": r"\\attacker.invalid\share\pack" }),
        );
        assert_eq!(status, 200);
        let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
        assert_eq!(value["ok"], false);
        assert!(
            value["error"].as_str().unwrap_or("").contains("import_pack_to_db"),
            "unexpected error: {value}"
        );
    }

    #[test]
    fn serve_rejects_real_appdata_subdirectory_and_trailing_slash_without_creating_it() {
        let base = std::env::temp_dir().join(format!("shisui-serve-iso-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let fake_real = base.join("ashare-quant");
        let sub = fake_real.join("sub");
        let err = resolve_data_dir(Some(&sub), &fake_real).expect_err("sub dir must be rejected");
        assert!(err.contains("SERVE_DATA_DIR_IS_REAL_APPDATA"), "{err}");
        assert!(!fake_real.exists(), "拒绝时不得提前创建真实目录");

        let trailing = PathBuf::from(format!("{}\\", fake_real.display()));
        let err2 = resolve_data_dir(Some(&trailing), &fake_real).expect_err("trailing slash must be rejected");
        assert!(err2.contains("SERVE_DATA_DIR_IS_REAL_APPDATA"), "{err2}");
        assert!(!fake_real.exists(), "拒绝时不得提前创建真实目录");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn early_reject_sets_connection_close_header() {
        let (_cfg, addr) = start_server();
        use std::io::{Read, Write};
        let mut stream = std::net::TcpStream::connect(addr).expect("connect");
        stream
            .write_all(
                format!(
                    "POST /api/invoke HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}",
                    addr.port()
                )
                .as_bytes(),
            )
            .expect("write");
        let mut resp = String::new();
        stream.read_to_string(&mut resp).expect("read");
        let lower = resp.to_ascii_lowercase();
        assert!(lower.starts_with("http/1.1 401"), "unexpected status: {resp}");
        assert!(lower.contains("\r\nconnection: close\r\n"), "missing Connection: close in {resp}");
    }

    #[test]
    fn duplicate_and_non_utf8_origin_headers_are_rejected_with_403() {
        let mut headers = hyper::HeaderMap::new();
        assert_eq!(single_utf8_header(&headers, ORIGIN), Ok(None));

        headers.append(ORIGIN, hyper::header::HeaderValue::from_static("http://127.0.0.1:8080"));
        assert_eq!(single_utf8_header(&headers, ORIGIN), Ok(Some("http://127.0.0.1:8080")));

        headers.append(ORIGIN, hyper::header::HeaderValue::from_static("http://evil.example"));
        assert_eq!(single_utf8_header(&headers, ORIGIN), Err(()), "重复 Origin 必须拒绝");

        let mut bad = hyper::HeaderMap::new();
        bad.insert(ORIGIN, hyper::header::HeaderValue::from_bytes(b"http://127.0.0.1/\xff").unwrap());
        assert_eq!(single_utf8_header(&bad, ORIGIN), Err(()), "非 UTF-8 Origin 不得 fail-open 为 None");
    }

    fn web_args(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn serve_web_args_default_to_random_port_open_and_reject_overrides() {
        let parsed = parse_web_args(&web_args(&["Shisui.exe", "--serve-web"])).unwrap();
        assert_eq!(parsed.port, 0);
        assert!(parsed.open, "网页版默认应自动打开浏览器");

        let parsed = parse_web_args(&web_args(&[
            "Shisui.exe",
            "--serve-web",
            "--port",
            "4321",
            "--no-open",
        ]))
        .unwrap();
        assert_eq!(parsed.port, 4321);
        assert!(!parsed.open);

        for bad in [
            vec!["Shisui.exe", "--serve-web", "--data-dir", "C:\\tmp\\iso"],
            vec!["Shisui.exe", "--serve-web", "--web-dir", "C:\\tmp\\src"],
            vec!["Shisui.exe", "--serve-web", "--serve"],
        ] {
            let owned: Vec<String> = bad.iter().map(|s| s.to_string()).collect();
            let err = parse_web_args(&owned).unwrap_err();
            assert!(
                err.contains("--data-dir") || err.contains("--web-dir") || err.contains("--serve"),
                "unexpected error: {err}"
            );
        }

        // 普通 --serve 的参数语义保持不变。
        let manual = parse_args(&web_args(&[
            "Shisui.exe",
            "--serve",
            "--port",
            "0",
            "--data-dir",
            "C:\\tmp\\isolated",
        ]))
        .unwrap();
        assert_eq!(manual.data_dir, Some(PathBuf::from("C:\\tmp\\isolated")));
    }

    #[test]
    fn web_and_desktop_data_dir_locks_are_mutually_exclusive() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("serve-web-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let real = root.join("real-appdata");

        let (dir, web_lock) = resolve_web_data_dir(&real).expect("网页版首次加锁应成功");
        assert_eq!(dir, real.canonicalize().unwrap());
        let err = resolve_web_data_dir(&real).expect_err("网页版已占用时必须拒绝第二个网页版");
        assert!(
            err.contains("桌面版拾穗正在运行，请先退出后再打开网页版"),
            "err={err}"
        );
        let err = acquire_desktop_data_dir_lock(&real)
            .expect_err("网页版占用时桌面版必须拒绝并发写");
        assert!(
            err.contains("网页版拾穗正在运行，请先关闭浏览器中的网页版页面后再打开桌面版"),
            "err={err}"
        );
        drop(web_lock);

        let (_dir, desktop_lock) =
            acquire_desktop_data_dir_lock(&real).expect("网页版退出后桌面版应可加锁");
        let err = resolve_web_data_dir(&real).expect_err("桌面版占用时网页版必须拒绝");
        assert!(
            err.contains("桌面版拾穗正在运行，请先退出后再打开网页版"),
            "err={err}"
        );
        drop(desktop_lock);
        let (_dir, lock_again) = resolve_web_data_dir(&real).expect("桌面版退出后网页版应可再次启动");
        drop(lock_again);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn presence_state_tracks_tabs_reconnect_grace_and_single_shutdown() {
        let grace = Duration::from_millis(200);
        let p = Arc::new(ServePresence::new(grace, Duration::from_millis(50)));
        assert!(!p.should_exit_at(Instant::now() + Duration::from_secs(60)), "从未连接页面不应退出");

        let first = p.connect();
        let second = p.connect();
        assert_eq!(p.active(), 2);
        drop(first);
        assert_eq!(p.active(), 1);
        assert!(!p.should_exit_at(Instant::now() + Duration::from_secs(5)), "仍有一个标签页时不得退出");

        drop(second);
        assert_eq!(p.active(), 0);
        let zero = Instant::now();
        assert!(!p.should_exit_at(zero + Duration::from_millis(50)), "宽限期内不应退出");
        let reconnected = p.connect();
        assert_eq!(p.active(), 1);
        assert!(!p.should_exit_at(zero + Duration::from_secs(5)), "宽限期内重连必须取消退出");

        drop(reconnected);
        let zero2 = Instant::now();
        assert!(!p.should_exit_at(zero2 + Duration::from_millis(50)));
        assert!(p.should_exit_at(zero2 + Duration::from_millis(300)), "最后连接断开且超过宽限应退出");
        assert!(!p.should_exit_at(zero2 + Duration::from_secs(10)), "退出只能触发一次");
        let late = p.connect();
        assert_eq!(p.active(), 0, "已请求退出后不再接受活跃计数");
        drop(late);
    }

    struct MapAssets {
        files: std::collections::HashMap<String, Vec<u8>>,
    }

    impl EmbeddedAssetSource for MapAssets {
        fn get(&self, path: &str) -> Option<Vec<u8>> {
            self.files.get(path).cloned()
        }
    }

    fn web_test_cfg(files: std::collections::HashMap<String, Vec<u8>>, presence: bool) -> Arc<ServeConfig> {
        Arc::new(ServeConfig {
            web_dir: PathBuf::new(),
            embedded_assets: Some(Arc::new(MapAssets { files })),
            presence: presence.then(|| Arc::new(ServePresence::new(Duration::from_millis(100), Duration::from_millis(50)))),
            token: "test-token".to_string(),
            port: 1,
            max_connections: 8,
            header_read_timeout: Duration::from_secs(5),
        })
    }

    fn asset_fixture() -> std::collections::HashMap<String, Vec<u8>> {
        let mut files = std::collections::HashMap::new();
        files.insert(
            "index.html".to_string(),
            b"<!doctype html><html><head><title>x</title></head><body>ok<script src=\"bridge.js\"></script></body></html>".to_vec(),
        );
        files.insert("serve-presence.js".to_string(), b"/* presence */".to_vec());
        files.insert("app.js".to_string(), b"window.x=1;".to_vec());
        files.insert("secret.html".to_string(), b"secret".to_vec());
        files.insert("evil.exe".to_string(), b"MZ".to_vec());
        files
    }

    #[test]
    fn embedded_assets_are_served_with_security_headers_token_and_presence_only_in_web_mode() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let cfg = web_test_cfg(asset_fixture(), true);
        let response = rt.block_on(static_file(&cfg, "/"));
        assert_eq!(response.status(), StatusCode::OK);
        assert!(response.headers().get("content-security-policy").is_some());
        let body = rt.block_on(response.into_body().collect()).unwrap().to_bytes();
        let html = String::from_utf8_lossy(&body);
        assert!(html.contains("shisui-serve-token\" content=\"test-token\""), "token meta 应注入：{html}");
        assert!(html.contains("name=\"shisui-serve-presence\""), "网页模式应注入 presence meta：{html}");
        assert!(html.contains("<script src=\"/serve-presence.js\"></script>"), "网页模式应注入同步 presence 脚本（不能 defer）：{html}");
        let presence_pos = html.find("serve-presence.js").expect("presence script position");
        let bridge_pos = html.find("bridge.js").expect("bridge script position");
        assert!(presence_pos < bridge_pos, "presence 必须先于 bridge.js 执行：{html}");
        assert!(!html.contains("http://") && !html.contains("token="), "token 不得出现在 URL 中：{html}");

        let manual = web_test_cfg(asset_fixture(), false);
        let response = rt.block_on(static_file(&manual, "/"));
        let body = rt.block_on(response.into_body().collect()).unwrap().to_bytes();
        let html = String::from_utf8_lossy(&body);
        assert!(html.contains("shisui-serve-token"), "普通 serve 仍注入 token");
        assert!(!html.contains("serve-presence" ), "普通 serve 不得启用 presence：{html}");

        let script = rt.block_on(static_file(&cfg, "/app.js"));
        assert_eq!(script.status(), StatusCode::OK);
        assert_eq!(script.headers().get(CONTENT_TYPE).unwrap(), "text/javascript; charset=utf-8");
        for bad in [
            "/../secret.html",
            "/%2e%2e/secret.html",
            "/sub/../../secret.html",
            "/evil.exe",
            "/missing.html",
            "/app.js%5c..%5csecret.html",
        ] {
            let response = rt.block_on(static_file(&cfg, bad));
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "path {bad} 必须拒绝");
        }
    }

    #[test]
    fn validate_web_assets_requires_index_and_presence_script() {
        let mut files = std::collections::HashMap::new();
        let err = validate_web_assets(&MapAssets { files: std::collections::HashMap::new() }).unwrap_err();
        assert!(err.contains("WEB_ASSETS_MISSING_INDEX"), "{err}");
        files.insert("index.html".to_string(), b"<html></html>".to_vec());
        let err = validate_web_assets(&MapAssets { files: files.clone() }).unwrap_err();
        assert!(err.contains("WEB_ASSETS_MISSING_PRESENCE_SCRIPT"), "{err}");
        files.insert("serve-presence.js".to_string(), b"/* ok */".to_vec());
        validate_web_assets(&MapAssets { files }).unwrap();
    }

    #[test]
    fn advisor_stream_requires_valid_token_and_origin() {
        use std::io::{Read as _, Write as _};
        let (cfg, addr) = start_server();
        let (status_no_tok, _) = raw_request(addr, "GET", "/api/advisor-stream", &[], None, None);
        assert_eq!(status_no_tok, 401, "无 token 必须 401");

        let (status_bad_origin, _) = raw_request(
            addr,
            "GET",
            "/api/advisor-stream",
            &[
                (TOKEN_HEADER, &cfg.token),
                ("Origin", "https://evil.example"),
            ],
            None,
            None,
        );
        assert_eq!(status_bad_origin, 403, "非法 Origin 必须 403");

        // 合法 token + 合法 Origin 返回 200 text/event-stream（只读响应头后立即断开）
        let mut stream = std::net::TcpStream::connect(addr).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let req_raw = format!(
            "GET /api/advisor-stream HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nOrigin: http://127.0.0.1:{}\r\n{}: {}\r\n\r\n",
            addr.port(),
            addr.port(),
            TOKEN_HEADER,
            cfg.token
        );
        stream.write_all(req_raw.as_bytes()).unwrap();
        let mut buf = [0u8; 1024];
        let n = stream.read(&mut buf).unwrap();
        let head = String::from_utf8_lossy(&buf[..n]);
        assert!(head.contains("200 OK"), "合法流连接应返回 200：{head}");
        assert!(
            head.to_ascii_lowercase().contains("text/event-stream"),
            "响应类型应为 text/event-stream：{head}"
        );
    }

    #[test]
    fn serve_blocks_desktop_only_advisor_install_commands() {
        let (cfg, addr) = start_server();
        for cmd in [
            "install_advisor_engine",
            "import_advisor_engine_local",
            "uninstall_advisor_engine",
            "pick_advisor_engine_file",
        ] {
            let (status, body) = invoke(addr, &cfg, cmd, serde_json::json!({}));
            assert_eq!(status, 200, "cmd={cmd}");
            let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
            assert_eq!(value["ok"], false, "serve 必须拒绝 {cmd}: {body}");
            let err = value["error"].as_str().unwrap_or("");
            assert!(
                err.contains("暂不支持"),
                "serve 拒绝 {cmd} 应返回不支持提示，而非未知命令：{body}"
            );
        }
    }

    #[test]
    fn serve_blocks_advisor_config_custom_path_and_risk_injection() {
        let (cfg, addr) = start_server();
        let (_, base_body) = invoke(addr, &cfg, "get_advisor_config", serde_json::json!({}));
        let base_val: serde_json::Value = serde_json::from_str(&base_body).expect("JSON");
        assert_eq!(base_val["ok"], true, "{base_body}");
        let mut injected = base_val["data"].clone();

        // 1) 注入 custom_path 必须被拒绝
        injected["engines"]["custom_cli"]["custom_path"] =
            serde_json::json!("C:\\Windows\\System32\\cmd.exe");
        let (_, body1) = invoke(
            addr,
            &cfg,
            "save_advisor_config",
            serde_json::json!({ "config": injected }),
        );
        let v1: serde_json::Value = serde_json::from_str(&body1).expect("JSON");
        assert_eq!(v1["ok"], false, "serve 不得允许修改 custom_path: {body1}");

        // 2) 注入 external_cli_risk_accepted = true 必须被拒绝
        let mut injected2 = base_val["data"].clone();
        injected2["engines"]["omp"]["external_cli_risk_accepted"] = serde_json::json!(true);
        let (_, body2) = invoke(
            addr,
            &cfg,
            "save_advisor_config",
            serde_json::json!({ "config": injected2 }),
        );
        let v2: serde_json::Value = serde_json::from_str(&body2).expect("JSON");
        assert_eq!(
            v2["ok"], false,
            "serve 不得允许修改 external_cli_risk_accepted: {body2}"
        );

        // 3) 合法修改投资者画像在 serve 下应放行
        let mut valid_cfg = base_val["data"].clone();
        valid_cfg["profile"]["experience"] = serde_json::json!("experienced");
        valid_cfg["profile"]["horizon"] = serde_json::json!("medium");
        let (_, body3) = invoke(
            addr,
            &cfg,
            "save_advisor_config",
            serde_json::json!({ "config": valid_cfg }),
        );
        let v3: serde_json::Value = serde_json::from_str(&body3).expect("JSON");
        assert_eq!(v3["ok"], true, "serve 应允许保存投资者画像：{body3}");
        assert_eq!(v3["data"]["profile"]["experience"], "experienced");
        assert_eq!(v3["data"]["profile"]["horizon"], "medium");
    }

    #[test]
    fn has_external_pack_dir_rejects_null_snake_case_with_camel_case_bypass() {
        assert!(has_external_pack_dir(&serde_json::json!({
            "pack_dir": null,
            "packDir": "C:\\external\\pack"
        })));
        assert!(has_external_pack_dir(&serde_json::json!({
            "pack_dir": "   ",
            "packDir": "C:\\external\\pack"
        })));
        assert!(!has_external_pack_dir(&serde_json::json!({
            "pack_dir": null,
            "packDir": null
        })));
        assert!(!has_external_pack_dir(&serde_json::json!({
            "pack_dir": "  ",
            "packDir": ""
        })));
        // 真实 HTTP 路径也必须拦截 {"pack_dir": null, "packDir": "..."}
        let (cfg, addr) = start_server();
        let (status, body) = invoke(
            addr,
            &cfg,
            "import_pack_to_db",
            serde_json::json!({ "pack_dir": null, "packDir": "C:\\external\\pack" }),
        );
        assert_eq!(status, 200);
        let val: serde_json::Value = serde_json::from_str(&body).expect("JSON");
        assert_eq!(val["ok"], false, "serve 必须拦截 null+packDir 绕过：{body}");
        assert!(val["error"].as_str().unwrap_or("").contains("暂不支持"));
    }
}
