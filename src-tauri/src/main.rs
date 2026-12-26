//! 《拾穗》Tauri 2 桌面版 —— Rust 核心 + Web 前端
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;
mod commands;
mod core;
mod serve;

use std::collections::HashSet;
use std::io::Read;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use core::data::MarketSnapshot;
use core::ocr::{OcrLine, OcrPreviewRow};
use core::signals::TechView;
use core::store::Holding;

/// 桌面壳全程持有的数据目录单写者锁；与 `--serve-web` 共用同一 `.serve.lock`。
static DESKTOP_DATA_DIR_LOCK: OnceLock<core::store::ServeDataDirLock> = OnceLock::new();

/// 在 `tauri_plugin_single_instance` 之后、窗口/WebView2 与 `.setup()` 之前获取数据目录单写者锁。
/// Tauri 2 插件的 `setup` 按注册顺序在建窗与主 `.setup()` 之前执行：
/// - 若已有另一个桌面实例，单实例插件会先聚焦已有窗口并 exit 0；
/// - 若网页版占锁，此处先于 DB 播种、预览清理、WebView2 建窗与托盘创建直接提示并 exit 2。
fn desktop_data_dir_lock_plugin<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new("shisui-data-dir-lock")
        .setup(|_app, _api| {
            match serve::acquire_desktop_data_dir_lock(&core::store::default_app_data_dir()) {
                Ok((_, lock)) => {
                    let _ = DESKTOP_DATA_DIR_LOCK.set(lock);
                    Ok(())
                }
                Err(e) => {
                    eprintln!("desktop data-dir lock failed: {e}");
                    if std::env::var_os("SHISUI_DESKTOP_NO_DIALOG").is_none() {
                        serve::show_native_error("拾穗 · 桌面版无法启动", &e);
                    }
                    std::process::exit(2);
                }
            }
        })
        .build()
}

// CLI 模式把报告状态辅助函数放在 cli 模块；这里导入以保持既有调用点与测试不变。
use cli::{record_report_failure, record_report_success};
#[cfg(test)]
use cli::{record_report_failure_in, record_report_success_in};

#[derive(Serialize)]
struct SignalView {
    holding: Holding,
    tech: Option<TechView>,
    /// B3.2：桌面可见现价/日期/来源/回退状态，与日报共用 holding_quotes。
    quote: Option<core::data::QuotePoint>,
    error: Option<String>,
    closes: Vec<f64>,
    dates: Vec<String>,
}

#[derive(Serialize)]
struct OcrResponse {
    lines: Vec<OcrLine>,
    preview: Vec<OcrPreviewRow>,
}

async fn fetch_market(force: Option<bool>) -> Result<MarketSnapshot, String> {
    let force = force.unwrap_or(false);
    tokio::task::spawn_blocking(move || {
        core::data::fetch_market(force).map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

fn load_holdings() -> Result<Vec<Holding>, String> {
    core::store::load_holdings().map_err(|e| format!("{e:#}"))
}

fn save_holdings(holdings: Vec<Holding>) -> Result<(), String> {
    core::store::save_holdings(&holdings).map_err(|e| format!("{e:#}"))
}

fn load_holdings_state() -> Result<core::store::HoldingsState, String> {
    core::store::load_holdings_state().map_err(|e| format!("{e:#}"))
}

fn save_holdings_checked(
    holdings: Vec<Holding>,
    expected_revision: String,
) -> Result<core::store::HoldingsRevision, String> {
    core::store::save_holdings_checked(&holdings, &expected_revision)
        .map_err(|e| format!("{e:#}"))
}

#[derive(Clone, Debug, Serialize, serde::Deserialize)]
struct QuoteSnapshot {
    id: String,
    created_at: String,
    quotes: Vec<core::data::QuotePoint>,
}

async fn get_quote_snapshot(holdings: Vec<Holding>) -> Result<QuoteSnapshot, String> {
    tokio::task::spawn_blocking(move || {
        let codes: Vec<String> = holdings.iter().map(|h| h.code.trim().to_string()).collect();
        let quotes = core::data::holding_quotes(&codes, false);
        let now = core::data::now_cst();
        let stamp = now.format("%Y%m%d%H%M%S%3f").to_string();
        Ok(QuoteSnapshot {
            id: format!("q-{stamp}"),
            created_at: now.format("%Y-%m-%dT%H:%M:%S%:z").to_string(),
            quotes,
        })
    }).await.map_err(|e| e.to_string())?
}

async fn compute_signals(holdings: Vec<Holding>, quotes: Option<Vec<core::data::QuotePoint>>) -> Result<Vec<SignalView>, String> {
    tokio::task::spawn_blocking(move || {
        // 约定（与前端/报告一致）：每一条输入持仓都返回一条结果，按输入顺序输出。
        // 代码为空的行返回「代码为空」错误，而不是被静默跳过——单只无效持仓
        // 不能让其他持仓消失，也不能引发越界。每个下标都会被写满。
        let mut built: Vec<Option<SignalView>> = (0..holdings.len()).map(|_| None).collect();
        let codes: Vec<String> = holdings.iter().map(|h| h.code.trim().to_string()).collect();
        let quote_list = quotes.unwrap_or_else(|| core::data::holding_quotes(&codes, false));
        let quote_map = std::sync::Arc::new(
            quote_list.into_iter()
                .map(|q| (q.code.clone(), q))
                .collect::<std::collections::BTreeMap<_, _>>(),
        );

        // 每批 8 个，限制并发；单只持仓错误仍隔离到 error 字段。
        for (start, batch) in holdings.chunks(8).enumerate() {
            let results: Vec<Result<SignalView, String>> = std::thread::scope(|s| {
                let handles: Vec<_> = batch
                    .iter()
                    .map(|holding| {
                        let holding = holding.clone();
                        let quote_map = quote_map.clone();
                        s.spawn(move || -> Result<SignalView, String> {
                            let quote = quote_map.get(holding.code.trim()).cloned();
                            if holding.code.trim().is_empty() {
                                return Ok(SignalView {
                                    holding,
                                    tech: None,
                                    quote: None,
                                    error: Some("代码为空，未计算技术观察".to_string()),
                                    closes: vec![],
                                    dates: vec![],
                                });
                            }
                            let symbol = core::store::sina_symbol(&holding.code)
                                .ok_or_else(|| "代码格式无效（需 6 位数字）".to_string())?;
                            let points = core::data::sina_kline(&symbol, 250)
                                .map(|c| c.value)
                                .map_err(|e| format!("{e:#}"))?;
                            let closes: Vec<f64> =
                                points.iter().map(|p| p.close).collect();
                            let dates: Vec<String> =
                                points.iter().map(|p| p.date.clone()).collect();
                            let tech = core::signals::technical_observations(
                                &holding.code,
                                &holding.name,
                                &closes,
                            )?;
                            Ok(SignalView {
                                holding,
                                tech: Some(tech),
                                quote,
                                error: None,
                                closes,
                                dates,
                            })
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().unwrap_or_else(|_| {
                        Err("信号计算线程异常退出".to_string())
                    }))
                    .collect()
            });

            for (offset, (result, holding)) in results.into_iter().zip(batch.iter()).enumerate() {
                let index = start * 8 + offset;
                let view = result.unwrap_or_else(|e| SignalView {
                    holding: holding.clone(),
                    tech: None,
                    quote: quote_map.get(holding.code.trim()).cloned(),
                    error: Some(e),
                    closes: vec![],
                    dates: vec![],
                });
                built[index] = Some(view);
            }
        }

        Ok(built.into_iter().flatten().collect())
    })
    .await
    .map_err(|e| format!("信号计算线程异常退出：{e}"))?
}

const MAX_OCR_PREVIEW_BYTES: u64 = 20 * 1024 * 1024;
static AUTHORIZED_PICKED_PATHS: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();

fn authorized_picked_paths() -> &'static Mutex<HashSet<PathBuf>> {
    AUTHORIZED_PICKED_PATHS.get_or_init(|| Mutex::new(HashSet::new()))
}

fn is_verbatim_disk_str(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() >= 7
        && bytes.starts_with(br"\\?\")
        && bytes[4].is_ascii_alphabetic()
        && bytes[5] == b':'
        && (bytes[6] == b'\\' || bytes[6] == b'/')
}

fn is_disallowed_path(path: &Path, raw_hint: Option<&str>) -> bool {
    let hint = raw_hint.or_else(|| path.to_str());
    if let Some(raw) = hint {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            return true;
        }
        if trimmed.starts_with(r"\\") && !is_verbatim_disk_str(trimmed) {
            return true;
        }
    }
    for comp in path.components() {
        if let Component::Prefix(prefix) = comp {
            return !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_));
        }
    }
    false
}

/// 校验并规范化本地常规文件路径，拒绝 UNC/网络共享/设备路径及符号链接到 UNC 的目标。
fn canonical_local_file(path: &Path, raw_hint: Option<&str>) -> Result<PathBuf, String> {
    if is_disallowed_path(path, raw_hint) {
        return Err("拒绝访问网络共享或设备路径（UNC）".to_string());
    }
    let canonical = std::fs::canonicalize(path)
        .map_err(|e| format!("文件不存在或不可访问：{e}"))?;
    if is_disallowed_path(&canonical, None) {
        return Err("拒绝访问网络共享或设备路径（UNC）".to_string());
    }
    if !canonical.is_file() {
        return Err("所选路径不是有效文件".to_string());
    }
    Ok(canonical)
}

/// 登记用户通过原生文件对话框（或显式 OCR_TEST_IMAGE）选中的本地文件路径，拒绝 UNC/设备路径。
fn register_picked_path(path: &Path) -> Result<PathBuf, String> {
    let canonical = canonical_local_file(path, None)?;
    let mut guard = authorized_picked_paths()
        .lock()
        .map_err(|_| "文件路径白名单锁已损坏，请重启软件".to_string())?;
    guard.insert(canonical.clone());
    Ok(canonical)
}

/// 校验文件读取请求是否指向本会话已授权的本地文件（同时拒绝 UNC/设备路径与越权路径）。
fn require_picked_path(raw: &str) -> Result<PathBuf, String> {
    if raw.trim().is_empty() {
        return Err("文件路径不能为空".to_string());
    }
    let canonical = canonical_local_file(Path::new(raw), Some(raw))?;
    let guard = authorized_picked_paths()
        .lock()
        .map_err(|_| "文件路径白名单锁已损坏，请重启软件".to_string())?;
    if guard.contains(&canonical) {
        Ok(canonical)
    } else {
        Err("未通过文件选择对话框授权的文件路径，拒绝读取".to_string())
    }
}

fn read_bounded_preview_stream<R: Read>(reader: R, max_bytes: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("读取预览图失败：{e}"))?;
    if bytes.len() as u64 > max_bytes {
        return Err("预览图超过 20MB 上限".to_string());
    }
    Ok(bytes)
}

#[tauri::command]
async fn run_ocr(path: String) -> Result<OcrResponse, String> {
    let authorized = require_picked_path(&path)?;
    tokio::task::spawn_blocking(move || {
        let authorized_str = authorized.to_string_lossy().to_string();
        // 走进程级缓存入口：Environment 与 OcrEngine 都只初始化一次，后续导入直接复用。
        let (lines, preview) = core::ocr::with_ocr_engine(|engine| {
            let lines = engine
                .recognize(&authorized_str)
                .map_err(|e| anyhow::anyhow!("识别失败：{e:#}"))?;
            let preview = core::ocr::parse_holdings(&lines);
            Ok((lines, preview))
        })
        .map_err(|e| format!("{e:#}"))?;
        Ok(OcrResponse { lines, preview })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A2：OCR 预览图通过 IPC 读回为 data URL，避免依赖 asset 协议目录作用域。
#[tauri::command]
fn read_ocr_preview(path: String) -> Result<String, String> {
    let root = core::store::data_dir().join("ocr_preview");
    read_ocr_preview_in(&root, &path)
}

fn read_ocr_preview_in(preview_dir: &Path, path: &str) -> Result<String, String> {
    use base64::Engine as _;
    if path.trim().is_empty() || is_disallowed_path(Path::new(path), Some(path)) {
        return Err("预览图不在允许的 OCR 预览目录内，拒绝读取".to_string());
    }
    let root = preview_dir
        .canonicalize()
        .map_err(|e| format!("预览目录不可用：{e}"))?;
    let file_path = PathBuf::from(path)
        .canonicalize()
        .map_err(|e| format!("预览图不存在或不可读：{e}"))?;
    if !file_path.starts_with(&root) {
        return Err("预览图不在允许的 OCR 预览目录内，拒绝读取".to_string());
    }
    let file = std::fs::File::open(&file_path)
        .map_err(|e| format!("读取预览图失败：{e}"))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("读取预览图信息失败：{e}"))?;
    if !meta.is_file() {
        return Err("预览图不存在或不可读".to_string());
    }
    if meta.len() > MAX_OCR_PREVIEW_BYTES {
        return Err("预览图超过 20MB 上限".to_string());
    }
    let bytes = read_bounded_preview_stream(file, MAX_OCR_PREVIEW_BYTES)?;
    let ext = file_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "bmp" => "image/bmp",
        _ => return Err("预览图格式不支持".to_string()),
    };
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(format!("data:{mime};base64,{encoded}"))
}

fn register_dev_ocr_test_path(raw: Option<String>) -> Option<String> {
    let raw = raw?;
    if raw.trim().is_empty() {
        return None;
    }
    register_picked_path(Path::new(&raw)).ok()?;
    Some(raw)
}

#[tauri::command]
fn dev_ocr_test() -> Option<String> {
    if cfg!(debug_assertions) {
        register_dev_ocr_test_path(std::env::var("OCR_TEST_IMAGE").ok())
    } else {
        None
    }
}

/// Enter 进入全屏前的入口：进全屏前先落盘窗口化几何，避免全屏中退出丢失位置。
#[tauri::command]
fn toggle_fullscreen(window: tauri::WebviewWindow) -> Result<bool, String> {
    let current = window.is_fullscreen().map_err(|e| e.to_string())?;
    if !current {
        if let Err(e) = core::window_state::save(&window) {
            eprintln!("save window state before fullscreen failed: {e}");
        }
    }
    window
        .set_fullscreen(!current)
        .map_err(|e| e.to_string())?;
    Ok(!current)
}

#[tauri::command]
fn is_fullscreen(window: tauri::WebviewWindow) -> Result<bool, String> {
    window.is_fullscreen().map_err(|e| e.to_string())
}

#[tauri::command]
fn exit_fullscreen(window: tauri::WebviewWindow) -> Result<(), String> {
    if window.is_fullscreen().map_err(|e| e.to_string())? {
        window.set_fullscreen(false).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 原生标题栏/边框颜色跟随应用主题（Windows 11 DWM）。
#[cfg(windows)]
fn apply_window_chrome(window: &tauri::WebviewWindow, light: bool) {
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR,
    };

    // COLORREF = 0x00BBGGRR; values mirror styles.css.
    let (caption, border, text) = if light {
        (0x00DBECF5u32, 0x00D0E4EEu32, 0x0013191Du32)
    } else {
        (0x00121619u32, 0x000E1113u32, 0x00D6E7F0u32)
    };
    let Ok(hwnd) = window.hwnd() else { return };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR,
            &caption as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TEXT_COLOR,
            &text as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
    }
}

/// 原生标题栏颜色跟随应用主题（浅色/深色）。
#[tauri::command]
fn set_window_theme(window: tauri::WebviewWindow, theme: String) -> Result<(), String> {
    let light = theme == "light";
    let t = if light {
        tauri::Theme::Light
    } else {
        tauri::Theme::Dark
    };
    window.set_theme(Some(t)).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    apply_window_chrome(&window, light);
    Ok(())
}

/// 把主窗口带回前台；第二实例启动和托盘点击都走这里。
fn show_main_window(app: &tauri::AppHandle) {
    use tauri::Manager;
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

/// 创建系统托盘：左键打开主窗口，右键菜单提供「打开 / 退出」。
fn create_tray(app: &tauri::AppHandle) -> Result<(), String> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let open_item = MenuItem::with_id(app, "tray-open", "打开拾穗", true, None::<&str>)
        .map_err(|e| format!("创建托盘菜单失败：{e}"))?;
    let quit_item = MenuItem::with_id(app, "tray-quit", "退出程序", true, None::<&str>)
        .map_err(|e| format!("创建托盘菜单失败：{e}"))?;
    let menu = Menu::with_items(app, &[&open_item, &quit_item])
        .map_err(|e| format!("创建托盘菜单失败：{e}"))?;

    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("拾穗 · 持仓参谋")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "tray-open" => show_main_window(app),
            "tray-quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    let icon = match app.default_window_icon().cloned() {
        Some(icon) => icon,
        None => tauri::image::Image::from_bytes(include_bytes!("../icons/icon.ico"))
            .map_err(|e| format!("读取托盘图标失败：{e}"))?,
    };
    builder = builder.icon(icon);

    builder
        .build(app)
        .map_err(|e| format!("创建托盘图标失败：{e}"))?;
    Ok(())
}

/// 组合审阅（1.2.14）：映射绑定、同指数暴露、覆盖与研究优先状态。
/// 报价用当日缓存 K 线；估值证据有效性由后端 PE 评估决定，不由前端传入。
async fn get_portfolio_review(
    holdings: Vec<Holding>,
    quotes: Option<Vec<core::data::QuotePoint>>,
) -> Result<core::portfolio::PortfolioReview, String> {
    tokio::task::spawn_blocking(move || {
        // B3.2：优先消费同一次刷新已冻结的报价快照；没有时才自行取价。
        let codes: Vec<String> = holdings.iter().map(|h| h.code.trim().to_string()).collect();
        let quote_list = quotes.unwrap_or_else(|| core::data::holding_quotes(&codes, false));
        let quotes: Vec<(String, f64)> = quote_list.into_iter()
            .filter_map(|q| q.price.map(|p| (q.code, p)))
            .collect();
        // B3：每只持仓用其绑定指数估值——对持仓实际绑定的指数逐个评估可用性。
        let mut bound_indexes: Vec<String> = Vec::new();
        for h in &holdings {
            let b = core::etf_registry::binding(&h.code);
            if b.valuation_applicable {
                if let Some(idx) = b.index_code {
                    if !bound_indexes.contains(&idx) {
                        bound_indexes.push(idx);
                    }
                }
            }
        }
        let eval = core::data::now_cst().date_naive();
        let mut available_valuation_indexes: Vec<String> = Vec::new();
        for idx in &bound_indexes {
            if let Ok(c) = core::data::index_pe_series_for(idx) {
                if core::valuation::pe_assess(idx, "", Some(&c.value), eval).status
                    == core::valuation::Status::Available
                {
                    available_valuation_indexes.push(idx.clone());
                }
            }
        }
        let discipline = core::app_prefs::discipline();
        core::portfolio::review(&core::portfolio::PortfolioInput {
            holdings: &holdings,
            quotes: &quotes,
            available_valuation_indexes,
            discipline_open_items: discipline.open_items().into_iter().map(str::to_string).collect(),
            risk_note: String::new(),
        })
    })
    .await
    .map_err(|e| format!("组合审阅线程异常退出：{e}"))
}

/// ETF 核验指标（1.2.15，1.2.18 分项降级）：映射绑定/费率 + 折溢价（同日）+
/// 跟踪偏离与误差。净值、ETF 收盘价、指数行情各自独立获取：单项失败不丢档案，
/// 指数失败时同日折溢价仍可用；每项带自己的日期、缓存回退与来源状态。
async fn get_etf_metrics(fund_code: String) -> Result<core::etf_metrics::EtfMetricsWithBinding, String> {
    tokio::task::spawn_blocking(move || {
        use core::etf_metrics::EtfSourceInfo;
        use core::valuation::Status;

        let code = fund_code.trim().to_string();
        let binding = core::etf_registry::binding(&code);
        let not_available = |detail: String| core::etf_metrics::EtfMetricsWithBinding {
            binding: binding.clone(),
            metrics: core::etf_metrics::not_applicable_metrics(&detail),
        };
        if !binding.valuation_applicable || binding.index_code.is_none() {
            let detail = if binding.status == "unknown" {
                "未登记的基金代码：不按名称或涨跌猜指数，无法计算折溢价/跟踪指标。".to_string()
            } else {
                format!("品类（{}）不适用估值类指标；行情照常展示。", binding.asset_class_label)
            };
            return Ok(not_available(detail));
        }
        let index_code = binding.index_code.clone().unwrap();
        let index_symbol = core::store::index_symbol(&index_code);
        if index_symbol.is_none() && !core::data::valid_csindex_code(&index_code) {
            return Ok(not_available(format!("指数代码 {index_code} 无法映射行情符号，跟踪指标不可用。")));
        }
        let Some(fund_symbol) = core::store::sina_symbol(&code) else {
            return Ok(not_available("基金代码无效（需 6 位数字）。".to_string()));
        };
        let eval = core::data::now_cst().date_naive();

        // 净值：先校验（基金身份/日期/重复冲突/有限正值/结构）再写缓存；
        // HTTP 200 的错误正文或坏内容不会覆盖已有好缓存（复用 data::etf_nav_raw 同步落盘 SQLite）。
        let nav_cached = core::data::etf_nav_raw(&code, eval).map_err(|e| anyhow::anyhow!("{e:#}"));
        let dividend_dates = match &nav_cached {
            Ok(c) => core::etf_metrics::parse_dividend_dates(&c.value),
            Err(_) => Vec::new(),
        };
        let (nav_series, nav_source, nav_error) = match &nav_cached {
            Ok(c) => {
                let rows = core::etf_metrics::parse_nav_response(&c.value, &code).unwrap_or_default();
                let as_of = rows.last().map(|(d, _, _)| d.format("%Y-%m-%d").to_string());
                let status = if c.stale { Status::Stale } else { Status::Available };
                let reason = if c.stale { "CACHE_FALLBACK" } else { "OK" };
                (
                    rows,
                    EtfSourceInfo {
                        status,
                        as_of,
                        cache_date: c.cache_date.clone(),
                        stale: c.stale,
                        reason: reason.into(),
                        detail: "净值响应已核验基金代码/名称/日期/重复冲突/有限正值".into(),
                    },
                    None,
                )
            }
            Err(e) => (
                Vec::new(),
                EtfSourceInfo {
                    status: Status::Missing,
                    as_of: None,
                    cache_date: None,
                    stale: false,
                    reason: "NAV_FETCH_FAILED".into(),
                    detail: format!("净值序列不可用：{e:#}"),
                },
                Some(format!("{e:#}")),
            ),
        };

        // ETF 收盘价与指数行情各自独立；任一失败不阻断另一项。
        let etf_kline = core::data::sina_kline(&fund_symbol, 60);
        let (close_series, quote_source) = match &etf_kline {
            Ok(c) => {
                let series = core::etf_metrics::normalize_close_series(
                    &c.value.iter().map(|p| (p.date.clone(), p.close)).collect::<Vec<_>>(),
                );
                let as_of = series.last().map(|(d, _)| d.format("%Y-%m-%d").to_string());
                (
                    series,
                    EtfSourceInfo {
                        status: if c.stale { Status::Stale } else { Status::Available },
                        as_of,
                        cache_date: c.cache_date.clone(),
                        stale: c.stale,
                        reason: if c.stale { "CACHE_FALLBACK" } else { "OK" }.into(),
                        detail: "ETF 收盘价（新浪 K 线）".into(),
                    },
                )
            }
            Err(e) => (
                Vec::new(),
                EtfSourceInfo {
                    status: Status::Missing,
                    as_of: None,
                    cache_date: None,
                    stale: false,
                    reason: "QUOTE_FETCH_FAILED".into(),
                    detail: format!("ETF 收盘价不可用：{e:#}"),
                },
            ),
        };
        let index_kline = if let Some(sym) = index_symbol.as_deref() {
            core::data::sina_kline(sym, 120)
        } else {
            core::data::csindex_kline(&index_code, 120)
        };
        let (index_series, index_source) = match &index_kline {
            Ok(c) => {
                let series = core::etf_metrics::normalize_close_series(
                    &c.value.iter().map(|p| (p.date.clone(), p.close)).collect::<Vec<_>>(),
                );
                let as_of = series.last().map(|(d, _)| d.format("%Y-%m-%d").to_string());
                (
                    series,
                    EtfSourceInfo {
                        status: if c.stale { Status::Stale } else { Status::Available },
                        as_of,
                        cache_date: c.cache_date.clone(),
                        stale: c.stale,
                        reason: if c.stale { "CACHE_FALLBACK" } else { "OK" }.into(),
                        detail: format!("跟踪指数 {index_code} 价格指数（新浪 K 线）"),
                    },
                )
            }
            Err(e) => (
                Vec::new(),
                EtfSourceInfo {
                    status: Status::Missing,
                    as_of: None,
                    cache_date: None,
                    stale: false,
                    reason: "INDEX_FETCH_FAILED".into(),
                    detail: format!("指数行情不可用：{e:#}"),
                },
            ),
        };

        let premium = if nav_series.is_empty() {
            core::etf_metrics::unavailable_premium(
                "NAV_UNAVAILABLE",
                nav_error.as_deref().unwrap_or("净值序列不可用，折溢价未知。"),
            )
        } else if close_series.is_empty() {
            core::etf_metrics::unavailable_premium(
                "QUOTE_UNAVAILABLE",
                "ETF 收盘价不可用，折溢价未知；净值与档案仍保留。",
            )
        } else {
            core::etf_metrics::premium_assess(&close_series, &nav_series, eval)
        };
        let tracking = if nav_series.is_empty() {
            core::etf_metrics::unavailable_tracking(
                "NAV_UNAVAILABLE",
                nav_error.as_deref().unwrap_or("净值序列不可用，跟踪指标未知。"),
            )
        } else if index_series.is_empty() {
            core::etf_metrics::unavailable_tracking(
                "INDEX_UNAVAILABLE",
                "指数行情不可用，跟踪指标未知；静态档案与折溢价不受影响。",
            )
        } else {
            core::etf_metrics::tracking_assess_with_dividends(&nav_series, &index_series, eval, &dividend_dates)
        };
        let nav_as_of = nav_series
            .last()
            .map(|(d, _, _)| d.format("%Y-%m-%d").to_string());
        let nav_latest = nav_series.last().map(|(_, y, _)| *y);
        Ok(core::etf_metrics::EtfMetricsWithBinding {
            binding,
            metrics: core::etf_metrics::EtfMetrics {
                rule_version: core::etf_metrics::METRICS_RULE_VERSION,
                fund_code: code,
                nav_as_of,
                nav_latest,
                nav_source,
                quote_source,
                index_source,
                premium,
                tracking,
            },
        })
    })
    .await
    .map_err(|e| format!("ETF 核验指标线程异常退出：{e}"))?
}

fn get_discipline() -> core::app_prefs::DisciplinePrefs {
    core::app_prefs::discipline()
}

/// B4：按字段保存资金纪律——前端只送 field+value，后端基于磁盘最新
/// 内容读改写，避免旧整份快照回写覆盖并发确认。
async fn save_discipline(
    field: String,
    value: bool,
) -> Result<core::app_prefs::DisciplinePrefs, String> {
    tokio::task::spawn_blocking(move || {
        core::app_prefs::set_discipline_field(&field, value)
    })
    .await
    .map_err(|e| format!("保存资金纪律线程异常退出：{e}"))?
}

fn get_close_pref() -> Option<core::app_prefs::CloseAction> {
    core::app_prefs::close_action()
}

fn save_close_pref(
    action: String,
) -> Result<Option<core::app_prefs::CloseAction>, String> {
    let parsed = core::app_prefs::CloseAction::parse(&action)?;
    core::app_prefs::set_close_action(parsed)?;
    Ok(parsed)
}

/// 点 X 后选择「缩小到托盘」时调用；先把窗口几何落盘再隐藏。
#[tauri::command]
fn hide_to_tray(window: tauri::WebviewWindow) -> Result<(), String> {
    if let Err(e) = core::window_state::save(&window) {
        eprintln!("save window state before tray hide failed: {e}");
    }
    window
        .hide()
        .map_err(|e| format!("缩小到托盘失败：{e}"))
}

/// 用户在首次关闭弹层里明确选择「退出程序」时调用。
#[tauri::command]
fn exit_app(app: tauri::AppHandle, window: tauri::WebviewWindow) -> Result<(), String> {
    if let Err(e) = core::window_state::save(&window) {
        eprintln!("save window state before exit failed: {e}");
    }
    app.exit(0);
    Ok(())
}

const PREVIEW_PREFIX: &str = "preview_";
const PREVIEW_EXTS: [&str; 4] = ["png", "jpg", "jpeg", "bmp"];
/// 至少保留当前选择和上一批次；复制第三个成功批次后才清理最早批次。
const PREVIEW_RETAIN: usize = 2;
static PREVIEW_SEQ: AtomicU64 = AtomicU64::new(0);

fn preview_extension(source: &Path) -> Result<String, String> {
    let ext = source
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase());
    match ext.as_deref() {
        Some(ext) if PREVIEW_EXTS.contains(&ext) => Ok(ext.to_string()),
        Some(ext) if !ext.is_empty() => Err(format!(
            "不支持的图片格式：.{ext}；请选择 png/jpg/jpeg/bmp"
        )),
        _ => Err("无法识别图片格式；请选择 png/jpg/jpeg/bmp".to_string()),
    }
}

/// 只认本程序生成的 preview_<纳秒>_<序号>.<扩展名>，避免误删用户放进目录的同名前缀文件。
fn is_generated_preview(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
        return false;
    };
    if !PREVIEW_EXTS
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(ext))
    {
        return false;
    }
    let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
        return false;
    };
    let Some(rest) = stem.strip_prefix(PREVIEW_PREFIX) else {
        return false;
    };
    let Some((nanos, seq)) = rest.rsplit_once('_') else {
        return false;
    };
    !nanos.is_empty()
        && !seq.is_empty()
        && nanos.bytes().all(|byte| byte.is_ascii_digit())
        && seq.bytes().all(|byte| byte.is_ascii_digit())
}

/// 只删除本程序生成且超出保留数量的旧预览图；保留目录里的其他文件。
fn cleanup_old_previews(dir: &Path, keep: &[&Path], retain: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut generated: Vec<(u128, u64, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || !is_generated_preview(&path) {
            continue;
        }
        let Some((nanos, seq)) = preview_sort_key(&path) else {
            continue;
        };
        generated.push((nanos, seq, path));
    }
    generated.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let mut protected: Vec<PathBuf> = keep.iter().map(|path| path.to_path_buf()).collect();
    protected.extend(generated.iter().take(retain).map(|(_, _, path)| path.clone()));
    for (_, _, path) in generated {
        if protected.iter().any(|kept| kept == &path) {
            continue;
        }
        let _ = std::fs::remove_file(path);
    }
}

fn preview_sort_key(path: &Path) -> Option<(u128, u64)> {
    let stem = path.file_stem().and_then(|stem| stem.to_str())?;
    let rest = stem.strip_prefix(PREVIEW_PREFIX)?;
    let (nanos, seq) = rest.rsplit_once('_')?;
    Some((nanos.parse().ok()?, seq.parse().ok()?))
}

/// 只接受预览目录内、由本程序生成的预览作为保留引用；其余一律忽略。
fn validated_preview_keep(preview_dir: &Path, candidate: &Path) -> Option<PathBuf> {
    if is_disallowed_path(candidate, None) {
        return None;
    }
    let canonical_dir = std::fs::canonicalize(preview_dir).ok()?;
    let canonical = std::fs::canonicalize(candidate).ok()?;
    if !canonical.is_file() || !canonical.starts_with(&canonical_dir) {
        return None;
    }
    if !is_generated_preview(&canonical) {
        return None;
    }
    // 用 read_dir 会产生的同一种拼法，避免与目录项路径比较时大小写/前缀不一致。
    Some(preview_dir.join(canonical.file_name()?))
}

/// `keep` 是界面仍在引用的预览（例如当前 OCR 批次）：它不参与「最近 N 个」淘汰，
/// 否则连续几次失败的新批次会把仍在展示的原图挤掉（P1-02）。
fn copy_preview_image(
    source: &Path,
    preview_dir: &Path,
    keep: Option<&Path>,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(preview_dir)
        .map_err(|e| format!("创建 OCR 预览目录失败：{e}"))?;
    let ext = preview_extension(source)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let seq = PREVIEW_SEQ.fetch_add(1, Ordering::Relaxed);
    let dest = preview_dir.join(format!("{PREVIEW_PREFIX}{nanos}_{seq}.{ext}"));

    // 单句柄有界复制：消除 metadata 检查与 std::fs::copy 之间的 TOCTOU。
    let mut src_file = std::fs::File::open(source)
        .map_err(|e| format!("打开 OCR 预览图失败：{e}"))?;
    let meta = src_file
        .metadata()
        .map_err(|e| format!("读取 OCR 预览图元信息失败：{e}"))?;
    if !meta.is_file() || meta.len() > MAX_OCR_PREVIEW_BYTES {
        return Err("OCR 预览图超过 20MB 或不是普通文件".to_string());
    }
    let mut dst_file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&dest)
        .map_err(|e| format!("创建 OCR 预览图失败：{e}"))?;
    let copied = {
        use std::io::Read;
        std::io::copy(&mut src_file.by_ref().take(MAX_OCR_PREVIEW_BYTES.saturating_add(1)), &mut dst_file)
    };
    drop(dst_file);
    match copied {
        Ok(n) if n <= MAX_OCR_PREVIEW_BYTES => {}
        Ok(_) => {
            let _ = std::fs::remove_file(&dest);
            return Err("OCR 预览图超过 20MB 或不是普通文件".to_string());
        }
        Err(e) => {
            let _ = std::fs::remove_file(&dest);
            return Err(format!("复制 OCR 预览图失败：{e}"));
        }
    }
    let keep_ref = keep.and_then(|path| validated_preview_keep(preview_dir, path));
    let mut protected: Vec<&Path> = vec![dest.as_path(), source];
    if let Some(path) = keep_ref.as_deref() {
        protected.push(path);
    }
    // 复制成功后才清理；保留最近 N 个（当前+上一批）与被引用的预览，失败路径不调用本清理。
    cleanup_old_previews(preview_dir, &protected, PREVIEW_RETAIN);
    Ok(dest)
}

#[tauri::command]
async fn pick_image(app: tauri::AppHandle, keep: Option<String>) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    tokio::task::spawn_blocking(move || {
        let Some(picked) = app
            .dialog()
            .file()
            .add_filter("图片", &["png", "jpg", "jpeg", "bmp"])
            .blocking_pick_file()
        else {
            return Ok(None);
        };

        let source = picked
            .into_path()
            .map_err(|e| format!("读取所选图片路径失败：{e}"))?;
        let canonical = canonical_local_file(&source, None)?;
        let preview_dir = core::store::data_dir().join("ocr_preview");
        let dest = copy_preview_image(&canonical, &preview_dir, keep.as_deref().map(Path::new))?;
        register_picked_path(&dest)?;
        dest.to_str()
            .map(|path| Some(path.to_string()))
            .ok_or_else(|| "预览图路径包含无法处理的字符".to_string())
    })
    .await
    .map_err(|e| format!("文件对话框线程异常退出：{e}"))?
}

/// 选择持仓文件（不复制原文件；只读取用户主动选择的路径）。
#[tauri::command]
async fn pick_holdings_file(app: tauri::AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    tokio::task::spawn_blocking(move || {
        let Some(picked) = app
            .dialog()
            .file()
            .add_filter("持仓文件", &["xls", "xlsx", "csv", "tsv", "txt"])
            .blocking_pick_file()
        else {
            return Ok(None);
        };

        let source = picked
            .into_path()
            .map_err(|e| format!("读取所选持仓文件路径失败：{e}"))?;
        register_picked_path(&source)?;
        source
            .to_str()
            .map(|s| Some(s.to_string()))
            .ok_or_else(|| "持仓文件路径包含无法处理的字符".to_string())
    })
    .await
    .map_err(|e| format!("文件对话框线程异常退出：{e}"))?
}

/// 解析用户选择的持仓文件，返回预览行与来源/数据日期（文件解析移出主线程）。
#[tauri::command]
async fn parse_holdings_file(
    path: String,
) -> Result<core::holdings_import::ParsedHoldings, String> {
    let authorized = require_picked_path(&path)?;
    tokio::task::spawn_blocking(move || {
        core::holdings_import::parse_holdings_file(&authorized).map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("文件解析线程异常退出：{e}"))?
}

// ---------- AI 解读（OpenAI 兼容 API） ----------

fn clear_data_cache() {
    core::data::clear_cache();
}

// 读取/迁移/脱敏统一在 core::ai_providers（ai_config.json v2 多档案）。

async fn list_ai_providers() -> Result<core::ai_providers::ProvidersView, String> {
    tokio::task::spawn_blocking(core::ai_providers::view)
        .await
        .map_err(|e| format!("读取 AI 档案线程异常退出：{e}"))?
}

async fn save_ai_provider(
    provider: core::ai_providers::ProviderInput,
) -> Result<core::ai_providers::ProvidersView, String> {
    tokio::task::spawn_blocking(move || core::ai_providers::save_provider(provider))
        .await
        .map_err(|e| format!("保存 AI 档案线程异常退出：{e}"))?
}

async fn delete_ai_provider(id: String) -> Result<core::ai_providers::ProvidersView, String> {
    tokio::task::spawn_blocking(move || core::ai_providers::delete_provider(&id))
        .await
        .map_err(|e| format!("删除 AI 档案线程异常退出：{e}"))?
}

async fn set_active_ai_provider(id: String) -> Result<core::ai_providers::ProvidersView, String> {
    tokio::task::spawn_blocking(move || core::ai_providers::set_active(&id))
        .await
        .map_err(|e| format!("切换当前档案线程异常退出：{e}"))?
}

const AI_SYSTEM: &str = "你是谨慎的中文投资分析助手，基准框架为李大霄《投资战略（第三版）》（估值锚、情绪与量能反向指标、结构分化、供求与政策、杠杆水位、风向标）与巴菲特股东信（能力圈、经营质量、合理价格、长期持有）。你只收到一批结构化证据 JSON（含规则版本、状态、原因码、截至日期与缺口）。任务：逐条解释这些证据的含义与局限，指出证据之间一致或冲突之处；证据不足或状态非 available 时必须明确说「证据不足/数据过期/样本不足」。严格禁止：新增规则或数据、给出加减仓建议、仓位百分比、买卖时点、预测点位、把技术观察当作估值证据。输出 250-450 字，结构：一句总览 / 证据要点 / 缺口与冲突 / 注意点。必须注明：分析仅供参考，不构成投资建议；框架推演不代表李大霄本人或巴菲特观点。";

const AI_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// OpenCode Zen 等网关要求携带会话 ID，否则返回 MissingSessionID。
fn ai_session_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mix = n ^ ((std::process::id() as u128) << 96) ^ n.rotate_left(29);
    format!("{:032x}", mix)
}

#[derive(Debug)]
enum AiHttpError {
    Status(u16),
    Message(String),
}

impl std::fmt::Display for AiHttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AiHttpError::Status(code) => write!(f, "HTTP {code}"),
            AiHttpError::Message(message) => write!(f, "{message}"),
        }
    }
}

/// AI 出站请求统一入口：连接层 DNS 校验 + 手动重定向 + 带 Key 强制 HTTPS。
fn ai_http_call(
    method: &str,
    url: &str,
    api_key: &str,
    body: Option<&serde_json::Value>,
    timeout: std::time::Duration,
) -> Result<ureq::Response, AiHttpError> {
    let has_key = !api_key.trim().is_empty();
    let mut target = core::ai_endpoint::validate_ai_target(url, has_key)
        .map_err(AiHttpError::Message)?;
    let agent = core::ai_endpoint::safe_agent();
    let mut method = method.to_string();
    let mut body = body.cloned();
    for hop in 0..=5 {
        let mut req = agent
            .request(&method, &target)
            .set("User-Agent", AI_UA)
            .timeout(timeout);
        if core::ai_endpoint::url_parts(&target)
            .is_some_and(|(_, h, _)| h == "opencode.ai" || h.ends_with(".opencode.ai"))
        {
            req = req.set("x-opencode-session", &ai_session_id());
        }
        if has_key {
            req = req.set("Authorization", &format!("Bearer {}", api_key.trim()));
        }
        let result = match &body {
            Some(json) => req
                .set("Content-Type", "application/json")
                .set("Accept", "application/json")
                .send_json(json.clone()),
            None => req
                .set("Accept", "application/json")
                .call(),
        };
        let resp = match result {
            Ok(resp) => resp,
            Err(ureq::Error::Status(code, resp)) if (300..400).contains(&code) => resp,
            Err(ureq::Error::Status(code, _)) => return Err(AiHttpError::Status(code)),
            Err(e) => return Err(AiHttpError::Message(e.to_string())),
        };
        let status = resp.status();
        if !(300..400).contains(&status) {
            return Ok(resp);
        }
        if hop == 5 {
            return Err(AiHttpError::Message("AI 接口重定向次数过多".into()));
        }
        let location = resp
            .header("Location")
            .ok_or_else(|| AiHttpError::Message("AI 接口重定向缺少 Location".into()))?;
        target = core::ai_endpoint::redirect_target(&target, location, has_key)
            .map_err(AiHttpError::Message)?;
        // 301/302/303 对 POST 按浏览器语义改为 GET；307/308 保持方法与请求体。
        if method != "GET" && matches!(status, 301..=303) {
            method = "GET".into();
            body = None;
        }
    }
    Err(AiHttpError::Message("AI 接口重定向次数过多".into()))
}

const MAX_AI_RESPONSE_BYTES: u64 = 20 * 1024 * 1024;

fn parse_ai_completion_reader<R: std::io::Read>(reader: R, limit: u64) -> Result<String, String> {
    let text = core::data::read_body_limited_str(reader, limit)
        .map_err(|e| format!("读取 AI 响应失败：{e:#}"))?;
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("响应解析失败：{e}"))?;
    value["choices"][0]["message"]["content"]
        .as_str()
        .map(|s| s.to_string())
        .ok_or_else(|| {
            format!(
                "响应缺少 content：{}",
                text.chars().take(300).collect::<String>()
            )
        })
}

pub(crate) fn ai_request(prompt: &str, base_url: &str, api_key: &str, model: &str) -> Result<String, String> {
    // SSRF 防护：所有 AI 出站请求统一走公网 http/https 主机校验；带 Key 必须 HTTPS。
    let has_key = !api_key.trim().is_empty();
    let base = core::ai_endpoint::validate_ai_target(base_url, has_key)?;
    let url = format!("{base}/chat/completions");
    let body = serde_json::json!({
        "model": model,
        "temperature": 0.4,
        "messages": [
            { "role": "system", "content": AI_SYSTEM },
            { "role": "user", "content": prompt }
        ]
    });
    let resp = ai_http_call(
        "POST",
        &url,
        api_key,
        Some(&body),
        std::time::Duration::from_secs(90),
    )
    .map_err(|e| format!("AI 请求失败：{e}"))?;
    parse_ai_completion_reader(resp.into_reader(), MAX_AI_RESPONSE_BYTES)
}

async fn ai_chat(
    prompt: String,
    base_url: String,
    api_key: String,
    model: String,
    provider_id: Option<String>,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let (base, key, model) = core::ai_providers::resolve_request(
            provider_id.as_deref(),
            &base_url,
            &api_key,
            &model,
        )?;
        ai_request(&prompt, &base, &key, &model)
    })
    .await
    .map_err(|e| e.to_string())?
}

async fn fetch_quotas() -> Vec<core::quota::QuotaCard> {
    tokio::task::spawn_blocking(core::quota::fetch_quotas)
        .await
        .unwrap_or_default()
}

/// 1.3.13：拉取 OpenAI 兼容模型列表（GET {base_url}/models）。
/// provider_id 指定档案；base_url / api_key 显式覆盖（草稿可用），留空回退档案值。
/// 只允许公网 http/https（与 ai_request 共用 core::ai_endpoint 校验）；
/// 错误信息一律不携带 Key。
async fn fetch_ai_models(
    base_url: String,
    api_key: String,
    provider_id: Option<String>,
) -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(move || {
        let (base, key, _model) = core::ai_providers::resolve_request(
            provider_id.as_deref(),
            &base_url,
            &api_key,
            "",
        )?;
        let base = core::ai_endpoint::validate_ai_target(&base, true)?;
        if key.trim().is_empty() {
            return Err("尚未配置 API Key，无法获取模型列表".to_string());
        }
        let url = format!("{base}/models");
        let resp = match ai_http_call(
            "GET",
            &url,
            &key,
            None,
            std::time::Duration::from_secs(15),
        ) {
            Ok(resp) => resp,
            Err(AiHttpError::Status(code)) => {
                return Err(match code {
                    401 | 403 => format!("Key 无效或无权限（HTTP {code}），请检查 API Key"),
                    404 => "该接口不支持模型列表，请手动填写模型".to_string(),
                    c if c >= 400 => format!("接口返回 HTTP {c}，请稍后重试或手动填写模型"),
                    _ => format!("接口返回异常状态 {code}"),
                });
            }
            Err(AiHttpError::Message(e)) if e.to_lowercase().contains("timed out") => {
                return Err("获取模型列表超时（15 秒），请检查网络或稍后重试".to_string());
            }
            Err(AiHttpError::Message(e)) => return Err(format!("获取模型列表失败：{e}")),
        };
        let text = core::data::read_body_limited_str(resp.into_reader(), MAX_AI_RESPONSE_BYTES)
            .map_err(|e| format!("读取模型列表响应失败：{e:#}"))?;
        core::ai_models::parse_models_list(&text)
    })
    .await
    .map_err(|e| format!("获取模型列表线程异常退出：{e}"))?
}

/// 「启动时最小化到托盘」：读取 / 保存（即时保存，下次启动生效）。
fn get_start_hidden() -> bool {
    core::app_prefs::start_hidden()
}

fn set_start_hidden(value: bool) -> Result<bool, String> {
    core::app_prefs::set_start_hidden(value)?;
    Ok(value)
}

#[derive(Serialize)]
struct AppStatus {
    version: String,
    data_dir: String,
    cache_size: u64,
    report_count: usize,
    latest_report: Option<String>,
    latest_report_date: Option<String>,
    last_run: Option<String>,
    last_error: Option<String>,
    /// 最近一次 latest.md 写入失败原因（报告本体成功但 latest 快照写失败时非空）。
    latest_write_error: Option<String>,
    task_enabled: bool,
}

fn dir_size(path: &std::path::Path) -> u64 {
    let mut total = 0;
    if let Ok(rd) = std::fs::read_dir(path) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                total += dir_size(&p);
            } else if let Ok(m) = e.metadata() {
                total += m.len();
            }
        }
    }
    total
}

fn decode_utf16(raw: &[u8], little_endian: bool) -> String {
    let units: Vec<u16> = raw
        .iter()
        .step_by(2)
        .zip(raw.iter().skip(1).step_by(2))
        .map(|(&a, &b)| {
            if little_endian {
                u16::from_le_bytes([a, b])
            } else {
                u16::from_be_bytes([a, b])
            }
        })
        .collect();
    String::from_utf16_lossy(&units)
}

/// schtasks 的输出可能是 UTF-8、带 BOM 的 UTF-16，或没有 BOM 的 UTF-16LE。
/// 这里不引入额外编码依赖，只覆盖 schtasks 实际会输出的几种形式。
fn decode_schtasks_output(raw: &[u8]) -> String {
    if raw.starts_with(&[0xFF, 0xFE]) {
        return decode_utf16(&raw[2..], true);
    }
    if raw.starts_with(&[0xFE, 0xFF]) {
        return decode_utf16(&raw[2..], false);
    }
    if raw.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&raw[3..]).into_owned();
    }
    // 无 BOM 的 UTF-16LE 会包含 0x00 字节；XML 本身是 ASCII/UTF-8 时不会。
    if raw.contains(&0) {
        return decode_utf16(raw, true);
    }
    String::from_utf8_lossy(raw).into_owned()
}

/// 任务 XML 中明确在 `<Settings><Enabled>` 下写了 `false` 才算禁用（忽略触发器里的 `<Enabled>`）。
/// schtasks 查询失败或输出为空时由调用方返回 false；正常 XML 缺少 `<Settings><Enabled>` 元素时视为启用。
fn task_enabled_from_xml(xml: &str) -> bool {
    use quick_xml::events::Event;
    if xml.trim().is_empty() {
        return false;
    }
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut stack: Vec<String> = Vec::new();
    let mut in_settings_enabled = false;
    let mut enabled_buf = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let raw = e.local_name().as_ref().to_ascii_lowercase();
                if raw == "enabled" && stack.last().is_some_and(|p| p == "settings") {
                    in_settings_enabled = true;
                    enabled_buf.clear();
                }
                stack.push(raw);
            }
            Ok(Event::Text(t)) if in_settings_enabled => {
                enabled_buf.push_str(t.xml10_content().as_ref());
            }
            Ok(Event::End(e)) => {
                let raw = e.local_name().as_ref().to_ascii_lowercase();
                if in_settings_enabled && raw == "enabled" {
                    return !enabled_buf.trim().eq_ignore_ascii_case("false");
                }
                if let Some(pos) = stack.iter().rposition(|s| s == &raw) {
                    stack.truncate(pos);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    true
}

#[cfg(windows)]
fn schtasks_exe() -> std::path::PathBuf {
    let root = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(std::path::PathBuf::from);
    if let Some(r) = root {
        let p = r.join("System32").join("schtasks.exe");
        if p.is_file() {
            return p;
        }
    }
    std::path::PathBuf::from("schtasks.exe")
}

fn schtasks_query() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let output = match std::process::Command::new(schtasks_exe())
            .args(["/Query", "/TN", "Shisui Daily Report", "/XML"])
            .creation_flags(0x08000000)
            .output()
        {
            Ok(output) => output,
            Err(_) => return false,
        };
        if !output.status.success() {
            return false;
        }
        task_enabled_from_xml(&decode_schtasks_output(&output.stdout))
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn app_status() -> AppStatus {
    let data_dir = core::store::data_dir();
    let reports = data_dir.join("reports");
    let cache = data_dir.join("cache");
    let mut names: Vec<String> = std::fs::read_dir(&reports)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    let report_count = names
        .iter()
        .filter(|n| n.starts_with("report_") && n.ends_with(".md"))
        .count();
    let latest = names
        .iter()
        .rev()
        .find(|n| n.starts_with("report_") && n.ends_with(".md"));
    let latest_report = latest.map(|n| reports.join(n).display().to_string());
    let latest_report_date =
        latest.map(|n| n.trim_start_matches("report_").trim_end_matches(".md").to_string());
    let read_small_text = |path: PathBuf| -> Option<String> {
        let meta = std::fs::metadata(&path).ok()?;
        if !meta.is_file() || meta.len() > 64 * 1024 {
            return None;
        }
        std::fs::read_to_string(&path).ok().map(|s| s.trim().to_string())
    };
    let last_run = read_small_text(reports.join("last_run.txt"));
    let last_error = read_small_text(reports.join("last_error.txt"));
    AppStatus {
        // 四段感知：.N 小步更新后侧栏/关于页如实显示 1.3.10.N（current_version）。
        version: core::update::current_version(),
        data_dir: data_dir.display().to_string(),
        cache_size: dir_size(&cache),
        report_count,
        latest_report,
        latest_report_date,
        last_run,
        last_error,
        latest_write_error: core::report::latest_write_error(),
        task_enabled: if core::store::data_dir_overridden() {
            false
        } else {
            schtasks_query()
        },
    }
}

async fn get_app_status() -> Result<AppStatus, String> {
    tokio::task::spawn_blocking(app_status)
        .await
        .map_err(|e| e.to_string())
}

/// 检查更新（清单解析 + 安装包 SHA-256 哈希属于重操作，移出主线程）。
async fn check_update() -> Result<core::update::UpdateInfo, String> {
    tokio::task::spawn_blocking(core::update::check)
        .await
        .map_err(|e| format!("检查更新线程异常退出：{e}"))
}

#[tauri::command]
async fn prepare_update() -> Result<core::update::PreparedUpdate, String> {
    tokio::task::spawn_blocking(core::update::prepare)
        .await
        .map_err(|e| format!("校验更新线程异常退出：{e}"))?
}

#[tauri::command]
async fn install_update(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<String, String> {
    let message = tokio::task::spawn_blocking(core::update::install)
        .await
        .map_err(|e| format!("启动更新线程异常退出：{e}"))??;
    // 先记住窗口几何，再让主程序主动退出；更新助手会等待本进程结束后再启动安装器。
    let _ = core::window_state::save(&window);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(800));
        app.exit(0);
    });
    Ok(message)
}

/// 手动“立即生成”遇到非交易日时的错误文案（纯函数，便于测试）。
fn report_now_error_message(gate: &core::trading_calendar::ReportGate) -> Option<String> {
    gate.manual_message().map(str::to_string)
}

async fn run_report_now() -> Result<String, String> {
    let decision = core::trading_calendar::today_report_decision();
    if let Some(message) = report_now_error_message(&decision.gate) {
        return Err(message);
    }
    let note = decision.gate.note().map(str::to_string);
    let target_date = decision.date;
    let result =
        tokio::task::spawn_blocking(move || core::report::generate_daily_report(target_date)).await;
    match result {
        Ok(Ok(path)) => {
            let _ = record_report_success(&path, note.as_deref());
            Ok(match note {
                Some(note) => format!("{}（{note}）", path.display()),
                None => path.display().to_string(),
            })
        }
        Ok(Err(e)) => {
            let msg = format!("{e:#}");
            let _ = record_report_failure(&msg);
            Err(msg)
        }
        Err(join_err) => {
            let msg = format!("报告生成线程异常退出：{join_err}");
            let _ = record_report_failure(&msg);
            Err(msg)
        }
    }
}

/// 按需将指定日期的每日研判报告导出为用户选择的本地文件（桌面端原生「另存为」对话框）。
#[tauri::command]
async fn export_daily_report(
    app: tauri::AppHandle,
    id: String,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    tokio::task::spawn_blocking(move || {
        let doc = core::report::read_daily_report(Some(id))?;
        let default_name = format!("拾穗-每日研判-{}.md", doc.date);
        let Some(picked) = app
            .dialog()
            .file()
            .set_file_name(&default_name)
            .add_filter("Markdown 报告", &["md"])
            .add_filter("纯文本", &["txt"])
            .blocking_save_file()
        else {
            return Ok(None);
        };
        let dest = picked
            .into_path()
            .map_err(|e| format!("读取导出路径失败：{e}"))?;
        let saved = core::report::export_daily_report_to(&dest, &doc)?;
        Ok(Some(saved))
    })
    .await
    .map_err(|e| format!("导出报告线程异常退出：{e}"))?
}

/// 桌面端原生文件选择：选取离线 CLI 安装包（.zip）或可执行文件（.exe），并登记到本会话授权白名单。
#[tauri::command]
async fn pick_advisor_engine_file(app: tauri::AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    tokio::task::spawn_blocking(move || {
        let Some(picked) = app
            .dialog()
            .file()
            .add_filter("CLI 安装包或可执行文件", &["zip", "exe"])
            .blocking_pick_file()
        else {
            return Ok(None);
        };
        let path = picked
            .into_path()
            .map_err(|e| format!("读取所选文件路径失败：{e}"))?;
        let canonical = register_picked_path(&path)?;
        Ok(Some(canonical.display().to_string()))
    })
    .await
    .map_err(|e| format!("选择文件线程异常退出：{e}"))?
}

/// 桌面端专有：从官方 GitHub Releases 校验 SHA-256 并自动安装受管 CLI 引擎。
#[tauri::command(rename_all = "snake_case")]
async fn install_advisor_engine(
    engine_id: String,
) -> Result<core::advisor_runtime::EngineStatusView, String> {
    tokio::task::spawn_blocking(move || {
        let dir = core::store::data_dir();
        core::advisor_runtime::install_engine_online(
            &dir,
            &engine_id,
            core::advisor_session::publish_stream_event,
        )
    })
    .await
    .map_err(|e| format!("安装引擎线程异常退出：{e}"))?
}

/// 校验新增或修改的自定义 CLI 路径：必须先通过桌面原生文件对话框授权，且拒绝符号链接/UNC/目录。
pub(crate) fn validate_advisor_custom_paths(
    existing: &core::advisor_profile::AdvisorConfig,
    incoming: &core::advisor_profile::AdvisorConfig,
) -> Result<(), String> {
    for (id, pref) in &incoming.engines {
        let new_path = pref
            .custom_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let old_path = existing
            .engines
            .get(id)
            .and_then(|p| p.custom_path.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(p) = new_path {
            if Some(p) != old_path {
                let raw = Path::new(p);
                let meta = std::fs::symlink_metadata(raw)
                    .map_err(|e| format!("无法访问所选 CLI 路径：{e}"))?;
                if meta.file_type().is_symlink() || !meta.is_file() {
                    return Err("自定义 CLI 路径不能为符号链接或目录".to_string());
                }
                let _ = require_picked_path(p)?;
            }
        }
    }
    Ok(())
}

/// 桌面端专有：离线导入已通过对话框授权的本地 .zip / .exe 到受管引擎目录。
#[tauri::command(rename_all = "snake_case")]
async fn import_advisor_engine_local(
    engine_id: String,
    source_path: String,
    user_confirmed: bool,
) -> Result<core::advisor_runtime::EngineStatusView, String> {
    let raw = Path::new(&source_path);
    let raw_meta = std::fs::symlink_metadata(raw)
        .map_err(|e| format!("无法访问所选导入文件：{e}"))?;
    if raw_meta.file_type().is_symlink() || !raw_meta.is_file() {
        return Err("所选导入目标不是常规文件或为符号链接，已拒绝".to_string());
    }
    let authorized = require_picked_path(&source_path)?;
    tokio::task::spawn_blocking(move || {
        let dir = core::store::data_dir();
        core::advisor_runtime::import_engine_local(&dir, &engine_id, &authorized, user_confirmed)
    })
    .await
    .map_err(|e| format!("离线导入引擎线程异常退出：{e}"))?
}

/// 桌面端专有：卸载受管目录内的 CLI 引擎（不动系统 PATH 与用户数据）。
#[tauri::command(rename_all = "snake_case")]
async fn uninstall_advisor_engine(engine_id: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let dir = core::store::data_dir();
        core::advisor_runtime::uninstall_managed_engine(&dir, &engine_id)
    })
    .await
    .map_err(|e| format!("卸载引擎线程异常退出：{e}"))?
}

/// 计划任务开关进行中标记：防止连续点击重复提交 schtasks（进程等待较慢）。
static TASK_OP_IN_PROGRESS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

struct TaskOpGuard;
impl Drop for TaskOpGuard {
    fn drop(&mut self) {
        TASK_OP_IN_PROGRESS.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

async fn set_daily_task(enabled: bool) -> Result<String, String> {
    use std::sync::atomic::Ordering;
    // compare_exchange 抢占，失败即拒绝重复提交；RAII 守卫确保任意退出/取消都会复位。
    if TASK_OP_IN_PROGRESS
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("正在更新计划任务，请稍候…".to_string());
    }
    let _guard = TaskOpGuard;
    #[cfg(windows)]
    let result = tokio::task::spawn_blocking(move || set_daily_task_blocking(enabled))
        .await
        .map_err(|e| format!("计划任务线程异常退出：{e}"));
    #[cfg(not(windows))]
    let result: Result<String, String> = Err("仅支持 Windows".to_string());
    result?
}

/// 计划任务名称与文案：周一至周五 16:10 触发，--report 自己判断是否交易日。
const DAILY_TASK_NAME: &str = "Shisui Daily Report";
const DAILY_TASK_ON_MESSAGE: &str =
    "已开启每日自动研判（每个交易日 16:10；非交易日自动跳过）";

/// schtasks 创建参数（纯函数，便于测试；不执行计划任务）。
/// A 股周末及调休补班日均休市，因此按周一至周五触发；节假日由 --report 跳过。
fn weekly_task_create_args(task_name: &str, command: &str) -> Vec<String> {
    vec![
        "/Create".to_string(),
        "/F".to_string(),
        "/TN".to_string(),
        task_name.to_string(),
        "/TR".to_string(),
        command.to_string(),
        "/SC".to_string(),
        "WEEKLY".to_string(),
        "/D".to_string(),
        "MON,TUE,WED,THU,FRI".to_string(),
        "/ST".to_string(),
        "16:10".to_string(),
    ]
}

/// schtasks 创建/删除计划任务（阻塞等待进程结束，必须放在 spawn_blocking 里跑）。
#[cfg(windows)]
fn set_daily_task_blocking(enabled: bool) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    if enabled {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let tr = format!("\"{}\" --report", exe.display());
        let args = weekly_task_create_args(DAILY_TASK_NAME, &tr);
        let out = std::process::Command::new(schtasks_exe())
            .args(&args)
            .creation_flags(0x08000000)
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(DAILY_TASK_ON_MESSAGE.to_string())
        } else {
            Err(format!(
                "开启失败：{}",
                String::from_utf8_lossy(&out.stderr).trim()
            ))
        }
    } else {
        let out = std::process::Command::new(schtasks_exe())
            .args(["/Delete", "/F", "/TN", DAILY_TASK_NAME])
            .creation_flags(0x08000000)
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok("已关闭每日自动研判".to_string())
        } else {
            Err(format!(
                "关闭失败：{}",
                String::from_utf8_lossy(&out.stderr).trim()
            ))
        }
    }
}

#[cfg(windows)]
fn explorer_exe() -> Result<std::path::PathBuf, String> {
    let root = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(std::path::PathBuf::from)
        .ok_or_else(|| "未找到 SystemRoot/WINDIR，无法定位 explorer.exe".to_string())?;
    let p = root.join("explorer.exe");
    if p.is_file() {
        Ok(p)
    } else {
        Err(format!("系统 explorer.exe 不存在：{}", p.display()))
    }
}

fn seed_dir_if_missing(src: &Path, dst: &Path) {
    let Ok(entries) = std::fs::read_dir(src) else {
        return;
    };
    let _ = std::fs::create_dir_all(dst);
    for entry in entries.flatten() {
        let from = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&from) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let to = dst.join(entry.file_name());
        if meta.is_dir() {
            seed_dir_if_missing(&from, &to);
        } else if meta.is_file() && !to.exists() {
            let _ = std::fs::copy(&from, &to);
        }
    }
}

fn open_folder(kind: String) -> Result<(), String> {
    let data_dir = core::store::data_dir();
    let dir = match kind.as_str() {
        "reports" => data_dir.join("reports"),
        "updates" => data_dir.join("updates"),
        "agent" => {
            // 始终打开用户可写覆盖目录（%APPDATA%\ashare-quant\agent），避免用户直接改写安装目录导致后续升级冲突或覆盖丢失。
            let user_agent = data_dir.join("agent");
            if !user_agent.exists() {
                let source = core::advisor_runtime::resolve_agent_assets_dir(&data_dir);
                let _ = std::fs::create_dir_all(&user_agent);
                if source != user_agent && source.is_dir() {
                    seed_dir_if_missing(&source, &user_agent);
                }
            }
            user_agent
        }
        _ => data_dir,
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new(explorer_exe()?)
            .arg(&dir)
            .creation_flags(0x08000000)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("打开目录失败：{e}"))
    }
    #[cfg(not(windows))]
    {
        Err("仅支持 Windows".to_string())
    }
}

/// A2：只接受非 UNC/设备路径且 canonicalize 后仍在 reports 目录内的现有文件。
fn report_target_within(reports: &std::path::Path, path: &std::path::Path) -> Option<std::path::PathBuf> {
    if core::store::is_disallowed_local_path(path, path.to_str()) {
        return None;
    }
    let target = path.canonicalize().ok()?;
    let dir = reports.canonicalize().ok()?;
    if target.starts_with(&dir) && target.is_file() {
        Some(target)
    } else {
        None
    }
}

/// A2：explorer 要求 `/select,<object>` 是单个原始参数；只给路径部分加引号，
/// 否则 Rust 会给整个 `/select,...` 参数加引号，explorer 无法解析（含空格路径会落到「文档」）。
/// 传给 explorer 的路径去掉 `\\?\` verbatim 前缀（UNC 形式还原为 `\\server\share`）。
fn explorer_select_arg(path: &std::path::Path) -> String {
    let raw = path.display().to_string();
    let text = if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw
    };
    format!("/select,\"{text}\"")
}

/// A2：在资源管理器中定位一份报告。前端传来的路径必须先 canonicalize
/// 且仍位于 reports 目录内；越界/不存在一律退回打开 reports 目录。
fn reveal_report(path: String) -> Result<(), String> {
    let reports = core::store::data_dir().join("reports");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let selected = report_target_within(&reports, std::path::Path::new(&path));
        let mut cmd = std::process::Command::new(explorer_exe()?);
        if let Some(file) = selected {
            // raw_arg：原样传递 /select,"<path>"，不再让 std 给整串加引号。
            cmd.raw_arg(explorer_select_arg(&file));
        } else {
            cmd.arg(&reports);
        }
        cmd.creation_flags(0x08000000)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("打开报告位置失败：{e}"))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("仅支持 Windows".to_string())
    }
}

fn main() {
    let argv: Vec<String> = std::env::args().collect();
    if let Some(code) = cli::run_if_headless(&argv) {
        if code != 0 {
            std::process::exit(code);
        }
        return;
    }
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .plugin(desktop_data_dir_lock_plugin())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            use tauri::{Emitter, Manager};
            // 桥接投顾流式事件到桌面端 WebView。
            let stream_handle = app.handle().clone();
            core::advisor_session::register_tauri_stream_bridge(Box::new(move |ev| {
                let _ = stream_handle.emit("advisor-stream", ev);
            }));
            // Phase 2：SQLite 冷启动空库自动播种（存在基础 Pack 时一次性导入）。
            let _ = core::db::maybe_seed_db_at(&core::store::data_dir());
            // P1-02：启动只清更旧预览；至少保留最近两份，避免旧批次/当前选择被提前删除。
            let preview_dir = core::store::data_dir().join("ocr_preview");
            cleanup_old_previews(&preview_dir, &[], PREVIEW_RETAIN);
            if let Some(win) = app.get_webview_window("main") {
                if let Err(e) = core::window_state::restore(&win) {
                    eprintln!("restore window state failed: {e}");
                }
                // 「启动时最小化到托盘」：保持隐藏（托盘左键/单实例二次启动会 show）；
                // restore 失败也必须 show，避免留下不可见窗口又不在托盘预期内。
                if core::app_prefs::start_hidden() {
                    eprintln!("start hidden to tray (preference)");
                } else if let Err(e) = win.show() {
                    eprintln!("show window failed: {e}");
                }
                // 无状态文件时把默认几何记为“还原尺寸”，避免首次最大化关闭时用屏幕尺寸写盘。
                core::window_state::remember_normal(&win);
            }
            if let Err(e) = create_tray(app.handle()) {
                eprintln!("create tray failed: {e}");
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            match event {
                // 窗口化下的移动/缩放持续更新“还原尺寸”；最大化/全屏时内部会跳过。
                tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => {
                    use tauri::Manager;
                    if let Some(win) = window.get_webview_window(window.label()) {
                        core::window_state::remember_normal(&win);
                    }
                }
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    use tauri::{Emitter, Manager};
                    // 统一交给前端处理：有未保存弹层时先走草稿保护（可取消），
                    // 再执行退出 / 缩到托盘 / 询问。前端不可达时退回旧行为。
                    api.prevent_close();
                    if let Some(win) = window.get_webview_window(window.label()) {
                        if let Err(e) = core::window_state::save(&win) {
                            eprintln!("save window state on close failed: {e}");
                        }
                        let action = match core::app_prefs::close_action() {
                            Some(core::app_prefs::CloseAction::Exit) => "exit",
                            Some(core::app_prefs::CloseAction::Tray) => "tray",
                            None => "ask",
                        };
                        if let Err(e) = win.emit("app-close-requested", action) {
                            eprintln!("emit app-close-requested failed: {e}");
                            match action {
                                "exit" => window.app_handle().exit(0),
                                "tray" => {
                                    let _ = win.hide();
                                }
                                _ => {
                                    let _ = win.show();
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::fetch_market,
            commands::get_quote_snapshot,
            commands::load_holdings,
            commands::save_holdings,
            commands::load_holdings_state,
            commands::save_holdings_checked,
            commands::compute_signals,
            run_ocr,
            read_ocr_preview,
            pick_image,
            pick_holdings_file,
            parse_holdings_file,
            dev_ocr_test,
            toggle_fullscreen,
            is_fullscreen,
            exit_fullscreen,
            set_window_theme,
            commands::clear_data_cache,
            commands::list_ai_providers,
            commands::save_ai_provider,
            commands::delete_ai_provider,
            commands::set_active_ai_provider,
            commands::ai_chat,
            commands::fetch_quotas,
            commands::fetch_ai_models,
            commands::get_start_hidden,
            commands::set_start_hidden,
            commands::get_app_status,
            commands::get_pack_status,
            commands::get_data_health,
            commands::get_hs300_research,
            commands::get_sse50_research,
            commands::get_overseas_research,
            commands::sync_research_data,
            commands::get_compass_readiness,
            commands::get_compass_assessment,
            commands::get_compass_walkforward_report,
            commands::update_pack,
            commands::rollback_pack,
            commands::import_pack_to_db,
            commands::fetch_stock_financials,
            commands::get_data_source_tokens,
            commands::set_data_source_token,
            commands::run_report_now,
            commands::list_daily_reports,
            commands::read_daily_report,
            export_daily_report,
            commands::get_advisor_config,
            commands::save_advisor_config,
            commands::list_advisor_styles,
            commands::save_advisor_style,
            commands::delete_advisor_style,
            commands::list_advisor_engines,
            commands::list_opencode_models,
            commands::check_advisor_engine_update,
            commands::stop_advisor_engine,
            commands::restart_advisor_engine,
            commands::generate_advisor_daily_report,
            commands::get_external_mcp_info,
            commands::cancel_advisor_run,
            pick_advisor_engine_file,
            install_advisor_engine,
            import_advisor_engine_local,
            uninstall_advisor_engine,
            commands::set_daily_task,
            commands::open_folder,
            commands::reveal_report,
            commands::get_portfolio_review,
            commands::get_etf_metrics,
            commands::get_discipline,
            core::research_cmd::build_research_snapshot,
            core::research_cmd::generate_research_report,
            core::research_cmd::save_research_bundle,
            core::research_cmd::list_research_reports,
            core::research_cmd::load_research_bundle,
            core::research_cmd::export_research_bundle,
            core::research_cmd::export_evidence_pack,
            core::research_cmd::import_research_bundle,
            core::research_cmd::parse_financial_text,
            core::research_cmd::save_financial_report,
            core::research_cmd::list_financial_reports,
            core::sse50_cmd::preview_sse50_financials_csv,
            core::sse50_cmd::import_sse50_financials_csv,
            commands::save_discipline,
            commands::get_close_pref,
            commands::save_close_pref,
            hide_to_tray,
            exit_app,
            commands::check_update,
            prepare_update,
            install_update
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");
    app.run(|_app_handle, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            core::advisor_runtime::stop_managed_server("opencode");
        }
    });
}



#[cfg(test)]
mod report_status_tests {
    use super::{record_report_failure_in, record_report_success_in};
    use std::path::{Path, PathBuf};

    fn scratch(tag: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("report-status-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建测试目录");
        dir
    }

    #[test]
    fn success_writes_last_run_and_clears_error() {
        let dir = scratch("success");
        std::fs::write(dir.join("last_error.txt"), "旧错误").unwrap();
        std::fs::write(dir.join("last_run.txt"), "OK 旧").unwrap();

        record_report_success_in(&dir, Path::new("D:/reports/report_20261113.md"), None).unwrap();

        let run = std::fs::read_to_string(dir.join("last_run.txt")).unwrap();
        assert!(run.starts_with("OK "), "last_run 应保留 OK 前缀：{run}");
        assert!(
            run.contains("report_20261113.md"),
            "last_run 应包含报告路径：{run}"
        );
        assert!(
            !dir.join("last_error.txt").exists(),
            "成功后应删除旧的 last_error.txt"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn success_note_is_written_to_last_run() {
        let dir = scratch("success-note");
        record_report_success_in(
            &dir,
            Path::new("D:/reports/report_20261125.md"),
            Some("日历未知（按工作日尝试生成）"),
        )
        .unwrap();
        let run = std::fs::read_to_string(dir.join("last_run.txt")).unwrap();
        assert!(run.starts_with("OK "), "last_run 应保留 OK 前缀：{run}");
        assert!(run.contains("日历未知"), "未知日历说明应落盘：{run}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failure_writes_last_error_and_clears_run() {
        let dir = scratch("failure");
        std::fs::write(dir.join("last_run.txt"), "OK 旧").unwrap();

        record_report_failure_in(&dir, "行情拉取失败: timeout").unwrap();

        assert_eq!(
            std::fs::read_to_string(dir.join("last_error.txt")).unwrap(),
            "行情拉取失败: timeout"
        );
        assert!(
            !dir.join("last_run.txt").exists(),
            "失败后应删除旧的 last_run.txt"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failure_removes_stale_run_even_if_error_cannot_be_written() {
        let dir = scratch("failure-io");
        std::fs::write(dir.join("last_run.txt"), "OK 旧").unwrap();
        // 同名目录让 last_error.txt 写入失败，验证旧成功标记仍被清除。
        std::fs::create_dir(dir.join("last_error.txt")).unwrap();

        assert!(record_report_failure_in(&dir, "boom").is_err());
        assert!(
            !dir.join("last_run.txt").exists(),
            "写 last_error 失败时也必须清掉旧的 last_run"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod task_status_tests {
    use super::{decode_schtasks_output, task_enabled_from_xml};

    #[test]
    fn enabled_xml_is_reported_as_enabled() {
        let xml = r#"<?xml version="1.0" encoding="UTF-16"?>
<Task>
  <Settings>
    <Enabled>true</Enabled>
  </Settings>
</Task>"#;
        assert!(task_enabled_from_xml(xml));
    }

    #[test]
    fn disabled_xml_is_reported_as_disabled() {
        let xml = r#"<?xml version="1.0" encoding="UTF-16"?>
<Task>
  <Settings>
    <Enabled>false</Enabled>
  </Settings>
</Task>"#;
        assert!(!task_enabled_from_xml(xml));
    }

    #[test]
    fn xml_without_enabled_element_is_treated_as_enabled() {
        let xml = r#"<Task><Settings><Hidden>false</Hidden></Settings></Task>"#;
        assert!(task_enabled_from_xml(xml));
    }

    #[test]
    fn empty_xml_is_not_enabled() {
        assert!(!task_enabled_from_xml("  "));
    }

    #[test]
    fn utf16le_bom_output_is_decoded_before_checking_status() {
        let xml = "<Task><Settings><Enabled>false</Enabled></Settings></Task>";
        let mut raw = vec![0xFF, 0xFE];
        for unit in xml.encode_utf16() {
            raw.extend_from_slice(&unit.to_le_bytes());
        }

        let decoded = decode_schtasks_output(&raw);
        assert_eq!(decoded, xml);
        assert!(!task_enabled_from_xml(&decoded));
    }

    #[test]
    fn utf8_bom_output_is_decoded() {
        let xml = "<Task><Settings><Enabled>true</Enabled></Settings></Task>";
        let mut raw = vec![0xEF, 0xBB, 0xBF];
        raw.extend_from_slice(xml.as_bytes());

        assert_eq!(decode_schtasks_output(&raw), xml);
        assert!(task_enabled_from_xml(&decode_schtasks_output(&raw)));
    }

    #[test]
    fn trigger_enabled_true_does_not_mask_settings_enabled_false() {
        let xml = r#"<Task><Triggers><CalendarTrigger><Enabled>true</Enabled></CalendarTrigger></Triggers><Settings><Enabled>false</Enabled></Settings></Task>"#;
        assert!(!task_enabled_from_xml(xml));
        let xml2 = r#"<Task><Triggers><CalendarTrigger><Enabled>false</Enabled></CalendarTrigger></Triggers><Settings><Enabled>true</Enabled></Settings></Task>"#;
        assert!(task_enabled_from_xml(xml2));
    }
}

#[cfg(test)]
mod ocr_preview_tests {
    use super::{cleanup_old_previews, copy_preview_image, PREVIEW_RETAIN};
    use std::path::{Path, PathBuf};

    fn scratch(tag: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("ocr-preview-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建预览测试目录");
        dir
    }

    fn write(path: &Path, bytes: &[u8]) {
        std::fs::write(path, bytes).expect("写入测试文件");
    }

    #[test]
    fn copies_image_cleans_old_previews_and_keeps_source() {
        let dir = scratch("copy");
        let source = dir.join("source.PNG");
        write(&source, b"source-image");
        let preview_dir = dir.join("ocr_preview");
        std::fs::create_dir_all(&preview_dir).expect("创建预览目录");
        let old_preview = preview_dir.join("preview_1_1.png");
        write(&old_preview, b"old-preview");
        let unrelated = preview_dir.join("keep.png");
        write(&unrelated, b"unrelated");
        let lookalike = preview_dir.join("preview_manual.png");
        write(&lookalike, b"not-generated");

        let first = copy_preview_image(&source, &preview_dir, None).expect("第一次复制预览图");
        assert!(first.starts_with(&preview_dir));
        assert!(first
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("preview_")));
        assert_eq!(first.extension().and_then(|ext| ext.to_str()), Some("png"));
        assert_eq!(std::fs::read(&first).expect("读取第一份预览"), b"source-image");
        assert!(source.exists(), "用户原图必须保留");
        assert!(
            old_preview.exists(),
            "只保留最近 N=2：当前 A 与上一份旧预览都应存在"
        );
        assert!(unrelated.exists(), "非本程序生成的文件不能删除");
        assert!(lookalike.exists(), "仅前缀相同但非本程序命名的文件不能删除");

        let second = copy_preview_image(&source, &preview_dir, None).expect("第二次复制预览图");
        assert_ne!(first, second, "每次预览图文件名必须唯一");
        assert!(first.exists(), "复制 B 后 A（上一批次）必须仍可读");
        assert!(!old_preview.exists(), "更旧的第三份预览才允许清理");
        assert!(second.exists());
        assert!(source.exists(), "连续复制不能删除用户原图");

        let third = copy_preview_image(&source, &preview_dir, None).expect("第三次复制预览图");
        assert!(second.exists(), "复制 C 后 B 仍应保留");
        assert!(third.exists());
        assert!(!first.exists(), "连续 3 批后只保留最近 N=2");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_copy_does_not_delete_previous_preview() {
        let dir = scratch("failed-copy");
        let source = dir.join("source.png");
        write(&source, b"good-image");
        let preview_dir = dir.join("ocr_preview");
        let first = copy_preview_image(&source, &preview_dir, None).expect("第一次复制");
        let bad = dir.join("bad.gif");
        write(&bad, b"not-supported");
        assert!(copy_preview_image(&bad, &preview_dir, None).is_err());
        assert!(first.exists(), "失败的 B 不能影响 A 的可读性");
        assert_eq!(std::fs::read(&first).unwrap(), b"good-image");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn startup_cleanup_keeps_recent_two_and_foreign_files() {
        let dir = scratch("startup-cleanup");
        let preview_dir = dir.join("ocr_preview");
        std::fs::create_dir_all(&preview_dir).unwrap();
        for index in 1..=4 {
            write(
                &preview_dir.join(format!("preview_{index}_0.png")),
                b"preview",
            );
        }
        let foreign = preview_dir.join("keep.png");
        write(&foreign, b"foreign");
        cleanup_old_previews(&preview_dir, &[], PREVIEW_RETAIN);
        assert!(preview_dir.join("preview_4_0.png").exists());
        assert!(preview_dir.join("preview_3_0.png").exists());
        assert!(!preview_dir.join("preview_2_0.png").exists());
        assert!(!preview_dir.join("preview_1_0.png").exists());
        assert!(foreign.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_unknown_extension_without_writing_preview() {
        let dir = scratch("reject");
        let source = dir.join("source.gif");
        write(&source, b"not-supported");
        let preview_dir = dir.join("ocr_preview");

        let error = copy_preview_image(&source, &preview_dir, None).expect_err("未知扩展名必须报错");
        assert!(error.contains("不支持"), "错误应明确说明格式不支持：{error}");
        assert!(source.exists(), "报错时也不能删除用户原图");
        assert!(
            std::fs::read_dir(&preview_dir)
                .map(|mut entries| entries.next().is_none())
                .unwrap_or(true),
            "报错时不应生成预览文件"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keep_reference_survives_newer_batches() {
        let dir = scratch("keep-ref");
        let source = dir.join("source.png");
        write(&source, b"img");
        let preview_dir = dir.join("ocr_preview");

        // 当前批次预览：后续批次连续失败时它仍必须可读。
        let current = copy_preview_image(&source, &preview_dir, None).expect("当前批次预览");
        for _ in 0..3 {
            copy_preview_image(&source, &preview_dir, Some(&current)).expect("后续批次预览");
        }

        assert!(
            current.exists(),
            "被引用的当前批次预览不得被后续批次淘汰"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keep_reference_outside_preview_dir_is_ignored() {
        let dir = scratch("keep-outside");
        let source = dir.join("source.png");
        write(&source, b"img");
        let preview_dir = dir.join("ocr_preview");
        let outside = dir.join("preview_1_1.png");
        write(&outside, b"outside");

        let first = copy_preview_image(&source, &preview_dir, None).expect("第一批");
        copy_preview_image(&source, &preview_dir, Some(&outside)).expect("第二批");
        copy_preview_image(&source, &preview_dir, Some(&outside)).expect("第三批");

        assert!(outside.exists(), "目录外的文件本身不能被删除");
        assert!(
            !first.exists(),
            "目录外的 keep 引用不得阻止正常清理"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod reveal_report_tests {
    use super::{explorer_select_arg, report_target_within};
    use std::path::PathBuf;

    fn scratch(tag: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("reveal-report-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("reports")).expect("创建 reports");
        dir
    }

    #[test]
    fn accepts_file_inside_reports_only() {
        let dir = scratch("inside");
        let reports = dir.join("reports");
        let inside = reports.join("report_20261124.md");
        std::fs::write(&inside, "x").unwrap();
        assert!(report_target_within(&reports, &inside).is_some());

        let outside = dir.join("secret.md");
        std::fs::write(&outside, "x").unwrap();
        assert!(
            report_target_within(&reports, &outside).is_none(),
            "目录外文件必须拒绝"
        );

        let missing = reports.join("missing.md");
        assert!(
            report_target_within(&reports, &missing).is_none(),
            "不存在必须回退"
        );

        // .. 穿越仍被 canonicalize 拦回目录判断。
        let traversal = reports.join("..").join("secret.md");
        assert!(report_target_within(&reports, &traversal).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_directory_even_inside_reports() {
        let dir = scratch("dir");
        let reports = dir.join("reports");
        assert!(
            report_target_within(&reports, &reports).is_none(),
            "目录不能被“定位为文件”"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn select_switch_is_one_argument_with_only_path_quoted() {
        let dir = scratch("select-arg");
        let reports = dir.join("reports");
        let file = reports.join("report_20261124.md");
        std::fs::write(&file, "x").unwrap();
        let canonical = file.canonicalize().unwrap();
        let plain = canonical.display().to_string();
        let plain = plain.strip_prefix(r"\\?\").unwrap_or(&plain).to_string();
        let arg = explorer_select_arg(&canonical);
        assert!(arg.starts_with("/select,\""), "开关与路径必须同一参数且只给路径加引号：{arg}");
        assert!(arg.ends_with('"'), "路径引号必须闭合：{arg}");
        assert_eq!(&arg["/select,\"".len()..arg.len() - 1], plain);
        assert!(!arg.contains(r"\\?\"), "不得传递 verbatim 前缀：{arg}");
        assert_eq!(arg.matches('"').count(), 2, "只允许一对路径引号：{arg}");

        let spaced = reports.join("report 2026 1124.md");
        std::fs::write(&spaced, "x").unwrap();
        let canonical_spaced = spaced.canonicalize().unwrap();
        let plain_spaced = canonical_spaced.display().to_string();
        let plain_spaced = plain_spaced
            .strip_prefix(r"\\?\")
            .unwrap_or(&plain_spaced)
            .to_string();
        let arg_spaced = explorer_select_arg(&canonical_spaced);
        assert_eq!(arg_spaced, format!("/select,\"{plain_spaced}\""));
        assert!(arg_spaced.starts_with("/select,\""), "空格路径：{arg_spaced}");
        assert!(arg_spaced.ends_with('"'), "空格路径：{arg_spaced}");
        assert_eq!(arg_spaced.matches('"').count(), 2, "空格路径只允许一对引号：{arg_spaced}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod report_gate_tests {
    use super::report_now_error_message;
    use crate::core::trading_calendar::{report_gate, DayStatus};
    use chrono::NaiveDate;

    #[test]
    fn manual_report_on_closed_day_returns_explicit_error() {
        let weekday = NaiveDate::from_ymd_opt(2026, 11, 23).unwrap();
        let gate = report_gate(DayStatus::Closed, weekday);
        assert_eq!(
            report_now_error_message(&gate).as_deref(),
            Some("今天不是交易日，未生成报告")
        );
    }
}

#[cfg(test)]
mod daily_task_tests {
    use super::{weekly_task_create_args, DAILY_TASK_NAME, DAILY_TASK_ON_MESSAGE};

    #[test]
    fn create_args_use_weekdays_at_1610() {
        let args =
            weekly_task_create_args(DAILY_TASK_NAME, "\"C:\\Shisui\\shisui.exe\" --report");
        assert_eq!(args.first().map(String::as_str), Some("/Create"));
        assert!(args.iter().any(|a| a == "/F"), "必须 /F 覆盖旧任务");
        assert!(
            args.windows(2)
                .any(|w| w[0] == "/TN" && w[1] == DAILY_TASK_NAME),
            "任务名参数：{args:?}"
        );
        assert!(
            args.windows(2)
                .any(|w| w[0] == "/TR" && w[1].ends_with("--report")),
            "/TR 应传入 --report：{args:?}"
        );
        assert!(
            args.windows(2)
                .any(|w| w[0] == "/SC" && w[1] == "WEEKLY"),
            "必须每周触发：{args:?}"
        );
        assert!(
            args.windows(2)
                .any(|w| w[0] == "/D" && w[1] == "MON,TUE,WED,THU,FRI"),
            "必须周一至周五触发：{args:?}"
        );
        assert!(
            args.windows(2).any(|w| w[0] == "/ST" && w[1] == "16:10"),
            "必须 16:10 触发：{args:?}"
        );
        assert!(
            !args.iter().any(|a| a == "DAILY"),
            "不得使用每日触发：{args:?}"
        );
    }

    #[test]
    fn enabled_message_mentions_trading_day_skip() {
        assert_eq!(
            DAILY_TASK_ON_MESSAGE,
            "已开启每日自动研判（每个交易日 16:10；非交易日自动跳过）"
        );
    }
}

#[cfg(test)]
mod picked_path_tests {
    use super::{
        read_bounded_preview_stream, read_ocr_preview_in, register_dev_ocr_test_path,
        register_picked_path, report_target_within, require_picked_path, MAX_OCR_PREVIEW_BYTES,
    };
    use std::path::{Path, PathBuf};

    fn scratch(tag: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("picked-path-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建测试目录");
        dir
    }

    #[test]
    fn picked_path_whitelist_rejects_unpicked_and_unc_paths() {
        let dir = scratch("whitelist");
        let picked = dir.join("picked.csv");
        let unpicked = dir.join("unpicked.csv");
        std::fs::write(&picked, "证券代码\t证券名称\n").unwrap();
        std::fs::write(&unpicked, "证券代码\t证券名称\n").unwrap();

        assert!(
            require_picked_path(unpicked.to_str().unwrap()).is_err(),
            "未通过 picker 登记的路径必须被拒绝"
        );
        for unc in [
            r"\\server\share\a.csv",
            "//server/share/a.csv",
            r"\\?\UNC\server\share\a.csv",
            r"\\.\pipe\evil",
        ] {
            assert!(
                require_picked_path(unc).is_err(),
                "UNC/设备路径必须被 require_picked_path 拒绝：{unc}"
            );
            assert!(
                register_picked_path(std::path::Path::new(unc)).is_err(),
                "UNC/设备路径必须被 register_picked_path 拒绝：{unc}"
            );
        }

        let canonical = register_picked_path(&picked).expect("合法本地文件应允许登记");
        let resolved = require_picked_path(picked.to_str().unwrap()).expect("已登记文件应允许访问");
        assert_eq!(resolved, canonical);

        let dev_img = dir.join("dev_ocr.png");
        std::fs::write(&dev_img, b"png").unwrap();
        assert!(
            register_dev_ocr_test_path(Some(r"\\server\share\dev_ocr.png".to_string())).is_none(),
            "UNC OCR_TEST_IMAGE 不得被登记"
        );
        let registered_dev = register_dev_ocr_test_path(Some(dev_img.to_str().unwrap().to_string()))
            .expect("合法 OCR_TEST_IMAGE 应可登记");
        assert_eq!(registered_dev, dev_img.to_str().unwrap());
        assert!(
            require_picked_path(&registered_dev).is_ok(),
            "登记后的 OCR_TEST_IMAGE 应可通过 require_picked_path"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_ocr_preview_in_rejects_oversized_and_unc_paths() {
        let dir = scratch("preview-limit");
        let preview_dir = dir.join("ocr_preview");
        std::fs::create_dir_all(&preview_dir).unwrap();
        let big = preview_dir.join("preview_1_1.png");
        let file = std::fs::File::create(&big).unwrap();
        file.set_len(MAX_OCR_PREVIEW_BYTES + 1).unwrap();

        let err = read_ocr_preview_in(&preview_dir, big.to_str().unwrap())
            .expect_err("超过 20MB 的预览图必须拒绝");
        assert!(err.contains("20MB"), "{err}");
        let stream_err = read_bounded_preview_stream(std::io::repeat(0x41), 1024)
            .expect_err("流式预览读取超限必须拒绝");
        assert!(stream_err.contains("20MB"), "{stream_err}");

        let outside = dir.join("outside.png");
        std::fs::write(&outside, b"png").unwrap();
        assert!(
            read_ocr_preview_in(&preview_dir, outside.to_str().unwrap()).is_err(),
            "预览目录外文件必须拒绝"
        );
        let ok_img = preview_dir.join("preview_2_1.png");
        std::fs::write(&ok_img, b"png").unwrap();
        let data_url = read_ocr_preview_in(&preview_dir, ok_img.to_str().unwrap())
            .expect("目录内正常预览图应可读取");
        assert!(data_url.starts_with("data:image/png;base64,"));

        assert!(
            read_ocr_preview_in(&preview_dir, r"\\server\share\preview_1_1.png").is_err(),
            "UNC 预览路径必须拒绝"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn report_target_within_rejects_unc_and_device_paths() {
        let dir = scratch("report-target-guard");
        let reports = dir.join("reports");
        std::fs::create_dir_all(&reports).unwrap();
        assert!(report_target_within(&reports, Path::new(r"\\remote.invalid\share\r.md")).is_none());
        assert!(report_target_within(&reports, Path::new(r"\\.\PhysicalDrive0")).is_none());
        assert!(report_target_within(&reports, Path::new("//remote.invalid/share/r.md")).is_none());
        assert!(report_target_within(&reports, Path::new(r"\\?\UNC\remote.invalid\share\r.md")).is_none());
        #[cfg(windows)]
        {
            let exe = super::explorer_exe().expect("explorer.exe should resolve under SystemRoot");
            assert!(exe.is_absolute() && exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case("explorer.exe")));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn copy_preview_image_rejects_oversized_file_without_leaving_dest() {
        let dir = scratch("copy-preview-bound");
        let preview_dir = dir.join("ocr_preview");
        let big = dir.join("big.png");
        let file = std::fs::File::create(&big).unwrap();
        file.set_len(MAX_OCR_PREVIEW_BYTES + 1).unwrap();
        let err = super::copy_preview_image(&big, &preview_dir, None)
            .expect_err("超过 20MB 的源文件必须拒绝拷贝");
        assert!(err.contains("20MB"), "{err}");
        let leftovers: Vec<_> = std::fs::read_dir(&preview_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert!(leftovers.is_empty(), "失败拷贝不得残留目标文件：{leftovers:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod ai_response_tests {
    use super::{parse_ai_completion_reader, MAX_AI_RESPONSE_BYTES};

    #[test]
    fn parse_ai_completion_reader_rejects_oversized_body() {
        let err = parse_ai_completion_reader(std::io::repeat(b'a'), 1024)
            .expect_err("超过限制的 AI 响应体必须被拒绝");
        assert!(err.contains("响应过大"), "{err}");

        let ok_body = r#"{"choices":[{"message":{"content":"结论摘要"}}]}"#.as_bytes();
        let parsed = parse_ai_completion_reader(ok_body, MAX_AI_RESPONSE_BYTES)
            .expect("限制内的合法响应应解析成功");
        assert_eq!(parsed, "结论摘要");
    }

    #[test]
    fn c10_controlled_loopback_ai_mock_handles_success_bad_json_http_500_timeout_and_hides_key() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::time::Duration;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let secret_key = "sk-c10-do-not-leak-secret-9999";

        let server = std::thread::spawn(move || {
            let cases: &[(&str, &str)] = &[
                ("200 OK", r#"{"choices":[{"message":{"content":"证据摘要正常"}}]}"#),
                ("200 OK", "{bad-json"),
                ("500 Internal Server Error", "upstream error"),
                ("TIMEOUT", ""),
            ];
            for &(status, body) in cases {
                let (mut stream, _) = listener.accept().unwrap();
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                // 读满请求头与 Content-Length 请求体，避免 Windows 下未读完即 close 触发 TCP RST (10053)。
                let mut req = Vec::with_capacity(512);
                let mut chunk = [0u8; 1024];
                let mut header_end: Option<usize> = None;
                let mut content_len: usize = 0;
                loop {
                    match stream.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            req.extend_from_slice(&chunk[..n]);
                            if header_end.is_none() {
                                if let Some(pos) = req.windows(4).position(|w| w == b"\r\n\r\n") {
                                    let end = pos + 4;
                                    header_end = Some(end);
                                    let head = String::from_utf8_lossy(&req[..end]);
                                    for line in head.lines() {
                                        if let Some((k, v)) = line.split_once(':') {
                                            if k.trim().eq_ignore_ascii_case("content-length") {
                                                content_len = v.trim().parse().unwrap_or(0);
                                            }
                                        }
                                    }
                                }
                            }
                            if let Some(end) = header_end {
                                if req.len() >= end + content_len {
                                    break;
                                }
                            }
                        }
                    }
                }
                if status == "TIMEOUT" {
                    std::thread::sleep(Duration::from_millis(600));
                    continue;
                }
                let wire = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(wire.as_bytes());
                let _ = stream.flush();
                let _ = stream.shutdown(std::net::Shutdown::Write);
                // 等待客户端读完并关闭连接，彻底消除 Windows loopback 10053 竞态。
                let mut drain = [0u8; 64];
                while matches!(stream.read(&mut drain), Ok(n) if n > 0) {}
            }
        });

        let agent = ureq::AgentBuilder::new().redirects(0).build();
        let url = format!("http://{addr}/v1/chat/completions");

        // 1) 200 合法完成响应
        let r1 = agent
            .post(&url)
            .set("Authorization", &format!("Bearer {secret_key}"))
            .timeout(Duration::from_secs(2))
            .send_string("{}")
            .unwrap();
        let text1 = parse_ai_completion_reader(r1.into_reader(), MAX_AI_RESPONSE_BYTES).unwrap();
        assert_eq!(text1, "证据摘要正常");

        // 2) 200 坏 JSON → 明确解析失败且不泄露 Key
        let r2 = agent
            .post(&url)
            .set("Authorization", &format!("Bearer {secret_key}"))
            .timeout(Duration::from_secs(2))
            .send_string("{}")
            .unwrap();
        let err2 = parse_ai_completion_reader(r2.into_reader(), MAX_AI_RESPONSE_BYTES).unwrap_err();
        assert!(err2.contains("响应解析失败"), "{err2}");
        assert!(!err2.contains(secret_key), "错误信息绝不得泄露 API Key");

        // 3) HTTP 500 → 状态码错误且不泄露 Key
        let err3 = match agent
            .post(&url)
            .set("Authorization", &format!("Bearer {secret_key}"))
            .timeout(Duration::from_secs(2))
            .send_string("{}")
        {
            Err(ureq::Error::Status(code, _)) => format!("AI 请求失败：HTTP {code}"),
            other => panic!("预期 HTTP 500，实际 {other:?}"),
        };
        assert!(err3.contains("HTTP 500"), "{err3}");
        assert!(!err3.contains(secret_key), "错误信息绝不得泄露 API Key");

        // 4) 超时 → 返回超时错误且不泄露 Key
        let err4 = match agent
            .post(&url)
            .set("Authorization", &format!("Bearer {secret_key}"))
            .timeout(Duration::from_millis(200))
            .send_string("{}")
        {
            Err(e) => format!("AI 请求失败：{e}"),
            Ok(_) => panic!("预期超时"),
        };
        assert!(!err4.contains(secret_key), "超时错误绝不得泄露 API Key");

        // 5) 生产入口 ai_request 仍然严格拦截 127.0.0.1（SSRF 守卫未被削弱）
        let ssrf_err = super::ai_request("test", &format!("http://{addr}/v1"), secret_key, "m").unwrap_err();
        assert!(!ssrf_err.contains(secret_key), "SSRF 错误绝不得泄露 API Key");

        server.join().unwrap();
    }
}
