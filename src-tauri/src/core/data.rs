//! 数据层：新浪（主）+ 东方财富 push2ex / 乐咕（备）直连，无 Python 依赖。
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use serde_json::Value;

use super::valuation;

/// 单个 PE 序列抓取结果（带指数代码）。
type PeFetchResult = (&'static str, Result<Cached<Vec<(String, f64)>>>);

/// 进入价值研判模块的 PE 序列引用（代码、展示名、序列）。
type PeInputRef<'a> = (&'static str, &'static str, Option<&'a Vec<(String, f64)>>);

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";
const MAX_TEXT_RESPONSE_BYTES: u64 = 20 * 1024 * 1024;

/// 数据实际来源：在线、缓存、本地 Pack，或在线源全失败后的本地 SQLite 降级。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataOrigin {
    Online,
    Cache,
    Pack,
    Sqlite,
}

impl DataOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            DataOrigin::Online => "online",
            DataOrigin::Cache => "cache",
            DataOrigin::Pack => "pack",
            DataOrigin::Sqlite => "sqlite",
        }
    }
}

/// 一次带缓存的数据抓取结果：
/// `stale=false` 表示当日新抓取；`stale=true` 表示抓取失败后回退到了旧日期缓存或本地 SQLite，
/// `cache_date` 是该缓存的日期（YYYYMMDD），供上层如实展示，不冒充当日数据。
#[derive(Debug)]
pub struct Cached<T> {
    pub value: T,
    pub stale: bool,
    pub cache_date: Option<String>,
    pub origin: DataOrigin,
    /// 实际命中的数据源 id（`RouteOutcome.active_source`）；普通缓存命中为 None。
    pub active_source: Option<String>,
}

impl<T> Cached<T> {
    /// 普通当日在线抓取（非 SourceRouter 路径）。
    fn plain_online(value: T) -> Self {
        Self {
            value,
            stale: false,
            cache_date: None,
            origin: DataOrigin::Online,
            active_source: None,
        }
    }

    /// 当日或旧日期缓存命中。
    fn cache_hit(value: T, stale: bool, cache_date: Option<String>) -> Self {
        Self {
            value,
            stale,
            cache_date,
            origin: DataOrigin::Cache,
            active_source: None,
        }
    }

    /// SourceRouter 结果：在线成功为 Online；全源失败读本地 SQLite 为 Sqlite/stale。
    fn from_route(value: T, stale: bool, active_source: String) -> Self {
        Self {
            value,
            stale,
            cache_date: None,
            origin: if stale {
                DataOrigin::Sqlite
            } else {
                DataOrigin::Online
            },
            active_source: Some(active_source),
        }
    }
}

// ---------- 结构体 ----------
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct IndexPoint {
    pub date: String,
    pub close: f64,
    pub volume: f64,
    /// CSIndex OHLC（指数点）；其他源可缺失。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low: Option<f64>,
    /// CSIndex changePct，百分数口径（0.79 = +0.79%）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change_pct: Option<f64>,
    /// 成交额（亿元）；CSIndex tradingValue 原单位。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount_yi: Option<f64>,
    /// 实际提供者（csindex/sina/tencent）；仅序列最后一点记录，旧缓存为 None。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// 主源失败后的回退原因；仅序列最后一点记录，无回退为 None。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_reason: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ValuationRow {
    pub name: String,
    pub value: f64,
    /// None = 不足 2500 个交易日（约 10 年），不得用短历史冒充长窗口分位。
    pub pct: Option<f64>,
    pub as_of: String,  // 该指数最后一条 K 线日期（YYYY-MM-DD）
    pub hist: Vec<u32>, // 20 档价格分布（近 10 年收盘价直方图）
    pub min: f64,
    pub max: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct PeRow {
    pub name: String,
    pub pe: f64,
    pub pct: f64,      // 近 10 年 PE 分位 0..1
    pub as_of: String, // PE 序列最后一条日期（YYYY-MM-DD）
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MarginInfo {
    /// P0.2：缺失用 None，不再用 0 填充；网页端按 null 显示「—」。
    #[serde(default)]
    pub rzye_yi: Option<f64>, // 融资余额（亿元）
    #[serde(default)]
    pub pct_float: Option<f64>, // 融资余额 / 流通市值（%）
    #[serde(default)]
    pub chg20: Option<f64>, // 融资余额 20 日变化（比例）
    #[serde(default)]
    pub net_buy_10d_yi: Option<f64>, // 近 10 日融资净买入（亿元，负为净卖出）
    #[serde(default)] // 兼容旧缓存中缺少该字段的 JSON
    pub as_of: String, // 最新一行 DIM_DATE 的日期（YYYY-MM-DD）
    #[serde(default)]
    pub missing_fields: Vec<String>, // 缺失数值字段名（不含 as_of）
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DividendInfo {
    pub dy: f64,    // 股息率（总股本口径，%）
    pub chg20: f64, // 相对约 20 个交易日前的股息率变化（百分点）
    pub date: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AhPremiumInfo {
    pub value: f64,
    pub as_of: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ah_premium_pct: Option<f64>,
    #[serde(default)]
    pub sample_days: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ValuationScissorsInfo {
    pub core_code: String,
    pub style_code: String,
    pub core_pe: f64,
    pub style_pe: f64,
    pub spread: f64,
    pub ratio: f64,
    pub as_of: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ErpInfo {
    pub erp: f64, // 盈利收益率(1/PE) − 10Y 国债收益率（百分点）
    pub pct: f64, // 近 10 年分位 0..1
}

#[derive(Clone, Debug, Serialize)]
pub struct IndexQuote {
    pub name: String,
    pub price: f64,
    pub pct: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct RiskItem {
    pub level: &'static str, // 警示 / 关注
    pub text: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct SourceStatus {
    pub key: String,
    pub label: String,
    /// 数据自身的最新日期（YYYY-MM-DD；未知为空）。
    pub data_date: String,
    /// 回退缓存的抓取日期（YYYYMMDD；未回退为 None）。
    pub cache_date: Option<String>,
    /// 是否使用了旧日期缓存。
    pub stale: bool,
    /// 数据源说明（新浪K线/东财/乐咕/中证等）。
    pub source: String,
    /// 成功/回退/失败原因（失败项也保留在列表中）。
    pub reason: String,
    /// available/stale/missing；供研报证据投影直接使用。
    #[serde(default)]
    pub status: String,
    /// online/cache/pack：该字段实际来源；P1.6 UI 契约。
    #[serde(default)]
    pub origin: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct MarketSnapshot {
    pub trade_date: String,
    /// online/mixed/offline/unavailable；required 数据不可用时不会返回快照。
    #[serde(default)]
    pub data_mode: String,
    /// 本次实际兜底使用的 Pack（未使用为空）。
    #[serde(default)]
    pub pack_id: Option<String>,
    #[serde(default)]
    pub pack_as_of: Option<String>,
    /// 核心行情日（沪深300 日线最后日期）；报告目标日必须与它一致。
    #[serde(default)]
    pub core_date: String,
    /// 涨跌家数自身的日期；不得用它决定报告文件名。
    #[serde(default)]
    pub breadth_date: String,
    pub idx_points: Vec<IndexPoint>,
    pub last_price: f64,
    pub last_pct: f64,
    pub adv: u32,
    pub dec: u32,
    pub flat: u32,
    pub amount_yi: f64, // 两市成交额（亿元）
    pub vol_pct: f64,   // 上证量能 120 日分位 0..1
    /// A7：行情缺失标记（旧缓存缺省 false，按“可用”处理，绝不把旧数据误判成缺失）。
    #[serde(default)]
    pub price_missing: bool,       // 沪深300 收盘序列缺失/非正
    #[serde(default)]
    pub pct_missing: bool,         // 沪深300 当日涨跌幅缺失
    #[serde(default)]
    pub amount_missing: bool,      // 两市成交额所需指数报价缺失
    #[serde(default)]
    pub vol_missing: bool,         // 上证量能序列缺失
    #[serde(default)]
    pub vol_reason: String,        // 量能缺失/过期原因码
    #[serde(default)]
    pub vol_stale: bool,           // 上证量能来自旧缓存
    #[serde(default)]
    pub temperature_missing: bool, // 温度依赖的价格/量能/涨跌家数缺失
    #[serde(default)]
    pub temperature_reason: String, // 温度缺失/过期原因码（+ 拼接）
    #[serde(default)]
    pub temperature_stale: bool,   // 温度关键输入来自旧缓存/旧日期
    #[serde(default)]
    pub breadth_missing: bool,     // 涨跌家数缺失（双源均失败/无有效 bucket/日期不可对齐）
    #[serde(default)]
    pub breadth_reason: String,    // 涨跌家数缺失原因码
    #[serde(default)]
    pub breadth_stale: bool,       // 涨跌家数日期早于核心行情日
    #[serde(default)]
    pub price_stale: bool,         // 沪深300价格来自旧缓存
    #[serde(default)]
    pub core_quote_stale: bool,    // 核心报价快照来自旧缓存
    pub valuations: Vec<ValuationRow>,
    pub pe_rows: Vec<PeRow>,
    pub margin: Option<MarginInfo>,
    pub dividend: Option<DividendInfo>,
    pub etf_vol_pct: Option<f64>, // 宽基ETF(510300) 60日成交量分位
    pub bond10: Option<f64>,
    pub bond_as_of: Option<String>, // 10Y 国债序列最后日期（YYYY-MM-DD）
    pub erp: Option<ErpInfo>,
    pub indices: Vec<IndexQuote>,
    pub spread20: Option<f64>, // 上证50 − 创业板50 的 20 日收益差；抓取失败为 None
    pub temperature: f64,
    pub band: &'static str,
    pub risks: Vec<RiskItem>,
    pub source_note: String,
    pub stale: bool,
    /// B2：逐数据源的日期/缓存日期/回退/来源，页面与日报逐项展示。
    #[serde(default)]
    pub sources: Vec<SourceStatus>,
    /// 价值研判模块输出（1.2.13）：规则版本/观察/状态/原因码；
    /// 桌面 UI、--report 日报、AI 摘要共用，前端不复算。
    /// 旧版本缓存反序列化时缺省为「模块未运行」。
    #[serde(default)]
    pub review: crate::core::valuation::MarketReview,
    #[serde(default)]
    pub ah_premium: Option<AhPremiumInfo>,
    #[serde(default)]
    pub valuation_scissors: Option<ValuationScissorsInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub degraded_note: Option<String>,
}

/// 受限读取并转 UTF-8 字符串（基金档案 JS 接口用）。
pub fn read_body_limited_str<R: Read>(reader: R, limit: u64) -> Result<String> {
    let raw = read_body_limited(reader, limit)?;
    Ok(String::from_utf8_lossy(&raw).into_owned())
}

/// 限制响应体大小：超限返回明确错误，不得静默截断。
pub(crate) fn read_body_limited<R: Read>(reader: R, limit: u64) -> Result<Vec<u8>> {
    let mut raw = Vec::new();
    reader
        .take(limit + 1)
        .read_to_end(&mut raw)
        .map_err(|e| anyhow!("读取响应失败：{e}"))?;
    if raw.len() as u64 > limit {
        return Err(anyhow!("响应过大，已中止"));
    }
    Ok(raw)
}

// ---------- HTTP ----------
fn archive_http(source: &str, dataset: crate::core::source_registry::DatasetId, url: &str, content_type: &str, raw: &[u8]) {
    crate::core::raw_archive::archive_bytes_best_effort(source, dataset.as_str(), url, content_type, raw);
}

/// 在线源全失败、回退 SQLite 时持久化失败水位（连续失败计数 + last_error），
/// 供数据健康面板在熔断尚未触发时也能展示"已降级"。
fn record_stale_route<T>(
    dataset: &str,
    symbol: &str,
    outcome: &crate::core::source_registry::RouteOutcome<T>,
) {
    if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
        let err = outcome
            .degraded_note
            .as_deref()
            .or(outcome.fallback_reason.as_deref())
            .unwrap_or("ALL_ONLINE_SOURCES_FAILED");
        let _ = db.record_sync_failure(dataset, symbol, &outcome.active_source, err);
    }
}

/// 数据抓取出站请求统一走 DataResolver：连接层拒绝本机/环回/私有/保留地址（SSRF 防护），
/// 放行代理 fake-ip 段；全进程复用同一个 Agent 以保留连接池。
fn guarded_agent() -> ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT
        .get_or_init(|| {
            ureq::AgentBuilder::new()
                .resolver(crate::core::ai_endpoint::DataResolver)
                .build()
        })
        .clone()
}

pub fn http_text(
    url: &str,
    referer: Option<&str>,
    source: &str,
    dataset: crate::core::source_registry::DatasetId,
) -> Result<String> {
    crate::core::ai_endpoint::validate_outbound_url(url).map_err(|e| anyhow!("{e}"))?;
    let mut req = guarded_agent()
        .get(url)
        .set("User-Agent", UA)
        .timeout(Duration::from_secs(15));
    if let Some(r) = referer {
        req = req.set("Referer", r);
    }
    let resp = req.call().map_err(|e| anyhow!("{url}: {e}"))?;
    let content_type = resp.header("content-type").unwrap_or("").to_string();
    let raw = read_body_limited(resp.into_reader(), MAX_TEXT_RESPONSE_BYTES)
        .map_err(|e| anyhow!("{url}: {e}"))?;
    archive_http(source, dataset, url, &content_type, &raw);
    Ok(String::from_utf8_lossy(&raw).into_owned())
}

fn http_text_gbk(
    url: &str,
    referer: Option<&str>,
    source: &str,
    dataset: crate::core::source_registry::DatasetId,
) -> Result<String> {
    crate::core::ai_endpoint::validate_outbound_url(url).map_err(|e| anyhow!("{e}"))?;
    let mut req = guarded_agent()
        .get(url)
        .set("User-Agent", UA)
        .timeout(Duration::from_secs(15));
    if let Some(r) = referer {
        req = req.set("Referer", r);
    }
    let resp = req.call().map_err(|e| anyhow!("{url}: {e}"))?;
    let content_type = resp.header("content-type").unwrap_or("").to_string();
    let raw = read_body_limited(resp.into_reader(), MAX_TEXT_RESPONSE_BYTES)
        .map_err(|e| anyhow!("{url}: {e}"))?;
    archive_http(source, dataset, url, &content_type, &raw);
    let (text, _, _) = encoding_rs::GBK.decode(&raw);
    Ok(text.into_owned())
}

/// ETF 与指数共用 K 线通道：按代码前缀判断归档数据集（只影响 raw 标签）。
fn kline_dataset(symbol: &str) -> crate::core::source_registry::DatasetId {
    use crate::core::source_registry::DatasetId;
    let code = symbol.trim_start_matches(|c: char| !c.is_ascii_digit());
    if code.starts_with("51") || code.starts_with("15") || code.starts_with("56") || code.starts_with("58") {
        DatasetId::EtfDaily
    } else {
        DatasetId::IndexDaily
    }
}

/// CSIndex 代码白名单：只允许字母数字，挡住路径/查询注入；H30269 合法。
pub fn valid_csindex_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 16
        && code.chars().all(|c| c.is_ascii_alphanumeric())
}

/// CSIndex index-perf 覆盖的指数；399673/399006 与 ETF 明确不在覆盖内。
fn csindex_index_code(symbol: &str) -> Option<&'static str> {
    match symbol.trim() {
        "sh000001" => Some("000001"),
        "sh000016" => Some("000016"),
        "sh000300" => Some("000300"),
        "sh000905" => Some("000905"),
        _ => None,
    }
}

#[cfg(test)]
type KlineFetch<'a> = Box<dyn FnOnce() -> Result<Vec<IndexPoint>> + 'a>;
#[cfg(test)]
type KlineAttempt<'a> = (&'static str, KlineFetch<'a>);
#[cfg(test)]
type IncompleteKline = (
    i64,
    bool,
    usize,
    &'static str,
    Vec<IndexPoint>,
    String,
    chrono::NaiveDate,
);

#[cfg(test)]
fn kline_latest_date(points: &[IndexPoint]) -> Option<chrono::NaiveDate> {
    points
        .iter()
        .filter_map(|p| chrono::NaiveDate::parse_from_str(normalize_date(&p.date).as_str(), "%Y-%m-%d").ok())
        .max()
}

/// 目标交易日：交易日历已收盘的最近交易日；日历未知时回退请求日。
fn target_trading_day(
    calendar: &crate::core::trading_calendar::TradingCalendar,
    as_of: chrono::NaiveDate,
    after_close: bool,
) -> chrono::NaiveDate {
    use crate::core::trading_calendar::DayStatus;
    match calendar.is_trading_day(as_of) {
        DayStatus::Trading if after_close => as_of,
        DayStatus::Trading | DayStatus::Closed => {
            calendar.previous_trading_day(as_of).unwrap_or(as_of)
        }
        DayStatus::Unknown => {
            // 日历未覆盖该年份（如 2027+）：至少排除周末，否则周末会被当成目标交易日，
            // 整条序列因缺该日行而被判不完整。节假日仍无法识别，属已知缺口。
            let mut day = as_of;
            while crate::core::trading_calendar::is_weekend(day) {
                match day.pred_opt() {
                    Some(prev) => day = prev,
                    None => break,
                }
            }
            day
        }
    }
}

/// A 股交易日语义统一按北京时间（UTC+8），与本机时区无关。
/// 非 UTC+8 机器上，本机日期会让当日缓存键、收盘切分与评估日整体错位。
pub fn cst_offset() -> chrono::FixedOffset {
    chrono::FixedOffset::east_opt(8 * 3600).expect("UTC+8 固定偏移")
}

/// 北京时间当前时刻。
pub fn now_cst() -> chrono::DateTime<chrono::FixedOffset> {
    chrono::Utc::now().with_timezone(&cst_offset())
}

/// 当前应作为“最新完整交易日”的目标日（收盘前为上一交易日）。
pub fn current_kline_target() -> chrono::NaiveDate {
    use chrono::Timelike;
    let now = now_cst();
    let calendar = crate::core::trading_calendar::TradingCalendar::load(
        &crate::core::trading_calendar::calendar_dir(),
        chrono::Datelike::year(&now),
    );
    target_trading_day(&calendar, now.date_naive(), now.hour() >= 15)
}

/// 缓存命中未通过完整性校验时，两次重抓之间的最短间隔。
const KLINE_REFETCH_TTL: std::time::Duration = std::time::Duration::from_secs(300);

/// 历史序列才套目标日与截断；1 根日线的报价快照要的是最新价（含盘中），不适用。
fn kline_target_for(datalen: u32) -> Option<chrono::NaiveDate> {
    (datalen > 1).then(current_kline_target)
}

/// 丢弃目标日之后的行（盘中未完成的当日 K 线），使序列末行恒为完整收盘价。
fn truncate_to_target(points: &mut Vec<IndexPoint>, target: chrono::NaiveDate) {
    let target_text = target.format("%Y-%m-%d").to_string();
    points.retain(|p| normalize_date(&p.date) <= target_text);
}

/// 只统计目标日及之前的行：比目标日更新的盘中行既不算最新日，也不算不完整。
fn kline_latest_date_upto(
    points: &[IndexPoint],
    target_text: &str,
) -> Option<chrono::NaiveDate> {
    points
        .iter()
        .filter(|p| normalize_date(&p.date).as_str() <= target_text)
        .filter_map(|p| {
            chrono::NaiveDate::parse_from_str(normalize_date(&p.date).as_str(), "%Y-%m-%d").ok()
        })
        .max()
}

/// 目标日及之前的最新行必须覆盖目标日且 close/volume 为正；否则说明该源不完整。
fn kline_incomplete_reason(points: &[IndexPoint], target: chrono::NaiveDate) -> Option<String> {
    let target_text = target.format("%Y-%m-%d").to_string();
    let latest = kline_latest_date_upto(points, &target_text);
    let latest_text = latest
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "none".into());
    let Some(target_point) = points
        .iter()
        .rev()
        .find(|p| normalize_date(&p.date) == target_text)
    else {
        return Some(format!(
            "KLINE_INCOMPLETE: target={target_text} latest={latest_text} missing_target_row"
        ));
    };
    if latest != Some(target) {
        return Some(format!(
            "KLINE_INCOMPLETE: target={target_text} latest={latest_text} lagging"
        ));
    }
    if !target_point.close.is_finite() || target_point.close <= 0.0 {
        return Some(format!(
            "KLINE_INCOMPLETE: target={target_text} latest={latest_text} close_invalid"
        ));
    }
    if !target_point.volume.is_finite() || target_point.volume <= 0.0 {
        return Some(format!(
            "KLINE_INCOMPLETE: target={target_text} latest={latest_text} volume_invalid"
        ));
    }
    None
}

fn mark_kline_last(points: &mut [IndexPoint], provider: &str, fallback_reason: Option<String>) {
    if let Some(last) = points.last_mut() {
        last.provider = Some(provider.to_string());
        last.fallback_reason = fallback_reason;
    }
}

/// 按顺序尝试 K 线源；成功时把真实 provider 与之前失败原因写到点上。
#[cfg(test)]
fn run_kline_chain(attempts: Vec<KlineAttempt<'_>>) -> Result<Vec<IndexPoint>> {
    run_kline_chain_at(attempts, None, 1)
}

/// P1-05：有目标交易日时，只有“目标日及之前的最新行完整且覆盖目标日”才采用；
/// 目标日之后的盘中行先截断，不算不完整。
/// 完整但短于 `want_len` 的源不会立刻返回：主源短序列不得挡住更长历史的备源。
/// 全部不完整时采用最接近目标的可用序列，并把缺口写到 last.fallback_reason。
#[cfg(test)]
fn run_kline_chain_at(
    attempts: Vec<KlineAttempt<'_>>,
    target: Option<chrono::NaiveDate>,
    want_len: usize,
) -> Result<Vec<IndexPoint>> {
    let mut errors: Vec<String> = Vec::new();
    let mut incomplete: Vec<(usize, &'static str, Vec<IndexPoint>, String, chrono::NaiveDate)> =
        Vec::new();
    let mut short_complete: Option<(usize, usize, &'static str, Vec<IndexPoint>)> = None;
    for (order, (provider, fetch)) in attempts.into_iter().enumerate() {
        match fetch() {
            Ok(mut points) if !points.is_empty() => {
                if let Some(target) = target {
                    truncate_to_target(&mut points, target);
                }
                if points.is_empty() {
                    errors.push(format!("{provider}: 截断到目标日后无数据"));
                    continue;
                }
                if let Some(target) = target {
                    if let Some(reason) = kline_incomplete_reason(&points, target) {
                        errors.push(format!("{provider}: {reason}"));
                        if let Some(latest) = kline_latest_date(&points) {
                            incomplete.push((order, provider, points, reason, latest));
                        }
                        continue;
                    }
                }
                if points.len() >= want_len {
                    let fallback = if errors.is_empty() {
                        None
                    } else {
                        Some(errors.join("；"))
                    };
                    mark_kline_last(&mut points, provider, fallback);
                    return Ok(points);
                }
                let longer = short_complete
                    .as_ref()
                    .is_none_or(|(_, len, _, _)| points.len() > *len);
                if longer {
                    short_complete = Some((order, points.len(), provider, points));
                }
            }
            Ok(_) => errors.push(format!("{provider}: 空数据")),
            Err(e) => errors.push(format!("{provider}: {e:#}")),
        }
    }
    if let Some((order, _, provider, mut points)) = short_complete {
        // 首个源就完整时不算回退；否则保留前面源的失败原因。
        let fallback = if order == 0 || errors.is_empty() {
            None
        } else {
            Some(errors.join("；"))
        };
        mark_kline_last(&mut points, provider, fallback);
        return Ok(points);
    }
    if let Some(target) = target {
        let mut best: Option<IncompleteKline> = None;
        for (order, provider, points, reason, latest) in incomplete {
            let distance = (latest - target).num_days().abs();
            let future = latest > target;
            let replace = match &best {
                None => true,
                Some((best_distance, best_future, best_order, _, _, _, _)) => {
                    (distance, future, order) < (*best_distance, *best_future, *best_order)
                }
            };
            if replace {
                best = Some((distance, future, order, provider, points, reason, latest));
            }
        }
        if let Some((_, _, _, provider, mut points, reason, _)) = best {
            let fallback = if errors.is_empty() {
                Some(reason)
            } else {
                Some(format!("{reason}；其他源：{}", errors.join("；")))
            };
            mark_kline_last(&mut points, provider, fallback);
            return Ok(points);
        }
    }
    Err(anyhow!("全部 K 线源失败：{}", errors.join("；")))
}

/// 指数/ETF 映射到东财 `secid`（`1.<code >` 沪市，`0.<code>` 深/京市）。
pub fn eastmoney_secid(symbol: &str) -> Option<String> {
    let s = symbol.trim().to_ascii_lowercase();
    if let Some(code) = s.strip_prefix("sh") {
        if code.len() == 6 && code.chars().all(|c| c.is_ascii_digit()) {
            return Some(format!("1.{code}"));
        }
    } else if let Some(code) = s.strip_prefix("sz").or_else(|| s.strip_prefix("bj")) {
        if code.len() == 6 && code.chars().all(|c| c.is_ascii_digit()) {
            return Some(format!("0.{code}"));
        }
    } else if s.len() == 6 && s.chars().all(|c| c.is_ascii_digit()) {
        if s.starts_with("51") || s.starts_with("56") || s.starts_with("58") || s.starts_with("60") || s.starts_with("68") {
            return Some(format!("1.{s}"));
        }
        return Some(format!("0.{s}"));
    }
    None
}

/// 指数代码映射到蛋卷估值代码。
pub fn danjuan_symbol(code: &str) -> Option<&'static str> {
    match code.trim().to_ascii_uppercase().as_str() {
        "000300" => Some("SH000300"),
        "000016" => Some("SH000016"),
        "000905" => Some("SH000905"),
        "399006" => Some("SZ399006"),
        "000688" => Some("SH000688"),
        "H30269" => Some("CSIH30269"),
        "000922" => Some("SH000922"),
        _ => None,
    }
}

/// 解析东方财富 push2his 日 K 线（`f51,f52,f53,f54,f55,f56,f57`），含真实成交额（`amount_yi = f57 / 1e8`）。
pub fn parse_eastmoney_kline_points(text: &str, datalen: u32) -> Result<Vec<IndexPoint>> {
    let v: Value = serde_json::from_str(text)?;
    let klines = v
        .pointer("/data/klines")
        .and_then(|x| x.as_array())
        .ok_or_else(|| anyhow!("eastmoney kline 无 data.klines 数组"))?;
    let mut by_date: BTreeMap<String, IndexPoint> = BTreeMap::new();
    for row in klines {
        let Some(line) = row.as_str() else { continue };
        let parts: Vec<&str> = line.split(',').collect();
        if parts.len() < 6 {
            continue;
        }
        let date = normalize_date(parts[0]);
        if date.len() != 10 {
            continue;
        }
        let parse_pos = |i: usize| -> Option<f64> {
            parts.get(i)?.trim().parse::<f64>().ok().filter(|x| x.is_finite() && *x > 0.0)
        };
        let Some(close) = parse_pos(2) else { continue };
        let volume_lots = parts.get(5).and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
        let volume = if volume_lots.is_finite() && volume_lots >= 0.0 {
            volume_lots * 100.0
        } else {
            0.0
        };
        let amount_yi = parts
            .get(6)
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|a| a.is_finite() && *a >= 0.0)
            .map(|yuan| yuan / 1e8);
        by_date.insert(
            date.clone(),
            IndexPoint {
                date,
                close,
                volume,
                open: parse_pos(1),
                high: parse_pos(3),
                low: parse_pos(4),
                change_pct: None,
                amount_yi,
                provider: Some("eastmoney".to_string()),
                fallback_reason: None,
            },
        );
    }
    if by_date.is_empty() {
        return Err(anyhow!("eastmoney kline 返回空数据"));
    }
    let mut out: Vec<IndexPoint> = by_date.into_values().collect();
    if datalen > 0 && out.len() > datalen as usize {
        out = out.split_off(out.len() - datalen as usize);
    }
    Ok(out)
}

fn eastmoney_kline_uncached(symbol: &str, datalen: u32) -> Result<Vec<IndexPoint>> {
    let secid = eastmoney_secid(symbol).ok_or_else(|| anyhow!("无法映射东财 secid：{symbol}"))?;
    let lmt = datalen.max(1);
    let url = format!(
        "https://push2his.eastmoney.com/api/qt/stock/kline/get?secid={secid}&fields1=f1,f2,f3,f4,f5,f6&fields2=f51,f52,f53,f54,f55,f56,f57&klt=101&fqt=0&end=20500101&lmt={lmt}"
    );
    let text = http_text(
        &url,
        Some("https://quote.eastmoney.com/"),
        "eastmoney",
        kline_dataset(symbol),
    )?;
    parse_eastmoney_kline_points(&text, datalen)
}

/// 国证指数日线解析（`hq.cnindex.com.cn/market/market/getIndexDailyData`）。
pub fn parse_cnindex_kline_payload(text: &str, datalen: u32) -> Result<Vec<IndexPoint>> {
    let v: Value = serde_json::from_str(text)?;
    let rows = v
        .pointer("/data/data")
        .and_then(|x| x.as_array())
        .ok_or_else(|| anyhow!("cnindex kline 无 data.data 数组"))?;
    let mut by_date: BTreeMap<String, IndexPoint> = BTreeMap::new();
    for row in rows {
        let Some(arr) = row.as_array() else { continue };
        let date = match arr.first() {
            Some(Value::String(s)) => normalize_date(s),
            Some(Value::Number(n)) => n
                .as_i64()
                .and_then(chrono::DateTime::from_timestamp_millis)
                .map(|dt| dt.with_timezone(&cst_offset()).format("%Y-%m-%d").to_string())
                .unwrap_or_default(),
            _ => String::new(),
        };
        if date.len() != 10 {
            continue;
        }
        let f = |idx: usize| -> Option<f64> {
            arr.get(idx).and_then(|x| x.as_f64()).filter(|v| v.is_finite())
        };
        let Some(close) = f(5).or_else(|| f(1)).filter(|v| *v > 0.0) else {
            continue;
        };
        let volume = f(9).filter(|v| *v >= 0.0).unwrap_or(0.0);
        let amount_yi = f(8).filter(|v| *v >= 0.0).map(|yuan| yuan / 1e8);
        by_date.insert(
            date.clone(),
            IndexPoint {
                date,
                close,
                volume,
                open: f(3).filter(|v| *v > 0.0),
                high: f(2).filter(|v| *v > 0.0),
                low: f(4).filter(|v| *v > 0.0),
                change_pct: f(7).map(|p| p * 100.0),
                amount_yi,
                provider: Some("cnindex".to_string()),
                fallback_reason: None,
            },
        );
    }
    if by_date.is_empty() {
        return Err(anyhow!("cnindex kline 返回空数据"));
    }
    let mut out: Vec<IndexPoint> = by_date.into_values().collect();
    if datalen > 0 && out.len() > datalen as usize {
        out = out.split_off(out.len() - datalen as usize);
    }
    Ok(out)
}

fn cnindex_kline_uncached(code: &str, datalen: u32) -> Result<Vec<IndexPoint>> {
    let end = now_cst().format("%Y-%m-%d").to_string();
    let url = format!(
        "https://hq.cnindex.com.cn/market/market/getIndexDailyData?indexCode={code}&startDate=2015-01-01&endDate={end}"
    );
    let text = http_text(
        &url,
        Some("https://www.cnindex.com.cn/"),
        "cnindex",
        crate::core::source_registry::DatasetId::IndexDaily,
    )?;
    parse_cnindex_kline_payload(&text, datalen)
}

/// 指数日线路由：借助 `SourceRouter` + 熔断跳过；全源失败自动回退 SQLite `index_daily`。
fn routed_kline_uncached(
    symbol: &str,
    datalen: u32,
    target: Option<chrono::NaiveDate>,
) -> Result<Cached<Vec<IndexPoint>>> {
    let cs_code = csindex_index_code(symbol);
    let pure_code = symbol.trim().trim_start_matches(|c: char| !c.is_ascii_digit());
    let router = crate::core::source_registry::SourceRouter::global();
    let preferred: Option<&[&str]> = if cs_code.is_some() {
        Some(&["csindex", "sina", "tencent"])
    } else if pure_code == "399006" {
        Some(&["sina", "tencent", "cnindex"])
    } else {
        Some(&["sina", "tencent"])
    };

    let mut incomplete_best: Option<(Vec<IndexPoint>, String)> = None;
    let route_res = router.route(
        kline_dataset(symbol),
        symbol,
        preferred,
        |src| {
            let mut points = match src {
                "csindex" => {
                    let Some(c) = cs_code else {
                        return Err("csindex 未覆盖该代码".to_string());
                    };
                    csindex_kline_uncached(c, datalen).map_err(|e| format!("{e:#}"))?
                }
                "sina" => sina_kline_primary(symbol, datalen).map_err(|e| format!("{e:#}"))?,
                "tencent" => tencent_kline_uncached(symbol, datalen).map_err(|e| format!("{e:#}"))?,
                "cnindex" => cnindex_kline_uncached(pure_code, datalen).map_err(|e| format!("{e:#}"))?,
                other => return Err(format!("未知 K 线源：{other}")),
            };
            if points.is_empty() {
                return Err("空数据".to_string());
            }
            if let Some(tgt) = target {
                truncate_to_target(&mut points, tgt);
                if points.is_empty() {
                    return Err("截断到目标日后无数据".to_string());
                }
                if let Some(reason) = kline_incomplete_reason(&points, tgt) {
                    if incomplete_best.is_none() {
                        incomplete_best = Some((points, format!("{src}: {reason}")));
                    }
                    return Err(reason);
                }
            }
            let src_static: &'static str = match src {
                "csindex" => "csindex",
                "sina" => "sina",
                "tencent" => "tencent",
                "cnindex" => "cnindex",
                _ => "online",
            };
            mark_kline_last(&mut points, src_static, None);
            Ok(points)
        },
        || {
            let db = crate::core::db::ShisuiDb::open()?;
            let mut rows = db.query_index_daily(symbol, Some(datalen as usize))?;
            if rows.is_empty() {
                return Ok(None);
            }
            let last_date = rows.last().map(|r| r.date.clone()).unwrap_or_default();
            mark_kline_last(&mut rows, "sqlite_local", Some("ALL_ONLINE_SOURCES_FAILED".to_string()));
            Ok(Some((rows, last_date)))
        },
    );

    match route_res {
        Ok(mut outcome) => {
            if !outcome.stale {
                if let Some(reason) = outcome.fallback_reason.clone() {
                    if let Some(last) = outcome.value.last_mut() {
                        last.fallback_reason = Some(reason);
                    }
                }
                if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
                    let _ = db.upsert_index_daily(
                        symbol,
                        &outcome.value,
                        Some("unadjusted_price_only_no_dividends"),
                        &outcome.active_source,
                    );
                    let last_date = outcome.value.last().map(|p| p.date.as_str());
                    let _ = db.record_sync_success(
                        kline_dataset(symbol).as_str(),
                        symbol,
                        last_date,
                        &outcome.active_source,
                    );
                }
            } else {
                record_stale_route(kline_dataset(symbol).as_str(), symbol, &outcome);
            }
            let stale = outcome.stale;
            let active_source = outcome.active_source.clone();
            Ok(Cached::from_route(outcome.value, stale, active_source))
        }
        Err(e) => {
            if let Some((mut pts, reason)) = incomplete_best {
                mark_kline_last(&mut pts, "incomplete", Some(reason));
                Ok(Cached::plain_online(pts))
            } else {
                Err(anyhow!("{e}"))
            }
        }
    }
}

// ---------- 新浪：K线 ----------
/// K 线请求 URL 的生产构造（测试断言 symbol→URL 的生产路径映射，如
/// 指数 000300 必须走 sh000300 而不是 sz000300）。
pub fn kline_url(symbol: &str, datalen: u32) -> String {
    format!(
        "https://money.finance.sina.com.cn/quotes_service/api/json_v2.php/CN_MarketData.getKLineData?symbol={symbol}&scale=240&ma=no&datalen={datalen}"
    )
}

/// 腾讯行情备源：不复权日线（与新浪同口径）。仅在主源失败/坏正文时调用。
fn tencent_kline_uncached(symbol: &str, datalen: u32) -> Result<Vec<IndexPoint>> {
    let url = format!("https://web.ifzq.gtimg.cn/appstock/app/kline/kline?param={symbol},day,,,{datalen}");
    let text = http_text(&url, None, "tencent", kline_dataset(symbol))?;
    parse_tencent_kline(&text, symbol)
}

fn parse_tencent_kline(text: &str, symbol: &str) -> Result<Vec<IndexPoint>> {
    let v: Value = serde_json::from_str(text.trim())
        .with_context(|| format!("tencent kline 解析失败: {}", text.chars().take(80).collect::<String>()))?;
    if v.get("code").and_then(|x| x.as_i64()) != Some(0) {
        return Err(anyhow!("tencent kline code={:?}", v.get("code")));
    }
    let rows = v.pointer(&format!("/data/{symbol}/day"))
        .and_then(|x| x.as_array())
        .ok_or_else(|| anyhow!("tencent kline 无 day 数组"))?;
    let mut out = Vec::new();
    for row in rows {
        let Some(a) = row.as_array() else { continue };
        let day = a.first().and_then(|x| x.as_str()).unwrap_or_default().to_string();
        let close = a.get(2).and_then(|x| x.as_str()).unwrap_or("0").parse::<f64>().unwrap_or(0.0);
        let volume = a.get(5).and_then(|x| x.as_str()).unwrap_or("0").parse::<f64>().unwrap_or(0.0);
        if !day.is_empty() && close > 0.0 {
            out.push(IndexPoint { date: day, close, volume, ..Default::default() });
        }
    }
    if out.is_empty() { return Err(anyhow!("tencent kline 返回空数据")); }
    Ok(out)
}

fn sina_kline_primary(symbol: &str, datalen: u32) -> Result<Vec<IndexPoint>> {
    let url = kline_url(symbol, datalen);
    let text = http_text(&url, Some("https://finance.sina.com.cn/"), "sina", kline_dataset(symbol))?;
    let arr: Value = serde_json::from_str(text.trim())
        .with_context(|| format!("sina kline 解析失败: {}", text.chars().take(80).collect::<String>()))?;
    let mut out = Vec::new();
    for row in arr.as_array().ok_or_else(|| anyhow!("sina kline 非数组"))? {
        let day = row["day"].as_str().unwrap_or_default().to_string();
        let close = row["close"].as_str().unwrap_or("0").parse::<f64>().unwrap_or(0.0);
        let volume = row["volume"].as_str().unwrap_or("0").parse::<f64>().unwrap_or(0.0);
        if !day.is_empty() && close > 0.0 {
            out.push(IndexPoint { date: day, close, volume, ..Default::default() });
        }
    }
    if out.is_empty() {
        return Err(anyhow!("sina kline 返回空数据"));
    }
    Ok(out)
}

// ---------- 新浪：快照（GBK 编码） ----------
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SinaQuote {
    pub name: String,
    pub price: Option<f64>,
    pub pct: Option<f64>,
    pub amount_wan: Option<f64>, // 成交额（万元）
}

fn quote_number(raw: &str) -> Option<f64> {
    raw.trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

/// symbols 形如 s_sh000001（简称行情：名称,现价,涨跌,涨跌幅,成交量(手),成交额(万元)）
fn sina_quotes_uncached(symbols: &[&str]) -> Result<Vec<SinaQuote>> {
    let url = format!("https://hq.sinajs.cn/list={}", symbols.join(","));
    let text = http_text_gbk(
        &url,
        Some("https://finance.sina.com.cn/"),
        "sina",
        crate::core::source_registry::DatasetId::Quotes,
    )?;
    let out = parse_sina_quotes_text(&text);
    if out.is_empty() {
        return Err(anyhow!("sina quotes 返回空"));
    }
    Ok(out)
}

fn parse_sina_quotes_text(text: &str) -> Vec<SinaQuote> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some(start) = line.find('"') else { continue };
        let Some(end) = line.rfind('"') else { continue };
        if end <= start + 1 {
            continue;
        }
        let body = &line[start + 1..end];
        let fields: Vec<&str> = body.split(',').collect();
        if fields.len() < 6 {
            continue;
        }
        out.push(SinaQuote {
            name: fields[0].to_string(),
            price: quote_number(fields[1]).filter(|value| *value > 0.0),
            pct: quote_number(fields[3]),
            amount_wan: quote_number(fields[5]).filter(|value| *value >= 0.0),
        });
    }
    out
}

#[allow(dead_code)]
pub fn sina_quotes(symbols: &[&str]) -> Result<Cached<Vec<SinaQuote>>> {
    sina_quotes_with(symbols, false)
}

pub fn sina_quotes_with(symbols: &[&str], force: bool) -> Result<Cached<Vec<SinaQuote>>> {
    let key = format!("quotes_{}", symbols.join("_"));
    cached_json_with(&key, force, || sina_quotes_uncached(symbols))
}

// ---------- 东方财富：涨跌分布 ----------
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Breadth {
    pub adv: u32,
    pub dec: u32,
    pub flat: u32,
    pub date: String,
}

/// A 股全市场不可能上涨/下跌/平盘三者全为 0；带日期也视为缺失。
fn breadth_counts_ok(b: &Breadth) -> bool {
    u64::from(b.adv) + u64::from(b.dec) + u64::from(b.flat) > 0
}

/// 涨跌家数在线/缓存结果；None 表示不可用，不允许自动变成 0/0/0。
#[derive(Clone, Debug)]
pub(crate) struct BreadthOutcome {
    pub breadth: Option<Breadth>,
    pub source: String,
    pub stale: bool,
    pub cache_date: Option<String>,
    pub error: String,
    pub origin: DataOrigin,
}

#[derive(Serialize, Deserialize)]
struct BreadthCacheFile {
    breadth: Breadth,
    source: String,
}

pub fn breadth_em() -> Result<Breadth> {
    let url = "https://push2ex.eastmoney.com/getTopicZDFenBu?ut=7eea3edcaed734bea9cbfc24409ed989&dpt=wz.ztzt";
    let text = http_text(
        url,
        Some("https://quote.eastmoney.com/"),
        "eastmoney",
        crate::core::source_registry::DatasetId::Breadth,
    )?;
    let v: Value = serde_json::from_str(&text)?;
    parse_breadth_em(&v)
}

/// 解析东财涨跌分布；空数组、无效 bucket、全 0 都视为缺失，不返回伪造的 0/0/0。
fn parse_breadth_em(v: &Value) -> Result<Breadth> {
    let data = v.get("data").ok_or_else(|| anyhow!("push2ex 无 data"))?;
    let qdate = data["qdate"].as_i64().unwrap_or(0);
    let date = if qdate > 0 {
        let s = qdate.to_string();
        if s.len() == 8 {
            format!("{}-{}-{}", &s[0..4], &s[4..6], &s[6..8])
        } else {
            s
        }
    } else {
        String::new()
    };
    let fenbu = data["fenbu"]
        .as_array()
        .ok_or_else(|| anyhow!("push2ex 无 fenbu"))?;
    let (mut adv, mut dec, mut flat) = (0u32, 0u32, 0u32);
    let (mut seen_adv, mut seen_dec, mut seen_flat) = (false, false, false);
    let mut valid_buckets = 0usize;
    let mut total_count = 0u64;
    for bucket in fenbu {
        let Some(obj) = bucket.as_object() else {
            continue;
        };
        for (k, val) in obj {
            let Ok(key) = k.parse::<i32>() else {
                continue;
            };
            let Some(n) = val.as_u64() else {
                continue;
            };
            valid_buckets += 1;
            total_count = total_count.saturating_add(n);
            let n = n.min(u32::MAX as u64) as u32;
            if key > 0 {
                seen_adv = true;
                adv = adv.saturating_add(n);
            } else if key < 0 {
                seen_dec = true;
                dec = dec.saturating_add(n);
            } else {
                seen_flat = true;
                flat = flat.saturating_add(n);
            }
        }
    }
    if valid_buckets == 0 || total_count == 0 || !(seen_adv && seen_dec && seen_flat) {
        return Err(anyhow!("push2ex 无有效/完整 fenbu bucket"));
    }
    Ok(Breadth { adv, dec, flat, date })
}

/// 判断字符串是否已是 YYYY-MM-DD（只校验形状，不校验自然日合法性）。
fn is_iso_date(s: &str) -> bool {
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}


/// A5：原始展示与估值共用评估日/取值域/同日去重规则；最新候选无效则不回退。
fn bond_display(series: &[(String, f64)], eval: &str) -> Option<(String, f64)> {
    let last_date = series
        .iter()
        .map(|(d, _)| normalize_date(d))
        .filter(|d| !d.is_empty() && d.as_str() <= eval)
        .max()?;
    let mut vals: Vec<f64> = Vec::new();
    for (_, v) in series.iter().filter(|(d, _)| normalize_date(d) == last_date) {
        if !vals.iter().any(|u| (*u - *v).abs() < 1e-9) { vals.push(*v); }
    }
    if vals.len() != 1 { return None; }
    series
        .iter()
        .find(|(d, _)| normalize_date(d) == last_date)
        .map(|(_, v)| *v)
        .filter(|v| v.is_finite() && *v > 0.0 && *v <= crate::core::valuation::YIELD_MAX)
        .map(|v| (last_date, v))
}
/// 把数据源里的常见日期格式统一成 YYYY-MM-DD。
///
/// - `20261111` -> `2026-11-11`
/// - `2026-11-12 00:00:00` -> `2026-11-12`
/// - `2026-11-11` 保持不变
/// - 空或无法识别时原样返回，避免伪造日期。
pub fn normalize_date(raw: &str) -> String {
    let s = raw.trim();
    if s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()) {
        if let Ok(d) = chrono::NaiveDate::parse_from_str(s, "%Y%m%d") {
            return d.format("%Y-%m-%d").to_string();
        }
        return String::new();
    }
    if let Some(head) = s.get(..10) {
        if is_iso_date(head) {
            return head.to_string();
        }
        if head.as_bytes().get(4) == Some(&b'-') {
            return String::new();
        }
        let normalized = head.replace(['/', '.'], "-");
        if is_iso_date(&normalized) {
            return normalized;
        }
    }
    // 只保留能按已知供应商格式解析的日期；not-a-date 等标签不得冒充数据日期。
    String::new()
}

/// 从乐咕涨跌家数页面提取截至日期。
///
/// 当前页面用 `<span class="market-activity-time">2026-11-13 15:00:00</span>`
/// 展示日期，旧实现依赖的“统计日期”文案已不存在。
fn parse_legu_date(html: &str) -> Option<String> {
    const MARKER: &str = "market-activity-time";
    let start = html.find(MARKER)? + MARKER.len();
    let after_marker = &html[start..];
    let text_start = after_marker.find('>')? + 1;
    let text = &after_marker[text_start..];
    let text_end = text.find('<')?;
    let raw = text[..text_end].trim();
    let head = raw.get(..10)?;
    if is_iso_date(head) {
        Some(normalize_date(head))
    } else {
        None
    }
}

// ---------- 乐咕：涨跌家数兜底（HTML 表格） ----------
pub fn breadth_legu() -> Result<Breadth> {
    let html = http_text(
        "https://legulegu.com/stockdata/market-activity",
        Some("https://legulegu.com/"),
        "legu",
        crate::core::source_registry::DatasetId::Breadth,
    )?;
    let cap = |label: &str| -> Option<u32> {
        let pat = format!("{label}</td>");
        let idx = html.find(&pat)?;
        let rest = &html[idx + pat.len()..];
        let re_start = rest.find("<td")?;
        let re_end = rest[re_start..].find('>')? + re_start + 1;
        let cell = &rest[re_end..];
        let cell_end = cell.find('<')?;
        cell[..cell_end].trim().parse().ok()
    };
    let adv = cap("上涨").ok_or_else(|| anyhow!("legu 无上涨家数"))?;
    let dec = cap("下跌").ok_or_else(|| anyhow!("legu 无下跌家数"))?;
    let flat = cap("平盘").ok_or_else(|| anyhow!("legu 无平盘家数"))?;
    let date = parse_legu_date(&html).unwrap_or_default();
    let breadth = Breadth { adv, dec, flat, date };
    if !breadth_counts_ok(&breadth) {
        return Err(anyhow!("legu 涨跌家数全零（即使带日期也视为缺失）"));
    }
    Ok(breadth)
}

fn breadth_online() -> Result<(Breadth, String)> {
    use crate::core::source_registry::{DatasetId, SourceRouter};
    let router = SourceRouter::global();
    let outcome = router
        .route(
            DatasetId::Breadth,
            "cn",
            None,
            |src| match src {
                "eastmoney" => breadth_em()
                    .map(|b| (b, "东财".to_string()))
                    .map_err(|e| format!("{e:#}")),
                "legu" => breadth_legu()
                    .map(|b| (b, "乐咕".to_string()))
                    .map_err(|e| format!("{e:#}")),
                other => Err(format!("未知涨跌家数源：{other}")),
            },
            || {
                let db = crate::core::db::ShisuiDb::open()?;
                let rows = db.query_macro_series("breadth_adv_ratio", None)?;
                let Some(last) = rows.last() else {
                    return Ok(None);
                };
                if let Some(meta) = last.meta_json.as_deref() {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(meta) {
                        let adv = v.get("adv").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                        let dec = v.get("dec").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                        let flat = v.get("flat").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                        let b = Breadth {
                            adv,
                            dec,
                            flat,
                            date: last.trade_date.clone(),
                        };
                        if breadth_counts_ok(&b) {
                            return Ok(Some(((b, "sqlite_local".to_string()), last.trade_date.clone())));
                        }
                    }
                }
                Ok(None)
            },
        )
        .map_err(|e| anyhow!("{e}"))?;
    if !outcome.stale {
        let (ref b, ref src_label) = outcome.value;
        if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
            let total = b.adv.saturating_add(b.dec) as f64;
            let ratio = (total > 0.0).then_some(b.adv as f64 / total);
            let meta = serde_json::json!({ "adv": b.adv, "dec": b.dec, "flat": b.flat }).to_string();
            let _ = db.upsert_macro_series(
                "breadth_adv_ratio",
                &[(b.date.as_str(), ratio, None, Some(meta.as_str()))],
                src_label,
            );
            let _ = db.record_sync_success("Breadth", "cn", Some(&b.date), &outcome.active_source);
        }
    } else {
        record_stale_route("Breadth", "cn", &outcome);
    }
    Ok(outcome.value)
}

/// 在线失败时读取最后有效 breadth 缓存；坏缓存跳过，无缓存返回 None。
/// 缓存命中必须标 stale + cache_date，后续再按核心日期做 H3 stale/missing 判定。
fn breadth_with_cache_in(
    dir: &std::path::Path,
    fetch: impl FnOnce() -> Result<(Breadth, String)>,
) -> BreadthOutcome {
    let fetched = fetch().and_then(|(breadth, source)| {
        if breadth_counts_ok(&breadth) {
            Ok((breadth, source))
        } else {
            Err(anyhow!("BREADTH_ALL_ZERO：涨跌平全零，即使带日期也视为缺失"))
        }
    });
    match fetched {
        Ok((breadth, source)) => {
            let file = dir.join(format!("breadth_{}.json", today_yyyymmdd()));
            let payload = BreadthCacheFile {
                breadth: breadth.clone(),
                source: source.clone(),
            };
            if let Ok(text) = serde_json::to_string(&payload) {
                let _ = write_cache_atomic(&file, &text);
            }
            BreadthOutcome {
                breadth: Some(breadth),
                source,
                stale: false,
                cache_date: None,
                error: String::new(),
                origin: DataOrigin::Online,
            }
        }
        Err(e) => {
            let mut candidates: Vec<(String, std::path::PathBuf)> = Vec::new();
            if let Ok(rd) = std::fs::read_dir(dir) {
                for ent in rd.flatten() {
                    let name = ent.file_name().to_string_lossy().to_string();
                    if !name.starts_with("breadth_") || !name.ends_with(".json") {
                        continue;
                    }
                    let date = name
                        .trim_start_matches("breadth_")
                        .trim_end_matches(".json")
                        .to_string();
                    if date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()) {
                        candidates.push((date, ent.path()));
                    }
                }
            }
            candidates.sort_by(|a, b| b.0.cmp(&a.0));
            for (date, path) in candidates {
                let Ok(text) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let Ok(cached) = serde_json::from_str::<BreadthCacheFile>(&text) else {
                    continue;
                };
                if cached.breadth.date.is_empty() || !breadth_counts_ok(&cached.breadth) {
                    continue;
                }
                return BreadthOutcome {
                    breadth: Some(cached.breadth),
                    source: cached.source,
                    stale: true,
                    cache_date: Some(date),
                    error: String::new(),
                    origin: DataOrigin::Cache,
                };
            }
            BreadthOutcome {
                breadth: None,
                source: "东方财富/乐咕".to_string(),
                stale: false,
                cache_date: None,
                error: format!("{e:#}"),
                origin: DataOrigin::Online,
            }
        }
    }
}

fn breadth_with_cache() -> BreadthOutcome {
    breadth_with_cache_in(&cache_dir(), breadth_online)
}

/// 供罗盘等核心模块复用同一套 breadth 校验/缓存/stale 语义。
pub(crate) fn breadth_current() -> BreadthOutcome {
    breadth_with_cache()
}

// ---------- 指标计算 ----------
fn today_yyyymmdd() -> String {
    // 北京时间日期：当日缓存按北京时间零点翻新，与本机时区无关。
    now_cst().format("%Y%m%d").to_string()
}

/// 行情缓存保留天数；超过的按文件名里的日期删除。
const CACHE_KEEP_DAYS: i64 = 30;

/// 删除超过保留期的当日缓存文件；不匹配 `key_YYYYMMDD.json` 的文件一律不动。
fn prune_cache_in(dir: &std::path::Path, today: chrono::NaiveDate, keep_days: i64) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let cutoff = today - chrono::Duration::days(keep_days);
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(stem) = name.strip_suffix(".json") else {
            continue;
        };
        let Some(date_text) = stem.rsplit('_').next() else {
            continue;
        };
        if date_text.len() != 8 || !date_text.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(date) = chrono::NaiveDate::parse_from_str(date_text, "%Y%m%d") else {
            continue;
        };
        if date < cutoff && std::fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// 每个进程每天只清一次，避免每次缓存读写都遍历目录。
fn maybe_prune_cache(dir: &std::path::Path) {
    static PRUNED_FOR: std::sync::OnceLock<std::sync::Mutex<String>> =
        std::sync::OnceLock::new();
    let today = now_cst().date_naive();
    let today_text = today.format("%Y%m%d").to_string();
    let state = PRUNED_FOR.get_or_init(|| std::sync::Mutex::new(String::new()));
    let mut last = state.lock().unwrap_or_else(|e| e.into_inner());
    if *last == today_text {
        return;
    }
    *last = today_text;
    drop(last);
    let _ = prune_cache_in(dir, today, CACHE_KEEP_DAYS);
}

fn cache_dir() -> std::path::PathBuf {
    let dir = cache_dir_from(&crate::core::store::data_dir());
    maybe_prune_cache(&dir);
    dir
}

/// P0.1：缓存根统一跟随 store 数据目录（含 --serve --data-dir 覆盖）。
fn cache_dir_from(data_dir: &std::path::Path) -> std::path::PathBuf {
    let dir = data_dir.join("cache");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn sanitize_key(key: &str) -> String {
    key.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

/// 原子写入缓存：写同目录临时文件后 rename；失败时清理临时文件，
/// 已有缓存文件保持原样，不会被半截数据破坏。
fn write_cache_atomic(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let dir = path.parent().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "缓存路径无效")
    })?;
    let pid = std::process::id();
    for attempt in 0..8u32 {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = dir.join(format!(
            ".cache.tmp.{}.{}.{}",
            pid, nanos, attempt
        ));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(mut file) => {
                let written = file.write_all(text.as_bytes()).and_then(|_| file.sync_all());
                drop(file);
                if let Err(e) = written {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
                if let Err(e) = std::fs::rename(&tmp, path) {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
                return Ok(());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "无法创建唯一缓存临时文件",
    ))
}

// B2：强刷策略随请求传递（`cached_json_with` 的 `bypass_today` 参数），
// 不再使用进程级全局开关——强刷 A 与普通请求重叠时，普通请求仍按正常
// 当日缓存策略读取；B 先结束也不会改变 A 的策略。

/// 当日 JSON 缓存核心逻辑（目录可注入，便于测试）：
/// 命中当日缓存直接返回；抓取失败时按日期从新到旧逐个尝试旧缓存，
/// 最新缓存损坏也能继续找更早的有效候选；全部失败才返回原始错误。
/// `bypass_today=true` 供强刷使用：跳过当日缓存的读取（不删文件），
/// 直接抓取新内容，成功后原子覆盖当日文件。
fn cached_json_in<T: Serialize + serde::de::DeserializeOwned>(
    dir: &std::path::Path,
    key: &str,
    fetch: impl FnOnce() -> Result<T>,
    bypass_today: bool,
) -> Result<Cached<T>> {
    cached_json_in_validated(dir, key, fetch, bypass_today, &|_| true, None)
}

/// P1-05：当日缓存命中还要通过 `accept`；不通过就重新抓取。
/// 盘前/盘中写下的不完整序列不能靠自然日缓存整天有效。
///
/// `retry_after` 限制重抓频率：缓存文件在窗口内刚抓过仍然不完整时，
/// 直接返回它并标 stale，避免长期不完整的标的在每次读取时都打一次网络。
fn cached_json_in_validated<T: Serialize + serde::de::DeserializeOwned>(
    dir: &std::path::Path,
    key: &str,
    fetch: impl FnOnce() -> Result<T>,
    bypass_today: bool,
    accept: &dyn Fn(&T) -> bool,
    retry_after: Option<std::time::Duration>,
) -> Result<Cached<T>> {
    cached_json_in_route_validated(
        dir,
        key,
        || fetch().map(Cached::plain_online),
        bypass_today,
        accept,
        retry_after,
    )
}

fn cached_json_in_route<T: Serialize + serde::de::DeserializeOwned>(
    dir: &std::path::Path,
    key: &str,
    fetch: impl FnOnce() -> Result<Cached<T>>,
    bypass_today: bool,
) -> Result<Cached<T>> {
    cached_json_in_route_validated(dir, key, fetch, bypass_today, &|_| true, None)
}

/// 与 cached_json_in_validated 相同，但 fetch 返回带来源元数据的 Cached：
/// 仅 Online 且非 stale 的结果写入当日缓存；SQLite 降级不落当日缓存，避免下一次命中时丢失 stale。
fn cached_json_in_route_validated<T: Serialize + serde::de::DeserializeOwned>(
    dir: &std::path::Path,
    key: &str,
    fetch: impl FnOnce() -> Result<Cached<T>>,
    bypass_today: bool,
    accept: &dyn Fn(&T) -> bool,
    retry_after: Option<std::time::Duration>,
) -> Result<Cached<T>> {
    let today = today_yyyymmdd();
    let file = dir.join(format!("{}_{}.json", sanitize_key(key), today));
    if !bypass_today {
        if let Ok(text) = std::fs::read_to_string(&file) {
            if let Ok(v) = serde_json::from_str::<T>(&text) {
                if accept(&v) {
                    return Ok(Cached::cache_hit(v, false, None));
                }
                if let Some(window) = retry_after {
                    let fresh = std::fs::metadata(&file)
                        .and_then(|meta| meta.modified())
                        .ok()
                        .and_then(|modified| modified.elapsed().ok())
                        .is_some_and(|age| age < window);
                    if fresh {
                        return Ok(Cached::cache_hit(v, true, Some(today)));
                    }
                }
            }
        }
    }
    // 当日缓存缺失/损坏/未通过校验（或强刷绕过）：重新抓取。写入失败不影响本次返回值，
    // 旧文件原样保留。
    let fetched = fetch()?;
    if fetched.origin == DataOrigin::Online && !fetched.stale {
        if let Ok(text) = serde_json::to_string(&fetched.value) {
            let _ = write_cache_atomic(&file, &text);
        }
    }
    Ok(fetched)
}

/// 抓取失败后的回退：同 key 的旧日期缓存，从新到旧逐个尝试解析。
/// 不会破坏任何已有文件；一个都不可用时返回原始抓取错误。
fn fallback_cache_in<T: serde::de::DeserializeOwned>(
    dir: &std::path::Path,
    key: &str,
    original: anyhow::Error,
) -> Result<Cached<T>> {
    let prefix = format!("{}_", sanitize_key(key));
    let mut candidates: Vec<(String, std::path::PathBuf)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if name.starts_with(&prefix) && name.ends_with(".json") {
                let stem = name.trim_end_matches(".json").to_string();
                let date = stem.rsplit('_').next().unwrap_or_default().to_string();
                if !date.is_empty() && date.chars().all(|c| c.is_ascii_digit()) {
                    candidates.push((date, ent.path()));
                }
            }
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    for (date, path) in candidates {
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(v) = serde_json::from_str::<T>(&text) {
                return Ok(Cached::cache_hit(v, true, Some(date)));
            }
        }
    }
    Err(original)
}

/// 当日 JSON 缓存：命中直接返回；抓取失败回退到最近一次有效旧缓存。
/// 普通请求（`cached_json`）始终按当日缓存策略；强刷通过 `cached_json_with`
/// 显式传入 `bypass_today=true`，策略只作用于本次调用及其嵌套抓取。
#[allow(dead_code)]
pub fn cached_json<T: Serialize + serde::de::DeserializeOwned>(
    key: &str,
    fetch: impl FnOnce() -> Result<T>,
) -> Result<Cached<T>> {
    cached_json_with(key, false, fetch)
}

/// B2：请求级缓存策略。`bypass_today=true` 只绕过当日缓存读取，不删除文件；
/// 新内容成功后原子覆盖，失败时当日/更旧的好缓存仍可回退。
pub fn cached_json_with<T: Serialize + serde::de::DeserializeOwned>(
    key: &str,
    bypass_today: bool,
    fetch: impl FnOnce() -> Result<T>,
) -> Result<Cached<T>> {
    let dir = cache_dir();
    match cached_json_in(&dir, key, fetch, bypass_today) {
        Ok(v) => Ok(v),
        Err(e) => fallback_cache_in(&dir, key, e),
    }
}

/// P1-05：当日缓存命中必须通过 `accept`，否则重新抓取；抓取失败仍按日期回退旧缓存。
pub fn cached_json_with_validated<T: Serialize + serde::de::DeserializeOwned>(
    key: &str,
    bypass_today: bool,
    accept: &dyn Fn(&T) -> bool,
    retry_after: Option<std::time::Duration>,
    fetch: impl FnOnce() -> Result<T>,
) -> Result<Cached<T>> {
    let dir = cache_dir();
    match cached_json_in_validated(&dir, key, fetch, bypass_today, accept, retry_after) {
        Ok(v) => Ok(v),
        Err(e) => fallback_cache_in(&dir, key, e),
    }
}

/// SourceRouter 路径的缓存入口：闭包返回带 stale/active_source/origin 的 Cached。
pub fn cached_json_route_with<T: Serialize + serde::de::DeserializeOwned>(
    key: &str,
    bypass_today: bool,
    fetch: impl FnOnce() -> Result<Cached<T>>,
) -> Result<Cached<T>> {
    let dir = cache_dir();
    match cached_json_in_route(&dir, key, fetch, bypass_today) {
        Ok(v) => Ok(v),
        Err(e) => fallback_cache_in(&dir, key, e),
    }
}

/// 带内容校验的 SourceRouter 路径入口（K 线使用）。
pub fn cached_json_route_with_validated<T: Serialize + serde::de::DeserializeOwned>(
    key: &str,
    bypass_today: bool,
    accept: &dyn Fn(&T) -> bool,
    retry_after: Option<std::time::Duration>,
    fetch: impl FnOnce() -> Result<Cached<T>>,
) -> Result<Cached<T>> {
    let dir = cache_dir();
    match cached_json_in_route_validated(&dir, key, fetch, bypass_today, accept, retry_after) {
        Ok(v) => Ok(v),
        Err(e) => fallback_cache_in(&dir, key, e),
    }
}

/// 带内容校验的当日 JSON 缓存（B3）：缓存命中与新鲜抓取都必须通过 validate；
/// 校验失败的新内容不会写入缓存（HTTP 200 错误正文不能覆盖好缓存），
/// 随后按日期回退到最近一份通过校验的旧缓存。
fn cached_json_checked_in<T, V>(
    dir: &std::path::Path,
    key: &str,
    bypass_today: bool,
    validate: &V,
    fetch: impl FnOnce() -> Result<T>,
) -> Result<Cached<T>>
where
    T: Serialize + serde::de::DeserializeOwned,
    V: Fn(&T) -> Result<()>,
{
    let today = today_yyyymmdd();
    let file = dir.join(format!("{}_{}.json", sanitize_key(key), today));
    if !bypass_today {
        if let Ok(text) = std::fs::read_to_string(&file) {
            if let Ok(v) = serde_json::from_str::<T>(&text) {
                if validate(&v).is_ok() {
                    return Ok(Cached::cache_hit(v, false, None));
                }
            }
        }
    }
    let value = fetch()?;
    validate(&value)?;
    if let Ok(text) = serde_json::to_string(&value) {
        let _ = write_cache_atomic(&file, &text);
    }
    Ok(Cached::plain_online(value))
}

fn fallback_cache_checked_in<T, V>(
    dir: &std::path::Path,
    key: &str,
    original: anyhow::Error,
    validate: &V,
) -> Result<Cached<T>>
where
    T: serde::de::DeserializeOwned,
    V: Fn(&T) -> Result<()>,
{
    let prefix = format!("{}_", sanitize_key(key));
    let mut candidates: Vec<(String, std::path::PathBuf)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if name.starts_with(&prefix) && name.ends_with(".json") {
                let stem = name.trim_end_matches(".json").to_string();
                let date = stem.rsplit('_').next().unwrap_or_default().to_string();
                if !date.is_empty() && date.chars().all(|c| c.is_ascii_digit()) {
                    candidates.push((date, ent.path()));
                }
            }
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    for (date, path) in candidates {
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(v) = serde_json::from_str::<T>(&text) {
                if validate(&v).is_ok() {
                    return Ok(Cached::cache_hit(v, true, Some(date)));
                }
            }
        }
    }
    Err(original)
}

/// 带校验的缓存入口：命中/抓取/回退都校验，坏内容不得进入缓存或冒充好数据。
pub fn cached_json_checked<T, V>(
    key: &str,
    validate: V,
    fetch: impl FnOnce() -> Result<T>,
) -> Result<Cached<T>>
where
    T: Serialize + serde::de::DeserializeOwned,
    V: Fn(&T) -> Result<()>,
{
    let dir = cache_dir();
    match cached_json_checked_in(&dir, key, false, &validate, fetch) {
        Ok(v) => Ok(v),
        Err(e) => fallback_cache_checked_in(&dir, key, e, &validate),
    }
}

/// 清空全部行情缓存（设置页「清空行情缓存」显式操作；确认文案需说明含历史缓存）。
/// B2：这是唯一删除缓存文件的入口——强刷不再预删当日缓存。
pub fn clear_cache() {
    let dir = cache_dir();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for ent in rd.flatten() {
            if ent.path().extension().map(|e| e == "json").unwrap_or(false) {
                let _ = std::fs::remove_file(ent.path());
            }
        }
    }
}

/// 供应商日期只接受完整合法日期（可带完整时间）；不能先截前 10 位再解析。
fn normalize_supplier_date(raw: &str) -> Option<String> {
    let d = crate::core::valuation::parse_ymd(raw)?;
    Some(d.format("%Y%m%d").to_string())
}

/// 中证指数 PE 解析（生产入口与测试共用）。
/// 日期合法但 PE 缺失/非数字/为 0 时写入 -1 哨兵，保留“最新候选日不可用”证据；
/// 下游 valuation 看到 -1 会判 PE_LATEST_INVALID，而不是退回更早的合法值。
pub(crate) fn parse_csindex_pe_payload(text: &str) -> Result<Vec<(String, f64)>> {
    let v: Value = serde_json::from_str(text)?;
    let mut out = Vec::new();
    if let Some(rows) = v["data"].as_array() {
        for r in rows {
            let Some(date) = r["tradeDate"].as_str().and_then(normalize_supplier_date) else {
                continue;
            };
            let pe = r["peg"].as_f64().or_else(|| {
                r["peg"].as_str().and_then(|s| s.parse::<f64>().ok())
            });
            let value = match pe {
                Some(v) if v.is_finite() && v > 0.0 => v,
                _ => -1.0,
            };
            out.push((date, value));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    if out.is_empty() {
        return Err(anyhow!("csindex 无 PE 数据"));
    }
    Ok(out)
}

/// 中证指数日线解析（生产入口与 fixture 共用）。
/// tradeDate 规范化 YYYY-MM-DD；close 必填且 >0；tradingVol 必填（股，与新浪 volume 同口径）；
/// OHLC/changePct/tradingValue 可缺失；tradingValue 原单位亿元。
/// 重复日期以后出现的行覆盖先前行；输出升序并只保留最近 datalen 条。
pub(crate) fn parse_csindex_kline_payload(
    text: &str,
    datalen: u32,
) -> Result<Vec<IndexPoint>> {
    let v: Value = serde_json::from_str(text)?;
    let rows = v["data"]
        .as_array()
        .ok_or_else(|| anyhow!("csindex index-perf 无 data 数组"))?;
    let number = |row: &Value, key: &str| -> Option<f64> {
        row.get(key).and_then(|v| {
            v.as_f64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        })
    };
    let mut by_date: BTreeMap<String, IndexPoint> = BTreeMap::new();
    for row in rows {
        let Some(date) = row["tradeDate"]
            .as_str()
            .map(normalize_date)
            .filter(|d| !d.is_empty())
        else {
            continue;
        };
        let Some(close) = number(row, "close").filter(|v| v.is_finite() && *v > 0.0) else {
            continue;
        };
        let Some(volume) = number(row, "tradingVol").filter(|v| v.is_finite() && *v >= 0.0) else {
            continue;
        };
        let positive = |key: &str| number(row, key).filter(|v| v.is_finite() && *v > 0.0);
        let change_pct = number(row, "changePct").filter(|v| v.is_finite());
        let amount_yi = number(row, "tradingValue").filter(|v| v.is_finite());
        let point = IndexPoint {
            date: date.clone(),
            close,
            volume,
            open: positive("open"),
            high: positive("high"),
            low: positive("low"),
            change_pct,
            amount_yi,
            provider: None,
            fallback_reason: None,
        };
        // 确定契约：同一 tradeDate 后出现的行覆盖先前行。
        by_date.insert(date, point);
    }
    if by_date.is_empty() {
        return Err(anyhow!("csindex index-perf 返回空数据"));
    }
    let mut out: Vec<IndexPoint> = by_date.into_values().collect();
    if datalen > 0 && out.len() > datalen as usize {
        out = out.split_off(out.len() - datalen as usize);
    }
    Ok(out)
}

/// 中证指数日线（index-perf）；归档 dataset=IndexDaily，provider=csindex。
fn csindex_kline_uncached(code: &str, datalen: u32) -> Result<Vec<IndexPoint>> {
    let end = today_yyyymmdd();
    let url = format!(
        "https://www.csindex.com.cn/csindex-home/perf/index-perf?indexCode={code}&startDate=20050101&endDate={end}"
    );
    let text = http_text(
        &url,
        Some("https://www.csindex.com.cn/"),
        "csindex",
        crate::core::source_registry::DatasetId::IndexDaily,
    )?;
    parse_csindex_kline_payload(&text, datalen)
}

/// 中证指数日线 PE 序列（2011 年起；增量同步时从水位回退 14 天起拉取）：date(YYYYMMDD), PE
fn csindex_pe_series_with_start(code: &str, start_yyyymmdd: &str) -> Result<Vec<(String, f64)>> {
    let end = today_yyyymmdd();
    let url = format!(
        "https://www.csindex.com.cn/csindex-home/perf/index-perf?indexCode={code}&startDate={start_yyyymmdd}&endDate={end}"
    );
    let text = http_text(
        &url,
        Some("https://www.csindex.com.cn/"),
        "csindex",
        crate::core::source_registry::DatasetId::IndexPe,
    )?;
    parse_csindex_pe_payload(&text)
}

fn incremental_start_yyyymmdd(last_trade_date: Option<&str>, default_start: &str) -> String {
    let Some(raw) = last_trade_date else {
        return default_start.to_string();
    };
    let Ok(d) = chrono::NaiveDate::parse_from_str(&normalize_date(raw), "%Y-%m-%d") else {
        return default_start.to_string();
    };
    let since = d - chrono::Duration::days(14);
    since.format("%Y%m%d").to_string()
}

/// 10 年期国债收益率解析：实际数据源为东方财富 RPTA_WEB_TREASURYYIELD（生产入口与测试共用）。
pub(crate) fn parse_bond10_payload(text: &str) -> Result<Vec<(String, f64)>> {
    let v: Value = serde_json::from_str(text)?;
    let mut out = Vec::new();
    if let Some(rows) = v["result"]["data"].as_array() {
        for r in rows {
            let Some(date) = r["SOLAR_DATE"].as_str().and_then(normalize_supplier_date) else {
                continue;
            };
            // 日期合法但收益率缺失/非法时保留该日候选（-999 哨兵），
            // 不能让上游抹掉最新日、把较早价差当成当期结论。
            let value = match r["EMM00166466"].as_f64() {
                Some(y) if y.is_finite() => y,
                _ => -999.0,
            };
            out.push((date, value));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    if out.is_empty() {
        return Err(anyhow!("国债收益率无数据"));
    }
    Ok(out)
}

/// 10 年期国债收益率序列（东方财富，近期，降序接口转升序）
fn bond10_series_uncached() -> Result<Vec<(String, f64)>> {
    let url = "https://datacenter-web.eastmoney.com/api/data/v1/get?reportName=RPTA_WEB_TREASURYYIELD&columns=ALL&sortColumns=SOLAR_DATE&sortTypes=-1&pageNumber=1&pageSize=5000";
    let text = http_text(
        url,
        Some("https://data.eastmoney.com/"),
        "eastmoney",
        crate::core::source_registry::DatasetId::Bond10,
    )?;
    parse_bond10_payload(&text)
}

fn cell_f64(cell: &calamine::Data) -> Option<f64> {
    match cell {
        calamine::Data::Float(v) if v.is_finite() => Some(*v),
        calamine::Data::Int(v) => Some(*v as f64),
        _ => None,
    }
}

fn indicator_date_cell(cell: Option<&calamine::Data>) -> Option<String> {
    match cell? {
        calamine::Data::Int(i) => Some(i.to_string()),
        calamine::Data::Float(f) if f.is_finite() => Some(format!("{:.0}", f)),
        calamine::Data::String(s) => Some(s.trim().to_string()),
        _ => None,
    }
}

/// 中证指数估值文件（含 PE1 与股息率1），文件仅含近约 20 个交易日
/// P0.3：日期非空即保留该行；PE/股息率缺失或非法写 -1 哨兵，避免最新行被整行丢弃。
fn indicator_row(date: String, pe: Option<f64>, dy: Option<f64>) -> Option<(String, f64, f64)> {
    let date = date.trim().to_string();
    if date.is_empty() {
        return None;
    }
    let pe = pe.filter(|v| v.is_finite() && *v > 0.0).unwrap_or(-1.0);
    let dy = dy.filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(-1.0);
    Some((date, pe, dy))
}

fn csindex_indicator_uncached(code: &str) -> Result<Vec<(String, f64, f64)>> {
    use calamine::Reader;
    let url = format!(
        "https://oss-ch.csindex.com.cn/static/html/csindex/public/uploads/file/autofile/indicator/{code}indicator.xls"
    );
    let resp = ureq::get(&url)
        .set("User-Agent", UA)
        .timeout(Duration::from_secs(20))
        .call()
        .map_err(|e| anyhow!("{url}: {e}"))?;
    let content_type = resp.header("content-type").unwrap_or("").to_string();
    let bytes = read_body_limited(resp.into_reader(), MAX_TEXT_RESPONSE_BYTES)
        .map_err(|e| anyhow!("{url}: {e}"))?;
    archive_http(
        "csindex",
        crate::core::source_registry::DatasetId::IndexDividend,
        &url,
        &content_type,
        &bytes,
    );
    let mut wb = calamine::open_workbook_auto_from_rs(std::io::Cursor::new(bytes))
        .map_err(|e| anyhow!("xls 解析失败: {e}"))?;
    let range = wb
        .worksheet_range_at(0)
        .ok_or_else(|| anyhow!("无工作表"))?
        .map_err(|e| anyhow!("读取工作表失败: {e}"))?;
    let mut out = Vec::new();
    for row in range.rows().skip(1) {
        let Some(date) = indicator_date_cell(row.first()) else {
            continue;
        };
        let pe = row.get(6).and_then(cell_f64);
        let dy = row.get(8).and_then(cell_f64);
        if let Some(kept) = indicator_row(date, pe, dy) {
            out.push(kept);
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    if out.is_empty() {
        return Err(anyhow!("{code} 估值文件无数据"));
    }
    Ok(out)
}

/// P0.3：最新行股息率无效时不生成 DividendInfo；chg20 的对照值取
/// “距最新约 20 个交易日”的有效行（当前 XLS 约 20 行，即最早有效行），
/// 跳过历史 -1 哨兵，不用上一有效日。
fn dividend_info_from_rows(rows: &[(String, f64, f64)]) -> Option<DividendInfo> {
    if rows.len() < 2 {
        return None;
    }
    let last = rows.last()?;
    if !(last.2.is_finite() && last.2 >= 0.0) {
        return None;
    }
    // 最新行之外，向前最多 20 行作为对照窗口；哨兵行不参与。
    let start = rows.len().saturating_sub(21);
    let reference = rows[start..rows.len() - 1]
        .iter()
        .find(|(_, _, dy)| dy.is_finite() && *dy >= 0.0)?;
    Some(DividendInfo {
        dy: last.2,
        chg20: last.2 - reference.2,
        date: normalize_date(&last.0),
    })
}

/// 解析两融历史：取最新一行，并用第 21 行计算 20 日变化。
///
/// P0.2：每个数值字段独立判定；缺失/非法 → None 并记入 missing_fields，
/// 不再用 0 兜底（0 对 rzye/pct 视为缺失，net_buy 允许真 0/负数）。
/// 接口返回空数组或缺少 result.data 时返回 Err，绝不对 rows[0] 直接索引。
fn parse_margin(v: &Value) -> Result<MarginInfo> {
    let rows = v["result"]["data"]
        .as_array()
        .ok_or_else(|| anyhow!("两融无数据"))?;
    let latest = rows
        .first()
        .ok_or_else(|| anyhow!("两融数据为空"))?;
    let mut missing = Vec::new();

    let rzye_raw = latest["RZYE"]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.0);
    if rzye_raw.is_none() {
        missing.push("rzye_yi".to_string());
    }
    let pct_float = latest["RZYEZB"]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.0 && *v <= 100.0);
    if pct_float.is_none() {
        missing.push("pct_float".to_string());
    }
    let net_buy_10d = latest["RZJME10D"]
        .as_f64()
        .filter(|v| v.is_finite());
    if net_buy_10d.is_none() {
        missing.push("net_buy_10d_yi".to_string());
    }
    // 20 日变化必须有满 21 行且第 21 行融资余额有效；不得用当前值回填成 0。
    let chg20 = if rows.len() >= 21 {
        let old = rows[20]["RZYE"]
            .as_f64()
            .filter(|v| v.is_finite() && *v > 0.0);
        match (rzye_raw, old) {
            (Some(cur), Some(old)) => Some(cur / old - 1.0),
            _ => None,
        }
    } else {
        None
    };
    if chg20.is_none() {
        missing.push("chg20".to_string());
    }
    let as_of = normalize_date(latest["DIM_DATE"].as_str().unwrap_or_default());

    Ok(MarginInfo {
        rzye_yi: rzye_raw.map(|v| v / 1e8),
        pct_float,
        chg20,
        net_buy_10d_yi: net_buy_10d.map(|v| v / 1e8),
        as_of,
        missing_fields: missing,
    })
}

/// 两融：融资余额（亿）、占流通市值、20 日变化
fn margin_info_uncached() -> Result<MarginInfo> {
    let url = "https://datacenter-web.eastmoney.com/api/data/v1/get?reportName=RPTA_RZRQ_LSHJ&columns=ALL&sortColumns=dim_date&sortTypes=-1&pageNumber=1&pageSize=30";
    let text = http_text(
        url,
        Some("https://data.eastmoney.com/"),
        "eastmoney",
        crate::core::source_registry::DatasetId::Margin,
    )?;
    let v: Value = serde_json::from_str(&text)?;
    parse_margin(&v)
}

/// 纯解析 Eastmoney push2his 日K最后一条有效 `(YYYY-MM-DD, close)`（HSAHP 等指数使用）。
#[cfg(test)]
pub fn parse_eastmoney_kline_close(body: &str) -> Option<(String, f64)> {
    let v: Value = serde_json::from_str(body).ok()?;
    let klines = v.pointer("/data/klines").and_then(|x| x.as_array())?;
    for row in klines.iter().rev() {
        let Some(line) = row.as_str() else { continue };
        let parts: Vec<&str> = line.split(',').collect();
        if parts.len() < 3 {
            continue;
        }
        let date = normalize_date(parts[0]);
        if date.len() != 10 {
            continue;
        }
        if let Ok(close) = parts[2].trim().parse::<f64>() {
            if close.is_finite() && close > 0.0 {
                return Some((date, close));
            }
        }
    }
    None
}

/// 解析东财 `f10/lsjz` 净值分页 JSON 为 `NavRow` 列表（`eastmoney_fund` 备源）。
pub fn parse_lsjz_nav_rows(text: &str) -> Result<Vec<crate::core::etf_metrics::NavRow>> {
    let v: Value = serde_json::from_str(text)?;
    let rows = v
        .pointer("/Data/LSJZList")
        .and_then(|x| x.as_array())
        .ok_or_else(|| anyhow!("lsjz 无 Data.LSJZList"))?;
    let mut by_date: BTreeMap<chrono::NaiveDate, (f64, bool)> = BTreeMap::new();
    for r in rows {
        let Some(date_str) = r.get("FSRQ").and_then(|x| x.as_str()).map(normalize_date) else {
            continue;
        };
        let Ok(d) = chrono::NaiveDate::parse_from_str(&date_str, "%Y-%m-%d") else {
            continue;
        };
        let nav = r
            .get("DWJZ")
            .and_then(|x| {
                x.as_f64()
                    .or_else(|| x.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
            })
            .filter(|n| n.is_finite() && *n >= crate::core::etf_metrics::MIN_NAV);
        let Some(nav_val) = nav else { continue };
        let fhsp = r.get("FHSP").and_then(|x| x.as_str()).unwrap_or("").trim();
        let is_div = !fhsp.is_empty();
        by_date.insert(d, (nav_val, is_div));
    }
    if by_date.is_empty() {
        return Err(anyhow!("lsjz 无有效净值记录"));
    }
    Ok(by_date
        .into_iter()
        .map(|(d, (nav, is_div))| (d, nav, is_div))
        .collect())
}

/// ETF 带真实成交额（`amount_yi`）的日线序列（优先东财日 K，备选新浪/腾讯，全失败回退 SQLite）。
pub fn etf_daily_with_amount(fund_code: &str, datalen: u32) -> Result<Cached<Vec<IndexPoint>>> {
    let code = fund_code.trim();
    let sym = crate::core::store::sina_symbol(code)
        .ok_or_else(|| anyhow!("无效 ETF 代码：{fund_code}"))?;
    let key = format!("etf_daily_amt_{code}_{datalen}");
    cached_json_route_with(&key, false, || {
        use crate::core::source_registry::{DatasetId, SourceRouter};
        let router = SourceRouter::global();
        let outcome = router
            .route(
                DatasetId::EtfDaily,
                code,
                Some(&["eastmoney", "sina", "tencent"]),
                |src| match src {
                    "eastmoney" => eastmoney_kline_uncached(&sym, datalen).map_err(|e| format!("{e:#}")),
                    "sina" => sina_kline_primary(&sym, datalen).map_err(|e| format!("{e:#}")),
                    "tencent" => tencent_kline_uncached(&sym, datalen).map_err(|e| format!("{e:#}")),
                    other => Err(format!("未知 ETF 日线源：{other}")),
                },
                || {
                    let db = crate::core::db::ShisuiDb::open()?;
                    let rows = db.query_etf_daily_nav(code)?;
                    let pts: Vec<IndexPoint> = rows
                        .into_iter()
                        .filter_map(|r| {
                            let close = r.close.filter(|c| c.is_finite() && *c > 0.0)?;
                            Some(IndexPoint {
                                date: r.trade_date,
                                close,
                                volume: 0.0,
                                amount_yi: r.amount_yi,
                                provider: Some("sqlite_local".to_string()),
                                ..Default::default()
                            })
                        })
                        .collect();
                    if pts.is_empty() {
                        return Ok(None);
                    }
                    let last = pts.last().map(|p| p.date.clone()).unwrap_or_default();
                    Ok(Some((pts, last)))
                },
            )
            .map_err(|e| anyhow!("{e}"))?;
        if !outcome.stale {
            if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
                let db_rows: Vec<crate::core::db::EtfDailyNavRow> = outcome
                    .value
                    .iter()
                    .map(|p| crate::core::db::EtfDailyNavRow {
                        fund_code: code.to_string(),
                        trade_date: p.date.clone(),
                        close: Some(p.close),
                        amount_yi: p.amount_yi,
                        unit_nav: None,
                        acc_nav: None,
                        is_dividend_day: None,
                        premium_pct: None,
                        source: outcome.active_source.clone(),
                        fetched_at: String::new(),
                    })
                    .collect();
                let _ = db.upsert_etf_daily_nav(code, &db_rows, &outcome.active_source);
                let _ = db.record_sync_success(
                    DatasetId::EtfDaily.as_str(),
                    code,
                    outcome.value.last().map(|p| p.date.as_str()),
                    &outcome.active_source,
                );
            }
        } else {
            record_stale_route(DatasetId::EtfDaily.as_str(), code, &outcome);
        }
        let stale = outcome.stale;
        let active_source = outcome.active_source.clone();
        Ok(Cached::from_route(outcome.value, stale, active_source))
    })
}

/// 统一获取 ETF 原始 `pingzhongdata/{code}.js`（保留供 `get_etf_metrics` 兼容调用，同时写 SQLite）。
pub fn etf_nav_raw(fund_code: &str, eval: chrono::NaiveDate) -> Result<Cached<String>> {
    let code = fund_code.trim().to_string();
    let nav_key = format!("nav_{code}");
    let nav_url = format!("https://fund.eastmoney.com/pingzhongdata/{code}.js");
    let res = cached_json_checked(
        &nav_key,
        |text: &String| {
            crate::core::etf_metrics::validate_nav_response(text, &code, eval)
                .map(|_| ())
                .map_err(|e| anyhow!("{e}"))
        },
        || {
            let text = http_text(
                &nav_url,
                Some("https://fund.eastmoney.com/"),
                "eastmoney_fund",
                crate::core::source_registry::DatasetId::EtfNav,
            )?;
            if let Ok(rows) = crate::core::etf_metrics::validate_nav_response(&text, &code, eval) {
                let div_set: std::collections::HashSet<chrono::NaiveDate> =
                    crate::core::etf_metrics::parse_dividend_dates(&text)
                        .into_iter()
                        .collect();
                if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
                    let db_rows: Vec<crate::core::db::EtfDailyNavRow> = rows
                        .iter()
                        .map(|(d, nav, is_div)| crate::core::db::EtfDailyNavRow {
                            fund_code: code.clone(),
                            trade_date: d.format("%Y-%m-%d").to_string(),
                            close: None,
                            amount_yi: None,
                            unit_nav: Some(*nav),
                            acc_nav: None,
                            is_dividend_day: Some(*is_div || div_set.contains(d)),
                            premium_pct: None,
                            source: "eastmoney_fund".to_string(),
                            fetched_at: String::new(),
                        })
                        .collect();
                    let _ = db.upsert_etf_daily_nav(&code, &db_rows, "eastmoney_fund");
                    let _ = db.record_sync_success(
                        crate::core::source_registry::DatasetId::EtfNav.as_str(),
                        &code,
                        db_rows.last().map(|r| r.trade_date.as_str()),
                        "eastmoney_fund",
                    );
                }
            }
            Ok(text)
        },
    );
    res
}

/// 解析后的 ETF 净值与分红日（路由：`eastmoney_fund` → `tiantian` `lsjz` → SQLite `etf_daily_nav`）。
pub fn etf_nav_rows(
    fund_code: &str,
    eval: chrono::NaiveDate,
) -> Result<(Vec<crate::core::etf_metrics::NavRow>, Vec<chrono::NaiveDate>, bool)> {
    let code = fund_code.trim();
    if let Ok(cached) = etf_nav_raw(code, eval) {
        if let Ok(rows) = crate::core::etf_metrics::parse_nav_response(&cached.value, code) {
            let divs = crate::core::etf_metrics::parse_dividend_dates(&cached.value);
            return Ok((rows, divs, cached.stale));
        }
    }
    // 主源失败时走 SourceRouter（tiantian 备源 + SQLite 兜底）
    use crate::core::source_registry::{DatasetId, SourceRouter};
    let router = SourceRouter::global();
    let outcome = router
        .route(
            DatasetId::EtfNav,
            code,
            Some(&["tiantian"]),
            |src| match src {
                "tiantian" => {
                    let url = format!(
                        "https://api.fund.eastmoney.com/f10/lsjz?fundCode={code}&pageIndex=1&pageSize=120"
                    );
                    let text = http_text(
                        &url,
                        Some("https://fundf10.eastmoney.com/"),
                        "tiantian",
                        DatasetId::EtfNav,
                    )
                    .map_err(|e| format!("{e:#}"))?;
                    let rows = parse_lsjz_nav_rows(&text).map_err(|e| format!("{e:#}"))?;
                    let divs = rows
                        .iter()
                        .filter(|(_, _, is_div)| *is_div)
                        .map(|(d, _, _)| *d)
                        .collect();
                    Ok((rows, divs))
                }
                _ => Err("主源已由 etf_nav_raw 尝试".to_string()),
            },
            || {
                let db = crate::core::db::ShisuiDb::open()?;
                let db_rows = db.query_etf_daily_nav(code)?;
                let mut rows = Vec::new();
                let mut divs = Vec::new();
                for r in db_rows {
                    let Ok(d) = chrono::NaiveDate::parse_from_str(&r.trade_date, "%Y-%m-%d") else {
                        continue;
                    };
                    let is_div = r.is_dividend_day.unwrap_or(false);
                    if is_div {
                        divs.push(d);
                    }
                    if let Some(nav) = r.unit_nav.filter(|n| n.is_finite() && *n >= crate::core::etf_metrics::MIN_NAV) {
                        rows.push((d, nav, is_div));
                    }
                }
                if rows.is_empty() {
                    return Ok(None);
                }
                let last = rows.last().map(|(d, _, _)| d.format("%Y-%m-%d").to_string()).unwrap_or_default();
                Ok(Some(((rows, divs), last)))
            },
        )
        .map_err(|e| anyhow!("{e}"))?;
    let (rows, divs) = outcome.value;
    Ok((rows, divs, outcome.stale))
}

/// 纯解析蛋卷单个指数估值快照：`(YYYY-MM-DD, pe, pb, dividend_yield_pct)`。
pub fn parse_danjuan_detail(
    text: &str,
) -> Result<crate::core::db::IndexValuationPoint> {
    let v: Value = serde_json::from_str(text)?;
    let d = v
        .get("data")
        .ok_or_else(|| anyhow!("danjuan detail 无 data 对象"))?;
    let ts_ms = d
        .get("ts")
        .and_then(|x| x.as_i64())
        .ok_or_else(|| anyhow!("danjuan detail 缺 ts"))?;
    let dt = chrono::DateTime::from_timestamp_millis(ts_ms)
        .ok_or_else(|| anyhow!("danjuan ts 非法：{ts_ms}"))?;
    let date = dt.with_timezone(&cst_offset()).format("%Y-%m-%d").to_string();
    let pos = |k: &str| d.get(k).and_then(|x| x.as_f64()).filter(|val| val.is_finite() && *val > 0.0);
    let pe = pos("pe");
    let pb = pos("pb");
    // 蛋卷 yeild 字段为小数（如 0.0138 表示 1.38%），统一转换为百分点。
    let dy_pct = d
        .get("yeild")
        .and_then(|x| x.as_f64())
        .filter(|val| val.is_finite() && *val >= 0.0)
        .map(|y| y * 100.0);
    Ok((date, pe, pb, dy_pct))
}

/// 纯解析蛋卷历史估值序列（`index_eva_pe_growths` / `index_eva_pb_growths`）。
pub fn parse_danjuan_history(
    text: &str,
    array_key: &str,
    value_key: &str,
) -> Result<Vec<(String, f64)>> {
    let v: Value = serde_json::from_str(text)?;
    let rows = v
        .pointer(&format!("/data/{array_key}"))
        .and_then(|x| x.as_array())
        .ok_or_else(|| anyhow!("danjuan 无 /data/{array_key}"))?;
    let mut by_date: BTreeMap<String, f64> = BTreeMap::new();
    for r in rows {
        let Some(ts_ms) = r.get("ts").and_then(|x| x.as_i64()) else { continue };
        let Some(dt) = chrono::DateTime::from_timestamp_millis(ts_ms) else { continue };
        let Some(val) = r.get(value_key).and_then(|x| x.as_f64()).filter(|x| x.is_finite() && *x > 0.0) else {
            continue;
        };
        let date = dt.with_timezone(&cst_offset()).format("%Y-%m-%d").to_string();
        by_date.insert(date, val);
    }
    if by_date.is_empty() {
        return Err(anyhow!("danjuan {array_key} 空序列"));
    }
    Ok(by_date.into_iter().collect())
}

fn danjuan_pe_series_uncached(code: &str) -> Result<Vec<(String, f64)>> {
    let dj = danjuan_symbol(code).ok_or_else(|| anyhow!("蛋卷不支持指数：{code}"))?;
    let hist_url = format!("https://danjuanfunds.com/djapi/index_eva/pe_history/{dj}?day=all");
    let hist_text = http_text(
        &hist_url,
        Some("https://danjuanfunds.com/"),
        "danjuan",
        crate::core::source_registry::DatasetId::IndexPe,
    )?;
    let mut by_date: BTreeMap<String, f64> = parse_danjuan_history(&hist_text, "index_eva_pe_growths", "pe")?
        .into_iter()
        .collect();
    let detail_url = format!("https://danjuanfunds.com/djapi/index_eva/detail/{dj}");
    if let Ok(detail_text) = http_text(
        &detail_url,
        Some("https://danjuanfunds.com/"),
        "danjuan",
        crate::core::source_registry::DatasetId::IndexPe,
    ) {
        if let Ok((date, Some(pe), _, _)) = parse_danjuan_detail(&detail_text) {
            by_date.insert(date, pe);
        }
    }
    Ok(by_date.into_iter().collect())
}

fn danjuan_pb_series_uncached(code: &str) -> Result<Vec<(String, f64)>> {
    let dj = danjuan_symbol(code).ok_or_else(|| anyhow!("蛋卷不支持指数：{code}"))?;
    let hist_url = format!("https://danjuanfunds.com/djapi/index_eva/pb_history/{dj}?day=all");
    let hist_text = http_text(
        &hist_url,
        Some("https://danjuanfunds.com/"),
        "danjuan",
        crate::core::source_registry::DatasetId::IndexPb,
    )?;
    let mut by_date: BTreeMap<String, f64> = parse_danjuan_history(&hist_text, "index_eva_pb_growths", "pb")?
        .into_iter()
        .collect();
    let detail_url = format!("https://danjuanfunds.com/djapi/index_eva/detail/{dj}");
    if let Ok(detail_text) = http_text(
        &detail_url,
        Some("https://danjuanfunds.com/"),
        "danjuan",
        crate::core::source_registry::DatasetId::IndexPb,
    ) {
        if let Ok((date, _, Some(pb), _)) = parse_danjuan_detail(&detail_text) {
            by_date.insert(date, pb);
        }
    }
    Ok(by_date.into_iter().collect())
}

fn danjuan_dividend_uncached(code: &str) -> Result<Vec<(String, f64)>> {
    let dj = danjuan_symbol(code).ok_or_else(|| anyhow!("蛋卷不支持指数：{code}"))?;
    let detail_url = format!("https://danjuanfunds.com/djapi/index_eva/detail/{dj}");
    let detail_text = http_text(
        &detail_url,
        Some("https://danjuanfunds.com/"),
        "danjuan",
        crate::core::source_registry::DatasetId::IndexDividend,
    )?;
    let (date, _, _, dy) = parse_danjuan_detail(&detail_text)?;
    let val = dy.ok_or_else(|| anyhow!("danjuan {code} 缺少股息率"))?;
    Ok(vec![(date, val)])
}

/// 统一获取指数 PE 序列（按指数代码路由：399006 走 danjuan；其余 csindex → danjuan；合并 SQLite 持久化历史并支持断网降级）。
pub fn index_pe_series_for(code: &str) -> Result<Cached<Vec<(String, f64)>>> {
    cached_json_route_with(&format!("pe_{code}"), false, || {
        use crate::core::source_registry::{DatasetId, SourceRouter};
        let router = SourceRouter::global();
        let preferred: &[&str] = if code == "399006" {
            &["danjuan", "cnindex"]
        } else {
            &["csindex", "danjuan"]
        };
        let mut merged: BTreeMap<String, f64> = BTreeMap::new();
        let mut pe_watermark_date: Option<String> = None;
        if let Ok(db_read) = crate::core::db::ShisuiDb::open() {
            if let Ok(Some(wm)) = db_read.get_watermark(DatasetId::IndexPe.as_str(), code) {
                pe_watermark_date = wm.last_trade_date;
            }
            if let Ok(existing) = db_read.query_index_valuation(code) {
                for r in existing {
                    if let Some(pe) = r.pe {
                        merged.insert(r.trade_date, pe);
                    }
                }
            }
        }
        let cs_start = if merged.len() >= 120 {
            incremental_start_yyyymmdd(pe_watermark_date.as_deref(), "20050101")
        } else {
            "20050101".to_string()
        };
        let outcome = router
            .route(
                DatasetId::IndexPe,
                code,
                Some(preferred),
                |src| match src {
                    "csindex" => csindex_pe_series_with_start(code, &cs_start).map_err(|e| format!("{e:#}")),
                    "danjuan" => danjuan_pe_series_uncached(code).map_err(|e| format!("{e:#}")),
                    other => Err(format!("{other} 暂不支持 {code} PE 序列")),
                },
                || {
                    let db = crate::core::db::ShisuiDb::open()?;
                    let rows = db.query_index_valuation(code)?;
                    let series: Vec<(String, f64)> = rows
                        .into_iter()
                        .filter_map(|r| r.pe.map(|pe| (r.trade_date, pe)))
                        .collect();
                    if series.is_empty() {
                        return Ok(None);
                    }
                    let last = series.last().map(|r| r.0.clone()).unwrap_or_default();
                    Ok(Some((series, last)))
                },
            )
            .map_err(|e| anyhow!("{e}"))?;

        for (raw_d, v) in &outcome.value {
            let d = normalize_date(raw_d);
            if d.len() == 10 {
                merged.insert(d, *v);
            }
        }
        if !outcome.stale {
            if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
                let db_rows: Vec<crate::core::db::IndexValuationPoint> = outcome
                    .value
                    .iter()
                    .filter_map(|(raw_d, pe)| {
                        let d = normalize_date(raw_d);
                        (d.len() == 10 && *pe > 0.0).then_some((d, Some(*pe), None, None))
                    })
                    .collect();
                let _ = db.upsert_index_valuation(code, &db_rows, &outcome.active_source);
                let _ = db.record_sync_success(
                    DatasetId::IndexPe.as_str(),
                    code,
                    merged.keys().next_back().map(String::as_str),
                    &outcome.active_source,
                );
            }
        } else {
            record_stale_route(DatasetId::IndexPe.as_str(), code, &outcome);
        }
        let stale = outcome.stale;
        let active_source = outcome.active_source.clone();
        Ok(Cached::from_route(
            merged.into_iter().collect(),
            stale,
            active_source,
        ))
    })
}

/// 统一获取指数 PB 序列（danjuan 历史+快照，写入/读取 SQLite `index_valuation` 增量库）。
pub fn index_pb_series_for(code: &str) -> Result<Cached<Vec<(String, f64)>>> {
    cached_json_route_with(&format!("pb_{code}"), false, || {
        use crate::core::source_registry::{DatasetId, SourceRouter};
        let router = SourceRouter::global();
        let outcome = router
            .route(
                DatasetId::IndexPb,
                code,
                Some(&["danjuan", "cnindex"]),
                |src| match src {
                    "danjuan" => danjuan_pb_series_uncached(code).map_err(|e| format!("{e:#}")),
                    other => Err(format!("{other} 暂不支持 {code} PB 序列")),
                },
                || {
                    let db = crate::core::db::ShisuiDb::open()?;
                    let rows = db.query_index_valuation(code)?;
                    let series: Vec<(String, f64)> = rows
                        .into_iter()
                        .filter_map(|r| r.pb.map(|pb| (r.trade_date, pb)))
                        .collect();
                    if series.is_empty() {
                        return Ok(None);
                    }
                    let last = series.last().map(|r| r.0.clone()).unwrap_or_default();
                    Ok(Some((series, last)))
                },
            )
            .map_err(|e| anyhow!("{e}"))?;

        let mut merged: BTreeMap<String, f64> = BTreeMap::new();
        if let Ok(db_read) = crate::core::db::ShisuiDb::open() {
            if let Ok(existing) = db_read.query_index_valuation(code) {
                for r in existing {
                    if let Some(pb) = r.pb {
                        merged.insert(r.trade_date, pb);
                    }
                }
            }
        }
        for (raw_d, v) in &outcome.value {
            let d = normalize_date(raw_d);
            if d.len() == 10 {
                merged.insert(d, *v);
            }
        }
        if !outcome.stale {
            if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
                let db_rows: Vec<crate::core::db::IndexValuationPoint> = outcome
                    .value
                    .iter()
                    .filter_map(|(raw_d, pb)| {
                        let d = normalize_date(raw_d);
                        (d.len() == 10 && *pb > 0.0).then_some((d, None, Some(*pb), None))
                    })
                    .collect();
                let _ = db.upsert_index_valuation(code, &db_rows, &outcome.active_source);
                let _ = db.record_sync_success(
                    DatasetId::IndexPb.as_str(),
                    code,
                    merged.keys().next_back().map(String::as_str),
                    &outcome.active_source,
                );
            }
        } else {
            record_stale_route(DatasetId::IndexPb.as_str(), code, &outcome);
        }
        let stale = outcome.stale;
        let active_source = outcome.active_source.clone();
        Ok(Cached::from_route(
            merged.into_iter().collect(),
            stale,
            active_source,
        ))
    })
}

/// 统一获取指数股息率序列（csindex indicator.xls / danjuan 备源 + SQLite 持久化与降级）。
pub fn index_dividend_series_for(code: &str) -> Result<Cached<Vec<(String, f64)>>> {
    cached_json_route_with(&format!("div_series_{code}"), false, || {
        use crate::core::source_registry::{DatasetId, SourceRouter};
        let router = SourceRouter::global();
        let preferred: &[&str] = if code == "399006" {
            &["danjuan"]
        } else {
            &["csindex", "danjuan"]
        };
        let outcome = router
            .route(
                DatasetId::IndexDividend,
                code,
                Some(preferred),
                |src| match src {
                    "csindex" => csindex_indicator_uncached(code)
                        .map(|rows| {
                            rows.into_iter()
                                .filter(|(_, _, dy)| dy.is_finite() && *dy >= 0.0)
                                .map(|(d, _, dy)| (normalize_date(&d), dy))
                                .filter(|(d, _)| d.len() == 10)
                                .collect()
                        })
                        .map_err(|e| format!("{e:#}")),
                    "danjuan" => danjuan_dividend_uncached(code).map_err(|e| format!("{e:#}")),
                    other => Err(format!("{other} 暂不支持 {code} 股息率")),
                },
                || {
                    let db = crate::core::db::ShisuiDb::open()?;
                    let rows = db.query_index_valuation(code)?;
                    let series: Vec<(String, f64)> = rows
                        .into_iter()
                        .filter_map(|r| r.dividend_yield.map(|dy| (r.trade_date, dy)))
                        .collect();
                    if series.is_empty() {
                        return Ok(None);
                    }
                    let last = series.last().map(|r| r.0.clone()).unwrap_or_default();
                    Ok(Some((series, last)))
                },
            )
            .map_err(|e| anyhow!("{e}"))?;

        let mut merged: BTreeMap<String, f64> = BTreeMap::new();
        if let Ok(db_read) = crate::core::db::ShisuiDb::open() {
            if let Ok(existing) = db_read.query_index_valuation(code) {
                for r in existing {
                    if let Some(dy) = r.dividend_yield {
                        merged.insert(r.trade_date, dy);
                    }
                }
            }
        }
        for (raw_d, v) in &outcome.value {
            let d = normalize_date(raw_d);
            if d.len() == 10 {
                merged.insert(d, *v);
            }
        }
        if !outcome.stale {
            if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
                let db_rows: Vec<crate::core::db::IndexValuationPoint> = outcome
                    .value
                    .iter()
                    .filter_map(|(raw_d, dy)| {
                        let d = normalize_date(raw_d);
                        (d.len() == 10 && *dy >= 0.0).then_some((d, None, None, Some(*dy)))
                    })
                    .collect();
                let _ = db.upsert_index_valuation(code, &db_rows, &outcome.active_source);
                let _ = db.record_sync_success(
                    DatasetId::IndexDividend.as_str(),
                    code,
                    merged.keys().next_back().map(String::as_str),
                    &outcome.active_source,
                );
            }
        } else {
            record_stale_route(DatasetId::IndexDividend.as_str(), code, &outcome);
        }
        let stale = outcome.stale;
        let active_source = outcome.active_source.clone();
        Ok(Cached::from_route(
            merged.into_iter().collect(),
            stale,
            active_source,
        ))
    })
}

/// 纯解析 Eastmoney push2his 日 K 序列为升序 `(YYYY-MM-DD, close)`（HSAHP 5 年历史使用）。
pub fn parse_eastmoney_kline_series(body: &str) -> Result<Vec<(String, f64)>> {
    let v: Value = serde_json::from_str(body)?;
    let klines = v
        .pointer("/data/klines")
        .and_then(|x| x.as_array())
        .ok_or_else(|| anyhow!("EASTMONEY_KLINE_EMPTY"))?;
    let mut by_date: BTreeMap<String, f64> = BTreeMap::new();
    for row in klines {
        let Some(line) = row.as_str() else { continue };
        let parts: Vec<&str> = line.split(',').collect();
        if parts.len() < 3 {
            continue;
        }
        let date = normalize_date(parts[0]);
        if date.len() != 10 {
            continue;
        }
        if let Ok(close) = parts[2].trim().parse::<f64>() {
            if close.is_finite() && close > 0.0 {
                by_date.insert(date, close);
            }
        }
    }
    if by_date.is_empty() {
        return Err(anyhow!("AH_PREMIUM_PARSE_FAILED"));
    }
    Ok(by_date.into_iter().collect())
}

pub fn ah_premium_from_series(series: &[(String, f64)]) -> Result<AhPremiumInfo> {
    let (as_of, value) = series
        .last()
        .cloned()
        .ok_or_else(|| anyhow!("AH_PREMIUM_PARSE_FAILED"))?;
    let vals: Vec<f64> = series.iter().map(|(_, v)| *v).collect();
    let ah_premium_pct = if vals.len() >= 250 {
        let less_or_eq = vals.iter().filter(|&&v| v <= value).count();
        Some((less_or_eq as f64) / (vals.len() as f64))
    } else {
        None
    };
    Ok(AhPremiumInfo {
        value,
        as_of,
        source: "东方财富 HSAHP".into(),
        ah_premium_pct,
        sample_days: vals.len(),
    })
}

fn ah_premium_info_uncached() -> Result<Cached<AhPremiumInfo>> {
    let url = "https://push2his.eastmoney.com/api/qt/stock/kline/get?secid=100.HSAHP&fields1=f1,f2,f3,f4,f5,f6&fields2=f51,f52,f53,f54,f55,f56&klt=101&fqt=0&end=20500101&lmt=1250";
    use crate::core::source_registry::{DatasetId, SourceRouter};
    let router = SourceRouter::global();
    let outcome = router
        .route(
            DatasetId::AhPremium,
            "HSAHP",
            None,
            |_| {
                let text = http_text(
                    url,
                    Some("https://quote.eastmoney.com/"),
                    "eastmoney",
                    DatasetId::AhPremium,
                )
                .map_err(|e| format!("{e:#}"))?;
                parse_eastmoney_kline_series(&text).map_err(|e| format!("{e:#}"))
            },
            || {
                let db = crate::core::db::ShisuiDb::open()?;
                let rows = db.query_macro_series("ah_premium", None)?;
                let series: Vec<(String, f64)> = rows
                    .into_iter()
                    .filter_map(|r| r.value.map(|v| (r.trade_date, v)))
                    .collect();
                if series.is_empty() {
                    return Ok(None);
                }
                let last = series.last().map(|r| r.0.clone()).unwrap_or_default();
                Ok(Some((series, last)))
            },
        )
        .map_err(|e| anyhow!("{e}"))?;

    let mut merged: BTreeMap<String, f64> = BTreeMap::new();
    if let Ok(db_read) = crate::core::db::ShisuiDb::open() {
        if let Ok(existing) = db_read.query_macro_series("ah_premium", None) {
            for r in existing {
                if let Some(v) = r.value {
                    merged.insert(r.trade_date, v);
                }
            }
        }
    }
    for (d, v) in &outcome.value {
        merged.insert(d.clone(), *v);
    }
    let full_series: Vec<(String, f64)> = merged.into_iter().collect();
    if !outcome.stale {
        if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
            let db_rows: Vec<crate::core::db::MacroPointInput<'_>> = outcome
                .value
                .iter()
                .map(|(d, v)| (d.as_str(), Some(*v), Some(d.as_str()), None))
                .collect();
            let _ = db.upsert_macro_series("ah_premium", &db_rows, &outcome.active_source);
            let _ = db.record_sync_success(
                DatasetId::AhPremium.as_str(),
                "HSAHP",
                full_series.last().map(|r| r.0.as_str()),
                &outcome.active_source,
            );
        }
    } else {
        record_stale_route(DatasetId::AhPremium.as_str(), "HSAHP", &outcome);
    }
    let mut info = ah_premium_from_series(&full_series)?;
    if outcome.stale {
        info.source = "本地 SQLite（HSAHP）".into();
    }
    let stale = outcome.stale;
    let active_source = outcome.active_source.clone();
    Ok(Cached::from_route(info, stale, active_source))
}

/// 沪深300 核心资产 PE 与成长/中盘风格指数 PE 的估值剪刀差（纯计算，缺失不补 0）。
pub fn compute_valuation_scissors(
    core_code: &str,
    core_pe: f64,
    style_code: &str,
    style_pe: f64,
    as_of: &str,
) -> Option<ValuationScissorsInfo> {
    if !core_pe.is_finite() || core_pe <= 0.0 || !style_pe.is_finite() || style_pe <= 0.0 {
        return None;
    }
    Some(ValuationScissorsInfo {
        core_code: core_code.to_string(),
        style_code: style_code.to_string(),
        core_pe,
        style_pe,
        spread: style_pe - core_pe,
        ratio: style_pe / core_pe,
        as_of: as_of.to_string(),
    })
}

/// 价格直方图：把序列按 min..max 分成 bins 档，返回各档计数与区间。
pub fn histogram(values: &[f64], bins: usize) -> (Vec<u32>, f64, f64) {
    if values.is_empty() {
        return (vec![0; bins], 0.0, 0.0);
    }
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    for &v in values {
        min = min.min(v);
        max = max.max(v);
    }
    let span = (max - min).max(1e-9);
    let mut hist = vec![0u32; bins];
    for &v in values {
        let idx = (((v - min) / span) * bins as f64).floor() as usize;
        hist[idx.min(bins - 1)] += 1;
    }
    (hist, min, max)
}

pub fn percentile_last(series: &[f64]) -> f64 {
    let Some(&last) = series.last() else { return 0.0 };
    if !last.is_finite() {
        return 0.0;
    }
    valuation::percentile_rank(series, last)
}

/// 只在整个窗口都有样本时计算末值分位；短历史返回 None，不拿短序列冒充长窗口。
pub(crate) fn percentile_last_window(series: &[f64], window: usize) -> Option<f64> {
    if window == 0 || series.len() < window {
        return None;
    }
    Some(percentile_last(&series[series.len() - window..]))
}

fn sma_last(series: &[f64], n: usize) -> Option<f64> {
    if series.len() < n {
        return None;
    }
    let sum: f64 = series[series.len() - n..].iter().sum();
    Some(sum / n as f64)
}

fn annual_vol(series: &[f64], window: usize) -> f64 {
    if series.len() < 3 {
        return 0.0;
    }
    let tail_start = series.len().saturating_sub(window + 1);
    let tail = &series[tail_start..];
    let rets: Vec<f64> = tail.windows(2).map(|w| w[1] / w[0] - 1.0).collect();
    if rets.len() < 2 {
        return 0.0;
    }
    let mean = rets.iter().sum::<f64>() / rets.len() as f64;
    let var = rets.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (rets.len() as f64 - 1.0);
    var.sqrt() * 242.0_f64.sqrt()
}

pub fn compute_market_temperature(
    adv_ratio: f64,
    vol_pct: f64,
    last_price: f64,
    ma60: Option<f64>,
) -> f64 {
    let adv_score = adv_ratio.clamp(0.0, 1.0) * 100.0;
    let vol_score = vol_pct.clamp(0.0, 1.0) * 100.0;
    let ma60_score = match ma60 {
        Some(m) if m.is_finite() && m > 0.0 && last_price.is_finite() => {
            50.0 + 50.0 * ((last_price / m - 1.0) / 0.15).clamp(-1.0, 1.0)
        }
        _ => 50.0,
    };
    let raw = (0.4 * adv_score + 0.3 * vol_score + 0.3 * ma60_score).clamp(0.0, 100.0);
    (raw * 10.0).round() / 10.0
}

pub fn temp_band(t: f64) -> &'static str {
    if t > 70.0 {
        "过热"
    } else if t < 30.0 {
        "冷却"
    } else {
        "中性"
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RiskProfile {
    pub day_drop_limit: f64,
    pub ann_vol_limit: f64,
}

impl RiskProfile {
    pub fn for_index(code: &str) -> Self {
        match code.trim() {
            "399006" | "399673" | "000688" => Self {
                day_drop_limit: -0.045,
                ann_vol_limit: 0.42,
            },
            "H30269" | "000922" => Self {
                day_drop_limit: -0.025,
                ann_vol_limit: 0.22,
            },
            _ => Self {
                day_drop_limit: -0.03,
                ann_vol_limit: 0.30,
            },
        }
    }
}

pub fn build_risks_with_profile(close: &[f64], profile: RiskProfile) -> Vec<RiskItem> {
    let mut items = Vec::new();
    if close.len() < 70 {
        return items;
    }
    let day_ret = close[close.len() - 1] / close[close.len() - 2] - 1.0;
    if day_ret <= profile.day_drop_limit {
        items.push(RiskItem {
            level: "警示",
            text: format!("指数单日大跌 {:.1}%，短期波动显著放大（仅作事实风险提示）", day_ret * 100.0),
        });
    }
    if let Some(ma20) = sma_last(close, 20) {
        let below = *close.last().unwrap_or(&0.0) < ma20;
        let streak = close[close.len() - 6..]
            .windows(2)
            .all(|w| w[1] < w[0]);
        if below && streak {
            items.push(RiskItem {
                level: "警示",
                text: "指数处于 MA20 下方且连续 5 日下跌，短线情绪偏弱".into(),
            });
        }
    }
    let vol = annual_vol(close, 20);
    if vol > profile.ann_vol_limit {
        items.push(RiskItem {
            level: "关注",
            text: format!("近 20 日年化波动率 {:.0}%，波动显著放大", vol * 100.0),
        });
    }
    items
}

fn build_risks(close: &[f64]) -> Vec<RiskItem> {
    build_risks_with_profile(close, RiskProfile::for_index("000300"))
}

// ---------- 汇总抓取 ----------
const VALUATION_SYMBOLS: &[(&str, &str)] = &[
    ("sh000300", "沪深300"),
    ("sh000905", "中证500"),
    ("sz399673", "创业板50"),
];

/// 两市成交额（亿元）：只统计“上证指数”和“深证成指”两个快照。
///
/// 快照里还有沪深300、上证50、中证500、创业板50，用 `contains("上证")` 之类的宽匹配
/// 会把上证50 重复计入。这里按名称精确匹配；两个名称都缺失时返回 0，不影响行情页其余数据。
fn turnover_yi(quotes: &[SinaQuote]) -> f64 {
    quotes
        .iter()
        .filter(|q| {
            let name = q.name.trim();
            name == "上证指数" || name == "深证成指"
        })
        .filter_map(|q| q.amount_wan)
        .map(|amount_wan| amount_wan / 10_000.0) // 万元 → 亿元
        .sum()
}

/// 规范化日期后的收盘序列；重复日期以输入中最后一条为准（确定性规则）。
fn spread_closes(points: &[IndexPoint]) -> BTreeMap<String, f64> {
    let mut closes = BTreeMap::new();
    for p in points {
        let date = normalize_date(&p.date);
        if date.is_empty() || !p.close.is_finite() || p.close <= 0.0 {
            continue;
        }
        closes.insert(date, p.close);
    }
    closes
}

/// 20 日结构分化：两侧先取规范化日期的交集，以最新共同日为终点；
/// 至少 21 个共同交易日才计算，不把两侧各自窗口拼接，也不使用未来日期。
fn aligned_spread20(a: &[IndexPoint], b: &[IndexPoint]) -> Option<f64> {
    let a = spread_closes(a);
    let b = spread_closes(b);
    let common: Vec<(&String, f64, f64)> = a
        .iter()
        .filter_map(|(date, a_close)| b.get(date).map(|b_close| (date, *a_close, *b_close)))
        .collect();
    if common.len() < 21 {
        return None;
    }
    let window = &common[common.len() - 21..];
    let (_, a_start, b_start) = window.first()?;
    let (_, a_end, b_end) = window.last()?;
    let a_ret = a_end / a_start - 1.0;
    let b_ret = b_end / b_start - 1.0;
    if a_ret.is_finite() && b_ret.is_finite() {
        Some(a_ret - b_ret)
    } else {
        None
    }
}

/// 记录一次 Cached 结果的回退信息；stale 结果的缓存日期会汇入 dates。
fn note_stale<T>(cached: &Cached<T>, dates: &mut Vec<String>) {
    if cached.stale {
        if let Some(d) = &cached.cache_date {
            if !dates.iter().any(|x| x == d) {
                dates.push(d.clone());
            }
        }
    }
}



struct QuoteFlight {
    done: std::sync::Mutex<bool>,
    cv: std::sync::Condvar,
    slot: std::sync::Mutex<Option<Result<Vec<IndexPoint>, String>>>,
}

static QUOTE_FLIGHTS: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<String, std::sync::Arc<QuoteFlight>>>,
> = std::sync::OnceLock::new();

/// 同一代码/同一缓存键的并发未命中合并：首个调用抓取，等待者复用同一结果。
fn quote_points_with<F>(key: &str, fetch: F) -> Result<Vec<IndexPoint>, String>
where
    F: FnOnce() -> Result<Vec<IndexPoint>, String>,
{
    let flights = QUOTE_FLIGHTS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    // 查找与登记必须在同一次加锁内完成；否则两个冷缓存调用会同时成为抓取方。
    let (flight, owner) = {
        let mut map = flights.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = map.get(key).cloned() {
            (existing, false)
        } else {
            let created = std::sync::Arc::new(QuoteFlight {
                done: std::sync::Mutex::new(false),
                cv: std::sync::Condvar::new(),
                slot: std::sync::Mutex::new(None),
            });
            map.insert(key.to_string(), created.clone());
            (created, true)
        }
    };
    if !owner {
        let mut done = flight.done.lock().unwrap_or_else(|e| e.into_inner());
        while !*done {
            done = flight.cv.wait(done).unwrap_or_else(|e| e.into_inner());
        }
        return flight
            .slot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| Err("报价并发等待者没有结果".into()));
    }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(fetch))
        .unwrap_or_else(|_| Err("报价抓取线程异常退出".into()));
    {
        let mut slot = flight.slot.lock().unwrap_or_else(|e| e.into_inner());
        *slot = Some(result.clone());
    }
    {
        let mut done = flight.done.lock().unwrap_or_else(|e| e.into_inner());
        *done = true;
        flight.cv.notify_all();
    }
    // 发布后再退出票据；只删除自己登记的记录，避免过期抓取方清掉新请求。
    {
        let mut map = flights.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(current) = map.get(key) {
            if std::sync::Arc::ptr_eq(current, &flight) {
                map.remove(key);
            }
        }
    }
    result
}
/// B3.2：桌面与日报共享的权威报价（1 根日线，同一缓存键/同一日期/同一价格）。
#[derive(Clone, Debug, Serialize, serde::Deserialize)]
pub struct QuotePoint {
    pub code: String,
    pub price: Option<f64>,
    pub date: String,
    pub source: String,
    pub error: Option<String>,
}

pub fn holding_quotes(codes: &[String], force: bool) -> Vec<QuotePoint> {
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for code in codes {
        let code = code.trim();
        if code.is_empty() || !seen.insert(code.to_string()) {
            continue;
        }
        let Some(symbol) = crate::core::store::sina_symbol(code) else {
            out.push(QuotePoint {
                code: code.to_string(),
                price: None,
                date: String::new(),
                source: "新浪K线".into(),
                error: Some("代码格式无效（需 6 位数字）".into()),
            });
            continue;
        };
        let key = format!("{symbol}|1|{force}");
        match quote_points_with(&key, || {
            sina_kline_with(&symbol, 1, force)
                .map(|c| c.value)
                .map_err(|e| format!("{e:#}"))
        }) {
            Ok(points) => {
                let last = points.last();
                let price = last.map(|p| p.close).filter(|p| p.is_finite() && *p > 0.0);
                out.push(QuotePoint {
                    code: code.to_string(),
                    price,
                    date: last.map(|p| normalize_date(&p.date)).unwrap_or_default(),
                    source: "新浪K线（1 日）".into(),
                    error: if price.is_none() { Some("报价无有效收盘价".into()) } else { None },
                });
            }
            Err(e) => out.push(QuotePoint {
                code: code.to_string(),
                price: None,
                date: String::new(),
                source: "新浪K线（1 日）".into(),
                error: Some(e),
            }),
        }
    }
    out
}
/// B2：构造逐数据源状态（数据日期、缓存日期、是否回退、来源）。
fn source_status<T>(
    key: &str,
    label: &str,
    data_date: String,
    cached: &Cached<T>,
    source: &str,
) -> SourceStatus {
    let no_date = data_date.is_empty();
    let is_pack = cached.origin == DataOrigin::Pack;
    let is_sqlite = cached.origin == DataOrigin::Sqlite;
    SourceStatus {
        key: key.to_string(),
        label: label.to_string(),
        data_date,
        cache_date: cached.cache_date.as_ref().map(|d| format_cache_date(d)),
        stale: cached.stale || is_pack || is_sqlite,
        source: if is_pack {
            "本地 Pack".to_string()
        } else if is_sqlite {
            match cached.active_source.as_deref() {
                Some("sqlite_local") | None => "本地 SQLite".to_string(),
                Some(other) => format!("本地 SQLite（{other}）"),
            }
        } else {
            source.to_string()
        },
        reason: if is_pack {
            "PACK_FALLBACK".into()
        } else if is_sqlite {
            "SQLITE_FALLBACK".into()
        } else if cached.stale {
            "CACHE_FALLBACK".into()
        } else if no_date {
            "NO_VALID_DATE".into()
        } else {
            "OK".into()
        },
        status: if cached.stale || is_pack || is_sqlite {
            "stale"
        } else if no_date {
            "missing"
        } else {
            "available"
        }
        .into(),
        origin: cached.origin.as_str().into(),
    }
}

fn kline_provider_label(points: &[IndexPoint]) -> &'static str {
    match points.last().and_then(|p| p.provider.as_deref()) {
        Some("csindex") => "中证/CSIndex",
        Some("sina") => "新浪K线",
        Some("tencent") => "腾讯K线",
        Some("sqlite_local") => "本地 SQLite（降级）",
        _ => "缓存（来源未记录）",
    }
}

/// K 线来源状态：来源标签来自数据点记录的真实 provider；
/// 回退原因写入 reason，stale 缓存仍标 CACHE_FALLBACK 并保留缓存日期。
fn kline_source_status(
    key: &str,
    label: &str,
    points: &[IndexPoint],
    cached: &Cached<Vec<IndexPoint>>,
) -> SourceStatus {
    let data_date = points
        .last()
        .map(|p| normalize_date(&p.date))
        .unwrap_or_default();
    let provider = points.last().and_then(|p| p.provider.as_deref());
    let fallback = points.last().and_then(|p| p.fallback_reason.clone());
    let incomplete = fallback
        .as_deref()
        .filter(|f| f.starts_with("KLINE_INCOMPLETE:"))
        .map(str::to_string);
    let no_date = data_date.is_empty();
    let is_pack = cached.origin == DataOrigin::Pack;
    let is_sqlite = cached.origin == DataOrigin::Sqlite;
    let source = if is_pack {
        "本地 Pack"
    } else {
        kline_provider_label(points)
    };
    let reason = if is_pack {
        "PACK_FALLBACK".to_string()
    } else if let Some(reason) = incomplete.clone() {
        reason
    } else if is_sqlite {
        "SQLITE_FALLBACK".to_string()
    } else if cached.stale {
        match &fallback {
            Some(f) => format!("CACHE_FALLBACK：{f}"),
            None => "CACHE_FALLBACK".to_string(),
        }
    } else if no_date {
        "NO_VALID_DATE".to_string()
    } else if provider.is_none() {
        "PROVIDER_UNKNOWN".to_string()
    } else if let Some(f) = fallback {
        f
    } else {
        "OK".to_string()
    };
    let incomplete_flag = incomplete.is_some();
    SourceStatus {
        key: key.to_string(),
        label: label.to_string(),
        data_date,
        cache_date: cached.cache_date.as_ref().map(|d| format_cache_date(d)),
        stale: cached.stale || is_pack || is_sqlite || incomplete_flag,
        source: source.to_string(),
        reason,
        status: if cached.stale || is_pack || is_sqlite || incomplete_flag {
            "stale"
        } else if no_date {
            "missing"
        } else {
            "available"
        }
        .into(),
        origin: cached.origin.as_str().into(),
    }
}

fn failed_source(key: &str, label: &str, source: &str, reason: &str) -> SourceStatus {
    SourceStatus {
        key: key.to_string(),
        label: label.to_string(),
        data_date: String::new(),
        cache_date: None,
        stale: false,
        source: source.to_string(),
        reason: reason.to_string(),
        status: "missing".into(),
        origin: DataOrigin::Online.as_str().into(),
    }
}

fn format_cache_date(yyyymmdd: &str) -> String {
    if yyyymmdd.len() == 8 && yyyymmdd.bytes().all(|b| b.is_ascii_digit()) {
        format!("{}-{}-{}", &yyyymmdd[0..4], &yyyymmdd[4..6], &yyyymmdd[6..8])
    } else {
        yyyymmdd.to_string()
    }
}

/// 涨跌家数日期与核心行情日的证据语义：
/// 早于核心日 = stale；晚于核心日/缺日期/核心日缺失 = missing；一致 = 可用。
fn breadth_evidence_status(breadth_date: &str, core_date: &str) -> (bool, bool, &'static str) {
    if breadth_date.is_empty() {
        return (true, false, "BREADTH_DATE_MISSING");
    }
    if core_date.is_empty() {
        return (true, false, "BREADTH_CORE_DATE_MISSING");
    }
    if breadth_date < core_date {
        return (false, true, "BREADTH_STALE");
    }
    if breadth_date > core_date {
        return (true, false, "BREADTH_DATE_MISMATCH");
    }
    (false, false, "")
}

/// force=true 时绕过当日缓存重新抓取（强制刷新 / 报告生成）。
/// B2：不再预删当日缓存——今日旧快照保留到新内容原子覆盖成功为止；
/// 抓取失败时当日好数据仍是回退候选（标记 stale 如实呈现），显式
/// 「清空行情缓存」才是删除入口。历史日期缓存始终保留。
fn pack_number(row: &crate::core::pack::PackRow, key: &str) -> Option<f64> {
    row.data.get(key).and_then(|v| {
        v.as_f64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
    })
}

fn pack_file_rows<'a>(
    pack: &'a crate::core::pack::LoadedPack,
    dataset: &str,
    symbol: Option<&str>,
) -> Option<&'a Vec<crate::core::pack::PackRow>> {
    let meta = pack
        .manifest
        .files
        .iter()
        .find(|f| f.dataset == dataset && symbol.map(|s| f.symbol == s).unwrap_or(true))?;
    pack.files.get(&meta.path)
}

fn pack_kline_cached(
    pack: &crate::core::pack::LoadedPack,
    symbol: &str,
) -> Option<Cached<Vec<IndexPoint>>> {
    let rows = pack_file_rows(pack, "IndexDaily", Some(symbol))?;
    let mut points = Vec::new();
    for row in rows {
        let close = pack_number(row, "close").filter(|v| v.is_finite() && *v > 0.0)?;
        let volume = pack_number(row, "volume").filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0);
        points.push(IndexPoint {
            date: row.date.clone(),
            close,
            volume,
            ..Default::default()
        });
    }
    if points.is_empty() {
        return None;
    }
    Some(Cached {
        value: points,
        stale: true,
        cache_date: None,
        origin: DataOrigin::Pack,
        active_source: None,
    })
}

fn pack_etf_cached(
    pack: &crate::core::pack::LoadedPack,
    symbol: &str,
) -> Option<Cached<Vec<IndexPoint>>> {
    let rows = pack_file_rows(pack, "EtfDaily", Some(symbol))?;
    let mut points = Vec::new();
    for row in rows {
        let close = pack_number(row, "close").filter(|v| v.is_finite() && *v > 0.0)?;
        let volume = pack_number(row, "volume").filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0);
        points.push(IndexPoint {
            date: row.date.clone(),
            close,
            volume,
            ..Default::default()
        });
    }
    if points.is_empty() {
        None
    } else {
        Some(Cached {
            value: points,
            stale: true,
            cache_date: None,
            origin: DataOrigin::Pack,
            active_source: None,
        })
    }
}

fn pack_breadth(pack: &crate::core::pack::LoadedPack) -> Option<Breadth> {
    let rows = pack_file_rows(pack, "Breadth", None)?;
    let row = rows.last()?;
    let adv = pack_number(row, "adv").filter(|v| *v >= 0.0)? as u32;
    let dec = pack_number(row, "dec").filter(|v| *v >= 0.0)? as u32;
    let flat = pack_number(row, "flat").filter(|v| *v >= 0.0)? as u32;
    let breadth = Breadth {
        adv,
        dec,
        flat,
        date: row.date.clone(),
    };
    breadth_counts_ok(&breadth).then_some(breadth)
}

fn pack_bond(pack: &crate::core::pack::LoadedPack) -> Option<Cached<Vec<(String, f64)>>> {
    let meta = pack
        .manifest
        .files
        .iter()
        .find(|f| f.dataset == "Bond10")?;
    // P1-06：构建时未执行同日冲突检测的 Pack（旧包）会把冲突折叠成单值，
    // 读出来也看不出冲突，因此整段不得当作有效国债序列。
    if meta.conflict_checked != Some(true) {
        return None;
    }
    let rows = pack.files.get(&meta.path)?;
    let mut by_date: BTreeMap<String, f64> = BTreeMap::new();
    for row in rows {
        let value = pack_number(row, "yield").or_else(|| pack_number(row, "value"))?;
        if !value.is_finite() {
            continue;
        }
        match by_date.get(&row.date) {
            Some(previous) if (*previous - value).abs() < 1e-9 => {}
            // Pack 中若仍残留同日不同值（旧包/外部导入），整段不可用，不能后行覆盖前行。
            Some(_) => return None,
            None => {
                by_date.insert(row.date.clone(), value);
            }
        }
    }
    if by_date.is_empty() {
        None
    } else {
        Some(Cached {
            value: by_date.into_iter().collect(),
            stale: true,
            cache_date: None,
            origin: DataOrigin::Pack,
            active_source: None,
        })
    }
}

#[cfg(test)]
pub(crate) fn pack_bond_for_test(
    pack: &crate::core::pack::LoadedPack,
) -> Option<Cached<Vec<(String, f64)>>> {
    pack_bond(pack)
}

fn pack_margin(pack: &crate::core::pack::LoadedPack) -> Option<Cached<MarginInfo>> {
    let rows = pack_file_rows(pack, "Margin", None)?;
    let row = rows.last()?;
    let mut info: MarginInfo =
        serde_json::from_value(Value::Object(row.data.clone())).ok()?;
    if info.as_of.is_empty() {
        info.as_of = row.date.clone();
    }
    Some(Cached {
        value: info,
        stale: true,
        cache_date: None,
        origin: DataOrigin::Pack,
        active_source: None,
    })
}

fn required_data_error(
    online: &anyhow::Error,
    pack_attempt: &std::result::Result<crate::core::pack::LoadedPack, String>,
) -> anyhow::Error {
    let online_text = format!("{online:#}");
    match pack_attempt {
        Ok(_) => anyhow!(
            "REQUIRED_DATA_UNAVAILABLE：沪深300核心日线在线失败（{online_text}）；本地 Pack 不含沪深300核心日线"
        ),
        Err(e) if e.starts_with("PACK_CURRENT_MISSING") => anyhow!(
            "REQUIRED_DATA_UNAVAILABLE：沪深300核心日线在线失败（{online_text}）；PACK_NOT_INITIALIZED：本地 Pack 未初始化（{e}）"
        ),
        Err(e) => anyhow!(
            "REQUIRED_DATA_UNAVAILABLE：沪深300核心日线在线失败（{online_text}）；PACK_INVALID：本地 Pack 校验失败（{e}）"
        ),
    }
}

fn data_mode_from(sources: &[SourceStatus]) -> String {
    let mut online = false;
    let mut local = false;
    for source in sources.iter().filter(|s| s.status != "missing") {
        match source.origin.as_str() {
            "online" => online = true,
            "cache" | "pack" | "sqlite" => local = true,
            _ => {}
        }
    }
    match (online, local) {
        (true, false) => "online",
        (true, true) => "mixed",
        (false, true) => "offline",
        (false, false) => "unavailable",
    }
    .to_string()
}

/// P1.6 降级输入分类：
/// - 必需：沪深300日线（close + core date）；缺失时先尝试 Pack，否则快照失败。
/// - 可选：报价、上证量能、breadth、bond10、margin、ETF、PE/股息、估值、spread20；
///   失败只标 missing/stale/reason，不升级为整个快照硬失败。
struct OnlineMarketData {
    hs300_result: Result<Cached<Vec<IndexPoint>>>,
    quotes_result: Result<Cached<Vec<SinaQuote>>>,
    breadth_result: BreadthOutcome,
    sh_index_result: Result<Cached<Vec<IndexPoint>>>,
    valuation_fetches: Vec<Result<Cached<Vec<IndexPoint>>>>,
    pe_results: Vec<PeFetchResult>,
    bond_result: Result<Cached<Vec<(String, f64)>>>,
    margin_result: Result<Cached<MarginInfo>>,
    ah_premium_result: Result<Cached<AhPremiumInfo>>,
    dividend_result: Result<Cached<Vec<(String, f64, f64)>>>,
    etf_result: Result<Cached<Vec<IndexPoint>>>,
    spread_a_result: Result<Cached<Vec<IndexPoint>>>,
    spread_b_result: Result<Cached<Vec<IndexPoint>>>,
}

fn panic_payload_message(err: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = err.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = err.downcast_ref::<String>() {
        s.clone()
    } else {
        "未知 panic".to_string()
    }
}

fn join_fetch_result<T>(
    handle: std::thread::ScopedJoinHandle<'_, Result<T>>,
    label: &str,
) -> Result<T> {
    match handle.join() {
        Ok(res) => res,
        Err(payload) => Err(anyhow!(
            "{label} 抓取线程异常：{}",
            panic_payload_message(payload)
        )),
    }
}

fn join_breadth_result(
    handle: std::thread::ScopedJoinHandle<'_, BreadthOutcome>,
) -> BreadthOutcome {
    match handle.join() {
        Ok(outcome) => outcome,
        Err(payload) => BreadthOutcome {
            breadth: None,
            source: "东方财富/乐咕".into(),
            stale: false,
            cache_date: None,
            error: format!("涨跌家数抓取线程异常：{}", panic_payload_message(payload)),
            origin: DataOrigin::Online,
        },
    }
}

fn fetch_online_market(force: bool) -> OnlineMarketData {
    let (hs300_result, quotes_result, breadth_result, sh_index_result) =
        std::thread::scope(|s| {
            let hs300 =
                s.spawn(move || sina_kline_with("sh000300", 2500, force).context("沪深300 历史拉取失败"));
            let quotes = s.spawn(move || {
                sina_quotes_with(&[
                    "s_sh000001", "s_sz399001", "s_sh000300",
                    "s_sh000016", "s_sh000905", "s_sz399673",
                ], force)
                .context("新浪快照拉取失败")
            });
            let breadth = s.spawn(breadth_with_cache);
            let sh_index =
                s.spawn(move || sina_kline_with("sh000001", 130, force).context("上证指数历史拉取失败"));
            (
                join_fetch_result(hs300, "沪深300"),
                join_fetch_result(quotes, "新浪快照"),
                join_breadth_result(breadth),
                join_fetch_result(sh_index, "上证指数"),
            )
        });

    let (
        valuation_fetches,
        pe_results,
        bond_result,
        margin_result,
        ah_premium_result,
        dividend_result,
        etf_result,
        spread_a_result,
        spread_b_result,
    ) = std::thread::scope(|s| {
        let mut valuation_handles = Vec::with_capacity(VALUATION_SYMBOLS.len() - 1);
        for (symbol, _) in &VALUATION_SYMBOLS[1..] {
            let symbol = *symbol;
            valuation_handles.push((symbol, s.spawn(move || sina_kline_with(symbol, 2500, force))));
        }
        let pe_handles: Vec<(&'static str, _)> = [
            ("000300", "沪深300"),
            ("000905", "中证500"),
            ("000016", "上证50"),
        ]
        .iter()
        .map(|(code, _)| {
            let code = *code;
            (code, s.spawn(move || csindex_pe_series_with(code, force)))
        })
        .collect();
        let bond_handle = s.spawn(move || bond10_series_with(force));
        let margin_handle = s.spawn(move || margin_info_with(force));
        let ah_handle = s.spawn(move || ah_premium_info_with(force));
        let dividend_handle = s.spawn(move || csindex_indicator_with("000300", force));
        let etf_handle = s.spawn(move || sina_kline_with("sh510300", 60, force));
        let spread_a = s.spawn(move || sina_kline_with("sh000016", 30, force));
        let spread_b = s.spawn(move || sina_kline_with("sz399673", 30, force));
        (
            valuation_handles
                .into_iter()
                .map(|(symbol, h)| join_fetch_result(h, symbol))
                .collect::<Vec<_>>(),
            pe_handles
                .into_iter()
                .map(|(code, h)| (code, join_fetch_result(h, code)))
                .collect::<Vec<_>>(),
            join_fetch_result(bond_handle, "国债收益率"),
            join_fetch_result(margin_handle, "两融余额"),
            join_fetch_result(ah_handle, "AH股溢价"),
            join_fetch_result(dividend_handle, "沪深300股息"),
            join_fetch_result(etf_handle, "510300日线"),
            join_fetch_result(spread_a, "上证50日线"),
            join_fetch_result(spread_b, "创业板50日线"),
        )
    });

    OnlineMarketData {
        hs300_result,
        quotes_result,
        breadth_result,
        sh_index_result,
        valuation_fetches,
        pe_results,
        bond_result,
        margin_result,
        ah_premium_result,
        dividend_result,
        etf_result,
        spread_a_result,
        spread_b_result,
    }
}

/// 在线抓取 + 本地 Pack/缓存降级后的快照入口。
pub fn fetch_market(force: bool) -> Result<MarketSnapshot> {
    assemble_market(fetch_online_market(force), &crate::core::store::data_dir())
}

fn assemble_market(online: OnlineMarketData, data_dir: &std::path::Path) -> Result<MarketSnapshot> {
    // B2：force 只作为本次请求的缓存策略向下传递，不设置进程级全局状态。
    let mut notes: Vec<String> = Vec::new();
    let mut stale_dates: Vec<String> = Vec::new();
    let mut sources: Vec<SourceStatus> = Vec::new();

    let OnlineMarketData {
        hs300_result,
        quotes_result,
        breadth_result,
        sh_index_result,
        valuation_fetches,
        pe_results,
        bond_result,
        margin_result,
        ah_premium_result,
        dividend_result,
        etf_result,
        spread_a_result,
        spread_b_result,
    } = online;

    // P1.6 必需/可选矩阵：必需=沪深300日线 close/core date；下列其余均为可选。
    // 只有在线缺失且存在可兜底字段时才读取并校验本地 Pack，避免在线正常时全量扫包。
    let needs_pack = hs300_result.is_err()
        || sh_index_result.is_err()
        || breadth_result.breadth.is_none()
        || valuation_fetches.iter().any(|r| r.is_err())
        || bond_result.is_err()
        || margin_result.is_err()
        || etf_result.is_err()
        || spread_a_result.is_err()
        || spread_b_result.is_err();
    let pack_attempt = if needs_pack {
        crate::core::pack::load_current(data_dir)
    } else {
        Err("PACK_NOT_NEEDED：在线数据完整，未读取本地 Pack".to_string())
    };
    let pack = pack_attempt.as_ref().ok();
    let mut pack_used = false;

    let hs300_c = match hs300_result {
        Ok(cached) => cached,
        Err(error) => match pack.and_then(|p| pack_kline_cached(p, "sh000300")) {
            Some(cached) => {
                pack_used = true;
                notes.push("沪深300 使用本地 Pack".to_string());
                cached
            }
            None => return Err(required_data_error(&error, &pack_attempt)),
        },
    };
    note_stale(&hs300_c, &mut stale_dates);
    let price_stale = hs300_c.stale;
    sources.push(kline_source_status(
        "kline_sh000300_2500",
        "沪深300日线",
        &hs300_c.value,
        &hs300_c,
    ));
    let hs300 = hs300_c.value;
    let core_date = hs300
        .last()
        .map(|p| normalize_date(&p.date))
        .unwrap_or_default();
    notes.push(kline_provider_label(&hs300).to_string());
    let (quotes_c, quotes_error) = match quotes_result {
        Ok(cached) => (Some(cached), None),
        Err(error) => (None, Some(error)),
    };
    let core_quote_stale = quotes_c.as_ref().map(|c| c.stale).unwrap_or(true);
    if let Some(cached) = &quotes_c {
        note_stale(cached, &mut stale_dates);
        let usable = cached
            .value
            .iter()
            .any(|q| q.price.is_some() && q.pct.is_some());
        if usable {
            sources.push(source_status(
                "quotes",
                "宽基快照",
                String::new(),
                cached,
                "新浪快照",
            ));
        } else {
            sources.push(failed_source(
                "quotes",
                "宽基快照",
                "新浪快照",
                "QUOTES_FIELDS_MISSING：价格/涨跌幅等必填字段全缺失",
            ));
        }
    } else if let Some(error) = &quotes_error {
        sources.push(failed_source(
            "quotes",
            "宽基快照",
            "新浪快照",
            &format!("QUOTES_UNAVAILABLE: {error:#}"),
        ));
    }
    let quotes = quotes_c.map(|c| c.value).unwrap_or_default();
    let mut breadth_outcome = breadth_result;
    if breadth_outcome.breadth.is_none() {
        if let Some(breadth) = pack.and_then(pack_breadth) {
            pack_used = true;
            breadth_outcome = BreadthOutcome {
                breadth: Some(breadth),
                source: "本地 Pack".to_string(),
                stale: true,
                cache_date: None,
                error: String::new(),
                origin: DataOrigin::Pack,
            };
        }
    }
    let breadth = breadth_outcome.breadth.clone().filter(breadth_counts_ok);
    if breadth.is_none() && breadth_outcome.breadth.is_some() {
        breadth_outcome.error = "BREADTH_ALL_ZERO：涨跌平全零".to_string();
    }
    let breadth_source = breadth_outcome.source.clone();
    let breadth_failure = breadth_outcome.error.clone();
    let (breadth_adv, breadth_dec, breadth_flat, breadth_date) = match &breadth {
        Some(b) => (b.adv, b.dec, b.flat, normalize_date(&b.date)),
        None => (0, 0, 0, String::new()),
    };
    let (breadth_date_missing, breadth_date_stale, breadth_date_reason) =
        breadth_evidence_status(&breadth_date, &core_date);
    let mut breadth_missing = breadth.is_none() || breadth_date_missing;
    let breadth_stale = !breadth_missing && (breadth_date_stale || breadth_outcome.stale);
    let mut breadth_reason = if breadth.is_none() {
        if breadth_failure.contains("BREADTH_ALL_ZERO") {
            "BREADTH_ALL_ZERO".to_string()
        } else {
            "BREADTH_UNAVAILABLE".to_string()
        }
    } else {
        String::new()
    };
    if !breadth.is_none() && breadth_date_missing {
        breadth_missing = true;
        breadth_reason = breadth_date_reason.to_string();
    } else if breadth_stale {
        breadth_reason = "BREADTH_STALE".to_string();
    }
    if breadth_missing {
        let detail = if breadth_failure.is_empty() {
            breadth_date_reason.to_string()
        } else {
            breadth_failure
        };
        notes.push(format!("涨跌家数缺失（{detail}）"));
        sources.push(failed_source(
            "breadth",
            "涨跌家数",
            "东方财富/乐咕",
            &format!("{}: {detail}", breadth_reason),
        ));
    } else {
        let (status_source, status_reason) = if breadth_stale {
            let reason = match breadth_outcome.origin {
                DataOrigin::Pack => "PACK_FALLBACK",
                DataOrigin::Cache => "BREADTH_CACHE_FALLBACK",
                DataOrigin::Online => "BREADTH_STALE",
                DataOrigin::Sqlite => "SQLITE_FALLBACK",
            };
            let source = if breadth_outcome.origin == DataOrigin::Pack {
                "本地 Pack"
            } else {
                breadth_source.as_str()
            };
            notes.push(if breadth_outcome.origin == DataOrigin::Pack {
                "涨跌家数使用本地 Pack".to_string()
            } else {
                format!("涨跌家数为旧数据（{breadth_date}）")
            });
            (source.to_string(), reason.to_string())
        } else {
            notes.push(breadth_source.clone());
            (breadth_source.clone(), "OK".to_string())
        };
        sources.push(SourceStatus {
            key: "breadth".into(),
            label: "涨跌家数".into(),
            data_date: breadth_date.clone(),
            cache_date: breadth_outcome.cache_date.as_ref().map(|d| format_cache_date(d)),
            stale: breadth_stale,
            source: status_source,
            reason: status_reason,
            status: if breadth_stale { "stale" } else { "available" }.into(),
            origin: breadth_outcome.origin.as_str().into(),
        });
    }
    let sh_index_c = match sh_index_result {
        Ok(cached) => Some(cached),
        Err(error) => {
            let cached = pack
                .and_then(|p| pack_kline_cached(p, "sh000001"))
                .filter(|c| c.value.iter().any(|p| p.volume > 0.0));
            if cached.is_some() {
                pack_used = true;
                notes.push("上证量能使用本地 Pack".to_string());
            } else {
                sources.push(failed_source(
                    "kline_sh000001_130",
                    "上证指数日线",
                    "中证/新浪/腾讯 K线",
                    &format!("INDEX_VOLUME_FETCH_FAILED: {error:#}"),
                ));
            }
            cached
        }
    };
    let sh_index_stale = sh_index_c.as_ref().map(|c| c.stale).unwrap_or(false);
    if let Some(cached) = &sh_index_c {
        note_stale(cached, &mut stale_dates);
        sources.push(kline_source_status(
            "kline_sh000001_130",
            "上证指数日线",
            &cached.value,
            cached,
        ));
    }
    let sh_index = sh_index_c.map(|c| c.value).unwrap_or_default();

    let mut resolved_valuations = Vec::with_capacity(valuation_fetches.len());
    for (index, result) in valuation_fetches.into_iter().enumerate() {
        match result {
            Ok(cached) => resolved_valuations.push(Ok(cached)),
            Err(error) => match pack.and_then(|p| pack_kline_cached(p, VALUATION_SYMBOLS[index + 1].0)) {
                Some(cached) => {
                    pack_used = true;
                    notes.push(format!("{}日线使用本地 Pack", VALUATION_SYMBOLS[index + 1].1));
                    resolved_valuations.push(Ok(cached));
                }
                None => resolved_valuations.push(Err(error)),
            },
        }
    }
    let valuation_fetches = resolved_valuations;
    let bond_result = match bond_result {
        Ok(cached) => Ok(cached),
        Err(error) => match pack.and_then(pack_bond) {
            Some(cached) => {
                pack_used = true;
                notes.push("10年期国债使用本地 Pack".to_string());
                Ok(cached)
            }
            None => Err(error),
        },
    };
    let margin_result = match margin_result {
        Ok(cached) => Ok(cached),
        Err(error) => match pack.and_then(pack_margin) {
            Some(cached) => {
                pack_used = true;
                notes.push("两融余额使用本地 Pack".to_string());
                Ok(cached)
            }
            None => Err(error),
        },
    };
    let etf_result = match etf_result {
        Ok(cached) => Ok(cached),
        Err(error) => match pack.and_then(|p| pack_etf_cached(p, "510300")) {
            Some(cached) => {
                pack_used = true;
                notes.push("510300 日线使用本地 Pack".to_string());
                Ok(cached)
            }
            None => Err(error),
        },
    };
    let spread_a_result = match spread_a_result {
        Ok(cached) => Ok(cached),
        Err(error) => match pack.and_then(|p| pack_kline_cached(p, "sh000016")) {
            Some(cached) => {
                pack_used = true;
                Ok(cached)
            }
            None => Err(error),
        },
    };
    let spread_b_result = match spread_b_result {
        Ok(cached) => Ok(cached),
        Err(error) => match pack.and_then(|p| pack_kline_cached(p, "sz399673")) {
            Some(cached) => {
                pack_used = true;
                Ok(cached)
            }
            None => Err(error),
        },
    };

    let amount_yi = turnover_yi(&quotes);
    // A7：缺报价/缺成交额时 sum() 会落到 0；用标记把「真 0」与「缺失」分开。
    let amount_missing = ["上证指数", "深证成指"].iter().any(|name| {
        quotes
            .iter()
            .find(|q| q.name.trim() == *name)
            .and_then(|q| q.amount_wan)
            .is_none()
    });
    let mut last_pct = 0.0f64;
    let mut pct_missing = true;
    for q in &quotes {
        if q.name.contains("沪深300") {
            if let Some(pct) = q.pct {
                // 新浪返回的涨跌幅为百分数（如 -0.59），统一换算为小数
                last_pct = pct / 100.0;
                pct_missing = false;
            }
        }
    }
    let last_price = hs300.last().map(|p| p.close).unwrap_or(0.0);
    let price_missing = hs300
        .last()
        .map(|p| !(p.close.is_finite() && p.close > 0.0))
        .unwrap_or(true);

    // 宽基指数快照（结构分化展示）；价格或涨跌幅缺失时不伪造 0。
    let mut indices = Vec::new();
    for wanted in ["上证指数", "上证50", "沪深300", "中证500", "创业板50"] {
        if let Some(q) = quotes.iter().find(|q| q.name == wanted) {
            if let (Some(price), Some(pct)) = (q.price, q.pct) {
                indices.push(IndexQuote {
                    name: q.name.clone(),
                    price,
                    pct: pct / 100.0,
                });
            }
        }
    }

    // 20 日结构分化：上证50 相对 创业板50 的收益差（同一共同交易日窗口）
    // B2：结构分化的两条日线分别登记；一侧失败/回退不影响另一侧来源记录。
    let mut spread_a_points: Option<Vec<IndexPoint>> = None;
    let mut spread_b_points: Option<Vec<IndexPoint>> = None;
    match &spread_a_result {
        Ok(a) => {
            note_stale(a, &mut stale_dates);
            sources.push(kline_source_status(
                "kline_sh000016_30",
                "上证50日线",
                &a.value,
                a,
            ));
            spread_a_points = Some(a.value.clone());
        }
        Err(e) => sources.push(failed_source("kline_sh000016_30", "上证50日线", "中证/新浪/腾讯 K线", &format!("SPREAD_A_FETCH_FAILED: {e:#}"))),
    }
    match &spread_b_result {
        Ok(b) => {
            note_stale(b, &mut stale_dates);
            sources.push(kline_source_status(
                "kline_sz399673_30",
                "创业板50日线",
                &b.value,
                b,
            ));
            spread_b_points = Some(b.value.clone());
        }
        Err(e) => sources.push(failed_source("kline_sz399673_30", "创业板50日线", "新浪/腾讯 K线", &format!("SPREAD_B_FETCH_FAILED: {e:#}"))),
    }
    let spread20 = match (spread_a_points.as_deref(), spread_b_points.as_deref()) {
        (Some(a), Some(b)) => aligned_spread20(a, b),
        _ => None,
    };

    // 量能分位：上证指数成交量 120 日分位；短历史/缺量/落后目标日均不得冒充。
    let vols: Vec<f64> = sh_index.iter().map(|p| p.volume).collect();
    // 只校验真正进入 120 日分位的窗口；更早的休市占位行不应污染当前证据。
    let volume_invalid = sh_index
        .iter()
        .rev()
        .take(120)
        .any(|p| !p.volume.is_finite() || p.volume <= 0.0);
    let sh_last_date = sh_index
        .last()
        .map(|p| normalize_date(&p.date))
        .unwrap_or_default();
    let volume_lagging = !sh_last_date.is_empty()
        && !core_date.is_empty()
        && sh_last_date < core_date;
    let vol_window = if volume_invalid || volume_lagging {
        None
    } else {
        percentile_last_window(&vols, 120)
    };
    let vol_missing = vol_window.is_none();
    let vol_stale = sh_index_stale || volume_lagging;
    let vol_pct = vol_window.unwrap_or(0.0);
    let vol_reason = if vols.is_empty() {
        "VOLUME_SERIES_EMPTY".to_string()
    } else if volume_invalid {
        "VOLUME_INVALID".to_string()
    } else if volume_lagging {
        "VOLUME_LAGGING".to_string()
    } else if vol_window.is_none() {
        "VOLUME_INSUFFICIENT_SAMPLE".to_string()
    } else if sh_index_stale {
        "VOLUME_STALE".to_string()
    } else {
        String::new()
    };

    // 5) 估值（10 年点位分位）
    let mut valuations = Vec::new();
    for (index, (_symbol, name)) in VALUATION_SYMBOLS.iter().enumerate() {
        let points_ref = if index == 0 {
            Some(&hs300)
        } else {
            let symbol = VALUATION_SYMBOLS[index].0;
            let chain_label = if csindex_index_code(symbol).is_some() {
                "中证/新浪/腾讯 K线"
            } else {
                "新浪/腾讯 K线"
            };
            match valuation_fetches[index - 1].as_ref() {
                Ok(c) => {
                    note_stale(c, &mut stale_dates);
                    sources.push(kline_source_status(
                        &format!("kline_{}_2500", symbol),
                        &format!("{name}日线"),
                        &c.value,
                        c,
                    ));
                    Some(&c.value)
                }
                Err(e) => {
                    sources.push(failed_source(
                        &format!("kline_{}_2500", symbol),
                        &format!("{name}日线"),
                        chain_label,
                        &format!("LONG_HISTORY_FETCH_FAILED: {e:#}"),
                    ));
                    None
                }
            }
        };
        let Some(points) = points_ref else { continue };
        let closes: Vec<f64> = points.iter().map(|p| p.close).collect();
        let (hist, min, max) = histogram(&closes, 20);
        let as_of = points
            .last()
            .map(|p| normalize_date(&p.date))
            .unwrap_or_default();
        valuations.push(ValuationRow {
            name: name.to_string(),
            value: *closes.last().unwrap_or(&0.0),
            pct: percentile_last_window(&closes, 2500),
            as_of,
            hist,
            min,
            max,
        });
    }

    // 6.5) 估值锚增强：PE 序列交给价值研判模块统一评估（不再在数据层各算各的）。
    // 供应商单项失败 → series=None：估值行仍保留为「缺失」，不能省略指数。
    let mut pe_inputs: Vec<PeInputRef> = Vec::new();
    for (code, result) in &pe_results {
        let name = match *code {
            "000300" => "沪深300",
            "000905" => "中证500",
            "000016" => "上证50",
            _ => "未知指数",
        };
        let series = match result {
            Ok(c) => {
                note_stale(c, &mut stale_dates);
                sources.push(source_status(
                    &format!("pe_{code}"),
                    &format!("{name} PE"),
                    c.value.last().map(|(d, _)| normalize_date(d)).unwrap_or_default(),
                    c,
                    "中证指数",
                ));
                Some(&c.value)
            }
            Err(e) => {
                sources.push(failed_source(
                    &format!("pe_{code}"),
                    &format!("{name} PE"),
                    "中证指数",
                    &format!("PE_FETCH_FAILED: {e:#}"),
                ));
                None
            }
        };
        pe_inputs.push((*code, name, series));
    }

    let bond_err = bond_result.as_ref().err().map(|e| format!("{e:#}"));
    let bond_c = bond_result.ok();
    if let Some(c) = &bond_c {
        note_stale(c, &mut stale_dates);
        sources.push(source_status(
            "bond10",
            "10年期国债",
            c.value.last().map(|(d, _)| normalize_date(d)).unwrap_or_default(),
            c,
            "东方财富",
        ));
    }
    if bond_c.is_none() {
        if let Some(e) = &bond_err {
            sources.push(failed_source("bond10", "10年期国债", "东方财富", &format!("BOND_FETCH_FAILED: {e}")));
        }
    }
    let bond_series = bond_c.map(|c| c.value);
    // 原始展示也只取“最新日唯一且有效”的值；最新日冲突/缺失时显示未知，
    // 不能把较早值或冲突中的最后一条当作当前收益率。
    let eval_now = now_cst().date_naive().format("%Y-%m-%d").to_string();
    let bond_latest = bond_series.as_ref().and_then(|s| bond_display(s, &eval_now));
    let bond10 = bond_latest.as_ref().map(|(_, v)| *v);
    let bond_as_of = bond_latest.as_ref().map(|(d, _)| d.clone());
    let margin_err = margin_result.as_ref().err().map(|e| format!("{e:#}"));
    let margin_c = margin_result.ok();
    if let Some(c) = &margin_c {
        note_stale(c, &mut stale_dates);
        sources.push(source_status("margin", "两融余额", normalize_date(&c.value.as_of), c, "东方财富"));
    }
    if margin_c.is_none() {
        if let Some(e) = &margin_err {
            sources.push(failed_source("margin", "两融余额", "东方财富", &format!("MARGIN_FETCH_FAILED: {e}")));
        }
    }
    let margin = margin_c.map(|c| c.value);
    let ah_err = ah_premium_result.as_ref().err().map(|e| format!("{e:#}"));
    let ah_c = ah_premium_result.ok();
    if let Some(c) = &ah_c {
        note_stale(c, &mut stale_dates);
        sources.push(source_status(
            "ah_premium",
            "AH股溢价指数",
            c.value.as_of.clone(),
            c,
            "东方财富",
        ));
    } else if let Some(e) = &ah_err {
        sources.push(failed_source(
            "ah_premium",
            "AH股溢价指数",
            "东方财富",
            &format!("AH_PREMIUM_FETCH_FAILED: {e}"),
        ));
    }
    let ah_premium = ah_c.map(|c| c.value);
    let dividend_err = dividend_result.as_ref().err().map(|e| format!("{e:#}"));
    let dividend_c = dividend_result.ok();
    let dividend_rows_all: Vec<(String, f64, f64)> = dividend_c
        .as_ref()
        .map(|c| c.value.clone())
        .unwrap_or_default();
    if let Some(c) = &dividend_c {
        note_stale(c, &mut stale_dates);
        sources.push(source_status(
            "div_000300",
            "沪深300股息率",
            c.value.last().map(|(d, _, _)| normalize_date(d)).unwrap_or_default(),
            c,
            "中证指数",
        ));
    }
    if dividend_c.is_none() {
        if let Some(e) = &dividend_err {
            sources.push(failed_source("div_000300", "沪深300股息率", "中证指数", &format!("DIVIDEND_FETCH_FAILED: {e}")));
        }
    }
    let dividend = dividend_c.and_then(|c| dividend_info_from_rows(&c.value));
    let etf_err = etf_result.as_ref().err().map(|e| format!("{e:#}"));
    let etf_c = etf_result.ok();
    if let Some(c) = &etf_c {
        note_stale(c, &mut stale_dates);
        sources.push(kline_source_status(
            "kline_sh510300_60",
            "510300 日线",
            &c.value,
            c,
        ));
    }
    if etf_c.is_none() {
        if let Some(e) = &etf_err {
            sources.push(failed_source("kline_sh510300_60", "510300 日线", "新浪/腾讯 K线", &format!("ETF_QUOTE_FETCH_FAILED: {e}")));
        }
    }
    let etf_vol_pct = etf_c.and_then(|c| {
        let last_date = c.value.last().map(|p| normalize_date(&p.date))?;
        if !core_date.is_empty() && last_date < core_date {
            return None;
        }
        let mut vols = Vec::with_capacity(c.value.len());
        for point in &c.value {
            if !point.volume.is_finite() || point.volume <= 0.0 {
                return None;
            }
            vols.push(point.volume);
        }
        percentile_last_window(&vols, 60)
    });

    // 6) 温度与风险
    let total = (breadth_adv as u64 + breadth_dec as u64) as f64;
    let breadth_available = !breadth_missing && !breadth_stale && total > 0.0;
    let adv_ratio = if breadth_available {
        breadth_adv as f64 / total
    } else {
        0.0
    };
    let closes: Vec<f64> = hs300.iter().map(|p| p.close).collect();
    let ma60 = sma_last(&closes, 60);
    let mut temperature_reasons: Vec<&str> = Vec::new();
    let mut temperature_stale_reasons: Vec<&str> = Vec::new();
    if price_missing {
        temperature_reasons.push("PRICE_MISSING");
    } else if price_stale {
        temperature_stale_reasons.push("PRICE_STALE");
    }
    if vol_missing {
        temperature_reasons.push("VOLUME_SERIES_EMPTY");
    } else if vol_stale {
        temperature_stale_reasons.push("VOLUME_STALE");
    }
    if breadth_missing {
        temperature_reasons.push("BREADTH_UNAVAILABLE");
    } else if breadth_stale {
        temperature_stale_reasons.push("BREADTH_STALE");
    }
    let temperature_missing = !temperature_reasons.is_empty();
    let temperature_stale = !temperature_missing && !temperature_stale_reasons.is_empty();
    let temperature = if temperature_missing || temperature_stale {
        0.0
    } else {
        compute_market_temperature(adv_ratio, vol_pct, last_price, ma60)
    };
    let temperature_reason = temperature_reasons
        .iter()
        .chain(temperature_stale_reasons.iter())
        .copied()
        .collect::<Vec<_>>()
        .join("+");
    let risks = build_risks(&closes);

    // 7) 价值研判模块（1.2.13）：同一份 MarketReview 供桌面 UI / --report / AI 摘要共用，
    //    前端不复算市场结论。评估日=北京时间今天；序列只用 ≤ 评估日的历史。
    let eval_date = now_cst().date_naive();
    let empty_rows: Vec<(String, f64)> = Vec::new();
    let dividend_review_rows: Vec<(String, f64)> = dividend_rows_all
        .iter()
        .map(|(d, _, dy)| (d.clone(), *dy))
        .collect();
    let hs300_price_pct = valuations
        .iter()
        .find(|v| v.name == "沪深300")
        .and_then(|v| v.pct);
    let latest_pe_point = |target_code: &str| -> Option<(String, f64)> {
        let series = pe_inputs
            .iter()
            .find(|(code, _, _)| *code == target_code)
            .and_then(|(_, _, s)| s.as_ref())?;
        series
            .iter()
            .rev()
            .find(|(_, v)| v.is_finite() && *v > 0.0)
            .map(|(d, v)| (normalize_date(d), *v))
            .filter(|(d, _)| !d.is_empty())
    };
    let valuation_scissors = match (latest_pe_point("000300"), latest_pe_point("000905")) {
        (Some((d_core, pe_core)), Some((d_style, pe_style))) => {
            let common_as_of = if d_core <= d_style { d_core } else { d_style };
            compute_valuation_scissors("000300", pe_core, "000905", pe_style, &common_as_of)
        }
        _ => None,
    };
    let mut review = valuation::build_review(&valuation::ReviewInput {
        eval: eval_date,
        pe_series: pe_inputs
            .iter()
            .map(|(code, name, series)| (*code, *name, series.as_deref().map(|v| v.as_slice())))
            .collect(),
        dividend_rows: dividend_review_rows.as_slice(),
        bond: bond_series.as_deref().unwrap_or(empty_rows.as_slice()),
        temperature: if temperature_missing {
            None
        } else {
            Some(temperature)
        },
        temperature_stale,
        vol_pct: if vol_missing { None } else { Some(vol_pct) },
        vol_stale,
        adv: if breadth_available {
            Some(breadth_adv)
        } else {
            None
        },
        dec: if breadth_available {
            Some(breadth_dec)
        } else {
            None
        },
        breadth_stale,
        spread20,
        hs300_price_pct,
        margin_pct_float: margin
            .as_ref()
            .and_then(|m| m.pct_float.map(|v| (v, normalize_date(&m.as_of)))),
        ah_premium: ah_premium
            .as_ref()
            .map(|a| (a.value, a.as_of.clone())),
        valuation_scissors: valuation_scissors
            .as_ref()
            .map(|s| (s.spread, s.as_of.clone())),
    });
    review.apply_ah_premium_pct(ah_premium.as_ref().and_then(|a| a.ah_premium_pct));
    // 兼容展示列：PE 现值/截至日与分位均来自模块（单一口径，不再各自计算）。
    let pe_rows: Vec<PeRow> = review
        .pe
        .iter()
        .filter_map(|p| {
            let pe = p.pe?;
            Some(PeRow {
                name: p.name.clone(),
                pe,
                pct: p.pct.unwrap_or(0.0),
                as_of: p.as_of.clone().unwrap_or_default(),
            })
        })
        .collect();
    // 股债性价比沿用 ErpInfo 形状；数值与分位来自模块（历史不足时无分位则不给 erp 卡）。
    let erp = if review.earnings_spread.status == valuation::Status::Available {
        review.earnings_spread.pct.map(|pct| ErpInfo {
            erp: review.earnings_spread.value.unwrap_or(0.0),
            pct,
        })
    } else {
        None
    };

    let trade_date = if !core_date.is_empty() {
        core_date.clone()
    } else {
        breadth_date.clone()
    };
    // 本次抓取是否用到了旧日期缓存/Pack；回退日期在 source_note 里如实标注。
    let stale = !stale_dates.is_empty() || breadth_outcome.stale || pack_used;
    if stale {
        let shown: Vec<String> = stale_dates.iter().map(|d| format_cache_date(d)).collect();
        if !shown.is_empty() {
            notes.push(format!("部分数据为旧缓存（{}）", shown.join(", ")));
        }
    }
    let (pack_id, pack_as_of) = if pack_used {
        match &pack_attempt {
            Ok(loaded) => {
                notes.push(format!(
                    "本地 Pack {}（as_of {}）",
                    loaded.manifest.pack_id, loaded.manifest.as_of
                ));
                (Some(loaded.manifest.pack_id.clone()), Some(loaded.manifest.as_of.clone()))
            }
            Err(_) => (None, None),
        }
    } else {
        (None, None)
    };
    let data_mode = data_mode_from(&sources);

    Ok(MarketSnapshot {
        trade_date,
        data_mode,
        pack_id,
        pack_as_of,
        core_date,
        breadth_date,
        idx_points: hs300,
        last_price,
        last_pct,
        adv: breadth_adv,
        dec: breadth_dec,
        flat: breadth_flat,
        amount_yi,
        vol_pct,
        price_missing,
        pct_missing,
        amount_missing,
        vol_missing,
        vol_reason,
        vol_stale,
        temperature_missing,
        temperature_reason,
        temperature_stale,
        breadth_missing,
        breadth_reason,
        breadth_stale,
        price_stale,
        core_quote_stale,
        valuations,
        pe_rows,
        margin,
        dividend,
        etf_vol_pct,
        bond10,
        bond_as_of,
        erp,
        indices,
        spread20,
        temperature,
        band: if temperature_missing {
            "数据缺失"
        } else if temperature_stale {
            "数据过期"
        } else {
            temp_band(temperature)
        },
        risks,
        source_note: notes.join(" · "),
        stale,
        sources,
        review,
        ah_premium,
        valuation_scissors,
        degraded_note: None,
    })
}

// ---------- 带当日缓存的公开接口 ----------
/// 只提升 stale，不把已有的 SQLite 降级 stale 重置为 false；并把不完整原因挂到最后一条。
fn mark_kline_target_stale(
    cached: &mut Cached<Vec<IndexPoint>>,
    target: Option<chrono::NaiveDate>,
) {
    let Some(target) = target else { return };
    truncate_to_target(&mut cached.value, target);
    if let Some(reason) = kline_incomplete_reason(&cached.value, target) {
        cached.stale = true;
        if let Some(last) = cached.value.last_mut() {
            if last
                .fallback_reason
                .as_deref()
                .map(|f| !f.starts_with("KLINE_INCOMPLETE:"))
                .unwrap_or(true)
            {
                last.fallback_reason = Some(reason);
            }
        }
    }
}

pub fn sina_kline(symbol: &str, datalen: u32) -> Result<Cached<Vec<IndexPoint>>> {
    sina_kline_with(symbol, datalen, false)
}

pub fn sina_kline_with(
    symbol: &str,
    datalen: u32,
    force: bool,
) -> Result<Cached<Vec<IndexPoint>>> {
    // 历史序列（指数与 ETF）都套目标日；1 根日线的报价快照保留最新价。
    let target = kline_target_for(datalen);
    let mut cached = cached_json_route_with_validated(
        &format!("kline_{symbol}_{datalen}"),
        force,
        &|points: &Vec<IndexPoint>| match target {
            Some(target) => kline_incomplete_reason(points, target).is_none(),
            None => true,
        },
        Some(KLINE_REFETCH_TTL),
        || routed_kline_uncached(symbol, datalen, target),
    )?;
    mark_kline_target_stale(&mut cached, target);
    Ok(cached)
}

/// CSIndex 日线（直接代码；支持 H30269 等字母数字代码）。
/// H30269 不能套 `sina_symbol` 的 6 位数字规则；这里用独立缓存键与直连路径。
pub fn csindex_kline(code: &str, datalen: u32) -> Result<Cached<Vec<IndexPoint>>> {
    csindex_kline_with(code, datalen, false)
}

pub fn csindex_kline_with(
    code: &str,
    datalen: u32,
    force: bool,
) -> Result<Cached<Vec<IndexPoint>>> {
    if !valid_csindex_code(code) {
        return Err(anyhow!("CSIndex 代码不合法：{code}"));
    }
    let target = kline_target_for(datalen);
    let mut cached = cached_json_with_validated(
        &format!("kline_csindex_{code}_{datalen}"),
        force,
        &|points: &Vec<IndexPoint>| match target {
            Some(target) => kline_incomplete_reason(points, target).is_none(),
            None => true,
        },
        Some(KLINE_REFETCH_TTL),
        || csindex_kline_uncached(code, datalen),
    )?;
    mark_kline_target_stale(&mut cached, target);
    Ok(cached)
}

pub fn csindex_pe_series(code: &str) -> Result<Cached<Vec<(String, f64)>>> {
    csindex_pe_series_with(code, false)
}

pub fn csindex_pe_series_with(
    code: &str,
    force: bool,
) -> Result<Cached<Vec<(String, f64)>>> {
    cached_json_with(&format!("pe_{code}"), force, || {
        csindex_pe_series_with_start(code, "20050101")
    })
}

pub fn bond10_series() -> Result<Cached<Vec<(String, f64)>>> {
    bond10_series_with(false)
}

pub fn bond10_series_with(force: bool) -> Result<Cached<Vec<(String, f64)>>> {
    cached_json_route_with("bond10", force, || {
        use crate::core::source_registry::{DatasetId, SourceRouter};
        let router = SourceRouter::global();
        let outcome = router
            .route(
                DatasetId::Bond10,
                "10y",
                None,
                |src| match src {
                    "eastmoney" => bond10_series_uncached().map_err(|e| format!("{e:#}")),
                    other => Err(format!("{other} 备源暂需手动更新")),
                },
                || {
                    let db = crate::core::db::ShisuiDb::open()?;
                    let rows = db.query_macro_series("bond_10y", None)?;
                    let series: Vec<(String, f64)> = rows
                        .into_iter()
                        .filter_map(|r| r.value.map(|v| (r.trade_date, v)))
                        .collect();
                    if series.is_empty() {
                        return Ok(None);
                    }
                    let last = series.last().map(|r| r.0.clone()).unwrap_or_default();
                    Ok(Some((series, last)))
                },
            )
            .map_err(|e| anyhow!("{e}"))?;
        if !outcome.stale {
            if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
                let db_rows: Vec<(String, Option<f64>)> = outcome
                    .value
                    .iter()
                    .filter(|(_, v)| v.is_finite() && *v > 0.0)
                    .map(|(d, v)| (normalize_date(d), Some(*v)))
                    .filter(|(d, _)| d.len() == 10)
                    .collect();
                let refs: Vec<crate::core::db::MacroPointInput<'_>> = db_rows
                    .iter()
                    .map(|(d, v)| (d.as_str(), *v, None, None))
                    .collect();
                let _ = db.upsert_macro_series("bond_10y", &refs, &outcome.active_source);
                let _ = db.record_sync_success(
                    DatasetId::Bond10.as_str(),
                    "10y",
                    db_rows.last().map(|r| r.0.as_str()),
                    &outcome.active_source,
                );
            }
        } else {
            record_stale_route(DatasetId::Bond10.as_str(), "10y", &outcome);
        }
        let stale = outcome.stale;
        let active_source = outcome.active_source.clone();
        Ok(Cached::from_route(outcome.value, stale, active_source))
    })
}

pub fn margin_info() -> Result<Cached<MarginInfo>> {
    margin_info_with(false)
}

pub fn margin_info_with(force: bool) -> Result<Cached<MarginInfo>> {
    cached_json_route_with("margin2", force, || {
        use crate::core::source_registry::{DatasetId, SourceRouter};
        let router = SourceRouter::global();
        let outcome = router
            .route(
                DatasetId::Margin,
                "cn",
                None,
                |src| match src {
                    "eastmoney" => margin_info_uncached().map_err(|e| format!("{e:#}")),
                    other => Err(format!("未知两融源：{other}")),
                },
                || {
                    let db = crate::core::db::ShisuiDb::open()?;
                    let rows = db.query_macro_series("margin_pct_float", None)?;
                    let Some(last) = rows.last() else {
                        return Ok(None);
                    };
                    if let Some(meta) = last.meta_json.as_deref() {
                        if let Ok(info) = serde_json::from_str::<MarginInfo>(meta) {
                            return Ok(Some((info, last.trade_date.clone())));
                        }
                    }
                    Ok(None)
                },
            )
            .map_err(|e| anyhow!("{e}"))?;
        if !outcome.stale {
            let info = &outcome.value;
            let date = normalize_date(&info.as_of);
            if date.len() == 10 {
                if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
                    let meta = serde_json::to_string(info).ok();
                    let _ = db.upsert_macro_series(
                        "margin_pct_float",
                        &[(date.as_str(), info.pct_float, Some(date.as_str()), meta.as_deref())],
                        &outcome.active_source,
                    );
                    let _ = db.record_sync_success(
                        DatasetId::Margin.as_str(),
                        "cn",
                        Some(&date),
                        &outcome.active_source,
                    );
                }
            }
        } else {
            record_stale_route(DatasetId::Margin.as_str(), "cn", &outcome);
        }
        let stale = outcome.stale;
        let active_source = outcome.active_source.clone();
        Ok(Cached::from_route(outcome.value, stale, active_source))
    })
}

pub fn ah_premium_info() -> Result<Cached<AhPremiumInfo>> {
    ah_premium_info_with(false)
}

pub fn ah_premium_info_with(force: bool) -> Result<Cached<AhPremiumInfo>> {
    cached_json_route_with("ah_premium", force, ah_premium_info_uncached)
}

pub fn csindex_indicator_with(
    code: &str,
    force: bool,
) -> Result<Cached<Vec<(String, f64, f64)>>> {
    // P0.3：schema 变更（保留缺失行并用 -1 哨兵）→ 新缓存键，避免旧过滤结果继续生效。
    cached_json_with(&format!("div2_{code}"), force, || {
        csindex_indicator_uncached(code)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_prune_drops_files_older_than_the_retention_window() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("cache-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        for (name, date) in [
            ("kline_a_20261211.json", today),
            ("kline_a_20261201.json", today - chrono::Duration::days(10)),
            ("kline_a_20261101.json", today - chrono::Duration::days(40)),
        ] {
            std::fs::write(dir.join(name), "{}").unwrap();
            let _ = date;
        }
        // 非缓存命名的文件不得被清理。
        std::fs::write(dir.join("notes.txt"), "keep").unwrap();

        let removed = prune_cache_in(&dir, today, 30);
        assert_eq!(removed, 1, "只应清理超过保留期的文件");
        assert!(dir.join("kline_a_20261211.json").exists());
        assert!(dir.join("kline_a_20261201.json").exists());
        assert!(!dir.join("kline_a_20261101.json").exists());
        assert!(dir.join("notes.txt").exists(), "非缓存文件不得删除");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn trading_date_semantics_are_fixed_to_beijing_time() {
        let now = now_cst();
        assert_eq!(now.offset().local_minus_utc(), 8 * 3600, "必须是 UTC+8");
        assert_eq!(today_yyyymmdd(), now.format("%Y%m%d").to_string());
    }
    use std::path::PathBuf;

    fn quote(name: &str, amount_wan: f64) -> SinaQuote {
        SinaQuote {
            name: name.to_string(),
            amount_wan: Some(amount_wan),
            ..Default::default()
        }
    }

    /// 20 日结构分化必须使用最新共同交易日；一侧多出的未来日期不得参与。
    #[test]
    fn spread20_uses_latest_common_date_and_21_common_days() {
        let dates = spread_days(22);
        let a = spread_points(&dates, 1.0);
        let b = spread_points(&dates[..21], 2.0);
        let expected = (a[20].close / a[0].close - 1.0) - (b[20].close / b[0].close - 1.0);
        let got = aligned_spread20(&a, &b).expect("21 个共同日应可计算");
        assert!((got - expected).abs() < 1e-12, "got={got}, expected={expected}");
    }

    /// 中间缺日时按交集取最近的 21 个共同交易日。
    #[test]
    fn spread20_uses_intersection_when_middle_day_missing() {
        let dates = spread_days(22);
        let a = spread_points(&dates, 1.0);
        let b = spread_points(&dates[1..], 2.0);
        let expected = (a[21].close / a[1].close - 1.0) - (b[20].close / b[0].close - 1.0);
        let got = aligned_spread20(&a, &b).expect("交集仍有 21 日");
        assert!((got - expected).abs() < 1e-12, "got={got}, expected={expected}");
    }

    #[test]
    fn spread20_requires_21_common_days() {
        let dates = spread_days(22);
        let a = spread_points(&dates[..20], 1.0);
        let b = spread_points(&dates[..20], 2.0);
        assert!(aligned_spread20(&a, &b).is_none(), "20 个共同日不足");
    }

    /// 重复日期的确定规则：输入中最后一条覆盖前一条。
    #[test]
    fn spread20_duplicate_date_last_value_wins() {
        let dates = spread_days(21);
        let mut a = spread_points(&dates, 1.0);
        a.push(IndexPoint {
            date: dates[20].clone(),
            close: 999.0,
            volume: 1.0,
            ..Default::default()
        });
        let b = spread_points(&dates, 2.0);
        let expected = (999.0 / a[0].close - 1.0) - (b[20].close / b[0].close - 1.0);
        let got = aligned_spread20(&a, &b).expect("去重后仍有 21 日");
        assert!((got - expected).abs() < 1e-12, "got={got}, expected={expected}");
    }

    fn spread_days(n: usize) -> Vec<String> {
        let start = chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        (0..n)
            .map(|i| {
                (start + chrono::Duration::days(i as i64))
                    .format("%Y-%m-%d")
                    .to_string()
            })
            .collect()
    }

    fn spread_points(dates: &[String], base: f64) -> Vec<IndexPoint> {
        dates
            .iter()
            .enumerate()
            .map(|(i, date)| IndexPoint {
                date: date.clone(),
                close: base + i as f64,
                volume: 1.0,
                ..Default::default()
            })
            .collect()
    }

    /// 两市成交额只算上证指数 + 深证成指，不得把上证50 重复计入。
    #[test]
    fn turnover_counts_only_sh_and_sz_index() {
        let quotes = vec![
            quote("上证指数", 77_061_417.0),
            quote("深证成指", 88_505_404.0),
            quote("上证50", 13_004_832.0),
        ];
        let got = turnover_yi(&quotes);
        assert!(
            (got - 16_556.68).abs() <= 0.01,
            "两市成交额应约为 16556.68 亿，实际 {got}"
        );
        assert!(
            got < 16_600.0,
            "不应包含上证50 的约 1300 亿，实际 {got}"
        );
    }

    /// 空列表、只有宽基指数时返回 0；名称两侧空白仍可识别。
    #[test]
    fn turnover_ignores_other_indices_and_empty() {
        assert_eq!(turnover_yi(&[]), 0.0);
        let quotes = vec![
            quote("沪深300", 12_345_678.0),
            quote("中证500", 9_876_543.0),
            quote("上证50", 13_004_832.0),
        ];
        assert_eq!(turnover_yi(&quotes), 0.0);

        let padded = vec![quote(" 上证指数 ", 10_000.0)];
        assert!((turnover_yi(&padded) - 1.0).abs() < 1e-9);
    }

    /// 空数组 / 缺少 data 必须返回 Err，不能索引 rows[0] 导致 panic。
    #[test]
    fn parse_margin_rejects_empty_and_missing_data() {
        let empty = serde_json::json!({"result": {"data": []}});
        let err = parse_margin(&empty).expect_err("空数组必须返回错误而不是 panic");
        assert!(
            format!("{err:#}").contains("两融数据为空"),
            "错误应说明数据为空：{err:#}"
        );

        let missing = serde_json::json!({"result": {}});
        assert!(parse_margin(&missing).is_err());

        let null_data = serde_json::json!({"result": {"data": null}});
        assert!(parse_margin(&null_data).is_err());
    }

    /// 合法 fixture：最新行取字段，第 21 行算 20 日变化；不足 21 行时 chg20 为 0。
    #[test]
    fn parse_margin_reads_latest_row_and_20d_change() {
        let mut rows = Vec::new();
        for i in 0..21 {
            let rzye = if i == 0 {
                2_000_000_000.0
            } else if i == 20 {
                1_600_000_000.0
            } else {
                1_800_000_000.0
            };
            rows.push(serde_json::json!({
                "RZYE": rzye,
                "RZYEZB": if i == 0 { 2.5 } else { 2.0 },
                "RZJME10D": if i == 0 { -1_500_000_000.0 } else { 0.0 },
                "DIM_DATE": if i == 0 { "2026-11-12 00:00:00" } else { "2026-11-11 00:00:00" },
            }));
        }
        let v = serde_json::json!({"result": {"data": rows}});
        let info = parse_margin(&v).expect("合法 fixture 应解析成功");
        assert!((info.rzye_yi.unwrap() - 20.0).abs() < 1e-9);
        assert!((info.pct_float.unwrap() - 2.5).abs() < 1e-9);
        assert!((info.net_buy_10d_yi.unwrap() + 15.0).abs() < 1e-9);
        assert!((info.chg20.unwrap() - 0.25).abs() < 1e-9);
        assert_eq!(info.as_of, "2026-11-12");
        assert!(info.missing_fields.is_empty(), "完整数据不应有缺失标记");

        let short = serde_json::json!({"result": {"data": [
            {"RZYE": 100_000_000.0, "RZYEZB": 1.0, "RZJME10D": 0.0}
        ]}});
        let one = parse_margin(&short).expect("单行也应解析成功");
        assert!((one.rzye_yi.unwrap() - 1.0).abs() < 1e-9);
        assert_eq!(one.chg20, None, "不足 21 行必须缺失，不能回填 0");
        assert!(one.missing_fields.contains(&"chg20".to_string()));
        assert_eq!(one.as_of, "");
    }

    /// 旧 breadth 日期早于核心日必须标 stale；新日期/缺日期按缺失处理。
    #[test]
    fn breadth_evidence_status_separates_stale_from_missing() {
        assert_eq!(breadth_evidence_status("2026-11-25", "2026-11-25"), (false, false, ""));
        assert_eq!(
            breadth_evidence_status("2026-11-24", "2026-11-25"),
            (false, true, "BREADTH_STALE")
        );
        assert_eq!(
            breadth_evidence_status("2026-11-26", "2026-11-25"),
            (true, false, "BREADTH_DATE_MISMATCH")
        );
        assert_eq!(
            breadth_evidence_status("", "2026-11-25"),
            (true, false, "BREADTH_DATE_MISSING")
        );
        assert_eq!(
            breadth_evidence_status("2026-11-25", ""),
            (true, false, "BREADTH_CORE_DATE_MISSING")
        );
    }

    /// 东财空 fenbu/无效 bucket 必须报缺失，不能返回 0/0/0。
    #[test]
    fn parse_breadth_em_rejects_empty_or_invalid_buckets() {
        for bad in [
            serde_json::json!({"data": {"qdate": 20261125, "fenbu": []}}),
            serde_json::json!({"data": {"qdate": 20261125, "fenbu": [{}]}}),
            serde_json::json!({"data": {"qdate": 20261125, "fenbu": [{"1": 0}]}}),
            serde_json::json!({"data": {"qdate": 20261125, "fenbu": [{"1": 5}]}}),
            serde_json::json!({"data": {"qdate": 20261125, "fenbu": [{"not-a-key": 3}]}}),
            serde_json::json!({"data": {}}),
        ] {
            assert!(parse_breadth_em(&bad).is_err(), "应判缺失：{bad}");
        }

        let ok = serde_json::json!({"data": {"qdate": 20261125, "fenbu": [{"1": 5, "-1": 3, "0": 2}]}});
        let b = parse_breadth_em(&ok).expect("合法 bucket 应解析");
        assert_eq!((b.adv, b.dec, b.flat), (5, 3, 2));
        assert_eq!(b.date, "2026-11-25");
    }

    /// CSIndex index-perf -> IndexPoint：OHLC/量额映射、日期排序、重复与缺字段契约。
    #[test]
    fn parse_csindex_kline_maps_fields_and_normalizes_rows() {
        let payload = serde_json::json!({"data": [
            {"tradeDate":"20261127","open":3909.077,"high":4067.014,"low":3883.797,
             "close":4063.06,"changePct":4.17,"tradingVol":25676381500.0,"tradingValue":6143.37},
            {"tradeDate":"2026-11-25","open":"3929.84","high":3937.329,"low":3886.918,
             "close":"3898.236","changePct":"-1.65","tradingVol":"18177348700","tradingValue":"4109.85"},
            {"tradeDate":"2026-11-26","close":3900.548,"tradingVol":15994723500.0}
        ]}).to_string();
        let rows = parse_csindex_kline_payload(&payload, 0).expect("合法 fixture 应解析");
        assert_eq!(rows.iter().map(|p| p.date.as_str()).collect::<Vec<_>>(), vec!["2026-11-25", "2026-11-26", "2026-11-27"]);
        let last = rows.last().unwrap();
        assert!((last.close - 4063.06).abs() < 1e-9);
        assert!((last.volume - 25_676_381_500.0).abs() < 1e-3);
        assert_eq!(last.open, Some(3909.077));
        assert_eq!(last.high, Some(4067.014));
        assert_eq!(last.low, Some(3883.797));
        assert_eq!(last.change_pct, Some(4.17));
        assert_eq!(last.amount_yi, Some(6143.37), "tradingValue 按亿元保存");
        let mid = &rows[1];
        assert_eq!(mid.open, None, "缺失 OHLC 必须是 None");
        assert_eq!(mid.change_pct, None);

        // 与同日新浪 fixture 对比：close 容差 <0.01，volume 同口径不转换。
        let sina_close = 4063.064_f64;
        let sina_volume = 25_676_381_500.0_f64;
        assert!((last.close - sina_close).abs() < 0.01);
        assert!((last.volume - sina_volume).abs() < 1e-3);
    }

    #[test]
    fn parse_csindex_kline_skips_bad_rows_and_last_duplicate_wins() {
        let payload = serde_json::json!({"data": [
            {"tradeDate":"20260231","close":1.0,"tradingVol":1.0},
            {"tradeDate":"2026-11-25","close":0.0,"tradingVol":1.0},
            {"tradeDate":"2026-11-25","close":2.0},
            {"tradeDate":"2026-11-26","close":3.0,"tradingVol":10.0},
            {"tradeDate":"2026-11-26","close":4.0,"tradingVol":20.0}
        ]}).to_string();
        let rows = parse_csindex_kline_payload(&payload, 0).expect("保留有效日");
        assert_eq!(rows.len(), 1, "bad date/close/volume 行跳过");
        assert_eq!(rows[0].date, "2026-11-26");
        assert_eq!(rows[0].close, 4.0, "重复日期后出现行覆盖前行");
        assert_eq!(rows[0].volume, 20.0);

        let trimmed = parse_csindex_kline_payload(
            &serde_json::json!({"data":[
                {"tradeDate":"20261124","close":1.0,"tradingVol":1.0},
                {"tradeDate":"20261125","close":2.0,"tradingVol":2.0},
                {"tradeDate":"20261126","close":3.0,"tradingVol":3.0}
            ]}).to_string(),
            2,
        )
        .unwrap();
        assert_eq!(trimmed.iter().map(|p| p.close).collect::<Vec<_>>(), vec![2.0, 3.0]);
    }

    #[test]
    fn parse_csindex_kline_rejects_empty_or_invalid_payload() {
        assert!(parse_csindex_kline_payload(r#"{"data":[]}"#, 0).is_err());
        assert!(parse_csindex_kline_payload(r#"{"data":[{"tradeDate":"2026-11-25","close":0,"tradingVol":1}]}"#, 0).is_err());
        assert!(parse_csindex_kline_payload(r#"{"msg":"bad"}"#, 0).is_err());
    }

    #[test]
    fn old_index_point_cache_still_deserializes() {
        let old = r#"{"date":"2026-11-25","close":3898.24,"volume":18177348700}"#;
        let point: IndexPoint = serde_json::from_str(old).expect("旧缓存必须兼容");
        assert_eq!(point.close, 3898.24);
        assert_eq!(point.open, None);
        assert_eq!(point.amount_yi, None);
        assert_eq!(point.provider, None);
    }

    #[test]
    fn csindex_code_validation_accepts_h30269_and_rejects_injection() {
        for code in ["000300", "000905", "000688", "H30269"] {
            assert!(valid_csindex_code(code), "{code} 应合法");
        }
        for code in ["", "../000300", "H30269?x=1", "H30269/", "000300 000905"] {
            assert!(!valid_csindex_code(code), "{code} 应拒绝");
        }
    }

    #[test]
    fn csindex_coverage_is_exact_and_excludes_other_indices_and_etfs() {
        for symbol in ["sh000001", "sh000016", "sh000300", "sh000905"] {
            assert!(csindex_index_code(symbol).is_some(), "{symbol} 应覆盖");
        }
        for symbol in ["sz399673", "sz399006", "sh510300", "sh600000", "sz000001"] {
            assert!(csindex_index_code(symbol).is_none(), "{symbol} 不在 CSIndex 日线覆盖内");
        }
    }

    #[test]
    fn kline_chain_records_real_provider_and_fallback_reason() {
        fn one(close: f64) -> Vec<IndexPoint> {
            vec![IndexPoint { date: "2026-11-25".into(), close, volume: 1.0, ..Default::default() }]
        }
        let primary = run_kline_chain(vec![(
            "csindex",
            Box::new(|| Ok(one(1.0))),
        )])
        .unwrap();
        assert_eq!(primary[0].provider.as_deref(), Some("csindex"));
        assert!(primary[0].fallback_reason.is_none());

        let second = run_kline_chain(vec![
            ("csindex", Box::new(|| Err(anyhow!("cs down")))),
            ("sina", Box::new(|| Ok(one(2.0)))),
        ])
        .unwrap();
        assert_eq!(second[0].provider.as_deref(), Some("sina"));
        let reason = second[0].fallback_reason.as_deref().unwrap_or("");
        assert!(reason.contains("csindex"), "{reason}");

        let third = run_kline_chain(vec![
            ("csindex", Box::new(|| Err(anyhow!("cs down")))),
            ("sina", Box::new(|| Err(anyhow!("sina down")))),
            ("tencent", Box::new(|| Ok(one(3.0)))),
        ])
        .unwrap();
        assert_eq!(third[0].provider.as_deref(), Some("tencent"));
        let reason = third[0].fallback_reason.as_deref().unwrap_or("");
        assert!(reason.contains("csindex") && reason.contains("sina"), "{reason}");

        let none = run_kline_chain(vec![
            ("csindex", Box::new(|| Err(anyhow!("cs down")))),
            ("sina", Box::new(|| Err(anyhow!("sina down")))),
            ("tencent", Box::new(|| Err(anyhow!("tencent down")))),
        ]);
        assert!(none.is_err());
    }

    #[test]
    fn target_day_skips_weekends_when_the_calendar_does_not_cover_the_year() {
        use crate::core::trading_calendar::{is_weekend, TradingCalendar};
        let empty = TradingCalendar::default();
        // 2027-01-02 是周六；日历未覆盖该年份时不得把周末当成目标交易日。
        let saturday = chrono::NaiveDate::from_ymd_opt(2027, 1, 2).unwrap();
        let target = target_trading_day(&empty, saturday, true);
        assert!(!is_weekend(target), "未知日历不得把周末当成目标日：{target}");
        assert_eq!(target, chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap());
    }

    #[test]
    fn target_trading_day_uses_calendar_and_falls_back_to_as_of() {
        use crate::core::trading_calendar::TradingCalendar;
        let empty = TradingCalendar::default();
        let as_of = chrono::NaiveDate::from_ymd_opt(2026, 12, 5).unwrap();
        assert_eq!(
            target_trading_day(&empty, as_of, true),
            chrono::NaiveDate::from_ymd_opt(2026, 12, 4).unwrap(),
            "无日历时回退到最近工作日（2026-12-05 是周六）"
        );

        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("kline-target-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let calendar = TradingCalendar::load(&dir, 2026);
        let friday = chrono::NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        assert_eq!(target_trading_day(&calendar, friday, true), friday);
        assert_eq!(
            target_trading_day(&calendar, friday, false),
            chrono::NaiveDate::from_ymd_opt(2026, 12, 3).unwrap()
        );
        assert_eq!(
            target_trading_day(
                &calendar,
                chrono::NaiveDate::from_ymd_opt(2026, 12, 5).unwrap(),
                true
            ),
            friday
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn kline_point(date: &str, close: f64, volume: f64) -> IndexPoint {
        IndexPoint {
            date: date.into(),
            close,
            volume,
            ..Default::default()
        }
    }

    #[test]
    fn kline_chain_requires_complete_target_row_and_uses_fallback() {
        let target = chrono::NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let missing_volume = run_kline_chain_at(
            vec![
                (
                    "csindex",
                    Box::new(|| {
                        Ok(vec![kline_point("2026-12-02", 1.0, 0.0)])
                    }),
                ),
                (
                    "sina",
                    Box::new(|| {
                        Ok(vec![kline_point("2026-12-02", 2.0, 10.0)])
                    }),
                ),
            ],
            Some(target),
            1,
        )
        .unwrap();
        assert_eq!(missing_volume[0].provider.as_deref(), Some("sina"));
        assert!(missing_volume[0]
            .fallback_reason
            .as_deref()
            .unwrap_or("")
            .contains("KLINE_INCOMPLETE"));

        let lagging = run_kline_chain_at(
            vec![
                (
                    "csindex",
                    Box::new(|| Ok(vec![kline_point("2026-12-01", 1.0, 10.0)])),
                ),
                (
                    "sina",
                    Box::new(|| Ok(vec![kline_point("2026-12-02", 2.0, 10.0)])),
                ),
            ],
            Some(target),
            1,
        )
        .unwrap();
        assert_eq!(lagging[0].provider.as_deref(), Some("sina"));

        let closest = run_kline_chain_at(
            vec![
                (
                    "csindex",
                    Box::new(|| Ok(vec![kline_point("2026-12-01", 1.0, 10.0)])),
                ),
                (
                    "sina",
                    Box::new(|| Ok(vec![kline_point("2026-12-02", 2.0, 10.0)])),
                ),
            ],
            Some(chrono::NaiveDate::from_ymd_opt(2026, 12, 3).unwrap()),
            1,
        )
        .unwrap();
        assert_eq!(closest[0].provider.as_deref(), Some("sina"));
        assert!(closest[0]
            .fallback_reason
            .as_deref()
            .unwrap_or("")
            .starts_with("KLINE_INCOMPLETE:"));
    }

    #[test]
    fn kline_chain_truncates_rows_after_target_and_is_not_lagging() {
        let target = chrono::NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let points = run_kline_chain_at(
            vec![(
                "sina",
                Box::new(|| {
                    Ok(vec![
                        kline_point("2026-12-01", 1.0, 10.0),
                        kline_point("2026-12-02", 2.0, 10.0),
                        // 盘中未完成的当日 K 线：不得当作末行，也不得判 lagging。
                        kline_point("2026-12-03", 3.0, 5.0),
                    ])
                }),
            )],
            Some(target),
            1,
        )
        .unwrap();
        assert_eq!(points.len(), 2, "目标日之后的行必须被截断");
        assert_eq!(points.last().unwrap().date, "2026-12-02");
        assert!(
            points.last().unwrap().fallback_reason.is_none(),
            "盘中行不算不完整：{:?}",
            points.last().unwrap().fallback_reason
        );
    }

    #[test]
    fn short_primary_does_not_block_longer_fallback() {
        let target = chrono::NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let points = run_kline_chain_at(
            vec![
                (
                    "sina",
                    Box::new(|| Ok(vec![kline_point("2026-12-02", 1.0, 10.0)])),
                ),
                (
                    "tencent",
                    Box::new(|| {
                        Ok(vec![
                            kline_point("2026-11-30", 1.0, 10.0),
                            kline_point("2026-12-01", 1.5, 10.0),
                            kline_point("2026-12-02", 2.0, 10.0),
                        ])
                    }),
                ),
            ],
            Some(target),
            3,
        )
        .unwrap();
        assert_eq!(points.len(), 3, "更长的备源必须胜出");
        assert_eq!(points.last().unwrap().provider.as_deref(), Some("tencent"));
    }

    #[test]
    fn history_gets_target_but_quote_snapshot_does_not() {
        assert!(
            kline_target_for(1).is_none(),
            "1 根日线的报价快照要最新价（含盘中），不能套目标日"
        );
        assert!(kline_target_for(250).is_some(), "历史序列必须套目标日");
    }

    #[test]
    fn validated_cache_refetches_when_cached_value_is_rejected() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("cache-validated-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let key = "kline_validated_probe";
        let file = dir.join(format!("{}_{}.json", sanitize_key(key), today_yyyymmdd()));
        std::fs::write(&file, "[1]").unwrap();

        let mut fetched = false;
        let out: Cached<Vec<i32>> = cached_json_in_validated(
            &dir,
            key,
            || {
                fetched = true;
                Ok(vec![1, 2])
            },
            false,
            &|v: &Vec<i32>| v.len() > 1,
            None,
        )
        .unwrap();
        assert!(fetched, "被拒绝的缓存命中必须触发重新抓取");
        assert_eq!(out.value, vec![1, 2]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejected_cache_within_retry_window_is_served_stale_without_refetch() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("cache-ttl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let key = "kline_ttl_probe";
        let file = dir.join(format!("{}_{}.json", sanitize_key(key), today_yyyymmdd()));
        std::fs::write(&file, "[1]").unwrap();

        let mut fetched = false;
        let out: Cached<Vec<i32>> = cached_json_in_validated(
            &dir,
            key,
            || {
                fetched = true;
                Ok(vec![1, 2])
            },
            false,
            &|v: &Vec<i32>| v.len() > 1,
            Some(std::time::Duration::from_secs(3600)),
        )
        .unwrap();
        assert!(!fetched, "重试窗口内不得重复抓取");
        assert!(out.stale, "未通过校验的缓存必须标 stale");
        assert_eq!(out.value, vec![1]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn short_history_does_not_fake_long_window_percentiles() {
        let short: Vec<f64> = (0..119).map(|i| i as f64).collect();
        assert_eq!(percentile_last_window(&short, 120), None);
        let full: Vec<f64> = (0..120).map(|i| i as f64).collect();
        // 统一为 valuation::percentile_rank 中位并列公式 (below + 0.5 * equal) / n。
        assert_eq!(percentile_last_window(&full, 120), Some(119.5 / 120.0));
        assert_eq!(percentile_last_window(&[1.0], 0), None);
    }

    #[test]
    fn percentile_last_matches_midpoint_tie_rank() {
        assert_eq!(percentile_last(&[]), 0.0);
        assert!((percentile_last(&[2.0, 2.0, 2.0, 2.0]) - 0.5).abs() < 1e-12);
        assert!((percentile_last(&[1.0, 2.0, 3.0, 3.0]) - 0.75).abs() < 1e-12);
        assert!((percentile_last(&[1.0, 2.0, 3.0, 4.0]) - 0.875).abs() < 1e-12);
        assert!((percentile_last(&[1.0, 2.0, 2.0, 3.0, 2.0]) - 0.5).abs() < 1e-12);
        let sample = [1.5, 2.0, 2.0, 4.0, 3.0, 2.0];
        assert!(
            (percentile_last(&sample) - valuation::percentile_rank(&sample, 2.0)).abs() < 1e-12
        );
    }

    #[test]
    fn indicator_date_cell_rejects_non_finite_float() {
        assert_eq!(
            indicator_date_cell(Some(&calamine::Data::Float(20261118.0))),
            Some("20261118".to_string())
        );
        assert_eq!(
            indicator_date_cell(Some(&calamine::Data::Int(20261118))),
            Some("20261118".to_string())
        );
        assert_eq!(indicator_date_cell(Some(&calamine::Data::Float(f64::NAN))), None);
        assert_eq!(
            indicator_date_cell(Some(&calamine::Data::Float(f64::INFINITY))),
            None
        );
        assert_eq!(cell_f64(&calamine::Data::Float(f64::NAN)), None);
        assert_eq!(cell_f64(&calamine::Data::Float(f64::INFINITY)), None);
    }

    #[test]
    fn fetch_thread_join_catches_worker_panic() {
        let (res, breadth): (Result<i32>, BreadthOutcome) = std::thread::scope(|s| {
            let h1 = s.spawn(|| -> Result<i32> { panic!("boom-worker") });
            let h2 = s.spawn(|| -> BreadthOutcome { panic!("boom-breadth") });
            (join_fetch_result(h1, "测试源"), join_breadth_result(h2))
        });
        let msg = format!("{:#}", res.expect_err("线程 panic 必须转为 Err"));
        assert!(msg.contains("测试源") && msg.contains("boom-worker"), "{msg}");
        assert!(breadth.breadth.is_none());
        assert!(breadth.error.contains("boom-breadth"), "{}", breadth.error);
    }

    #[test]
    fn kline_source_status_uses_provider_and_stale_reason() {
        let mut points = vec![IndexPoint {
            date: "2026-11-25".into(),
            close: 1.0,
            volume: 1.0,
            provider: Some("csindex".into()),
            ..Default::default()
        }];
        let fresh = Cached::plain_online(vec![]);
        let status = kline_source_status("k", "指数日线", &points, &fresh);
        assert_eq!(status.source, "中证/CSIndex");
        assert_eq!(status.reason, "OK");
        assert_eq!(status.data_date, "2026-11-25");

        points[0].provider = Some("tencent".into());
        points[0].fallback_reason = Some("csindex: down；sina: down".into());
        let status = kline_source_status("k", "指数日线", &points, &fresh);
        assert_eq!(status.source, "腾讯K线");
        assert!(status.reason.contains("csindex"));

        let stale = Cached::cache_hit(vec![], true, Some("20261124".into()));
        let status = kline_source_status("k", "指数日线", &points, &stale);
        assert_eq!(status.status, "stale");
        assert!(status.reason.starts_with("CACHE_FALLBACK"), "{}", status.reason);
        assert_eq!(status.cache_date.as_deref(), Some("2026-11-24"));
    }

    /// 中证 PE 返回 20261111，两融 DIM_DATE 带时间，均在展示前统一为 YYYY-MM-DD。
    #[test]
    fn normalize_date_handles_common_formats() {
        assert_eq!(normalize_date("20261111"), "2026-11-11");
        assert_eq!(normalize_date("2026-11-12 00:00:00"), "2026-11-12");
        assert_eq!(normalize_date("2026-11-11"), "2026-11-11");
        assert_eq!(normalize_date(""), "");
        assert_eq!(normalize_date("not-a-date"), "");
        assert_eq!(normalize_date("2026/11/11"), "2026-11-11");
        assert_eq!(normalize_date("2026-02-31"), "");
        assert_eq!(normalize_date("99999999"), "");
    }

    /// 乐咕页面已不再有“统计日期”，日期在 market-activity-time 的文本里。
    #[test]
    fn parse_legu_date_reads_market_activity_time() {
        let html = r#"<div class="market-activity-meta"><span class="market-activity-time">2026-11-13 15:00:00</span></div>"#;
        assert_eq!(parse_legu_date(html).as_deref(), Some("2026-11-13"));

        let missing = r#"<div class="market-activity-meta">上涨 1234 家</div>"#;
        assert_eq!(parse_legu_date(missing), None);
        assert_eq!(parse_legu_date(""), None);
    }


    /// A5：供应商当日 peg=0 不能被上游抹掉；估值层必须看到最新候选日不可用。
    #[test]
    fn pe_payload_keeps_latest_invalid_candidate() {
        use chrono::{Duration, NaiveDate};
        let eval = NaiveDate::from_ymd_opt(2026, 11, 18).unwrap();
        let start = eval - Duration::days(500);
        let mut rows = Vec::new();
        for i in 0..500 {
            let d = start + Duration::days(i);
            rows.push(serde_json::json!({
                "tradeDate": d.format("%Y-%m-%d").to_string(),
                "peg": 10.0
            }));
        }
        rows.push(serde_json::json!({"tradeDate": "2026-11-18", "peg": 0}));
        let payload = serde_json::json!({"data": rows}).to_string();
        let series = parse_csindex_pe_payload(&payload).expect("生产解析入口应成功");
        assert_eq!(series.last().map(|x| x.1), Some(-1.0));
        let pe = crate::core::valuation::pe_assess("000300", "沪深300", Some(&series), eval);
        assert_ne!(pe.status, crate::core::valuation::Status::Available);
        assert!(pe.reason.contains("LATEST_INVALID"), "reason={}", pe.reason);
        assert!(pe.pe.is_none(), "最新候选无效时当期 PE 必须为空");
    }

    /// A5：缺失/非数字同样保留日期；同日冲突仍按冲突处理。
    #[test]
    fn pe_payload_keeps_missing_and_conflict_evidence() {
        use chrono::NaiveDate;
        let eval = NaiveDate::from_ymd_opt(2026, 11, 18).unwrap();
        let start = eval - chrono::Duration::days(500);
        let mut rows = Vec::new();
        for i in 0..500 {
            let d = start + chrono::Duration::days(i);
            rows.push(serde_json::json!({
                "tradeDate": d.format("%Y-%m-%d").to_string(),
                "peg": 10.0
            }));
        }
        rows.push(serde_json::json!({"tradeDate": "2026-11-18", "peg": null}));
        let series = parse_csindex_pe_payload(&serde_json::json!({"data": rows}).to_string()).unwrap();
        let pe = crate::core::valuation::pe_assess("000300", "沪深300", Some(&series), eval);
        assert_ne!(pe.status, crate::core::valuation::Status::Available);
        assert!(pe.reason.contains("LATEST_INVALID"), "reason={}", pe.reason);

        let mut conflict_rows = Vec::new();
        for i in 0..500 {
            let d = start + chrono::Duration::days(i);
            conflict_rows.push(serde_json::json!({"tradeDate": d.format("%Y-%m-%d").to_string(), "peg": 10.0}));
        }
        conflict_rows.push(serde_json::json!({"tradeDate": "2026-11-17", "peg": 10.0}));
        conflict_rows.push(serde_json::json!({"tradeDate": "2026-11-18", "peg": 10.0}));
        conflict_rows.push(serde_json::json!({"tradeDate": "2026-11-18", "peg": 12.0}));
        let conflict = serde_json::json!({"data": conflict_rows}).to_string();
        let series = parse_csindex_pe_payload(&conflict).unwrap();
        let pe = crate::core::valuation::pe_assess("000300", "沪深300", Some(&series), eval);
        assert_ne!(pe.status, crate::core::valuation::Status::Available);
        assert!(pe.reason.contains("CONFLICT"), "reason={}", pe.reason);
    }

    /// A5：国债供应商日期必须先完整校验，Tgarbage 不能截成有效日期。
    #[test]
    fn bond_payload_rejects_truncated_bad_dates() {
        let payload = serde_json::json!({"result": {"data": [
            {"SOLAR_DATE": "2026-11-18Tgarbage", "EMM00166466": 2.5},
            {"SOLAR_DATE": "2026-11-17 00:00:00", "EMM00166466": 2.6}
        ]}}).to_string();
        let series = parse_bond10_payload(&payload).expect("应保留合法行");
        assert_eq!(series, vec![("20261117".to_string(), 2.6)]);
    }

    /// A5：国债最新日 null 不能抹掉候选；当期价差不可用，较早值只作历史参考。
    #[test]
    fn bond_latest_null_keeps_candidate_and_history_reference() {
        use chrono::NaiveDate;
        let eval = NaiveDate::from_ymd_opt(2026, 11, 21).unwrap();
        let bond = parse_bond10_payload(&serde_json::json!({"result": {"data": [
            {"SOLAR_DATE": "2026-11-20", "EMM00166466": 2.50},
            {"SOLAR_DATE": "2026-11-21", "EMM00166466": null}
        ]}}).to_string()).unwrap();
        assert_eq!(bond.last().map(|x| x.1), Some(-999.0));
        let div = vec![("20261120".to_string(), 3.0), ("20261121".to_string(), 3.0)];
        let s = crate::core::valuation::spread_assess(&div, &bond, eval, |a, b| a - b, 0.0, true, 100.0, "SPREAD_INPUT_MISSING", "股息率差");
        assert_ne!(s.status, crate::core::valuation::Status::Available);
        assert!(s.value.is_none(), "最新候选不可用时当期值必须为空");
        assert!(s.reason.contains("LATEST_INVALID"), "reason={}", s.reason);
        assert!((s.history_value.unwrap() - 0.5).abs() < 1e-9);
        assert_eq!(s.history_as_of.as_deref(), Some("2026-11-20"));
    }

    /// A5：同日国债冲突不按最后一条取胜；交换顺序结果一致。
    #[test]
    fn bond_same_day_conflict_is_unavailable_order_independent() {
        use chrono::NaiveDate;
        let eval = NaiveDate::from_ymd_opt(2026, 11, 21).unwrap();
        let rows_a = vec![
            serde_json::json!({"SOLAR_DATE": "2026-11-21", "EMM00166466": 2.50}),
            serde_json::json!({"SOLAR_DATE": "2026-11-21", "EMM00166466": 3.50}),
        ];
        let rows_b = vec![rows_a[1].clone(), rows_a[0].clone()];
        let mut got = Vec::new();
        for rows in [rows_a, rows_b] {
            let bond = parse_bond10_payload(&serde_json::json!({"result": {"data": rows}}).to_string()).unwrap();
            let div = vec![("20261121".to_string(), 3.0)];
            let s = crate::core::valuation::spread_assess(&div, &bond, eval, |a, b| a - b, 0.0, true, 100.0, "SPREAD_INPUT_MISSING", "股息率差");
            assert_ne!(s.status, crate::core::valuation::Status::Available);
            assert!(s.reason.contains("CONFLICT"), "reason={}", s.reason);
            got.push(s.value);
        }
        assert_eq!(got, vec![None, None]);
    }

    #[test]
    fn bond_display_rejects_future_out_of_range_duplicate_and_conflict() {
        let eval = "2026-11-21";
        let s = vec![
            ("2026-11-19".to_string(), 2.50),
            ("2026-11-20".to_string(), 2.50),
            ("2026-11-20".to_string(), 2.50),
            ("2026-11-21".to_string(), 51.0),
            ("2026-11-22".to_string(), 2.80),
        ];
        assert_eq!(bond_display(&s, eval), None, "最新候选 51% 越界不得回退到 11-20");
        let conflict = vec![
            ("2026-11-20".to_string(), 2.50),
            ("2026-11-20".to_string(), 3.50),
        ];
        assert_eq!(bond_display(&conflict, eval), None);
        let null = vec![
            ("2026-11-20".to_string(), 2.50),
            ("2026-11-21".to_string(), -999.0),
        ];
        assert_eq!(bond_display(&null, eval), None, "最新日 null 哨兵不得回退");
        let dup = vec![
            ("2026-11-20".to_string(), 2.50),
            ("2026-11-20".to_string(), 2.50),
        ];
        assert_eq!(bond_display(&dup, eval), Some(("2026-11-20".to_string(), 2.50)));
        let near_dup = vec![
            ("2026-11-20".to_string(), 2.50),
            ("2026-11-20".to_string(), 2.50000000001),
        ];
        assert_eq!(bond_display(&near_dup, eval), Some(("2026-11-20".to_string(), 2.50)));
        let near_dup2 = vec![
            ("2026-11-20".to_string(), 2.50),
            ("2026-11-20".to_string(), 2.5000000002),
        ];
        assert_eq!(bond_display(&near_dup2, eval), Some(("2026-11-20".to_string(), 2.50)));
        let future_only = vec![("2026-11-22".to_string(), 2.50)];
        assert_eq!(bond_display(&future_only, eval), None);
    }

    #[test]
    fn quote_single_flight_reuses_one_successful_result() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, Barrier};
        let key = format!("test-flight-{}", std::process::id());
        let count = Arc::new(AtomicUsize::new(0));
        let started = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        let c1 = count.clone();
        let s1 = started.clone();
        let r1 = release.clone();
        let k1 = key.clone();
        let first = std::thread::spawn(move || {
            quote_points_with(&k1, || {
                c1.fetch_add(1, Ordering::SeqCst);
                s1.wait();
                r1.wait();
                Ok(vec![IndexPoint { date: "2026-11-20".into(), close: 5.0, volume: 0.0, ..Default::default() }])
            })
        });
        started.wait();
        let c2 = count.clone();
        let k2 = key.clone();
        let second = std::thread::spawn(move || {
            quote_points_with(&k2, || {
                c2.fetch_add(1, Ordering::SeqCst);
                Ok(vec![IndexPoint { date: "2026-11-20".into(), close: 4.0, volume: 0.0, ..Default::default() }])
            })
        });
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(count.load(Ordering::SeqCst), 1, "第二个消费者不得再次抓取");
        release.wait();
        let a = first.join().unwrap().unwrap();
        let b = second.join().unwrap().unwrap();
        assert_eq!(a[0].close, 5.0);
        assert_eq!(b[0].close, 5.0, "等待者必须复用首个成功结果");
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn quote_single_flight_atomic_find_or_insert_race() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, Barrier};
        let key = format!("test-flight-race-{}", std::process::id());
        let count = Arc::new(AtomicUsize::new(0));
        let start = Arc::new(Barrier::new(3));
        let release = Arc::new(Barrier::new(2));
        let mut handles = Vec::new();
        for _ in 0..2 {
            let c = count.clone();
            let s = start.clone();
            let r = release.clone();
            let k = key.clone();
            handles.push(std::thread::spawn(move || {
                s.wait();
                quote_points_with(&k, || {
                    let n = c.fetch_add(1, Ordering::SeqCst);
                    r.wait();
                    let close = if n == 0 { 5.0 } else { 4.0 };
                    Ok(vec![IndexPoint { date: "2026-11-20".into(), close, volume: 0.0, ..Default::default() }])
                })
            }));
        }
        start.wait();
        std::thread::sleep(std::time::Duration::from_millis(100));
        release.wait();
        let a = handles.remove(0).join().unwrap().unwrap();
        let b = handles.remove(0).join().unwrap().unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 1, "冷缓存同键只能抓取一次");
        assert_eq!(a[0].close, 5.0);
        assert_eq!(b[0].close, 5.0, "同一次刷新两端必须复用 5 元");
    }
    /// 旧缓存里的 MarginInfo 没有 as_of/missing_fields，反序列化必须继续可用。
    #[test]
    fn margin_info_old_cache_without_as_of_still_loads() {
        let old = serde_json::json!({
            "rzye_yi": 20.0,
            "pct_float": 2.5,
            "chg20": 0.25,
            "net_buy_10d_yi": -15.0,
        });
        let info: MarginInfo = serde_json::from_value(old).expect("旧缓存应可反序列化");
        assert_eq!(info.as_of, "");
        assert_eq!(info.rzye_yi, Some(20.0));
        assert_eq!(info.pct_float, Some(2.5));
        assert_eq!(info.chg20, Some(0.25));
        assert_eq!(info.net_buy_10d_yi, Some(-15.0));
        assert!(info.missing_fields.is_empty());
    }

    /// P0.2：缺失字段 None + missing_fields；0 对 rzye/pct 视为缺失，net_buy 的真 0 保留。
    #[test]
    fn parse_margin_marks_missing_fields_without_zero_fallback() {
        let partial = serde_json::json!({
            "result": { "data": [
                { "RZYE": 1.2e12, "RZYEZB": 0.0, "RZJME10D": 0.0, "DIM_DATE": "2026-11-25" }
            ]}
        });
        let m = parse_margin(&partial).expect("应可解析");
        assert!(m.rzye_yi.unwrap() > 0.0);
        assert_eq!(m.pct_float, None, "RZYEZB=0 视为缺失");
        assert_eq!(m.chg20, None, "不足 21 行不得回填 0");
        assert_eq!(m.net_buy_10d_yi, Some(0.0), "净买入真 0 是事实");
        assert!(m.missing_fields.contains(&"pct_float".to_string()));
        assert!(m.missing_fields.contains(&"chg20".to_string()));
        assert!(!m.missing_fields.contains(&"net_buy_10d_yi".to_string()));
        assert_eq!(m.as_of, "2026-11-25");
        assert!(!m.missing_fields.contains(&"as_of".to_string()));

        let all_missing = serde_json::json!({
            "result": { "data": [ { "RZYE": 0.0, "RZYEZB": -1.0, "DIM_DATE": "" } ]}
        });
        let m2 = parse_margin(&all_missing).expect("应可解析");
        assert_eq!(m2.rzye_yi, None);
        assert_eq!(m2.pct_float, None);
        assert_eq!(m2.chg20, None);
        assert_eq!(m2.net_buy_10d_yi, None);
        for key in ["rzye_yi", "pct_float", "chg20", "net_buy_10d_yi"] {
            assert!(m2.missing_fields.iter().any(|x| x == key), "缺 {key}");
        }
        assert_eq!(m2.as_of, "");
    }

    /// P0.2：第 21 行 RZYE 无效/缺失 → chg20 None + missing，不得用当前值算成 0。
    #[test]
    fn parse_margin_chg20_requires_valid_21st_row() {
        let mut rows = Vec::new();
        for i in 0..21 {
            let rzye = if i == 20 { 0.0 } else { 100.0 + (20 - i) as f64 };
            rows.push(serde_json::json!({
                "RZYE": rzye * 1e8,
                "RZYEZB": 2.5,
                "RZJME10D": -1.5e8,
                "DIM_DATE": "2026-11-25",
            }));
        }
        let v = serde_json::json!({ "result": { "data": rows } });
        let m = parse_margin(&v).expect("应可解析");
        assert_eq!(m.chg20, None);
        assert!(m.missing_fields.contains(&"chg20".to_string()));

        let mut rows_ok = Vec::new();
        for i in 0..21 {
            let rzye = if i == 20 { 100.0 } else { 110.0 };
            rows_ok.push(serde_json::json!({ "RZYE": rzye * 1e8, "RZYEZB": 2.5, "RZJME10D": 0.0, "DIM_DATE": "2026-11-25" }));
        }
        let m_ok = parse_margin(&serde_json::json!({ "result": { "data": rows_ok } })).unwrap();
        let chg = m_ok.chg20.expect("21 行有效应计算 chg20");
        assert!((chg - 0.1).abs() < 1e-9);
        assert!(!m_ok.missing_fields.contains(&"chg20".to_string()));
    }

    fn p16_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("p16-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn p16_cached<T>(value: T) -> Cached<T> {
        Cached::plain_online(value)
    }

    fn p16_points(dates: &[&str], close: f64, volume: f64) -> Vec<IndexPoint> {
        dates
            .iter()
            .map(|date| IndexPoint {
                date: (*date).into(),
                close,
                volume,
                ..Default::default()
            })
            .collect()
    }

    /// 120 日窗口完整、最后一天为 2026-11-27 的量能序列。
    fn p16_long_points(n: usize, close: f64, volume: f64) -> Vec<IndexPoint> {
        let end = chrono::NaiveDate::from_ymd_opt(2026, 11, 27).unwrap();
        (0..n)
            .map(|i| {
                let date = end - chrono::Duration::days((n - 1 - i) as i64);
                IndexPoint {
                    date: date.format("%Y-%m-%d").to_string(),
                    close,
                    volume,
                    ..Default::default()
                }
            })
            .collect()
    }

    fn p16_breadth(date: &str) -> Breadth {
        Breadth {
            adv: 3000,
            dec: 1000,
            flat: 100,
            date: date.into(),
        }
    }

    fn p16_online_all() -> OnlineMarketData {
        let dates = ["2026-11-26", "2026-11-27"];
        let hs300 = p16_cached(p16_points(&dates, 4063.0, 100.0));
        let sh_index = p16_cached(p16_long_points(120, 3606.0, 120.0));
        let quotes = p16_cached(vec![
            SinaQuote { name: "沪深300".into(), price: Some(4063.0), pct: Some(1.0), amount_wan: Some(100.0) },
            SinaQuote { name: "上证指数".into(), price: Some(3606.0), pct: Some(0.5), amount_wan: Some(100.0) },
            SinaQuote { name: "深证成指".into(), price: Some(12000.0), pct: Some(0.8), amount_wan: Some(100.0) },
        ]);
        let valuations = VALUATION_SYMBOLS[1..]
            .iter()
            .map(|_| Ok(p16_cached(p16_points(&dates, 100.0, 10.0))))
            .collect();
        let pe_results = [("000300", "沪深300"), ("000905", "中证500"), ("000016", "上证50")]
            .iter()
            .map(|(code, _)| {
                (
                    *code,
                    Ok(p16_cached(vec![
                        ("20261126".to_string(), 12.0),
                        ("20261127".to_string(), 12.1),
                    ])),
                )
            })
            .collect();
        let bond = Ok(p16_cached(vec![
            ("20261126".to_string(), 1.59),
            ("20261127".to_string(), 1.60),
        ]));
        let margin = Ok(p16_cached(MarginInfo {
            rzye_yi: Some(20_000.0),
            pct_float: Some(2.5),
            chg20: Some(0.01),
            net_buy_10d_yi: Some(1.0),
            as_of: "2026-11-27".into(),
            missing_fields: vec![],
        }));
        let dividend = Ok(p16_cached(vec![
            ("20261126".to_string(), 3.0, 3.0),
            ("20261127".to_string(), 3.1, 3.1),
        ]));
        let etf = Ok(p16_cached(p16_points(&dates, 4.0, 1000.0)));
        let spread_a = Ok(p16_cached(p16_points(&dates, 2800.0, 10.0)));
        let spread_b = Ok(p16_cached(p16_points(&dates, 1800.0, 10.0)));
        OnlineMarketData {
            hs300_result: Ok(hs300),
            quotes_result: Ok(quotes),
            breadth_result: BreadthOutcome {
                breadth: Some(p16_breadth("2026-11-27")),
                source: "东财".into(),
                stale: false,
                cache_date: None,
                error: String::new(),
                origin: DataOrigin::Online,
            },
            sh_index_result: Ok(sh_index),
            valuation_fetches: valuations,
            pe_results,
            bond_result: bond,
            margin_result: margin,
            ah_premium_result: Err(anyhow!("offline fixture")),
            dividend_result: dividend,
            etf_result: etf,
            spread_a_result: spread_a,
            spread_b_result: spread_b,
        }
    }

    fn p16_pack_row(dataset: &str, symbol: &str, date: &str, source: &str, data: Value) -> crate::core::pack::PackRow {
        crate::core::pack::PackRow {
            dataset: dataset.into(),
            symbol: symbol.into(),
            date: date.into(),
            source: source.into(),
            as_of: "2026-11-27".into(),
            stale: false,
            reason: None,
            data: data.as_object().cloned().unwrap_or_default(),
        }
    }

    fn p16_build_pack(data_dir: &std::path::Path) -> crate::core::pack::PackManifest {
        let file = |dataset: &str, symbol: &str, source: &str, rows| crate::core::pack::PackFileInput {
            dataset: dataset.into(),
            symbol: symbol.into(),
            source: source.into(),
            provider: Some(source.into()),
            fallback_reason: None,
            // fixture 模拟真实构建路径：Bond10 写入前做过同日冲突检测。
            conflict_checked: dataset == "Bond10",
            rows,
        };
        let mut files = Vec::new();
        for (symbol, close) in [("sh000001", 3606.0), ("sh000016", 2800.0), ("sh000300", 4063.0), ("sh000905", 6300.0)] {
            let rows = if symbol == "sh000001" {
                p16_long_points(120, close, 120.0)
                    .into_iter()
                    .map(|p| {
                        p16_pack_row(
                            "IndexDaily",
                            symbol,
                            &p.date,
                            "csindex",
                            serde_json::json!({"close": p.close, "volume": p.volume}),
                        )
                    })
                    .collect()
            } else {
                vec![
                    p16_pack_row("IndexDaily", symbol, "2026-11-26", "csindex", serde_json::json!({"close": close - 1.0, "volume": 100.0})),
                    p16_pack_row("IndexDaily", symbol, "2026-11-27", "csindex", serde_json::json!({"close": close, "volume": 120.0})),
                ]
            };
            files.push(file(
                "IndexDaily",
                symbol,
                if symbol == "sh000300" { "sina" } else { "csindex" },
                rows,
            ));
        }
        files.push(file("EtfDaily", "510300", "sina", vec![
            p16_pack_row("EtfDaily", "510300", "2026-11-27", "sina", serde_json::json!({"close": 4.0, "volume": 1000.0})),
        ]));
        files.push(file("Bond10", "10y", "eastmoney", vec![
            p16_pack_row("Bond10", "10y", "2026-11-27", "eastmoney", serde_json::json!({"yield": 1.60})),
        ]));
        files.push(file("Breadth", "cn", "eastmoney", vec![
            p16_pack_row("Breadth", "cn", "2026-11-27", "eastmoney", serde_json::json!({"adv": 3000, "dec": 1000, "flat": 100})),
        ]));
        files.push(file("Margin", "cn", "eastmoney", vec![
            p16_pack_row("Margin", "cn", "2026-11-27", "eastmoney", serde_json::json!({"rzye_yi": 20000.0, "as_of": "2026-11-27"})),
        ]));
        crate::core::pack::build_pack(
            data_dir,
            &crate::core::pack::PackBuildSpec {
                as_of: "2026-11-27".into(),
                scope: "market".into(),
                parent: None,
                files,
                gaps: vec![],
            },
        )
        .expect("fixture pack 应构建")
    }

    #[test]
    fn pack_bond_rejects_same_day_conflict_on_offline_load() {
        let data = p16_dir("bond-conflict-pack");
        p16_build_pack(&data);
        let mut loaded = crate::core::pack::load_current(&data).unwrap();
        let path = loaded
            .manifest
            .files
            .iter()
            .find(|f| f.dataset == "Bond10")
            .expect("Bond10 fixture")
            .path
            .clone();
        let rows = loaded.files.get_mut(&path).expect("Bond10 rows");
        let mut conflict = rows[0].clone();
        conflict.data.insert("yield".into(), serde_json::json!(1.70));
        rows.push(conflict);
        assert!(
            pack_bond(&loaded).is_none(),
            "离线 Pack 同日冲突不得当作有效序列"
        );

        let rows = loaded.files.get_mut(&path).expect("Bond10 rows");
        rows.pop();
        let same = rows[0].clone();
        rows.push(same);
        assert!(
            pack_bond(&loaded).is_some(),
            "同日同值重复不应误报冲突"
        );
    }

    #[test]
    fn pack_bond_requires_the_conflict_check_marker() {
        let data = p16_dir("bond-unverified-pack");
        p16_build_pack(&data);
        let mut loaded = crate::core::pack::load_current(&data).unwrap();
        let index = loaded
            .manifest
            .files
            .iter()
            .position(|f| f.dataset == "Bond10")
            .expect("Bond10 fixture");

        // 旧 Pack：构建时没有同日冲突检测，折叠后的值不可信。
        loaded.manifest.files[index].conflict_checked = None;
        assert!(
            pack_bond(&loaded).is_none(),
            "未标记冲突检测的旧 Pack 不得当作有效国债序列"
        );

        loaded.manifest.files[index].conflict_checked = Some(false);
        assert!(
            pack_bond(&loaded).is_none(),
            "显式标记为未检测的 Pack 同样不可用"
        );

        loaded.manifest.files[index].conflict_checked = Some(true);
        assert!(
            pack_bond(&loaded).is_some(),
            "标记已检测的 Pack 应正常读取"
        );
    }

    #[test]
    fn breadth_full_zero_with_date_is_missing_and_not_cached() {
        let dir = p16_dir("breadth-zero-date");
        let outcome = breadth_with_cache_in(&dir, || {
            Ok((
                Breadth {
                    adv: 0,
                    dec: 0,
                    flat: 0,
                    date: "2026-11-25".into(),
                },
                "乐咕".into(),
            ))
        });
        assert!(outcome.breadth.is_none(), "全零带日期也不得 available");
        assert!(outcome.error.contains("BREADTH_ALL_ZERO"), "{}", outcome.error);
        assert!(
            !dir.join("cache")
                .read_dir()
                .map(|mut entries| entries.any(|e| e
                    .map(|e| e.file_name().to_string_lossy().starts_with("breadth_"))
                    .unwrap_or(false)))
                .unwrap_or(false),
            "全零不得写入 breadth 缓存"
        );
        assert!(breadth_counts_ok(&Breadth {
            adv: 0,
            dec: 5,
            flat: 1,
            date: "2026-11-25".into()
        }));
    }

    #[test]
    fn breadth_cache_full_zero_is_skipped() {
        let dir = p16_dir("breadth-zero-cache");
        let cache = dir.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let payload = serde_json::json!({
            "breadth": {"adv":0,"dec":0,"flat":0,"date":"2026-11-25"},
            "source": "乐咕"
        });
        std::fs::write(
            cache.join("breadth_20261125.json"),
            payload.to_string(),
        )
        .unwrap();
        let outcome = breadth_with_cache_in(&cache, || Err(anyhow!("online down")));
        assert!(outcome.breadth.is_none());
    }

    #[test]
    fn hs300_missing_pct_and_partial_amount_stay_missing() {
        let data = p16_dir("quote-fields-missing");
        let mut online = p16_online_all();
        online.quotes_result = Ok(p16_cached(vec![
            SinaQuote {
                name: "沪深300".into(),
                price: Some(4063.0),
                pct: None,
                amount_wan: Some(100.0),
            },
            SinaQuote {
                name: "上证指数".into(),
                price: Some(3606.0),
                pct: Some(0.5),
                amount_wan: None,
            },
            SinaQuote {
                name: "深证成指".into(),
                price: Some(12000.0),
                pct: Some(0.8),
                amount_wan: Some(100.0),
            },
        ]));
        let snap = assemble_market(online, &data).unwrap();
        assert!(snap.pct_missing, "沪深300 缺涨跌字段必须 missing");
        assert!(snap.amount_missing, "成交额单字段缺失必须 missing");
        assert!((snap.amount_yi - 0.01).abs() < 1e-9, "只累计有值的一侧");
        assert!(
            !snap.indices.iter().any(|index| index.name == "沪深300"),
            "缺涨跌幅不得伪造 0 进入指数快照"
        );
    }

    #[test]
    fn zero_or_lagging_volume_marks_volume_missing() {
        let data = p16_dir("volume-zero");
        let mut online = p16_online_all();
        let mut points = p16_long_points(120, 3606.0, 120.0);
        points.last_mut().unwrap().volume = 0.0;
        online.sh_index_result = Ok(p16_cached(points));
        let snap = assemble_market(online, &data).unwrap();
        assert!(snap.vol_missing);
        assert_eq!(snap.vol_reason, "VOLUME_INVALID");
        assert_eq!(snap.vol_pct, 0.0);

        let data = p16_dir("volume-old-zero");
        let mut online = p16_online_all();
        let mut points = p16_long_points(130, 3606.0, 120.0);
        // 窗口外的历史休市占位行不参与 120 日分位，不应让当前量能缺失。
        points[0].volume = 0.0;
        online.sh_index_result = Ok(p16_cached(points));
        let snap = assemble_market(online, &data).unwrap();
        assert!(!snap.vol_missing, "{}", snap.vol_reason);
        assert_eq!(snap.vol_reason, "");

        let data = p16_dir("volume-lagging");
        let mut online = p16_online_all();
        let mut points = p16_long_points(120, 3606.0, 120.0);
        points.last_mut().unwrap().date = "2026-11-26".into();
        online.sh_index_result = Ok(p16_cached(points));
        let snap = assemble_market(online, &data).unwrap();
        assert!(snap.vol_missing);
        assert_eq!(snap.vol_reason, "VOLUME_LAGGING");
    }

    #[test]
    fn sina_quote_bad_numbers_stay_none_not_zero() {
        let text = r#"var hq_str_s_sh000300="沪深300,abc,1,0.5,100,NaN";
var hq_str_s_sh000001="上证指数,3606.0,1,0.5,100,100.0";"#;
        let quotes = parse_sina_quotes_text(text);
        assert_eq!(quotes.len(), 2);
        assert_eq!(quotes[0].name, "沪深300");
        assert!(quotes[0].price.is_none());
        assert_eq!(quotes[0].pct, Some(0.5));
        assert!(quotes[0].amount_wan.is_none());
        assert_eq!(quotes[1].price, Some(3606.0));
        assert_eq!(quotes[1].amount_wan, Some(100.0));
    }

    #[test]
    fn snapshot_breadth_full_zero_is_missing_even_with_date() {
        let data = p16_dir("breadth-zero-snapshot");
        let mut online = p16_online_all();
        online.breadth_result = BreadthOutcome {
            breadth: Some(Breadth {
                adv: 0,
                dec: 0,
                flat: 0,
                date: "2026-11-27".into(),
            }),
            source: "乐咕".into(),
            stale: false,
            cache_date: None,
            error: String::new(),
            origin: DataOrigin::Online,
        };
        let snap = assemble_market(online, &data).unwrap();
        assert!(snap.breadth_missing);
        assert_eq!(snap.breadth_reason, "BREADTH_ALL_ZERO");
        assert!(snap.temperature_missing);
    }

    #[test]
    fn p16_online_all_success_is_online() {
        let data = p16_dir("online");
        let snap = assemble_market(p16_online_all(), &data).unwrap();
        assert_eq!(snap.data_mode, "online");
        assert!(snap.pack_id.is_none());
        assert!(snap.sources.iter().filter(|s| s.status != "missing").all(|s| s.origin == "online"));
        assert_eq!(snap.core_date, "2026-11-27");
        assert!(!snap.temperature_missing);
    }

    #[test]
    fn p16_required_failure_uses_pack_and_marks_mixed() {
        let data = p16_dir("required-pack");
        p16_build_pack(&data);
        let mut online = p16_online_all();
        online.hs300_result = Err(anyhow!("hs300 down"));
        let snap = assemble_market(online, &data).unwrap();
        assert_eq!(snap.data_mode, "mixed");
        assert!(snap.pack_id.is_some());
        assert_eq!(snap.pack_as_of.as_deref(), Some("2026-11-27"));
        assert_eq!(snap.core_date, "2026-11-27");
        assert!(snap.price_stale);
        let hs300 = snap.sources.iter().find(|s| s.key == "kline_sh000300_2500").unwrap();
        assert_eq!(hs300.origin, "pack");
        assert_eq!(hs300.source, "本地 Pack");
        assert_eq!(hs300.status, "stale");
    }

    #[test]
    fn p16_required_failure_without_pack_is_explicit() {
        let data = p16_dir("required-no-pack");
        let mut online = p16_online_all();
        online.hs300_result = Err(anyhow!("hs300 down"));
        let err = assemble_market(online, &data).unwrap_err().to_string();
        assert!(err.contains("REQUIRED_DATA_UNAVAILABLE"), "{err}");
        assert!(err.contains("PACK_NOT_INITIALIZED"), "{err}");
    }

    #[test]
    fn p16_required_failure_with_corrupt_pack_is_explicit() {
        let data = p16_dir("required-corrupt-pack");
        let manifest = p16_build_pack(&data);
        let path = data.join("pack/packs").join(&manifest.pack_id).join("manifest.json");
        std::fs::write(path, b"{broken").unwrap();
        let mut online = p16_online_all();
        online.hs300_result = Err(anyhow!("hs300 down"));
        let err = assemble_market(online, &data).unwrap_err().to_string();
        assert!(err.contains("REQUIRED_DATA_UNAVAILABLE"), "{err}");
        assert!(err.contains("PACK_INVALID"), "{err}");
    }

    #[test]
    fn p16_optional_failure_keeps_snapshot_without_fake_zero() {
        let data = p16_dir("optional-online");
        let mut online = p16_online_all();
        online.breadth_result = BreadthOutcome {
            breadth: None,
            source: "东方财富/乐咕".into(),
            stale: false,
            cache_date: None,
            error: "breadth down".into(),
            origin: DataOrigin::Online,
        };
        online.sh_index_result = Err(anyhow!("volume down"));
        let snap = assemble_market(online, &data).unwrap();
        assert_eq!(snap.data_mode, "online");
        assert!(snap.breadth_missing);
        assert!(snap.vol_missing);
        assert!(snap.temperature_missing);
        assert_eq!(snap.temperature, 0.0);
        assert_eq!(snap.adv, 0);
        assert_eq!(snap.dec, 0);
        assert!(snap.sources.iter().find(|s| s.key == "breadth").unwrap().origin == "online");
        assert!(snap.sources.iter().find(|s| s.key == "breadth").unwrap().status == "missing");
    }

    #[test]
    fn p16_optional_failure_uses_pack_and_marks_mixed() {
        let data = p16_dir("optional-pack");
        p16_build_pack(&data);
        let mut online = p16_online_all();
        online.breadth_result = BreadthOutcome {
            breadth: None,
            source: "东方财富/乐咕".into(),
            stale: false,
            cache_date: None,
            error: "breadth down".into(),
            origin: DataOrigin::Online,
        };
        online.sh_index_result = Err(anyhow!("volume down"));
        let snap = assemble_market(online, &data).unwrap();
        assert_eq!(snap.data_mode, "mixed");
        assert!(snap.pack_id.is_some());
        assert!(snap.breadth_stale);
        assert!(!snap.breadth_missing);
        let breadth = snap.sources.iter().find(|s| s.key == "breadth").unwrap();
        assert_eq!(breadth.origin, "pack");
        assert_eq!(breadth.source, "本地 Pack");
        assert_eq!(breadth.status, "stale");
        assert!(snap.vol_stale);
        assert_eq!(snap.vol_reason, "VOLUME_STALE");
        assert!(snap.temperature_stale);
    }

    #[test]
    fn p16_all_online_fail_uses_pack_offline() {
        let data = p16_dir("offline");
        p16_build_pack(&data);
        let mut online = p16_online_all();
        online.hs300_result = Err(anyhow!("hs300 down"));
        online.quotes_result = Err(anyhow!("quotes down"));
        online.breadth_result = BreadthOutcome {
            breadth: None,
            source: "东方财富/乐咕".into(),
            stale: false,
            cache_date: None,
            error: "breadth down".into(),
            origin: DataOrigin::Online,
        };
        online.sh_index_result = Err(anyhow!("volume down"));
        online.valuation_fetches = online
            .valuation_fetches
            .into_iter()
            .map(|_| Err(anyhow!("valuation down")))
            .collect();
        online.pe_results = online
            .pe_results
            .into_iter()
            .map(|(code, _)| (code, Err(anyhow!("pe down"))))
            .collect();
        online.bond_result = Err(anyhow!("bond down"));
        online.margin_result = Err(anyhow!("margin down"));
        online.dividend_result = Err(anyhow!("dividend down"));
        online.etf_result = Err(anyhow!("etf down"));
        online.spread_a_result = Err(anyhow!("spread a down"));
        online.spread_b_result = Err(anyhow!("spread b down"));
        let snap = assemble_market(online, &data).unwrap();
        assert_eq!(snap.data_mode, "offline");
        assert_eq!(snap.core_date, "2026-11-27");
        assert!(snap.pack_id.is_some());
        assert!(snap.price_stale && snap.vol_stale && snap.breadth_stale);
        assert!(snap.temperature_stale);
        assert!(snap.sources.iter().filter(|s| s.status != "missing").all(|s| s.origin == "pack"));
    }

    #[test]
    fn p16_old_breadth_cache_is_stale_against_core_date() {
        let data = p16_dir("breadth-cache-old");
        let mut online = p16_online_all();
        online.breadth_result = BreadthOutcome {
            breadth: Some(p16_breadth("2026-11-24")),
            source: "东财".into(),
            stale: true,
            cache_date: Some("20261125".into()),
            error: String::new(),
            origin: DataOrigin::Cache,
        };
        let snap = assemble_market(online, &data).unwrap();
        assert_eq!(snap.data_mode, "mixed", "{:?}", snap.sources);
        assert!(snap.breadth_stale);
        assert!(!snap.breadth_missing);
        let breadth = snap.sources.iter().find(|s| s.key == "breadth").unwrap();
        assert_eq!(breadth.origin, "cache");
        assert_eq!(breadth.status, "stale");
        assert_eq!(breadth.cache_date.as_deref(), Some("2026-11-25"));
        assert!(snap.temperature_stale);
    }

    #[test]
    fn p16_breadth_cache_hit_and_bad_cache_are_explicit() {
        let data = p16_dir("breadth-cache");
        let cache = data.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let first = breadth_with_cache_in(&cache, || Ok((p16_breadth("2026-11-27"), "东财".into())));
        assert_eq!(first.origin, DataOrigin::Online);
        let second = breadth_with_cache_in(&cache, || Err(anyhow!("breadth down")));
        assert_eq!(second.origin, DataOrigin::Cache);
        assert!(second.stale);
        assert!(second.breadth.is_some());
        assert!(second.cache_date.is_some());

        let empty = p16_dir("breadth-cache-empty");
        let none = breadth_with_cache_in(&empty, || Err(anyhow!("breadth down")));
        assert!(none.breadth.is_none());
        assert!(!none.stale);
        assert!(none.error.contains("breadth down"));

        let bad = p16_dir("breadth-cache-bad");
        std::fs::write(bad.join("breadth_20261127.json"), b"{bad").unwrap();
        let bad_out = breadth_with_cache_in(&bad, || Err(anyhow!("bad response")));
        assert!(bad_out.breadth.is_none(), "坏缓存不得冒充数据");
        assert!(bad_out.error.contains("bad response"));
    }
}

/// 缓存回退行为的隔离测试：目录可注入，不读写真实 APPDATA。
#[cfg(test)]
mod cache_tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("target")
                .join("test-tmp")
                .join(format!(
                    "cache-{tag}-{}-{nanos}-{}",
                    std::process::id(),
                    SEQ.fetch_add(1, Ordering::Relaxed)
                ));
            std::fs::create_dir_all(&path).expect("创建缓存测试目录");
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn write_cache(dir: &TempDir, key: &str, date: &str, body: &str) {
        let file = dir
            .path
            .join(format!("{}_{}.json", sanitize_key(key), date));
        std::fs::write(file, body).expect("写缓存测试文件");
    }

    fn ok_fetch(v: i64) -> impl FnOnce() -> Result<serde_json::Value> {
        move || Ok(serde_json::json!({ "v": v }))
    }

    fn err_fetch() -> impl FnOnce() -> Result<serde_json::Value> {
        || Err(anyhow!("模拟网络失败"))
    }

    #[test]
    fn fresh_fetch_writes_today_cache_and_second_call_hits_it() {
        let dir = TempDir::new("fresh");
        let first = cached_json_in(&dir.path, "k", ok_fetch(1), false).expect("首次抓取成功");
        assert!(!first.stale);
        assert_eq!(first.cache_date, None);
        // 抓取函数这次直接报错：命中当日缓存就不该再调用。
        let second = cached_json_in(&dir.path, "k", err_fetch(), false).expect("应命中当日缓存");
        assert_eq!(second.value, serde_json::json!({ "v": 1 }));
    }

    #[test]
    fn fetch_failure_falls_back_to_latest_old_cache_with_date() {
        let dir = TempDir::new("fallback");
        write_cache(&dir, "k", "20261110", r#"{"v":10}"#);
        write_cache(&dir, "k", "20261112", r#"{"v":12}"#);
        let got = cached_json_in(&dir.path, "k", err_fetch(), false)
            .or_else(|e| fallback_cache_in::<serde_json::Value>(&dir.path, "k", e))
            .expect("应回退到旧缓存");
        assert!(got.stale, "回退结果必须标记 stale");
        assert_eq!(got.cache_date.as_deref(), Some("20261112"));
        assert_eq!(got.value, serde_json::json!({ "v": 12 }));
    }

    /// 最新缓存损坏时，继续找更早的有效候选。
    #[test]
    fn corrupt_newest_cache_falls_back_to_older_valid() {
        let dir = TempDir::new("corrupt-fallback");
        write_cache(&dir, "k", "20261113", "{broken");
        write_cache(&dir, "k", "20261110", r#"{"v":10}"#);
        let got = cached_json_in(&dir.path, "k", err_fetch(), false)
            .or_else(|e| fallback_cache_in::<serde_json::Value>(&dir.path, "k", e))
            .expect("损坏缓存之后应找到更早的有效候选");
        assert!(got.stale);
        assert_eq!(got.cache_date.as_deref(), Some("20261110"));
        assert_eq!(got.value, serde_json::json!({ "v": 10 }));
    }

    #[test]
    fn no_fallback_returns_original_error() {
        let dir = TempDir::new("nofallback");
        let err = cached_json_in::<serde_json::Value>(&dir.path, "k", err_fetch(), false)
            .or_else(|e| fallback_cache_in(&dir.path, "k", e))
            .expect_err("没有可回退的缓存必须报错");
        assert!(
            format!("{err:#}").contains("模拟网络失败"),
            "应保留原始错误：{err:#}"
        );
    }

    /// A4：生产路径——代码→行情符号→K 线 URL 全链路（修复「指数代码被
    /// 当作证券代码映射成 sz 前缀」的反例：000300 必须走 sh000300）。

    #[test]
    fn tencent_kline_fallback_parses_unadjusted_day() {
        let text = r#"{"code":0,"data":{"sh510300":{"day":[["2026-11-19","4.046","4.060","4.072","4.013","27909417.000"],["2026-11-20","4.014","4.018","4.035","3.970","45417170.000"]]}}}"#;
        let rows = parse_tencent_kline(text, "sh510300").unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].date, "2026-11-20");
        assert!((rows[1].close - 4.018).abs() < 1e-9);
        assert!(parse_tencent_kline(r#"{"code":1,"data":{}}"#, "sh510300").is_err());
    }
    #[test]
    fn kline_url_reflects_production_symbol_mapping() {
        let fund = crate::core::store::sina_symbol("510300").expect("基金代码应可映射");
        assert_eq!(fund, "sh510300");
        assert!(kline_url(&fund, 60).contains("symbol=sh510300&"), "{}", kline_url(&fund, 60));

        let idx = crate::core::store::index_symbol("000300").expect("指数代码应可映射");
        assert_eq!(idx, "sh000300", "沪深300 指数走沪市符号，不得映射成 sz000300");
        assert!(kline_url(&idx, 2500).contains("symbol=sh000300&"));

        let idx2 = crate::core::store::index_symbol("399006").expect("深市指数应可映射");
        assert_eq!(idx2, "sz399006");
        assert!(kline_url(&idx2, 120).contains("symbol=sz399006&"));
    }

    /// B2 反例（强刷失败保留最后好数据）：当日缓存有今日好数据时强刷，
    /// 绕过读取但不删文件；抓取失败 → 回退返回当日快照（标记 stale，
    /// 日期如实为今日），文件仍存在，历史缓存不受影响。
    #[test]
    fn forced_refresh_failure_keeps_today_snapshot_as_fallback() {
        let dir = TempDir::new("force-fail");
        let today = today_yyyymmdd();
        write_cache(&dir, "k", &today, r#"{"v":1}"#);
        write_cache(&dir, "k", "20261101", r#"{"v":2}"#);

        let got = cached_json_in::<serde_json::Value>(&dir.path, "k", err_fetch(), true)
            .or_else(|e| fallback_cache_in(&dir.path, "k", e))
            .expect("强刷失败必须回退到当日好数据");
        assert!(got.stale, "回退结果必须标记 stale，不得冒充新抓取");
        assert_eq!(got.cache_date.as_deref(), Some(today.as_str()), "日期如实为当日");
        assert_eq!(got.value, serde_json::json!({ "v": 1 }));

        assert!(
            dir.path.join(format!("k_{today}.json")).exists(),
            "强刷失败不得删除当日缓存文件"
        );
        assert!(dir.path.join("k_20261101.json").exists(), "历史缓存必须保留");
    }

    /// B2：强刷成功 → 新内容原子覆盖当日文件；历史缓存不受影响。
    #[test]
    fn forced_refresh_success_atomically_overwrites_today_cache() {
        let dir = TempDir::new("force-ok");
        let today = today_yyyymmdd();
        write_cache(&dir, "k", &today, r#"{"v":1}"#);
        write_cache(&dir, "k", "20261101", r#"{"v":2}"#);

        let got = cached_json_in(&dir.path, "k", ok_fetch(9), true).expect("强刷应成功");
        assert!(!got.stale);
        assert_eq!(got.value, serde_json::json!({ "v": 9 }));
        let text = std::fs::read_to_string(dir.path.join(format!("k_{today}.json"))).unwrap();
        assert_eq!(text, r#"{"v":9}"#, "当日缓存应被新数据原子覆盖");
        assert!(dir.path.join("k_20261101.json").exists());
    }

    /// B2：bypass=true 不读当日缓存（fetch 被调用）、bypass=false 命中当日
    /// 缓存不调用 fetch —— 强刷语义只由该开关决定。
    #[test]
    fn bypass_flag_controls_today_cache_hit() {
        let dir = TempDir::new("bypass-flag");
        let today = today_yyyymmdd();
        write_cache(&dir, "k", &today, r#"{"v":1}"#);

        let bypassed = cached_json_in(&dir.path, "k", ok_fetch(7), true).expect("绕过后应重新抓取");
        assert_eq!(bypassed.value, serde_json::json!({ "v": 7 }));

        let hit = cached_json_in(&dir.path, "k", err_fetch(), false).expect("覆盖后应命中新缓存");
        assert_eq!(hit.value, serde_json::json!({ "v": 7 }));
        assert!(dir.path.join(format!("k_{today}.json")).exists());
    }

    /// 缓存写入损坏（半截 JSON）不会让下一次命中失败后丢失旧数据：
    /// 今日文件坏 → 重新抓取 → 原子覆盖；旧缓存仍在。
    #[test]
    fn corrupt_today_cache_refetches_and_keeps_old_files() {
        let dir = TempDir::new("corrupt-today");
        let today = today_yyyymmdd();
        write_cache(&dir, "k", &today, "{broken");
        write_cache(&dir, "k", "20261101", r#"{"v":2}"#);
        let got = cached_json_in(&dir.path, "k", ok_fetch(9), false).expect("应重新抓取成功");
        assert!(!got.stale);
        let text = std::fs::read_to_string(dir.path.join(format!("k_{today}.json"))).unwrap();
        assert_eq!(text, r#"{"v":9}"#, "今日缓存应被新数据覆盖");
        assert!(dir.path.join("k_20261101.json").exists());
    }

    /// B2 反例：强刷 A、普通请求、强刷 B 重叠。缓存策略随请求传递，
    /// 普通请求即使与强刷重叠也必须命中当日缓存；B 先结束不改变 A。
    #[test]
    fn request_scoped_bypass_is_isolated_across_overlapping_requests() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, Barrier};
        let dir = TempDir::new("policy-overlap");
        let today = today_yyyymmdd();
        write_cache(&dir, "plain", &today, r#"{"v":1}"#);
        write_cache(&dir, "a", &today, r#"{"v":1}"#);
        write_cache(&dir, "b", &today, r#"{"v":1}"#);
        let barrier = Arc::new(Barrier::new(3));
        let plain_fetches = Arc::new(AtomicUsize::new(0));

        let plain_dir = dir.path.clone();
        let plain_barrier = barrier.clone();
        let plain_counter = plain_fetches.clone();
        let plain = std::thread::spawn(move || {
            plain_barrier.wait();
            cached_json_in::<serde_json::Value>(&plain_dir, "plain", || {
                plain_counter.fetch_add(1, Ordering::SeqCst);
                Err(anyhow!("普通请求不应抓取"))
            }, false)
            .expect("普通请求应命中当日缓存")
        });

        let a_dir = dir.path.clone();
        let a_barrier = barrier.clone();
        let force_a = std::thread::spawn(move || {
            a_barrier.wait();
            std::thread::sleep(std::time::Duration::from_millis(120));
            cached_json_in(&a_dir, "a", ok_fetch(10), true).expect("强刷 A 成功")
        });

        let b_dir = dir.path.clone();
        let b_barrier = barrier.clone();
        let force_b = std::thread::spawn(move || {
            b_barrier.wait();
            cached_json_in(&b_dir, "b", ok_fetch(20), true).expect("强刷 B 成功")
        });

        let p = plain.join().unwrap();
        let a = force_a.join().unwrap();
        let b = force_b.join().unwrap();
        assert_eq!(p.value, serde_json::json!({ "v": 1 }), "普通请求必须保持正常缓存策略");
        assert_eq!(plain_fetches.load(Ordering::SeqCst), 0, "普通请求不得被强刷带走");
        assert_eq!(a.value, serde_json::json!({ "v": 10 }));
        assert_eq!(b.value, serde_json::json!({ "v": 20 }));
        assert_eq!(
            std::fs::read_to_string(dir.path.join(format!("a_{today}.json"))).unwrap(),
            r#"{"v":10}"#
        );
        assert_eq!(
            std::fs::read_to_string(dir.path.join(format!("b_{today}.json"))).unwrap(),
            r#"{"v":20}"#
        );
    }

    /// P0.1：缓存根必须是 store 数据目录下的 cache，不再单独读 APPDATA。
    #[test]
    fn cache_dir_follows_store_data_dir() {
        let dir = TempDir::new("store-root");
        let cache = cache_dir_from(&dir.path);
        assert_eq!(cache, dir.path.join("cache"));
        assert!(cache.is_dir(), "cache 目录应被创建");
    }

    /// P0.3：最新行缺 PE/股息率也要保留日期，写 -1 哨兵。
    #[test]
    fn indicator_rows_keep_latest_date_with_sentinels() {
        let missing_dy = indicator_row("20261124".into(), Some(12.3), None).unwrap();
        assert_eq!(missing_dy, ("20261124".to_string(), 12.3, -1.0));
        let missing_pe = indicator_row("20261124".into(), None, Some(2.1)).unwrap();
        assert_eq!(missing_pe, ("20261124".to_string(), -1.0, 2.1));
        let both_missing = indicator_row("20261124".into(), None, None).unwrap();
        assert_eq!(both_missing, ("20261124".to_string(), -1.0, -1.0));
        assert!(indicator_row("  ".into(), Some(1.0), Some(1.0)).is_none());
    }

    /// P0.3：最新股息率无效时不生成 DividendInfo；chg20 用“约 20 个交易日前”的
    /// 最早有效值，而不是上一有效日；历史 -1 哨兵不参与。
    #[test]
    fn dividend_info_requires_latest_valid_and_filters_history() {
        let rows = vec![
            ("20261101".to_string(), 10.0, 1.0),
            ("20261120".to_string(), 11.0, 2.0),
            ("20261121".to_string(), 11.5, 2.3),
            ("20261124".to_string(), 12.0, 2.5),
        ];
        let info = dividend_info_from_rows(&rows).expect("最新有效股息率应生成");
        assert!((info.dy - 2.5).abs() < 1e-9);
        assert!(
            (info.chg20 - 1.5).abs() < 1e-9,
            "必须用最早有效值 1.0（chg20=1.5），不能是上一有效值 2.3（0.2）"
        );

        // 历史哨兵不参与：最早行为 -1 时取下一个有效值。
        let mut sentinel_history = rows.clone();
        sentinel_history[0].2 = -1.0;
        let info2 = dividend_info_from_rows(&sentinel_history).expect("最新有效仍应生成");
        assert!((info2.chg20 - 0.5).abs() < 1e-9, "对照窗口起点需跳过 -1 哨兵");

        let mut invalid = rows.clone();
        invalid.last_mut().unwrap().2 = -1.0;
        assert!(dividend_info_from_rows(&invalid).is_none(), "最新无效必须返回 None");
    }

    /// P0.2：margin2 新键不读取旧 margin_*.json（旧缓存可能把缺失写成 0）。
    #[test]
    fn new_margin_key_does_not_read_old_margin_cache() {
        let dir = TempDir::new("margin-key");
        let today = today_yyyymmdd();
        write_cache(
            &dir,
            "margin",
            &today,
            r#"{"rzye_yi":0.0,"pct_float":0.0,"chg20":0.0,"net_buy_10d_yi":0.0,"as_of":""}"#,
        );
        let called = std::cell::Cell::new(false);
        let value = cached_json_in(
            &dir.path,
            "margin2",
            || {
                called.set(true);
                Ok(MarginInfo {
                    rzye_yi: None,
                    pct_float: None,
                    chg20: None,
                    net_buy_10d_yi: None,
                    as_of: String::new(),
                    missing_fields: vec!["rzye_yi".into()],
                })
            },
            false,
        )
        .expect("margin2 缓存应可用");
        assert!(called.get(), "旧 margin 文件不得命中 margin2");
        assert_eq!(value.value.rzye_yi, None, "新代码不得把旧 0 读成 Some(0)");
        let new_file = dir.path.join(format!("margin2_{today}.json"));
        assert!(new_file.is_file(), "应写入 margin2 缓存");
        assert!(
            dir.path.join(format!("margin_{today}.json")).is_file(),
            "旧文件保留不删"
        );
    }

    /// P1.4：CSIndex 日线归档 dataset=IndexDaily，原始响应可重放解析。
    #[test]
    fn archived_raw_can_replay_csindex_index_daily_parser() {
        let dir = TempDir::new("raw-index-daily-replay");
        let body = br#"{"data":[{"tradeDate":"20261127","open":3909.077,"high":4067.014,"low":3883.797,"close":4063.06,"changePct":4.17,"tradingVol":25676381500.0,"tradingValue":6143.37}]}"#;
        let path = crate::core::raw_archive::archive_bytes_at(
            &dir.path,
            chrono::Local::now(),
            "csindex",
            "IndexDaily",
            "https://www.csindex.com.cn/csindex-home/perf/index-perf?indexCode=000300",
            "application/json",
            body,
        )
        .expect("归档应成功")
        .expect("首次应写文件");
        assert!(path.to_string_lossy().contains("IndexDaily"), "dataset 目录必须为 IndexDaily");
        let raw = std::fs::read(&path).expect("读取归档文件");
        let rows = parse_csindex_kline_payload(&String::from_utf8_lossy(&raw), 0)
            .expect("归档内容应可解析");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].date, "2026-11-27");
        assert!((rows[0].close - 4063.06).abs() < 1e-9);
        assert_eq!(rows[0].amount_yi, Some(6143.37));
    }

    /// P1.2：归档的原始响应足以重放现有解析器（CSIndex PE）。
    #[test]
    fn archived_raw_can_replay_csindex_parser() {
        let dir = TempDir::new("raw-replay");
        let body = br#"{"data":[{"tradeDate":"2026-11-24","peg":12.3}]}"#;
        let path = crate::core::raw_archive::archive_bytes_at(
            &dir.path,
            chrono::Local::now(),
            "csindex",
            "IndexPe",
            "https://www.csindex.com.cn/csindex-home/perf/index-perf",
            "application/json",
            body,
        )
        .expect("归档应成功")
        .expect("首次应写文件");
        let raw = std::fs::read(&path).expect("读取归档文件");
        let rows = parse_csindex_pe_payload(&String::from_utf8_lossy(&raw)).expect("归档内容应可解析");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].1, 12.3);
    }

    #[test]
    fn market_temperature_is_continuous_around_ma60_and_spans_full_range() {
        let low = compute_market_temperature(0.5, 0.5, 99.99, Some(100.0));
        let high = compute_market_temperature(0.5, 0.5, 100.01, Some(100.0));
        assert!(
            (high - low).abs() <= 0.2,
            "MA60 附近不得存在阶跃跳变：low={low}, high={high}"
        );
        assert_eq!(compute_market_temperature(0.0, 0.0, 80.0, Some(100.0)), 0.0);
        assert_eq!(compute_market_temperature(1.0, 1.0, 120.0, Some(100.0)), 100.0);
        assert_eq!(compute_market_temperature(0.5, 0.5, 100.0, None), 50.0);
    }

    #[test]
    fn risks_omit_position_advice_and_respect_index_profiles() {
        let mut close = vec![100.0; 70];
        close[69] = 96.5; // 单日 -3.5%
        let hs300_risks = build_risks(&close);
        assert!(!hs300_risks.is_empty(), "沪深300 -3.5% 应触发急跌提示");
        for r in &hs300_risks {
            assert!(!r.text.contains("控制仓位"), "{}", r.text);
            assert!(!r.text.contains("加仓"), "{}", r.text);
            assert!(!r.text.contains("减仓"), "{}", r.text);
        }
        let growth_risks = build_risks_with_profile(&close, RiskProfile::for_index("399006"));
        assert!(growth_risks.is_empty(), "创业板 -3.5% 未达 -4.5% 阈值不应误报：{growth_risks:?}");
        let div_risks = build_risks_with_profile(&close, RiskProfile::for_index("H30269"));
        assert!(!div_risks.is_empty(), "红利低波 -3.5% 超过 -2.5% 阈值应提示");
    }

    #[test]
    fn ah_premium_parser_and_valuation_scissors_work_offline() {
        let payload = r#"{"data":{"klines":["2026-12-03,131.50,132.10,132.5,131.0,1000","2026-12-04,132.00,134.25,134.9,131.8,1200"]}}"#;
        let parsed = parse_eastmoney_kline_close(payload).expect("HSAHP K 线应可解析");
        assert_eq!(parsed.0, "2026-12-04");
        assert!((parsed.1 - 134.25).abs() < 1e-9);
        assert!(parse_eastmoney_kline_close(r#"{"data":{"klines":["bad,-1,-2"]}}"#).is_none());

        let scissors = compute_valuation_scissors("000300", 12.0, "000905", 24.0, "2026-12-04")
            .expect("正 PE 应算出剪刀差");
        assert!((scissors.spread - 12.0).abs() < 1e-9);
        assert!((scissors.ratio - 2.0).abs() < 1e-9);
        assert!(compute_valuation_scissors("000300", 0.0, "000905", 24.0, "2026-12-04").is_none());

        // 5 年 AH 溢价分位计算（≥250 日产出分位，<250 日为 None）。
        let long_series: Vec<(String, f64)> = (0..300)
            .map(|i| (format!("2025-01-{:02}", (i % 28) + 1), 120.0 + (i % 30) as f64))
            .collect();
        let ah_long = ah_premium_from_series(&long_series).unwrap();
        assert_eq!(ah_long.sample_days, 300);
        assert!(ah_long.ah_premium_pct.is_some());
        let short_series: Vec<(String, f64)> = (0..50)
            .map(|i| (format!("2026-01-{:02}", (i % 28) + 1), 130.0))
            .collect();
        let ah_short = ah_premium_from_series(&short_series).unwrap();
        assert!(ah_short.ah_premium_pct.is_none());
    }

    #[test]
    fn danjuan_and_eastmoney_etf_and_lsjz_parsers_work_offline() {
        let em_kline = r#"{"data":{"klines":["2026-12-10,4.076,4.093,4.135,4.069,8300363,3404481007.000","2026-12-11,4.060,4.067,4.075,4.025,10973909,4444856259.000"]}}"#;
        let pts = parse_eastmoney_kline_points(em_kline, 10).unwrap();
        assert_eq!(pts.len(), 2);
        assert!((pts[1].amount_yi.unwrap() - 44.44856259).abs() < 1e-6);

        let dj_detail = r#"{"data":{"index_code":"SZ399006","pe":26.17,"pb":3.70,"yeild":0.0138,"ts":1796918400000}}"#;
        let (dt, pe, pb, dy) = parse_danjuan_detail(dj_detail).unwrap();
        assert_eq!(dt.len(), 10);
        assert!((pe.unwrap() - 26.17).abs() < 1e-6);
        assert!((pb.unwrap() - 3.70).abs() < 1e-6);
        assert!((dy.unwrap() - 1.38).abs() < 1e-6);

        let dj_hist = r#"{"data":{"index_eva_pb_growths":[{"pb":3.5,"ts":1702224000000},{"pb":3.7,"ts":1796918400000}]}}"#;
        let pb_rows = parse_danjuan_history(dj_hist, "index_eva_pb_growths", "pb").unwrap();
        assert_eq!(pb_rows.len(), 2);

        let lsjz = r#"{"Data":{"LSJZList":[{"FSRQ":"2026-12-11","DWJZ":"4.0640","FHSP":""},{"FSRQ":"2026-12-10","DWJZ":"4.0932","FHSP":"每份派0.05"}]}}"#;
        let navs = parse_lsjz_nav_rows(lsjz).unwrap();
        assert_eq!(navs.len(), 2);
        assert!(navs[0].2);
        assert!(!navs[1].2);
    }

    #[test]
    fn cached_route_fallback_is_stale_and_not_written_to_daily_cache() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("cache-route-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let key = "cache_route_probe";
        let file = dir.join(format!("{}_{}.json", sanitize_key(key), today_yyyymmdd()));
        let mut calls = 0usize;

        let first = cached_json_in_route(
            &dir,
            key,
            || {
                calls += 1;
                Ok(Cached::from_route(vec![1, 2], true, "sqlite_local".to_string()))
            },
            false,
        )
        .unwrap();
        assert_eq!(calls, 1);
        assert!(first.stale);
        assert_eq!(first.origin, DataOrigin::Sqlite);
        assert_eq!(first.active_source.as_deref(), Some("sqlite_local"));
        assert!(!file.exists(), "SQLite 降级结果不得写成当日在线缓存");

        let second = cached_json_in_route(
            &dir,
            key,
            || {
                calls += 1;
                Ok(Cached::plain_online(vec![3]))
            },
            false,
        )
        .unwrap();
        assert_eq!(calls, 2, "降级结果未落缓存，下一次必须重新走 fetch");
        assert_eq!(second.value, vec![3]);
        assert_eq!(second.origin, DataOrigin::Online);
        assert!(file.exists());

        let third: Cached<Vec<i32>> =
            cached_json_in_route(&dir, key, || panic!("healthy cache must hit"), false).unwrap();
        assert_eq!(third.value, vec![3]);
        assert_eq!(third.origin, DataOrigin::Cache);
        assert!(!third.stale);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sqlite_fallback_status_is_stale_and_offline() {
        let sqlite = Cached::from_route(vec![1], true, "sqlite_local".to_string());
        let status = source_status("k", "测试", "2026-12-11".into(), &sqlite, "中证指数");
        assert_eq!(status.status, "stale");
        assert!(status.stale);
        assert_eq!(status.origin, "sqlite");
        assert_eq!(status.reason, "SQLITE_FALLBACK");
        assert_eq!(status.source, "本地 SQLite");
        assert_eq!(data_mode_from(&[status]), "offline");

        let online = Cached::plain_online(vec![2]);
        let online_status = source_status("o", "在线", "2026-12-11".into(), &online, "中证指数");
        assert_eq!(data_mode_from(&[source_status("k", "测试", "2026-12-11".into(), &sqlite, "中证指数"), online_status]), "mixed");

        let points = vec![IndexPoint {
            date: "2026-12-11".into(),
            close: 4.0,
            volume: 1000.0,
            provider: Some("sqlite_local".into()),
            ..Default::default()
        }];
        let kline = Cached::from_route(points.clone(), true, "sqlite_local".to_string());
        let ks = kline_source_status("kline", "指数日线", &points, &kline);
        assert_eq!(ks.status, "stale");
        assert_eq!(ks.reason, "SQLITE_FALLBACK");
        assert_eq!(ks.origin, "sqlite");
        assert_eq!(ks.source, "本地 SQLite（降级）");
    }

    #[test]
    fn kline_target_marking_preserves_sqlite_stale() {
        let target = chrono::NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        let points = vec![IndexPoint {
            date: "2026-12-11".into(),
            close: 4.0,
            volume: 1000.0,
            provider: Some("sqlite_local".into()),
            fallback_reason: Some("ALL_ONLINE_SOURCES_FAILED".into()),
            ..Default::default()
        }];
        let mut cached = Cached::from_route(points, true, "sqlite_local".to_string());
        mark_kline_target_stale(&mut cached, Some(target));
        assert!(cached.stale, "完整覆盖目标日的 SQLite 回退仍必须保持 stale");
        assert_eq!(cached.origin, DataOrigin::Sqlite);
    }
}
