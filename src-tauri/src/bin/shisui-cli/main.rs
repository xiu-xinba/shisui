//! 拾穗独立 CLI 与本地 MCP Server（`shisui-cli.exe`）。
//!
//! 随拾穗桌面安装包同目录分发（零 Node/Python 运行时依赖），实现 Open Design 式
//! 「桌面端 + 外部 CLI/宿主」双向调用同一套本地账本与独立 `shisui-agent` 技能资产：
//! - `shisui-cli mcp [--readonly] [--data-dir <dir>] [--context-file <file>]`
//!   标准 stdio JSON-RPC 2.0 MCP Server（支持 Tools + Prompts）。
//! - `shisui-cli export-context [--data-dir <dir>] [--context-file <file>]`
//!   输出严格遵守隐私脱敏开关的 JSON 上下文。
//! - `shisui-cli import-report --date YYYY-MM-DD [--style <id>] [--engine <id>] [--file <path>] [--data-dir <dir>]`
//!   校验日期与客观底账锚点后，原子回写每日研判报告至 `reports/report_YYYYMMDD.md`。
//! - `shisui-cli mcp-config [--host opencode|claude|codex|generic] [--data-dir <dir>]`
//!   打印可直接复制到对应外部 Agent 宿主的 MCP 配置片段。

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

use chrono::{NaiveDate, Utc};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const MAX_READ_BYTES: u64 = 2 * 1024 * 1024;
const REPORT_FACTS_ANCHOR: &str = "<!-- shisui-facts-anchor -->";
const REPORT_META_PREFIX: &str = "<!-- shisui-report-meta: ";
const REPORT_META_SUFFIX: &str = " -->";

const EMBED_SKILL_DAILY: &str =
    include_str!("../../../../shisui-agent/skills/daily-report/SKILL.md");
const EMBED_SKILL_BLINDSPOT: &str =
    include_str!("../../../../shisui-agent/skills/blindspot-audit/SKILL.md");
const EMBED_SKILL_CHAT: &str =
    include_str!("../../../../shisui-agent/skills/advisor-chat/SKILL.md");

const EMBED_STYLE_LIDAXIAO: &str =
    include_str!("../../../../shisui-agent/styles/lidaxiao-value.md");
const EMBED_STYLE_BEGINNER: &str =
    include_str!("../../../../shisui-agent/styles/beginner-mentor.md");
const EMBED_STYLE_BALANCED: &str =
    include_str!("../../../../shisui-agent/styles/balanced-defense.md");
const EMBED_STYLE_MACRO: &str = include_str!("../../../../shisui-agent/styles/macro-cycle.md");

#[derive(Clone, Debug)]
struct CliEnv {
    data_dir: PathBuf,
    context_file: Option<PathBuf>,
    readonly: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct StoredHolding {
    #[serde(default)]
    code: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    shares: f64,
    #[serde(default)]
    cost: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct AdvisorConfigLite {
    #[serde(default = "default_engine")]
    default_engine_id: String,
    #[serde(default = "default_style")]
    default_style_id: String,
    #[serde(default)]
    share_absolute_amounts: bool,
    #[serde(default = "default_true")]
    allow_web_search: bool,
    #[serde(default)]
    scheduled_task_use_advisor: bool,
    #[serde(default)]
    profile: Value,
}

fn default_engine() -> String {
    "opencode".to_string()
}
fn default_style() -> String {
    "lidaxiao-value".to_string()
}
fn default_true() -> bool {
    true
}

impl Default for AdvisorConfigLite {
    fn default() -> Self {
        Self {
            default_engine_id: default_engine(),
            default_style_id: default_style(),
            share_absolute_amounts: false,
            allow_web_search: true,
            scheduled_task_use_advisor: false,
            profile: json!({
                "experience": "beginner",
                "risk_tolerance": "steady",
                "horizon": "long",
                "notes": ""
            }),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ReportMeta {
    engine_id: String,
    style_id: String,
    style_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session_id: Option<String>,
    core_date: String,
    generated_at: String,
    #[serde(default)]
    degraded: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    degraded_reason: Option<String>,
    #[serde(default)]
    based_on_latest_trading_day: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StyleEntry {
    id: String,
    name: String,
    description: String,
    builtin: bool,
    body: String,
}

fn default_data_dir() -> PathBuf {
    if let Ok(raw) = std::env::var("SHISUI_DATA_DIR") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        let trimmed = appdata.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("ashare-quant");
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn is_symlink_or_reparse(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn read_text_bounded(path: &Path, max_bytes: u64) -> Result<String, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("无法读取文件元信息 {}：{e}", path.display()))?;
    if is_symlink_or_reparse(&meta) || !meta.is_file() {
        return Err(format!("拒绝读取符号链接或非普通文件：{}", path.display()));
    }
    if meta.len() > max_bytes {
        return Err(format!(
            "文件超过安全上限（{} > {} 字节）：{}",
            meta.len(),
            max_bytes,
            path.display()
        ));
    }
    let file = fs::File::open(path).map_err(|e| format!("打开文件失败：{e}"))?;
    let mut buf = Vec::new();
    file.take(max_bytes + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("读取文件失败：{e}"))?;
    if buf.len() as u64 > max_bytes {
        return Err("文件内容超过安全上限".to_string());
    }
    String::from_utf8(buf).map_err(|_| "文件不是有效的 UTF-8 文本".to_string())
}

fn strip_windows_verbatim_prefix(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

fn write_atomic(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = dest
        .parent()
        .ok_or_else(|| "目标路径缺少父目录".to_string())?;
    fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{e}"))?;
    if let Ok(meta) = fs::symlink_metadata(dest) {
        if is_symlink_or_reparse(&meta) || meta.is_dir() {
            return Err("拒绝覆盖目录或符号链接".to_string());
        }
    }
    let base = dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("shisui");
    let pid = std::process::id();
    let mut created: Option<(PathBuf, fs::File)> = None;
    for attempt in 0..16u32 {
        let nanos = Utc::now().timestamp_nanos_opt().unwrap_or(0);
        let tmp = parent.join(format!(".{base}.tmp-{pid}-{nanos}-{attempt}"));
        match fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => {
                created = Some((tmp, f));
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("创建临时文件失败：{e}")),
        }
    }
    let (tmp, mut f) = created.ok_or_else(|| "无法创建唯一临时文件".to_string())?;
    let written = f.write_all(bytes).and_then(|_| f.sync_all());
    drop(f);
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(format!("写入临时文件失败：{e}"));
    }
    // 绝不先删除目标文件再重命名，避免 rename 失败时丢失原有目标文件。
    if let Err(e) = fs::rename(&tmp, dest) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("原子替换目标文件失败（原文件未改动）：{e}"));
    }
    Ok(())
}

fn normalize_report_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let digits: String = trimmed.chars().filter(|c| *c != '-').collect();
    if digits.len() != 8 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("非法研报日期格式（需 YYYY-MM-DD 或 YYYYMMDD）：{raw}"));
    }
    let y: i32 = digits[0..4].parse().map_err(|_| "年份无效".to_string())?;
    let m: u32 = digits[4..6].parse().map_err(|_| "月份无效".to_string())?;
    let d: u32 = digits[6..8].parse().map_err(|_| "日期无效".to_string())?;
    NaiveDate::from_ymd_opt(y, m, d).ok_or_else(|| format!("无效日历日期：{raw}"))?;
    Ok(digits)
}

fn format_report_date(id8: &str) -> String {
    format!("{}-{}-{}", &id8[0..4], &id8[4..6], &id8[6..8])
}

fn read_session_context(env: &CliEnv) -> Option<Value> {
    let path = env.context_file.clone().or_else(|| {
        std::env::var("SHISUI_ADVISOR_CONTEXT_FILE")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    })?;
    let text = read_text_bounded(&path, MAX_READ_BYTES).ok()?;
    let val: Value = serde_json::from_str(&text).ok()?;
    if val.is_object() {
        Some(val)
    } else {
        None
    }
}

fn load_advisor_config_ro(data_dir: &Path) -> AdvisorConfigLite {
    let db_path = data_dir.join("shisui.db");
    if !db_path.is_file() {
        return AdvisorConfigLite::default();
    }
    let Ok(conn) = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return AdvisorConfigLite::default();
    };
    let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
    let raw: Option<String> = conn
        .query_row(
            "SELECT config_json FROM advisor_config WHERE id = 1;",
            [],
            |r| r.get(0),
        )
        .ok();
    raw.and_then(|s| serde_json::from_str::<AdvisorConfigLite>(&s).ok())
        .unwrap_or_default()
}

fn resolve_agent_dir(data_dir: &Path) -> Option<PathBuf> {
    let user_agent = data_dir.join("agent");
    if user_agent.is_dir() {
        return Some(user_agent);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let bundled = parent.join("agent");
            if bundled.is_dir() {
                return Some(bundled);
            }
            // 开发态：src-tauri/target/debug/shisui-cli.exe -> 仓库根 shisui-agent/
            for anc in parent.ancestors().take(5) {
                let dev = anc.join("shisui-agent");
                if dev.is_dir() {
                    return Some(dev);
                }
            }
        }
    }
    None
}

fn strip_frontmatter(raw: &str) -> &str {
    let trimmed = raw.trim_start_matches('\u{feff}').trim_start();
    let Some(rest) = trimmed
        .strip_prefix("---\r\n")
        .or_else(|| trimmed.strip_prefix("---\n"))
    else {
        return trimmed;
    };
    let mut offset = 0usize;
    for line in rest.split_inclusive('\n') {
        offset += line.len();
        if line.trim() == "---" {
            return rest[offset..].trim_start();
        }
    }
    trimmed
}

fn load_skill_markdown(data_dir: &Path, skill_name: &str) -> String {
    let raw = if let Some(dir) = resolve_agent_dir(data_dir) {
        let candidate = dir.join("skills").join(skill_name).join("SKILL.md");
        read_text_bounded(&candidate, 512 * 1024).ok()
    } else {
        None
    };
    let full = raw.unwrap_or_else(|| match skill_name {
        "daily-report" => EMBED_SKILL_DAILY.to_string(),
        "blindspot-audit" => EMBED_SKILL_BLINDSPOT.to_string(),
        _ => EMBED_SKILL_CHAT.to_string(),
    });
    strip_frontmatter(&full).to_string()
}

fn load_builtin_style_body(data_dir: &Path, id: &str) -> String {
    if let Some(dir) = resolve_agent_dir(data_dir) {
        let candidate = dir.join("styles").join(format!("{id}.md"));
        if let Ok(text) = read_text_bounded(&candidate, 256 * 1024) {
            return text;
        }
    }
    match id {
        "lidaxiao-value" => EMBED_STYLE_LIDAXIAO.to_string(),
        "beginner-mentor" => EMBED_STYLE_BEGINNER.to_string(),
        "balanced-defense" => EMBED_STYLE_BALANCED.to_string(),
        "macro-cycle" => EMBED_STYLE_MACRO.to_string(),
        _ => EMBED_STYLE_LIDAXIAO.to_string(),
    }
}

fn list_styles_ro(data_dir: &Path) -> Vec<StyleEntry> {
    let mut styles = vec![
        StyleEntry {
            id: "lidaxiao-value".to_string(),
            name: "李大霄书籍稳健价值风".to_string(),
            description: "估值锚、股债性价比、大众情绪逆向、核心宽基与稳健心态纪律".to_string(),
            builtin: true,
            body: load_builtin_style_body(data_dir, "lidaxiao-value"),
        },
        StyleEntry {
            id: "beginner-mentor".to_string(),
            name: "新手白话启蒙风".to_string(),
            description: "大白话翻译当日市场变化、自动解释专业术语、提前点出新手情绪坑".to_string(),
            builtin: true,
            body: load_builtin_style_body(data_dir, "beginner-mentor"),
        },
        StyleEntry {
            id: "balanced-defense".to_string(),
            name: "均衡防守与配置风".to_string(),
            description: "聚焦组合回撤控制、资产相关性分散、股债再平衡与纪律边界".to_string(),
            builtin: true,
            body: load_builtin_style_body(data_dir, "balanced-defense"),
        },
        StyleEntry {
            id: "macro-cycle".to_string(),
            name: "宏观政策与景气追踪风".to_string(),
            description: "结合联网检索的宏观数据、政策表态、海外利率与板块景气周期".to_string(),
            builtin: true,
            body: load_builtin_style_body(data_dir, "macro-cycle"),
        },
    ];
    let custom_dir = data_dir.join("advisor_styles");
    if custom_dir.is_dir() {
        let mut custom = Vec::new();
        if let Ok(entries) = fs::read_dir(&custom_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                if let Ok(text) = read_text_bounded(&p, 256 * 1024) {
                    if let Ok(val) = serde_json::from_str::<Value>(&text) {
                        let id = val.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
                        let name = val
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .trim();
                        let desc = val
                            .get("description")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .trim();
                        let body = val
                            .get("body")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .trim();
                        if !id.is_empty() && !name.is_empty() && !body.is_empty() {
                            custom.push(StyleEntry {
                                id: id.to_string(),
                                name: name.to_string(),
                                description: desc.to_string(),
                                builtin: false,
                                body: body.to_string(),
                            });
                        }
                    }
                }
            }
        }
        custom.sort_by(|a, b| a.id.cmp(&b.id));
        styles.extend(custom);
    }
    styles
}

fn load_latest_market_cache(data_dir: &Path) -> Option<Value> {
    let cache_dir = data_dir.join("cache");
    if !cache_dir.is_dir() {
        return None;
    }
    // 优先读取桌面端/CLI 每次 assemble_market 原子落盘的最新市场快照。
    let latest_snap = cache_dir.join("latest_market_snapshot.json");
    if latest_snap.is_file() {
        if let Ok(text) = read_text_bounded(&latest_snap, MAX_READ_BYTES) {
            if let Ok(val) = serde_json::from_str::<Value>(&text) {
                if val.is_object() {
                    return Some(val);
                }
            }
        }
    }
    // 兼容旧版或自定义夹具中的 market_*.json。
    let mut best: Option<(String, PathBuf)> = None;
    if let Ok(entries) = fs::read_dir(&cache_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("market_")
                && name.ends_with(".json")
                && best.as_ref().is_none_or(|(b, _)| name > *b)
            {
                best = Some((name, entry.path()));
            }
        }
    }
    let (_, path) = best?;
    let text = read_text_bounded(&path, MAX_READ_BYTES).ok()?;
    serde_json::from_str(&text).ok()
}

/// 解析 `kline_{sh|sz|bj}{6位代码}_{datalen}_{YYYYMMDD}.json` 文件名，返回 `(code6, is_quote_1d, yyyymmdd)`。
fn parse_kline_cache_filename(name: &str) -> Option<(String, bool, String)> {
    let stem = name.strip_prefix("kline_")?.strip_suffix(".json")?;
    let parts: Vec<&str> = stem.split('_').collect();
    if parts.len() != 3 {
        return None;
    }
    let sym = parts[0];
    let datalen = parts[1];
    let date8 = parts[2];
    if date8.len() != 8 || !date8.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let code = sym
        .strip_prefix("sh")
        .or_else(|| sym.strip_prefix("sz"))
        .or_else(|| sym.strip_prefix("bj"))?;
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if !datalen.bytes().all(|b| b.is_ascii_digit()) || datalen.is_empty() {
        return None;
    }
    Some((code.to_string(), datalen == "1", date8.to_string()))
}

fn load_latest_quote_prices(data_dir: &Path) -> BTreeMap<String, (f64, String)> {
    let mut map: BTreeMap<String, (f64, String)> = BTreeMap::new();
    let cache_dir = data_dir.join("cache");
    let Ok(entries) = fs::read_dir(&cache_dir) else {
        return map;
    };

    // 1. 收集真实行情缓存 `kline_{sh|sz}{code}_{len}_{YYYYMMDD}.json`（按缓存日期优先，同日优先 datalen=1 实时报价）
    //    同时兼容 `quotes_{YYYYMMDD}.json` 夹具文件。
    let mut kline_best: BTreeMap<String, (String, bool, PathBuf)> = BTreeMap::new();
    let mut quote_files: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some((code, is_1d, date8)) = parse_kline_cache_filename(&name) {
            let replace = match kline_best.get(&code) {
                None => true,
                Some((prev_date, prev_1d, _)) => (date8.as_str(), is_1d) > (prev_date.as_str(), *prev_1d),
            };
            if replace {
                kline_best.insert(code, (date8, is_1d, entry.path()));
            }
        } else if name.starts_with("quotes_") && name.ends_with(".json") {
            quote_files.push((name, entry.path()));
        }
    }

    for (code, (_date8, _is_1d, path)) in kline_best {
        let Ok(text) = read_text_bounded(&path, MAX_READ_BYTES) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let Some(arr) = val.as_array() else {
            continue;
        };
        if let Some((price, date)) = arr.iter().rev().find_map(|pt| {
            let close = pt
                .get("close")
                .and_then(|v| v.as_f64())
                .filter(|x| x.is_finite() && *x > 0.0)?;
            let d = pt
                .get("date")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            Some((close, d))
        }) {
            map.insert(code, (price, date));
        }
    }

    // 2. 兼容 quotes_YYYYMMDD.json（若 kline 缓存未覆盖该代码则补齐）。
    quote_files.sort_by(|a, b| b.0.cmp(&a.0));
    if let Some((_, latest_path)) = quote_files.first() {
        if let Ok(text) = read_text_bounded(latest_path, MAX_READ_BYTES) {
            if let Ok(val) = serde_json::from_str::<Value>(&text) {
                let arr = val
                    .get("value")
                    .and_then(|v| v.as_array())
                    .or_else(|| val.as_array());
                if let Some(items) = arr {
                    for item in items {
                        let code = item.get("code").and_then(|v| v.as_str()).unwrap_or("").trim();
                        let price = item.get("price").and_then(|v| v.as_f64());
                        let date = item.get("date").and_then(|v| v.as_str()).unwrap_or("").trim();
                        if !code.is_empty() && !map.contains_key(code) {
                            if let Some(p) = price.filter(|x| x.is_finite() && *x > 0.0) {
                                map.insert(code.to_string(), (p, date.to_string()));
                            }
                        }
                    }
                }
            }
        }
    }
    map
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn build_portfolio_from_disk(data_dir: &Path, cfg: &AdvisorConfigLite) -> Value {
    let holdings_path = data_dir.join("holdings.json");
    let holdings: Vec<StoredHolding> = read_text_bounded(&holdings_path, MAX_READ_BYTES)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let quotes = load_latest_quote_prices(data_dir);
    let share_abs = cfg.share_absolute_amounts;

    let mut total_mv = 0.0_f64;
    let mut total_cost = 0.0_f64;
    let mut mv_count = 0usize;
    let mut cost_count = 0usize;
    let mut pnl_mv = 0.0_f64;
    let mut pnl_cost = 0.0_f64;

    struct Row<'a> {
        h: &'a StoredHolding,
        price: Option<f64>,
        quote_date: Option<String>,
        mv: Option<f64>,
        cost_total: Option<f64>,
        pnl_pct: Option<f64>,
    }

    let mut rows = Vec::with_capacity(holdings.len());
    for h in &holdings {
        let q = quotes.get(h.code.trim());
        let price = q.map(|(p, _)| *p);
        let quote_date = q
            .map(|(_, d)| d.clone())
            .filter(|d| !d.is_empty());
        let shares_ok = h.shares.is_finite() && h.shares > 0.0;
        let cost_ok = h.cost.is_finite() && h.cost > 0.0;
        let mv = match (shares_ok, price) {
            (true, Some(p)) => Some(h.shares * p),
            _ => None,
        };
        let ct = if shares_ok && cost_ok {
            Some(h.shares * h.cost)
        } else {
            None
        };
        let pnl_pct = match (price, cost_ok) {
            (Some(p), true) => Some((p / h.cost - 1.0) * 100.0),
            _ => None,
        };
        if let Some(v) = mv {
            total_mv += v;
            mv_count += 1;
            if let Some(c) = ct {
                pnl_mv += v;
                pnl_cost += c;
            }
        }
        if let Some(c) = ct {
            total_cost += c;
            cost_count += 1;
        }
        rows.push(Row {
            h,
            price,
            quote_date,
            mv,
            cost_total: ct,
            pnl_pct,
        });
    }

    let mut weights: Vec<f64> = Vec::new();
    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        let weight_pct = r
            .mv
            .filter(|_| total_mv > 0.0)
            .map(|v| round2(v / total_mv * 100.0));
        if let Some(w) = weight_pct {
            weights.push(w);
        }
        let mut obj = serde_json::Map::new();
        obj.insert("code".to_string(), json!(r.h.code.trim()));
        obj.insert("name".to_string(), json!(r.h.name.trim()));
        if let Some(p) = r.price {
            obj.insert("price".to_string(), json!(p));
        }
        if let Some(d) = r.quote_date {
            obj.insert("quote_date".to_string(), json!(d));
        }
        if let Some(w) = weight_pct {
            obj.insert("weight_pct".to_string(), json!(w));
        }
        if let Some(pp) = r.pnl_pct {
            obj.insert("pnl_pct".to_string(), json!(round2(pp)));
        }
        if share_abs {
            if r.h.shares.is_finite() && r.h.shares > 0.0 {
                obj.insert("shares".to_string(), json!(r.h.shares));
            }
            if r.h.cost.is_finite() && r.h.cost > 0.0 {
                obj.insert("cost_price".to_string(), json!(r.h.cost));
            }
            if let Some(v) = r.mv {
                obj.insert("market_value".to_string(), json!(round2(v)));
            }
            if let Some(c) = r.cost_total {
                obj.insert("cost_total".to_string(), json!(round2(c)));
            }
        }
        items.push(Value::Object(obj));
    }

    weights.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    let top1 = weights.first().copied();
    let top3 = if weights.is_empty() {
        None
    } else {
        Some(round2(weights.iter().take(3).sum()))
    };
    let total_pnl_pct = if pnl_cost > 0.0 {
        Some(round2((pnl_mv / pnl_cost - 1.0) * 100.0))
    } else {
        None
    };

    let mut summary = json!({
        "holdings_count": items.len(),
        "top1_weight_pct": top1,
        "top3_weight_pct": top3,
        "total_pnl_pct": total_pnl_pct
    });
    if share_abs {
        if let Some(obj) = summary.as_object_mut() {
            if mv_count > 0 {
                obj.insert("total_market_value".to_string(), json!(round2(total_mv)));
            }
            if cost_count > 0 {
                obj.insert("total_cost".to_string(), json!(round2(total_cost)));
            }
        }
    }

    json!({
        "share_absolute_amounts": share_abs,
        "portfolio": items,
        "portfolio_summary": summary
    })
}

fn list_reports_ro(data_dir: &Path) -> Result<Vec<Value>, String> {
    let reports_dir = data_dir.join("reports");
    if !reports_dir.exists() {
        return Ok(Vec::new());
    }
    let dir_meta = fs::symlink_metadata(&reports_dir)
        .map_err(|e| format!("读取报告目录失败：{e}"))?;
    if is_symlink_or_reparse(&dir_meta) || !dir_meta.is_dir() {
        return Err("报告目录无效或为符号链接，拒绝读取".to_string());
    }
    let mut rows: Vec<(String, Value)> = Vec::new();
    let entries = fs::read_dir(&reports_dir).map_err(|e| format!("遍历报告目录失败：{e}"))?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(stem) = name
            .strip_prefix("report_")
            .and_then(|s| s.strip_suffix(".md"))
        else {
            continue;
        };
        let Ok(id) = normalize_report_id(stem) else {
            continue;
        };
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if is_symlink_or_reparse(&meta) || !meta.is_file() || meta.len() > MAX_READ_BYTES {
            continue;
        }
        let content = read_text_bounded(&path, MAX_READ_BYTES).unwrap_or_default();
        let (rep_meta, ai_body, _) = split_report_sections(&content);
        rows.push((
            id.clone(),
            json!({
                "id": id,
                "date": format_report_date(&id),
                "file_name": name,
                "size_bytes": meta.len(),
                "has_advisor_report": ai_body.is_some(),
                "engine_id": rep_meta.as_ref().map(|m| m.engine_id.clone()),
                "style_id": rep_meta.as_ref().map(|m| m.style_id.clone()),
            }),
        ));
    }
    rows.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(rows.into_iter().map(|(_, v)| v).collect())
}

fn split_report_sections(content: &str) -> (Option<ReportMeta>, Option<String>, String) {
    let Some(anchor_pos) = content.find(REPORT_FACTS_ANCHOR) else {
        return (None, None, content.to_string());
    };
    let before = &content[..anchor_pos];
    let after_raw = &content[anchor_pos + REPORT_FACTS_ANCHOR.len()..];
    let facts_md = after_raw
        .strip_prefix("\r\n")
        .or_else(|| after_raw.strip_prefix('\n'))
        .unwrap_or(after_raw)
        .to_string();
    let mut meta: Option<ReportMeta> = None;
    let mut body_slice = before;
    if let Some(rest) = before.strip_prefix(REPORT_META_PREFIX) {
        if let Some(end_idx) = rest.find(REPORT_META_SUFFIX) {
            if let Ok(parsed) = serde_json::from_str::<ReportMeta>(&rest[..end_idx]) {
                meta = Some(parsed);
            }
            body_slice = &rest[end_idx + REPORT_META_SUFFIX.len()..];
        }
    }
    let ai_trimmed = body_slice.trim();
    let ai_body = if ai_trimmed.is_empty() {
        None
    } else {
        Some(ai_trimmed.to_string())
    };
    (meta, ai_body, facts_md)
}

fn ensure_advisor_disclaimer(md: &str, style_id: &str) -> String {
    let trimmed = md.trim_end();
    let has_invest_notice =
        trimmed.contains("不构成投资建议") || trimmed.contains("不构成任何投资建议");
    let needs_lidaxiao = style_id.trim() == "lidaxiao-value";
    let has_lidaxiao_notice = !needs_lidaxiao || trimmed.contains("不代表李大霄本人观点");
    if has_invest_notice && has_lidaxiao_notice {
        return trimmed.to_string();
    }
    let mut notes = Vec::new();
    if !has_lidaxiao_notice {
        notes.push("本分析仅参考公开书籍方法论框架，**不代表李大霄本人观点**。");
    }
    if !has_invest_notice {
        notes.push("以上内容由本地 AI 投顾基于当前快照生成，仅供研究与自我检视参考，**不构成投资建议**，请结合自身风险承受能力独立决策。");
    }
    format!("{trimmed}\n\n> **风险与边界声明**：{}", notes.join(" "))
}

fn read_report_ro(data_dir: &Path, date_opt: Option<&str>) -> Result<Value, String> {
    let reports_dir = data_dir.join("reports");
    let target_id = match date_opt.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => normalize_report_id(raw)?,
        None => {
            let list = list_reports_ro(data_dir)?;
            list.first()
                .and_then(|v| v.get("id").and_then(|s| s.as_str()))
                .map(str::to_string)
                .ok_or_else(|| "暂无可读取的每日研判报告".to_string())?
        }
    };
    let file_name = format!("report_{target_id}.md");
    let path = reports_dir.join(&file_name);
    let content = read_text_bounded(&path, MAX_READ_BYTES)?;
    let (meta, ai_body, facts_md) = split_report_sections(&content);
    Ok(json!({
        "id": target_id,
        "date": format_report_date(&target_id),
        "file_name": file_name,
        "meta": meta,
        "advisor_markdown": ai_body,
        "facts_markdown": facts_md,
        "content": content
    }))
}

fn save_daily_report_controlled(
    env: &CliEnv,
    date_raw: &str,
    advisor_markdown: &str,
    style_id_opt: Option<&str>,
    engine_id_opt: Option<&str>,
) -> Result<Value, String> {
    if env.readonly {
        return Err("当前 shisui-cli 处于 --readonly 模式，已拒绝写入研报".to_string());
    }
    let id8 = normalize_report_id(date_raw)?;
    let formatted_date = format_report_date(&id8);
    let trimmed_ai = advisor_markdown.trim();
    if trimmed_ai.is_empty() {
        return Err("研报正文不能为空".to_string());
    }
    if trimmed_ai.len() as u64 > MAX_READ_BYTES {
        return Err("研报正文超过 2 MiB 安全上限".to_string());
    }
    let reports_dir = env.data_dir.join("reports");
    fs::create_dir_all(&reports_dir).map_err(|e| format!("创建报告目录失败：{e}"))?;
    let dir_meta = fs::symlink_metadata(&reports_dir)
        .map_err(|e| format!("检查报告目录失败：{e}"))?;
    if is_symlink_or_reparse(&dir_meta) || !dir_meta.is_dir() {
        return Err("报告目录无效或为符号链接，拒绝写入".to_string());
    }

    let file_name = format!("report_{id8}.md");
    let target_path = reports_dir.join(&file_name);
    let existing_facts = if target_path.exists() {
        let existing = read_text_bounded(&target_path, MAX_READ_BYTES)?;
        let (_, _, facts) = split_report_sections(&existing);
        facts
    } else {
        format!(
            "# 拾穗 · 每日研判 {formatted_date}\n\n> 该日期由外部投顾 Agent 独立生成深度研报（尚未生成拾穗收盘客观底账）。"
        )
    };

    let cfg = load_advisor_config_ro(&env.data_dir);
    let styles = list_styles_ro(&env.data_dir);
    let eff_style_id = style_id_opt
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(cfg.default_style_id.as_str())
        .to_string();
    let style_name = styles
        .iter()
        .find(|s| s.id == eff_style_id)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| eff_style_id.clone());
    let engine_id = engine_id_opt
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("external_agent")
        .to_string();

    let generated_at = Utc::now().to_rfc3339();
    let meta = ReportMeta {
        engine_id: engine_id.clone(),
        style_id: eff_style_id.clone(),
        style_name: style_name.clone(),
        model_id: None,
        reasoning_effort: None,
        session_id: None,
        core_date: formatted_date.clone(),
        generated_at: generated_at.clone(),
        degraded: false,
        degraded_reason: None,
        based_on_latest_trading_day: false,
    };
    let cleaned_ai = trimmed_ai.replace(REPORT_FACTS_ANCHOR, "").trim().to_string();
    let guarded_ai = ensure_advisor_disclaimer(&cleaned_ai, &eff_style_id);
    let meta_json = serde_json::to_string(&meta)
        .unwrap_or_else(|_| "{}".to_string())
        .replace("-->", "--\\u003e");
    let composed = format!(
        "{REPORT_META_PREFIX}{meta_json}{REPORT_META_SUFFIX}\n{guarded_ai}\n\n{REPORT_FACTS_ANCHOR}\n{existing_facts}"
    );

    write_atomic(&target_path, composed.as_bytes())?;
    // 仅当回写日期不早于当前已归档的最新报告日时才更新 latest.md，避免历史补录覆盖最新报告。
    let newest_existing_id = list_reports_ro(&env.data_dir)
        .ok()
        .and_then(|rows| {
            rows.first()
                .and_then(|r| r.get("id"))
                .and_then(|v| v.as_str())
                .map(str::to_string)
        });
    if newest_existing_id
        .as_deref()
        .is_none_or(|newest| id8.as_str() >= newest)
    {
        let latest_path = reports_dir.join("latest.md");
        let _ = write_atomic(&latest_path, composed.as_bytes());
    }

    Ok(json!({
        "ok": true,
        "id": id8,
        "date": formatted_date,
        "file_name": file_name,
        "path": target_path.display().to_string(),
        "engine_id": engine_id,
        "style_id": eff_style_id,
        "generated_at": generated_at
    }))
}

fn collect_history_briefs_ro(data_dir: &Path, limit: usize) -> Vec<Value> {
    let Ok(list) = list_reports_ro(data_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in list.into_iter().take(limit) {
        let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        if let Ok(doc) = read_report_ro(data_dir, Some(id)) {
            let text = doc
                .get("advisor_markdown")
                .and_then(|v| v.as_str())
                .or_else(|| doc.get("facts_markdown").and_then(|v| v.as_str()))
                .unwrap_or("");
            let snippet: String = text.chars().take(420).collect();
            out.push(json!({
                "date": format_report_date(id),
                "summary": snippet
            }));
        }
    }
    out
}

fn load_discipline_ro(data_dir: &Path) -> Value {
    let p = data_dir.join("app_prefs.json");
    read_text_bounded(&p, 256 * 1024)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.get("discipline").cloned())
        .unwrap_or_else(|| json!({}))
}

fn tool_get_portfolio(env: &CliEnv) -> Value {
    if let Some(ctx) = read_session_context(env) {
        if let Some(facts) = ctx.get("objective_facts") {
            return json!({
                "share_absolute_amounts": facts.get("share_absolute_amounts").and_then(|v| v.as_bool()).unwrap_or(false),
                "portfolio": facts.get("portfolio").cloned().unwrap_or_else(|| json!([])),
                "portfolio_summary": facts.get("portfolio_summary").cloned().unwrap_or(Value::Null),
                "source": "session_context"
            });
        }
    }
    let cfg = load_advisor_config_ro(&env.data_dir);
    let mut out = build_portfolio_from_disk(&env.data_dir, &cfg);
    if let Some(obj) = out.as_object_mut() {
        obj.insert("source".to_string(), json!("local_data_dir"));
    }
    out
}

fn metric_json(value: Option<f64>, status: &str, as_of: Option<String>, reason: Option<String>) -> Value {
    let mut obj = serde_json::Map::new();
    if let Some(v) = value.filter(|x| x.is_finite()) {
        obj.insert("value".to_string(), json!(round2(v)));
    }
    obj.insert("status".to_string(), json!(status));
    if let Some(d) = as_of.filter(|s| !s.trim().is_empty()) {
        obj.insert("as_of".to_string(), json!(d));
    }
    if let Some(r) = reason.filter(|s| !s.trim().is_empty()) {
        obj.insert("reason".to_string(), json!(r));
    }
    Value::Object(obj)
}

fn tool_get_market_facts(env: &CliEnv) -> Value {
    if let Some(ctx) = read_session_context(env) {
        if let Some(market) = ctx.pointer("/objective_facts/market") {
            return json!({
                "source": "session_context",
                "market": market
            });
        }
    }
    match load_latest_market_cache(&env.data_dir) {
        Some(snap) => {
            let core_date = snap
                .get("core_date")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let trade_date = snap
                .get("trade_date")
                .and_then(|v| v.as_str())
                .unwrap_or(core_date.as_str())
                .to_string();
            let data_mode = snap
                .get("data_mode")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("cache")
                .to_string();
            let stale = snap.get("stale").and_then(|v| v.as_bool()).unwrap_or(true);
            let core_as_of = (!core_date.trim().is_empty()).then(|| core_date.clone());

            // MarketSnapshot.indices[i].pct 为小数比例（如 +1.25% 存为 0.0125），换算为百分点数。
            let pct_is_percent = snap
                .get("indices_pct_scale")
                .and_then(|v| v.as_str())
                .is_some_and(|s| s.eq_ignore_ascii_case("percent"));
            let indices: Vec<Value> = snap
                .get("indices")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|item| {
                            let name = item.get("name")?.as_str()?;
                            let price = item.get("price")?.as_f64().filter(|x| x.is_finite())?;
                            let raw_pct = item.get("pct")?.as_f64().filter(|x| x.is_finite())?;
                            let pct = if pct_is_percent {
                                round2(raw_pct)
                            } else {
                                round2(raw_pct * 100.0)
                            };
                            Some(json!({
                                "name": name,
                                "price": round2(price),
                                "pct": pct
                            }))
                        })
                        .collect()
                })
                .unwrap_or_default();

            let amount_missing = snap
                .get("amount_missing")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let core_quote_stale = snap
                .get("core_quote_stale")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let amount_yi = if amount_missing {
                metric_json(None, "missing", core_as_of.clone(), Some("amount_missing".to_string()))
            } else if let Some(val) = snap.get("amount_yi").and_then(|v| v.as_f64()).filter(|x| x.is_finite()) {
                metric_json(
                    Some(val),
                    if core_quote_stale { "stale" } else { "available" },
                    core_as_of.clone(),
                    None,
                )
            } else {
                metric_json(None, "missing", core_as_of.clone(), Some("amount_missing".to_string()))
            };

            let bond_as_of = snap
                .get("bond_as_of")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let bond10_pct = match snap.get("bond10").and_then(|v| v.as_f64()).filter(|x| x.is_finite()) {
                Some(b) => metric_json(Some(b), "available", bond_as_of, None),
                None => metric_json(None, "missing", None, Some("bond10_unavailable".to_string())),
            };

            let margin_as_of = snap
                .pointer("/margin/as_of")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let margin_rzye_val = snap
                .pointer("/margin/rzye_yi")
                .or_else(|| snap.get("margin_rzye_yi"))
                .and_then(|v| v.as_f64())
                .filter(|x| x.is_finite());
            let margin_rzye_yi = match margin_rzye_val {
                Some(v) => metric_json(Some(v), "available", margin_as_of.clone(), None),
                None => metric_json(None, "missing", None, Some("margin_rzye_missing".to_string())),
            };
            let margin_pct_val = snap
                .pointer("/margin/pct_float")
                .or_else(|| snap.get("margin_pct_float"))
                .and_then(|v| v.as_f64())
                .filter(|x| x.is_finite());
            let margin_pct_float = match margin_pct_val {
                Some(v) => metric_json(Some(v), "available", margin_as_of, None),
                None => metric_json(None, "missing", None, Some("margin_pct_float_missing".to_string())),
            };

            let breadth_missing = snap
                .get("breadth_missing")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let breadth_stale = snap
                .get("breadth_stale")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let (breadth_adv, breadth_dec, breadth_status) = if breadth_missing {
                (Value::Null, Value::Null, "missing")
            } else {
                let adv = snap.get("adv").and_then(|v| v.as_u64());
                let dec = snap.get("dec").and_then(|v| v.as_u64());
                match (adv, dec) {
                    (Some(a), Some(d)) => (
                        json!(a),
                        json!(d),
                        if breadth_stale { "stale" } else { "available" },
                    ),
                    _ => (Value::Null, Value::Null, "missing"),
                }
            };

            json!({
                "source": "local_cache",
                "market": {
                    "core_date": core_date,
                    "trade_date": trade_date,
                    "data_mode": data_mode,
                    "stale": stale,
                    "indices": indices,
                    "amount_yi": amount_yi,
                    "bond10_pct": bond10_pct,
                    "margin_rzye_yi": margin_rzye_yi,
                    "margin_pct_float": margin_pct_float,
                    "breadth_adv": breadth_adv,
                    "breadth_dec": breadth_dec,
                    "breadth_status": breadth_status
                }
            })
        }
        None => json!({
            "source": "local_cache",
            "status": "missing",
            "message": "本地尚未缓存最新市场快照，请先打开拾穗刷新行情或生成当日客观底账"
        }),
    }
}

fn tool_get_legacy_signals(env: &CliEnv) -> Value {
    if let Some(ctx) = read_session_context(env) {
        if let Some(leg) = ctx.get("legacy_algo_references") {
            return leg.clone();
        }
    }
    match load_latest_market_cache(&env.data_dir) {
        Some(snap) => {
            let core_as_of = snap
                .get("core_date")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string);
            let temp_missing = snap
                .get("temperature_missing")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let temp_stale = snap
                .get("temperature_stale")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let temp_reason = snap
                .get("temperature_reason")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string);
            let temperature = if temp_missing || temp_stale {
                metric_json(
                    None,
                    if temp_missing { "missing" } else { "stale" },
                    core_as_of,
                    temp_reason,
                )
            } else if let Some(v) = snap.get("temperature").and_then(|x| x.as_f64()).filter(|x| x.is_finite()) {
                metric_json(Some(v), "available", core_as_of, None)
            } else {
                metric_json(None, "missing", core_as_of, temp_reason)
            };

            let pe_references: Vec<Value> = if let Some(arr) = snap.pointer("/review/pe").and_then(|v| v.as_array()) {
                arr.iter()
                    .map(|p| {
                        let pe = p.get("pe").and_then(|v| v.as_f64()).filter(|x| x.is_finite()).map(round2);
                        let pct = p.get("pct").and_then(|v| v.as_f64()).filter(|x| x.is_finite()).map(|v| round2(v * 100.0));
                        json!({
                            "name": p.get("name").cloned().unwrap_or(Value::Null),
                            "pe": pe,
                            "pct": pct,
                            "band": p.get("band").cloned().unwrap_or(Value::Null),
                            "as_of": p.get("as_of").cloned().unwrap_or(Value::Null),
                            "status": p.get("status").cloned().unwrap_or(json!("unknown"))
                        })
                    })
                    .collect()
            } else if let Some(arr) = snap
                .get("pe_rows")
                .or_else(|| snap.get("pe_table"))
                .and_then(|v| v.as_array())
            {
                arr.iter()
                    .map(|p| {
                        let pe = p.get("pe").and_then(|v| v.as_f64()).filter(|x| x.is_finite()).map(round2);
                        let pct = p.get("pct").and_then(|v| v.as_f64()).filter(|x| x.is_finite()).map(|v| {
                            if v <= 1.0 { round2(v * 100.0) } else { round2(v) }
                        });
                        json!({
                            "name": p.get("name").cloned().unwrap_or(Value::Null),
                            "pe": pe,
                            "pct": pct,
                            "as_of": p.get("as_of").cloned().unwrap_or(Value::Null)
                        })
                    })
                    .collect()
            } else {
                Vec::new()
            };

            let band = if temp_missing {
                Value::Null
            } else {
                snap.get("band").cloned().unwrap_or(Value::Null)
            };

            json!({
                "advisory_only": true,
                "disclaimer": "以下指标仅作拾穗本地规则辅助参考（advisory_only），不作为独立投资决策依据，AI 顾问可结合新信息质疑或推翻。",
                "temperature": temperature,
                "band": band,
                "rule_badge": snap.pointer("/review/badge").cloned().unwrap_or(Value::Null),
                "rule_summary": snap.pointer("/review/summary").cloned().unwrap_or(Value::Null),
                "pe_references": pe_references
            })
        }
        None => json!({
            "advisory_only": true,
            "status": "missing"
        }),
    }
}

fn tool_get_investor_profile(env: &CliEnv) -> Value {
    if let Some(ctx) = read_session_context(env) {
        if let Some(uc) = ctx.get("user_context") {
            return uc.clone();
        }
    }
    let cfg = load_advisor_config_ro(&env.data_dir);
    let styles = list_styles_ro(&env.data_dir);
    let active_style = styles
        .iter()
        .find(|s| s.id == cfg.default_style_id)
        .or_else(|| styles.first())
        .cloned();
    json!({
        "profile": cfg.profile,
        "allow_web_search": cfg.allow_web_search,
        "share_absolute_amounts": cfg.share_absolute_amounts,
        "default_style_id": cfg.default_style_id,
        "style": active_style,
        "available_styles": styles.iter().map(|s| json!({
            "id": s.id,
            "name": s.name,
            "description": s.description,
            "builtin": s.builtin
        })).collect::<Vec<_>>()
    })
}

fn tool_get_history_briefs(env: &CliEnv, limit: usize) -> Value {
    if let Some(ctx) = read_session_context(env) {
        if let Some(facts) = ctx.get("objective_facts") {
            return json!({
                "history_briefs": facts.get("history_briefs").cloned().unwrap_or_else(|| json!([])),
                "discipline_commitments": facts.get("discipline_commitments").cloned().unwrap_or_else(|| json!({}))
            });
        }
    }
    json!({
        "history_briefs": collect_history_briefs_ro(&env.data_dir, limit.clamp(1, 20)),
        "discipline_commitments": load_discipline_ro(&env.data_dir)
    })
}

fn tool_get_full_context(env: &CliEnv) -> Value {
    json!({
        "portfolio": tool_get_portfolio(env),
        "market": tool_get_market_facts(env),
        "legacy_signals": tool_get_legacy_signals(env),
        "investor_profile": tool_get_investor_profile(env),
        "history": tool_get_history_briefs(env, 5)
    })
}

fn mcp_tools_list(readonly: bool) -> Value {
    let mut tools = vec![
        json!({
            "name": "shisui_get_full_context",
            "description": "一次性批量读取拾穗完整只读上下文（脱敏持仓、客观市场快照、既有算法辅助参考、投资者画像与风格、近 5 期历史摘要与纪律承诺），推荐优先单次调用以减少多轮推理耗时",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }),
        json!({
            "name": "shisui_get_portfolio",
            "description": "读取拾穗本地脱敏持仓快照（代码、名称、权重占比、收益率与集中度；若未授权透露绝对金额则不含金额与份额）",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }),
        json!({
            "name": "shisui_get_market_facts",
            "description": "读取拾穗本地客观市场快照（核心行情日、宽基指数涨跌、两市成交额、国债收益率、两融与广度）",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }),
        json!({
            "name": "shisui_get_legacy_signals",
            "description": "读取拾穗内置既有算法的辅助参考读数（市场温度、PE 分位、技术观察；标注 advisory_only 仅供参考，鼓励结合联网信息独立检验）",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }),
        json!({
            "name": "shisui_get_investor_profile",
            "description": "读取投资者画像（经验层级、风险偏好、投资周期、补充约束）、隐私边界开关及所选顾问风格规范",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }),
        json!({
            "name": "shisui_get_history_briefs",
            "description": "读取最近多期拾穗历史每日研判摘要与用户 4 项投资纪律承诺，支撑跨日连续复盘",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "maximum": 20, "description": "返回期数，默认 5" }
                }
            }
        }),
        json!({
            "name": "shisui_list_reports",
            "description": "列出拾穗本地已归档的每日研判报告日期清单与是否包含深度研报",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }),
        json!({
            "name": "shisui_read_report",
            "description": "读取指定日期（YYYY-MM-DD）或最新一期拾穗每日研判完整内容（拆分为深度研报段与客观底账段）",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "date": { "type": "string", "description": "可选，格式 YYYY-MM-DD 或 YYYYMMDD；留空读取最新一期" }
                }
            }
        }),
    ];
    if !readonly {
        tools.push(json!({
            "name": "shisui_save_daily_report",
            "description": "将外部 Agent 生成的深度研报安全回写到拾穗本地 reports/report_YYYYMMDD.md（严格校验日期，自动保留当日客观底账锚点，绝不修改 shisui.db 或持仓账本）",
            "inputSchema": {
                "type": "object",
                "required": ["date", "advisor_markdown"],
                "properties": {
                    "date": { "type": "string", "description": "研报日期，格式 YYYY-MM-DD 或 YYYYMMDD" },
                    "advisor_markdown": { "type": "string", "description": "深度研报 Markdown 正文（不含客观底账原表）" },
                    "style_id": { "type": "string", "description": "可选，顾问风格 ID，如 lidaxiao-value" },
                    "engine_id": { "type": "string", "description": "可选，来源标识，如 opencode / external_agent" }
                }
            }
        }));
    }
    json!({ "tools": tools })
}

fn mcp_prompts_list() -> Value {
    json!({
        "prompts": [
            {
                "name": "daily-report",
                "description": "拾穗每日深度研报工作流（结合本地客观快照、脱敏持仓、联网催化与盲区审计）",
                "arguments": [
                    { "name": "style_id", "description": "可选风格 ID（默认使用拾穗配置）", "required": false }
                ]
            },
            {
                "name": "blindspot-audit",
                "description": "持仓隐性集中度、估值陷阱、反方证伪与行为心理盲区体检",
                "arguments": []
            },
            {
                "name": "advisor-chat",
                "description": "私人证券分析师多轮对话与跨日复盘工作流",
                "arguments": [
                    { "name": "style_id", "description": "可选风格 ID（默认使用拾穗配置）", "required": false }
                ]
            }
        ]
    })
}

fn handle_mcp_request(env: &CliEnv, req: &Value) -> Option<Value> {
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    // JSON-RPC 2.0: any request without `id` is a notification and must not receive a response.
    let resp_id = id?;
    match method {
        "initialize" => {
            let client_ver = params
                .get("protocolVersion")
                .and_then(|v| v.as_str())
                .unwrap_or("2024-11-05");
            Some(json!({
                "jsonrpc": "2.0",
                "id": resp_id,
                "result": {
                    "protocolVersion": client_ver,
                    "capabilities": {
                        "tools": {},
                        "prompts": {}
                    },
                    "serverInfo": {
                        "name": "shisui-mcp",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }
            }))
        }
        "ping" => Some(json!({
            "jsonrpc": "2.0",
            "id": resp_id,
            "result": {}
        })),
        "tools/list" => Some(json!({
            "jsonrpc": "2.0",
            "id": resp_id,
            "result": mcp_tools_list(env.readonly)
        })),
        "tools/call" => {
            let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let res: Result<Value, String> = match name {
                "shisui_get_full_context" => Ok(tool_get_full_context(env)),
                "shisui_get_portfolio" => Ok(tool_get_portfolio(env)),
                "shisui_get_market_facts" => Ok(tool_get_market_facts(env)),
                "shisui_get_legacy_signals" => Ok(tool_get_legacy_signals(env)),
                "shisui_get_investor_profile" => Ok(tool_get_investor_profile(env)),
                "shisui_get_history_briefs" => {
                    let lim = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(5) as usize;
                    Ok(tool_get_history_briefs(env, lim))
                }
                "shisui_list_reports" => {
                    list_reports_ro(&env.data_dir).map(|items| json!({ "reports": items }))
                }
                "shisui_read_report" => {
                    let date = args.get("date").and_then(|v| v.as_str());
                    read_report_ro(&env.data_dir, date)
                }
                "shisui_save_daily_report" => {
                    let date = args.get("date").and_then(|v| v.as_str()).unwrap_or("");
                    let md = args
                        .get("advisor_markdown")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let style = args.get("style_id").and_then(|v| v.as_str());
                    let engine = args.get("engine_id").and_then(|v| v.as_str());
                    save_daily_report_controlled(env, date, md, style, engine)
                }
                other => Err(format!("未知 MCP 工具：{other}")),
            };
            let result_payload = match res {
                Ok(val) => json!({
                    "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_else(|_| "{}".to_string()) }],
                    "isError": false
                }),
                Err(err) => json!({
                    "content": [{ "type": "text", "text": err }],
                    "isError": true
                }),
            };
            Some(json!({
                "jsonrpc": "2.0",
                "id": resp_id,
                "result": result_payload
            }))
        }
        "prompts/list" => Some(json!({
            "jsonrpc": "2.0",
            "id": resp_id,
            "result": mcp_prompts_list()
        })),
        "prompts/get" => {
            let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let cfg = load_advisor_config_ro(&env.data_dir);
            let styles = list_styles_ro(&env.data_dir);
            let style_id = args
                .get("style_id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(cfg.default_style_id.as_str());
            let style = styles
                .iter()
                .find(|s| s.id == style_id)
                .or_else(|| styles.first());
            let skill_body = match name {
                "daily-report" => load_skill_markdown(&env.data_dir, "daily-report"),
                "blindspot-audit" => load_skill_markdown(&env.data_dir, "blindspot-audit"),
                "advisor-chat" => load_skill_markdown(&env.data_dir, "advisor-chat"),
                other => {
                    return Some(json!({
                        "jsonrpc": "2.0",
                        "id": resp_id,
                        "error": { "code": -32602, "message": format!("未知提示词：{other}") }
                    }));
                }
            };
            let combined = if let Some(st) = style {
                format!("{skill_body}\n\n## 当前顾问风格：{}\n{}", st.name, st.body)
            } else {
                skill_body
            };
            Some(json!({
                "jsonrpc": "2.0",
                "id": resp_id,
                "result": {
                    "description": format!("拾穗投顾技能：{name}"),
                    "messages": [{
                        "role": "user",
                        "content": { "type": "text", "text": combined }
                    }]
                }
            }))
        }
        _ => Some(json!({
            "jsonrpc": "2.0",
            "id": resp_id,
            "error": { "code": -32601, "message": format!("未支持的 MCP 方法：{method}") }
        })),
    }
}

fn run_mcp_stdio(env: &CliEnv) -> i32 {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut out = stdout.lock();
    let mut line = String::new();

    loop {
        line.clear();
        let Ok(n) = reader.read_line(&mut line) else {
            break;
        };
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        // 同时兼容 Content-Length LSP 帧（大小写无关）与标准 NDJSON 行协议。
        let content_len_rest = trimmed
            .get(..15)
            .filter(|prefix| prefix.eq_ignore_ascii_case("content-length:"))
            .map(|_| &trimmed[15..]);
        let (payload_str, use_content_length) = if let Some(rest) = content_len_rest {
                let len: usize = rest.trim().parse().unwrap_or(0);
                // 跳过后续 header 直至空行
                loop {
                    let mut hdr = String::new();
                    if reader.read_line(&mut hdr).unwrap_or(0) == 0 || hdr.trim().is_empty() {
                        break;
                    }
                }
                if len == 0 || len > 8 * 1024 * 1024 {
                    continue;
                }
                let mut body = vec![0u8; len];
                if reader.read_exact(&mut body).is_err() {
                    break;
                }
                (String::from_utf8_lossy(&body).into_owned(), true)
            } else {
                (trimmed.to_string(), false)
            };

        let Ok(req) = serde_json::from_str::<Value>(&payload_str) else {
            continue;
        };
        if let Some(resp) = handle_mcp_request(env, &req) {
            if let Ok(encoded) = serde_json::to_string(&resp) {
                let write_res = if use_content_length {
                    write!(out, "Content-Length: {}\r\n\r\n{}", encoded.len(), encoded)
                } else {
                    writeln!(out, "{encoded}")
                };
                if write_res.is_err() || out.flush().is_err() {
                    break;
                }
            }
        }
    }
    0
}

fn build_mcp_config_snippet(host: &str, cli_exe: &Path, data_dir: &Path) -> Value {
    let cli_str = strip_windows_verbatim_prefix(cli_exe)
        .to_string_lossy()
        .into_owned();
    let data_str = strip_windows_verbatim_prefix(data_dir)
        .to_string_lossy()
        .into_owned();
    match host.trim().to_ascii_lowercase().as_str() {
        "opencode" => json!({
            "$schema": "https://opencode.ai/config.json",
            "mcp": {
                "shisui": {
                    "type": "local",
                    "command": [cli_str, "mcp"],
                    "enabled": true,
                    "environment": {
                        "SHISUI_DATA_DIR": data_str
                    }
                }
            }
        }),
        "claude" | "claude-code" => json!({
            "mcpServers": {
                "shisui": {
                    "command": cli_str,
                    "args": ["mcp"],
                    "env": {
                        "SHISUI_DATA_DIR": data_str
                    }
                }
            }
        }),
        _ => json!({
            "mcpServers": {
                "shisui": {
                    "type": "stdio",
                    "command": cli_str,
                    "args": ["mcp"],
                    "env": {
                        "SHISUI_DATA_DIR": data_str
                    }
                }
            }
        }),
    }
}

fn parse_opt_value(args: &[String], flag: &str) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        if args[i] == flag {
            return args.get(i + 1).cloned();
        }
        i += 1;
    }
    None
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        println!(
            "shisui-cli v{}\n\nUSAGE:\n  shisui-cli mcp [--readonly] [--data-dir <dir>] [--context-file <file>]\n  shisui-cli export-context [--data-dir <dir>] [--context-file <file>]\n  shisui-cli import-report --date YYYY-MM-DD [--style <id>] [--engine <id>] [--file <md>] [--data-dir <dir>]\n  shisui-cli mcp-config [--host opencode|claude|generic] [--data-dir <dir>]\n  shisui-cli --version",
            env!("CARGO_PKG_VERSION")
        );
        std::process::exit(0);
    }
    if args[0] == "--version" || args[0] == "-V" {
        println!("shisui-cli {}", env!("CARGO_PKG_VERSION"));
        std::process::exit(0);
    }

    let sub = args[0].as_str();
    let rest = &args[1..];
    let data_dir = parse_opt_value(rest, "--data-dir")
        .map(PathBuf::from)
        .unwrap_or_else(default_data_dir);
    let context_file = parse_opt_value(rest, "--context-file").map(PathBuf::from);
    let readonly = rest.iter().any(|a| a == "--readonly");
    let env = CliEnv {
        data_dir,
        context_file,
        readonly,
    };

    match sub {
        "mcp" => std::process::exit(run_mcp_stdio(&env)),
        "export-context" => {
            let out = json!({
                "portfolio": tool_get_portfolio(&env),
                "market": tool_get_market_facts(&env),
                "legacy_signals": tool_get_legacy_signals(&env),
                "investor_profile": tool_get_investor_profile(&env),
                "history": tool_get_history_briefs(&env, 5)
            });
            println!(
                "{}",
                serde_json::to_string_pretty(&out).unwrap_or_else(|_| "{}".to_string())
            );
        }
        "import-report" => {
            let Some(date) = parse_opt_value(rest, "--date") else {
                eprintln!("缺少 --date YYYY-MM-DD 参数");
                std::process::exit(2);
            };
            let style = parse_opt_value(rest, "--style");
            let engine = parse_opt_value(rest, "--engine");
            let md = if let Some(file_path) = parse_opt_value(rest, "--file") {
                match read_text_bounded(Path::new(&file_path), MAX_READ_BYTES) {
                    Ok(t) => t,
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(1);
                    }
                }
            } else {
                let mut raw = Vec::new();
                if let Err(e) = io::stdin()
                    .take(MAX_READ_BYTES + 1)
                    .read_to_end(&mut raw)
                {
                    eprintln!("读取标准输入失败：{e}");
                    std::process::exit(1);
                }
                if raw.len() as u64 > MAX_READ_BYTES {
                    eprintln!("标准输入超过 2 MiB 安全上限，已拒绝导入");
                    std::process::exit(1);
                }
                match String::from_utf8(raw) {
                    Ok(s) => s,
                    Err(_) => {
                        eprintln!("标准输入不是有效的 UTF-8 文本");
                        std::process::exit(1);
                    }
                }
            };
            match save_daily_report_controlled(
                &env,
                &date,
                &md,
                style.as_deref(),
                engine.as_deref(),
            ) {
                Ok(v) => println!(
                    "{}",
                    serde_json::to_string_pretty(&v).unwrap_or_else(|_| "{}".to_string())
                ),
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
        }
        "mcp-config" => {
            let host = parse_opt_value(rest, "--host").unwrap_or_else(|| "opencode".to_string());
            let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("shisui-cli.exe"));
            let snippet = build_mcp_config_snippet(&host, &exe, &env.data_dir);
            println!(
                "{}",
                serde_json::to_string_pretty(&snippet).unwrap_or_else(|_| "{}".to_string())
            );
        }
        other => {
            eprintln!("未知子命令：{other}（请使用 --help 查看用法）");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);
    impl Scratch {
        fn new(tag: &str) -> Self {
            let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("target/test-tmp")
                .join(format!("shisui-cli-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn mcp_initialize_and_tools_list_respect_readonly_flag() {
        let tmp = Scratch::new("mcp-init");
        let env_rw = CliEnv {
            data_dir: tmp.0.clone(),
            context_file: None,
            readonly: false,
        };
        let init = handle_mcp_request(
            &env_rw,
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}),
        )
        .expect("init response");
        assert_eq!(init["result"]["serverInfo"]["name"], "shisui-mcp");

        let tools_rw = handle_mcp_request(
            &env_rw,
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        )
        .unwrap();
        let names_rw: Vec<&str> = tools_rw["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(names_rw.contains(&"shisui_get_full_context"));
        assert!(names_rw.contains(&"shisui_get_portfolio"));
        assert!(names_rw.contains(&"shisui_save_daily_report"));

        let env_ro = CliEnv {
            readonly: true,
            ..env_rw
        };
        let tools_ro = handle_mcp_request(
            &env_ro,
            &json!({"jsonrpc":"2.0","id":3,"method":"tools/list"}),
        )
        .unwrap();
        let names_ro: Vec<&str> = tools_ro["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(!names_ro.contains(&"shisui_save_daily_report"));
    }

    #[test]
    fn portfolio_tool_redacts_absolute_amounts_by_default() {
        let tmp = Scratch::new("privacy");
        fs::write(
            tmp.0.join("holdings.json"),
            r#"[{"code":"510300","name":"沪深300ETF","shares":10000,"cost":3.5}]"#,
        )
        .unwrap();
        let cache = tmp.0.join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::write(
            cache.join("quotes_20261225.json"),
            r#"{"value":[{"code":"510300","price":4.2,"date":"2026-12-25"}]}"#,
        )
        .unwrap();

        let env = CliEnv {
            data_dir: tmp.0.clone(),
            context_file: None,
            readonly: true,
        };
        let res = tool_get_portfolio(&env);
        assert_eq!(res["share_absolute_amounts"], false);
        let item = &res["portfolio"][0];
        assert_eq!(item["code"], "510300");
        assert_eq!(item["weight_pct"], 100.0);
        assert_eq!(item["pnl_pct"], 20.0);
        assert!(item.get("shares").is_none(), "默认隐私模式下不得泄露份额");
        assert!(item.get("market_value").is_none(), "默认隐私模式下不得泄露绝对市值");
        assert!(res["portfolio_summary"].get("total_market_value").is_none());
    }

    #[test]
    fn save_daily_report_preserves_existing_facts_anchor_and_blocks_traversal() {
        let tmp = Scratch::new("save-report");
        let reports = tmp.0.join("reports");
        fs::create_dir_all(&reports).unwrap();
        fs::write(
            reports.join("report_20261225.md"),
            "# 拾穗 · 每日研判 2026-12-25\n\n客观底账原始内容",
        )
        .unwrap();

        let env = CliEnv {
            data_dir: tmp.0.clone(),
            context_file: None,
            readonly: false,
        };
        assert!(save_daily_report_controlled(&env, "../evil", "bad", None, None).is_err());

        let saved = save_daily_report_controlled(
            &env,
            "2026-12-25",
            "## 一、今日核心定调\n估值处于中低位。",
            Some("lidaxiao-value"),
            Some("opencode"),
        )
        .expect("save should succeed");
        assert_eq!(saved["ok"], true);

        let doc = read_report_ro(&tmp.0, Some("2026-12-25")).unwrap();
        assert!(doc["advisor_markdown"]
            .as_str()
            .unwrap()
            .contains("估值处于中低位"));
        assert!(doc["advisor_markdown"]
            .as_str()
            .unwrap()
            .contains("不构成投资建议"));
        assert!(doc["facts_markdown"]
            .as_str()
            .unwrap()
            .contains("客观底账原始内容"));
    }

    #[test]
    fn mcp_prompts_get_loads_daily_report_skill_and_style() {
        let tmp = Scratch::new("prompts");
        let env = CliEnv {
            data_dir: tmp.0.clone(),
            context_file: None,
            readonly: true,
        };
        let res = handle_mcp_request(
            &env,
            &json!({"jsonrpc":"2.0","id":9,"method":"prompts/get","params":{"name":"daily-report","arguments":{"style_id":"lidaxiao-value"}}}),
        )
        .unwrap();
        let text = res["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap();
        assert!(text.contains("今日核心定调"));
        assert!(text.contains("李大霄书籍稳健价值风"));
    }

    #[test]
    fn kline_cache_and_latest_market_snapshot_power_standalone_mcp_tools() {
        let tmp = Scratch::new("kline-and-snap");
        fs::write(
            tmp.0.join("holdings.json"),
            r#"[{"code":"510300","name":"沪深300ETF","shares":10000,"cost":3.5},{"code":"159915","name":"创业板ETF","shares":5000,"cost":2.0}]"#,
        )
        .unwrap();
        let cache = tmp.0.join("cache");
        fs::create_dir_all(&cache).unwrap();
        // 真实桌面缓存文件格式：kline_{sh|sz}{code}_{datalen}_{YYYYMMDD}.json
        fs::write(
            cache.join("kline_sh510300_250_20261224.json"),
            r#"[{"date":"2026-12-24","close":4.00,"volume":100}]"#,
        )
        .unwrap();
        fs::write(
            cache.join("kline_sh510300_1_20261225.json"),
            r#"[{"date":"2026-12-25","close":4.20,"volume":100}]"#,
        )
        .unwrap();
        fs::write(
            cache.join("kline_sz159915_1_20261225.json"),
            r#"[{"date":"2026-12-25","close":2.10,"volume":100}]"#,
        )
        .unwrap();
        fs::write(
            cache.join("latest_market_snapshot.json"),
            serde_json::to_string(&json!({
                "schema": "shisui-market-snapshot/1",
                "indices_pct_scale": "decimal",
                "trade_date": "2026-12-25",
                "core_date": "2026-12-25",
                "data_mode": "online",
                "stale": false,
                "indices": [{"name": "沪深300", "price": 4100.0, "pct": 0.0125}],
                "amount_yi": 15200.5,
                "amount_missing": false,
                "core_quote_stale": false,
                "bond10": 1.72,
                "bond_as_of": "2026-12-25",
                "margin": {"rzye_yi": 18500.2, "pct_float": 2.35, "as_of": "2026-12-24"},
                "adv": 3200,
                "dec": 1800,
                "breadth_missing": false,
                "breadth_stale": false,
                "temperature": 0.0,
                "temperature_missing": false,
                "temperature_stale": true,
                "temperature_reason": "BREADTH_STALE",
                "band": "数据过期",
                "review": {
                    "badge": "估值合理",
                    "summary": "沪深300估值处于中段",
                    "pe": [{"name": "沪深300", "pe": 12.5, "pct": 0.45, "band": "中段", "as_of": "2026-12-25", "status": "available"}]
                }
            }))
            .unwrap(),
        )
        .unwrap();

        let env = CliEnv {
            data_dir: tmp.0.clone(),
            context_file: None,
            readonly: true,
        };
        let pf = tool_get_portfolio(&env);
        assert_eq!(pf["portfolio"].as_array().unwrap().len(), 2);
        assert_eq!(pf["portfolio"][0]["price"], 4.2);
        assert_eq!(pf["portfolio"][0]["quote_date"], "2026-12-25");
        assert_eq!(pf["portfolio"][0]["pnl_pct"], 20.0);
        assert_eq!(pf["portfolio"][1]["price"], 2.1);

        let mk = tool_get_market_facts(&env);
        assert_eq!(mk["source"], "local_cache");
        assert_eq!(mk["market"]["core_date"], "2026-12-25");
        assert_eq!(mk["market"]["indices"][0]["pct"], 1.25);
        assert_eq!(mk["market"]["margin_rzye_yi"]["value"], 18500.2);
        assert_eq!(mk["market"]["amount_yi"]["value"], 15200.5);
        assert_eq!(mk["market"]["breadth_adv"], 3200);

        let leg = tool_get_legacy_signals(&env);
        assert_eq!(leg["advisory_only"], true);
        assert!(leg["temperature"].get("value").is_none(), "过期温度不得输出 0.0");
        assert_eq!(leg["temperature"]["status"], "stale");
        assert_eq!(leg["pe_references"][0]["pct"], 45.0);
    }

    #[test]
    fn save_daily_report_guards_latest_md_on_backdated_import_and_escapes_comment_meta() {
        let tmp = Scratch::new("backdated-and-meta");
        let env = CliEnv {
            data_dir: tmp.0.clone(),
            context_file: None,
            readonly: false,
        };
        save_daily_report_controlled(
            &env,
            "2026-12-26",
            "## 最新期正文",
            Some("lidaxiao-value"),
            Some("opencode"),
        )
        .expect("latest save");
        let latest_before = fs::read_to_string(tmp.0.join("reports/latest.md")).unwrap();
        assert!(latest_before.contains("最新期正文"));

        // 补录旧日期不得覆盖 latest.md，且包含 --> 的 style_id 仍能合法 JSON 反序列化
        save_daily_report_controlled(
            &env,
            "2026-12-20",
            "## 历史补录正文",
            Some("arrow-->style"),
            Some("opencode"),
        )
        .expect("backdated save");
        let latest_after = fs::read_to_string(tmp.0.join("reports/latest.md")).unwrap();
        assert_eq!(latest_after, latest_before, "历史补录不得覆盖 latest.md");

        let old_doc = read_report_ro(&tmp.0, Some("2026-12-20")).unwrap();
        assert_eq!(old_doc["meta"]["style_id"], "arrow-->style");

        // 所有无 id 的 JSON-RPC 通知均应静默忽略
        assert!(handle_mcp_request(&env, &json!({"jsonrpc":"2.0","method":"initialized"})).is_none());
        assert!(handle_mcp_request(&env, &json!({"jsonrpc":"2.0","method":"notifications/cancelled"})).is_none());
    }
}
