//! ETF 核验指标（1.2.15，规则 MR-ETF-02/03；1.2.16 口径修正）：
//! - MR-ETF-02 折溢价：**同日**的 ETF 收盘价 / 正式单位净值 − 1；日期不一致不计算。
//!   T 日缺净值时**不得把 T−1 的折溢价冒充当日**：净值滞后于最新收盘日 →
//!   状态 stale，如实标注「历史参考」与实际日期。
//! - MR-ETF-03 跟踪偏离与跟踪误差：偏离 = 窗口内**基金累计收益 − 基准累计收益**
//!   （算术差，如基金 10%、基准 8% → 偏离 2 个百分点；不是相对比值 1.10/1.08−1）。
//!   误差 = 日收益差（净值−指数）的年化标准差，且只有**样本 ≥30 个日差、
//!   窗口内共同日期最大间隔 ≤14 个自然日**才计算——守卫不过 → insufficient_sample，
//!   误差缺位如实呈现。口径如实标注：指数为**价格指数（不含成份股分红）**、
//!   净值为**未复权单位净值**，两者口径不同、结果只作参考；窗口内基金分红
//!   （净值跳减）会使偏离含分红影响——检测到分红日在 detail 标注。
//! - 数据源：净值序列=东方财富基金档案 pingzhongdata 接口（单位净值，含分红标记，
//!   HTTPS，当日缓存）；价格/指数=新浪 K 线当日缓存。全部输入带日期，只有日期可对齐才计算。
//!
//! 状态语义与 valuation 一致：available / stale（数据过期或净值滞后）/ missing（无共同日期）/
//! insufficient_sample（样本不足或日期间隔过大）/ not_applicable（品类或映射不适用）。

use serde::Serialize;
use std::collections::BTreeMap;

use crate::core::valuation::{parse_ymd, Status};
use chrono::FixedOffset;
use chrono::NaiveDate;

pub const METRICS_RULE_VERSION: &str = "shisui-etf-metrics/1";
/// 跟踪窗口：最近 60 个共同交易日（实验参数）。
pub const TRACKING_WINDOW_DAYS: usize = 60;
/// A 股年化交易日（实验参数，与 signals.annual_vol 一致）。
pub const ANNUALIZATION: f64 = 242.0;

#[derive(Clone, Debug, Serialize)]
pub struct PremiumAssess {
    pub status: Status,
    /// 折溢价（−1..+∞；负=折价，正=溢价）；同日缺失为 None。
    pub value: Option<f64>,
    pub as_of: Option<String>,
    /// 当日 ETF 收盘价 / 单位净值（同日才填）。
    pub close: Option<f64>,
    pub nav: Option<f64>,
    pub reason: String,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct TrackingAssess {
    pub status: Status,
    pub window: usize,
    /// 跟踪偏离度：窗口内基金累计收益 − 基准累计收益（算术差，百分点；
    /// 如 10%−8%=2pp。不是 (1+r_f)/(1+r_b)−1 的相对比值）。
    pub difference: Option<f64>,
    /// 跟踪误差：日差（净值收益−指数收益）年化标准差；样本<30 或窗口内
    /// 日期间隔>14 天时不计算（None，状态 insufficient_sample）。
    pub error_annualized: Option<f64>,
    pub start: Option<String>,
    pub end: Option<String>,
    /// 窗口内基金分红次数（净值跳减标记）。
    pub dividend_events: usize,
    pub reason: String,
    pub detail: String,
}

/// 组合输出：绑定信息 + 指标（品类不适用时 metrics 为 not_applicable 占位）。
#[derive(Clone, Debug, Serialize)]
pub struct EtfMetricsWithBinding {
    pub binding: crate::core::etf_registry::FundBinding,
    pub metrics: EtfMetrics,
}

/// 品类/映射不适用时的占位指标（状态 not_applicable，原因如实）。
pub fn not_applicable_metrics(detail: &str) -> EtfMetrics {
    EtfMetrics {
        rule_version: METRICS_RULE_VERSION,
        fund_code: String::new(),
        nav_as_of: None,
        nav_latest: None,
        premium: PremiumAssess {
            status: Status::NotApplicable,
            value: None,
            as_of: None,
            close: None,
            nav: None,
            reason: "NOT_APPLICABLE".into(),
            detail: detail.to_string(),
        },
        tracking: TrackingAssess {
            status: Status::NotApplicable,
            window: 0,
            difference: None,
            error_annualized: None,
            start: None,
            end: None,
            dividend_events: 0,
            reason: "NOT_APPLICABLE".into(),
            detail: detail.to_string(),
        },
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct EtfMetrics {
    pub rule_version: &'static str,
    pub fund_code: String,
    pub nav_as_of: Option<String>,
    pub nav_latest: Option<f64>,
    pub premium: PremiumAssess,
    pub tracking: TrackingAssess,
}

// ---------- 数据结构 ----------

/// 单位净值序列的一行（日期, 净值, 是否分红日）。
pub type NavRow = (NaiveDate, f64, bool);

/// 解析东方财富 pingzhongdata 的 `Data_netWorthTrend=[...]` 片段。
/// 时间戳为 ms（按东八区取日）；`unitMoney` 非空视为分红日。
pub fn parse_nav_series(js: &str) -> Result<Vec<NavRow>, String> {
    let start = js
        .find("Data_netWorthTrend")
        .ok_or_else(|| "缺少 Data_netWorthTrend".to_string())?;
    let open = js[start..]
        .find('[')
        .ok_or_else(|| "净值序列缺 [".to_string())?
        + start;
    let close = js[open..]
        .find("];")
        .ok_or_else(|| "净值序列缺 ];".to_string())?
        + open;
    let raw = &js[open + 1..close];
    let values: Vec<serde_json::Value> =
        serde_json::from_str(&format!("[{raw}]")).map_err(|e| format!("净值序列解析失败：{e}"))?;
    // 东八区：图表时间戳取当日 00:00 (+08:00)。
    let cst = FixedOffset::east_opt(8 * 3600).unwrap();
    let mut seen: BTreeMap<NaiveDate, (f64, bool)> = BTreeMap::new();
    for v in values {
        let x = v["x"].as_i64().unwrap_or(0);
        let y = v["y"].as_f64().unwrap_or(f64::NAN);
        let unit_money = v["unitMoney"].as_str().unwrap_or("").trim().to_string();
        let dt = chrono::DateTime::from_timestamp_millis(x)
            .ok_or_else(|| format!("净值时间戳无效：{x}"))?;
        let date = dt.with_timezone(&cst).date_naive();
        let is_dividend = !unit_money.is_empty() && unit_money != "0.00";
        seen.insert(date, (y, is_dividend));
    }
    Ok(seen
        .into_iter()
        .map(|(d, (y, div))| (d, y, div))
        .collect())
}

/// 把新浪 K 线日期/收盘对（任意常见日期格式）规范化成 (NaiveDate, close) 升序。
pub fn normalize_close_series(raw: &[(String, f64)]) -> Vec<(NaiveDate, f64)> {
    let mut seen: BTreeMap<NaiveDate, f64> = BTreeMap::new();
    for (d, v) in raw {
        if let Some(date) = parse_ymd(d) {
            if v.is_finite() && *v > 0.0 {
                seen.insert(date, *v);
            }
        }
    }
    seen.into_iter().collect()
}

// ---------- 折溢价 ----------

/// MR-ETF-02：同日收盘价 / 净值 − 1。日期不一致 → missing（不跨日计算）。
/// B3：T 日缺净值时不得把 T−1 的结果冒充当日——净值滞后于最新收盘日 →
/// 状态 stale（历史参考），日期如实标注。
pub fn premium_assess(
    close_series: &[(NaiveDate, f64)],
    nav_series: &[NavRow],
) -> PremiumAssess {
    let nav_map: BTreeMap<NaiveDate, f64> = nav_series
        .iter()
        .map(|(d, y, _)| (*d, *y))
        .collect();
    // 找最近一个「ETF 收盘日 == 净值日」的日期（都用 ≤ 今天的数据）。
    for (d, close) in close_series.iter().rev() {
        if let Some(nav) = nav_map.get(d) {
            if nav.is_finite() && *nav > 0.0 {
                let premium = close / nav - 1.0;
                let as_of = d.format("%Y-%m-%d").to_string();
                // 净值滞后：还存在比共同日更新的收盘日（净值通常 T+1 发布）。
                let nav_lags = close_series
                    .last()
                    .map(|(cd, _)| *cd > *d)
                    .unwrap_or(false);
                let (status, reason, tail) = if nav_lags {
                    (
                        Status::Stale,
                        "NAV_LAGS_CLOSE",
                        "净值尚未更新到最新交易日，本值为历史参考，不是当日折溢价。",
                    )
                } else {
                    (Status::Available, "OK", "")
                };
                return PremiumAssess {
                    status,
                    value: Some(premium),
                    as_of: Some(as_of.clone()),
                    close: Some(*close),
                    nav: Some(*nav),
                    reason: reason.into(),
                    detail: format!(
                        "同日（{as_of}）收盘价 {close:.3} / 单位净值 {nav:.4} − 1；净值与价格必须同一交易日才计算。{tail}"
                    ),
                };
            }
        }
    }
    PremiumAssess {
        status: Status::Missing,
        value: None,
        as_of: None,
        close: None,
        nav: None,
        reason: "NO_COMMON_DATE".into(),
        detail: "ETF 收盘日与净值公布日没有同日数据（净值通常 T+1 发布），不跨日计算折溢价。".into(),
    }
}

// ---------- 跟踪偏离 / 误差 ----------

/// 窗口守卫：日差样本下限（不足则误差不可计算）。
pub const TRACKING_MIN_SAMPLES: usize = 30;
/// 窗口内共同日期最大自然日间隔（超过说明序列断档，误差不可计算）。
pub const TRACKING_MAX_GAP_DAYS: i64 = 14;

/// MR-ETF-03：最近 60 个共同交易日的跟踪偏离与误差。
/// 偏离 = 基金累计收益 − 基准累计收益（算术差，百分点；10%−8%=2pp）。
/// 误差只在样本≥30 且窗口内日期间隔≤14 天时计算，否则 insufficient_sample。
/// `index_series`：跟踪指数的价格序列（来自新浪 K 线缓存）。
pub fn tracking_assess(
    nav_series: &[NavRow],
    index_series: &[(NaiveDate, f64)],
) -> TrackingAssess {
    let idx_map: BTreeMap<NaiveDate, f64> = index_series
        .iter()
        .filter(|(_, v)| v.is_finite() && *v > 0.0)
        .map(|(d, v)| (*d, *v))
        .collect();
    // 共同日期（升序），只保留两天都有数据的位置；日收益用相邻共同日期。
    let common: Vec<(NaiveDate, f64, f64, bool)> = nav_series
        .iter()
        .filter_map(|(d, y, div)| {
            let idx = idx_map.get(d).copied()?;
            (y.is_finite() && *y > 0.0 && idx.is_finite() && idx > 0.0)
                .then_some((*d, *y, idx, *div))
        })
        .collect();
    let base = TrackingAssess {
        status: Status::Missing,
        window: common.len(),
        difference: None,
        error_annualized: None,
        start: common.first().map(|(d, _, _, _)| d.format("%Y-%m-%d").to_string()),
        end: common.last().map(|(d, _, _, _)| d.format("%Y-%m-%d").to_string()),
        dividend_events: common.iter().filter(|(_, _, _, div)| *div).count(),
        reason: "OK".into(),
        detail: String::new(),
    };
    if common.len() < 2 {
        return TrackingAssess {
            reason: "NO_COMMON_DATE".to_string(),
            detail: "净值与指数没有可对齐的共同日期序列。".into(),
            ..base
        };
    }
    // 取最近 60 个共同交易日（含首尾）；日收益用相邻共同日期。
    let window: Vec<&(NaiveDate, f64, f64, bool)> =
        common.iter().rev().take(TRACKING_WINDOW_DAYS).collect();
    let window: Vec<&(NaiveDate, f64, f64, bool)> = window.into_iter().rev().collect();
    if window.len() < 2 {
        return TrackingAssess {
            status: Status::InsufficientSample,
            reason: "TRACKING_SAMPLE_INSUFFICIENT".to_string(),
            detail: format!("共同交易日窗口不足（{}<2）。", window.len()),
            ..base
        };
    }
    let mut nav_cum = 1.0f64;
    let mut idx_cum = 1.0f64;
    let mut diffs: Vec<f64> = Vec::new();
    let mut max_gap_days: i64 = 0;
    for pair in window.windows(2) {
        let (d0, nav0, idx0, _) = pair[0];
        let (d1, nav1, idx1, _) = pair[1];
        let rn = nav1 / nav0 - 1.0;
        let ri = idx1 / idx0 - 1.0;
        nav_cum *= 1.0 + rn;
        idx_cum *= 1.0 + ri;
        diffs.push(rn - ri);
        max_gap_days = max_gap_days.max((*d1 - *d0).num_days());
    }
    // B3 定义：偏离 = 基金累计收益 − 基准累计收益（算术差，百分点）。
    // 不是 (1+rf)/(1+rb)−1 的相对比值——两者在小差值时近似、大差值时明显不同。
    let difference = nav_cum - idx_cum;
    let mean = diffs.iter().sum::<f64>() / diffs.len() as f64;
    let var = diffs.iter().map(|d| (d - mean).powi(2)).sum::<f64>() / (diffs.len() as f64 - 1.0).max(1.0);
    let error_annualized = var.sqrt() * ANNUALIZATION.sqrt();
    let dividends_in_window = window.iter().filter(|(_, _, _, div)| *div).count();
    let start = window.first().map(|(d, _, _, _)| d.format("%Y-%m-%d").to_string());
    let end = window.last().map(|(d, _, _, _)| d.format("%Y-%m-%d").to_string());

    // 守卫：样本不足或日期断档 → 误差缺位，状态如实标注。
    let guard_note;
    let (status, reason, error_out) = if max_gap_days > TRACKING_MAX_GAP_DAYS {
        guard_note = format!(
            "窗口内共同日期最大间隔 {} 个自然日（>{}，序列断档），跟踪误差不可计算。",
            max_gap_days, TRACKING_MAX_GAP_DAYS
        );
        (Status::InsufficientSample, "TRACKING_DATE_GAP", None)
    } else if diffs.len() < TRACKING_MIN_SAMPLES {
        guard_note = format!(
            "日差样本 {} 个（<{}），跟踪误差不可计算；偏离仅作参考。",
            diffs.len(),
            TRACKING_MIN_SAMPLES
        );
        (Status::InsufficientSample, "TRACKING_SAMPLE_INSUFFICIENT", None)
    } else {
        guard_note = String::new();
        (Status::Available, "OK", Some(error_annualized))
    };

    let mut detail = format!(
        "口径：偏离=基金累计收益−基准累计收益（算术差，百分点；如 10%−8%=2pp）；\
         净值为未复权单位净值、指数为价格指数（不含成份股分红），两者口径不同、结果只作参考；\
         最近 {} 个共同交易日。",
        window.len()
    );
    if dividends_in_window > 0 {
        detail.push_str(&format!(
            " 窗口内基金分红 {} 次（净值跳减），偏离含分红影响，解读时需剔除该因素。",
            dividends_in_window
        ));
    }
    if !guard_note.is_empty() {
        detail.push(' ');
        detail.push_str(&guard_note);
    }
    TrackingAssess {
        status,
        window: window.len(),
        difference: Some(difference),
        error_annualized: error_out,
        start,
        end,
        dividend_events: dividends_in_window,
        reason: reason.into(),
        detail,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    /// 生成以 eval 收尾的连续日序列。
    fn series(n: usize, start_val: f64, eval: NaiveDate) -> Vec<(NaiveDate, f64)> {
        (0..n)
            .map(|i| (eval - chrono::Duration::days((n - 1 - i) as i64), start_val + i as f64 * 0.01))
            .collect()
    }

    #[test]
    fn parse_nav_series_reads_points_and_dividend_flags() {
        let js = r#"var fS_name = "测试";var Data_netWorthTrend = [
            {"x":1794758400000,"y":4.0549,"equityReturn":-0.9,"unitMoney":""},
            {"x":1794844800000,"y":3.8549,"equityReturn":-4.95,"unitMoney":"0.20"}
        ];"#;
        let rows = parse_nav_series(js).expect("应能解析");
        assert_eq!(rows.len(), 2);
        assert!(!rows[0].2, "无 unitMoney 非分红");
        assert!(rows[1].2, "unitMoney 非空 = 分红日");
        assert!(rows[1].0 > rows[0].0, "日期升序");
    }

    #[test]
    fn parse_nav_series_rejects_garbage() {
        assert!(parse_nav_series("var x = 1;").is_err());
        assert!(parse_nav_series("Data_netWorthTrend = [broken];").is_err());
    }

    /// MR-ETF-02：同日收盘/净值 → 折溢价；T 缺净值 → T−1 只作历史参考（stale）。
    #[test]
    fn premium_requires_same_day_close_and_nav() {
        let eval = date(2026, 11, 18);
        let closes = series(5, 4.0, eval); // 最后一日收盘 4.04
        let nav: Vec<NavRow> = series(5, 4.0, eval)
            .into_iter()
            .map(|(d, v)| (d, v / 1.01, false)) // 净值 = 价格/1.01 → 溢价 ≈ 1%
            .collect();
        let p = premium_assess(&closes, &nav);
        assert_eq!(p.status, Status::Available);
        assert_eq!(p.as_of.as_deref(), Some("2026-11-18"));
        assert!((p.value.unwrap() - 0.01).abs() < 1e-6);
        assert!(p.detail.contains("同一交易日"));

        // B3 反例修复：净值缺最后两日 → 最近共同日 = eval-2 < 最新收盘日。
        // 不得把 T−1 冒充当日：状态 stale、原因 NAV_LAGS_CLOSE、标注历史参考。
        let nav_short: Vec<NavRow> = nav.iter().take(3).cloned().collect();
        let p2 = premium_assess(&closes, &nav_short);
        assert_eq!(p2.status, Status::Stale);
        assert_eq!(p2.reason, "NAV_LAGS_CLOSE");
        assert_eq!(p2.as_of.as_deref(), Some("2026-11-16"), "日期如实为共同日");
        assert!(p2.value.is_some(), "历史值本身仍可呈现");
        assert!(p2.detail.contains("历史参考"), "{}", p2.detail);
        assert!(p2.detail.contains("不是当日折溢价"), "{}", p2.detail);

        // 完全无共同日 → missing
        let nav_far: Vec<NavRow> = series(5, 4.0, date(2020, 1, 1))
            .into_iter()
            .map(|(d, v)| (d, v, false))
            .collect();
        let p3 = premium_assess(&closes, &nav_far);
        assert_eq!(p3.status, Status::Missing);
        assert_eq!(p3.reason, "NO_COMMON_DATE");
        assert!(p3.value.is_none());
        let _ = eval;
    }

    /// MR-ETF-03：偏离与误差；偏离=基金累计收益−基准累计收益（算术差）。
    #[test]
    fn tracking_difference_and_error_over_common_window() {
        let eval = date(2026, 11, 18);
        // 净值与指数成比例（每日收益率完全一致）→ 偏离 0、误差 0
        let idx = series(80, 4000.0, eval);
        let nav: Vec<NavRow> = idx
            .iter()
            .map(|(d, v)| (*d, v * 4.0 / 4000.0, false))
            .collect();
        let t = tracking_assess(&nav, &idx);
        assert_eq!(t.status, Status::Available);
        assert!((t.difference.unwrap()).abs() < 1e-9, "同步序列偏离应为 0");
        assert!((t.error_annualized.unwrap()).abs() < 1e-6);
        assert_eq!(t.window, TRACKING_WINDOW_DAYS);
        assert_eq!(t.dividend_events, 0);
        assert!(t.detail.contains("基金累计收益−基准累计收益"), "{}", t.detail);

        // 净值每日额外 +0.05% 复利 → 偏离 = 累计收益差 > 0；日差恒定 → 误差≈0
        let nav2: Vec<NavRow> = idx
            .iter()
            .enumerate()
            .map(|(i, (d, v))| (*d, v * 4.0 / 4000.0 * 1.0005_f64.powi(i as i32), false))
            .collect();
        let t2 = tracking_assess(&nav2, &idx);
        assert!(t2.difference.unwrap() > 0.0);
        assert!(t2.error_annualized.unwrap() < 0.001, "恒定日差的误差应≈0");

        // 窗口内分红日 → dividend_events≥1 且 detail 标注
        let mut nav3 = nav.clone();
        let n = nav3.len();
        nav3[n - 10].2 = true; // 分红标记
        let t3 = tracking_assess(&nav3, &idx);
        assert_eq!(t3.dividend_events, 1);
        assert!(t3.detail.contains("分红"), "{}", t3.detail);
    }

    /// B3 定义回归（任务书例子）：基金累计 10%、基准累计 8% → 偏离 2 个百分点。
    /// 旧的相对比值口径会给出 1.10/1.08−1 ≈ 1.85pp，不能混标。
    #[test]
    fn tracking_difference_is_arithmetic_difference_not_ratio() {
        let eval = date(2026, 11, 18);
        let n = 31; // 31 个共同日 → 30 个日差，满足样本守卫
        let idx: Vec<(NaiveDate, f64)> = (0..n)
            .map(|i| {
                let d = eval - chrono::Duration::days((n - 1 - i) as i64);
                (d, 1000.0 * 1.08_f64.powf(i as f64 / (n - 1) as f64))
            })
            .collect();
        let nav: Vec<NavRow> = idx
            .iter()
            .map(|(d, _v)| {
                let i = (*d - (eval - chrono::Duration::days((n - 1) as i64))).num_days() as f64;
                (*d, 100.0 * 1.10_f64.powf(i / (n - 1) as f64), false)
            })
            .collect();
        let t = tracking_assess(&nav, &idx);
        assert_eq!(t.status, Status::Available);
        let diff = t.difference.unwrap();
        assert!((diff - 0.02).abs() < 1e-6, "10%−8% 应得 2 个百分点，实际 {diff}");
        assert!(t.error_annualized.is_some());
        let _ = idx;
    }

    /// 守卫：日差样本 <30 → 误差缺位（None）、状态 insufficient_sample、
    /// 偏离仍如实给出但 detail 标注仅作参考。
    #[test]
    fn tracking_error_requires_min_samples() {
        let eval = date(2026, 11, 18);
        let n = 20; // 20 个共同日 → 19 个日差 < 30
        let idx = series(n, 4000.0, eval);
        let nav: Vec<NavRow> = idx
            .iter()
            .map(|(d, v)| (*d, v * 4.0 / 4000.0, false))
            .collect();
        let t = tracking_assess(&nav, &idx);
        assert_eq!(t.status, Status::InsufficientSample);
        assert_eq!(t.reason, "TRACKING_SAMPLE_INSUFFICIENT");
        assert!(t.error_annualized.is_none(), "样本不足时误差不得计算");
        assert!(t.difference.is_some(), "偏离本身仍呈现并标注");
        assert!(t.detail.contains("仅作参考"), "{}", t.detail);
    }

    /// 守卫：窗口内共同日期最大间隔 >14 天（序列断档）→ 误差不可计算。
    #[test]
    fn tracking_error_requires_no_big_date_gap() {
        let eval = date(2026, 11, 18);
        let n = 80;
        let all = series(n, 4000.0, eval);
        // 指数序列挖掉 eval-45..=eval-26（20 个自然日）→ 窗口内出现 21 天断档。
        let lo = eval - chrono::Duration::days(45);
        let hi = eval - chrono::Duration::days(26);
        let idx: Vec<(NaiveDate, f64)> = all
            .iter()
            .filter(|(d, _)| *d < lo || *d > hi)
            .cloned()
            .collect();
        let nav: Vec<NavRow> = all
            .iter()
            .map(|(d, v)| (*d, v * 4.0 / 4000.0, false))
            .collect();
        let t = tracking_assess(&nav, &idx);
        assert_eq!(t.status, Status::InsufficientSample);
        assert_eq!(t.reason, "TRACKING_DATE_GAP");
        assert!(t.error_annualized.is_none(), "断档时误差不得计算");
        assert!(t.detail.contains("断档"), "{}", t.detail);
    }

    #[test]
    fn tracking_insufficient_common_days() {
        let eval = date(2026, 11, 18);
        let nav: Vec<NavRow> = series(1, 4.0, eval).into_iter().map(|(d, v)| (d, v, false)).collect();
        let idx = series(1, 4000.0, eval);
        // 单共同日 <2 → 走 NO_COMMON_DATE 分支（窗口无法取 2 天）。
        let t = tracking_assess(&nav, &idx);
        assert_eq!(t.status, Status::Missing);
        assert_eq!(t.reason, "NO_COMMON_DATE");
    }
}
