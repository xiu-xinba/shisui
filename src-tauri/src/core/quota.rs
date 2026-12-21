//! AI 套餐额度聚合：读取本机凭据，调用各厂商官方用量接口。
//! 只在本机读取与展示：凭据只会发往它所属厂商的官方接口；AI 设置里的 Key 仅在 base_url
//! 确实指向 OpenCode 时才发给 OpenCode，其他服务商的 Key 不会被误发。
use serde::Serialize;
use serde_json::Value;
use std::io::Read;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const MAX_RESPONSE_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Clone, Debug, Serialize)]
pub struct QuotaWindow {
    pub label: String,
    pub used_pct: f64,
    pub remaining_pct: f64,
    pub reset_text: Option<String>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct QuotaCard {
    pub id: String,
    pub name: String,
    pub plan: String,
    pub status: String, // ok / warn / error / empty
    pub status_text: String,
    pub windows: Vec<QuotaWindow>,
    pub note: Option<String>,
    pub account: Option<String>,
    pub source: String,
    pub updated_at: i64,
}

type CardMeta = (&'static str, &'static str, &'static str, &'static str);
const OPENCODE_META: CardMeta = ("opencode_go", "OpenCode Go", "Go 套餐", "AI 设置 Key");
const CODEX_META: CardMeta = ("codex", "Codex", "ChatGPT", "本机 Codex 登录");
const COPILOT_META: CardMeta = ("copilot", "GitHub Copilot", "Copilot", "本机 CC Switch 登录");
const CLAUDE_META: CardMeta = ("claude", "Claude Code", "Claude", "本机 Claude 登录");

pub fn fetch_quotas() -> Vec<QuotaCard> {
    fetch_quotas_with_override(crate::core::store::data_dir_overridden())
}

pub fn fetch_quotas_with_override(overridden: bool) -> Vec<QuotaCard> {
    fetch_quotas_with(overridden, opencode_card)
}

fn fetch_quotas_with(
    overridden: bool,
    opencode_fn: impl FnOnce() -> QuotaCard + Send,
) -> Vec<QuotaCard> {
    // 四张卡片并行请求；输出顺序保持 opencode / codex / copilot / claude。
    let (opencode, codex, copilot, claude) = std::thread::scope(|s| {
        let opencode = s.spawn(opencode_fn);
        let codex = s.spawn(move || codex_card_with_override(overridden));
        let copilot = s.spawn(move || copilot_card_with_override(overridden));
        let claude = s.spawn(move || claude_card_with_override(overridden));
        (
            join_card(opencode, OPENCODE_META),
            join_card(codex, CODEX_META),
            join_card(copilot, COPILOT_META),
            join_card(claude, CLAUDE_META),
        )
    });
    vec![opencode, codex, copilot, claude]
}

fn join_card(handle: std::thread::ScopedJoinHandle<'_, QuotaCard>, meta: CardMeta) -> QuotaCard {
    match handle.join() {
        Ok(card) => card,
        Err(_) => {
            let mut card = base_meta(meta);
            card.status = "error".to_string();
            card.status_text = "查询异常".to_string();
            card.note = Some("后台额度查询线程异常退出".to_string());
            card
        }
    }
}

fn base_meta(meta: CardMeta) -> QuotaCard {
    base(meta.0, meta.1, meta.2, meta.3)
}

fn skip_isolated_card(card: &mut QuotaCard) {
    empty_card(
        card,
        "隔离模式已跳过",
        "使用 --data-dir 隔离运行时不读取宿主机本机凭据目录",
    );
}

fn base(id: &str, name: &str, plan: &str, source: &str) -> QuotaCard {
    QuotaCard {
        id: id.to_string(),
        name: name.to_string(),
        plan: plan.to_string(),
        status: "ok".to_string(),
        status_text: "正常".to_string(),
        windows: Vec::new(),
        note: None,
        account: None,
        source: source.to_string(),
        updated_at: now_secs(),
    }
}

fn empty_card(card: &mut QuotaCard, text: &str, note: &str) {
    card.status = "empty".to_string();
    card.status_text = text.to_string();
    card.note = Some(note.to_string());
}

fn apply_status(card: &mut QuotaCard) {
    if card.windows.is_empty() {
        card.status = "error".to_string();
        card.status_text = "无额度数据".to_string();
        return;
    }
    let min = card
        .windows
        .iter()
        .map(|w| w.remaining_pct)
        .fold(100.0_f64, f64::min);
    if min <= 0.0 {
        card.status = "error".to_string();
        card.status_text = "已用完".to_string();
    } else if min < 10.0 {
        card.status = "warn".to_string();
        card.status_text = format!("仅剩 {:.0}%", min);
    } else {
        card.status = "ok".to_string();
        card.status_text = "正常".to_string();
    }
}

fn window(label: &str, used: f64, reset: Option<i64>, detail: Option<String>) -> QuotaWindow {
    let used = used.clamp(0.0, 100.0);
    QuotaWindow {
        label: label.to_string(),
        used_pct: used,
        remaining_pct: (100.0 - used).max(0.0),
        reset_text: reset.map(reset_label),
        detail,
    }
}

// ---------- HTTP ----------

fn quota_agent() -> ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT
        .get_or_init(|| {
            ureq::AgentBuilder::new()
                .resolver(crate::core::ai_endpoint::SafeResolver)
                .redirects(0)
                .build()
        })
        .clone()
}

fn http_get(url: &str, headers: &[(&str, String)]) -> Result<(u16, String), String> {
    let target = crate::core::ai_endpoint::validate_ai_target(url, !headers.is_empty())?;
    let mut req = quota_agent()
        .get(&target)
        .timeout(Duration::from_secs(20))
        .set("User-Agent", UA);
    for (k, v) in headers {
        req = req.set(k, v.as_str());
    }
    match req.call() {
        Ok(resp) => {
            let status = resp.status();
            let raw = read_body_limited(resp.into_reader(), MAX_RESPONSE_BYTES)?;
            Ok((status, String::from_utf8_lossy(&raw).into_owned()))
        }
        Err(ureq::Error::Status(code, resp)) => {
            let raw = read_body_limited(resp.into_reader(), MAX_RESPONSE_BYTES)?;
            Ok((code, String::from_utf8_lossy(&raw).into_owned()))
        }
        Err(e) => Err(format!("{e}")),
    }
}

/// 限制响应体大小：超限返回明确错误，不得静默截断。
fn read_body_limited<R: Read>(reader: R, limit: u64) -> Result<Vec<u8>, String> {
    let mut raw = Vec::new();
    reader
        .take(limit + 1)
        .read_to_end(&mut raw)
        .map_err(|e| format!("读取响应失败：{e}"))?;
    if raw.len() as u64 > limit {
        return Err("响应过大，已中止".to_string());
    }
    Ok(raw)
}

fn json(body: &str) -> Result<Value, String> {
    serde_json::from_str(body).map_err(|e| format!("响应解析失败：{e}"))
}

fn body_note(body: &str) -> String {
    body.chars().take(160).collect::<String>().replace('\n', " ")
}

// ---------- 时间 ----------

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 解析 ISO 8601 / RFC 3339 时间；解析失败返回 None。
fn parse_iso_epoch(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s.trim())
        .ok()
        .map(|dt| dt.timestamp())
}

fn reset_label(ts: i64) -> String {
    let delta = ts - now_secs();
    if delta <= 0 {
        return "即将重置".to_string();
    }
    if delta < 3600 {
        format!("{} 分钟后重置", (delta + 59) / 60)
    } else if delta < 86400 {
        format!("{} 小时 {} 分后重置", delta / 3600, (delta % 3600) / 60)
    } else {
        format!("{} 天 {} 小时后重置", delta / 86400, (delta % 86400) / 3600)
    }
}

fn mask_email(email: &str) -> String {
    match email.split_once('@') {
        Some((local, domain)) => {
            let head: String = local.chars().take(3).collect();
            format!("{head}***@{domain}")
        }
        None => mask_github_login(email),
    }
}

fn mask_github_login(login: &str) -> String {
    let chars: Vec<char> = login.trim().chars().collect();
    match chars.len() {
        0 => String::new(),
        1 => "*".to_string(),
        2 => format!("{}*", chars[0]),
        3..=5 => format!("{}***{}", chars[0], chars[chars.len() - 1]),
        n => {
            let head: String = chars[..2].iter().collect();
            let tail: String = chars[n - 2..].iter().collect();
            format!("{head}***{tail}")
        }
    }
}

// ---------- OpenCode Go ----------

/// 判断配置的 base_url 是否确实指向 OpenCode：HTTPS + host 精确匹配。
///
/// 只接受 `https://opencode.ai` 与 `https://www.opencode.ai`（host 大小写不敏感），
/// 允许带端口、路径、查询参数。`https://evilopencode.ai`、`https://opencode.ai.evil.com`、
/// `https://opencode.ai@evil.com`（真实 host 是 evil.com）等统一拒绝。
fn is_opencode_base_url(base_url: &str) -> bool {
    let s = base_url.trim();
    let Some((scheme, rest)) = s.split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("https") {
        return false;
    }
    // authority 到第一个路径 / 查询 / 片段分隔符为止。
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    // 带 userinfo（@）的一律拒绝：这种写法的 host 未必是字面上的那个域名。
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    if let Some(port) = port {
        if port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
    }
    // 精确比较，不用 contains / ends_with，避免被包含该串的其他域名绕过。
    host.eq_ignore_ascii_case("opencode.ai") || host.eq_ignore_ascii_case("www.opencode.ai")
}

fn opencode_card() -> QuotaCard {
    // 1.3.13：OpenCode 卡跟随当前档案（ai_config.json v2 多档案）。
    let provider = super::ai_providers::active_or_default();
    opencode_card_with(&provider.base_url, &provider.api_key)
}

/// 只有 Key 非空且 base_url 确实指向 OpenCode 时才会发请求。
fn opencode_card_with(base_url: &str, key: &str) -> QuotaCard {
    let mut card = base_meta(OPENCODE_META);
    if key.trim().is_empty() {
        empty_card(
            &mut card,
            "未配置 AI Key",
            "在「设置」填写 OpenAI 兼容 API Key 后自动读取",
        );
        return card;
    }
    // 判断在构造 Authorization 之前完成：不是 OpenCode 就直接返回，
    // 既不构造 header 也不调用 http_get，Key 不会离开本机。
    if !is_opencode_base_url(base_url) {
        empty_card(
            &mut card,
            "非 OpenCode 配置",
            "当前 base_url 未指向 OpenCode（需为 https://opencode.ai 或 https://www.opencode.ai）；为避免把其他服务商的 Key 发给 OpenCode，已跳过额度查询；未发送任何请求",
        );
        return card;
    }

    let key = key.trim();
    let headers = vec![
        ("Authorization", format!("Bearer {key}")),
        ("Accept", "application/json".to_string()),
    ];
    match http_get("https://opencode.ai/zen/go/v1/usage", &headers) {
        Ok((200, body)) => match json(&body) {
            Ok(v) => {
                let usage = &v["usage"];
                for (k, label) in [
                    ("rolling", "5 小时"),
                    ("weekly", "本周"),
                    ("monthly", "本月"),
                ] {
                    let w = &usage[k];
                    if let Some(pct) = w["percent"].as_f64() {
                        let reset = w["resetsAt"].as_str().and_then(parse_iso_epoch);
                        card.windows.push(window(label, pct, reset, None));
                    }
                }
                card.note = Some("端点只回传百分比，不回传金额".to_string());
                apply_status(&mut card);
            }
            Err(e) => {
                card.status = "error".to_string();
                card.status_text = "响应格式异常".to_string();
                card.note = Some(e);
            }
        },
        Ok((403, _)) => {
            card.status = "error".to_string();
            card.status_text = "未订阅 Go".to_string();
            card.note = Some("Key 有效，但当前 workspace 没有 OpenCode Go 订阅".to_string());
        }
        Ok((401, _)) => {
            card.status = "error".to_string();
            card.status_text = "Key 无效".to_string();
            card.note = Some("请检查「设置」中的 API Key".to_string());
        }
        Ok((code, body)) => {
            card.status = "error".to_string();
            card.status_text = format!("HTTP {code}");
            card.note = Some(body_note(&body));
        }
        Err(e) => {
            card.status = "error".to_string();
            card.status_text = "网络错误".to_string();
            card.note = Some(e);
        }
    }
    card
}

// ---------- Codex / ChatGPT ----------

fn home_dir() -> PathBuf {
    std::env::var("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
}

fn codex_card_with_override(overridden: bool) -> QuotaCard {
    let mut card = base_meta(CODEX_META);
    if overridden {
        skip_isolated_card(&mut card);
        return card;
    }
    let dir = std::env::var("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home_dir().join(".codex"));
    let auth: Value = match std::fs::read_to_string(dir.join("auth.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
    {
        Some(v) => v,
        None => {
            empty_card(
                &mut card,
                "未检测到登录",
                "在终端运行 codex 并完成登录后自动读取",
            );
            return card;
        }
    };
    let token = auth["tokens"]["access_token"].as_str().unwrap_or("");
    let account_id = auth["tokens"]["account_id"].as_str();
    if token.is_empty() {
        empty_card(
            &mut card,
            "未检测到登录",
            "在终端运行 codex 并完成登录后自动读取",
        );
        return card;
    }

    let mut headers = vec![
        ("Authorization", format!("Bearer {token}")),
        ("User-Agent", "codex-cli".to_string()),
        ("Accept", "application/json".to_string()),
        ("OpenAI-Beta", "codex-1".to_string()),
    ];
    if let Some(id) = account_id {
        headers.push(("ChatGPT-Account-Id", id.to_string()));
    }

    match http_get("https://chatgpt.com/backend-api/wham/usage", &headers) {
        Ok((200, body)) => match json(&body) {
            Ok(v) => {
                let plan = v["plan_type"].as_str().unwrap_or("");
                card.plan = match plan {
                    "plus" => "ChatGPT Plus",
                    "pro" => "ChatGPT Pro",
                    "team" => "ChatGPT Team",
                    "business" => "ChatGPT Business",
                    "free" => "ChatGPT Free",
                    _ => "ChatGPT",
                }
                .to_string();
                if let Some(email) = v["email"].as_str() {
                    card.account = Some(mask_email(email));
                }
                let rl = &v["rate_limit"];
                for (w, fallback) in [
                    (&rl["primary_window"], "5 小时"),
                    (&rl["secondary_window"], "7 天"),
                ] {
                    let Some(used) = w["used_percent"].as_f64() else {
                        continue;
                    };
                    let label = match w["limit_window_seconds"].as_i64() {
                        Some(18000) => "5 小时",
                        Some(604800) => "7 天",
                        Some(2592000) => "30 天",
                        _ => fallback,
                    };
                    let reset = w["reset_at"]
                        .as_i64()
                        .or_else(|| w["reset_after_seconds"].as_i64().map(|s| now_secs() + s));
                    card.windows.push(window(label, used, reset, None));
                }
                let credits = v["credits"]["balance"].as_str().unwrap_or("0");
                let reset_credits = v["rate_limit_reset_credits"]["available_count"]
                    .as_i64()
                    .unwrap_or(0);
                let mut notes = Vec::new();
                if credits != "0" && !credits.is_empty() {
                    notes.push(format!("Credits 余额 {credits}"));
                }
                if reset_credits > 0 {
                    notes.push(format!("限额重置券 {reset_credits} 张"));
                }
                if !notes.is_empty() {
                    card.note = Some(notes.join(" · "));
                }
                apply_status(&mut card);
            }
            Err(e) => {
                card.status = "error".to_string();
                card.status_text = "响应格式异常".to_string();
                card.note = Some(e);
            }
        },
        Ok((401, _)) | Ok((403, _)) => {
            card.status = "error".to_string();
            card.status_text = "登录已过期".to_string();
            card.note = Some("请重新运行 codex 登录".to_string());
        }
        Ok((code, body)) => {
            card.status = "error".to_string();
            card.status_text = format!("HTTP {code}");
            card.note = Some(body_note(&body));
        }
        Err(e) => {
            card.status = "error".to_string();
            card.status_text = "网络错误".to_string();
            card.note = Some(e);
        }
    }
    card
}

// ---------- GitHub Copilot ----------

fn copilot_card_with_override(overridden: bool) -> QuotaCard {
    let mut card = base_meta(COPILOT_META);
    if overridden {
        skip_isolated_card(&mut card);
        return card;
    }
    let path = home_dir().join(".cc-switch").join("copilot_auth.json");
    let auth: Value = match std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
    {
        Some(v) => v,
        None => {
            empty_card(
                &mut card,
                "未检测到登录",
                "在 CC Switch 登录 GitHub 后自动读取",
            );
            return card;
        }
    };
    let default_id = auth["default_account_id"]
        .as_u64()
        .map(|n| n.to_string())
        .or_else(|| auth["default_account_id"].as_str().map(|s| s.to_string()))
        .unwrap_or_default();
    let account = &auth["accounts"][&default_id];
    let token = account["github_token"].as_str().unwrap_or("");
    if token.is_empty() {
        empty_card(
            &mut card,
            "未检测到登录",
            "在 CC Switch 登录 GitHub 后自动读取",
        );
        return card;
    }
    if let Some(login) = account["user"]["login"].as_str() {
        let masked = mask_github_login(login);
        if !masked.is_empty() {
            card.account = Some(masked);
        }
    }

    let headers = vec![
        ("Authorization", format!("token {token}")),
        ("Content-Type", "application/json".to_string()),
        ("editor-version", "vscode/1.110.1".to_string()),
        ("editor-plugin-version", "copilot-chat/0.38.2".to_string()),
        ("user-agent", "GitHubCopilotChat/0.38.2".to_string()),
        ("x-github-api-version", "2025-10-01".to_string()),
    ];
    match http_get("https://api.github.com/copilot_internal/user", &headers) {
        Ok((200, body)) => match json(&body) {
            Ok(v) => {
                let sku = v["access_type_sku"].as_str().unwrap_or("");
                let is_free = sku.contains("free");
                card.plan = if is_free {
                    "Copilot Free".to_string()
                } else {
                    match v["copilot_plan"].as_str().unwrap_or("individual") {
                        "business" => "Copilot Business",
                        "enterprise" => "Copilot Enterprise",
                        _ => "Copilot Individual",
                    }
                    .to_string()
                };
                let reset_date = v["quota_reset_date"].as_str().unwrap_or("");
                let reset_text = if reset_date.is_empty() {
                    None
                } else {
                    Some(format!("{reset_date} 重置"))
                };
                if let Some(snapshots) = v["quota_snapshots"].as_object() {
                    for (key, s) in snapshots {
                        let unlimited = s["unlimited"].as_bool().unwrap_or(false);
                        let remaining_opt = s["percent_remaining"].as_f64().filter(|v| v.is_finite());
                        let count = s["quota_remaining"].as_f64().unwrap_or(0.0);
                        if is_free && key == "premium_interactions" && count <= 0.0 {
                            continue;
                        }
                        let label = match key.as_str() {
                            "premium_interactions" => "Premium 请求",
                            "chat" => "Chat",
                            "completions" => "代码补全",
                            other => other,
                        };
                        let detail = if unlimited {
                            "无限".to_string()
                        } else {
                            format!("剩余 {count:.0}")
                        };
                        let mut w = if unlimited {
                            let used = remaining_opt.map(|r| 100.0 - r).unwrap_or(0.0);
                            let mut item = window(label, used, None, Some(detail));
                            item.remaining_pct = remaining_opt.unwrap_or(100.0);
                            item
                        } else {
                            let remaining = remaining_opt.unwrap_or(0.0);
                            window(label, 100.0 - remaining, None, Some(detail))
                        };
                        w.reset_text = reset_text.clone();
                        card.windows.push(w);
                    }
                }
                apply_status(&mut card);
            }
            Err(e) => {
                card.status = "error".to_string();
                card.status_text = "响应格式异常".to_string();
                card.note = Some(e);
            }
        },
        Ok((401, _)) => {
            card.status = "error".to_string();
            card.status_text = "GitHub 登录失效".to_string();
            card.note = Some("请在 CC Switch 重新登录 GitHub".to_string());
        }
        Ok((code, body)) => {
            card.status = "error".to_string();
            card.status_text = format!("HTTP {code}");
            card.note = Some(body_note(&body));
        }
        Err(e) => {
            card.status = "error".to_string();
            card.status_text = "网络错误".to_string();
            card.note = Some(e);
        }
    }
    card
}

// ---------- Claude Code ----------

fn claude_card_with_override(overridden: bool) -> QuotaCard {
    let mut card = base_meta(CLAUDE_META);
    if overridden {
        skip_isolated_card(&mut card);
        return card;
    }
    let dir = std::env::var("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home_dir().join(".claude"));
    let creds: Value = match std::fs::read_to_string(dir.join(".credentials.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
    {
        Some(v) => v,
        None => {
            empty_card(
                &mut card,
                "未检测到登录",
                "在 Claude Code 登录后自动读取（Windows 凭据管理器中的登录暂不支持）",
            );
            return card;
        }
    };
    let token = creds["claudeAiOauth"]["accessToken"].as_str().unwrap_or("");
    if token.is_empty() {
        empty_card(
            &mut card,
            "未检测到登录",
            "在 Claude Code 登录后自动读取",
        );
        return card;
    }
    card.plan = match creds["claudeAiOauth"]["subscriptionType"]
        .as_str()
        .unwrap_or("")
    {
        "max" => "Claude Max",
        "pro" => "Claude Pro",
        other if !other.is_empty() => other,
        _ => "Claude",
    }
    .to_string();

    let headers = vec![
        ("Authorization", format!("Bearer {token}")),
        ("anthropic-beta", "oauth-2025-04-20".to_string()),
        ("Accept", "application/json".to_string()),
    ];
    match http_get("https://api.anthropic.com/api/oauth/usage", &headers) {
        Ok((200, body)) => match json(&body) {
            Ok(v) => {
                for (k, label) in [
                    ("five_hour", "5 小时"),
                    ("seven_day", "7 天"),
                    ("seven_day_opus", "7 天 Opus"),
                    ("seven_day_sonnet", "7 天 Sonnet"),
                ] {
                    let w = &v[k];
                    if let Some(used) = w["utilization"].as_f64() {
                        let reset = w["resets_at"].as_str().and_then(parse_iso_epoch);
                        card.windows.push(window(label, used, reset, None));
                    }
                }
                apply_status(&mut card);
            }
            Err(e) => {
                card.status = "error".to_string();
                card.status_text = "响应格式异常".to_string();
                card.note = Some(e);
            }
        },
        Ok((401, _)) | Ok((403, _)) => {
            card.status = "error".to_string();
            card.status_text = "登录已过期".to_string();
            card.note = Some("请重新登录 Claude Code".to_string());
        }
        Ok((code, body)) => {
            card.status = "error".to_string();
            card.status_text = format!("HTTP {code}");
            card.note = Some(body_note(&body));
        }
        Err(e) => {
            card.status = "error".to_string();
            card.status_text = "网络错误".to_string();
            card.note = Some(e);
        }
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_iso_epoch_accepts_z_and_offsets() {
        let z = parse_iso_epoch("2026-11-15T08:54:14.000Z");
        let offset = parse_iso_epoch("2026-11-15T16:54:14+08:00");
        assert_eq!(z, Some(1_794_732_854));
        assert_eq!(offset, z);
        assert_eq!(parse_iso_epoch("not-a-date"), None);
    }

    /// 真 OpenCode 配置：HTTPS、host 精确匹配（大小写不敏感），允许端口/路径/结尾斜杠。
    #[test]
    fn accepts_opencode_base_urls() {
        for url in [
            "https://opencode.ai/zen/go/v1",
            "https://opencode.ai/zen/go/v1/",
            "HTTPS://OPENCODE.AI/zen/go/v1",
            "https://opencode.ai:443/zen/go/v1",
            "https://www.opencode.ai/zen/go/v1",
            "https://opencode.ai",
            "  https://opencode.ai/zen/go/v1  ",
        ] {
            assert!(is_opencode_base_url(url), "应接受：{url}");
        }
    }

    /// 其他服务商、明文 HTTP、伪装域名、userinfo 伪装与非 URL 一律拒绝。
    #[test]
    fn rejects_other_base_urls() {
        for url in [
            "",
            "   ",
            "opencode.ai/zen/go/v1",
            "http://opencode.ai/zen/go/v1",
            "https://api.deepseek.com/v1",
            "https://api.openai.com/v1",
            "https://evilopencode.ai/zen/go/v1",
            "https://opencode.ai.evil.com/zen/go/v1",
            "https://opencode.ai@evil.com/zen/go/v1",
            "https://opencode.ai:abc/zen/go/v1",
            "https://opencode.ai:/zen/go/v1",
            "https://opencode.ai.evil.com",
            "ftp://opencode.ai/zen/go/v1",
            "不是 URL",
        ] {
            assert!(!is_opencode_base_url(url), "应拒绝：{url}");
        }
    }

    /// 非 OpenCode 的 base_url + 非空 Key：不构造请求、不携带 Key，note 明确说明未发送。
    #[test]
    fn non_opencode_config_never_sends_key() {
        let card = opencode_card_with("https://api.deepseek.com/v1", "sk-test");
        assert_eq!(card.status, "empty");
        assert_eq!(card.status_text, "非 OpenCode 配置");
        assert!(card.windows.is_empty(), "不应有额度窗口");
        let note = card.note.unwrap_or_default();
        assert!(note.contains("未发送"), "note 应说明未发送：{note}");
        assert!(note.contains("跳过"), "note 应说明已跳过：{note}");
        assert!(!note.contains("sk-test"), "note 不得出现 Key：{note}");
    }

    /// OpenCode 配置但 Key 为空：保持原有“未配置 AI Key”，同样不发请求。
    #[test]
    fn empty_key_on_opencode_reports_missing_key() {
        let card = opencode_card_with("https://opencode.ai/zen/go/v1", "");
        assert_eq!(card.status, "empty");
        assert_eq!(card.status_text, "未配置 AI Key");
        assert!(card.windows.is_empty());
        let note = card.note.unwrap_or_default();
        assert!(!note.contains("未发送"), "空 Key 应走原有文案：{note}");
    }

    /// --data-dir 隔离模式下，不读取宿主机 ~/.codex / ~/.cc-switch / ~/.claude 凭据目录。
    #[test]
    fn overridden_data_dir_skips_host_home_cli_cards() {
        let cards = fetch_quotas_with(true, || opencode_card_with("https://api.deepseek.com/v1", ""));
        let ids: Vec<&str> = cards.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["opencode_go", "codex", "copilot", "claude"]);
        assert_eq!(cards[0].status, "empty");
        assert_eq!(cards[0].status_text, "未配置 AI Key");
        for card in &cards[1..] {
            assert_eq!(card.status, "empty", "{} 状态应为 empty", card.id);
            assert_eq!(card.status_text, "隔离模式已跳过", "{}", card.id);
            assert_eq!(
                card.note.as_deref(),
                Some("使用 --data-dir 隔离运行时不读取宿主机本机凭据目录"),
                "{}",
                card.id
            );
            assert!(card.windows.is_empty(), "{}", card.id);
            assert!(card.account.is_none(), "{}", card.id);
        }
    }

    #[test]
    fn fetch_quotas_turns_panicking_worker_into_error_card() {
        let cards = fetch_quotas_with(true, || panic!("simulated worker panic"));
        assert_eq!(cards.len(), 4);
        assert_eq!(cards[0].id, "opencode_go");
        assert_eq!(cards[0].status, "error");
        assert_eq!(cards[0].status_text, "查询异常");
        assert_eq!(cards[0].note.as_deref(), Some("后台额度查询线程异常退出"));
        for card in &cards[1..] {
            assert_eq!(card.status, "empty");
            assert_eq!(card.status_text, "隔离模式已跳过");
        }
    }

    #[test]
    fn mask_github_login_hides_middle_chars() {
        assert_eq!(mask_github_login(""), "");
        assert_eq!(mask_github_login("a"), "*");
        assert_eq!(mask_github_login("ab"), "a*");
        assert_eq!(mask_github_login("abc"), "a***c");
        assert_eq!(mask_github_login("abcd"), "a***d");
        assert_eq!(mask_github_login("alice"), "a***e");
        assert_eq!(mask_github_login("octocat"), "oc***at");
        assert_eq!(mask_github_login("张小猫名字"), "张***字");
        let masked = mask_github_login("secretuser");
        assert_ne!(masked, "secretuser");
        assert!(masked.contains("***"), "{masked}");
        assert!(!masked.contains("secret"), "{masked}");
        let email_no_at = mask_email("rawaccountname");
        assert_ne!(email_no_at, "rawaccountname");
        assert!(email_no_at.contains("***"), "{email_no_at}");
    }
}

