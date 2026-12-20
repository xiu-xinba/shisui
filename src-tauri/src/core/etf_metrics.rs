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

use crate::core::valuation::{parse_ymd, Status, STALE_AFTER_DAYS};
use chrono::{Datelike, FixedOffset, NaiveDate};

pub const METRICS_RULE_VERSION: &str = "shisui-etf-metrics/1";
/// 跟踪窗口：最近 60 个共同交易日（实验参数）。
pub const TRACKING_WINDOW_DAYS: usize = 60;
/// A 股年化交易日（实验参数，与 signals.annual_vol 一致）。
pub const ANNUALIZATION: f64 = 242.0;
/// 单位净值合理下限：低于此值视为异常（防止极小净值把折溢价放大成假信号）。
pub const MIN_NAV: f64 = 0.0001;
/// 相邻采样中位间隔上限（自然日）：中位间隔大于 4 天说明不是日频采样，
/// 不得把周频/隔周数据年化成“日频跟踪误差”。
pub const TRACKING_MAX_MEDIAN_GAP_DAYS: i64 = 4;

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

fn source_not_applicable(detail: &str) -> EtfSourceInfo {
    EtfSourceInfo {
        status: Status::NotApplicable,
        as_of: None,
        cache_date: None,
        stale: false,
        reason: "NOT_APPLICABLE".into(),
        detail: detail.to_string(),
    }
}

/// 品类/映射不适用时的占位指标（状态 not_applicable，原因如实）。
pub fn not_applicable_metrics(detail: &str) -> EtfMetrics {
    EtfMetrics {
        rule_version: METRICS_RULE_VERSION,
        fund_code: String::new(),
        nav_as_of: None,
        nav_latest: None,
        nav_source: source_not_applicable(detail),
        quote_source: source_not_applicable(detail),
        index_source: source_not_applicable(detail),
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
pub struct EtfSourceInfo {
    pub status: Status,
    /// 数据自身最新日期（YYYY-MM-DD）。
    pub as_of: Option<String>,
    /// 回退缓存的抓取日期（YYYYMMDD）。
    pub cache_date: Option<String>,
    pub stale: bool,
    pub reason: String,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct EtfMetrics {
    pub rule_version: &'static str,
    pub fund_code: String,
    pub nav_as_of: Option<String>,
    pub nav_latest: Option<f64>,
    /// B3：净值、ETF 收盘价、指数行情各自独立的状态与日期。
    pub nav_source: EtfSourceInfo,
    pub quote_source: EtfSourceInfo,
    pub index_source: EtfSourceInfo,
    pub premium: PremiumAssess,
    pub tracking: TrackingAssess,
}

// ---------- 数据结构 ----------

/// 单位净值序列的一行（日期, 净值, 是否分红日）。
pub type NavRow = (NaiveDate, f64, bool);

/// 按括号深度匹配提取 JS 变量绑定的 JSON 数组文本 `[...]`（跳过字符串字面量内的括号与 `];`）。
fn extract_js_array<'a>(js: &'a str, var_name: &str) -> Result<&'a str, String> {
    let start = js
        .find(var_name)
        .ok_or_else(|| format!("缺少 {var_name}"))?;
    let open = js[start..]
        .find('[')
        .ok_or_else(|| "净值序列缺 [".to_string())?
        + start;
    let mut depth = 0usize;
    let mut in_string: Option<char> = None;
    let mut escaped = false;
    for (offset, ch) in js[open..].char_indices() {
        if let Some(quote) = in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == quote {
                in_string = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => in_string = Some(ch),
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return Ok(&js[open..=open + offset]);
                }
            }
            _ => {}
        }
    }
    Err("净值序列缺 ]".to_string())
}

/// 解析东方财富 pingzhongdata 的 Data_netWorthTrend 片段。
/// 时间戳为 ms（按东八区取日）；unitMoney 非空视为分红日。
/// B3 完整性：缺时间戳/非法时间戳/非有限非正净值的行跳过（不默认 1970 年）；
/// 同日不同净值（超出 `1e-9` 容差）视为冲突并拒绝整份响应；同日容差内去重。
pub fn parse_nav_series(js: &str) -> Result<Vec<NavRow>, String> {
    let raw_array = extract_js_array(js, "Data_netWorthTrend")?;
    let values: Vec<serde_json::Value> =
        serde_json::from_str(raw_array).map_err(|e| format!("净值序列解析失败：{e}"))?;
    if values.is_empty() {
        return Err("净值序列为空".to_string());
    }
    let cst = FixedOffset::east_opt(8 * 3600).unwrap();
    let mut seen: BTreeMap<NaiveDate, (f64, bool)> = BTreeMap::new();
    let mut skipped = 0usize;
    for v in values {
        let Some(x) = v["x"].as_i64() else {
            skipped += 1;
            continue;
        };
        if x <= 0 {
            skipped += 1;
            continue;
        }
        let Some(y) = v["y"].as_f64() else {
            skipped += 1;
            continue;
        };
        if !y.is_finite() || y <= 0.0 {
            skipped += 1;
            continue;
        }
        let Some(dt) = chrono::DateTime::from_timestamp_millis(x) else {
            skipped += 1;
            continue;
        };
        let date = dt.with_timezone(&cst).date_naive();
        if !(1990..=2100).contains(&date.year()) {
            skipped += 1;
            continue;
        }
        let unit_money = v["unitMoney"].as_str().unwrap_or("").trim().to_string();
        let is_dividend = !unit_money.is_empty() && unit_money != "0.00";
        match seen.get(&date) {
            Some((prev, prev_div)) if (*prev - y).abs() < 1e-9 => {
                if is_dividend && !*prev_div {
                    seen.insert(date, (*prev, true));
                }
            }
            Some((prev, _)) => {
                return Err(format!(
                    "净值序列同日冲突：{} 同时出现 {prev} 与 {y}",
                    date.format("%Y-%m-%d")
                ));
            }
            None => {
                seen.insert(date, (y, is_dividend));
            }
        }
    }
    if seen.is_empty() {
        return Err(format!("净值序列没有有效行（跳过 {skipped} 行）"));
    }
    Ok(seen
        .into_iter()
        .map(|(d, (y, div))| (d, y, div))
        .collect())
}

/// 提取 JS 里 fS_code = "510300"; 这类字符串变量。
fn js_string_var(js: &str, name: &str) -> Option<String> {
    let pos = js.find(name)?;
    let rest = &js[pos + name.len()..];
    let q1 = rest.find('"')?;
    let after = &rest[q1 + 1..];
    let q2 = after.find('"')?;
    Some(after[..q2].to_string())
}

/// 带基金身份核验的净值响应解析（B3）：代码必须与请求一致、名称非空，
/// 再走结构/日期/净值完整性解析。HTTP 200 的错误正文会在这里被拒绝。
pub fn parse_nav_response(js: &str, expected_code: &str) -> Result<Vec<NavRow>, String> {
    let code = js_string_var(js, "fS_code")
        .ok_or_else(|| "净值响应缺少基金代码（fS_code），拒绝缓存".to_string())?;
    let name = js_string_var(js, "fS_name")
        .ok_or_else(|| "净值响应缺少基金名称（fS_name），拒绝缓存".to_string())?;
    if name.trim().is_empty() {
        return Err("净值响应基金名称为空，拒绝缓存".to_string());
    }
    let expected = expected_code.trim();
    if code.trim() != expected {
        return Err(format!(
            "净值响应基金代码不匹配：请求 {expected}，响应 {}",
            code.trim()
        ));
    }
    parse_nav_series(js)
}

/// 写缓存前的净值响应校验：身份、日期、未来值、极小值都必须合格。
/// 只有结构但全是未来/极小净值的响应会失败，从而保留上一份好缓存。
pub fn validate_nav_response(js: &str, expected_code: &str, eval: NaiveDate) -> Result<Vec<NavRow>, String> {
    let rows = parse_nav_response(js, expected_code)?;
    if rows.iter().any(|(d, _, _)| *d > eval) {
        return Err("净值响应包含未来日期，拒绝缓存".to_string());
    }
    if rows.iter().any(|(_, y, _)| *y < MIN_NAV) {
        return Err(format!("净值响应包含低于 {MIN_NAV} 的极小净值，拒绝缓存"));
    }
    if rows.is_empty() {
        return Err("净值响应没有有效行".to_string());
    }
    Ok(rows)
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

/// 数据源不可用时的占位折溢价（保留明确原因，不伪造数值）。
pub fn unavailable_premium(reason: &str, detail: &str) -> PremiumAssess {
    PremiumAssess {
        status: Status::Missing,
        value: None,
        as_of: None,
        close: None,
        nav: None,
        reason: reason.to_string(),
        detail: detail.to_string(),
    }
}

/// 数据源不可用时的占位跟踪指标（保留明确原因，不伪造数值）。
pub fn unavailable_tracking(reason: &str, detail: &str) -> TrackingAssess {
    TrackingAssess {
        status: Status::Missing,
        window: 0,
        difference: None,
        error_annualized: None,
        start: None,
        end: None,
        dividend_events: 0,
        reason: reason.to_string(),
        detail: detail.to_string(),
    }
}

// ---------- 折溢价 ----------

/// MR-ETF-02：同日收盘价 / 净值 − 1。日期不一致 → missing（不跨日计算）。
/// B3：评估日边界——未来同日数据拒绝；净值滞后或两项同日但已过期 → stale
/// （历史参考），不得为 Available/OK；极小/非法净值拒绝。
pub fn premium_assess(
    close_series: &[(NaiveDate, f64)],
    nav_series: &[NavRow],
    eval: NaiveDate,
) -> PremiumAssess {
    let close_map: BTreeMap<NaiveDate, f64> = close_series
        .iter()
        .filter(|(_, v)| v.is_finite() && *v > 0.0)
        .map(|(d, v)| (*d, *v))
        .collect();
    let nav_map: BTreeMap<NaiveDate, f64> = nav_series
        .iter()
        .filter(|(_, y, _)| y.is_finite() && *y > 0.0)
        .map(|(d, y, _)| (*d, *y))
        .collect();
    let missing = |reason: &str, detail: String| PremiumAssess {
        status: Status::Missing,
        value: None,
        as_of: None,
        close: None,
        nav: None,
        reason: reason.to_string(),
        detail,
    };
    if close_map.is_empty() || nav_map.is_empty() {
        return missing(
            "INPUT_EMPTY",
            "ETF 收盘价或单位净值序列为空，无法计算折溢价。".into(),
        );
    }
    let Some((&d, &close)) = close_map.iter().rev().find(|(d, _)| nav_map.contains_key(d)) else {
        return missing(
            "NO_COMMON_DATE",
            "ETF 收盘日与净值公布日没有同日数据（净值通常 T+1 发布），不跨日计算折溢价。"
                .into(),
        );
    };
    if d > eval {
        return missing(
            "FUTURE_DATA",
            format!(
                "最近同日数据为 {}，晚于评估日 {}，拒绝把未来数据当作当期折溢价。",
                d.format("%Y-%m-%d"),
                eval.format("%Y-%m-%d")
            ),
        );
    }
    let nav = nav_map[&d];
    if nav < MIN_NAV {
        return missing(
            "NAV_INVALID",
            format!(
                "{} 单位净值 {nav} 低于合理下限 {MIN_NAV}，拒绝用极小净值放大折溢价。",
                d.format("%Y-%m-%d")
            ),
        );
    }
    let premium = close / nav - 1.0;
    if !premium.is_finite() || premium <= -1.0 {
        return missing(
            "PREMIUM_INVALID",
            format!("折溢价计算结果无效：收盘价 {close} / 净值 {nav}。"),
        );
    }
    let latest_close = close_map.keys().next_back().copied();
    let nav_lags = latest_close.map(|cd| cd > d).unwrap_or(false);
    let stale_days = (eval - d).num_days() > STALE_AFTER_DAYS;
    let (status, reason) = if nav_lags {
        (Status::Stale, "NAV_LAGS_CLOSE")
    } else if stale_days {
        (Status::Stale, "DATA_STALE")
    } else {
        (Status::Available, "OK")
    };
    let tail = match reason {
        "NAV_LAGS_CLOSE" => "净值尚未更新到最新交易日，本值为历史参考，不是当日折溢价。",
        "DATA_STALE" => "两项同日但已超过过期阈值，本值仅作历史参考，不是当期折溢价。",
        _ => "",
    };
    PremiumAssess {
        status,
        value: Some(premium),
        as_of: Some(d.format("%Y-%m-%d").to_string()),
        close: Some(close),
        nav: Some(nav),
        reason: reason.into(),
        detail: format!(
            "同日（{}）收盘价 {close:.3} / 单位净值 {nav:.4} − 1；净值与价格必须同一交易日才计算。{tail}",
            d.format("%Y-%m-%d")
        ),
    }
}

// ---------- 跟踪偏离 / 误差 ----------

/// 窗口守卫：日差样本下限（不足则误差不可计算）。
pub const TRACKING_MIN_SAMPLES: usize = 30;
/// 窗口内共同日期最大自然日间隔（超过说明序列断档，误差不可计算）。
pub const TRACKING_MAX_GAP_DAYS: i64 = 14;

/// B3：分红日可从完整原始响应独立提取；即使除息日净值缺失/非法，也不能丢掉分红事件。
pub fn parse_dividend_dates(js: &str) -> Vec<NaiveDate> {
    let mut out = std::collections::BTreeSet::new();
    let Ok(raw_array) = extract_js_array(js, "Data_netWorthTrend") else { return Vec::new() };
    let Ok(values) = serde_json::from_str::<Vec<serde_json::Value>>(raw_array) else { return Vec::new() };
    let cst = FixedOffset::east_opt(8 * 3600).unwrap();
    for v in values {
        let Some(x) = v["x"].as_i64() else { continue };
        if x <= 0 { continue }
        let Some(dt) = chrono::DateTime::from_timestamp_millis(x) else { continue };
        let date = dt.with_timezone(&cst).date_naive();
        if !(1990..=2100).contains(&date.year()) { continue }
        let unit_money = v["unitMoney"].as_str().unwrap_or("").trim();
        if !unit_money.is_empty() && unit_money != "0.00" {
            out.insert(date);
        }
    }
    out.into_iter().collect()
}

pub fn tracking_assess_with_dividends(
    nav_series: &[NavRow],
    index_series: &[(NaiveDate, f64)],
    eval: NaiveDate,
    extra_dividend_dates: &[NaiveDate],
) -> TrackingAssess {
    let idx_map: BTreeMap<NaiveDate, f64> = index_series
        .iter()
        .filter(|(d, v)| *d <= eval && v.is_finite() && *v > 0.0)
        .map(|(d, v)| (*d, *v))
        .collect();
    let mut common: Vec<(NaiveDate, f64, f64, bool)> = nav_series
        .iter()
        .filter_map(|(d, y, div)| {
            if *d > eval {
                return None;
            }
            let idx = idx_map.get(d).copied()?;
            (y.is_finite() && *y > 0.0 && idx.is_finite() && idx > 0.0)
                .then_some((*d, *y, idx, *div))
        })
        .collect();
    common.sort_by_key(|(d, _, _, _)| *d);
    let common_start = common.first().map(|(d, _, _, _)| *d);
    let common_end = common.last().map(|(d, _, _, _)| *d);
    // 分红事件按完整净值窗口判断：指数除息日缺行情时，分红日不会进入 common，
    // 但仍必须阻止把未复权净值跳减误算成跟踪误差。
    let dividends_in_nav_window = match (common_start, common_end) {
        (Some(s), Some(e)) => {
            let mut dates: std::collections::BTreeSet<NaiveDate> = nav_series
                .iter()
                .filter(|(d, _, div)| *div && *d >= s && *d <= e)
                .map(|(d, _, _)| *d)
                .collect();
            for d in extra_dividend_dates {
                if *d >= s && *d <= e { dates.insert(*d); }
            }
            dates.len()
        }
        _ => 0,
    };
    let base = TrackingAssess {
        status: Status::Missing,
        window: common.len(),
        difference: None,
        error_annualized: None,
        start: common_start.map(|d| d.format("%Y-%m-%d").to_string()),
        end: common_end.map(|d| d.format("%Y-%m-%d").to_string()),
        dividend_events: dividends_in_nav_window,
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
    let window_start = window.first().map(|(d, _, _, _)| *d);
    let window_end = window.last().map(|(d, _, _, _)| *d);
    let window_div_dates: std::collections::BTreeSet<NaiveDate> = match (window_start, window_end) {
        (Some(s), Some(e)) => {
            let mut dates: std::collections::BTreeSet<NaiveDate> = nav_series
                .iter()
                .filter(|(d, _, div)| *div && *d >= s && *d <= e)
                .map(|(d, _, _)| *d)
                .collect();
            for d in extra_dividend_dates {
                if *d >= s && *d <= e {
                    dates.insert(*d);
                }
            }
            dates
        }
        _ => std::collections::BTreeSet::new(),
    };
    let dividends_in_window = window_div_dates.len();

    let mut nav_cum = 1.0f64;
    let mut idx_cum = 1.0f64;
    let mut diffs: Vec<f64> = Vec::new();
    let mut gaps: Vec<i64> = Vec::new();
    let mut skipped_index_days = 0usize;
    let mut excluded_div_pairs = 0usize;
    for pair in window.windows(2) {
        let (d0, nav0, idx0, _) = pair[0];
        let (d1, nav1, idx1, _) = pair[1];
        let rn = nav1 / nav0 - 1.0;
        let ri = idx1 / idx0 - 1.0;
        nav_cum *= 1.0 + rn;
        idx_cum *= 1.0 + ri;
        gaps.push((*d1 - *d0).num_days());
        let crosses_dividend = window_div_dates
            .range((std::ops::Bound::Excluded(*d0), std::ops::Bound::Included(*d1)))
            .next()
            .is_some();
        if crosses_dividend {
            excluded_div_pairs += 1;
        } else {
            diffs.push(rn - ri);
            // 相邻共同日期之间若还有指数交易日，说明采样跳过了交易日（O(W log N) 范围查询）。
            if d0 < d1 {
                skipped_index_days += idx_map
                    .range((std::ops::Bound::Excluded(*d0), std::ops::Bound::Excluded(*d1)))
                    .count();
            }
        }
    }
    gaps.sort_unstable();
    let median_gap = gaps[gaps.len() / 2];
    let max_gap_days = *gaps.iter().max().unwrap_or(&0);
    // B3 定义：偏离 = 基金累计收益 − 基准累计收益（算术差，百分点）。
    let difference = nav_cum - idx_cum;
    let error_annualized = if diffs.len() >= 2 {
        let mean = diffs.iter().sum::<f64>() / diffs.len() as f64;
        let var =
            diffs.iter().map(|d| (d - mean).powi(2)).sum::<f64>() / (diffs.len() as f64 - 1.0);
        Some(var.sqrt() * ANNUALIZATION.sqrt())
    } else {
        None
    };
    let start = window.first().map(|(d, _, _, _)| d.format("%Y-%m-%d").to_string());
    let end = window.last().map(|(d, _, _, _)| d.format("%Y-%m-%d").to_string());

    let is_stale = window
        .last()
        .is_some_and(|(d, _, _, _)| (eval - *d).num_days() > STALE_AFTER_DAYS);

    // 守卫顺序：非有限值 → 过期 → 断档 → 非日频/跳日 → 有效日差样本（含分红剔除后不足）。
    let guard_note;
    let (status, reason, error_out) = if !difference.is_finite()
        || !nav_cum.is_finite()
        || !idx_cum.is_finite()
        || error_annualized.is_some_and(|e| !e.is_finite())
    {
        guard_note = "收益/偏离/误差出现非有限值，指标不可用。".to_string();
        (Status::Missing, "TRACKING_NON_FINITE", None)
    } else if is_stale {
        guard_note = format!(
            "最新共同交易日距评估日超过 {} 天，跟踪误差数据已过期。",
            STALE_AFTER_DAYS
        );
        (Status::Stale, "TRACKING_STALE", None)
    } else if max_gap_days > TRACKING_MAX_GAP_DAYS {
        guard_note = format!(
            "窗口内共同日期最大间隔 {} 个自然日（>{}，序列断档），跟踪误差不可计算。",
            max_gap_days, TRACKING_MAX_GAP_DAYS
        );
        (Status::InsufficientSample, "TRACKING_DATE_GAP", None)
    } else if median_gap > TRACKING_MAX_MEDIAN_GAP_DAYS || skipped_index_days > 0 {
        guard_note = format!(
            "采样不是相邻交易日（中位间隔 {} 天，跳过指数交易日 {} 个），不能按日频年化跟踪误差；偏离仅作参考。",
            median_gap, skipped_index_days
        );
        (Status::InsufficientSample, "TRACKING_NOT_ADJACENT", None)
    } else if diffs.len() < TRACKING_MIN_SAMPLES {
        if dividends_in_window > 0 {
            guard_note = format!(
                "窗口内基金分红 {dividends_in_window} 次（剔除 {excluded_div_pairs} 个跨除息日收益差后，剩余有效日差 {} 个 < {}），跟踪误差不可计算；偏离仅作参考。",
                diffs.len(),
                TRACKING_MIN_SAMPLES
            );
            (Status::InsufficientSample, "TRACKING_DIVIDEND_EVENT", None)
        } else {
            guard_note = format!(
                "日差样本 {} 个（<{}），跟踪误差不可计算；偏离仅作参考。",
                diffs.len(),
                TRACKING_MIN_SAMPLES
            );
            (Status::InsufficientSample, "TRACKING_SAMPLE_INSUFFICIENT", None)
        }
    } else {
        guard_note = if excluded_div_pairs > 0 {
            format!(
                "窗口内基金分红 {} 次，已剔除 {} 个跨除息日收益差，基于其余 {} 个正常交易日差计算跟踪误差；累计偏离仍为未复权口径，含分红跳减影响。",
                dividends_in_window,
                excluded_div_pairs,
                diffs.len()
            )
        } else {
            String::new()
        };
        (Status::Available, "OK", error_annualized)
    };

    let mut detail = format!(
        "口径：偏离=基金累计收益−基准累计收益（算术差，百分点；如 10%−8%=2pp）；\
         净值为未复权单位净值、指数为价格指数（不含成份股分红），两者口径不同、结果只作参考；\
         最近 {} 个共同交易日。",
        window.len()
    );
    if dividends_in_window > 0 && excluded_div_pairs == 0 {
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
        difference: difference.is_finite().then_some(difference),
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

    fn tracking_assess(
        nav_series: &[NavRow],
        index_series: &[(NaiveDate, f64)],
        eval: NaiveDate,
    ) -> TrackingAssess {
        tracking_assess_with_dividends(nav_series, index_series, eval, &[])
    }

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    /// 生成以 eval 收尾的连续日序列。
    fn series(n: usize, start_val: f64, eval: NaiveDate) -> Vec<(NaiveDate, f64)> {
        (0..n)
            .map(|i| (eval - chrono::Duration::days((n - 1 - i) as i64), start_val + i as f64 * 0.01))
            .collect()
    }


    /// B3：指数除息日缺行情时，完整净值窗口里的分红日期仍会被识别并剔除该跨除息日收益差。
    #[test]
    fn tracking_dividend_with_missing_index_day_excludes_dividend_pair() {
        let eval = date(2026, 11, 18);
        let idx = series(80, 4000.0, eval);
        let mut nav: Vec<NavRow> = idx
            .iter()
            .map(|(d, v)| (*d, v * 4.0 / 4000.0, false))
            .collect();
        nav[40].2 = true;
        nav[40].1 -= 0.5;
        let idx_missing: Vec<(NaiveDate, f64)> = idx
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != 40)
            .map(|(_, x)| *x)
            .collect();
        let t = tracking_assess(&nav, &idx_missing, eval);
        assert_eq!(t.status, Status::Available, "{}", t.detail);
        assert!(t.dividend_events >= 1);
        assert!(t.error_annualized.unwrap() < 0.001, "跨除息日跳减应已剔除");
        assert!(t.detail.contains("已剔除"), "{}", t.detail);
    }


    /// B3：除息日净值 null 时，extra_dividend_dates 独立保留并剔除跨日收益差。
    #[test]
    fn dividend_date_survives_null_nav_and_excludes_jump() {
        use chrono::TimeZone;
        let eval = date(2026, 11, 18);
        let cst = FixedOffset::east_opt(8 * 3600).unwrap();
        let ms = |d: NaiveDate| cst.from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap()).unwrap().timestamp_millis();
        let rows: Vec<String> = (0..80).map(|i| {
            let d = eval - chrono::Duration::days((79 - i) as i64);
            if i == 40 {
                format!("{{\"x\":{},\"y\":null,\"unitMoney\":\"0.20\"}}", ms(d))
            } else if i > 40 {
                // 除息后净值整体下移，跨越 i=40 的收益差若不剔除会严重污染误差
                format!("{{\"x\":{},\"y\":{},\"unitMoney\":\"\"}}", ms(d), 3.8 + i as f64 * 0.001)
            } else {
                format!("{{\"x\":{},\"y\":{},\"unitMoney\":\"\"}}", ms(d), 4.0 + i as f64 * 0.001)
            }
        }).collect();
        let js = format!(
            "var fS_name = \"测试\";var fS_code = \"510300\";var Data_netWorthTrend = [{}];",
            rows.join(",")
        );
        let divs = parse_dividend_dates(&js);
        assert_eq!(divs, vec![eval - chrono::Duration::days(39)]);
        let nav = parse_nav_series(&js).expect("有效净值行");
        assert_eq!(nav.len(), 79, "null 净值不进入可计算序列");
        let idx = series(80, 4000.0, eval);
        let t = tracking_assess_with_dividends(&nav, &idx, eval, &divs);
        assert_eq!(t.status, Status::Available, "{}", t.detail);
        assert_eq!(t.dividend_events, 1);
        assert!(t.error_annualized.unwrap() < 0.01, "未入 common 的 extra_dividend_dates 仍应剔除跨日跳变");
        assert!(t.detail.contains("已剔除"), "{}", t.detail);
    }
    /// B3：写缓存前拒绝未来净值与极小净值；正常同日净值通过。
    #[test]
    fn validate_nav_response_rejects_future_and_tiny_values() {
        use chrono::TimeZone;
        let eval = date(2026, 11, 18);
        let cst = FixedOffset::east_opt(8 * 3600).unwrap();
        let ms = |d: NaiveDate| cst.from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap()).unwrap().timestamp_millis();
        let js = |x: i64, y: f64| format!(
            "var fS_name = \"测试\";var fS_code = \"510300\";var Data_netWorthTrend = [{{\"x\":{x},\"y\":{y},\"unitMoney\":\"\"}}];"
        );
        assert!(validate_nav_response(&js(ms(eval), 4.0), "510300", eval).is_ok());
        let future = js(ms(eval + chrono::Duration::days(1)), 4.0);
        assert!(validate_nav_response(&future, "510300", eval).is_err(), "未来净值必须拒绝");
        let tiny = js(ms(eval), 1e-9);
        assert!(validate_nav_response(&tiny, "510300", eval).is_err(), "极小净值必须拒绝");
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
        let p = premium_assess(&closes, &nav, eval);
        assert_eq!(p.status, Status::Available);
        assert_eq!(p.as_of.as_deref(), Some("2026-11-18"));
        assert!((p.value.unwrap() - 0.01).abs() < 1e-6);
        assert!(p.detail.contains("同一交易日"));

        // B3 反例修复：净值缺最后两日 → 最近共同日 = eval-2 < 最新收盘日。
        // 不得把 T−1 冒充当日：状态 stale、原因 NAV_LAGS_CLOSE、标注历史参考。
        let nav_short: Vec<NavRow> = nav.iter().take(3).cloned().collect();
        let p2 = premium_assess(&closes, &nav_short, eval);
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
        let p3 = premium_assess(&closes, &nav_far, eval);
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
        let t = tracking_assess(&nav, &idx, eval);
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
        let t2 = tracking_assess(&nav2, &idx, eval);
        assert!(t2.difference.unwrap() > 0.0);
        assert!(t2.error_annualized.unwrap() < 0.001, "恒定日差的误差应≈0");

        // 窗口内单次分红日且除息跳跌 -5% → dividend_events=1、剔除跨除息对后其余 58 日仍可算出误差且不受污染
        let mut nav3 = nav.clone();
        let n = nav3.len();
        nav3[n - 10].2 = true; // 分红标记
        for item in &mut nav3[(n - 10)..] {
            item.1 *= 0.95; // 除息跳水 -5% 并维持除息后平台
        }
        let t3 = tracking_assess(&nav3, &idx, eval);
        assert_eq!(t3.dividend_events, 1);
        assert!(t3.detail.contains("分红"), "{}", t3.detail);
        assert!(t3.detail.contains("已剔除"), "{}", t3.detail);
        assert_eq!(t3.status, Status::Available);
        assert!(t3.error_annualized.unwrap() < 0.001, "单次除息跳空剔除后不应污染年化跟踪误差");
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
        let t = tracking_assess(&nav, &idx, eval);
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
        let t = tracking_assess(&nav, &idx, eval);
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
        let t = tracking_assess(&nav, &idx, eval);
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
        let t = tracking_assess(&nav, &idx, eval);
        assert_eq!(t.status, Status::Missing);
        assert_eq!(t.reason, "NO_COMMON_DATE");
    }

    /// B3：净值响应必须核验基金身份；缺时间戳的行跳过（不默认 1970），
    /// 同日冲突拒绝整份响应，非有限/非正净值跳过。
    #[test]
    fn nav_response_validates_identity_and_integrity() {
        let js = r#"var fS_name = "沪深300ETF";var fS_code = "510300";var Data_netWorthTrend = [
            {"x":1794758400000,"y":4.0549,"unitMoney":""},
            {"x":1794844800000,"y":3.8549,"unitMoney":"0.20"}
        ];"#;
        let rows = parse_nav_response(js, "510300").expect("正确基金应可解析");
        assert_eq!(rows.len(), 2);
        assert!(parse_nav_response(js, "159919").is_err(), "不同基金必须拒绝");
        assert!(parse_nav_response("var x = 1;", "510300").is_err(), "缺身份必须拒绝");

        let with_missing = r#"var fS_name = "测试";var fS_code = "510300";var Data_netWorthTrend = [
            {"y":9.99},
            {"x":0,"y":9.99},
            {"x":1794758400000,"y":4.05}
        ];"#;
        let rows = parse_nav_response(with_missing, "510300").expect("缺时间戳行应跳过而不是 1970");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0.format("%Y-%m-%d").to_string(), "2026-11-16");

        let conflict = r#"var fS_name = "测试";var fS_code = "510300";var Data_netWorthTrend = [
            {"x":1794758400000,"y":4.05},
            {"x":1794758400000,"y":4.06}
        ];"#;
        assert!(parse_nav_response(conflict, "510300").is_err(), "同日冲突必须拒绝");
    }

    /// B3：同日但同时过期/未来/极小净值不得为 Available/OK。
    #[test]
    fn premium_rejects_future_stale_and_tiny_nav() {
        let eval = date(2026, 11, 18);
        let close = |d: NaiveDate, v: f64| vec![(d, v)];
        let nav = |d: NaiveDate, v: f64| vec![(d, v, false)];

        let ok = premium_assess(&close(eval, 4.04), &nav(eval, 4.0), eval);
        assert_eq!(ok.status, Status::Available);

        let old_day = eval - chrono::Duration::days(17);
        let stale = premium_assess(&close(old_day, 4.04), &nav(old_day, 4.0), eval);
        assert_eq!(stale.status, Status::Stale);
        assert_eq!(stale.reason, "DATA_STALE");
        assert!(stale.value.is_some(), "历史值仍可展示");

        let future = eval + chrono::Duration::days(1);
        let fut = premium_assess(&close(future, 4.04), &nav(future, 4.0), eval);
        assert_eq!(fut.status, Status::Missing);
        assert_eq!(fut.reason, "FUTURE_DATA");

        let tiny = premium_assess(&close(eval, 4.04), &nav(eval, 1e-9), eval);
        assert_eq!(tiny.status, Status::Missing);
        assert_eq!(tiny.reason, "NAV_INVALID");
        assert!(tiny.value.is_none());
    }

    /// B3 反例：每 7 天一条、共 60 条（净值与指数成比例）——旧实现按 59 个
    /// 日差年化，输出伪日频跟踪误差；新实现识别非相邻交易日，误差缺位。
    #[test]
    fn tracking_weekly_sampling_stops_pseudo_daily_error() {
        let eval = date(2026, 11, 18);
        let n = 60;
        let idx: Vec<(NaiveDate, f64)> = (0..n)
            .map(|i| (eval - chrono::Duration::days((n - 1 - i) as i64 * 7), 4000.0 + i as f64))
            .collect();
        let nav: Vec<NavRow> = idx
            .iter()
            .map(|(d, v)| (*d, *v * 4.0 / 4000.0, false))
            .collect();
        let t = tracking_assess(&nav, &idx, eval);
        assert_eq!(t.status, Status::InsufficientSample);
        assert_eq!(t.reason, "TRACKING_NOT_ADJACENT");
        assert!(t.error_annualized.is_none(), "不得输出伪日频年化误差");
        assert!(t.difference.is_some(), "累计偏离仍可呈现并标注");
        assert!(t.detail.contains("相邻交易日"), "{}", t.detail);
    }

    /// B3：高频分红导致剔除后正常日差 < 30 → 停止输出年化误差（TRACKING_DIVIDEND_EVENT）。
    #[test]
    fn tracking_dividend_window_stops_annualized_error() {
        let eval = date(2026, 11, 18);
        let idx = series(80, 4000.0, eval);
        let mut nav: Vec<NavRow> = idx
            .iter()
            .map(|(d, v)| (*d, v * 4.0 / 4000.0, false))
            .collect();
        let n = nav.len();
        // 最近 60 日窗口内标记 30 个非首日分红日，剔除 30 个跨除息对后仅剩 29 个正常日差（< 30）
        for i in (n - 59..n).step_by(2) {
            nav[i].2 = true;
        }
        let t = tracking_assess(&nav, &idx, eval);
        assert_eq!(t.status, Status::InsufficientSample);
        assert_eq!(t.reason, "TRACKING_DIVIDEND_EVENT");
        assert!(t.error_annualized.is_none());
        assert!(t.detail.contains("剩余有效日差"), "{}", t.detail);
    }

    #[test]
    fn parse_nav_series_uses_bracket_matching_and_tolerance() {
        // 含字符串内的 "];"、嵌套括号以及尾部无分号
        let js = r#"var fS_name = "测试";var fS_code = "510300";var Data_netWorthTrend = [
            {"x":1794758400000,"y":4.05,"unitMoney":"[note];","tags":["a];b"]},
            {"x":1794758400000,"y":4.0500000000005,"unitMoney":"0.10"}
        ] var other = [1, 2];"#;
        let rows = parse_nav_series(js).expect("括号深度匹配应正确提取数组，1e-9 容差内同日应去重");
        assert_eq!(rows.len(), 1);
        assert!(rows[0].2, "容差内同日分红标记应保留");

        let conflict = r#"var Data_netWorthTrend = [
            {"x":1794758400000,"y":4.05},
            {"x":1794758400000,"y":4.05001}
        ];"#;
        assert!(parse_nav_series(conflict).is_err(), "超出 1e-9 容差仍应判同日冲突");
    }

}
