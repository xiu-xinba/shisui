//! 每日研判报告：无界面拉取行情 + 计算技术观察，生成 Markdown。
//! 由 `Shisui.exe --report` 调用，供 Windows 计划任务在收盘后自动运行。
//!
//! 1.2.13 起市场结论全部来自 `valuation::MarketReview`（规则版本/状态/原因码），
//! 本文件只负责排版；技术指标归入「技术观察」，不输出加减仓或仓位比例。
use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::core::data::{self, MarketSnapshot};
use crate::core::signals::{self, TechView};
use crate::core::store::{self, Holding};
use crate::core::valuation::Status;

struct HoldingResult {
    holding: Holding,
    tech: Option<TechView>,
    /// 独立于技术观察的报价：30 条行情不足以算技术指标时，仍可用于组合市值。
    price: Option<f64>,
    quote_date: Option<String>,
    quote_source: Option<String>,
    error: Option<String>,
}

/// 组合汇总口径：市值与成本各自覆盖“有份额且该字段有效”的持仓，
/// 浮动盈亏只累计“价格与成本同时具备”的持仓，避免缺成本被当成 0 成本。
#[derive(Debug, Default)]
struct PortfolioTotals {
    mv: f64,
    cost: f64,
    cost_count: usize,
    pnl_mv: f64,
    pnl_cost: f64,
    pnl_count: usize,
    missing_price: usize,
    missing_cost: usize,
    excluded: usize,
    failed: usize,
    tone_strong: usize,
    tone_weak: usize,
    tone_neutral: usize,
}

impl PortfolioTotals {
    fn pnl(&self) -> f64 {
        self.pnl_mv - self.pnl_cost
    }

    fn pnl_pct(&self) -> Option<f64> {
        if self.pnl_cost.is_finite() && self.pnl_cost > 0.0 {
            Some(self.pnl_mv / self.pnl_cost - 1.0)
        } else {
            None
        }
    }
}

/// 拉取最新行情（强刷绕过当日缓存读取，缓存文件保留到新内容原子覆盖；
/// 失败时回退到最后好数据并标记 stale），生成报告。
pub fn generate_daily_report(target_date: NaiveDate) -> Result<PathBuf> {
    let snap = data::fetch_market(true).context("行情拉取失败")?;
    generate_daily_report_from_snapshot(target_date, &snap)
}

/// 日报生产逻辑（快照之后的取数/渲染/写盘）；独立入口便于离线夹具回放，
/// 真实 `--report` 仍先经 `fetch_market(true)` 取得同结构快照。
fn generate_daily_report_from_snapshot(target_date: NaiveDate, snap: &MarketSnapshot) -> Result<PathBuf> {
    let data_dir = store::data_dir();
    generate_daily_report_with(
        target_date,
        snap,
        &data_dir,
        store::load_holdings,
        data::holding_quotes,
        |symbol, datalen| data::sina_kline_with(symbol, datalen, true),
    )
}

/// 渲染客观底账 Markdown（快照之后的持仓/行情/技术观察/沪深300段），供 `--report` 与手动深度研报复用。
#[allow(clippy::too_many_arguments)]
fn render_facts_markdown_with<H, Q, K>(
    target: &str,
    snap: &MarketSnapshot,
    data_dir: &Path,
    load_holdings: H,
    holding_quotes: Q,
    kline: K,
) -> Result<String>
where
    H: FnOnce() -> Result<Vec<Holding>>,
    Q: Fn(&[String], bool) -> Vec<data::QuotePoint>,
    K: Fn(&str, u32) -> Result<data::Cached<Vec<data::IndexPoint>>>,
{
    let mut results = Vec::new();
    for h in load_holdings().context("读取持仓失败")? {
        if h.code.trim().is_empty() {
            results.push(HoldingResult {
                holding: h,
                tech: None,
                price: None,
                quote_date: None,
                quote_source: None,
                error: Some("代码为空，未计算技术观察".into()),
            });
            continue;
        }
        let Some(symbol) = store::sina_symbol(&h.code) else {
            results.push(HoldingResult {
                holding: h,
                tech: None,
                price: None,
                quote_date: None,
                quote_source: None,
                error: Some("代码格式无效（需 6 位数字）".into()),
            });
            continue;
        };
        let points = kline(&symbol, 250).map(|c| c.value);
        let price = points
            .as_ref()
            .ok()
            .and_then(|p| p.last().map(|x| x.close))
            .filter(|p| p.is_finite() && *p > 0.0);
        let outcome = points
            .map_err(|e| format!("{e:#}"))
            .and_then(|points| {
                let closes: Vec<f64> = points.iter().map(|p| p.close).collect();
                signals::technical_observations(&h.code, &h.name, &closes)
            });
        match outcome {
            Ok(tech) => results.push(HoldingResult {
                holding: h,
                tech: Some(tech),
                price,
                quote_date: None,
                quote_source: None,
                error: None,
            }),
            Err(e) => results.push(HoldingResult {
                holding: h,
                tech: None,
                price,
                quote_date: None,
                quote_source: None,
                error: Some(e),
            }),
        }
    }

    // B3.2：日报与桌面共用 holding_quotes；技术观察的 250 条只用于指标。
    let codes: Vec<String> = results.iter().map(|r| r.holding.code.trim().to_string()).collect();
    let quote_map: std::collections::BTreeMap<String, data::QuotePoint> = holding_quotes(&codes, true)
        .into_iter()
        .map(|q| (q.code.clone(), q))
        .collect();
    for r in &mut results {
        if let Some(q) = quote_map.get(r.holding.code.trim()) {
            r.price = q.price;
            r.quote_date = if q.date.is_empty() { None } else { Some(q.date.clone()) };
            r.quote_source = Some(if let Some(e) = &q.error { format!("{}：{e}", q.source) } else { q.source.clone() });
        }
    }
    let md = render(target, snap, &results);
    // 1.6.0：追加只读沪深300研究数据段；只读本地 DB，失败/缺失只写入缺口，绝不阻塞既有日报。
    Ok(format!("{md}\n{}", hs300_section_for_report(data_dir, target)))
}

/// 日报生产核心：数据目录与取数闭包可注入，生产入口始终传真实 `store::data_dir`/网络取数；
/// 离线回放只替换缓存目录与网络前置，不触碰全局 APPDATA。
#[allow(clippy::too_many_arguments)]
fn generate_daily_report_with<H, Q, K>(
    target_date: NaiveDate,
    snap: &MarketSnapshot,
    data_dir: &Path,
    load_holdings: H,
    holding_quotes: Q,
    kline: K,
) -> Result<PathBuf>
where
    H: FnOnce() -> Result<Vec<Holding>>,
    Q: Fn(&[String], bool) -> Vec<data::QuotePoint>,
    K: Fn(&str, u32) -> Result<data::Cached<Vec<data::IndexPoint>>>,
{
    let target = target_date.format("%Y-%m-%d").to_string();
    ensure_target_matches_core(&target, &snap.core_date)?;
    let md = render_facts_markdown_with(&target, snap, data_dir, load_holdings, holding_quotes, kline)?;
    let dir = data_dir.join("reports");
    write_report_files(&dir, &target, &md)
}

/// 报告文件名只由目标交易日决定；涨跌家数/核心行情日不得参与命名。
fn report_file_name(target: &str) -> String {
    format!("report_{}.md", target.replace('-', ""))
}

/// 目标日必须与沪深300核心行情日一致；不一致时拒绝生成，绝不静默写错日报告。
fn ensure_target_matches_core(target: &str, core: &str) -> Result<()> {
    let core = core.trim();
    if core.is_empty() {
        return Err(anyhow!("核心行情日缺失，未生成报告（目标日 {target}）"));
    }
    if core != target {
        return Err(anyhow!(
            "报告目标日 {target} 与核心行情日 {core} 不一致，未生成报告"
        ));
    }
    Ok(())
}

/// 写入目标日报告并更新 latest.md；其他交易日文件保持原样。
fn write_report_files(dir: &Path, target: &str, md: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(dir).context("创建 reports 目录失败")?;
    let path = dir.join(report_file_name(target));
    store::write_atomic(&path, md.as_bytes())
        .with_context(|| format!("写入 {} 失败", path.display()))?;
    // latest.md 更新失败不能完全静默：失败原因落盘 latest_error.txt，
    // 状态页（AppStatus.latest_write_error）会显示；成功时清除旧记录。
    let latest_path = dir.join("latest.md");
    if let Err(e) = store::write_atomic(&latest_path, md.as_bytes()) {
        let _ = std::fs::write(dir.join("latest_error.txt"), format!("{e:#}"));
    } else {
        let _ = std::fs::remove_file(dir.join("latest_error.txt"));
    }
    Ok(path)
}

/// 读取最近一次 latest.md 写入失败的原因（无则 None）。
pub fn latest_write_error() -> Option<String> {
    let text = std::fs::read_to_string(store::data_dir().join("reports").join("latest_error.txt"))
        .ok()?;
    let trimmed = text.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

/// 单个每日研判报告最大可读字节数（2 MiB），防止异常大文件耗尽内存。
pub const MAX_REPORT_READ_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyReportItem {
    /// 8 位日期标识（`YYYYMMDD`），仅含 ASCII 数字。
    pub id: String,
    /// 人类可读日期（`YYYY-MM-DD`）。
    pub date: String,
    /// 内部文件名（`report_YYYYMMDD.md`）。
    pub file_name: String,
    pub size_bytes: u64,
    pub updated_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyReportDoc {
    pub id: String,
    pub date: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub updated_at: Option<String>,
    pub content: String,
}

/// 严格校验报告 ID：只接受 `YYYYMMDD` 或 `YYYY-MM-DD` 的有效日历日期，
/// 拒绝路径分隔符、`..`、控制字符与任意文件名。
pub fn normalize_report_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let digits = if trimmed.len() == 8 && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        trimmed.to_string()
    } else if trimmed.len() == 10 {
        let bytes = trimmed.as_bytes();
        if bytes[4] == b'-'
            && bytes[7] == b'-'
            && bytes[0..4].iter().all(u8::is_ascii_digit)
            && bytes[5..7].iter().all(u8::is_ascii_digit)
            && bytes[8..10].iter().all(u8::is_ascii_digit)
        {
            format!("{}{}{}", &trimmed[0..4], &trimmed[5..7], &trimmed[8..10])
        } else {
            return Err("报告日期编号无效（需 YYYYMMDD 或 YYYY-MM-DD）".to_string());
        }
    } else {
        return Err("报告日期编号无效（需 YYYYMMDD 或 YYYY-MM-DD）".to_string());
    };
    NaiveDate::parse_from_str(&digits, "%Y%m%d")
        .map_err(|_| "报告日期编号不是有效日期".to_string())?;
    Ok(digits)
}

fn format_report_date(id: &str) -> String {
    format!("{}-{}-{}", &id[0..4], &id[4..6], &id[6..8])
}

fn is_symlink_or_reparse(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x0400 != 0 {
            return true;
        }
    }
    false
}

fn format_modified_cst(meta: &std::fs::Metadata) -> Option<String> {
    let mtime = meta.modified().ok()?;
    let dt: chrono::DateTime<chrono::Utc> = mtime.into();
    let offset = chrono::FixedOffset::east_opt(8 * 3600)?;
    Some(dt.with_timezone(&offset).format("%Y-%m-%d %H:%M").to_string())
}

/// 列出指定 `reports` 目录下的所有合法每日研判报告（按日期倒序，最新在前）。
pub fn list_daily_reports_in(reports_dir: &Path) -> Result<Vec<DailyReportItem>, String> {
    if !reports_dir.exists() {
        return Ok(Vec::new());
    }
    let dir_meta = std::fs::symlink_metadata(reports_dir)
        .map_err(|e| format!("读取报告目录元信息失败：{e}"))?;
    if is_symlink_or_reparse(&dir_meta) || !dir_meta.is_dir() {
        return Err("报告目录无效或为符号链接，拒绝读取".to_string());
    }
    let entries =
        std::fs::read_dir(reports_dir).map_err(|e| format!("读取报告目录失败：{e}"))?;
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(stem) = name.strip_prefix("report_").and_then(|s| s.strip_suffix(".md")) else {
            continue;
        };
        if stem.len() != 8 || !stem.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(id) = normalize_report_id(stem) else {
            continue;
        };
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if is_symlink_or_reparse(&meta) || !meta.is_file() || meta.len() > MAX_REPORT_READ_BYTES {
            continue;
        }
        items.push(DailyReportItem {
            date: format_report_date(&id),
            id,
            file_name: name,
            size_bytes: meta.len(),
            updated_at: format_modified_cst(&meta),
        });
    }
    items.sort_by(|a, b| b.id.cmp(&a.id));
    Ok(items)
}

/// 从指定 `reports` 目录安全读取单份每日研判报告；`id` 为 `None` 时自动读取最新一份。
pub fn read_daily_report_in(
    reports_dir: &Path,
    id: Option<&str>,
) -> Result<DailyReportDoc, String> {
    let target_id = match id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => normalize_report_id(raw)?,
        None => {
            let list = list_daily_reports_in(reports_dir)?;
            list.into_iter()
                .next()
                .map(|item| item.id)
                .ok_or_else(|| "暂无可查看的每日研判报告".to_string())?
        }
    };
    let file_name = format!("report_{target_id}.md");
    let path = reports_dir.join(&file_name);
    let meta = std::fs::symlink_metadata(&path)
        .map_err(|_| format!("未找到日期为 {} 的每日研判报告", format_report_date(&target_id)))?;
    if is_symlink_or_reparse(&meta) || !meta.is_file() {
        return Err("报告文件不是常规文件或为符号链接，拒绝读取".to_string());
    }
    if meta.len() > MAX_REPORT_READ_BYTES {
        return Err("报告文件超过 2MB 上限，拒绝读取".to_string());
    }
    let root_canon = reports_dir
        .canonicalize()
        .map_err(|e| format!("报告目录不可用：{e}"))?;
    let file_canon = path
        .canonicalize()
        .map_err(|e| format!("报告文件不可访问：{e}"))?;
    if !file_canon.starts_with(&root_canon) {
        return Err("报告文件路径越界，拒绝读取".to_string());
    }
    let file = std::fs::File::open(&file_canon).map_err(|e| format!("打开报告失败：{e}"))?;
    let mut buf = Vec::new();
    file.take(MAX_REPORT_READ_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("读取报告内容失败：{e}"))?;
    if buf.len() as u64 > MAX_REPORT_READ_BYTES {
        return Err("报告文件超过 2MB 上限，拒绝读取".to_string());
    }
    let content = String::from_utf8(buf).map_err(|_| "报告文件不是有效的 UTF-8 文本".to_string())?;
    Ok(DailyReportDoc {
        date: format_report_date(&target_id),
        id: target_id,
        file_name,
        size_bytes: meta.len(),
        updated_at: format_modified_cst(&meta),
        content,
    })
}

/// 将已读取的每日研判报告原子导出到用户指定本地路径（拒绝 UNC/设备路径与符号链接目标）。
pub fn export_daily_report_to(dest: &Path, doc: &DailyReportDoc) -> Result<String, String> {
    if store::is_disallowed_local_path(dest, dest.to_str()) {
        return Err("拒绝导出到网络共享或设备路径（UNC）".to_string());
    }
    if let Ok(meta) = std::fs::symlink_metadata(dest) {
        if is_symlink_or_reparse(&meta) || meta.is_dir() {
            return Err("导出目标为目录或符号链接，拒绝覆盖".to_string());
        }
    }
    store::write_atomic(dest, doc.content.as_bytes())
        .map_err(|e| format!("导出报告失败：{e:#}"))?;
    Ok(dest.display().to_string())
}

pub fn list_daily_reports() -> Result<Vec<DailyReportItem>, String> {
    list_daily_reports_in(&store::data_dir().join("reports"))
}

pub fn read_daily_report(id: Option<String>) -> Result<DailyReportDoc, String> {
    read_daily_report_in(&store::data_dir().join("reports"), id.as_deref())
}

/// 每日深度研报与原始客观底账之间的稳定锚点。
pub const REPORT_FACTS_ANCHOR: &str = "<!-- shisui-facts-anchor -->";
const REPORT_META_PREFIX: &str = "<!-- shisui-report-meta: ";
const REPORT_META_SUFFIX: &str = " -->";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportMeta {
    pub engine_id: String,
    pub style_id: String,
    pub style_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub core_date: String,
    pub generated_at: String,
    #[serde(default)]
    pub degraded: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub degraded_reason: Option<String>,
    #[serde(default)]
    pub based_on_latest_trading_day: bool,
}

/// 强制校验并补齐投顾免责声明与风格边界声明。
pub fn ensure_advisor_disclaimer(md: &str, style_id: &str) -> String {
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

/// 将 AI 深度研报段与客观底账通过稳定锚点合入单份 Markdown 文件。
pub fn compose_advisor_daily_report(
    meta: &ReportMeta,
    ai_body: &str,
    facts_md: &str,
) -> String {
    let cleaned_ai = ai_body.replace(REPORT_FACTS_ANCHOR, "").trim().to_string();
    let guarded_ai = ensure_advisor_disclaimer(&cleaned_ai, &meta.style_id);
    let meta_json = serde_json::to_string(meta)
        .unwrap_or_else(|_| "{}".to_string())
        .replace("-->", "--\\u003e");
    format!(
        "{REPORT_META_PREFIX}{meta_json}{REPORT_META_SUFFIX}\n{guarded_ai}\n\n{REPORT_FACTS_ANCHOR}\n{facts_md}"
    )
}

/// 拆分单份研报 Markdown：返回 `(meta, ai_body, facts_md)`；无锚点的旧版报告完整归为 `facts_md`。
pub fn split_report_sections(content: &str) -> (Option<ReportMeta>, Option<String>, String) {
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
            let json_str = &rest[..end_idx];
            if let Ok(parsed) = serde_json::from_str::<ReportMeta>(json_str) {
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

/// 纯函数日期锚定：周末/节假日/盘中未收盘时自动锚定 `snap_core_date` 并标记 `based_on_latest_trading_day = true`。
pub fn resolve_manual_report_date_for(
    snap_core_date: &str,
    requested_id: Option<&str>,
    today_cst: NaiveDate,
    after_close: bool,
) -> Result<(String, bool), String> {
    let core_trimmed = snap_core_date.trim();
    if core_trimmed.is_empty() {
        return Err("核心行情日缺失，无法锚定研报日期".to_string());
    }
    let core_id = normalize_report_id(core_trimmed)
        .map_err(|_| format!("核心行情日格式无效：{core_trimmed}"))?;
    let core_fmt = format_report_date(&core_id);

    if let Some(raw) = requested_id.map(str::trim).filter(|s| !s.is_empty()) {
        let req_id = normalize_report_id(raw)?;
        let req_fmt = format_report_date(&req_id);
        let today_id = today_cst.format("%Y%m%d").to_string();
        let based = req_id != today_id || !after_close;
        return Ok((req_fmt, based));
    }

    let today_id = today_cst.format("%Y%m%d").to_string();
    let based_on_latest = core_id != today_id || !after_close;
    Ok((core_fmt, based_on_latest))
}

pub fn resolve_manual_report_date(
    snap_core_date: &str,
    requested_id: Option<&str>,
) -> Result<(String, bool), String> {
    use chrono::Timelike;
    let offset = chrono::FixedOffset::east_opt(8 * 3600).expect("valid UTC+8 offset");
    let now_cst = chrono::Utc::now().with_timezone(&offset);
    let after_close = now_cst.hour() >= 15;
    resolve_manual_report_date_for(snap_core_date, requested_id, now_cst.date_naive(), after_close)
}

pub fn generate_facts_markdown_for_snapshot(
    target_date: &str,
    snap: &MarketSnapshot,
    data_dir: &Path,
) -> Result<String, String> {
    let id = normalize_report_id(target_date)?;
    let formatted = format_report_date(&id);
    render_facts_markdown_with(
        &formatted,
        snap,
        data_dir,
        store::load_holdings,
        data::holding_quotes,
        |symbol, datalen| data::sina_kline_with(symbol, datalen, false),
    )
    .map_err(|e| format!("{e:#}"))
}

pub fn write_report_files_in(dir: &Path, target: &str, md: &str) -> Result<PathBuf, String> {
    write_report_files(dir, target, md).map_err(|e| format!("{e:#}"))
}

fn portfolio_totals(results: &[HoldingResult]) -> PortfolioTotals {
    let mut t = PortfolioTotals::default();
    for r in results {
        match &r.tech {
            None => t.failed += 1,
            Some(v) => match v.tone {
                signals::TechTone::Strong => t.tone_strong += 1,
                signals::TechTone::Weak => t.tone_weak += 1,
                signals::TechTone::Neutral => t.tone_neutral += 1,
            },
        }

        let shares = r.holding.shares;
        if !shares.is_finite() || shares <= 0.0 {
            continue;
        }
        let price = r
            .price
            .filter(|p| p.is_finite() && *p > 0.0);
        let has_cost = r.holding.cost.is_finite() && r.holding.cost != 0.0;

        if let Some(p) = price {
            t.mv += shares * p;
            if has_cost {
                t.pnl_mv += shares * p;
                t.pnl_cost += shares * r.holding.cost;
                t.pnl_count += 1;
            }
        }
        if has_cost {
            t.cost += shares * r.holding.cost;
            t.cost_count += 1;
        } else {
            t.missing_cost += 1;
        }
        if price.is_none() {
            t.missing_price += 1;
        }
        if price.is_none() || !has_cost {
            t.excluded += 1;
        }
    }
    t
}

fn status_label(s: Status) -> &'static str {
    match s {
        Status::Available => "可用",
        Status::Stale => "过期",
        Status::Missing => "缺失",
        Status::InsufficientSample => "样本不足",
        Status::NotApplicable => "不适用",
    }
}

fn reason_or_fallback<'a>(reason: &'a str, fallback: &'a str) -> &'a str {
    if reason.trim().is_empty() {
        fallback
    } else {
        reason
    }
}

fn tone_label(t: signals::TechTone) -> &'static str {
    match t {
        signals::TechTone::Strong => "偏强",
        signals::TechTone::Weak => "偏弱",
        signals::TechTone::Neutral => "中性",
    }
}

fn render(report_date: &str, snap: &MarketSnapshot, results: &[HoldingResult]) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# 拾穗 · 每日研判 {}", report_date);
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "> 依据《李大霄投资战略（第三版）》与巴菲特股东信的框架量化推演。**框架推演不代表李大霄本人或巴菲特观点，不构成投资建议。**"
    );
    if snap.stale {
        let _ = writeln!(out, "> ⚠️ 本次部分数据为缓存回退，可能不是最新交易日。");
    }
    let _ = writeln!(out);

    // ---------- 0. 规则与结论 ----------
    let review = &snap.review;
    let review_ok = !review.pe.is_empty() || !review.market.is_empty();
    let _ = writeln!(out, "## 一、市场观察（规则版本 {}）", review.rule_version);
    let _ = writeln!(out);
    if !review_ok {
        let _ = writeln!(
            out,
            "**价值研判模块未运行**：本快照缺少市场观察（可能来自旧版本缓存）。请刷新行情后查看。\n"
        );
    } else {
        let _ = writeln!(out, "**评估日 {} · 徽标：{}**\n", review.eval_date, review.badge);
        let _ = writeln!(out, "{}\n", review.summary);
        for c in &review.conflicts {
            let _ = writeln!(out, "> ⚠️ {}", c);
        }
        if !review.conflicts.is_empty() {
            let _ = writeln!(out);
        }
        // 观察清单：事实 / 状态 / 截至 / 原因码
        let _ = writeln!(out, "| 观察 | 数值 | 状态 | 截至 | 原因码 |");
        let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
        let obs_iter = review
            .market
            .iter()
            .map(|o| (o.label.as_str(), o.value.as_deref().unwrap_or("—"), o.status, o.as_of.as_deref().unwrap_or("—"), o.reason.as_str()));
        for (label, value, status, as_of, reason) in obs_iter {
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} | {} |",
                label,
                value,
                status_label(status),
                as_of,
                reason
            );
        }
        let _ = writeln!(out);
    }

    // ---------- 市场快照 ----------
    let _ = writeln!(out, "## 二、市场快照");
    let _ = writeln!(out);
    let _ = writeln!(out, "| 指标 | 数值 |");
    let _ = writeln!(out, "| --- | --- |");
    let _ = writeln!(out, "| 报告目标日 | {} |", report_date);
    let _ = writeln!(out, "| 核心行情日 | {} |", if snap.core_date.is_empty() { "—" } else { &snap.core_date });
    let _ = writeln!(out, "| 数据日期 | {} |", snap.trade_date);
    if snap.pack_id.is_some() || snap.pack_hash.is_some() {
        let pid = snap.pack_id.as_deref().unwrap_or("—");
        let as_of = snap.pack_as_of.as_deref().unwrap_or("—");
        let hash = snap.pack_hash.as_deref().unwrap_or("—");
        let _ = writeln!(out, "| 本地 Pack | {}（as_of {}，manifest sha256 {}） |", pid, as_of, hash);
    }
    let temperature_missing =
        snap.temperature_missing || !snap.temperature.is_finite() || snap.temperature < 0.0;
    if temperature_missing || snap.temperature_stale {
        let fallback = if snap.temperature_stale {
            "TEMPERATURE_INPUT_STALE"
        } else {
            "TEMPERATURE_INPUT_MISSING"
        };
        let reason = reason_or_fallback(&snap.temperature_reason, fallback);
        let _ = writeln!(out, "| 市场温度 | —（{}） |", reason);
    } else {
        let _ = writeln!(out, "| 市场温度 | {:.1} / 100（{}） |", snap.temperature, snap.band);
    }
    let breadth_missing = snap.breadth_missing || (snap.adv == 0 && snap.dec == 0);
    if breadth_missing || snap.breadth_stale {
        let fallback = if snap.breadth_stale {
            "BREADTH_STALE"
        } else {
            "BREADTH_UNAVAILABLE"
        };
        let reason = reason_or_fallback(&snap.breadth_reason, fallback);
        let _ = writeln!(out, "| 涨跌家数 | —（{}） |", reason);
    } else {
        let _ = writeln!(
            out,
            "| 涨跌家数 | 上涨 {} / 下跌 {} / 平盘 {} |",
            snap.adv, snap.dec, snap.flat
        );
    }
    if snap.amount_missing {
        let _ = writeln!(out, "| 两市成交额 | —（AMOUNT_MISSING） |");
    } else {
        let _ = writeln!(out, "| 两市成交额 | {} |", amount(snap.amount_yi));
    }
    if snap.vol_missing || snap.vol_stale {
        let fallback = if snap.vol_stale {
            "VOLUME_STALE"
        } else {
            "VOLUME_SERIES_EMPTY"
        };
        let reason = reason_or_fallback(&snap.vol_reason, fallback);
        let _ = writeln!(out, "| 量能 120 日分位 | —（{}） |", reason);
    } else {
        let _ = writeln!(
            out,
            "| 量能 120 日分位 | {:.0}% |",
            snap.vol_pct * 100.0
        );
    }
    if snap.price_stale {
        let _ = writeln!(out, "| 沪深300 | —（PRICE_STALE） |");
    } else if snap.price_missing || !snap.last_price.is_finite() || snap.last_price <= 0.0 {
        let _ = writeln!(out, "| 沪深300 | —（PRICE_MISSING） |");
    } else if snap.pct_missing {
        let _ = writeln!(out, "| 沪深300 | {:.2}（PCT_MISSING） |", snap.last_price);
    } else if snap.core_quote_stale {
        let _ = writeln!(out, "| 沪深300 | {:.2}（CORE_QUOTE_STALE） |", snap.last_price);
    } else {
        let _ = writeln!(
            out,
            "| 沪深300 | {:.2}（{:+.2}%） |",
            snap.last_price,
            snap.last_pct * 100.0
        );
    }
    if let Some(spread) = snap.spread20 {
        let _ = writeln!(
            out,
            "| 结构分化 | 上证50 − 创业板50 近 20 日收益差 {:+.1}% |",
            spread * 100.0
        );
    } else {
        let _ = writeln!(out, "| 结构分化 | —（数据不可用） |");
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "> 各分项指标的截至日期见对应章节。");
    let _ = writeln!(out);

    if !snap.indices.is_empty() {
        let _ = writeln!(out, "**当日指数**\n");
        for idx in &snap.indices {
            let _ = writeln!(
                out,
                "- {} {:.2}（{:+.2}%）",
                idx.name,
                idx.price,
                idx.pct * 100.0
            );
        }
        let _ = writeln!(out);
    }

    if !snap.risks.is_empty() {
        let _ = writeln!(out, "**风险提示**\n");
        for r in &snap.risks {
            let _ = writeln!(out, "- 【{}】{}", r.level, r.text);
        }
        let _ = writeln!(out);
    }

    // ---------- 估值证据（含状态/原因码） ----------
    let _ = writeln!(out, "## 三、估值证据（PE 分位与股债差）");
    let _ = writeln!(out);
    if !review_ok {
        let _ = writeln!(out, "估值证据不可用（模块未运行）。\n");
    } else {
        let _ = writeln!(out, "### PE 分位（每指数各算各的）\n");
        let _ = writeln!(
            out,
            "| 指数 | PE | 窗口 | 样本 | 分位 | 分档 | 截至 | 状态 | 原因码 |"
        );
        let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- | --- | --- |");
        for p in &review.pe {
            let window = format!(
                "{}…{}",
                p.window_start.clone().unwrap_or_default(),
                p.window_end.clone().unwrap_or_default()
            );
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                p.name,
                p.pe.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into()),
                window,
                p.sample,
                p.pct.map(|v| format!("{:.0}%", v * 100.0))
                    .unwrap_or_else(|| "—".into()),
                p.band
                    .clone()
                    .unwrap_or_else(|| "未知（不出分档）".into()),
                p.as_of.clone().unwrap_or_default(),
                status_label(p.status),
                p.reason
            );
        }
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "> PE 分位口径：同指数、同口径的有限正 PE；近 5 个自然年窗口、样本 ≥500（不足则未知）；并列按「低于 + 0.5×等于」计。点位分位只作价格背景，不作估值证据。\n"
        );

        let _ = writeln!(out, "### 股债差（同标的、同币种、同口径、同一有效日期）\n");
        for (name, s) in [
            ("股息率差（股息率 − 10Y 国债）", &review.dividend_spread),
            ("盈利收益率差（1/PE − 10Y 国债，沪深300）", &review.earnings_spread),
        ] {
            let value = s
                .value
                .map(|v| format!("{v:+.2} 个百分点"))
                .unwrap_or_else(|| "—".into());
            let pct = s
                .pct
                .map(|p| format!("，历史分位 {:.0}%", p * 100.0))
                .unwrap_or_default();
            let as_of = s.as_of.clone().unwrap_or_default();
            let history = match (s.history_value, s.history_as_of.as_deref()) {
                (Some(v), Some(d)) => format!("；历史参考 {v:+.2} 个百分点（{d}）"),
                _ => String::new(),
            };
            let _ = writeln!(
                out,
                "- {}：{}（截至 {}{}{}；状态 {}；原因码 {}）",
                name,
                value,
                as_of,
                pct,
                history,
                status_label(s.status),
                s.reason
            );
            let _ = writeln!(out, "  - 口径：{}", s.detail);
        }
        let _ = writeln!(out);
        if let Some(d) = &snap.dividend {
            let _ = writeln!(
                out,
                "- 沪深300 股息率：{:.2}%（较 20 个交易日前 {:+.2} 个百分点，{} 口径）",
                d.dy, d.chg20, d.date
            );
        }
        if let Some(b) = snap.bond10 {
            let as_of = snap
                .bond_as_of
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("—");
            let _ = writeln!(out, "- 10 年期国债收益率：{b:.2}%（截至 {as_of}）");
        }
        let _ = writeln!(out);
    }

    // ---------- 杠杆与资金 ----------
    let _ = writeln!(out, "## 四、杠杆与资金面");
    let _ = writeln!(out);
    match &snap.margin {
        Some(m) => {
            let as_of = if m.as_of.trim().is_empty() { "—" } else { m.as_of.as_str() };
            let _ = writeln!(
                out,
                "- 融资余额 {}，占流通市值 {}（截至 {}）",
                fmt_margin_amount(m.rzye_yi),
                fmt_margin_pct(m.pct_float),
                as_of
            );
            let _ = writeln!(
                out,
                "- 融资余额 20 日变化 {}，近 10 日融资净买入 {}",
                fmt_margin_chg20(m.chg20),
                fmt_margin_net_buy(m.net_buy_10d_yi)
            );
        }
        None => {
            let _ = writeln!(out, "- 两融数据不可用。");
        }
    }
    match snap.etf_vol_pct {
        Some(v) => {
            let _ = writeln!(
                out,
                "- 宽基 ETF（510300）成交活跃度 60 日分位 {:.0}%（份额级数据不可得，以成交活跃度为代理）",
                v * 100.0
            );
        }
        None => {
            let _ = writeln!(out, "- ETF 成交活跃度不可用。");
        }
    }
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "> 汇金 / 社保 / 外资动向无公开实时数据，需人工跟踪，本报告不臆测。\n"
    );

    // ---------- 技术观察 ----------
    let _ = writeln!(out, "## 五、技术观察（不含交易指令）");
    let _ = writeln!(out);
    if results.is_empty() {
        let _ = writeln!(out, "暂无持仓。可在软件「持仓」页添加，或从截图 OCR 导入。\n");
    } else {
        let _ = writeln!(
            out,
            "| 代码 | 名称 | 现价 | 成本 | 份额 | 浮动盈亏 | 技术语气 | 观察 |"
        );
        let _ = writeln!(
            out,
            "| --- | --- | --- | --- | --- | --- | --- | --- |"
        );
        for r in results {
            let name = if !r.holding.name.trim().is_empty() {
                r.holding.name.as_str()
            } else {
                r.tech.as_ref().map(|v| v.name.as_str()).unwrap_or("—")
            };
            let price = r.price.filter(|p| p.is_finite() && *p > 0.0);
            let price_text = price.map(|p| format!("{p:.3}")).unwrap_or_else(|| "—".into());
            let cost = if r.holding.cost.is_finite() && r.holding.cost != 0.0 {
                format!("{:.3}", r.holding.cost)
            } else {
                "—".to_string()
            };
            let shares = shares_label(r.holding.shares);
            let pnl = match (price, r.holding.cost.is_finite() && r.holding.cost > 0.0) {
                (Some(p), true) => format!("{:+.1}%", (p / r.holding.cost - 1.0) * 100.0),
                _ => "—".to_string(),
            };
            let (tone, obs) = match &r.tech {
                Some(v) => (tone_label(v.tone).to_string(), format!("{} 条", v.observations.len())),
                None => ("证据不足".to_string(), "—".to_string()),
            };
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} | {} | {} | {} | {} |",
                r.holding.code, name, price_text, cost, shares, pnl, tone, obs
            );
        }
        let quote_notes: Vec<String> = results
            .iter()
            .filter_map(|r| {
                let d = r.quote_date.as_deref()?;
                let s = r.quote_source.as_deref().unwrap_or("报价");
                Some(format!("{} {}（{}）", r.holding.code, d, s))
            })
            .collect();
        if !quote_notes.is_empty() {
            let _ = writeln!(out, "\n报价来源：{}。", quote_notes.join("；"));
        }
        let _ = writeln!(out);

        let _ = writeln!(out, "### 观察明细");
        let _ = writeln!(out);
        for r in results {
            match &r.tech {
                Some(v) => {
                    let _ = writeln!(out, "**{} {} —— 技术语气：{}**", v.code, v.name, tone_label(v.tone));
                    for o in &v.observations {
                        let _ = writeln!(out, "- {}（{}）", o.label, o.basis);
                    }
                    let _ = writeln!(out);
                }
                None => {
                    let _ = writeln!(
                        out,
                        "**{} {} —— 证据不足**\n\n- {}\n",
                        r.holding.code,
                        r.holding.name,
                        r.error.as_deref().unwrap_or("未知错误")
                    );
                }
            }
        }

        // B3：ETF 档案独立于技术观察——技术观察失败时仍展示已核验绑定、费率与来源。
        let _ = writeln!(out, "### ETF 档案（登记表 {}）", crate::core::etf_registry::REGISTRY_VERSION);
        let _ = writeln!(out);
        let _ = writeln!(out, "| 代码 | 名称 | 状态 | 绑定指数 | 管理/托管费 | 档案来源 |");
        let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- |");
        for r in results {
            let b = crate::core::etf_registry::binding(&r.holding.code);
            let index = if b.index_code.is_some() {
                format!("{}（{}）", b.index_name, b.index_code.clone().unwrap_or_default())
            } else if b.status == "unknown" {
                "未知（未登记）".to_string()
            } else {
                b.index_name.clone()
            };
            let fee = if b.management_fee.is_empty() {
                "—".to_string()
            } else {
                format!("{} / {}", b.management_fee, b.custody_fee)
            };
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} | {} | {} |",
                b.fund_code,
                if b.fund_name.is_empty() { "—" } else { &b.fund_name },
                b.status,
                index,
                fee,
                b.source
            );
        }
        let _ = writeln!(out);
        let _ = writeln!(out, "> 登记来源为基金合同/招募说明书；核验渠道：东方财富基金档案（转载）。未核验/未登记不套用指数估值。");
        let _ = writeln!(out);

        // 组合汇总：只陈述事实，不含仓位建议。
        let totals = portfolio_totals(results);
        let _ = writeln!(out, "### 组合汇总");
        let _ = writeln!(out);
        let _ = writeln!(out, "- 持仓市值：{}", money(totals.mv));
        if totals.cost_count > 0 {
            let _ = writeln!(out, "- 持仓成本：{}", money(totals.cost));
        }
        if totals.pnl_count == 0 {
            let _ = writeln!(out, "- 浮动盈亏：—（缺少成本或行情，无法计算组合浮盈）");
        } else {
            match totals.pnl_pct() {
                Some(pct) => {
                    let _ = writeln!(
                        out,
                        "- 浮动盈亏：{}（{:+.1}%，{} 只可计算）",
                        money(totals.pnl()),
                        pct * 100.0,
                        totals.pnl_count
                    );
                }
                None => {
                    let _ = writeln!(
                        out,
                        "- 浮动盈亏：{}（—，{} 只可计算）",
                        money(totals.pnl()),
                        totals.pnl_count
                    );
                }
            }
        }
        if totals.excluded > 0 {
            let _ = writeln!(
                out,
                "- 另有 {} 只未计入浮盈（缺成本 {} 只 / 无行情 {} 只）",
                totals.excluded, totals.missing_cost, totals.missing_price
            );
        }
        let _ = writeln!(
            out,
            "- 技术语气分布：偏强 {} 只 / 中性 {} 只 / 偏弱 {} 只（证据不足 {} 只）",
            totals.tone_strong, totals.tone_neutral, totals.tone_weak, totals.failed
        );
        let _ = writeln!(
            out,
            "- 组合汇总只陈述市值/成本/浮盈与技术语气分布；加减仓与仓位比例不在本工具输出范围内。"
        );
        let _ = writeln!(out);

        // ---------- 组合覆盖与研究优先（1.2.14） ----------
        let quotes: Vec<(String, f64)> = results
            .iter()
            .filter_map(|r| {
                let p = r.price?;
                (p.is_finite() && p > 0.0).then(|| (r.holding.code.trim().to_string(), p))
            })
            .collect();
        // B3：日报与桌面使用同一评估日、同一绑定指数集合——按持仓实际绑定的
        // 指数逐个评估（不只三大指数），未知代码保持缺口。
        // 与桌面快照共用同一评估日，不另取“现在”造成跨日结论。
        let eval = chrono::NaiveDate::parse_from_str(&review.eval_date, "%Y-%m-%d")
            .unwrap_or_else(|_| crate::core::data::now_cst().date_naive());
        let review_index_codes: Vec<String> = review.pe.iter().map(|p| p.index_code.clone()).collect();
        let mut bound_indexes: Vec<String> = Vec::new();
        for h in results.iter().map(|r| &r.holding) {
            let b = crate::core::etf_registry::binding(&h.code);
            if b.valuation_applicable {
                if let Some(idx) = b.index_code {
                    if !bound_indexes.contains(&idx) {
                        bound_indexes.push(idx);
                    }
                }
            }
        }
        let mut available_valuation_indexes: Vec<String> = review
            .pe
            .iter()
            .filter(|p| p.status == Status::Available)
            .map(|p| p.index_code.clone())
            .collect();
        for idx in &bound_indexes {
            if available_valuation_indexes.contains(idx) {
                continue;
            }
            // 已在同一 MarketReview 中评估过的指数（无论可用/缺失）不得另读缓存再判一次。
            if review_index_codes.contains(idx) {
                continue;
            }
            if let Ok(c) = data::index_pe_series_for(idx) {
                if crate::core::valuation::pe_assess(idx, "", Some(&c.value), eval).status
                    == Status::Available
                {
                    available_valuation_indexes.push(idx.clone());
                }
            }
        }
        let pf = crate::core::portfolio::review(&crate::core::portfolio::PortfolioInput {
            holdings: &results
                .iter()
                .map(|r| r.holding.clone())
                .collect::<Vec<Holding>>(),
            quotes: &quotes,
            // B3：估值证据按指数列出——持仓绑定指数逐个核对，不再用全局布尔。
            available_valuation_indexes,
            discipline_open_items: crate::core::app_prefs::discipline().open_items().into_iter().map(str::to_string).collect(),
            risk_note: String::new(),
        });
        let _ = writeln!(out, "### 组合覆盖与研究优先（规则版本 {}）", pf.rule_version);
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "- 有报价持仓总市值（覆盖分母）：{}；无报价 {} 只（部分覆盖）",
            money(pf.quoted_market_value),
            pf.unquoted_count
        );
        if let Some(pnl) = pf.quoted_pnl {
            let pct_str = pf
                .quoted_pnl_pct
                .map(|p| format!("（{:+.2}%）", p * 100.0))
                .unwrap_or_default();
            if pf.non_positive_cost_count > 0 {
                let _ = writeln!(
                    out,
                    "- 正成本口径持仓成本合计（{} 只，另 {} 只零/负摊薄成本仅计入上方组合汇总）：{}；浮动盈亏：{:+.2} 元{pct_str}",
                    pf.pnl_calculable_count,
                    pf.non_positive_cost_count,
                    money(pf.quoted_cost_basis),
                    pnl
                );
            } else {
                let _ = writeln!(
                    out,
                    "- 可计算持仓成本合计（{} 只）：{}；浮动盈亏：{:+.2} 元{pct_str}",
                    pf.pnl_calculable_count,
                    money(pf.quoted_cost_basis),
                    pnl
                );
            }
        } else if pf.non_positive_cost_count > 0 {
            let _ = writeln!(
                out,
                "- 正成本口径成本/收益率：不适用（{} 只零/负摊薄成本仅计入上方组合汇总）",
                pf.non_positive_cost_count
            );
        }
        for warn in &pf.concentration_warnings {
            let _ = writeln!(out, "- {warn}");
        }
        if pf.index_exposures.is_empty() {
            let _ = writeln!(
                out,
                "- 同指数暴露：无已核验映射（{} 只待核验/未登记/品类不适用）；未核验不套用指数估值",
                pf.unverified_count
            );
        } else {
            for e in &pf.index_exposures {
                let weight = e
                    .weight
                    .map(|w| format!("，占有报价市值 {:.1}%", w * 100.0))
                    .unwrap_or_default();
                let _ = writeln!(
                    out,
                    "- {}（{}）：{}{}；经由 {}",
                    e.index_name,
                    e.index_code,
                    money(e.market_value),
                    weight,
                    e.funds.join("、")
                );
            }
        }
        let _ = writeln!(out, "- 研究优先状态：{}", pf.research_priority.status);
        for item in &pf.research_priority.open_items {
            let _ = writeln!(out, "  - 复核项：{item}");
        }
        let _ = writeln!(out);
    }

    // ---------- 行动清单 ----------
    let _ = writeln!(out, "## 六、纪律清单（书中框架，人工自查）");
    let _ = writeln!(out);
    let _ = writeln!(out, "1. 余钱：30–50 年不用、能承受波动，两条同时满足才算余钱。");
    let _ = writeln!(out, "2. 好股：只买最低估、最优质、最有竞争力的蓝筹龙头，远离高估五类（小、新、差、题材、伪成长）。");
    let _ = writeln!(out, "3. 分批：低位逆向、不追高；底部区域分批，不一次打光。");
    let _ = writeln!(out, "4. 不杠杆、不投机、少交易；用耐心替代交易。");
    let _ = writeln!(out, "5. 长期持有 ≠ 永不卖出：若价格明显高于有依据的估值区间，复核持有假设。");
    let _ = writeln!(out, "6. 独立思考、独立决策、独立承担。");
    let _ = writeln!(out);

    let _ = writeln!(out, "## 七、数据来源与日期（缓存抓取日 ≠ 数据日期）");
    let _ = writeln!(out);
    let _ = writeln!(out, "| 数据 | 数据日期 | 缓存/失败原因 | 来源 |");
    let _ = writeln!(out, "| --- | --- | --- | --- |");
    for s in &snap.sources {
        let cache = if s.stale {
            let origin_label = match s.origin.as_str() {
                "pack" => "本地 Pack",
                "sqlite" => "本地 SQLite",
                "online" => "在线滞后/不完整",
                _ => "回退缓存",
            };
            let detail = match (s.cache_date.as_deref(), s.reason.as_str()) {
                (Some(cd), r) if !r.is_empty() && r != "OK" && r != "STALE_CACHE" => {
                    format!("抓取日 {cd}；{r}")
                }
                (Some(cd), _) => format!("抓取日 {cd}"),
                (None, r) if !r.is_empty() && r != "OK" => r.to_string(),
                (None, _) => "—".to_string(),
            };
            format!("{origin_label}（{detail}）")
        } else if s.reason == "NO_VALID_DATE" {
            "源可用，日期未知".to_string()
        } else if s.reason != "OK" {
            format!("失败/无数据：{}", s.reason)
        } else {
            "本次/当日缓存".to_string()
        };
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} |",
            s.label,
            if s.data_date.is_empty() { "未知" } else { &s.data_date },
            cache,
            s.source
        );
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "> 数据日期来自数据内容；缓存抓取日只说明回退来源，不能当作数据更新时间。\n");
    let _ = writeln!(out, "---");
    let _ = writeln!(out, "数据来源：{}", snap.source_note);
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "*本报告由规则自动生成（规则版本 {}），框架推演不代表李大霄本人或巴菲特观点，不构成投资建议。*",
        review.rule_version
    );
    out
}

fn fmt_opt_pct(v: Option<f64>) -> String {
    v.map(|x| format!("{x:.2}%")).unwrap_or_else(|| "missing".to_string())
}

/// 纯渲染：只读证据 → 日报追加段（不产生数字/不把缺失当 0）。
pub(crate) fn render_hs300_evidence_section(ev: &crate::core::hs300::Hs300Evidence) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let _ = writeln!(out, "## 八、沪深300研究数据（只读证据，非评分/非交易指令）");
    let _ = writeln!(out);
    let _ = writeln!(out, "- 证据日 as_of：{}；知识截止 knowledge_cutoff：{}；生成时间：{}", ev.as_of, ev.knowledge_cutoff, ev.generated_at);
    let _ = writeln!(out, "- 成分（CSIndex 当前快照 + 手动/CSV 调整事件）：status={}；count={}；coverage_start={}；observed_as_of={}；reason={}", ev.constituents.status, ev.constituents.count, ev.constituents.coverage_start.as_deref().unwrap_or("missing"), ev.constituents.observed_as_of.as_deref().unwrap_or("missing"), ev.constituents.reason.as_deref().unwrap_or("—"));
    let _ = writeln!(out, "- 权重（独立快照日期，不与成分日期混用）：status={}；count={}/{}；weight_as_of={}；total_weight={}；reason={}", ev.weights.status, ev.weights.weighted_count, ev.weights.count, ev.weights.weight_as_of.as_deref().unwrap_or("missing"), ev.weights.total_weight.map(|v| format!("{v:.2}")).unwrap_or_else(|| "missing".to_string()), ev.weights.reason.as_deref().unwrap_or("—"));
    let _ = writeln!(out, "- 广度（{}，沪深300 成分等权 % above MA200）：status={}；above_ma200_pct={}；eligible/expected={}/{}；above_count={}；missing_count={}；trade_date={}；latest_available={}；reason={}", ev.breadth.method_version, ev.breadth.status, fmt_opt_pct(ev.breadth.above_ma200_pct), ev.breadth.eligible_count, ev.breadth.expected_count, ev.breadth.above_count.map(|v| v.to_string()).unwrap_or_else(|| "missing".to_string()), ev.breadth.missing_count, ev.breadth.trade_date.as_deref().unwrap_or("missing"), ev.breadth.latest_available_trade_date.as_deref().unwrap_or("—"), ev.breadth.reason.as_deref().unwrap_or("—"));
    let _ = writeln!(out, "- ETF 份额（SSE 官方；深市 status={} reason={}）：整体 status={}；reason={}", ev.etf_shares.szse_status, ev.etf_shares.szse_reason.as_deref().unwrap_or("—"), ev.etf_shares.status, ev.etf_shares.reason.as_deref().unwrap_or("—"));
    for fund in &ev.etf_shares.funds {
        let _ = writeln!(out, "  - {}：status={}；date={}；total_shares_10k={}；share_delta_10k={}；unit_nav={}；nav_date={}；estimated_net_flow_cny={}；reason={}", fund.fund_code, fund.status, fund.trade_date.as_deref().unwrap_or("missing"), fund.total_shares_10k.as_deref().unwrap_or("missing"), fund.share_delta_10k.as_deref().unwrap_or("null"), fund.unit_nav.map(|v| format!("{v:.4}")).unwrap_or_else(|| "missing".to_string()), fund.nav_date.as_deref().unwrap_or("missing"), fund.estimated_net_flow_cny.map(|v| format!("{v:.2}")).unwrap_or_else(|| "null".to_string()), fund.reason.as_deref().unwrap_or("—"));
    }
    let _ = writeln!(out, "  - 口径：{}", ev.etf_shares.note);
    let _ = writeln!(out, "- 公告元数据（opt-in，仅标题/日期/链接/大小，不抓 PDF）：status={}；count={}；knowledge_cutoff={}；reason={}", ev.announcements.status, ev.announcements.count, ev.announcements.knowledge_cutoff, ev.announcements.reason.as_deref().unwrap_or("—"));
    for a in ev.announcements.items.iter().take(5) {
        let _ = writeln!(out, "  - {} {} {} size={} url={}", a.announcement_at, a.security_code, a.title, a.adjunct_size.map(|v| v.to_string()).unwrap_or_else(|| "missing".to_string()), a.adjunct_url.as_deref().unwrap_or("—"));
    }
    let _ = writeln!(out, "- 财报 PIT 版本：status={}；sample={}；reports_count={}；latest_disclosed_at={}；coverage_start={}；coverage_partial={}；reason={}", ev.financials_pit.status, ev.financials_pit.sample_code.as_deref().unwrap_or("—"), ev.financials_pit.reports_count, ev.financials_pit.latest_disclosed_at.as_deref().unwrap_or("missing"), ev.financials_pit.coverage_start, ev.financials_pit.coverage_partial, ev.financials_pit.reason.as_deref().unwrap_or("—"));
    if !ev.gaps.is_empty() {
        let _ = writeln!(out, "- 数据缺口：");
        for g in &ev.gaps { let _ = writeln!(out, "  - {g}"); }
    }
    for n in &ev.notes { let _ = writeln!(out, "- 注：{n}"); }
    let _ = writeln!(out);
    let _ = writeln!(out, "> 以上研究段仅使用本地 SQLite 已有数据；缺失/未覆盖显式标注，不用当前快照或价格估算替代历史。");
    let _ = writeln!(out);
    out
}

fn hs300_section_for_report(data_dir: &Path, target: &str) -> String {
    match crate::core::db::ShisuiDb::open_at(data_dir)
        .and_then(|db| crate::core::hs300::build_hs300_evidence(&db, target, None))
    {
        Ok(ev) => render_hs300_evidence_section(&ev),
        Err(e) => {
            let mut out = String::new();
            let _ = writeln!(out, "## 八、沪深300研究数据（只读证据，非评分/非交易指令）");
            let _ = writeln!(out);
            let _ = writeln!(out, "- as_of：{target}；status=missing；reason={e}");
            let _ = writeln!(out, "- 研究数据库不可用或证据读取失败；既有日报其余内容不受影响，未代填任何研究数字。");
            let _ = writeln!(out);
            out
        }
    }
}

fn amount(yi: f64) -> String {
    if yi >= 10000.0 {
        format!("{:.2} 万亿元", yi / 10000.0)
    } else {
        format!("{:.0} 亿元", yi)
    }
}

/// P0.2：两融字段缺失时统一显示「—」，不得对 None 做乘法/格式化。
fn fmt_margin_amount(v: Option<f64>) -> String {
    v.map(amount).unwrap_or_else(|| "—".to_string())
}

fn fmt_margin_pct(v: Option<f64>) -> String {
    v.map(|x| format!("{x:.2}%")).unwrap_or_else(|| "—".to_string())
}

fn fmt_margin_chg20(v: Option<f64>) -> String {
    v.map(|x| format!("{:+.1}%", x * 100.0)).unwrap_or_else(|| "—".to_string())
}

fn fmt_margin_net_buy(v: Option<f64>) -> String {
    v.map(|x| format!("{x:+.0} 亿元")).unwrap_or_else(|| "—".to_string())
}

fn shares_label(shares: f64) -> String {
    if !shares.is_finite() || shares <= 0.0 {
        "—".to_string()
    } else if (shares.fract()).abs() < 1e-9 {
        format!("{shares:.0}")
    } else {
        format!("{shares:.2}")
    }
}

fn money(v: f64) -> String {
    let s = format!("{:.0}", v.abs());
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if v < 0.0 {
        format!("-{out} 元")
    } else {
        format!("{out} 元")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::signals::TechTone;
    use crate::core::valuation::{self, ReviewInput};
    use std::time::Duration;

    fn holding(code: &str, cost: f64, shares: f64) -> Holding {
        Holding {
            code: code.to_string(),
            name: code.to_string(),
            cost,
            shares,
            ..Default::default()
        }
    }

    fn tech(price: f64, tone: TechTone) -> TechView {
        TechView {
            code: "510300".to_string(),
            name: "沪深300ETF".to_string(),
            price_basis: signals::PRICE_BASIS,
            tone,
            trend_tone: tone,
            overbought_oversold: "neutral",
            metrics: signals::SignalMetrics {
                last_close: price,
                ..Default::default()
            },
            observations: vec![],
        }
    }

    fn ok_row(code: &str, cost: f64, shares: f64, price: f64, tone: TechTone) -> HoldingResult {
        HoldingResult {
            holding: holding(code, cost, shares),
            tech: Some(tech(price, tone)),
            price: Some(price),
            quote_date: Some("2026-11-18".into()),
            quote_source: Some("新浪K线（1 日）".into()),
            error: None,
        }
    }

    fn failed_row(code: &str, cost: f64, shares: f64) -> HoldingResult {
        HoldingResult {
            holding: holding(code, cost, shares),
            tech: None,
            price: None,
            quote_date: None,
            quote_source: None,
            error: Some("行情拉取失败".to_string()),
        }
    }

    fn failed_tech_with_quote(code: &str, cost: f64, shares: f64, price: f64) -> HoldingResult {
        HoldingResult {
            holding: holding(code, cost, shares),
            tech: None,
            price: Some(price),
            quote_date: Some("2026-11-18".into()),
            quote_source: Some("新浪K线（1 日）".into()),
            error: Some("技术观察样本不足（30 条）".to_string()),
        }
    }

    /// 合成一份带 review 的快照（确定性）。
    pub(super) fn snapshot_with_review() -> MarketSnapshot {
        snapshot_with_review_at(chrono::NaiveDate::from_ymd_opt(2026, 11, 25).unwrap())
    }

    pub(super) fn snapshot_with_review_at(eval: chrono::NaiveDate) -> MarketSnapshot {
        let mk = |n: usize, base: f64| -> Vec<(String, f64)> {
            (0..n)
                .map(|i| {
                    (
                        (eval - chrono::Duration::days((n - 1 - i) as i64))
                            .format("%Y-%m-%d")
                            .to_string(),
                        base + i as f64 * 0.01,
                    )
                })
                .collect()
        };
        let pe = mk(600, 10.0);
        let bond: Vec<(String, f64)> = mk(600, 2.5)
            .into_iter()
            .map(|(d, _)| (d, 2.5))
            .collect();
        let div: Vec<(String, f64)> = mk(600, 3.0).into_iter().map(|(d, _)| (d, 3.0)).collect();
        let review = valuation::build_review(&ReviewInput {
            eval,
            pe_series: vec![("000300", "沪深300", Some(&pe[..]))],
            dividend_rows: &div,
            bond: &bond,
            temperature: Some(50.0),
            temperature_stale: false,
            vol_pct: Some(0.5),
            vol_stale: false,
            adv: Some(1500),
            dec: Some(1500),
            breadth_stale: false,
            spread20: Some(0.01),
            hs300_price_pct: None,
            margin_pct_float: None,
            ah_premium: None,
            valuation_scissors: None,
        });
        MarketSnapshot {
            review,
            ..MarketSnapshot::default()
        }
    }

    #[test]
    fn missing_soft_data_renders_dashes_and_reason_codes() {
        let eval = chrono::NaiveDate::from_ymd_opt(2026, 11, 25).unwrap();
        let review = valuation::build_review(&ReviewInput {
            eval,
            pe_series: vec![("000300", "沪深300", None)],
            dividend_rows: &[],
            bond: &[],
            temperature: None,
            temperature_stale: false,
            vol_pct: None,
            vol_stale: false,
            adv: None,
            dec: None,
            breadth_stale: false,
            spread20: None,
            hs300_price_pct: None,
            margin_pct_float: None,
            ah_premium: None,
            valuation_scissors: None,
        });
        let snap = MarketSnapshot {
            review,
            trade_date: "2026-11-25".into(),
            price_missing: true,
            pct_missing: true,
            temperature_missing: true,
            temperature_reason: "PRICE_MISSING+VOLUME_SERIES_EMPTY+BREADTH_UNAVAILABLE".into(),
            breadth_missing: true,
            breadth_reason: "BREADTH_UNAVAILABLE".into(),
            vol_missing: true,
            vol_reason: "VOLUME_SERIES_EMPTY".into(),
            ..MarketSnapshot::default()
        };
        let md = render("2026-11-18", &snap, &[]);
        assert!(md.contains("| 市场温度 | —（PRICE_MISSING+VOLUME_SERIES_EMPTY+BREADTH_UNAVAILABLE） |"));
        assert!(md.contains("| 涨跌家数 | —（BREADTH_UNAVAILABLE） |"));
        assert!(md.contains("| 量能 120 日分位 | —（VOLUME_SERIES_EMPTY） |"));
        assert!(md.contains("| 沪深300 | —（PRICE_MISSING） |"));
        assert!(!md.contains("| 市场温度 | 0.0"));
        assert!(!md.contains("上涨 0 / 下跌 0"));
        assert!(!md.contains("| 沪深300 | 0.00"));
        assert!(md.contains("市场温度：数据缺失"));
        assert!(md.contains("BREADTH_UNAVAILABLE"));
    }

    #[test]
    fn report_filename_and_header_use_target_not_breadth_date() {
        let snap = MarketSnapshot {
            trade_date: "2026-11-24".into(),
            core_date: "2026-11-25".into(),
            breadth_date: "2026-11-20".into(),
            ..MarketSnapshot::default()
        };
        assert_eq!(report_file_name("2026-11-25"), "report_20261125.md");
        let md = render("2026-11-25", &snap, &[]);
        assert!(md.starts_with("# 拾穗 · 每日研判 2026-11-25"), "{md}");
        assert!(md.contains("| 报告目标日 | 2026-11-25 |"));
        assert!(md.contains("| 核心行情日 | 2026-11-25 |"));
    }

    #[test]
    fn target_core_date_mismatch_is_rejected() {
        assert!(ensure_target_matches_core("2026-11-25", "2026-11-25").is_ok());
        let err = ensure_target_matches_core("2026-11-25", "2026-11-24").unwrap_err();
        assert!(err.to_string().contains("不一致"), "{err}");
        let err = ensure_target_matches_core("2026-11-25", "").unwrap_err();
        assert!(err.to_string().contains("核心行情日缺失"), "{err}");
    }

    #[test]
    fn writing_a_new_day_keeps_existing_reports_and_updates_latest() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("report-history-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("report_20261124.md"), "旧报告").unwrap();

        let path = write_report_files(&dir, "2026-11-25", "新报告").unwrap();
        assert_eq!(
            path.file_name().and_then(|n| n.to_str()),
            Some("report_20261125.md")
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("report_20261124.md")).unwrap(),
            "旧报告",
            "不得覆盖其他交易日报告"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("latest.md")).unwrap(),
            "新报告",
            "latest.md 只作为最近一次入口"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "新报告");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_key_inputs_render_dashes_not_frozen_facts() {
        let eval = chrono::NaiveDate::from_ymd_opt(2026, 11, 25).unwrap();
        let review = valuation::build_review(&ReviewInput {
            eval,
            pe_series: vec![("000300", "沪深300", None)],
            dividend_rows: &[],
            bond: &[],
            temperature: Some(80.0),
            temperature_stale: true,
            vol_pct: Some(0.8),
            vol_stale: true,
            adv: Some(3000),
            dec: Some(300),
            breadth_stale: true,
            spread20: None,
            hs300_price_pct: None,
            margin_pct_float: None,
            ah_premium: None,
            valuation_scissors: None,
        });
        let snap = MarketSnapshot {
            review,
            trade_date: "2026-11-25".into(),
            temperature_stale: true,
            temperature_reason: "PRICE_STALE+VOLUME_STALE+BREADTH_STALE".into(),
            breadth_stale: true,
            breadth_reason: "BREADTH_STALE".into(),
            vol_stale: true,
            vol_reason: "VOLUME_STALE".into(),
            price_stale: true,
            core_quote_stale: true,
            ..MarketSnapshot::default()
        };
        let md = render("2026-11-25", &snap, &[]);
        assert!(md.contains("| 市场温度 | —（PRICE_STALE+VOLUME_STALE+BREADTH_STALE） |"));
        assert!(md.contains("| 涨跌家数 | —（BREADTH_STALE） |"));
        assert!(md.contains("| 量能 120 日分位 | —（VOLUME_STALE） |"));
        assert!(md.contains("| 沪深300 | —（PRICE_STALE） |"));
        assert!(!md.contains("| 市场温度 | 80.0"));
        assert!(!md.contains("上涨 3000 / 下跌 300"));
        assert!(!md.contains("| 量能 120 日分位 | 80%"));
    }

    #[test]
    fn pnl_only_counts_holdings_with_both_price_and_cost() {
        let results = vec![
            ok_row("A", 0.0, 1000.0, 4.0, TechTone::Neutral),
            ok_row("B", 4.0, 1000.0, 4.0, TechTone::Strong),
        ];
        let t = portfolio_totals(&results);

        assert_eq!(t.mv, 8000.0);
        assert_eq!(t.cost, 4000.0);
        assert_eq!(t.pnl_count, 1);
        assert_eq!(t.missing_cost, 1);
        assert_eq!(t.missing_price, 0);
        assert_eq!(t.excluded, 1);
        assert_eq!(t.pnl(), 0.0);
        assert_eq!(t.pnl_pct(), Some(0.0));
        assert_eq!(t.tone_strong, 1);
        assert_eq!(t.tone_neutral, 1);
    }

    #[test]
    fn pnl_is_unavailable_when_no_holding_has_both_sides() {
        let results = vec![
            ok_row("A", 0.0, 1000.0, 4.0, TechTone::Neutral),
            failed_row("B", 5.0, 1000.0),
        ];
        let t = portfolio_totals(&results);

        assert_eq!(t.mv, 4000.0);
        assert_eq!(t.cost, 5000.0);
        assert_eq!(t.pnl_count, 0);
        assert_eq!(t.pnl(), 0.0);
        assert_eq!(t.pnl_pct(), None);
        assert_eq!(t.missing_cost, 1);
        assert_eq!(t.missing_price, 1);
        assert_eq!(t.excluded, 2);
        assert_eq!(t.failed, 1);
    }

    #[test]
    fn pnl_matches_full_book() {
        let results = vec![
            ok_row("A", 2.5, 1000.0, 3.0, TechTone::Strong),
            ok_row("B", 4.5, 500.0, 4.0, TechTone::Weak),
        ];
        let t = portfolio_totals(&results);

        assert_eq!(t.mv, 5000.0);
        assert_eq!(t.cost, 4750.0);
        assert_eq!(t.pnl_count, 2);
        assert_eq!(t.pnl(), 250.0);
        let pct = t.pnl_pct().expect("两只有成本有行情，应可计算");
        assert!((pct - 250.0 / 4750.0).abs() < 1e-12);
        assert_eq!(t.excluded, 0);
        assert_eq!(t.failed, 0);
    }

    #[test]
    fn report_discloses_positive_cost_scope_when_negative_diluted_cost_present() {
        let mixed = vec![
            ok_row("510300", -1.0, 1000.0, 4.0, TechTone::Strong),
            ok_row("159919", 3.0, 1000.0, 4.0, TechTone::Neutral),
        ];
        let md = render("2026-11-18", &snapshot_with_review(), &mixed);
        assert!(md.contains("- 持仓成本：2,000 元"), "组合汇总应包含负摊薄成本：{md}");
        assert!(
            md.contains("正成本口径持仓成本合计（1 只，另 1 只零/负摊薄成本仅计入上方组合汇总）：3,000 元；浮动盈亏：+1000.00 元（+33.33%）"),
            "组合覆盖与研究优先须显式说明正成本口径与零/负摊薄成本差异：{md}"
        );

        let neg_only = vec![ok_row("510300", -1.0, 1000.0, 4.0, TechTone::Strong)];
        let md_neg = render("2026-11-18", &snapshot_with_review(), &neg_only);
        assert!(
            md_neg.contains("正成本口径成本/收益率：不适用（1 只零/负摊薄成本仅计入上方组合汇总）"),
            "仅负摊薄成本时也须显式披露正成本口径不适用：{md_neg}"
        );
    }

    #[test]
    fn shares_label_handles_zero_integer_and_fraction() {
        assert_eq!(shares_label(1000.0), "1000");
        assert_eq!(shares_label(1000.5), "1000.50");
        assert_eq!(shares_label(0.0), "—");
        assert_eq!(shares_label(-1.0), "—");
    }

    /// 最低验收：任何渠道都不得出现「加仓/减仓/仓位比例」；估值未知仍只写未知。
    #[test]
    fn render_never_contains_directional_verdicts() {
        let md = render("2026-11-18", &snapshot_with_review(), &[]);
        assert!(!md.contains("加仓"), "不得出现加仓：{md}");
        assert!(!md.contains("减仓"), "不得出现减仓：{md}");
        assert!(!md.contains("仓位比例"), "不得出现仓位比例：{md}");
        // 规则版本必须出现
        assert!(md.contains(valuation::RULE_VERSION));
        // 估值证据表带窗口/样本/状态/原因码
        assert!(md.contains("历史高位") || md.contains("历史低位") || md.contains("历史中段"));
        assert!(md.contains("000300") || md.contains("沪深300"));
        assert!(md.contains("原因码") || md.contains("OK"));
    }

    /// 缺 PE + 价格大跌/RSI 超卖：估值仍未知，技术观察照常并列（不同维度）。

    #[test]
    fn report_table_uses_shared_quote_and_never_tech_fallback() {
        let results = vec![failed_tech_with_quote("510300", 3.0, 100.0, 5.0)];
        let md = render("2026-11-18", &snapshot_with_review(), &results);
        assert!(md.contains("| 510300 |"), "明细缺代码：{md}");
        assert!(md.contains("| 5.000 | 3.000 | 100 | +66.7% |"), "共享报价未进入明细：{md}");
        assert!(md.contains("报价来源：510300 2026-11-18"), "报价日期/来源未展示：{md}");

        let mut shared_wins = ok_row("510300", 3.0, 100.0, 4.0, TechTone::Neutral);
        shared_wins.price = Some(5.0);
        let md = render("2026-11-18", &snapshot_with_review(), &[shared_wins]);
        assert!(md.contains("| 5.000 | 3.000 | 100 | +66.7% |"), "共享报价必须压过技术尾价 4：{md}");

        let mut healthy = ok_row("510300", 3.0, 100.0, 4.0, TechTone::Neutral);
        healthy.price = None;
        healthy.quote_date = None;
        healthy.quote_source = None;
        let md = render("2026-11-18", &snapshot_with_review(), &[healthy]);
        assert!(md.contains("| — | 3.000 | 100 | — |"), "无共享报价时不得暗取技术收盘价：{md}");
        assert!(!md.contains("+33.3%"), "无共享报价时不得用技术价算浮盈：{md}");
    }
    #[test]
    fn failed_tech_with_quote_still_counts_market_value() {
        let results = vec![failed_tech_with_quote("510300", 3.5, 100.0, 4.0)];
        let t = portfolio_totals(&results);
        assert!((t.mv - 400.0).abs() < 1e-9, "30 条行情、技术不可用仍应计入 400 元市值");
        assert_eq!(t.failed, 1);
        assert_eq!(t.missing_price, 0);
    }

    #[test]
    fn missing_pe_keeps_valuation_unknown_but_tech_still_shown() {
        let snap = snapshot_with_review();
        let results = vec![ok_row("A", 3.0, 1000.0, 4.0, TechTone::Weak)];
        let md = render("2026-11-18", &snap, &results);
        assert!(md.contains("技术语气"));
        assert!(md.contains("偏弱"));
        // 估值分档存在（合成快照有 PE）——换成无 PE 快照验证未知：
        let mut no_pe = snap;
        no_pe.review.pe.clear();
        let md2 = render("2026-11-18", &no_pe, &results);
        assert!(md2.contains("估值证据不可用") || md2.contains("未知"));
        assert!(!md2.contains("加仓"));
    }

    #[test]
    fn failed_signal_cannot_contribute_market_value() {
        let results = vec![
            ok_row("A", 3.0, 1000.0, 4.0, TechTone::Neutral),
            failed_row("B", 2.0, 1000.0),
        ];
        let t = portfolio_totals(&results);

        assert_eq!(t.mv, 4000.0);
        assert_eq!(t.cost, 5000.0);
        assert_eq!(t.pnl_count, 1);
        assert_eq!(t.pnl(), 1000.0);
        assert_eq!(t.missing_price, 1);
        assert_eq!(t.excluded, 1);
        assert_eq!(t.failed, 1);
    }

    /// Duration 引用保持（避免未使用导入告警的折中）。
    #[test]
    fn duration_import_used() {
        let _ = Duration::from_secs(0);
    }

    /// P0.2：两融 None 字段在报告中显示「—」，不得 panic 或显示 0。
    #[test]
    fn margin_missing_fields_render_as_dash() {
        assert_eq!(fmt_margin_amount(None), "—");
        assert_eq!(fmt_margin_pct(None), "—");
        assert_eq!(fmt_margin_chg20(None), "—");
        assert_eq!(fmt_margin_net_buy(None), "—");
        assert_eq!(fmt_margin_amount(Some(12345.0)), "1.23 万亿元");
        assert_eq!(fmt_margin_pct(Some(2.5)), "2.50%");
        assert_eq!(fmt_margin_chg20(Some(0.05)), "+5.0%");
        assert_eq!(fmt_margin_net_buy(Some(-15.0)), "-15 亿元");
    }

    #[test]
    fn report_includes_negative_diluted_cost_in_pnl_without_inverting_pct() {
        let neg_only = vec![ok_row("510300", -1.0, 1000.0, 4.0, TechTone::Strong)];
        let t = portfolio_totals(&neg_only);
        assert_eq!(t.mv, 4000.0);
        assert_eq!(t.cost, -1000.0);
        assert_eq!(t.pnl_count, 1);
        assert_eq!(t.missing_cost, 0);
        assert_eq!(t.excluded, 0);
        assert_eq!(t.pnl(), 5000.0);
        assert_eq!(t.pnl_pct(), None, "负累计成本分母不得反号计算收益率");

        let md = render("2026-11-18", &snapshot_with_review(), &neg_only);
        assert!(md.contains("| 4.000 | -1.000 | 1000 | — |"), "单行负成本应展示成本且收益率为 —：{md}");
        assert!(!md.contains("-500.0%"), "不得出现反号收益率：{md}");
        assert!(md.contains("- 持仓成本：-1,000 元"), "汇总应展示负持仓成本：{md}");
        assert!(
            md.contains("- 浮动盈亏：5,000 元（—，1 只可计算）"),
            "负成本组合汇总应保留绝对浮盈并将收益率渲染为 —：{md}"
        );

        let mixed = vec![
            ok_row("510300", -1.0, 1000.0, 4.0, TechTone::Strong),
            ok_row("159919", 3.0, 1000.0, 4.0, TechTone::Neutral),
        ];
        let tm = portfolio_totals(&mixed);
        assert_eq!(tm.cost, 2000.0);
        assert_eq!(tm.pnl_count, 2);
        assert_eq!(tm.pnl(), 6000.0);
        assert!((tm.pnl_pct().unwrap() - 3.0).abs() < 1e-12);
    }
}

#[cfg(test)]
mod hs300_report_tests {
    use super::*;
    use crate::core::db::ShisuiDb;
    use std::path::PathBuf;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-tmp").join(format!("report-hs300-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    #[test]
    fn hs300_section_renders_missing_as_missing_and_labels_flow_estimate() {
        let dir = TempDir::new("missing");
        let db = ShisuiDb::open_at(&dir.0).unwrap();
        let ev = crate::core::hs300::build_hs300_evidence(&db, "2026-12-16", None).unwrap();
        let md = render_hs300_evidence_section(&ev);
        assert!(md.contains("## 八、沪深300研究数据"));
        assert!(md.contains("above_ma200_pct=missing"));
        assert!(md.contains("estimated_net_flow_cny=null"));
        assert!(md.contains("份额变动估算，非官方净流入"));
        assert!(md.contains("深市 status=missing"));
        assert!(md.contains("PIT"), "财报 PIT 覆盖说明必须出现：{md}");
        assert!(!md.contains("above_ma200_pct=0"), "缺失不得渲染成 0%：{md}");
        assert!(!md.contains("estimated_net_flow_cny=0.00"), "缺失不得渲染成 0 元：{md}");
        let unavailable = hs300_section_for_report_in_dir(&dir.0, "bad-date");
        assert!(unavailable.contains("status=missing"));
        assert!(unavailable.contains("未代填"));
    }

    fn hs300_section_for_report_in_dir(dir: &std::path::Path, target: &str) -> String {
        match ShisuiDb::open_at(dir).and_then(|db| crate::core::hs300::build_hs300_evidence(&db, target, None)) {
            Ok(ev) => render_hs300_evidence_section(&ev),
            Err(e) => format!("status=missing\nreason={e}\n未代填"),
        }
    }

    /// B3.2 离线回放：在同一隔离数据目录写入短缓存末价 5 元、长缓存末价 4 元，
    /// 驱动真实共享报价读取、真实 250 日缓存读取与日报生产装配（除前置网络行情快照由
    /// 固定 MarketSnapshot 注入外，持仓/报价/技术/渲染/写盘均走生产函数）。
    #[test]
    fn offline_5_vs_4_quote_cache_replays_into_shared_report_owner() {
        use crate::core::data;
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("quote-cache-dual-entry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("cache")).unwrap();
        let target = data::kline_target_in(&dir.join("calendar"), data::now_cst());
        let target_text = target.format("%Y-%m-%d").to_string();
        let today = data::today_yyyymmdd();
        // 短缓存（供 holding_quotes / 桌面现价与日报共享报价）末价 5；
        // 长缓存（供 250 日技术观察）末价 4，故意与短缓存不同以捕获旧 4 元回退。
        let short = serde_json::json!([{"date": target_text, "close": 5.0, "volume": 100.0}]);
        let long_points: Vec<serde_json::Value> = (0..40)
            .map(|i| {
                let date = target - chrono::Duration::days(39 - i);
                serde_json::json!({"date": date.format("%Y-%m-%d").to_string(), "close": 4.0, "volume": 200.0})
            })
            .collect();
        let long = serde_json::Value::Array(long_points);
        std::fs::write(
            dir.join("cache").join(format!("kline_sh510300_1_{today}.json")),
            short.to_string(),
        )
        .unwrap();
        std::fs::write(
            dir.join("cache").join(format!("kline_sh510300_250_{today}.json")),
            long.to_string(),
        )
        .unwrap();
        std::fs::write(
            dir.join("holdings.json"),
            r#"[{"code":"510300","name":"沪深300ETF","cost":3.0,"shares":100.0}]"#,
        )
        .unwrap();
        let cache_dir = dir.join("cache");

        // 桌面命令（get_quote_snapshot）底层：真实短缓存读取（显式缓存目录，不写全局 APPDATA），应得 5 元。
        let quotes = data::holding_quotes_with_cache_dir(&cache_dir, &["510300".to_string()], false);
        assert_eq!(quotes.len(), 1);
        assert_eq!(quotes[0].price, Some(5.0), "短缓存末价应为 5: {:?}", quotes[0]);
        assert_eq!(quotes[0].date, target_text);

        // 日报技术观察底层：真实长缓存读取，末价故意为 4 元。
        let long_cached = data::sina_kline_with_cache_dir(&cache_dir, "sh510300", 250, false)
            .expect("long cache must be used offline");
        assert_eq!(long_cached.value.last().unwrap().close, 4.0, "长缓存末价应为 4");

        // 日报生产装配：从 store 读持仓、从 250 缓存做技术观察、从短缓存取共享报价，再渲染写盘。
        let mut snap = super::tests::snapshot_with_review();
        snap.core_date = target_text.clone();
        let path = generate_daily_report_with(
            target,
            &snap,
            &dir,
            || {
                Ok(vec![crate::core::store::Holding {
                    code: "510300".to_string(),
                    name: "沪深300ETF".to_string(),
                    cost: 3.0,
                    shares: 100.0,
                    ..Default::default()
                }])
            },
            |codes, _force| data::holding_quotes_with_cache_dir(&cache_dir, codes, false),
            |symbol, datalen| data::sina_kline_with_cache_dir(&cache_dir, symbol, datalen, false),
        )
        .expect("offline report core");
        let md = std::fs::read_to_string(&path).expect("read generated report");
        assert!(md.contains("| 510300 |"), "报告明细缺 510300：{md}");
        assert!(
            md.contains("| 5.000 | 3.000 | 100 | +66.7% |"),
            "共享报价 5 元必须驱动日报市值/浮盈，不能用长缓存 4 元：{md}"
        );
        assert!(
            !md.contains("| 4.000 | 3.000 | 100 | +33.3% |"),
            "日报不得回退到长缓存 4 元：{md}"
        );
        assert!(
            path.starts_with(dir.join("reports")),
            "报告必须写入隔离 data-dir: {}",
            path.display()
        );
        assert!(path.is_file());
    }

    #[test]
    fn report_render_includes_pack_id_and_hash_only_when_present() {
        let mut snap = super::tests::snapshot_with_review();
        snap.pack_id = None;
        snap.pack_as_of = None;
        snap.pack_hash = None;
        let online_md = render("2026-12-21", &snap, &[]);
        assert!(!online_md.contains("| 本地 Pack |"), "{online_md}");

        snap.pack_id = Some("pack-20261221".into());
        snap.pack_as_of = Some("2026-12-21".into());
        snap.pack_hash = Some("deadbeef1234".into());
        let pack_md = render("2026-12-21", &snap, &[]);
        assert!(
            pack_md.contains("| 本地 Pack | pack-20261221（as_of 2026-12-21，manifest sha256 deadbeef1234） |"),
            "{pack_md}"
        );
    }

    #[test]
    fn list_read_and_export_daily_reports_enforce_id_bounds_and_sorting() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("report-reader-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let reports_dir = root.join("reports");
        std::fs::create_dir_all(&reports_dir).unwrap();

        // 空目录返回空列表；读取最新返回友好提示。
        assert!(list_daily_reports_in(&reports_dir).unwrap().is_empty());
        assert!(read_daily_report_in(&reports_dir, None).is_err());

        // 写入多份报告 + 非法文件名 + 无效日期 + 超过 2MB 文件。
        std::fs::write(reports_dir.join("report_20261219.md"), "# 拾穗 · 每日研判 2026-12-19\n旧版").unwrap();
        std::fs::write(reports_dir.join("report_20261222.md"), "# 拾穗 · 每日研判 2026-12-22\n新版").unwrap();
        std::fs::write(reports_dir.join("latest.md"), "ignored").unwrap();
        std::fs::write(reports_dir.join("report_20260230.md"), "invalid date").unwrap();
        std::fs::write(reports_dir.join("report_20261220.md"), vec![b'a'; (MAX_REPORT_READ_BYTES as usize) + 16]).unwrap();
        std::fs::write(root.join("holdings.json"), r#"[{"code":"510300"}]"#).unwrap();

        let list = list_daily_reports_in(&reports_dir).unwrap();
        assert_eq!(list.len(), 2, "只应列出合法且不超限的报告：{list:?}");
        assert_eq!(list[0].id, "20261222");
        assert_eq!(list[0].date, "2026-12-22");
        assert_eq!(list[1].id, "20261219");

        // None 默认读最新；同时支持 YYYYMMDD 与 YYYY-MM-DD。
        let latest = read_daily_report_in(&reports_dir, None).unwrap();
        assert_eq!(latest.id, "20261222");
        assert!(latest.content.contains("新版"));
        let by_dash = read_daily_report_in(&reports_dir, Some("2026-12-19")).unwrap();
        assert_eq!(by_dash.id, "20261219");
        assert!(by_dash.content.contains("旧版"));

        // 路径穿越、非法编号、超限文件一律拒绝。
        for bad in ["../holdings.json", "latest.md", "20261222/../../x", "20260230", "20261220"] {
            assert!(
                read_daily_report_in(&reports_dir, Some(bad)).is_err(),
                "应拒绝非法或超限报告读取：{bad}"
            );
        }

        // 导出原子写入成功且拒绝 UNC 路径与目录目标。
        let out_file = root.join("exported.md");
        let saved = export_daily_report_to(&out_file, &latest).unwrap();
        assert_eq!(std::fs::read_to_string(&out_file).unwrap(), latest.content);
        assert!(saved.ends_with("exported.md"));
        assert!(export_daily_report_to(Path::new(r"\\evil\share\out.md"), &latest).is_err());
        assert!(export_daily_report_to(&reports_dir, &latest).is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn compose_and_split_report_preserves_facts_anchor_across_style_reruns() {
        let original_facts = "# 拾穗 · 每日研判 2026-12-25\n\n## 客观底账\n- 沪深300：4000.00";
        let meta_a = ReportMeta {
            engine_id: "opencode".to_string(),
            style_id: "lidaxiao-value".to_string(),
            style_name: "李大霄书籍稳健价值风".to_string(),
            model_id: Some("opencode-go/subq-savant-1.5".to_string()),
            reasoning_effort: Some("high".to_string()),
            session_id: Some("advs_1".to_string()),
            core_date: "2026-12-25".to_string(),
            generated_at: "2026-12-25T16:00:00Z".to_string(),
            degraded: false,
            degraded_reason: None,
            based_on_latest_trading_day: false,
        };
        let composed_a = compose_advisor_daily_report(&meta_a, "## 深度分析 A", original_facts);
        let (parsed_a, ai_a, facts_a) = split_report_sections(&composed_a);
        assert_eq!(parsed_a.as_ref().unwrap().style_id, "lidaxiao-value");
        assert!(ai_a.unwrap().contains("深度分析 A"));
        assert_eq!(facts_a, original_facts);

        // 换风格 B 重跑同一份文档，先拆出底账再合入风格 B，底账逐字节不变。
        let meta_b = ReportMeta {
            style_id: "beginner-mentor".to_string(),
            style_name: "新手白话启蒙风".to_string(),
            ..meta_a
        };
        let composed_b = compose_advisor_daily_report(&meta_b, "## 白话解读 B", &facts_a);
        let (parsed_b, ai_b, facts_b) = split_report_sections(&composed_b);
        assert_eq!(parsed_b.as_ref().unwrap().style_id, "beginner-mentor");
        assert!(ai_b.unwrap().contains("白话解读 B"));
        assert_eq!(facts_b, original_facts);
    }

    #[test]
    fn legacy_report_without_anchor_splits_cleanly_as_facts_only() {
        let legacy = "# 拾穗 · 每日研判 2026-12-20\n\n纯客观规则底账内容";
        let (meta, ai, facts) = split_report_sections(legacy);
        assert!(meta.is_none());
        assert!(ai.is_none());
        assert_eq!(facts, legacy);
    }

    #[test]
    fn ensure_advisor_disclaimer_appends_required_notice_when_missing() {
        let raw_lidaxiao = "## 今日主线\n估值处于合理区间。";
        let guarded = ensure_advisor_disclaimer(raw_lidaxiao, "lidaxiao-value");
        assert!(guarded.contains("不代表李大霄本人观点"));
        assert!(guarded.contains("不构成投资建议"));

        let raw_other = "## 今日主线\n注意风险分散。";
        let guarded_other = ensure_advisor_disclaimer(raw_other, "balanced-defense");
        assert!(guarded_other.contains("不构成投资建议"));
        assert!(!guarded_other.contains("不代表李大霄本人观点"));
    }

    #[test]
    fn resolve_manual_report_date_anchors_to_latest_core_on_weekend_or_intraday() {
        let sat = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        let (date, based_on_latest) =
            resolve_manual_report_date_for("2026-12-25", None, sat, true).unwrap();
        assert_eq!(date, "2026-12-25");
        assert!(based_on_latest);

        let fri = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        let (intraday_date, intraday_based) =
            resolve_manual_report_date_for("2026-12-25", None, fri, false).unwrap();
        assert_eq!(intraday_date, "2026-12-25");
        assert!(intraday_based);

        let (post_close_date, post_close_based) =
            resolve_manual_report_date_for("2026-12-25", None, fri, true).unwrap();
        assert_eq!(post_close_date, "2026-12-25");
        assert!(!post_close_based);

        let (explicit, based_explicit) =
            resolve_manual_report_date_for("2026-12-25", Some("20261224"), fri, true).unwrap();
        assert_eq!(explicit, "2026-12-24");
        assert!(based_explicit);

        assert!(resolve_manual_report_date("", None).is_err());
    }

    #[test]
    fn compose_report_escapes_html_comment_closing_sequence_as_valid_json() {
        let meta = ReportMeta {
            engine_id: "opencode".to_string(),
            style_id: "custom-arrow".to_string(),
            style_name: "核心-->防守".to_string(),
            model_id: Some("opencode-go/m".to_string()),
            reasoning_effort: None,
            session_id: None,
            core_date: "2026-12-26".to_string(),
            generated_at: "2026-12-26T08:00:00Z".to_string(),
            degraded: false,
            degraded_reason: None,
            based_on_latest_trading_day: false,
        };
        let composed = compose_advisor_daily_report(&meta, "## 正文", "# 底账");
        assert!(composed.contains("--\\u003e"), "应使用合法 JSON 转义：{composed}");
        let (parsed, ai, facts) = split_report_sections(&composed);
        let parsed = parsed.expect("包含 --> 的元数据必须可完整反序列化");
        assert_eq!(parsed.style_name, "核心-->防守");
        assert!(ai.unwrap().contains("正文"));
        assert_eq!(facts, "# 底账");
    }
}
