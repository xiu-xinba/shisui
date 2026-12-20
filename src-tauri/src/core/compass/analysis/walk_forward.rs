//! walk-forward / 样本外评估契约（1.4.0b）。
//!
//! 这里只评估**样本外价格收益按估值状态分组**，不拟合阈值、不生成策略净收益：
//! - 阈值在上层 analysis 预注册，`split_index` 之前只作为样本内证据，不参与调参；
//! - 收益为未复权收盘价收益，不含分红；没有总收益序列时不得改称策略净收益；
//! - 费用、跟踪/折溢价、税费/滑点、分红、牛熊震荡未覆盖时，
//!   `conclusion_allowed=false`，`stage_conclusion=None`，只输出证据与缺口；
//! - 每个样本外观测的 `as_of` 必须严格递增；特征 as_of 晚于评估日直接报错
//!   （防未来函数），不会静默截断后继续。

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use crate::core::data::IndexPoint;
use crate::core::valuation::Status;

use super::*;

/// 回测假设：默认全部缺失；这里只做契约与阻断，不把缺失当 0。
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct BacktestAssumptions {
    pub total_return_series: bool,
    pub etf_fees: bool,
    pub tracking_and_premium: bool,
    pub taxes_and_slippage: bool,
    pub dividends: bool,
    pub bull_bear_regimes: bool,
}

impl BacktestAssumptions {
    pub fn fully_specified(self) -> bool {
        self.total_return_series
            && self.etf_fees
            && self.tracking_and_premium
            && self.taxes_and_slippage
            && self.dividends
            && self.bull_bear_regimes
    }

    pub fn blockers(self) -> Vec<&'static str> {
        let mut out = vec!["PRICE_ONLY_UNADJUSTED_NO_DIVIDENDS"];
        if !self.total_return_series {
            out.push("TOTAL_RETURN_SERIES_MISSING");
        }
        if !self.etf_fees {
            out.push("ETF_FEES_MISSING");
        }
        if !self.tracking_and_premium {
            out.push("TRACKING_AND_PREMIUM_MISSING");
        }
        if !self.taxes_and_slippage {
            out.push("TAXES_AND_SLIPPAGE_MISSING");
        }
        if !self.dividends {
            out.push("DIVIDENDS_MISSING");
        }
        if !self.bull_bear_regimes {
            out.push("BULL_BEAR_REGIMES_NOT_TESTED");
        }
        out
    }
}

pub const WF_MIN_NON_OVERLAPPING_OOS: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SamplingMode {
    NonOverlapping,
    MonthlyEnd,
    QuarterlyEnd,
}

#[derive(Clone, Copy, Debug)]
pub struct WalkForwardConfig {
    pub split_index: usize,
    pub horizon: usize,
    pub sampling_mode: SamplingMode,
    pub sampling_step: usize,
    pub fold_count: usize,
    pub min_oos: usize,
    pub min_state_samples: usize,
    pub assumptions: BacktestAssumptions,
}

impl WalkForwardConfig {
    pub fn new(split_index: usize, horizon: usize) -> Self {
        Self {
            split_index,
            horizon,
            sampling_mode: SamplingMode::NonOverlapping,
            sampling_step: horizon.max(1),
            fold_count: 3,
            min_oos: WF_MIN_NON_OVERLAPPING_OOS,
            min_state_samples: WF_MIN_STATE_SAMPLES,
            assumptions: BacktestAssumptions::default(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct WalkForwardGap {
    pub as_of: Option<String>,
    pub reason: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct WalkForwardObservation {
    pub as_of: String,
    pub state: ValuationState,
    /// 未复权价格收益，不含分红；None=缺价格/未到窗口。
    pub forward_price_return: Option<f64>,
    pub gap: Option<&'static str>,
}

#[derive(Clone, Debug, Serialize)]
pub struct StateForwardStats {
    pub state: ValuationState,
    pub samples: usize,
    pub status: Status,
    pub mean_price_return: Option<f64>,
    pub median_price_return: Option<f64>,
    pub positive_ratio: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct WalkForwardFold {
    pub fold_index: usize,
    pub train_end_index: usize,
    pub oos_start_date: String,
    pub oos_end_date: String,
    pub oos_count: usize,
    pub priced_oos: usize,
    pub by_state: Vec<StateForwardStats>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CrossFoldStateSummary {
    pub state: ValuationState,
    pub label: &'static str,
    pub folds_present: usize,
    pub total_samples: usize,
    pub mean_of_fold_medians: Option<f64>,
    pub positive_folds: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct WalkForwardResult {
    pub rule_version: &'static str,
    pub index_code: String,
    pub price_basis: &'static str,
    pub status: Status,
    pub split_index: usize,
    pub in_sample_count: usize,
    pub oos_count: usize,
    pub priced_oos: usize,
    pub horizon: usize,
    pub sampling_mode: SamplingMode,
    pub sampling_step: usize,
    pub oos_start: Option<String>,
    pub oos_end: Option<String>,
    pub observations: Vec<WalkForwardObservation>,
    pub by_state: Vec<StateForwardStats>,
    pub folds: Vec<WalkForwardFold>,
    pub cross_fold_summary: Vec<CrossFoldStateSummary>,
    pub assumptions: BacktestAssumptions,
    pub assumptions_fully_specified: bool,
    /// 1.4.0b 固定 false：本模块只算未复权价格收益，不能认证策略净收益。
    pub conclusion_allowed: bool,
    pub conclusion_blockers: Vec<&'static str>,
    pub stage_conclusion: Option<&'static str>,
    pub gaps: Vec<WalkForwardGap>,
    pub detail: &'static str,
}

const VALUATION_STATES: &[ValuationState] = &[
    ValuationState::DeepUndervalued,
    ValuationState::Undervalued,
    ValuationState::Fair,
    ValuationState::Overvalued,
];

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mid = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        (sorted[mid - 1] + sorted[mid]) / 2.0
    } else {
        sorted[mid]
    }
}

fn state_stats(state: ValuationState, returns: Vec<f64>, min_samples: usize) -> StateForwardStats {
    let samples = returns.len();
    if samples < min_samples || state == ValuationState::InsufficientData {
        return StateForwardStats {
            state,
            samples,
            status: Status::InsufficientSample,
            mean_price_return: None,
            median_price_return: None,
            positive_ratio: None,
        };
    }
    let positive = returns.iter().filter(|v| **v > 0.0).count() as f64 / samples as f64;
    StateForwardStats {
        state,
        samples,
        status: Status::Available,
        mean_price_return: Some(mean(&returns)),
        median_price_return: Some(median(&returns)),
        positive_ratio: Some(positive),
    }
}

fn collect_state_stats(observations: &[WalkForwardObservation], min_state_samples: usize) -> Vec<StateForwardStats> {
    let mut out = Vec::new();
    for state in VALUATION_STATES
        .iter()
        .copied()
        .chain(std::iter::once(ValuationState::InsufficientData))
    {
        let returns: Vec<f64> = observations
            .iter()
            .filter(|o| o.state == state)
            .filter_map(|o| o.forward_price_return)
            .collect();
        if returns.is_empty() {
            continue;
        }
        out.push(state_stats(state, returns, min_state_samples));
    }
    out
}

fn select_oos_indices(
    inputs: &[CompassInput],
    config: &WalkForwardConfig,
) -> Result<Vec<usize>, String> {
    let mut out = Vec::new();
    match config.sampling_mode {
        SamplingMode::NonOverlapping => {
            let step = config.sampling_step.max(config.horizon).max(1);
            let mut idx = config.split_index;
            while idx < inputs.len() {
                out.push(idx);
                idx += step;
            }
        }
        SamplingMode::MonthlyEnd => {
            let mut last_bucket: Option<(i32, u32)> = None;
            let mut last_idx = None;
            let min_gap = config.horizon.max(1);
            let mut push_non_overlapping = |idx: usize| {
                if out.last().is_none_or(|prev| idx.saturating_sub(*prev) >= min_gap) {
                    out.push(idx);
                }
            };
            for (idx, item) in inputs.iter().enumerate().skip(config.split_index) {
                let d = parse_date(&item.as_of)?;
                let bucket = (d.year(), d.month());
                if last_bucket != Some(bucket) {
                    if let Some(prev_idx) = last_idx {
                        push_non_overlapping(prev_idx);
                    }
                    last_bucket = Some(bucket);
                }
                last_idx = Some(idx);
            }
            if let Some(prev_idx) = last_idx {
                push_non_overlapping(prev_idx);
            }
        }
        SamplingMode::QuarterlyEnd => {
            let mut last_bucket: Option<(i32, u32)> = None;
            let mut last_idx = None;
            let min_gap = config.horizon.max(1);
            let mut push_non_overlapping = |idx: usize| {
                if out.last().is_none_or(|prev| idx.saturating_sub(*prev) >= min_gap) {
                    out.push(idx);
                }
            };
            for (idx, item) in inputs.iter().enumerate().skip(config.split_index) {
                let d = parse_date(&item.as_of)?;
                let bucket = (d.year(), (d.month() - 1) / 3);
                if last_bucket != Some(bucket) {
                    if let Some(prev_idx) = last_idx {
                        push_non_overlapping(prev_idx);
                    }
                    last_bucket = Some(bucket);
                }
                last_idx = Some(idx);
            }
            if let Some(prev_idx) = last_idx {
                push_non_overlapping(prev_idx);
            }
        }
    }
    Ok(out)
}

/// 样本外 walk-forward。阈值不参与拟合；只按状态分组统计未复权价格收益。
pub fn walk_forward(
    inputs: &[CompassInput],
    prices: &[IndexPoint],
    config: &WalkForwardConfig,
) -> Result<WalkForwardResult, String> {
    if inputs.is_empty() {
        return Err("INPUT_EMPTY：没有评估输入".into());
    }
    if config.split_index >= inputs.len() {
        return Err(format!(
            "SPLIT_OUT_OF_RANGE：split_index={} len={}",
            config.split_index,
            inputs.len()
        ));
    }
    if config.horizon == 0 || config.min_oos == 0 || config.min_state_samples == 0 {
        return Err("CONFIG_INVALID：horizon/min_oos/min_state_samples 必须 > 0".into());
    }
    let index_code = inputs[0].index_code.clone();
    let mut previous_date: Option<NaiveDate> = None;
    for input in inputs {
        if input.index_code != index_code {
            return Err(format!(
                "{R_INDEX_MISMATCH}：{} != {index_code}",
                input.index_code
            ));
        }
        let date = parse_date(&input.as_of)?;
        if let Some(prev) = previous_date {
            if date <= prev {
                return Err(format!(
                    "{R_INPUT_NOT_SORTED}：{} 未严格晚于上一评估日",
                    input.as_of
                ));
            }
        }
        previous_date = Some(date);
    }

    let mut price_map: BTreeMap<NaiveDate, f64> = BTreeMap::new();
    for p in prices {
        let date = parse_date(&p.date)?;
        if !p.close.is_finite() || p.close <= 0.0 {
            return Err(format!("PRICE_INVALID：{} close 非有限正数", p.date));
        }
        price_map.insert(date, p.close);
    }
    if price_map.is_empty() {
        return Err("PRICE_EMPTY：没有价格序列".into());
    }
    let price_dates: Vec<NaiveDate> = price_map.keys().copied().collect();

    let sampled_indices = select_oos_indices(inputs, config)?;
    let eff_step = match config.sampling_mode {
        SamplingMode::NonOverlapping => config.sampling_step.max(config.horizon).max(1),
        _ => config.sampling_step.max(1),
    };

    let mut observations = Vec::with_capacity(sampled_indices.len());
    let mut gaps = Vec::new();
    let mut previous_state = None;
    let mut priced_oos = 0usize;
    for &idx in &sampled_indices {
        let input = &inputs[idx];
        let assessment = assess_with_previous(input, previous_state)?;
        previous_state = Some(assessment.state);
        let as_of_date = parse_date(&input.as_of)?;
        let mut forward = None;
        let mut gap = None;
        match price_dates.binary_search(&as_of_date) {
            Ok(entry_idx) => {
                let exit_idx = entry_idx.checked_add(config.horizon);
                match exit_idx {
                    Some(exit_idx) if exit_idx < price_dates.len() => {
                        let entry = price_map[&price_dates[entry_idx]];
                        let exit = price_map[&price_dates[exit_idx]];
                        let value = exit / entry - 1.0;
                        if value.is_finite() {
                            forward = Some(value);
                            priced_oos += 1;
                        } else {
                            gap = Some(R_INVALID_VALUE);
                        }
                    }
                    _ => gap = Some(R_FORWARD_WINDOW_INCOMPLETE),
                }
            }
            Err(_) => gap = Some(R_PRICE_DATE_MISSING),
        }
        if let Some(reason) = gap {
            gaps.push(WalkForwardGap {
                as_of: Some(input.as_of.clone()),
                reason,
            });
        }
        observations.push(WalkForwardObservation {
            as_of: input.as_of.clone(),
            state: assessment.state,
            forward_price_return: forward,
            gap,
        });
    }

    let oos_count = sampled_indices.len();
    let sufficient = oos_count >= config.min_oos && priced_oos >= config.min_oos;
    if !sufficient {
        gaps.push(WalkForwardGap {
            as_of: None,
            reason: R_OOS_SAMPLE_INSUFFICIENT,
        });
    }

    let by_state = if sufficient {
        collect_state_stats(&observations, config.min_state_samples)
    } else {
        Vec::new()
    };

    let mut folds = Vec::new();
    if sufficient && !observations.is_empty() {
        let k = config.fold_count.max(1).min(observations.len());
        let base_len = observations.len() / k;
        let rem = observations.len() % k;
        let mut start = 0usize;
        for f in 0..k {
            let chunk = base_len + usize::from(f < rem);
            let end = start + chunk;
            let slice = &observations[start..end];
            let train_end_index = if start == 0 {
                config.split_index
            } else {
                sampled_indices[start]
            };
            let priced_in_fold = slice
                .iter()
                .filter(|o| o.forward_price_return.is_some())
                .count();
            folds.push(WalkForwardFold {
                fold_index: f + 1,
                train_end_index,
                oos_start_date: slice.first().map(|o| o.as_of.clone()).unwrap_or_default(),
                oos_end_date: slice.last().map(|o| o.as_of.clone()).unwrap_or_default(),
                oos_count: slice.len(),
                priced_oos: priced_in_fold,
                by_state: collect_state_stats(slice, config.min_state_samples),
            });
            start = end;
        }
    }

    let mut cross_fold_summary = Vec::new();
    if !folds.is_empty() {
        for &state in VALUATION_STATES {
            let mut folds_present = 0usize;
            let mut total_samples = 0usize;
            let mut medians = Vec::new();
            let mut positive_folds = 0usize;
            for fold in &folds {
                if let Some(st) = fold.by_state.iter().find(|s| s.state == state) {
                    total_samples += st.samples;
                    if st.status == Status::Available {
                        folds_present += 1;
                    }
                    if let Some(med) = st.median_price_return {
                        medians.push(med);
                        if med > 0.0 {
                            positive_folds += 1;
                        }
                    }
                }
            }
            if folds_present > 0 {
                cross_fold_summary.push(CrossFoldStateSummary {
                    state,
                    label: state.label(),
                    folds_present,
                    total_samples,
                    mean_of_fold_medians: (!medians.is_empty()).then(|| mean(&medians)),
                    positive_folds,
                });
            }
        }
    }

    let mut conclusion_blockers = config.assumptions.blockers();
    conclusion_blockers.push(R_HISTORICAL_AVAILABILITY_UNVERIFIED);
    if !sufficient {
        conclusion_blockers.push(R_OOS_SAMPLE_INSUFFICIENT);
    }
    let has_usable_state = by_state.iter().any(|s| s.status == Status::Available);
    if sufficient && !has_usable_state {
        conclusion_blockers.push("NO_USABLE_VALUATION_STATE");
    }
    if by_state.iter().any(|s| s.status != Status::Available) {
        conclusion_blockers.push("STATE_SAMPLE_INSUFFICIENT");
    }
    conclusion_blockers.sort_unstable();
    conclusion_blockers.dedup();
    let final_status = if sufficient && has_usable_state {
        Status::Available
    } else {
        Status::InsufficientSample
    };

    Ok(WalkForwardResult {
        rule_version: ANALYSIS_RULE_VERSION,
        index_code,
        price_basis: PRICE_BASIS,
        status: final_status,
        split_index: config.split_index,
        in_sample_count: config.split_index,
        oos_count,
        priced_oos,
        horizon: config.horizon,
        sampling_mode: config.sampling_mode,
        sampling_step: eff_step,
        oos_start: observations.first().map(|o| o.as_of.clone()),
        oos_end: observations.last().map(|o| o.as_of.clone()),
        observations,
        by_state,
        folds,
        cross_fold_summary,
        assumptions: config.assumptions,
        assumptions_fully_specified: config.assumptions.fully_specified(),
        // 1.4.0b 只计算未复权价格收益；即使假设全开也不认证策略净收益。
        conclusion_allowed: false,
        conclusion_blockers,
        stage_conclusion: None,
        gaps,
        detail: "非重叠/周期末样本外价格收益按估值状态多折扩展评估；价格口径明确为未复权、不含分红（unadjusted_price_only_no_dividends），未扣费用/跟踪/税费/滑点；仅统计口径，不代表可执行成交或收益承诺。",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wf_input(index: &str, as_of: &str, pe_pct: f64) -> CompassInput {
        let mut input = CompassInput::empty(index, as_of);
        let d = NaiveDate::parse_from_str(as_of, "%Y-%m-%d").unwrap();
        let wk_as_of = (d - chrono::Duration::days(d.weekday().num_days_from_monday() as i64 + 1))
            .format("%Y-%m-%d")
            .to_string();
        let mo_as_of = (NaiveDate::from_ymd_opt(d.year(), d.month(), 1).unwrap()
            - chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();
        input.pe_percentile = Feature::available(
            "index_pe_percentile",
            Percentile {
                pct: pe_pct,
                sample: 600,
            },
            as_of,
            "fixture",
        );
        input.ma200 = Feature::available(
            "ma200",
            Ma200Point {
                close: 4000.0,
                ma200: 3800.0,
                samples: 250,
            },
            as_of,
            "fixture",
        );
        input.macd_weekly = Feature::available(
            "macd_weekly",
            MacdPoint {
                dif: 1.0,
                dea: 0.0,
                hist: 1.0,
                bars_used: 60,
            },
            &wk_as_of,
            "fixture",
        );
        input.macd_monthly = Feature::available(
            "macd_monthly",
            MacdPoint {
                dif: 1.0,
                dea: 0.0,
                hist: 1.0,
                bars_used: 60,
            },
            &mo_as_of,
            "fixture",
        );
        input
    }

    fn series(n: usize) -> (Vec<CompassInput>, Vec<IndexPoint>) {
        let base = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let pe_values = [0.20, 0.40, 0.80, 0.60, 0.30];
        let mut inputs = Vec::new();
        let mut prices = Vec::new();
        for i in 0..n {
            let date = (base + chrono::Duration::days(i as i64))
                .format("%Y-%m-%d")
                .to_string();
            inputs.push(wf_input("000300", &date, pe_values[i % pe_values.len()]));
            prices.push(IndexPoint {
                date,
                close: 100.0 + i as f64 * 0.1,
                volume: 1.0,
                ..Default::default()
            });
        }
        (inputs, prices)
    }

    fn extend_prices(prices: &mut Vec<IndexPoint>, extra: usize) {
        let last = NaiveDate::parse_from_str(&prices.last().unwrap().date, "%Y-%m-%d").unwrap();
        let base_len = prices.len();
        for i in 1..=extra {
            prices.push(IndexPoint {
                date: (last + chrono::Duration::days(i as i64))
                    .format("%Y-%m-%d")
                    .to_string(),
                close: 100.0 + (base_len + i) as f64 * 0.1,
                volume: 1.0,
                ..Default::default()
            });
        }
    }

    #[test]
    fn walk_forward_uses_non_overlapping_multi_fold_and_price_only_evidence() {
        // 500 期输入，horizon=5 -> 非重叠 96 个样本，3 折每折 32 个样本，各状态稳定 >= 5 样本。
        let (inputs, mut prices) = series(500);
        extend_prices(&mut prices, 10);
        let result = walk_forward(&inputs, &prices, &WalkForwardConfig::new(20, 5)).unwrap();
        assert_eq!(result.status, Status::Available);
        assert_eq!(result.in_sample_count, 20);
        assert_eq!(result.sampling_mode, SamplingMode::NonOverlapping);
        assert_eq!(result.sampling_step, 5);
        assert_eq!(result.oos_count, 96);
        assert_eq!(result.priced_oos, 96);
        assert_eq!(result.observations.len(), 96);
        // 验证相邻样本外点间隔 >= horizon 天，绝无时间窗口重叠
        for pair in result.observations.windows(2) {
            let d0 = NaiveDate::parse_from_str(&pair[0].as_of, "%Y-%m-%d").unwrap();
            let d1 = NaiveDate::parse_from_str(&pair[1].as_of, "%Y-%m-%d").unwrap();
            assert!((d1 - d0).num_days() >= 5, "相邻观测日期不得重叠：{pair:?}");
        }
        assert!(result.folds.len() >= 3);
        assert!(!result.cross_fold_summary.is_empty());
        assert!(result
            .cross_fold_summary
            .iter()
            .any(|s| s.mean_of_fold_medians.is_some() && s.positive_folds >= 3));
        assert_eq!(result.price_basis, PRICE_BASIS);
        assert!(result.price_basis.contains("unadjusted"));
        assert!(result.detail.contains("未复权、不含分红"));
        assert!(!result.conclusion_allowed);
        assert!(result.stage_conclusion.is_none());
        assert!(result
            .conclusion_blockers
            .contains(&"PRICE_ONLY_UNADJUSTED_NO_DIVIDENDS"));
        assert!(result
            .conclusion_blockers
            .contains(&R_HISTORICAL_AVAILABILITY_UNVERIFIED));
        assert!(result
            .conclusion_blockers
            .contains(&"TOTAL_RETURN_SERIES_MISSING"));
        assert!(!result.by_state.is_empty());
        for stats in &result.by_state {
            assert_eq!(stats.status, Status::Available);
            assert!(stats.mean_price_return.is_some());
            assert!(stats.median_price_return.is_some());
            assert!(stats.positive_ratio.is_some());
        }
    }

    #[test]
    fn insufficient_oos_returns_evidence_only() {
        let (inputs, prices) = series(30);
        let result = walk_forward(&inputs, &prices, &WalkForwardConfig::new(20, 5)).unwrap();
        assert_eq!(result.status, Status::InsufficientSample);
        assert_eq!(result.oos_count, 2);
        assert!(result.by_state.is_empty());
        assert!(result.stage_conclusion.is_none());
        assert!(result
            .conclusion_blockers
            .contains(&R_OOS_SAMPLE_INSUFFICIENT));
        assert!(result
            .gaps
            .iter()
            .any(|g| g.reason == R_OOS_SAMPLE_INSUFFICIENT));
    }

    #[test]
    fn no_usable_valuation_state_is_insufficient() {
        let (mut inputs, mut prices) = series(100);
        extend_prices(&mut prices, 5);
        for input in &mut inputs {
            input.pe_percentile = Feature::missing("index_pe_percentile", "NO_PE_SOURCE", "—");
        }
        let result = walk_forward(&inputs, &prices, &WalkForwardConfig::new(20, 5)).unwrap();
        assert_eq!(result.status, Status::InsufficientSample);
        assert_eq!(result.by_state.len(), 1);
        assert_eq!(result.by_state[0].state, ValuationState::InsufficientData);
        assert_eq!(result.by_state[0].status, Status::InsufficientSample);
        assert!(result.by_state[0].mean_price_return.is_none());
        assert!(result
            .conclusion_blockers
            .contains(&"NO_USABLE_VALUATION_STATE"));
        assert!(result.stage_conclusion.is_none());
    }

    #[test]
    fn forward_window_and_future_features_are_blocked() {
        let (inputs, prices) = series(100);
        let result = walk_forward(&inputs, &prices, &WalkForwardConfig::new(20, 70)).unwrap();
        assert_eq!(result.status, Status::InsufficientSample);
        assert_eq!(result.priced_oos, 1);
        assert!(result
            .gaps
            .iter()
            .any(|g| g.reason == R_FORWARD_WINDOW_INCOMPLETE));

        let mut future = wf_input("000300", "2026-12-04", 0.2);
        future.pe_percentile.as_of = Some("2026-12-05".into());
        let err = assess(&future).unwrap_err();
        assert!(err.contains(R_FEATURE_AS_OF_FUTURE), "{err}");
    }

    #[test]
    fn walk_forward_rejects_unsorted_inputs() {
        let (mut inputs, prices) = series(10);
        inputs.swap(3, 4);
        let err = walk_forward(&inputs, &prices, &WalkForwardConfig::new(2, 2)).unwrap_err();
        assert!(err.contains(R_INPUT_NOT_SORTED), "{err}");
    }

    #[test]
    fn monthly_and_quarterly_end_enforce_non_overlapping_horizon_gap() {
        let (inputs, _) = series(600);
        for mode in [SamplingMode::MonthlyEnd, SamplingMode::QuarterlyEnd] {
            let mut cfg = WalkForwardConfig::new(0, 120);
            cfg.sampling_mode = mode;
            let idx = select_oos_indices(&inputs, &cfg).unwrap();
            assert!(idx.len() >= 2, "{mode:?} should produce at least 2 samples");
            for pair in idx.windows(2) {
                assert!(
                    pair[1] - pair[0] >= 120,
                    "{mode:?} overlapped: {:?} gap={}",
                    pair,
                    pair[1] - pair[0]
                );
            }
        }
    }
}
