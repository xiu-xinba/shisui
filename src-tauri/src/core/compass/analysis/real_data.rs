//! 1.4.0b.1：把真实公开源装配成 `CompassInput`，并跑真实历史样本外 walk-forward。
//!
//! 边界：
//! - 只装配 1.4.0a 矩阵 available 的特征；缺失/未接入的特征保留 missing reason；
//! - H30269 走 CSIndex 字母数字代码专用路径，不套 6 位 `sina_symbol`；
//! - 399006 的 PE/股息明确 missing，不借其他指数；
//! - 历史输入只用评估日前数据；ETF 费用/规模、margin/breadth 等当前快照
//!   只在其 as_of 当天进入，历史日期标注 missing，防止把今天的数据带回过去；
//! - 价格只算未复权、不含分红；walk-forward 的 `conclusion_allowed` 仍为 false。
//!
//! 真实网络只允许由隔离 `--data-dir` 的诊断 CLI 触发；CI 不跑网络。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use crate::core::compass::{R_INSUFFICIENT_COMPLETED_BARS, R_NO_VERIFIED_ETF};
use crate::core::data::{self, IndexPoint};
use crate::core::valuation::{Status, PE_MIN_SAMPLES};

use super::super::{BarPeriod, PRICE_PERCENTILE_BARS};
use super::walk_forward::{
    walk_forward, BacktestAssumptions, SamplingMode, WalkForwardConfig, WalkForwardResult,
    WF_MIN_NON_OVERLAPPING_OOS,
};
use super::*;

pub const REAL_INDEX_CODES: [&str; 6] =
    ["000300", "000016", "000905", "399006", "000688", "H30269"];
pub const REAL_HISTORY_LEN: u32 = 2500;
pub const REAL_WF_HORIZON: usize = 20;
pub const REAL_WF_MIN_OOS: usize = WF_MIN_NON_OVERLAPPING_OOS;
pub const REAL_WF_SPLIT_NUM: usize = 3;
pub const REAL_WF_SPLIT_DEN: usize = 4;

const R_PRICE_HISTORY_INSUFFICIENT: &str = "HISTORY_UNDER_10Y";
const R_VOLUME_INVALID: &str = "VOLUME_INVALID";
const R_PE_HISTORY_MISSING: &str = "PE_HISTORY_MISSING";
const R_PE_DATE_CONFLICT: &str = "PE_VALUE_CONFLICT";
const R_PE_LATEST_INVALID: &str = "PE_LATEST_INVALID";
const R_PE_STALE: &str = "PE_STALE";
const R_DIVIDEND_HISTORY_MISSING: &str = "DIVIDEND_HISTORY_UNAVAILABLE";
const R_BOND10_UNAVAILABLE: &str = "BOND10_UNAVAILABLE";
const R_NO_COMMON_DATE: &str = "NO_COMMON_DATE";
const R_HISTORICAL_PRODUCT: &str = "HISTORICAL_PRODUCT_EVIDENCE_MISSING";
const R_NO_ETF_SCALE: &str = "NO_ETF_SCALE_EVIDENCE";
const R_HISTORICAL_SNAPSHOT: &str = "HISTORICAL_SNAPSHOT_ONLY";
/// ERP 与评估日之间允许的最大滞后（与 snapshot_feature 的 7 日对齐同口径）。
const ERP_MAX_LAG_DAYS: i64 = 7;
/// 历史序列未覆盖独立评估截止时的阻断项。
pub const R_HISTORICAL_SERIES_INCOMPLETE: &str = "HISTORICAL_SERIES_INCOMPLETE";
const R_SNAPSHOT_UNAVAILABLE: &str = "SNAPSHOT_UNAVAILABLE";
const R_PB_HISTORY_MISSING: &str = "NO_PB_SERIES";
const R_PB_LATEST_INVALID: &str = "PB_LATEST_INVALID";
const R_PB_STALE: &str = "PB_STALE";
const R_PB_DATE_CONFLICT: &str = "PB_VALUE_CONFLICT";
const R_ETF_LIQUIDITY_INSUFFICIENT: &str = "ETF_LIQUIDITY_SAMPLE_INSUFFICIENT";

type SnapshotSeries = Option<(String, f64)>;
struct ContextFetch {
    bond: Vec<(String, f64)>,
    margin: SnapshotSeries,
    margin_pct_float: SnapshotSeries,
    ah_premium: SnapshotSeries,
    ah_premium_pct: SnapshotSeries,
    valuation_scissors: SnapshotSeries,
    breadth: SnapshotSeries,
    gaps: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistorySource {
    Csindex(&'static str),
    Sina(&'static str),
}

pub fn history_source_label(code: &str) -> &'static str {
    match code {
        "000300" | "000016" | "000905" => "csindex→sina→tencent",
        "399006" | "000688" => "sina→tencent",
        "H30269" => "csindex",
        _ => "unknown",
    }
}

pub fn history_source(code: &str) -> Option<HistorySource> {
    match code {
        "000300" => Some(HistorySource::Sina("sh000300")),
        "000016" => Some(HistorySource::Sina("sh000016")),
        "000905" => Some(HistorySource::Sina("sh000905")),
        "399006" => Some(HistorySource::Sina("sz399006")),
        "000688" => Some(HistorySource::Sina("sh000688")),
        "H30269" => Some(HistorySource::Csindex("H30269")),
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct RealIndexSpec {
    code: &'static str,
    name: &'static str,
}

const REAL_INDEXES: &[RealIndexSpec] = &[
    RealIndexSpec {
        code: "000300",
        name: "沪深300",
    },
    RealIndexSpec {
        code: "000016",
        name: "上证50",
    },
    RealIndexSpec {
        code: "000905",
        name: "中证500",
    },
    RealIndexSpec {
        code: "399006",
        name: "创业板",
    },
    RealIndexSpec {
        code: "000688",
        name: "科创50",
    },
    RealIndexSpec {
        code: "H30269",
        name: "红利低波",
    },
];

#[derive(Clone, Debug)]
pub struct EtfEvidence {
    pub fund_code: String,
    pub fund_name: String,
    pub management_fee_pct: f64,
    pub custody_fee_pct: f64,
    pub scale_yi: Option<f64>,
    pub scale_as_of: Option<String>,
    pub verified_at: String,
}

impl EtfEvidence {
    fn total_fee_pct(&self) -> f64 {
        self.management_fee_pct + self.custody_fee_pct
    }
}

#[derive(Clone, Debug)]
pub struct IndexParts {
    pub index_code: &'static str,
    pub index_name: &'static str,
    pub points: Vec<IndexPoint>,
    pub pe: Vec<(String, f64)>,
    /// 实际 PE 序列提供方（csindex / danjuan / sqlite_local）；None 表示按指数默认路由归属。
    pub pe_source: Option<&'static str>,
    pub pb: Vec<(String, f64)>,
    pub dividend: Vec<(String, f64)>,
    /// 实际股息率序列提供方（csindex / danjuan / sqlite_local）；None 表示按指数默认路由归属。
    pub dividend_source: Option<&'static str>,
    pub bond: Vec<(String, f64)>,
    pub etf: Option<EtfEvidence>,
    pub etf_daily: Vec<IndexPoint>,
    pub etf_nav: Vec<crate::core::etf_metrics::NavRow>,
    pub etf_dividend_dates: Vec<NaiveDate>,
    pub margin: Option<(String, f64)>,
    pub margin_pct_float: Option<(String, f64)>,
    pub ah_premium: Option<(String, f64)>,
    pub ah_premium_pct: Option<(String, f64)>,
    pub valuation_scissors: Option<(String, f64)>,
    pub breadth: Option<(String, f64)>,
    pub gaps: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct FeatureCoverage {
    pub metric: &'static str,
    pub status: Status,
    pub as_of: Option<String>,
    pub source: &'static str,
    pub license_status: &'static str,
    pub missing_reason: Option<&'static str>,
    pub has_value: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct RealIndexResult {
    pub index_code: &'static str,
    pub index_name: &'static str,
    pub history_source: &'static str,
    pub representative_etf: Option<String>,
    pub points: usize,
    pub pe_points: usize,
    pub input_count: usize,
    pub input_first: Option<String>,
    pub input_last: Option<String>,
    pub latest_pe_as_of: Option<String>,
    pub latest_dividend_as_of: Option<String>,
    pub coverage: Vec<FeatureCoverage>,
    pub gaps: Vec<String>,
    pub walk_forward: Option<WalkForwardResult>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RealRunReport {
    pub generated_at: String,
    pub rule_version: &'static str,
    pub price_basis: &'static str,
    pub indices: Vec<RealIndexResult>,
    pub global_gaps: Vec<String>,
    pub notes: Vec<&'static str>,
}

const NOTE_REAL: &[&str] = &[
    "真实输入只使用评估日前可得的指数/PE/股息数据；当前快照字段仅在 as_of 当天进入。",
    "价格收益未复权、不含分红；费用/税费/滑点/折溢价/跟踪未建模，conclusion_allowed=false。",
    "399006 无 CSIndex 日频 PE/股息，改走 danjuan 周频历史与日快照（不借用其他指数）；周频满 500 样本门槛后可评估窗口较短，样本外不足时仍标 insufficient_sample。",
    "H30269 仅 CSIndex 提供，走字母数字代码专用路径；新浪/腾讯无对应行情。",
    "所有来源 license_url 仍未核对；真实装配不改变许可状态。",
];

// ---------- 纯计算辅助 ----------

fn parse_date(raw: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d")
        .map_err(|e| format!("日期不是 YYYY-MM-DD：{raw}（{e}）"))
}

fn normalize_date(raw: &str) -> Option<String> {
    let raw = raw.trim();
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(raw, "%Y%m%d"))
        .ok()
        .map(|d| d.format("%Y-%m-%d").to_string())
}

/// 公开源日期格式不一致（CSIndex PE/股息多为 YYYYMMDD，指数/快照为 ISO）；
/// 统一成 ISO 并以后出现者为准，避免字符串比较把 2025 年当成“最新”。
fn normalize_series(series: Vec<(String, f64)>) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = series
        .into_iter()
        .filter_map(|(date, value)| normalize_date(&date).map(|date| (date, value)))
        .collect();
    // 保留同日多行，交由消费方判定“同值去重/不同值冲突”；
    // 不能在这里静默后行覆盖前行。
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn years_before(date: NaiveDate, years: i32) -> NaiveDate {
    let year = date.year() - years;
    NaiveDate::from_ymd_opt(year, date.month(), date.day())
        .or_else(|| NaiveDate::from_ymd_opt(year, date.month(), date.day().saturating_sub(1)))
        .or_else(|| NaiveDate::from_ymd_opt(year, date.month(), 28))
        .expect("合法年月日")
}

fn latest_non_negative(series: &[(String, f64)], date: &str) -> Option<(String, f64)> {
    let eval = parse_date(date).ok()?;
    series
        .iter()
        .filter(|(d, v)| {
            d.as_str() <= date
                && v.is_finite()
                && *v >= 0.0
                && *v <= crate::core::valuation::YIELD_MAX
        })
        .max_by(|(a, _), (b, _)| a.cmp(b))
        .filter(|(d, _)| {
            parse_date(d).is_ok_and(|dd| (eval - dd).num_days() <= crate::core::valuation::STALE_AFTER_DAYS)
        })
        .map(|(d, v)| (d.clone(), *v))
}

#[derive(Clone, Debug)]
struct PctOutcome {
    value: Option<Percentile>,
    as_of: Option<String>,
    status: Status,
    reason: Option<&'static str>,
}

fn percentile_of(values: &[f64], current: f64) -> f64 {
    let below = values.iter().filter(|v| **v < current).count() as f64;
    let equal = values.iter().filter(|v| **v == current).count() as f64;
    (below + 0.5 * equal) / values.len() as f64
}

#[derive(Clone, Debug)]
struct PeSeriesOutcome {
    latest: Option<f64>,
    as_of: Option<String>,
    percentile: Option<Percentile>,
    status: Status,
    reason: Option<&'static str>,
}

fn distinct_positive_bounded(values: &[f64], max_val: f64) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    for value in values {
        if value.is_finite()
            && *value > 0.0
            && *value <= max_val
            && !out.iter().any(|v| (*v - *value).abs() < 1e-9)
        {
            out.push(*value);
        }
    }
    out
}

fn distinct_positive(values: &[f64]) -> Vec<f64> {
    distinct_positive_bounded(values, f64::INFINITY)
}

/// PE 序列：同日不同值 → 冲突；最新行无效/为空不得回退旧值；
/// 最新有效日必须等于评估日；分位窗口只用无冲突且全值域有效的 PE（与 walk-forward 同口径）。
fn pe_series_outcome(series: &[(String, f64)], date: &str) -> PeSeriesOutcome {
    let Ok(eval) = parse_date(date) else {
        return PeSeriesOutcome {
            latest: None,
            as_of: None,
            percentile: None,
            status: Status::Missing,
            reason: Some(R_PE_HISTORY_MISSING),
        };
    };
    let (pe_days, _) = precompute_pe_days(series);
    pe_outcome_from_slices(&pe_days, date, eval)
}

fn pe_feature_from_outcome(outcome: &PeSeriesOutcome, source: &'static str) -> Feature<f64> {
    match outcome.latest {
        Some(value) => Feature::available(
            "index_pe",
            value,
            outcome.as_of.clone().unwrap_or_default(),
            source,
        ),
        None => Feature {
            metric: "index_pe",
            value: None,
            status: outcome.status,
            as_of: outcome.as_of.clone(),
            missing_reason: outcome.reason,
            source,
        },
    }
}

fn pct_from_pe_outcome(outcome: &PeSeriesOutcome) -> PctOutcome {
    PctOutcome {
        value: outcome.percentile.clone(),
        as_of: outcome.as_of.clone(),
        status: outcome.status,
        reason: outcome.reason,
    }
}

#[allow(dead_code)]
fn pe_feature(series: &[(String, f64)], date: &str) -> Feature<f64> {
    pe_feature_from_outcome(&pe_series_outcome(series, date), "csindex")
}

fn price_percentile_from_slices(dates: &[String], closes: &[f64], date: &str) -> PctOutcome {
    let end = dates.partition_point(|d| d.as_str() <= date);
    let start = end.saturating_sub(PRICE_PERCENTILE_BARS);
    let slice_dates = &dates[start..end];
    let slice_closes = &closes[start..end];
    let Some(last_date) = slice_dates.last().cloned() else {
        return PctOutcome {
            value: None,
            as_of: None,
            status: Status::Missing,
            reason: Some(R_PRICE_HISTORY_INSUFFICIENT),
        };
    };
    if slice_closes.len() < PRICE_PERCENTILE_BARS {
        return PctOutcome {
            value: None,
            as_of: Some(last_date),
            status: Status::InsufficientSample,
            reason: Some(R_PRICE_HISTORY_INSUFFICIENT),
        };
    }
    let current = *slice_closes.last().expect("非空切片");
    if last_date != date {
        return PctOutcome {
            value: None,
            as_of: Some(last_date),
            status: Status::Stale,
            reason: Some(R_PRICE_HISTORY_INSUFFICIENT),
        };
    }
    PctOutcome {
        value: Some(Percentile {
            pct: percentile_of(slice_closes, current),
            sample: slice_closes.len(),
        }),
        as_of: Some(last_date),
        status: Status::Available,
        reason: None,
    }
}

fn price_percentile(points: &[IndexPoint], date: &str) -> PctOutcome {
    let mut by_date: BTreeMap<String, f64> = BTreeMap::new();
    for p in points {
        let Some(day) = normalize_date(&p.date) else {
            continue;
        };
        if day.as_str() <= date && p.close.is_finite() && p.close > 0.0 {
            by_date.insert(day, p.close);
        }
    }
    let (dates, closes): (Vec<String>, Vec<f64>) = by_date.into_iter().unzip();
    price_percentile_from_slices(&dates, &closes, date)
}

fn volume_percentile_from_slices(dates: &[String], volumes: &[f64], date: &str) -> PctOutcome {
    let end = dates.partition_point(|d| d.as_str() <= date);
    let start = end.saturating_sub(MIN_VOLUME_SAMPLES);
    let slice_dates = &dates[start..end];
    let slice_vols = &volumes[start..end];
    if slice_vols
        .iter()
        .any(|volume| !volume.is_finite() || *volume <= 0.0)
    {
        return PctOutcome {
            value: None,
            as_of: Some(date.to_string()),
            status: Status::Missing,
            reason: Some(R_VOLUME_INVALID),
        };
    }
    let Some(last_date) = slice_dates.last().cloned() else {
        return PctOutcome {
            value: None,
            as_of: None,
            status: Status::Missing,
            reason: Some(R_SAMPLE_INSUFFICIENT),
        };
    };
    if last_date != date {
        return PctOutcome {
            value: None,
            as_of: Some(last_date),
            status: Status::Stale,
            reason: Some(R_VOLUME_INVALID),
        };
    }
    if slice_vols.len() < MIN_VOLUME_SAMPLES {
        return PctOutcome {
            value: None,
            as_of: Some(last_date),
            status: Status::InsufficientSample,
            reason: Some(R_SAMPLE_INSUFFICIENT),
        };
    }
    let current = *slice_vols.last().expect("非空切片");
    PctOutcome {
        value: Some(Percentile {
            pct: percentile_of(slice_vols, current),
            sample: slice_vols.len(),
        }),
        as_of: Some(last_date),
        status: Status::Available,
        reason: None,
    }
}

fn volume_percentile(points: &[IndexPoint], date: &str) -> PctOutcome {
    // 只看会参与分位计算的最近 MIN_VOLUME_SAMPLES 根日线：
    // 先按日期排序去重（后者覆盖前者），窗口内出现 0/非有限即缺失，更早的历史占位行不影响当前证据。
    let mut by_date: BTreeMap<String, f64> = BTreeMap::new();
    for p in points {
        let Some(day) = normalize_date(&p.date) else {
            continue;
        };
        if day.as_str() <= date {
            by_date.insert(day, p.volume);
        }
    }
    let (dates, volumes): (Vec<String>, Vec<f64>) = by_date.into_iter().unzip();
    volume_percentile_from_slices(&dates, &volumes, date)
}

fn pct_feature(
    metric: &'static str,
    outcome: PctOutcome,
    source: &'static str,
) -> Feature<Percentile> {
    if outcome.status == Status::Available {
        if let Some(value) = outcome.value {
            return Feature::available(
                metric,
                value,
                outcome.as_of.unwrap_or_default(),
                source,
            );
        }
    }
    Feature {
        metric,
        value: None,
        status: outcome.status,
        as_of: outcome.as_of,
        missing_reason: outcome.reason,
        source,
    }
}

fn value_map(series: &[(String, f64)], eval: &str) -> BTreeMap<String, f64> {
    let mut by_date: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for (raw_date, value) in series {
        let Some(day) = normalize_date(raw_date) else {
            continue;
        };
        if day.as_str() > eval {
            continue;
        }
        by_date.entry(day).or_default().push(*value);
    }
    by_date
        .into_iter()
        .filter_map(|(date, values)| {
            if values.iter().any(|v| !v.is_finite() || *v <= 0.0) {
                return None;
            }
            let unique = distinct_positive(&values);
            if unique.len() == 1 {
                Some((date, unique[0]))
            } else {
                None
            }
        })
        .collect()
}

fn erp_from_common(
    common: Option<(String, f64, f64)>,
    date: &str,
    source: &'static str,
) -> Feature<f64> {
    let Some((common_date, pe_value, bond_value)) = common else {
        return Feature::missing("index_erp", R_NO_COMMON_DATE, "—");
    };
    // P1-07：共同日落后评估日超过 ERP_MAX_LAG_DAYS 时不出值，与 snapshot_feature 同口径。
    let aligned = match (parse_date(&common_date), parse_date(date)) {
        (Ok(common_day), Ok(eval_day)) => {
            (eval_day - common_day).num_days().abs() <= ERP_MAX_LAG_DAYS
        }
        _ => false,
    };
    if !aligned {
        return Feature::missing("index_erp", R_HISTORICAL_SNAPSHOT, source);
    }
    if !(pe_value > 0.0 && pe_value <= crate::core::valuation::PE_MAX)
        || !(bond_value > 0.0 && bond_value <= crate::core::valuation::YIELD_MAX)
    {
        return Feature::missing("index_erp", R_INVALID_VALUE, source);
    }
    let value = 100.0 / pe_value - bond_value;
    if !value.is_finite() {
        return Feature::missing("index_erp", R_INVALID_VALUE, "—");
    }
    Feature::available("index_erp", value, common_date, source)
}

fn pb_series_outcome(series: &[(String, f64)], date: &str) -> PeSeriesOutcome {
    let Ok(eval) = parse_date(date) else {
        return PeSeriesOutcome {
            latest: None,
            as_of: None,
            percentile: None,
            status: Status::Missing,
            reason: Some(R_PB_HISTORY_MISSING),
        };
    };
    let (days, _) = precompute_valuation_days(series, 200.0);
    pb_outcome_from_slices(&days, date, eval)
}

fn pb_feature_from_outcome(outcome: &PeSeriesOutcome) -> Feature<f64> {
    match outcome.latest {
        Some(value) => Feature::available(
            "index_pb",
            value,
            outcome.as_of.clone().unwrap_or_default(),
            "danjuan + sqlite",
        ),
        None => Feature {
            metric: "index_pb",
            value: None,
            status: outcome.status,
            as_of: outcome.as_of.clone(),
            missing_reason: outcome.reason,
            source: "—",
        },
    }
}

fn precompute_valuation_days(
    series: &[(String, f64)],
    max_val: f64,
) -> (Vec<PrecomputedPeDay>, Vec<(String, f64)>) {
    let mut by_date: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for (raw_date, value) in series {
        let Some(day) = normalize_date(raw_date) else {
            continue;
        };
        by_date.entry(day).or_default().push(*value);
    }
    let mut days = Vec::with_capacity(by_date.len());
    let mut valid = Vec::with_capacity(by_date.len());
    for (date, rows) in by_date {
        let unique = distinct_positive_bounded(&rows, max_val);
        let conflict = unique.len() > 1;
        let latest_invalid = rows
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.0 || *value > max_val);
        let unique_positive = if unique.len() == 1 {
            Some(unique[0])
        } else {
            None
        };
        if !conflict && !latest_invalid {
            if let Some(val) = unique_positive {
                valid.push((date.clone(), val));
            }
        }
        days.push(PrecomputedPeDay {
            date,
            conflict,
            latest_invalid,
            unique_positive,
        });
    }
    (days, valid)
}

fn pb_outcome_from_slices(days: &[PrecomputedPeDay], date: &str, eval: NaiveDate) -> PeSeriesOutcome {
    let end = days.partition_point(|e| e.date.as_str() <= date);
    let Some(last) = end.checked_sub(1).map(|i| &days[i]) else {
        return PeSeriesOutcome {
            latest: None,
            as_of: None,
            percentile: None,
            status: Status::Missing,
            reason: Some(R_PB_HISTORY_MISSING),
        };
    };
    if last.conflict {
        return PeSeriesOutcome {
            latest: None,
            as_of: Some(last.date.clone()),
            percentile: None,
            status: Status::Missing,
            reason: Some(R_PB_DATE_CONFLICT),
        };
    }
    if last.latest_invalid {
        return PeSeriesOutcome {
            latest: None,
            as_of: Some(last.date.clone()),
            percentile: None,
            status: Status::Missing,
            reason: Some(R_PB_LATEST_INVALID),
        };
    }
    let Some(latest) = last.unique_positive else {
        return PeSeriesOutcome {
            latest: None,
            as_of: Some(last.date.clone()),
            percentile: None,
            status: Status::Missing,
            reason: Some(R_PB_LATEST_INVALID),
        };
    };
    if last.date != date {
        return PeSeriesOutcome {
            latest: None,
            as_of: Some(last.date.clone()),
            percentile: None,
            status: Status::Stale,
            reason: Some(R_PB_STALE),
        };
    }
    let start = years_before(
        eval,
        crate::core::compass::PE_PERCENTILE_WINDOW_YEARS as i32,
    )
    .format("%Y-%m-%d")
    .to_string();
    let lo = days[..end].partition_point(|e| e.date.as_str() < start.as_str());
    let values: Vec<f64> = days[lo..end]
        .iter()
        .filter(|e| !e.conflict && !e.latest_invalid)
        .filter_map(|e| e.unique_positive)
        .collect();
    if values.len() < PE_MIN_SAMPLES {
        return PeSeriesOutcome {
            latest: Some(latest),
            as_of: Some(last.date.clone()),
            percentile: None,
            status: Status::InsufficientSample,
            reason: Some(R_SAMPLE_INSUFFICIENT),
        };
    }
    PeSeriesOutcome {
        latest: Some(latest),
        as_of: Some(last.date.clone()),
        percentile: Some(Percentile {
            pct: percentile_of(&values, latest),
            sample: values.len(),
        }),
        status: Status::Available,
        reason: None,
    }
}

fn erp_preflight(parts: &IndexParts, pe_outcome: Option<&PeSeriesOutcome>) -> Option<Feature<f64>> {
    let Some(pe_outcome) = pe_outcome else {
        return Some(Feature::missing("index_erp", R_PE_HISTORY_MISSING, "—"));
    };
    if pe_outcome.latest.is_none() {
        return Some(Feature {
            metric: "index_erp",
            value: None,
            status: pe_outcome.status,
            as_of: pe_outcome.as_of.clone(),
            missing_reason: Some(pe_outcome.reason.unwrap_or(R_PE_LATEST_INVALID)),
            source: "valuation + 国债",
        });
    }
    if parts.bond.is_empty() {
        return Some(Feature::missing("index_erp", R_BOND10_UNAVAILABLE, "—"));
    }
    None
}

fn erp_feature(
    parts: &IndexParts,
    date: &str,
    pe_outcome: Option<&PeSeriesOutcome>,
) -> Feature<f64> {
    if let Some(early) = erp_preflight(parts, pe_outcome) {
        return early;
    }
    let pe_map = value_map(&parts.pe, date);
    let bond_map = value_map(&parts.bond, date);
    let common = pe_map
        .keys()
        .rev()
        .find(|day| bond_map.contains_key(*day))
        .map(|day| (day.clone(), pe_map[day], bond_map[day]));
    erp_from_common(common, date, parts.effective_erp_source())
}

fn dy_spread_from_common(
    common: Option<(String, f64, f64)>,
    date: &str,
    source: &'static str,
) -> Feature<f64> {
    let Some((common_date, dy_value, bond_value)) = common else {
        return Feature::missing("index_dy_spread", R_NO_COMMON_DATE, "—");
    };
    let aligned = match (parse_date(&common_date), parse_date(date)) {
        (Ok(common_day), Ok(eval_day)) => {
            (eval_day - common_day).num_days().abs() <= ERP_MAX_LAG_DAYS
        }
        _ => false,
    };
    if !aligned {
        return Feature::missing("index_dy_spread", R_HISTORICAL_SNAPSHOT, source);
    }
    if !(dy_value.is_finite() && dy_value > 0.0 && dy_value <= crate::core::valuation::YIELD_MAX)
        || !(bond_value > 0.0 && bond_value <= crate::core::valuation::YIELD_MAX)
    {
        return Feature::missing("index_dy_spread", R_INVALID_VALUE, source);
    }
    let value = dy_value - bond_value;
    if !value.is_finite() {
        return Feature::missing("index_dy_spread", R_INVALID_VALUE, "—");
    }
    Feature::available("index_dy_spread", value, common_date, source)
}

fn dy_spread_preflight(parts: &IndexParts) -> Option<Feature<f64>> {
    if parts.dividend.is_empty() {
        return Some(Feature::missing(
            "index_dy_spread",
            R_DIVIDEND_HISTORY_MISSING,
            "—",
        ));
    }
    if parts.bond.is_empty() {
        return Some(Feature::missing("index_dy_spread", R_BOND10_UNAVAILABLE, "—"));
    }
    None
}

fn dy_spread_feature(parts: &IndexParts, date: &str) -> Feature<f64> {
    if let Some(early) = dy_spread_preflight(parts) {
        return early;
    }
    let div_map = value_map(&parts.dividend, date);
    let bond_map = value_map(&parts.bond, date);
    let common = div_map
        .keys()
        .rev()
        .find(|day| bond_map.contains_key(*day))
        .map(|day| (day.clone(), div_map[day], bond_map[day]));
    dy_spread_from_common(common, date, parts.effective_dy_spread_source())
}

fn snapshot_feature(
    metric: &'static str,
    snapshot: &Option<(String, f64)>,
    date: &str,
    source: &'static str,
) -> Feature<f64> {
    match snapshot {
        Some((as_of, value)) if as_of.as_str() <= date => {
            let aligned = match (parse_date(as_of), parse_date(date)) {
                (Ok(snapshot_day), Ok(eval_day)) => (eval_day - snapshot_day).num_days().abs() <= 7,
                _ => false,
            };
            if aligned {
                Feature::available(metric, *value, as_of.clone(), source)
            } else {
                Feature::missing(metric, R_HISTORICAL_SNAPSHOT, source)
            }
        }
        Some(_) => Feature::missing(metric, R_HISTORICAL_SNAPSHOT, source),
        None => Feature::missing(metric, R_SNAPSHOT_UNAVAILABLE, source),
    }
}

fn etf_fee_feature(etf: &Option<EtfEvidence>, date: &str) -> Feature<f64> {
    match etf {
        Some(e) if date >= e.verified_at.as_str() => Feature::available(
            "etf_fee",
            e.total_fee_pct(),
            e.verified_at.clone(),
            "fund profile/readiness",
        ),
        Some(_) => Feature::missing("etf_fee", R_HISTORICAL_PRODUCT, "—"),
        None => Feature::missing("etf_fee", R_NO_VERIFIED_ETF, "—"),
    }
}

fn etf_scale_feature(etf: &Option<EtfEvidence>, date: &str) -> Feature<f64> {
    match etf {
        Some(e) => match (&e.scale_yi, &e.scale_as_of) {
            (Some(scale), Some(scale_as_of))
                if date >= e.verified_at.as_str() && date >= scale_as_of.as_str() =>
            {
                Feature::available(
                    "etf_scale",
                    *scale,
                    scale_as_of.clone(),
                    "fund profile/readiness",
                )
            }
            _ => Feature::missing("etf_scale", R_NO_ETF_SCALE, "—"),
        },
        None => Feature::missing("etf_scale", R_NO_VERIFIED_ETF, "—"),
    }
}

fn static_etf_reason(reason: &str) -> &'static str {
    match reason {
        "NAV_LAGS_CLOSE" => "NAV_LAGS_CLOSE",
        "DATA_STALE" => "DATA_STALE",
        "NO_COMMON_DATE" => "NO_COMMON_DATE",
        "FUTURE_DATA" => "FUTURE_DATA",
        "NAV_INVALID" => "NAV_INVALID",
        "NAV_UNAVAILABLE" => "NAV_UNAVAILABLE",
        "QUOTE_UNAVAILABLE" => "QUOTE_UNAVAILABLE",
        "INDEX_UNAVAILABLE" => "INDEX_UNAVAILABLE",
        "TRACKING_DATE_GAP" => "TRACKING_DATE_GAP",
        "TRACKING_NOT_ADJACENT" => "TRACKING_NOT_ADJACENT",
        "TRACKING_DIVIDEND_EVENT" => "TRACKING_DIVIDEND_EVENT",
        "TRACKING_SAMPLE_INSUFFICIENT" => "TRACKING_SAMPLE_INSUFFICIENT",
        "TRACKING_NON_FINITE" => "TRACKING_NON_FINITE",
        "TRACKING_STALE" => "TRACKING_STALE",
        _ => R_NOT_PROVIDED,
    }
}

fn etf_liquidity_feature(parts: &IndexParts, date: &str) -> Feature<f64> {
    let Some(e) = &parts.etf else {
        return Feature::missing("etf_liquidity_20d", R_NO_VERIFIED_ETF, "—");
    };
    if date < e.verified_at.as_str() {
        return Feature::missing("etf_liquidity_20d", R_HISTORICAL_PRODUCT, "—");
    }
    let mut by_date: BTreeMap<String, f64> = BTreeMap::new();
    for p in &parts.etf_daily {
        let Some(d) = normalize_date(&p.date) else { continue };
        if d.as_str() > date {
            continue;
        }
        if let Some(amt) = p.amount_yi.filter(|a| a.is_finite() && *a >= 0.0) {
            by_date.insert(d, amt);
        }
    }
    if by_date.is_empty() {
        return Feature::missing(
            "etf_liquidity_20d",
            crate::core::compass::R_NO_ETF_AMOUNT_HISTORY,
            "—",
        );
    }
    let amounts: Vec<(String, f64)> = by_date.into_iter().collect();
    if amounts.len() < 20 {
        return Feature {
            metric: "etf_liquidity_20d",
            value: None,
            status: Status::InsufficientSample,
            as_of: amounts.last().map(|r| r.0.clone()),
            missing_reason: Some(R_ETF_LIQUIDITY_INSUFFICIENT),
            source: "eastmoney ETF kline",
        };
    }
    let window = &amounts[amounts.len() - 20..];
    let last_day = window.last().unwrap().0.clone();
    if let (Ok(eval), Ok(ld)) = (parse_date(date), parse_date(&last_day)) {
        if (eval - ld).num_days() > crate::core::valuation::STALE_AFTER_DAYS {
            return Feature {
                metric: "etf_liquidity_20d",
                value: None,
                status: Status::Stale,
                as_of: Some(last_day),
                missing_reason: Some("DATA_STALE"),
                source: "eastmoney ETF kline",
            };
        }
    }
    let avg = window.iter().map(|r| r.1).sum::<f64>() / 20.0;
    Feature::available(
        "etf_liquidity_20d",
        avg,
        last_day,
        "eastmoney ETF kline",
    )
}

fn etf_product_live_features(
    parts: &IndexParts,
    date: &str,
) -> (Feature<f64>, Feature<f64>) {
    let Some(e) = &parts.etf else {
        return (
            Feature::missing("etf_premium_discount", R_NO_VERIFIED_ETF, "—"),
            Feature::missing("etf_tracking_error", R_NO_VERIFIED_ETF, "—"),
        );
    };
    if date < e.verified_at.as_str() {
        return (
            Feature::missing("etf_premium_discount", R_HISTORICAL_PRODUCT, "—"),
            Feature::missing("etf_tracking_error", R_HISTORICAL_PRODUCT, "—"),
        );
    }
    let Ok(eval) = parse_date(date) else {
        return (
            Feature::missing("etf_premium_discount", R_NOT_PROVIDED, "—"),
            Feature::missing("etf_tracking_error", R_NOT_PROVIDED, "—"),
        );
    };
    if parts.etf_nav.is_empty() {
        return (
            Feature::missing("etf_premium_discount", "NAV_UNAVAILABLE", "—"),
            Feature::missing("etf_tracking_error", "NAV_UNAVAILABLE", "—"),
        );
    }
    let etf_close_series = crate::core::etf_metrics::normalize_close_series(
        &parts
            .etf_daily
            .iter()
            .map(|p| (p.date.clone(), p.close))
            .collect::<Vec<_>>(),
    );
    let premium = if etf_close_series.is_empty() {
        Feature::missing("etf_premium_discount", "QUOTE_UNAVAILABLE", "—")
    } else {
        let p = crate::core::etf_metrics::premium_assess(&etf_close_series, &parts.etf_nav, eval);
        match (p.status, p.value) {
            (Status::Available, Some(v)) => Feature::available(
                "etf_premium_discount",
                v,
                p.as_of.unwrap_or_else(|| date.to_string()),
                "eastmoney_fund+etf_daily",
            ),
            (st, _) => Feature {
                metric: "etf_premium_discount",
                value: None,
                status: st,
                as_of: p.as_of,
                missing_reason: Some(static_etf_reason(&p.reason)),
                source: "eastmoney_fund+etf_daily",
            },
        }
    };

    let idx_close_series = crate::core::etf_metrics::normalize_close_series(
        &parts
            .points
            .iter()
            .map(|p| (p.date.clone(), p.close))
            .collect::<Vec<_>>(),
    );
    let tracking = if idx_close_series.is_empty() {
        Feature::missing("etf_tracking_error", "INDEX_UNAVAILABLE", "—")
    } else {
        let t = crate::core::etf_metrics::tracking_assess_with_dividends(
            &parts.etf_nav,
            &idx_close_series,
            eval,
            &parts.etf_dividend_dates,
        );
        match (t.status, t.error_annualized) {
            (Status::Available, Some(err_ann)) => Feature::available(
                "etf_tracking_error",
                err_ann,
                t.end.unwrap_or_else(|| date.to_string()),
                "eastmoney_fund+IndexDaily",
            ),
            (st, _) => Feature {
                metric: "etf_tracking_error",
                value: None,
                status: st,
                as_of: t.end,
                missing_reason: Some(static_etf_reason(&t.reason)),
                source: "eastmoney_fund+IndexDaily",
            },
        }
    };
    (premium, tracking)
}

struct PrecomputedPeDay {
    date: String,
    conflict: bool,
    latest_invalid: bool,
    unique_positive: Option<f64>,
}

struct PrecomputedMacd {
    complete_from: Vec<NaiveDate>,
    as_ofs: Vec<String>,
    dif: Vec<f64>,
    dea: Vec<f64>,
}

impl PrecomputedMacd {
    fn from_points(points: &[IndexPoint], period: BarPeriod, max_date: &str) -> Result<Self, String> {
        let cal = crate::core::compass::default_bar_calendar();
        let bars = crate::core::compass::build_bars_with_calendar(points, period, max_date, Some(cal))?;
        let mut complete_from = Vec::with_capacity(bars.len());
        let mut as_ofs = Vec::with_capacity(bars.len());
        let mut closes = Vec::with_capacity(bars.len());
        for bar in &bars {
            let end_date = parse_date(&bar.end)?;
            complete_from.push(crate::core::compass::bar_complete_from_date(
                end_date,
                period,
                Some(cal),
            ));
            as_ofs.push(bar.end.clone());
            closes.push(bar.close);
        }
        let (dif, dea) = if closes.is_empty() {
            (Vec::new(), Vec::new())
        } else {
            let ema12 = crate::core::compass::ema(&closes, 12);
            let ema26 = crate::core::compass::ema(&closes, 26);
            let dif: Vec<f64> = ema12.iter().zip(ema26.iter()).map(|(a, b)| a - b).collect();
            let dea = crate::core::compass::ema(&dif, 9);
            (dif, dea)
        };
        Ok(Self {
            complete_from,
            as_ofs,
            dif,
            dea,
        })
    }

    fn feature_at(&self, period: BarPeriod, eval: NaiveDate) -> Feature<MacdPoint> {
        let metric = match period {
            BarPeriod::Weekly => "macd_weekly",
            BarPeriod::Monthly => "macd_monthly",
        };
        let completed_count = self.complete_from.partition_point(|d| *d <= eval);
        let as_of_bar = completed_count
            .checked_sub(1)
            .map(|i| self.as_ofs[i].clone());
        if completed_count < MIN_MACD_BARS {
            return Feature {
                metric,
                value: None,
                status: Status::InsufficientSample,
                as_of: as_of_bar,
                missing_reason: Some(R_INSUFFICIENT_COMPLETED_BARS),
                source: "IndexDaily",
            };
        }
        let last = completed_count - 1;
        let dif = self.dif[last];
        let dea = self.dea[last];
        let hist = 2.0 * (dif - dea);
        Feature::available(
            metric,
            MacdPoint {
                dif,
                dea,
                hist,
                bars_used: completed_count,
            },
            self.as_ofs[last].clone(),
            "IndexDaily",
        )
    }
}

fn precompute_pe_days(series: &[(String, f64)]) -> (Vec<PrecomputedPeDay>, Vec<(String, f64)>) {
    let mut by_date: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for (raw_date, value) in series {
        let Some(day) = normalize_date(raw_date) else {
            continue;
        };
        by_date.entry(day).or_default().push(*value);
    }
    let mut days = Vec::with_capacity(by_date.len());
    let mut valid = Vec::with_capacity(by_date.len());
    for (date, rows) in by_date {
        let unique = distinct_positive_bounded(&rows, crate::core::valuation::PE_MAX);
        let conflict = unique.len() > 1;
        let latest_invalid = rows.iter().any(|value| {
            !value.is_finite() || *value <= 0.0 || *value > crate::core::valuation::PE_MAX
        });
        let unique_positive = if unique.len() == 1 {
            Some(unique[0])
        } else {
            None
        };
        if !conflict && !latest_invalid {
            if let Some(val) = unique_positive {
                valid.push((date.clone(), val));
            }
        }
        days.push(PrecomputedPeDay {
            date,
            conflict,
            latest_invalid,
            unique_positive,
        });
    }
    (days, valid)
}

fn precompute_value_series(series: &[(String, f64)]) -> Vec<(String, f64)> {
    let mut by_date: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for (raw_date, value) in series {
        let Some(day) = normalize_date(raw_date) else {
            continue;
        };
        by_date.entry(day).or_default().push(*value);
    }
    by_date
        .into_iter()
        .filter_map(|(date, values)| {
            if values.iter().any(|v| !v.is_finite() || *v <= 0.0) {
                return None;
            }
            let unique = distinct_positive(&values);
            if unique.len() == 1 {
                Some((date, unique[0]))
            } else {
                None
            }
        })
        .collect()
}

fn pe_outcome_from_slices(pe_days: &[PrecomputedPeDay], date: &str, eval: NaiveDate) -> PeSeriesOutcome {
    let end = pe_days.partition_point(|e| e.date.as_str() <= date);
    let Some(last) = end.checked_sub(1).map(|i| &pe_days[i]) else {
        return PeSeriesOutcome {
            latest: None,
            as_of: None,
            percentile: None,
            status: Status::Missing,
            reason: Some(R_PE_HISTORY_MISSING),
        };
    };
    if last.conflict {
        return PeSeriesOutcome {
            latest: None,
            as_of: Some(last.date.clone()),
            percentile: None,
            status: Status::Missing,
            reason: Some(R_PE_DATE_CONFLICT),
        };
    }
    if last.latest_invalid {
        return PeSeriesOutcome {
            latest: None,
            as_of: Some(last.date.clone()),
            percentile: None,
            status: Status::Missing,
            reason: Some(R_PE_LATEST_INVALID),
        };
    }
    let Some(latest) = last.unique_positive else {
        return PeSeriesOutcome {
            latest: None,
            as_of: Some(last.date.clone()),
            percentile: None,
            status: Status::Missing,
            reason: Some(R_PE_LATEST_INVALID),
        };
    };
    if last.date != date {
        return PeSeriesOutcome {
            latest: None,
            as_of: Some(last.date.clone()),
            percentile: None,
            status: Status::Stale,
            reason: Some(R_PE_STALE),
        };
    }
    let start = years_before(
        eval,
        crate::core::compass::PE_PERCENTILE_WINDOW_YEARS as i32,
    )
    .format("%Y-%m-%d")
    .to_string();
    let lo = pe_days[..end].partition_point(|e| e.date.as_str() < start.as_str());
    let values: Vec<f64> = pe_days[lo..end]
        .iter()
        .filter(|e| !e.conflict && !e.latest_invalid)
        .filter_map(|e| e.unique_positive)
        .collect();
    if values.len() < PE_MIN_SAMPLES {
        return PeSeriesOutcome {
            latest: Some(latest),
            as_of: Some(last.date.clone()),
            percentile: None,
            status: Status::InsufficientSample,
            reason: Some(R_SAMPLE_INSUFFICIENT),
        };
    }
    PeSeriesOutcome {
        latest: Some(latest),
        as_of: Some(last.date.clone()),
        percentile: Some(Percentile {
            pct: percentile_of(&values, latest),
            sample: values.len(),
        }),
        status: Status::Available,
        reason: None,
    }
}

fn erp_from_slices(
    parts: &IndexParts,
    date: &str,
    pe_outcome: Option<&PeSeriesOutcome>,
    pe_valid: &[(String, f64)],
    bond_valid: &[(String, f64)],
) -> Feature<f64> {
    if let Some(early) = erp_preflight(parts, pe_outcome) {
        return early;
    }
    let mut i = pe_valid.partition_point(|(d, _)| d.as_str() <= date);
    let mut j = bond_valid.partition_point(|(d, _)| d.as_str() <= date);
    let mut common: Option<(String, f64, f64)> = None;
    while i > 0 && j > 0 {
        match pe_valid[i - 1].0.cmp(&bond_valid[j - 1].0) {
            std::cmp::Ordering::Equal => {
                common = Some((
                    pe_valid[i - 1].0.clone(),
                    pe_valid[i - 1].1,
                    bond_valid[j - 1].1,
                ));
                break;
            }
            std::cmp::Ordering::Greater => i -= 1,
            std::cmp::Ordering::Less => j -= 1,
        }
    }
    erp_from_common(common, date, parts.effective_erp_source())
}

fn dy_spread_from_slices(
    parts: &IndexParts,
    date: &str,
    div_valid: &[(String, f64)],
    bond_valid: &[(String, f64)],
) -> Feature<f64> {
    if let Some(early) = dy_spread_preflight(parts) {
        return early;
    }
    let mut i = div_valid.partition_point(|(d, _)| d.as_str() <= date);
    let mut j = bond_valid.partition_point(|(d, _)| d.as_str() <= date);
    let mut common: Option<(String, f64, f64)> = None;
    while i > 0 && j > 0 {
        match div_valid[i - 1].0.cmp(&bond_valid[j - 1].0) {
            std::cmp::Ordering::Equal => {
                common = Some((
                    div_valid[i - 1].0.clone(),
                    div_valid[i - 1].1,
                    bond_valid[j - 1].1,
                ));
                break;
            }
            std::cmp::Ordering::Greater => i -= 1,
            std::cmp::Ordering::Less => j -= 1,
        }
    }
    dy_spread_from_common(common, date, parts.effective_dy_spread_source())
}

fn ma200_from_slices(dates: &[String], closes: &[f64], date: &str) -> Feature<Ma200Point> {
    let end = dates.partition_point(|d| d.as_str() <= date);
    let last_date = end.checked_sub(1).map(|i| dates[i].clone());
    if end < MIN_MA200_SAMPLES {
        return Feature {
            metric: "ma200",
            value: None,
            status: Status::InsufficientSample,
            as_of: last_date,
            missing_reason: Some(R_SAMPLE_INSUFFICIENT),
            source: "IndexDaily",
        };
    }
    let last_str = last_date.expect("样本非空必有日期");
    if let (Ok(eval), Ok(ld)) = (parse_date(date), parse_date(&last_str)) {
        if (eval - ld).num_days() > crate::core::valuation::STALE_AFTER_DAYS {
            return Feature {
                metric: "ma200",
                value: None,
                status: Status::Stale,
                as_of: Some(last_str),
                missing_reason: Some("DATA_STALE"),
                source: "IndexDaily",
            };
        }
    }
    let close = closes[end - 1];
    let window = &closes[end - MIN_MA200_SAMPLES..end];
    let ma200 = window.iter().sum::<f64>() / window.len() as f64;
    Feature::available(
        "ma200",
        Ma200Point {
            close,
            ma200,
            samples: end,
        },
        last_str,
        "IndexDaily",
    )
}

#[allow(clippy::too_many_arguments)]
fn assemble_compass_input(
    parts: &IndexParts,
    date: &str,
    dividend: Option<(String, f64)>,
    pe_outcome: Option<PeSeriesOutcome>,
    pb_outcome: Option<PeSeriesOutcome>,
    erp: Feature<f64>,
    dy_spread: Feature<f64>,
    price_pct: PctOutcome,
    volume_pct: PctOutcome,
    ma200: Feature<Ma200Point>,
    macd_weekly: Feature<MacdPoint>,
    macd_monthly: Feature<MacdPoint>,
) -> CompassInput {
    let mut input = CompassInput::empty(parts.index_code, date);
    let pe_pct = pe_outcome
        .as_ref()
        .map(pct_from_pe_outcome)
        .unwrap_or(PctOutcome {
            value: None,
            as_of: None,
            status: Status::Missing,
            reason: Some(R_PE_HISTORY_MISSING),
        });
    let pb_pct = pb_outcome
        .as_ref()
        .map(pct_from_pe_outcome)
        .unwrap_or(PctOutcome {
            value: None,
            as_of: None,
            status: Status::Missing,
            reason: Some(R_PB_HISTORY_MISSING),
        });
    let pe_src = parts.effective_pe_source();
    let div_src = parts.effective_dividend_source();
    input.pe = match pe_outcome.as_ref() {
        None => Feature::missing("index_pe", R_PE_HISTORY_MISSING, "—"),
        Some(outcome) => pe_feature_from_outcome(outcome, pe_src),
    };
    input.pb = match pb_outcome.as_ref() {
        None => Feature::missing("index_pb", R_PB_HISTORY_MISSING, "—"),
        Some(outcome) => pb_feature_from_outcome(outcome),
    };
    input.pb_percentile = pct_feature("index_pb_percentile", pb_pct, "danjuan + sqlite");
    input.dividend_yield = match dividend {
        Some((as_of, value)) => Feature::available(
            "index_dividend_yield",
            value,
            as_of,
            div_src,
        ),
        None => Feature::missing("index_dividend_yield", R_DIVIDEND_HISTORY_MISSING, "—"),
    };
    input.erp = erp;
    input.dy_spread = dy_spread;
    input.pe_percentile = pct_feature("index_pe_percentile", pe_pct, pe_src);
    input.price_percentile = pct_feature("price_percentile", price_pct, parts.history_source());
    input.ma200 = ma200;
    input.macd_weekly = macd_weekly;
    input.macd_monthly = macd_monthly;
    input.volume_percentile = pct_feature("volume_percentile", volume_pct, "IndexDaily");

    input.etf_fee = etf_fee_feature(&parts.etf, date);
    input.etf_scale = etf_scale_feature(&parts.etf, date);
    input.etf_liquidity = etf_liquidity_feature(parts, date);
    let (etf_premium, etf_tracking_error) = etf_product_live_features(parts, date);
    input.etf_premium = etf_premium;
    input.etf_tracking_error = etf_tracking_error;

    input.margin = snapshot_feature("margin_market_balance", &parts.margin, date, "eastmoney");
    input.margin_pct_float = snapshot_feature(
        "margin_pct_float",
        &parts.margin_pct_float,
        date,
        "eastmoney",
    );
    input.ah_premium = snapshot_feature("ah_premium", &parts.ah_premium, date, "eastmoney/HSAHP");
    input.ah_premium_pct =
        snapshot_feature("ah_premium_pct", &parts.ah_premium_pct, date, "eastmoney/HSAHP");
    input.valuation_scissors = snapshot_feature(
        "valuation_scissors",
        &parts.valuation_scissors,
        date,
        "csindex",
    );
    input.breadth = snapshot_feature(
        "market_advance_decline",
        &parts.breadth,
        date,
        "eastmoney/legu",
    );
    input.quality.roe = Feature::missing("index_weighted_roe", "NO_FUNDAMENTAL_WEIGHTS", "—");
    input.quality.earnings_growth =
        Feature::missing("index_earnings_growth", "NO_FUNDAMENTAL_SERIES", "—");
    input.quality.payout_ratio =
        Feature::missing("index_payout_ratio", "NO_DIVIDEND_PAYOUT_SERIES", "—");
    input.discipline = DisciplinePlan::empty();
    input
}

/// 用真实/合成 parts 装配同一指数的逐日输入。测试只用合成 parts，不联网。
pub fn build_inputs(parts: &IndexParts) -> Result<Vec<CompassInput>, String> {
    let mut points_by_date: BTreeMap<NaiveDate, IndexPoint> = BTreeMap::new();
    for p in &parts.points {
        let d = parse_date(&p.date)?;
        let mut normalized = p.clone();
        normalized.date = d.format("%Y-%m-%d").to_string();
        points_by_date.insert(d, normalized);
    }
    if points_by_date.len() <= MIN_MA200_SAMPLES {
        return Ok(Vec::new());
    }
    let sorted_points: Vec<IndexPoint> = points_by_date.into_values().collect();
    let max_date = &sorted_points.last().expect("非空").date;
    // 对全部原始点做一次完整合法性校验并预构建周/月 MACD 前缀，保持与逐日 build_input 等价。
    let weekly_macd = PrecomputedMacd::from_points(&parts.points, BarPeriod::Weekly, max_date)?;
    let monthly_macd = PrecomputedMacd::from_points(&parts.points, BarPeriod::Monthly, max_date)?;

    let point_dates: Vec<String> = sorted_points.iter().map(|p| p.date.clone()).collect();
    let point_naive_dates: Vec<NaiveDate> = sorted_points
        .iter()
        .map(|p| parse_date(&p.date))
        .collect::<Result<Vec<_>, _>>()?;
    let point_closes: Vec<f64> = sorted_points.iter().map(|p| p.close).collect();
    let point_volumes: Vec<f64> = sorted_points.iter().map(|p| p.volume).collect();

    let (pe_days, pe_valid) = precompute_pe_days(&parts.pe);
    let (pb_days, _) = precompute_valuation_days(&parts.pb, 200.0);
    let bond_valid = precompute_value_series(&parts.bond);
    let div_valid = precompute_value_series(&parts.dividend);
    let div_sorted: Vec<(String, f64)> = div_valid
        .iter()
        .filter(|(_, v)| v.is_finite() && *v >= 0.0 && *v <= crate::core::valuation::YIELD_MAX)
        .cloned()
        .collect();

    let mut inputs = Vec::with_capacity(sorted_points.len() - MIN_MA200_SAMPLES);
    for idx in MIN_MA200_SAMPLES..sorted_points.len() {
        let date = &point_dates[idx];
        let eval = point_naive_dates[idx];

        let div_end = div_sorted.partition_point(|(d, _)| d.as_str() <= date.as_str());
        let dividend = div_end.checked_sub(1).map(|i| div_sorted[i].clone());
        let pe_outcome = (!parts.pe.is_empty()).then(|| pe_outcome_from_slices(&pe_days, date, eval));
        let pb_outcome = (!parts.pb.is_empty()).then(|| pb_outcome_from_slices(&pb_days, date, eval));
        let erp = erp_from_slices(parts, date, pe_outcome.as_ref(), &pe_valid, &bond_valid);
        let dy_spread = dy_spread_from_slices(parts, date, &div_valid, &bond_valid);
        let price_pct = price_percentile_from_slices(&point_dates, &point_closes, date);
        let volume_pct = volume_percentile_from_slices(&point_dates, &point_volumes, date);
        let ma200 = ma200_from_slices(&point_dates, &point_closes, date);
        let macd_weekly = weekly_macd.feature_at(BarPeriod::Weekly, eval);
        let macd_monthly = monthly_macd.feature_at(BarPeriod::Monthly, eval);

        let input = assemble_compass_input(
            parts,
            date,
            dividend,
            pe_outcome,
            pb_outcome,
            erp,
            dy_spread,
            price_pct,
            volume_pct,
            ma200,
            macd_weekly,
            macd_monthly,
        );

        if !parts.pe.is_empty() && input.pe_percentile.value.is_none() {
            continue;
        }
        inputs.push(input);
    }
    Ok(inputs)
}

fn build_input(parts: &IndexParts, date: &str) -> Result<CompassInput, String> {
    let dividend = latest_non_negative(&parts.dividend, date);
    let pe_outcome = (!parts.pe.is_empty()).then(|| pe_series_outcome(&parts.pe, date));
    let pb_outcome = (!parts.pb.is_empty()).then(|| pb_series_outcome(&parts.pb, date));
    let erp = erp_feature(parts, date, pe_outcome.as_ref());
    let dy_spread = dy_spread_feature(parts, date);
    let price_pct = price_percentile(&parts.points, date);
    let volume_pct = volume_percentile(&parts.points, date);
    let ma200 = ma200_feature(&parts.points, date)?;
    let macd_weekly = macd_feature(&parts.points, BarPeriod::Weekly, date)?;
    let macd_monthly = macd_feature(&parts.points, BarPeriod::Monthly, date)?;
    Ok(assemble_compass_input(
        parts,
        date,
        dividend,
        pe_outcome,
        pb_outcome,
        erp,
        dy_spread,
        price_pct,
        volume_pct,
        ma200,
        macd_weekly,
        macd_monthly,
    ))
}

fn static_valuation_source(raw: Option<&str>) -> Option<&'static str> {
    match raw {
        Some("csindex") => Some("csindex"),
        Some("danjuan") => Some("danjuan"),
        Some("sqlite_local") => Some("sqlite_local"),
        _ => None,
    }
}

fn bond_pair_source(base: &'static str) -> &'static str {
    match base {
        "danjuan" => "danjuan + 国债",
        "sqlite_local" => "sqlite_local + 国债",
        _ => "csindex + 国债",
    }
}

impl IndexParts {
    fn history_source(&self) -> &'static str {
        history_source_label(self.index_code)
    }

    fn effective_pe_source(&self) -> &'static str {
        self.pe_source.unwrap_or(if self.index_code == "399006" {
            "danjuan"
        } else {
            "csindex"
        })
    }

    fn effective_dividend_source(&self) -> &'static str {
        self.dividend_source
            .unwrap_or(if self.index_code == "399006" {
                "danjuan"
            } else {
                "csindex"
            })
    }

    fn effective_erp_source(&self) -> &'static str {
        bond_pair_source(self.effective_pe_source())
    }

    fn effective_dy_spread_source(&self) -> &'static str {
        bond_pair_source(self.effective_dividend_source())
    }
}

fn coverage_of<T>(feature: &Feature<T>) -> FeatureCoverage {
    FeatureCoverage {
        metric: feature.metric,
        status: feature.status,
        as_of: feature.as_of.clone(),
        source: feature.source,
        license_status: if feature.status == Status::Available {
            "unverified"
        } else {
            "not_applicable"
        },
        missing_reason: feature.missing_reason,
        has_value: feature.value.is_some(),
    }
}

fn coverage(input: &CompassInput) -> Vec<FeatureCoverage> {
    let mut out = vec![
        coverage_of(&input.pe),
        coverage_of(&input.pb),
        coverage_of(&input.pb_percentile),
        coverage_of(&input.dividend_yield),
        coverage_of(&input.erp),
        coverage_of(&input.dy_spread),
        coverage_of(&input.pe_percentile),
        coverage_of(&input.price_percentile),
        coverage_of(&input.ma200),
        coverage_of(&input.macd_weekly),
        coverage_of(&input.macd_monthly),
        coverage_of(&input.volume_percentile),
        coverage_of(&input.etf_fee),
        coverage_of(&input.etf_scale),
        coverage_of(&input.etf_liquidity),
        coverage_of(&input.etf_premium),
        coverage_of(&input.etf_tracking_error),
        coverage_of(&input.margin),
        coverage_of(&input.margin_pct_float),
        coverage_of(&input.ah_premium),
        coverage_of(&input.ah_premium_pct),
        coverage_of(&input.valuation_scissors),
        coverage_of(&input.breadth),
        coverage_of(&input.quality.roe),
        coverage_of(&input.quality.earnings_growth),
        coverage_of(&input.quality.payout_ratio),
    ];
    out.sort_by(|a, b| a.metric.cmp(b.metric));
    out
}

fn index_gaps(parts: &IndexParts, latest: Option<&CompassInput>) -> Vec<String> {
    let mut gaps: BTreeSet<String> = parts.gaps.iter().cloned().collect();
    if let Some(input) = latest {
        for cov in coverage(input) {
            if cov.status != Status::Available {
                if let Some(reason) = cov.missing_reason {
                    gaps.insert(format!("{}:{reason}", cov.metric));
                }
            }
        }
    }
    gaps.into_iter().collect()
}

fn representative_for(code: &str) -> Option<EtfEvidence> {
    let matrix = crate::core::compass::readiness();
    let index = matrix.indices.iter().find(|i| i.index_code == code)?;
    let c = index.selection.representative.as_ref()?;
    Some(EtfEvidence {
        fund_code: c.fund_code.clone(),
        fund_name: c.fund_name.clone(),
        management_fee_pct: c.management_fee_pct,
        custody_fee_pct: c.custody_fee_pct,
        scale_yi: c.scale_yi,
        scale_as_of: c.scale_as_of.clone(),
        verified_at: c.verified_at.clone(),
    })
}

// ---------- 真实抓取 ----------

fn fetch_points(source: HistorySource, gaps: &mut Vec<String>) -> Vec<IndexPoint> {
    let result = match source {
        HistorySource::Csindex(code) => data::csindex_kline(code, REAL_HISTORY_LEN),
        HistorySource::Sina(symbol) => data::sina_kline(symbol, REAL_HISTORY_LEN),
    };
    match result {
        Ok(cached) => {
            if cached.stale {
                gaps.push("INDEX_CACHE_STALE".into());
            }
            cached.value
        }
        Err(e) => {
            gaps.push(format!("INDEX_FETCH_FAILED:{e:#}"));
            Vec::new()
        }
    }
}

fn fetch_parts(
    spec: &RealIndexSpec,
    ctx: &ContextFetch,
) -> Result<IndexParts, String> {
    let source =
        history_source(spec.code).ok_or_else(|| format!("UNKNOWN_INDEX_SOURCE：{}", spec.code))?;
    let mut gaps = Vec::new();
    let points = fetch_points(source, &mut gaps);
    if points.is_empty() {
        return Err(format!("INDEX_EMPTY：{} 无日线", spec.code));
    }
    let (pe, pe_source) = match data::index_pe_series_for(spec.code) {
        Ok(cached) => {
            if cached.stale {
                gaps.push("PE_CACHE_STALE".into());
            }
            let src = static_valuation_source(cached.active_source.as_deref());
            if spec.code != "399006" && matches!(src, Some("danjuan" | "sqlite_local")) {
                gaps.push(format!("PE_SOURCE_FALLBACK:{}", src.unwrap_or("unknown")));
            }
            (normalize_series(cached.value), src)
        }
        Err(e) => {
            gaps.push(format!("PE_FETCH_FAILED:{e:#}"));
            (Vec::new(), None)
        }
    };
    let pb = match data::index_pb_series_for(spec.code) {
        Ok(cached) => {
            if cached.stale {
                gaps.push("PB_CACHE_STALE".into());
            }
            normalize_series(cached.value)
        }
        Err(e) => {
            gaps.push(format!("PB_FETCH_FAILED:{e:#}"));
            Vec::new()
        }
    };
    let (dividend, dividend_source) = match data::index_dividend_series_for(spec.code) {
        Ok(cached) => {
            if cached.stale {
                gaps.push("DIVIDEND_CACHE_STALE".into());
            }
            let src = static_valuation_source(cached.active_source.as_deref());
            if spec.code != "399006" && matches!(src, Some("danjuan" | "sqlite_local")) {
                gaps.push(format!(
                    "DIVIDEND_SOURCE_FALLBACK:{}",
                    src.unwrap_or("unknown")
                ));
            }
            (normalize_series(cached.value), src)
        }
        Err(e) => {
            gaps.push(format!("DIVIDEND_FETCH_FAILED:{e:#}"));
            (Vec::new(), None)
        }
    };
    let etf = representative_for(spec.code);
    let eval_date = data::current_kline_target();
    let (etf_daily, etf_nav, etf_dividend_dates) = if let Some(ref e) = etf {
        let daily = match data::etf_daily_with_amount(&e.fund_code, 260) {
            Ok(cached) => {
                if cached.stale {
                    gaps.push("ETF_DAILY_CACHE_STALE".into());
                }
                cached.value
            }
            Err(err) => {
                gaps.push(format!("ETF_DAILY_FETCH_FAILED:{err:#}"));
                Vec::new()
            }
        };
        let (nav, divs) = match data::etf_nav_rows(&e.fund_code, eval_date) {
            Ok((rows, div_dates, stale)) => {
                if stale {
                    gaps.push("ETF_NAV_CACHE_STALE".into());
                }
                (rows, div_dates)
            }
            Err(err) => {
                gaps.push(format!("ETF_NAV_FETCH_FAILED:{err:#}"));
                (Vec::new(), Vec::new())
            }
        };
        (daily, nav, divs)
    } else {
        (Vec::new(), Vec::new(), Vec::new())
    };
    Ok(IndexParts {
        index_code: spec.code,
        index_name: spec.name,
        points,
        pe,
        pe_source,
        pb,
        dividend,
        dividend_source,
        bond: ctx.bond.clone(),
        etf,
        etf_daily,
        etf_nav,
        etf_dividend_dates,
        margin: ctx.margin.clone(),
        margin_pct_float: ctx.margin_pct_float.clone(),
        ah_premium: ctx.ah_premium.clone(),
        ah_premium_pct: ctx.ah_premium_pct.clone(),
        valuation_scissors: ctx.valuation_scissors.clone(),
        breadth: ctx.breadth.clone(),
        gaps,
    })
}

fn fetch_context() -> ContextFetch {
    let mut gaps = Vec::new();
    let bond = match data::bond10_series() {
        Ok(cached) => {
            if cached.stale {
                gaps.push("BOND10_CACHE_STALE".into());
            }
            normalize_series(
                cached
                    .value
                    .into_iter()
                    .filter(|(_, v)| {
                        v.is_finite() && *v > 0.0 && *v <= crate::core::valuation::YIELD_MAX
                    })
                    .collect(),
            )
        }
        Err(e) => {
            gaps.push(format!("BOND10_FETCH_FAILED:{e:#}"));
            Vec::new()
        }
    };
    let (margin, margin_pct_float) = match data::margin_info() {
        Ok(cached) => {
            if cached.stale {
                gaps.push("MARGIN_CACHE_STALE".into());
            }
            let as_of = normalize_date(&cached.value.as_of).unwrap_or(cached.value.as_of.clone());
            let bal = cached
                .value
                .rzye_yi
                .filter(|v| v.is_finite())
                .map(|v| (as_of.clone(), v));
            let pct_f = cached
                .value
                .pct_float
                .filter(|v| v.is_finite() && *v >= 0.0)
                .map(|v| (as_of, v));
            (bal, pct_f)
        }
        Err(e) => {
            gaps.push(format!("MARGIN_FETCH_FAILED:{e:#}"));
            (None, None)
        }
    };
    let breadth = match data::breadth_current().breadth {
        Some(b) => {
            let total = b.adv.saturating_add(b.dec) as f64;
            let date = normalize_date(&b.date).unwrap_or(b.date);
            if total > 0.0 && !date.is_empty() {
                Some((date, b.adv as f64 / total))
            } else {
                gaps.push("BREADTH_EMPTY".into());
                None
            }
        }
        None => {
            gaps.push("BREADTH_UNAVAILABLE".into());
            None
        }
    };
    let (ah_premium, ah_premium_pct) = match data::ah_premium_info() {
        Ok(cached) => {
            if cached.stale {
                gaps.push("AH_PREMIUM_CACHE_STALE".into());
            }
            let val = Some((cached.value.as_of.clone(), cached.value.value));
            let pct = cached.value.ah_premium_pct.map(|p| (cached.value.as_of, p));
            (val, pct)
        }
        Err(e) => {
            gaps.push(format!("AH_PREMIUM_FETCH_FAILED:{e:#}"));
            (None, None)
        }
    };
    let pe_core = data::csindex_pe_series("000300")
        .ok()
        .map(|cached| cached.value);
    let pe_style = data::csindex_pe_series("000905")
        .ok()
        .map(|cached| cached.value);
    let valuation_scissors = match crate::core::valuation::valuation_scissors_from_series(
        pe_core.as_deref(),
        pe_style.as_deref(),
        data::now_cst().date_naive(),
    ) {
        Some((spread, as_of)) => Some((as_of, spread)),
        None => {
            gaps.push("VALUATION_SCISSORS_UNAVAILABLE".into());
            None
        }
    };
    ContextFetch {
        bond,
        margin,
        margin_pct_float,
        ah_premium,
        ah_premium_pct,
        valuation_scissors,
        breadth,
        gaps,
    }
}

/// 真实数据装配 + 真实历史 walk-forward。只应由隔离 `--data-dir` 的诊断 CLI 调用。
pub fn run_real_walkforward() -> Result<RealRunReport, String> {
    let ctx = fetch_context();
    let global_gaps = ctx.gaps.clone();
    let mut indices = Vec::new();
    for spec in REAL_INDEXES {
        let mut gaps = global_gaps.clone();
        let parts = match fetch_parts(spec, &ctx) {
            Ok(parts) => parts,
            Err(e) => {
                gaps.push(e);
                indices.push(RealIndexResult {
                    index_code: spec.code,
                    index_name: spec.name,
                    history_source: history_source_label(spec.code),
                    representative_etf: representative_for(spec.code).map(|e| e.fund_code),
                    points: 0,
                    pe_points: 0,
                    input_count: 0,
                    input_first: None,
                    input_last: None,
                    latest_pe_as_of: None,
                    latest_dividend_as_of: None,
                    coverage: Vec::new(),
                    gaps: gaps.into_iter().collect(),
                    walk_forward: None,
                });
                continue;
            }
        };
        gaps.extend(parts.gaps.iter().cloned());
        let inputs = match build_inputs(&parts) {
            Ok(inputs) => inputs,
            Err(e) => {
                gaps.push(format!("BUILD_INPUTS_FAILED:{e}"));
                Vec::new()
            }
        };
        let latest = inputs.last();
        let coverage = latest.map(coverage).unwrap_or_default();
        let mut result_gaps = index_gaps(&parts, latest);
        result_gaps.extend(gaps);
        result_gaps.sort();
        result_gaps.dedup();
        let walk_forward = if inputs.len() >= 2 {
            let split = inputs.len() * REAL_WF_SPLIT_NUM / REAL_WF_SPLIT_DEN;
            if split == 0 || split >= inputs.len() {
                result_gaps.push("WF_SPLIT_INVALID".into());
                None
            } else {
                let config = WalkForwardConfig {
                    split_index: split,
                    horizon: REAL_WF_HORIZON,
                    sampling_mode: SamplingMode::NonOverlapping,
                    sampling_step: REAL_WF_HORIZON,
                    fold_count: 3,
                    min_oos: REAL_WF_MIN_OOS,
                    min_state_samples: WF_MIN_STATE_SAMPLES,
                    assumptions: BacktestAssumptions::default(),
                };
                match walk_forward(&inputs, &parts.points, &config) {
                    Ok(wf) => Some(wf),
                    Err(e) => {
                        result_gaps.push(format!("WALK_FORWARD_FAILED:{e}"));
                        None
                    }
                }
            }
        } else {
            result_gaps.push(R_OOS_SAMPLE_INSUFFICIENT.into());
            None
        };
        indices.push(RealIndexResult {
            index_code: spec.code,
            index_name: spec.name,
            history_source: parts.history_source(),
            representative_etf: parts.etf.as_ref().map(|e| e.fund_code.clone()),
            points: parts.points.len(),
            pe_points: parts.pe.len(),
            input_count: inputs.len(),
            input_first: inputs.first().map(|i| i.as_of.clone()),
            input_last: inputs.last().map(|i| i.as_of.clone()),
            latest_pe_as_of: latest
                .and_then(|i| i.pe.as_of.clone())
                .filter(|_| latest.is_some_and(|i| i.pe.value.is_some())),
            latest_dividend_as_of: latest
                .and_then(|i| i.dividend_yield.as_of.clone())
                .filter(|_| latest.is_some_and(|i| i.dividend_yield.value.is_some())),
            coverage,
            gaps: result_gaps,
            walk_forward,
        });
    }
    Ok(RealRunReport {
        generated_at: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        rule_version: ANALYSIS_RULE_VERSION,
        price_basis: PRICE_BASIS,
        indices,
        global_gaps,
        notes: NOTE_REAL.to_vec(),
    })
}

/// 单个指数的当前四问响应。`assessment` 仍是纯核心结论；外层字段是只读 API 契约。
#[derive(Clone, Debug, Serialize)]
pub struct CompassAssessmentResponse {
    pub rule_version: &'static str,
    pub index_code: String,
    pub index_name: &'static str,
    pub eval_date: String,
    pub as_of: String,
    pub representative_etf: Option<String>,
    pub price_basis: &'static str,
    pub blockers: Vec<&'static str>,
    pub conclusion_allowed: bool,
    pub stage_conclusion: Option<&'static str>,
    pub gaps: Vec<String>,
    pub assessment: CompassAssessment,
}

#[derive(Clone, Debug, Serialize)]
pub struct WalkforwardStateSummary {
    pub state: String,
    pub samples: Option<usize>,
    pub status: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct WalkforwardIndexSummary {
    pub index_code: String,
    pub index_name: String,
    pub history_source: String,
    pub representative_etf: Option<String>,
    pub points: Option<usize>,
    pub pe_points: Option<usize>,
    pub input_count: Option<usize>,
    pub input_first: Option<String>,
    pub input_last: Option<String>,
    pub latest_pe_as_of: Option<String>,
    pub latest_dividend_as_of: Option<String>,
    pub walkforward_status: Option<String>,
    pub oos_count: Option<usize>,
    pub priced_oos: Option<usize>,
    pub states: Vec<WalkforwardStateSummary>,
    pub blockers: Vec<String>,
    pub gaps: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CompassWalkforwardReportSummary {
    /// not_run / valid / invalid
    pub status: String,
    pub error_code: Option<&'static str>,
    pub rule_version: Option<String>,
    pub generated_at: Option<String>,
    pub price_basis: Option<String>,
    pub conclusion_allowed: bool,
    pub stage_conclusion: Option<&'static str>,
    pub index_count: usize,
    pub indices: Vec<WalkforwardIndexSummary>,
    pub global_gaps: Vec<String>,
    pub notes: Vec<String>,
    pub detail: String,
}

const MAX_REPORT_BYTES: u64 = 16 * 1024 * 1024;

fn num_field(value: &serde_json::Value, key: &str) -> Option<usize> {
    value.get(key).and_then(|v| v.as_u64()).map(|v| v as usize)
}

fn string_field(value: &serde_json::Value, key: &str) -> Option<String> {
    value.get(key).and_then(|v| v.as_str()).map(str::to_string)
}

fn string_array(value: Option<&serde_json::Value>) -> Vec<String> {
    value
        .and_then(|v| v.as_array())
        .map(|rows| {
            rows.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .map(|v| sanitize_gap(&v))
                .collect()
        })
        .unwrap_or_default()
}

/// API 摘要只保留短缺口文本，去掉控制字符并截断，避免把原始响应/长错误体带出。
fn sanitize_gap(raw: &str) -> String {
    raw.chars().filter(|c| !c.is_control()).take(160).collect()
}

fn not_run_summary() -> CompassWalkforwardReportSummary {
    CompassWalkforwardReportSummary {
        status: "not_run".into(),
        error_code: Some("NO_WALKFORWARD"),
        rule_version: None,
        generated_at: None,
        price_basis: None,
        conclusion_allowed: false,
        stage_conclusion: None,
        index_count: 0,
        indices: Vec::new(),
        global_gaps: Vec::new(),
        notes: Vec::new(),
        detail: "尚未运行 walk-forward；请用 --compass-walkforward --data-dir 生成报告。".into(),
    }
}

fn invalid_summary(code: &'static str, detail: &'static str) -> CompassWalkforwardReportSummary {
    CompassWalkforwardReportSummary {
        status: "invalid".into(),
        error_code: Some(code),
        rule_version: None,
        generated_at: None,
        price_basis: None,
        conclusion_allowed: false,
        stage_conclusion: None,
        index_count: 0,
        indices: Vec::new(),
        global_gaps: Vec::new(),
        notes: Vec::new(),
        detail: detail.into(),
    }
}

/// 读取隔离 data-dir 下的报告摘要；不触发任何网络回测。
pub fn walkforward_report_summary_from_dir(dir: &Path) -> CompassWalkforwardReportSummary {
    let path = dir.join("compass_walkforward_report.json");
    let meta = match std::fs::metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return not_run_summary(),
        Err(_) => {
            return invalid_summary("DATA_WALKFORWARD_READ_FAILED", "报告文件不可读。");
        }
    };
    if meta.len() > MAX_REPORT_BYTES {
        return invalid_summary("NO_WALKFORWARD", "报告文件过大，拒绝读取。");
    }
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(_) => {
            return invalid_summary("DATA_WALKFORWARD_READ_FAILED", "报告文件不可读。");
        }
    };
    let value: serde_json::Value = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(_) => return invalid_summary("NO_WALKFORWARD", "报告 JSON 无法解析。"),
    };
    if string_field(&value, "price_basis").as_deref() != Some(PRICE_BASIS) {
        return invalid_summary("NO_WALKFORWARD", "报告价格口径不是未复权 price-only。");
    }
    let rule_version = match string_field(&value, "rule_version") {
        Some(version) if version == ANALYSIS_RULE_VERSION => version,
        Some(_) => {
            return invalid_summary(
                "RULE_VERSION_MISMATCH",
                "报告 rule_version 与当前契约不一致。",
            );
        }
        None => {
            return invalid_summary("NO_WALKFORWARD", "报告缺少 rule_version。");
        }
    };
    let Some(rows) = value.get("indices").and_then(|v| v.as_array()) else {
        return invalid_summary("NO_WALKFORWARD", "报告缺少 indices 摘要。");
    };
    let mut indices = Vec::new();
    for row in rows {
        let wf = row.get("walk_forward").filter(|v| v.is_object());
        let mut gaps = string_array(row.get("gaps"));
        if let Some(wf) = wf {
            for gap in wf
                .get("gaps")
                .and_then(|v| v.as_array())
                .map(Vec::as_slice)
                .unwrap_or_default()
            {
                if let Some(reason) = gap.get("reason").and_then(|v| v.as_str()) {
                    gaps.push(sanitize_gap(reason));
                }
            }
        }
        gaps.sort();
        gaps.dedup();
        let states = wf
            .and_then(|w| w.get("by_state"))
            .and_then(|v| v.as_array())
            .map(|rows| {
                rows.iter()
                    .map(|state| WalkforwardStateSummary {
                        state: state
                            .get("state")
                            .and_then(|v| v.as_str())
                            .unwrap_or("unknown")
                            .to_string(),
                        samples: num_field(state, "samples"),
                        status: state
                            .get("status")
                            .and_then(|v| v.as_str())
                            .unwrap_or("unknown")
                            .to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let blockers = wf
            .map(|w| {
                let mut blockers = string_array(w.get("conclusion_blockers"));
                if !blockers.iter().any(|b| b == R_HISTORICAL_AVAILABILITY_UNVERIFIED) {
                    blockers.push(R_HISTORICAL_AVAILABILITY_UNVERIFIED.to_string());
                }
                blockers
            })
            .unwrap_or_default();
        indices.push(WalkforwardIndexSummary {
            index_code: string_field(row, "index_code").unwrap_or_default(),
            index_name: string_field(row, "index_name").unwrap_or_default(),
            history_source: string_field(row, "history_source").unwrap_or_default(),
            representative_etf: string_field(row, "representative_etf"),
            points: num_field(row, "points"),
            pe_points: num_field(row, "pe_points"),
            input_count: num_field(row, "input_count"),
            input_first: string_field(row, "input_first"),
            input_last: string_field(row, "input_last"),
            latest_pe_as_of: string_field(row, "latest_pe_as_of"),
            latest_dividend_as_of: string_field(row, "latest_dividend_as_of"),
            walkforward_status: wf.and_then(|w| string_field(w, "status")),
            oos_count: wf.and_then(|w| num_field(w, "oos_count")),
            priced_oos: wf.and_then(|w| num_field(w, "priced_oos")),
            states,
            blockers,
            gaps,
        });
    }
    CompassWalkforwardReportSummary {
        status: "valid".into(),
        error_code: None,
        rule_version: Some(rule_version),
        generated_at: string_field(&value, "generated_at"),
        price_basis: string_field(&value, "price_basis"),
        // 报告只作证据；1.4.0b.1 契约固定不认证策略结论。
        conclusion_allowed: false,
        stage_conclusion: None,
        index_count: indices.len(),
        indices,
        global_gaps: string_array(value.get("global_gaps")),
        notes: string_array(value.get("notes")),
        detail: "已读取隔离 data-dir 的报告摘要；未触发网络回测。".into(),
    }
}

/// 当前 data-dir 的报告摘要；沿用 store::data_dir()（含 --serve --data-dir 覆盖）。
pub fn walkforward_report_summary() -> CompassWalkforwardReportSummary {
    walkforward_report_summary_from_dir(&crate::core::store::data_dir())
}

/// 用 parts 生成当前四问响应；纯函数，测试不联网。
///
/// `eval_date` 是独立评估截止（当前交易日），不再取供应商末行；数据末行早于它时
/// 历史不完整，必须进入 blockers，而不是只写一条 gap。
pub fn assess_from_parts(
    parts: &IndexParts,
    eval_date: &str,
) -> Result<CompassAssessmentResponse, String> {
    if parts.points.is_empty() {
        return Err("FEATURE_NO_INDEX_DATA：没有指数日线".to_string());
    }
    let input = build_input(parts, eval_date)
        .map_err(|e| format!("FEATURE_INPUT_ASSEMBLY_FAILED：{e}"))?;
    let assessment =
        super::assess(&input).map_err(|e| format!("FEATURE_ASSESSMENT_FAILED：{e}"))?;
    let mut gaps = index_gaps(parts, Some(&input));
    let data_as_of = parts
        .points
        .iter()
        .filter_map(|p| normalize_date(&p.date))
        .filter(|d| d.as_str() <= eval_date)
        .max()
        .unwrap_or_default();
    let mut blockers = BacktestAssumptions::default().blockers();
    blockers.push(R_HISTORICAL_AVAILABILITY_UNVERIFIED);
    if data_as_of.as_str() < eval_date {
        blockers.push(R_HISTORICAL_SERIES_INCOMPLETE);
        gaps.push(format!(
            "{R_HISTORICAL_SERIES_INCOMPLETE}: data_as_of={data_as_of} eval_date={eval_date}"
        ));
    }
    Ok(CompassAssessmentResponse {
        rule_version: ANALYSIS_RULE_VERSION,
        index_code: parts.index_code.to_string(),
        index_name: parts.index_name,
        eval_date: eval_date.to_string(),
        as_of: data_as_of,
        representative_etf: parts.etf.as_ref().map(|e| e.fund_code.clone()),
        price_basis: PRICE_BASIS,
        blockers,
        conclusion_allowed: false,
        stage_conclusion: None,
        gaps,
        assessment,
    })
}

/// 当前可用日期的真实评估；网络抓取，仅由显式 API/诊断调用触发。
pub fn assess_current(index_code: &str) -> Result<CompassAssessmentResponse, String> {
    let spec = REAL_INDEXES
        .iter()
        .find(|spec| spec.code == index_code)
        .ok_or_else(|| format!("FEATURE_UNKNOWN_INDEX：{index_code}"))?;
    let ctx = fetch_context();
    let parts = fetch_parts(spec, &ctx).map_err(|e| format!("DATA_INDEX_UNAVAILABLE：{e}"))?;
    // 独立评估截止：当前交易日，而不是供应商末行。
    let eval_date = data::current_kline_target().format("%Y-%m-%d").to_string();
    let mut response = assess_from_parts(&parts, &eval_date)?;
    response.gaps.extend(ctx.gaps);
    response.gaps.sort();
    response.gaps.dedup();
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Weekday;

    fn point(date: &str, close: f64) -> IndexPoint {
        IndexPoint {
            date: date.into(),
            close,
            volume: 1000.0,
            amount_yi: Some(25.0),
            ..Default::default()
        }
    }

    fn synthetic_parts(code: &'static str, days: usize) -> IndexParts {
        let mut cur = NaiveDate::from_ymd_opt(2016, 12, 19).unwrap();
        let mut points = Vec::with_capacity(days);
        let mut pe = Vec::with_capacity(days);
        let mut pb = Vec::with_capacity(days);
        let mut dividend = Vec::with_capacity(days);
        let mut bond = Vec::with_capacity(days);
        let mut etf_daily = Vec::with_capacity(days);
        let mut etf_nav = Vec::with_capacity(days);
        let mut i = 0usize;
        while points.len() < days {
            if !matches!(cur.weekday(), Weekday::Sat | Weekday::Sun) {
                let date = cur.format("%Y-%m-%d").to_string();
                let close = 100.0 + (i as f64 * 0.01);
                points.push(point(&date, close));
                pe.push((date.clone(), 10.0 + (i % 100) as f64 * 0.01));
                pb.push((date.clone(), 1.4 + (i % 50) as f64 * 0.01));
                dividend.push((date.clone(), 3.0));
                bond.push((date, 2.0));
                etf_daily.push(IndexPoint {
                    date: cur.format("%Y-%m-%d").to_string(),
                    close: close * 0.04,
                    volume: 5000.0,
                    amount_yi: Some(18.5),
                    ..Default::default()
                });
                etf_nav.push((cur, close * 0.04, false));
                i += 1;
            }
            cur += chrono::Duration::days(1);
        }
        let snapshot_date = points.last().map(|p| p.date.clone()).unwrap_or_default();
        IndexParts {
            index_code: code,
            index_name: "fixture",
            points,
            pe,
            pe_source: None,
            pb,
            dividend,
            dividend_source: None,
            bond,
            etf: Some(EtfEvidence {
                fund_code: "510300".into(),
                fund_name: "fixture ETF".into(),
                management_fee_pct: 0.15,
                custody_fee_pct: 0.05,
                scale_yi: Some(1000.0),
                scale_as_of: Some("2018-01-01".into()),
                verified_at: "2018-01-01".into(),
            }),
            etf_daily,
            etf_nav,
            etf_dividend_dates: Vec::new(),
            margin: Some((snapshot_date.clone(), 15000.0)),
            margin_pct_float: Some((snapshot_date.clone(), 2.4)),
            ah_premium: Some((snapshot_date.clone(), 132.0)),
            ah_premium_pct: Some((snapshot_date.clone(), 0.65)),
            valuation_scissors: Some((snapshot_date.clone(), 12.5)),
            breadth: Some((snapshot_date, 0.55)),
            gaps: Vec::new(),
        }
    }

    #[test]
    fn source_dates_normalize_to_iso() {
        let series = normalize_series(vec![
            ("20231229".into(), 1.0),
            ("2024-01-02".into(), 2.0),
            ("bad".into(), 3.0),
        ]);
        assert_eq!(series.len(), 2);
        assert_eq!(series[0].0, "2023-12-29");
        assert_eq!(series[1].0, "2024-01-02");
    }

    #[test]
    fn history_sources_cover_six_indices_without_numeric_mapping_for_h30269() {
        for code in REAL_INDEX_CODES {
            assert!(history_source(code).is_some(), "{code}");
        }
        assert_eq!(
            history_source("H30269"),
            Some(HistorySource::Csindex("H30269"))
        );
        assert_eq!(
            history_source("000688"),
            Some(HistorySource::Sina("sh000688"))
        );
        assert_eq!(
            history_source("399006"),
            Some(HistorySource::Sina("sz399006"))
        );
        assert_eq!(history_source_label("000300"), "csindex→sina→tencent");
        assert_eq!(history_source_label("H30269"), "csindex");
        assert_eq!(history_source_label("399006"), "sina→tencent");
    }

    #[test]
    fn real_parts_build_inputs_with_missing_semantics() {
        let parts = synthetic_parts("000300", 2600);
        let inputs = build_inputs(&parts).unwrap();
        assert!(!inputs.is_empty());
        let last = inputs.last().unwrap();
        assert!(last.pe.value.is_some());
        assert!(last.pe_percentile.value.is_some());
        assert!(last.ma200.value.is_some());
        assert!(last.macd_weekly.value.is_some());
        assert!(last.macd_monthly.value.is_some());
        assert!(last.price_percentile.value.is_some());
        assert!(last.pb.value.is_some());
        assert!(last.pb_percentile.value.is_some());
        assert!(last.etf_liquidity.value.is_some());
        assert!(last.etf_premium.value.is_some());
        assert!(last.etf_tracking_error.value.is_some());
        assert!(last.quality.roe.value.is_none());
        // 最新日才允许当前快照；历史输入不是最后一天时保持 missing。
        assert!(last.margin.value.is_some());
        assert_eq!(last.margin.as_of.as_deref(), Some(last.as_of.as_str()));
        for cov in coverage(last) {
            if cov.status == Status::Available {
                assert_eq!(cov.license_status, "unverified", "{}", cov.metric);
            }
        }
        let first = &inputs[0];
        assert!(first.margin.value.is_none());
        assert_eq!(first.margin.missing_reason, Some(R_HISTORICAL_SNAPSHOT));
    }

    #[test]
    fn chinext_supports_pe_and_explicit_missing_when_empty() {
        let mut parts = synthetic_parts("399006", 600);
        let inputs_ok = build_inputs(&parts).unwrap();
        let last_ok = inputs_ok.last().unwrap();
        assert!(last_ok.pe.value.is_some());
        assert!(last_ok.pe_percentile.value.is_some());
        assert!(last_ok.dividend_yield.value.is_some());

        parts.pe.clear();
        parts.dividend.clear();
        let inputs = build_inputs(&parts).unwrap();
        let last = inputs.last().unwrap();
        assert!(last.pe.value.is_none());
        assert_eq!(last.pe.missing_reason, Some(R_PE_HISTORY_MISSING));
        assert!(last.dividend_yield.value.is_none());
        assert_eq!(
            last.dividend_yield.missing_reason,
            Some(R_DIVIDEND_HISTORY_MISSING)
        );
        assert_eq!(last.pe_percentile.missing_reason, Some(R_PE_HISTORY_MISSING));
    }

    #[test]
    fn etf_product_metrics_assemble_cleanly_for_all_indices() {
        for code in REAL_INDEX_CODES {
            let parts = synthetic_parts(code, 600);
            let eval = parts.points.last().unwrap().date.clone();
            let resp = assess_from_parts(&parts, &eval).unwrap();
            assert!(!resp
                .gaps
                .iter()
                .any(|g| g.contains("ETF_PREMIUM_NOT_ASSEMBLED") || g.contains("ETF_TRACKING_NOT_ASSEMBLED")));
            assert!(resp.assessment.product.etf_liquidity.is_some(), "{code}");
            assert!(resp.assessment.product.etf_premium.is_some(), "{code}");
            assert!(resp.assessment.product.etf_tracking_error.is_some(), "{code}");
            assert!(resp.assessment.quality.implied_roe_proxy.is_some(), "{code}");
            assert!(resp.assessment.context.ah_premium_pct.is_some(), "{code}");
        }
    }

    #[test]
    fn star50_short_history_keeps_price_percentile_insufficient() {
        let parts = synthetic_parts("000688", 1500);
        let inputs = build_inputs(&parts).unwrap();
        let last = inputs.last().unwrap();
        assert!(last.price_percentile.value.is_none());
        assert_eq!(
            last.price_percentile.missing_reason,
            Some(R_PRICE_HISTORY_INSUFFICIENT)
        );
        // 5 年 PE 分位在 1500 天样本下仍可计算。
        assert!(last.pe_percentile.value.is_some());
    }

    #[test]
    fn historical_product_evidence_is_not_leaked_backwards() {
        let mut parts = synthetic_parts("000300", 800);
        parts.etf.as_mut().unwrap().verified_at = "2026-12-03".into();
        let inputs = build_inputs(&parts).unwrap();
        let last = inputs.last().unwrap();
        // 合成数据最后日期 2021 左右，早于 2026 证据：费用/规模必须 missing。
        assert!(last.etf_fee.value.is_none());
        assert_eq!(last.etf_fee.missing_reason, Some(R_HISTORICAL_PRODUCT));
        assert!(last.etf_scale.value.is_none());
        assert_eq!(last.etf_scale.missing_reason, Some(R_NO_ETF_SCALE));
    }

    #[test]
    fn real_walk_forward_fixture_has_price_only_blockers_and_oos_gaps() {
        let parts = synthetic_parts("000300", 2600);
        let inputs = build_inputs(&parts).unwrap();
        let split = inputs.len() * REAL_WF_SPLIT_NUM / REAL_WF_SPLIT_DEN;
        let config = WalkForwardConfig {
            split_index: split,
            horizon: REAL_WF_HORIZON,
            sampling_mode: SamplingMode::NonOverlapping,
            sampling_step: REAL_WF_HORIZON,
            fold_count: 3,
            min_oos: REAL_WF_MIN_OOS,
            min_state_samples: WF_MIN_STATE_SAMPLES,
            assumptions: BacktestAssumptions::default(),
        };
        let wf = walk_forward(&inputs, &parts.points, &config).unwrap();
        assert_eq!(wf.price_basis, PRICE_BASIS);
        assert!(!wf.conclusion_allowed);
        assert!(wf.stage_conclusion.is_none());
        assert!(wf
            .conclusion_blockers
            .contains(&"PRICE_ONLY_UNADJUSTED_NO_DIVIDENDS"));
        // 合成 parts 的 PE 分位在 5 年窗口内；状态应至少有可用样本。
        assert!(!wf.by_state.is_empty());
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("compass-api-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn pe_latest_invalid_does_not_fall_back_to_older_value() {
        let mut parts = synthetic_parts("000300", 2600);
        let last = parts.points.last().unwrap().date.clone();
        parts.pe.retain(|(date, _)| date != &last);
        parts.pe.push((last.clone(), -1.0));
        let outcome = pe_series_outcome(&parts.pe, &last);
        assert_eq!(outcome.status, Status::Missing);
        assert_eq!(outcome.reason, Some(R_PE_LATEST_INVALID));
        assert!(outcome.latest.is_none());
        assert!(outcome.percentile.is_none());
        assert!(pe_feature(&parts.pe, &last).value.is_none());
    }

    #[test]
    fn pe_same_day_conflict_is_order_independent_and_never_banded() {
        let mut parts = synthetic_parts("000300", 2600);
        let last = parts.points.last().unwrap().date.clone();
        parts.pe.retain(|(date, _)| date != &last);
        let mut rows = vec![(last.clone(), 10.0), (last.clone(), 11.0)];
        let normal = pe_series_outcome(&rows, &last);
        rows.reverse();
        let reversed = pe_series_outcome(&rows, &last);
        for outcome in [normal, reversed] {
            assert_eq!(outcome.status, Status::Missing);
            assert_eq!(outcome.reason, Some(R_PE_DATE_CONFLICT));
            assert_eq!(outcome.reason, Some("PE_VALUE_CONFLICT"));
            assert!(outcome.percentile.is_none());
        }
    }

    #[test]
    fn pe_stale_even_with_enough_five_year_sample() {
        let parts = synthetic_parts("000300", 2600);
        let last = parts.points.last().unwrap().date.clone();
        let eval = (NaiveDate::parse_from_str(&last, "%Y-%m-%d").unwrap()
            + chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();
        let outcome = pe_series_outcome(&parts.pe, &eval);
        assert_eq!(outcome.status, Status::Stale);
        assert_eq!(outcome.reason, Some(R_PE_STALE));
        assert!(outcome.percentile.is_none());
    }

    #[test]
    fn erp_uses_last_common_trading_day_and_no_common_is_missing() {
        let mut parts = synthetic_parts("000300", 2600);
        let last = parts.points.last().unwrap().date.clone();
        let previous = parts.points[parts.points.len() - 2].date.clone();
        // 国债最后一天缺失，但和 PE 在 previous 有共同日。
        parts.bond.retain(|(date, _)| date != &last);
        let pe_outcome = pe_series_outcome(&parts.pe, &last);
        let erp = erp_feature(&parts, &last, Some(&pe_outcome));
        assert_eq!(erp.status, Status::Available);
        assert_eq!(erp.as_of.as_deref(), Some(previous.as_str()));
        assert!(erp.value.is_some());

        // PE 只有 last，国债只有更早日期：没有共同日。
        parts.pe.retain(|(date, _)| date == &last);
        parts.bond.retain(|(date, _)| date != &last);
        let pe_outcome = pe_series_outcome(&parts.pe, &last);
        let erp = erp_feature(&parts, &last, Some(&pe_outcome));
        assert_eq!(erp.status, Status::Missing);
        assert_eq!(erp.missing_reason, Some(R_NO_COMMON_DATE));
        assert!(erp.value.is_none());
    }

    #[test]
    fn zero_volume_is_missing_in_compass_not_real_zero() {
        let mut parts = synthetic_parts("000300", 2600);
        parts.points.last_mut().unwrap().volume = 0.0;
        let inputs = build_inputs(&parts).unwrap();
        let last = inputs.last().unwrap();
        assert!(last.volume_percentile.value.is_none());
        assert_eq!(last.volume_percentile.missing_reason, Some(R_VOLUME_INVALID));
    }

    #[test]
    fn old_zero_volume_outside_window_does_not_poison_current_evidence() {
        let mut parts = synthetic_parts("000300", 2600);
        // 窗口外的休市占位行（0 量）不应影响最近 120 日的量能分位。
        parts.points[0].volume = 0.0;
        let inputs = build_inputs(&parts).unwrap();
        let last = inputs.last().unwrap();
        assert!(last.volume_percentile.value.is_some());
        assert_eq!(last.volume_percentile.status, Status::Available);
        assert_eq!(last.volume_percentile.missing_reason, None);
    }

    #[test]
    fn erp_requires_a_recent_common_date() {
        let mut parts = synthetic_parts("000300", 800);
        let eval = parts.points.last().unwrap().date.clone();
        // 国债序列整体少 20 天：与 PE 的共同最新日落后评估日 20 天。
        let keep = parts.bond.len() - 20;
        parts.bond.truncate(keep);
        let input = build_input(&parts, &eval).unwrap();
        assert!(
            input.erp.value.is_none(),
            "共同日落后评估日 20 天时不得产出 ERP"
        );
        assert_eq!(input.erp.missing_reason, Some(R_HISTORICAL_SNAPSHOT));
    }

    #[test]
    fn out_of_range_pe_and_dividend_are_rejected() {
        let mut parts = synthetic_parts("000300", 800);
        let eval = parts.points.last().unwrap().date.clone();

        let last = parts.pe.len() - 1;
        parts.pe[last].1 = 20_000.0;
        let outcome = pe_series_outcome(&parts.pe, &eval);
        assert!(outcome.latest.is_none(), "PE 超上限必须判无效");
        assert_eq!(outcome.reason, Some(R_PE_LATEST_INVALID));

        assert!(
            latest_non_negative(&[(eval.clone(), 60.0)], &eval).is_none(),
            "股息率超上限必须被拒绝"
        );
        assert!(
            latest_non_negative(&[(eval.clone(), 3.0)], &eval).is_some(),
            "正常股息率仍应通过"
        );
    }

    #[test]
    fn assessment_uses_independent_eval_cutoff_and_blocks_incomplete_history() {
        let parts = synthetic_parts("000300", 800);
        let data_as_of = parts.points.last().unwrap().date.clone();
        let eval = (NaiveDate::parse_from_str(&data_as_of, "%Y-%m-%d").unwrap()
            + chrono::Duration::days(3))
        .format("%Y-%m-%d")
        .to_string();
        let response = assess_from_parts(&parts, &eval).unwrap();
        assert_eq!(response.eval_date, eval, "评估截止必须独立于供应商末行");
        assert_eq!(response.as_of, data_as_of);
        assert!(
            response.blockers.contains(&R_HISTORICAL_SERIES_INCOMPLETE),
            "历史未覆盖评估截止时必须进入 blockers：{:?}",
            response.blockers
        );
        assert!(response
            .gaps
            .iter()
            .any(|g| g.contains("HISTORICAL_SERIES_INCOMPLETE")));
    }

    #[test]
    fn complete_history_has_no_incomplete_blocker() {
        let parts = synthetic_parts("000300", 800);
        let data_as_of = parts.points.last().unwrap().date.clone();
        let response = assess_from_parts(&parts, &data_as_of).unwrap();
        assert_eq!(response.eval_date, data_as_of);
        assert!(!response.blockers.contains(&R_HISTORICAL_SERIES_INCOMPLETE));
    }

    #[test]
    fn assess_from_parts_exposes_contract_without_conclusion() {
        let parts = synthetic_parts("000300", 2600);
        let eval = parts.points.last().unwrap().date.clone();
        let response = assess_from_parts(&parts, &eval).unwrap();
        assert_eq!(response.rule_version, ANALYSIS_RULE_VERSION);
        assert_eq!(response.eval_date, response.as_of);
        assert!(response
            .blockers
            .contains(&R_HISTORICAL_AVAILABILITY_UNVERIFIED));
        let value = serde_json::to_value(&response).unwrap();
        assert_eq!(value["rule_version"], ANALYSIS_RULE_VERSION);
        assert_eq!(value["eval_date"], value["as_of"]);
        assert_eq!(response.index_code, "000300");
        assert_eq!(response.price_basis, PRICE_BASIS);
        assert!(!response.conclusion_allowed);
        assert!(response.stage_conclusion.is_none());
        assert!(response
            .blockers
            .contains(&"PRICE_ONLY_UNADJUSTED_NO_DIVIDENDS"));
        assert!(response
            .gaps
            .iter()
            .any(|g| g.contains("index_weighted_roe:NO_FUNDAMENTAL_WEIGHTS")));
        assert_eq!(response.representative_etf.as_deref(), Some("510300"));
        assert!(response.assessment.valuation.pe.is_some());
        assert!(response.assessment.valuation.pb.is_some());
        assert!(response.assessment.quality.implied_roe_proxy.is_some());
        assert!(!response.assessment.notes.is_empty());
    }

    #[test]
    fn assess_from_parts_preserves_399006_and_000688_gaps() {
        let mut chinext = synthetic_parts("399006", 800);
        chinext.pe.clear();
        chinext.dividend.clear();
        let eval = chinext.points.last().unwrap().date.clone();
        let response = assess_from_parts(&chinext, &eval).unwrap();
        assert_eq!(
            response.assessment.valuation.state,
            ValuationState::InsufficientData
        );
        assert!(response
            .gaps
            .iter()
            .any(|g| g.starts_with("index_pe:")));
        assert!(response.assessment.valuation.pe.is_none());

        let star = synthetic_parts("000688", 1500);
        let eval = star.points.last().unwrap().date.clone();
        let response = assess_from_parts(&star, &eval).unwrap();
        assert!(response.assessment.valuation.price_percentile.is_none());
        assert!(response
            .gaps
            .iter()
            .any(|g| g.contains("price_percentile:HISTORY_UNDER_10Y")));
    }

    #[test]
    fn walkforward_summary_not_run_is_explicit() {
        let dir = temp_dir("not-run");
        let summary = walkforward_report_summary_from_dir(&dir);
        assert_eq!(summary.status, "not_run");
        assert_eq!(summary.error_code, Some("NO_WALKFORWARD"));
        assert_eq!(summary.rule_version, None);
        assert_eq!(summary.index_count, 0);
        assert!(!summary.conclusion_allowed);
        assert!(summary.stage_conclusion.is_none());
    }

    #[test]
    fn walkforward_summary_valid_and_damaged() {
        let dir = temp_dir("summary");
        let report = serde_json::json!({
            "generated_at": "2026-12-04 18:29:43",
            "rule_version": ANALYSIS_RULE_VERSION,
            "price_basis": PRICE_BASIS,
            "indices": [{
                "index_code": "000300",
                "index_name": "沪深300",
                "history_source": "csindex→sina→tencent",
                "representative_etf": "510300",
                "points": 2500,
                "pe_points": 5324,
                "input_count": 2300,
                "input_first": "2017-06-19",
                "input_last": "2026-12-04",
                "latest_pe_as_of": "2026-12-03",
                "latest_dividend_as_of": "2026-12-03",
                "gaps": ["index_pb:NO_PB_SERIES"],
                "walk_forward": {
                    "status": "available",
                    "oos_count": 575,
                    "priced_oos": 555,
                    "by_state": [{"state": "fair", "samples": 251, "status": "available"}],
                    "conclusion_blockers": ["PRICE_ONLY_UNADJUSTED_NO_DIVIDENDS"],
                    "gaps": [{"as_of": "2026-11-09", "reason": "FORWARD_WINDOW_INCOMPLETE"}]
                }
            }],
            "global_gaps": [],
            "notes": ["fixture"]
        });
        std::fs::write(
            dir.join("compass_walkforward_report.json"),
            serde_json::to_vec(&report).unwrap(),
        )
        .unwrap();
        let summary = walkforward_report_summary_from_dir(&dir);
        assert_eq!(summary.status, "valid");
        assert_eq!(summary.error_code, None);
        assert_eq!(summary.rule_version.as_deref(), Some(ANALYSIS_RULE_VERSION));
        assert_eq!(summary.index_count, 1);
        assert!(!summary.conclusion_allowed);
        assert!(summary.stage_conclusion.is_none());
        assert_eq!(
            summary.indices[0].walkforward_status.as_deref(),
            Some("available")
        );
        assert_eq!(summary.indices[0].oos_count, Some(575));
        assert_eq!(summary.indices[0].states[0].samples, Some(251));
        assert!(summary.indices[0]
            .blockers
            .iter()
            .any(|b| b == R_HISTORICAL_AVAILABILITY_UNVERIFIED));
        assert!(summary.indices[0]
            .gaps
            .iter()
            .any(|g| g == "FORWARD_WINDOW_INCOMPLETE"));
        assert!(!serde_json::to_value(&summary)
            .unwrap()
            .to_string()
            .contains("observations"));

        std::fs::write(dir.join("compass_walkforward_report.json"), "{bad").unwrap();
        let summary = walkforward_report_summary_from_dir(&dir);
        assert_eq!(summary.status, "invalid");
        assert_eq!(summary.error_code, Some("NO_WALKFORWARD"));
        assert!(summary.indices.is_empty());

        let mut missing_rule = report.clone();
        missing_rule.as_object_mut().unwrap().remove("rule_version");
        std::fs::write(
            dir.join("compass_walkforward_report.json"),
            serde_json::to_vec(&missing_rule).unwrap(),
        )
        .unwrap();
        let summary = walkforward_report_summary_from_dir(&dir);
        assert_eq!(summary.status, "invalid");
        assert_eq!(summary.error_code, Some("NO_WALKFORWARD"));
        assert_eq!(summary.rule_version, None);
        assert!(summary.indices.is_empty());

        let mut wrong_rule = report.clone();
        wrong_rule["rule_version"] = serde_json::json!("shisui-compass-analysis/1");
        std::fs::write(
            dir.join("compass_walkforward_report.json"),
            serde_json::to_vec(&wrong_rule).unwrap(),
        )
        .unwrap();
        let summary = walkforward_report_summary_from_dir(&dir);
        assert_eq!(summary.status, "invalid");
        assert_eq!(summary.error_code, Some("RULE_VERSION_MISMATCH"));
        assert_eq!(summary.rule_version, None);
        assert!(summary.indices.is_empty());

        let mut wrong_basis = report;
        wrong_basis["price_basis"] = serde_json::json!("adjusted_total_return");
        std::fs::write(
            dir.join("compass_walkforward_report.json"),
            serde_json::to_vec(&wrong_basis).unwrap(),
        )
        .unwrap();
        let summary = walkforward_report_summary_from_dir(&dir);
        assert_eq!(summary.status, "invalid");
        assert_eq!(summary.error_code, Some("NO_WALKFORWARD"));
    }

    #[test]
    fn assess_current_unknown_index_is_stable_without_network() {
        let err = assess_current("999999").unwrap_err();
        assert!(err.starts_with("FEATURE_UNKNOWN_INDEX"), "{err}");
    }

    #[test]
    fn price_and_volume_percentiles_dedup_unsorted_points() {
        let base = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let eval = (base + chrono::Duration::days((MIN_VOLUME_SAMPLES - 1) as i64))
            .format("%Y-%m-%d")
            .to_string();

        // 1) 仅有 119 个唯一交易日，但靠重复日期凑到 120 条：去重后应判样本不足，不能当成 120 条。
        let mut dup_short: Vec<IndexPoint> = (0..(MIN_VOLUME_SAMPLES - 1))
            .map(|i| {
                let d = (base + chrono::Duration::days(i as i64))
                    .format("%Y-%m-%d")
                    .to_string();
                let mut p = point(&d, 100.0 + i as f64);
                p.volume = 1000.0 + i as f64;
                p
            })
            .collect();
        let eval_short = dup_short.last().unwrap().date.clone();
        dup_short.push(dup_short[0].clone());
        let vp_short = volume_percentile(&dup_short, &eval_short);
        assert_eq!(vp_short.status, Status::InsufficientSample);
        assert!(vp_short.value.is_none());

        // 2) 乱序 + 同日重复（后者覆盖前者）的 250 个唯一交易日：
        //    最后一天（eval）放在前面，且较早日期重复出现（后来更新为更高成交量），
        //    排序去重后必须以 eval 为最新日并按去重后序列算分位。
        let mut unsorted_vol: Vec<IndexPoint> = (0..MIN_VOLUME_SAMPLES)
            .map(|i| {
                let d = (base + chrono::Duration::days(i as i64))
                    .format("%Y-%m-%d")
                    .to_string();
                let mut p = point(&d, 100.0 + i as f64);
                p.volume = 1000.0 + i as f64;
                p
            })
            .collect();
        // 把第 0 天重复在末尾并改小/改大，同时把最后两天顺序打乱。
        let mut updated_day0 = unsorted_vol[0].clone();
        updated_day0.volume = 5000.0;
        unsorted_vol.push(updated_day0);
        let len = unsorted_vol.len();
        unsorted_vol.swap(len - 2, len - 3);
        let vp = volume_percentile(&unsorted_vol, &eval);
        assert_eq!(vp.status, Status::Available);
        assert_eq!(vp.as_of.as_deref(), Some(eval.as_str()));
        let v_pct = vp.value.expect("250 个唯一日应可用");
        assert_eq!(v_pct.sample, MIN_VOLUME_SAMPLES);
        // 第 0 天更新为 5000 > eval 的 1249，所以有 248 个低于 1249、1 个等于 1249：
        // (248 + 0.5) / 250 = 248.5 / 250
        assert!((v_pct.pct - (248.5 / 250.0)).abs() < 1e-12, "got {}", v_pct.pct);

        // 3) price_percentile 同样对乱序+重复做日期去重排序（2500 条）。
        let price_base = NaiveDate::from_ymd_opt(2018, 1, 1).unwrap();
        let price_eval = (price_base + chrono::Duration::days((PRICE_PERCENTILE_BARS - 1) as i64))
            .format("%Y-%m-%d")
            .to_string();
        let mut ordered_then_shuffled: Vec<IndexPoint> = (0..PRICE_PERCENTILE_BARS)
            .map(|i| {
                let d = (price_base + chrono::Duration::days(i as i64))
                    .format("%Y-%m-%d")
                    .to_string();
                point(&d, 100.0 + i as f64)
            })
            .collect();
        // 插入同日旧点（较早出现，极高值），原 day0=100.0 在其后覆盖之；并将最后两天及中间行打乱顺序。
        let mut stale_dup = ordered_then_shuffled[0].clone();
        stale_dup.close = 99999.0;
        ordered_then_shuffled.insert(0, stale_dup);
        let plen = ordered_then_shuffled.len();
        ordered_then_shuffled.swap(plen - 1, plen - 2);
        ordered_then_shuffled.swap(5, 500);
        let pp = price_percentile(&ordered_then_shuffled, &price_eval);
        assert_eq!(pp.status, Status::Available);
        assert_eq!(pp.as_of.as_deref(), Some(price_eval.as_str()));
        let p_pct = pp.value.expect("2500 个唯一日应可用");
        assert_eq!(p_pct.sample, PRICE_PERCENTILE_BARS);
        // 最高价在最后一日 (100 + 2499)：2499 个低于，1 个等于 -> 2499.5 / 2500
        assert!((p_pct.pct - (2499.5 / 2500.0)).abs() < 1e-12, "got {}", p_pct.pct);
    }

    #[test]
    fn build_inputs_matches_build_input_bit_for_bit() {
        let mut parts = synthetic_parts("000300", 700);
        // 制造几处真实边界：同日 PE 冲突、国债缺一天、某日 0 成交量
        let conflict_day = parts.points[520].date.clone();
        parts.pe.push((conflict_day, 99.0));
        let gap_day = parts.points[650].date.clone();
        parts.bond.retain(|(d, _)| d != &gap_day);
        parts.points[660].volume = 0.0;

        let fast = build_inputs(&parts).unwrap();
        let mut expected = Vec::new();
        for (idx, point) in parts.points.iter().enumerate() {
            if idx < MIN_MA200_SAMPLES {
                continue;
            }
            let input = build_input(&parts, &point.date).unwrap();
            if !parts.pe.is_empty() && input.pe_percentile.value.is_none() {
                continue;
            }
            expected.push(input);
        }
        assert_eq!(fast.len(), expected.len());
        for (a, b) in fast.iter().zip(expected.iter()) {
            assert_eq!(format!("{a:?}"), format!("{b:?}"), "as_of={}", a.as_of);
        }
    }

    #[test]
    fn pe_series_outcome_excludes_historical_out_of_domain_and_mixed_invalid_days() {
        let eval_date = "2026-12-16";
        let eval = parse_date(eval_date).unwrap();
        let mut series = Vec::new();
        for i in 0..500 {
            let d = (eval - chrono::Duration::days(i)).format("%Y-%m-%d").to_string();
            series.push((d, 15.0));
        }
        // 在历史窗口内混入 100 天 PE > PE_MAX 的异常值
        for i in 500..600 {
            let d = (eval - chrono::Duration::days(i)).format("%Y-%m-%d").to_string();
            series.push((d, 20_000.0));
        }
        let live = pe_series_outcome(&series, eval_date);
        let (days, pe_valid) = precompute_pe_days(&series);
        let wf = pe_outcome_from_slices(&days, eval_date, eval);
        assert_eq!(live.percentile.as_ref().map(|p| p.sample), Some(500));
        assert_eq!(wf.percentile.as_ref().map(|p| p.sample), Some(500));
        assert_eq!(pe_valid.len(), 500);

        let mixed = vec![
            ("2026-12-15".to_string(), 12.0),
            ("2026-12-15".to_string(), -5.0),
        ];
        assert!(precompute_pe_days(&mixed).1.is_empty());
        assert!(value_map(&mixed, "2026-12-16").is_empty());
        assert!(precompute_value_series(&mixed).is_empty());
    }

    #[test]
    fn assess_from_parts_ignores_future_points_and_keeps_ah_premium_pct_distinct() {
        let mut parts = synthetic_parts("000300", 700);
        let base_as_of = parts.points.last().unwrap().date.clone();
        // 插入乱序未来点，不得污染 data_as_of。
        parts.points.push(IndexPoint {
            date: "2099-12-31".into(),
            close: 9999.0,
            volume: 100.0,
            ..Default::default()
        });
        parts.ah_premium = Some((base_as_of.clone(), 130.0));
        parts.ah_premium_pct = None;
        let resp = assess_from_parts(&parts, &base_as_of).unwrap();
        assert_eq!(resp.as_of, base_as_of);
        assert!(resp.assessment.evidence_ids.iter().any(|id| id == "000300:ah_premium"), "evidence_ids={:?}", resp.assessment.evidence_ids);
        assert!(!resp.assessment.missing.iter().any(|m| m.metric == "ah_premium"), "missing={:?}", resp.assessment.missing);
        assert!(resp.assessment.missing.iter().any(|m| m.metric == "ah_premium_pct"), "missing={:?}", resp.assessment.missing);

        // 两年前的 ETF 净值与指数序列：tracking_assess_with_dividends 必须标记 Stale。
        let old_eval = NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        let old_start = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let nav: Vec<(NaiveDate, f64, bool)> = (0..60)
            .map(|i| (old_start + chrono::Duration::days(i), 1.0 + i as f64 * 0.001, false))
            .collect();
        let idx: Vec<(NaiveDate, f64)> = (0..60)
            .map(|i| (old_start + chrono::Duration::days(i), 100.0 + i as f64 * 0.1))
            .collect();
        let tr = crate::core::etf_metrics::tracking_assess_with_dividends(&nav, &idx, old_eval, &[]);
        assert_eq!(tr.status, Status::Stale);
        assert_eq!(tr.reason, "TRACKING_STALE");
    }

    #[test]
    fn pe_and_erp_sources_reflect_actual_provider_including_danjuan_and_fallback() {
        let chinext = synthetic_parts("399006", 700);
        let chinext_date = chinext.points.last().unwrap().date.clone();
        let chinext_input = build_input(&chinext, &chinext_date).unwrap();
        assert_eq!(chinext_input.pe.source, "danjuan");
        assert_eq!(chinext_input.pe_percentile.source, "danjuan");
        assert_eq!(chinext_input.erp.source, "danjuan + 国债");
        assert_eq!(chinext_input.dividend_yield.source, "danjuan");
        assert_eq!(chinext_input.dy_spread.source, "danjuan + 国债");

        let mut sse50 = synthetic_parts("000016", 700);
        sse50.pe_source = Some("danjuan");
        sse50.dividend_source = Some("sqlite_local");
        let sse50_inputs = build_inputs(&sse50).unwrap();
        let last = sse50_inputs.last().unwrap();
        assert_eq!(last.pe.source, "danjuan");
        assert_eq!(last.pe_percentile.source, "danjuan");
        assert_eq!(last.erp.source, "danjuan + 国债");
        assert_eq!(last.dividend_yield.source, "sqlite_local");
        assert_eq!(last.dy_spread.source, "sqlite_local + 国债");
    }
}
