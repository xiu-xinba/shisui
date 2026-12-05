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

use chrono::NaiveDate;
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

#[derive(Clone, Copy, Debug)]
pub struct WalkForwardConfig {
    pub split_index: usize,
    pub horizon: usize,
    pub min_oos: usize,
    pub min_state_samples: usize,
    pub assumptions: BacktestAssumptions,
}

impl WalkForwardConfig {
    pub fn new(split_index: usize, horizon: usize) -> Self {
        Self {
            split_index,
            horizon,
            min_oos: WF_MIN_OOS,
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
    pub oos_start: Option<String>,
    pub oos_end: Option<String>,
    pub observations: Vec<WalkForwardObservation>,
    pub by_state: Vec<StateForwardStats>,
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
    ValuationState::UndervaluedUnconfirmed,
    ValuationState::UndervaluedConfirmed,
    ValuationState::FairHold,
    ValuationState::OvervaluedTighten,
    ValuationState::InsufficientEvidence,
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
    if samples < min_samples || state == ValuationState::InsufficientEvidence {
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

    let mut observations = Vec::new();
    let mut gaps = Vec::new();
    let mut previous_state = None;
    let mut priced_oos = 0usize;
    for input in &inputs[config.split_index..] {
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

    let oos_count = inputs.len() - config.split_index;
    let sufficient = oos_count >= config.min_oos && priced_oos >= config.min_oos;
    if !sufficient {
        gaps.push(WalkForwardGap {
            as_of: None,
            reason: R_OOS_SAMPLE_INSUFFICIENT,
        });
    }

    let mut by_state = Vec::new();
    if sufficient {
        for state in VALUATION_STATES {
            let returns: Vec<f64> = observations
                .iter()
                .filter(|o| o.state == *state)
                .filter_map(|o| o.forward_price_return)
                .collect();
            if returns.is_empty() {
                continue;
            }
            by_state.push(state_stats(*state, returns, config.min_state_samples));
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
        oos_start: inputs.get(config.split_index).map(|i| i.as_of.clone()),
        oos_end: inputs.last().map(|i| i.as_of.clone()),
        observations,
        by_state,
        assumptions: config.assumptions,
        assumptions_fully_specified: config.assumptions.fully_specified(),
        // 1.4.0b 只计算未复权价格收益；即使假设全开也不认证策略净收益。
        conclusion_allowed: false,
        conclusion_blockers,
        stage_conclusion: None,
        gaps,
        detail: "样本外价格收益按估值状态分组；未复权、不含分红，未扣费用/跟踪/税费/滑点；entry=as_of 收盘，仅统计口径，不代表可执行成交或收益承诺。",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wf_input(index: &str, as_of: &str, pe_pct: f64) -> CompassInput {
        let mut input = CompassInput::empty(index, as_of);
        let macd_as_of = (NaiveDate::parse_from_str(as_of, "%Y-%m-%d").unwrap()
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
            &macd_as_of,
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
            &macd_as_of,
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
    fn walk_forward_uses_oos_and_price_only_evidence() {
        let (inputs, mut prices) = series(100);
        extend_prices(&mut prices, 5);
        let result = walk_forward(&inputs, &prices, &WalkForwardConfig::new(20, 5)).unwrap();
        assert_eq!(result.status, Status::Available);
        assert_eq!(result.in_sample_count, 20);
        assert_eq!(result.oos_count, 80);
        assert_eq!(result.priced_oos, 80);
        assert_eq!(result.observations.len(), 80);
        assert_eq!(result.price_basis, PRICE_BASIS);
        assert!(result.price_basis.contains("unadjusted"));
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
        assert_eq!(result.oos_count, 10);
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
        assert_eq!(
            result.by_state[0].state,
            ValuationState::InsufficientEvidence
        );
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
        assert_eq!(result.priced_oos, 10);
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
}
