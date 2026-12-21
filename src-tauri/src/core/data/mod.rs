//! 数据层：新浪（主）+ 东方财富 push2ex / 乐咕（备）直连，无 Python 依赖。
use serde::{Deserialize, Serialize};
use anyhow::Result;
#[cfg(test)]
use anyhow::anyhow;
#[cfg(test)]
use serde_json::Value;
use super::valuation;

mod http;
mod cache;
mod kline;
mod macro_feeds;

pub use self::http::*;
pub use self::cache::*;
pub use self::kline::*;
pub use self::macro_feeds::*;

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
    /// 本次实际使用的 Pack 清单 SHA-256（来自 current.json manifest_sha256；未使用为空）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_hash: Option<String>,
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
#[cfg(test)]
type KlineFetch<'a> = Box<dyn FnOnce() -> Result<Vec<IndexPoint>> + 'a>;
#[cfg(test)]
type KlineAttempt<'a> = (&'static str, KlineFetch<'a>);
type IncompleteKline = (
    i64,
    bool,
    usize,
    &'static str,
    Vec<IndexPoint>,
    String,
    chrono::NaiveDate,
);
/// 缓存命中未通过完整性校验时，两次重抓之间的最短间隔。
const KLINE_REFETCH_TTL: std::time::Duration = std::time::Duration::from_secs(300);
// ---------- 新浪：快照（GBK 编码） ----------
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SinaQuote {
    pub name: String,
    pub price: Option<f64>,
    pub pct: Option<f64>,
    pub amount_wan: Option<f64>, // 成交额（万元）
}
// ---------- 东方财富：涨跌分布 ----------
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Breadth {
    pub adv: u32,
    pub dec: u32,
    pub flat: u32,
    pub date: String,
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
/// 行情缓存保留天数；超过的按文件名里的日期删除。
const CACHE_KEEP_DAYS: i64 = 30;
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
// ---------- 汇总抓取 ----------
const VALUATION_SYMBOLS: &[(&str, &str)] = &[
    ("sh000300", "沪深300"),
    ("sh000905", "中证500"),
    ("sz399673", "创业板50"),
];
struct QuoteFlight {
    done: std::sync::Mutex<bool>,
    cv: std::sync::Condvar,
    slot: std::sync::Mutex<Option<Result<Vec<IndexPoint>, String>>>,
}
static QUOTE_FLIGHTS: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<String, std::sync::Arc<QuoteFlight>>>,
> = std::sync::OnceLock::new();
/// B3.2：桌面与日报共享的权威报价（1 根日线，同一缓存键/同一日期/同一价格）。
#[derive(Clone, Debug, Serialize, serde::Deserialize)]
pub struct QuotePoint {
    pub code: String,
    pub price: Option<f64>,
    pub date: String,
    pub source: String,
    pub error: Option<String>,
}
/// P1.6 降级输入分类：
/// - 必需：沪深300日线（close + core date）；缺失时先尝试 Pack，否则快照失败。
/// - 可选：报价、上证量能、breadth、bond10、margin、ETF、PE/股息、估值、spread20；
///   失败只标 missing/stale/reason，不升级为整个快照硬失败。
pub struct OnlineMarketData {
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
            serde_json::json!({"data": {"fenbu": [{"1": 5, "-1": 3, "0": 2}]}}),
            serde_json::json!({"data": {"qdate": 0, "fenbu": [{"1": 5, "-1": 3, "0": 2}]}}),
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

    pub(super) fn p16_dir(tag: &str) -> std::path::PathBuf {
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

    pub(super) fn p16_build_pack(data_dir: &std::path::Path) -> crate::core::pack::PackManifest {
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

    #[test]
    fn legacy_pack_without_conflict_marker_loads_and_bond_degrades() {
        // Test-first regression for old on-disk manifests: the JSON field was absent before
        // Bond10 conflict checking existed. Loading must remain possible, but bond data must
        // degrade instead of being trusted as a valid series.
        let data = super::tests::p16_dir("legacy-bond-manifest-missing-marker");
        let built = super::tests::p16_build_pack(&data);
        let manifest_path = data.join(format!("pack/packs/{}/manifest.json", built.pack_id));
        let mut manifest_json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&manifest_path).expect("read manifest")).unwrap();
        let mut removed = 0usize;
        for file in manifest_json["files"].as_array_mut().expect("files array") {
            if file["dataset"] == "Bond10"
                && file.as_object_mut().unwrap().remove("conflict_checked").is_some()
            {
                removed += 1;
            }
        }
        assert_eq!(removed, 1, "fixture must have one Bond10 marker to remove");
        let manifest_bytes = serde_json::to_vec_pretty(&manifest_json).unwrap();
        crate::core::store::write_atomic(&manifest_path, &manifest_bytes).expect("rewrite old manifest");
        let digest: String = {
            use sha2::{Digest, Sha256};
            Sha256::digest(&manifest_bytes).iter().map(|b| format!("{b:02x}")).collect()
        };
        let current_path = data.join("pack/current.json");
        let mut pointer: crate::core::pack::CurrentPointer =
            serde_json::from_slice(&std::fs::read(&current_path).expect("read current")).unwrap();
        pointer.manifest_sha256 = digest;
        crate::core::store::write_atomic(
            &current_path,
            &serde_json::to_vec_pretty(&pointer).unwrap(),
        )
        .expect("rewrite current pointer");

        let loaded = crate::core::pack::load_current(&data)
            .expect("old Pack without conflict marker must still load");
        let bond = loaded
            .manifest
            .files
            .iter()
            .find(|f| f.dataset == "Bond10")
            .expect("Bond10 metadata");
        assert!(bond.conflict_checked.is_none(), "legacy marker must decode as absent");
        assert!(
            pack_bond(&loaded).is_none(),
            "unchecked legacy Bond10 must degrade instead of being served as valid"
        );
    }

    #[test]
    fn assemble_market_marks_stale_true_when_sqlite_fallback_has_no_cache_date() {
        let mk_pts = |close: f64| {
            vec![IndexPoint {
                date: "2026-12-16".into(),
                open: Some(close),
                high: Some(close),
                low: Some(close),
                close,
                volume: 1000.0,
                amount_yi: Some(10.0),
                change_pct: None,
                provider: Some("sqlite".into()),
                fallback_reason: Some("SQLITE_FALLBACK".into()),
            }]
        };
        let online = OnlineMarketData {
            hs300_result: Ok(Cached::from_route(mk_pts(4000.0), true, "sqlite".into())),
            quotes_result: Err(anyhow!("offline")),
            breadth_result: BreadthOutcome {
                breadth: None,
                source: "sqlite".into(),
                stale: false,
                cache_date: None,
                error: "offline".into(),
                origin: DataOrigin::Sqlite,
            },
            sh_index_result: Ok(Cached::from_route(mk_pts(3400.0), true, "sqlite".into())),
            valuation_fetches: (1..VALUATION_SYMBOLS.len()).map(|_| Err(anyhow!("offline"))).collect(),
            pe_results: vec![],
            bond_result: Err(anyhow!("offline")),
            margin_result: Err(anyhow!("offline")),
            ah_premium_result: Err(anyhow!("offline")),
            dividend_result: Err(anyhow!("offline")),
            etf_result: Err(anyhow!("offline")),
            spread_a_result: Err(anyhow!("offline")),
            spread_b_result: Err(anyhow!("offline")),
        };
        let tmp = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-tmp")
            .join(format!("assemble-sqlite-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let snap = assemble_market(online, &tmp).expect("assemble succeeds");
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(snap.stale, "SQLite 降级（即使 cache_date 为 None、pack_used=false）必须把 MarketSnapshot.stale 置为 true");
        assert!(snap.degraded_note.is_some(), "SQLite 降级应填充 degraded_note");
        assert!(snap.source_note.contains("本地数据库"), "source_note={}", snap.source_note);
    }
}
