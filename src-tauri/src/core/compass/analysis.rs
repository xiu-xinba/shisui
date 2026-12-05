//! 1.4.0b「ETF 罗盘」阈值/状态机、四问输出与 walk-forward 契约。
//!
//! 本模块只做**可复现的观测与情景**，不接 UI/命令，不输出买卖指令、目标价、
//! 收益承诺或系统仓位比例。核心边界：
//! - 只使用 `compass::readiness()` 中 availability=available 且 pipeline 为
//!   wired/source_ready 的特征；矩阵缺失的特征即使调用方传入值也会被清空并
//!   保留原 missing reason（不填 0、不代填）。
//! - 阈值预注册：PE 分位沿用 valuation 的 30%/70% 与 ≥500 样本；量能分位
//!   20%/80%；趋势确认=收盘>MA200 且周线 MACD 柱>0。所有判定无记忆，
//!   每次由当前观测重算，不在全样本上事后调参。
//! - 质量只展示可用证据；当前 ROE/盈利增速/分红率无同口径数据，明确
//!   “质量证据不足”，不编分数。
//! - 价格收益一律标注“未复权、不含分红”；没有总收益/复权序列时，不声称
//!   策略净收益或 ETF 可交易收益。
//! - walk-forward 只评估样本外价格分组；费用、跟踪/折溢价、税费/滑点、
//!   分红、牛熊震荡未覆盖时，`conclusion_allowed=false`，只给证据与缺口。
//!
//! 真实网络/真实数据不在测试中运行；测试使用合成 fixture。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use chrono::NaiveDate;
use serde::Serialize;

use crate::core::data::IndexPoint;
use crate::core::valuation::{Status, BAND_HIGH, BAND_LOW, PE_MIN_SAMPLES};

use super::{readiness, CompassReadiness, IndexReadiness, Pipeline, MIN_MACD_BARS};

pub mod real_data;
pub mod walk_forward;

pub const ANALYSIS_RULE_VERSION: &str = "shisui-compass-analysis/1";
/// 量能分位低/高阈值（实验参数，预注册）。
pub const VOLUME_LOW_BAND: f64 = 0.20;
pub const VOLUME_HIGH_BAND: f64 = 0.80;
pub const MIN_VOLUME_SAMPLES: usize = 250;
pub const MIN_PRICE_PCT_SAMPLES: usize = 500;
pub const MIN_MA200_SAMPLES: usize = 200;
/// 样本外最少观测数（实验参数）。
pub const WF_MIN_OOS: usize = 60;
/// 单个状态最少样本，少于只报计数、不报均值/中位数。
pub const WF_MIN_STATE_SAMPLES: usize = 5;
/// 价格口径：未复权、不含分红；不得改写成策略净收益。
pub const PRICE_BASIS: &str = "unadjusted_price_only_no_dividends";

pub const R_NOT_PROVIDED: &str = "NOT_PROVIDED";
pub const R_INVALID_VALUE: &str = "INVALID_VALUE";
pub const R_SAMPLE_INSUFFICIENT: &str = "SAMPLE_INSUFFICIENT";
pub const R_FEATURE_NOT_IN_MATRIX: &str = "FEATURE_NOT_IN_MATRIX";
pub const R_FEATURE_NOT_READY: &str = "FEATURE_NOT_READY";
pub const R_FEATURE_AS_OF_FUTURE: &str = "FEATURE_AS_OF_FUTURE";
pub const R_DISCIPLINE_INCOMPLETE: &str = "DISCIPLINE_INCOMPLETE";
pub const R_OOS_SAMPLE_INSUFFICIENT: &str = "OOS_SAMPLE_INSUFFICIENT";
pub const R_FORWARD_WINDOW_INCOMPLETE: &str = "FORWARD_WINDOW_INCOMPLETE";
pub const R_PRICE_DATE_MISSING: &str = "PRICE_DATE_MISSING";
pub const R_INPUT_NOT_SORTED: &str = "INPUT_NOT_SORTED";
pub const R_INDEX_MISMATCH: &str = "INDEX_MISMATCH";
pub const R_HISTORICAL_AVAILABILITY_UNVERIFIED: &str = "HISTORICAL_AVAILABILITY_UNVERIFIED";
pub const R_FEATURE_BAR_INCOMPLETE: &str = "FEATURE_BAR_INCOMPLETE";

// ---------- 特征容器 ----------

#[derive(Clone, Debug, Serialize)]
pub struct Feature<T> {
    pub metric: &'static str,
    pub value: Option<T>,
    pub status: Status,
    pub as_of: Option<String>,
    pub missing_reason: Option<&'static str>,
    pub source: &'static str,
}

impl<T> Feature<T> {
    pub fn available(
        metric: &'static str,
        value: T,
        as_of: impl Into<String>,
        source: &'static str,
    ) -> Self {
        Self {
            metric,
            value: Some(value),
            status: Status::Available,
            as_of: Some(as_of.into()),
            missing_reason: None,
            source,
        }
    }

    pub fn missing(metric: &'static str, reason: &'static str, source: &'static str) -> Self {
        Self {
            metric,
            value: None,
            status: Status::Missing,
            as_of: None,
            missing_reason: Some(reason),
            source,
        }
    }

    /// 只有 available + 有值 + 有 as_of 才算可用；stale/insufficient 一律不可用。
    fn usable(&self) -> bool {
        self.status == Status::Available && self.value.is_some() && self.as_of.is_some()
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Percentile {
    pub pct: f64,
    pub sample: usize,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Ma200Point {
    pub close: f64,
    pub ma200: f64,
    pub samples: usize,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct MacdPoint {
    pub dif: f64,
    pub dea: f64,
    pub hist: f64,
    pub bars_used: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct MissingEvidence {
    pub evidence_id: String,
    pub metric: &'static str,
    pub reason: &'static str,
}

// ---------- 输入 ----------

#[derive(Clone, Debug)]
pub struct QualityFeatures {
    pub roe: Feature<f64>,
    pub earnings_growth: Feature<f64>,
    pub payout_ratio: Feature<f64>,
}

impl QualityFeatures {
    fn empty() -> Self {
        Self {
            roe: Feature::missing("index_weighted_roe", R_NOT_PROVIDED, "—"),
            earnings_growth: Feature::missing("index_earnings_growth", R_NOT_PROVIDED, "—"),
            payout_ratio: Feature::missing("index_payout_ratio", R_NOT_PROVIDED, "—"),
        }
    }
}

/// 纪律字段全部由用户提供；系统不代填，也不生成系统仓位比例。
#[derive(Clone, Debug, Serialize)]
pub struct DisciplinePlan {
    pub horizon: Option<String>,
    pub risk_budget: Option<String>,
    pub planned_batches: Option<u32>,
    pub triggers: Vec<String>,
    pub counterfactual: Option<String>,
    pub review_date: Option<String>,
}

impl DisciplinePlan {
    pub fn empty() -> Self {
        Self {
            horizon: None,
            risk_budget: None,
            planned_batches: None,
            triggers: Vec::new(),
            counterfactual: None,
            review_date: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CompassInput {
    pub index_code: String,
    pub as_of: String,
    pub pe: Feature<f64>,
    pub pb: Feature<f64>,
    pub dividend_yield: Feature<f64>,
    pub erp: Feature<f64>,
    pub pe_percentile: Feature<Percentile>,
    pub price_percentile: Feature<Percentile>,
    pub ma200: Feature<Ma200Point>,
    pub macd_weekly: Feature<MacdPoint>,
    pub macd_monthly: Feature<MacdPoint>,
    pub volume_percentile: Feature<Percentile>,
    pub etf_fee: Feature<f64>,
    pub etf_scale: Feature<f64>,
    pub etf_liquidity: Feature<f64>,
    pub etf_premium: Feature<f64>,
    pub etf_tracking_error: Feature<f64>,
    pub margin: Feature<f64>,
    pub breadth: Feature<f64>,
    pub quality: QualityFeatures,
    pub discipline: DisciplinePlan,
}

impl CompassInput {
    pub fn empty(index_code: impl Into<String>, as_of: impl Into<String>) -> Self {
        Self {
            index_code: index_code.into(),
            as_of: as_of.into(),
            pe: Feature::missing("index_pe", R_NOT_PROVIDED, "—"),
            pb: Feature::missing("index_pb", R_NOT_PROVIDED, "—"),
            dividend_yield: Feature::missing("index_dividend_yield", R_NOT_PROVIDED, "—"),
            erp: Feature::missing("index_erp", R_NOT_PROVIDED, "—"),
            pe_percentile: Feature::missing("index_pe_percentile", R_NOT_PROVIDED, "—"),
            price_percentile: Feature::missing("price_percentile", R_NOT_PROVIDED, "—"),
            ma200: Feature::missing("ma200", R_NOT_PROVIDED, "—"),
            macd_weekly: Feature::missing("macd_weekly", R_NOT_PROVIDED, "—"),
            macd_monthly: Feature::missing("macd_monthly", R_NOT_PROVIDED, "—"),
            volume_percentile: Feature::missing("volume_percentile", R_NOT_PROVIDED, "—"),
            etf_fee: Feature::missing("etf_fee", R_NOT_PROVIDED, "—"),
            etf_scale: Feature::missing("etf_scale", R_NOT_PROVIDED, "—"),
            etf_liquidity: Feature::missing("etf_liquidity_20d", R_NOT_PROVIDED, "—"),
            etf_premium: Feature::missing("etf_premium_discount", R_NOT_PROVIDED, "—"),
            etf_tracking_error: Feature::missing("etf_tracking_error", R_NOT_PROVIDED, "—"),
            margin: Feature::missing("margin_market_balance", R_NOT_PROVIDED, "—"),
            breadth: Feature::missing("market_advance_decline", R_NOT_PROVIDED, "—"),
            quality: QualityFeatures::empty(),
            discipline: DisciplinePlan::empty(),
        }
    }

    /// 矩阵准入：矩阵不允许或状态非 available 的特征一律清值，保留原 reason。
    fn sanitize(&mut self, index: &IndexReadiness) {
        sanitize_feature(&mut self.pe, index);
        sanitize_feature(&mut self.pb, index);
        sanitize_feature(&mut self.dividend_yield, index);
        sanitize_feature(&mut self.erp, index);
        sanitize_feature(&mut self.pe_percentile, index);
        sanitize_feature(&mut self.price_percentile, index);
        sanitize_feature(&mut self.ma200, index);
        sanitize_feature(&mut self.macd_weekly, index);
        sanitize_feature(&mut self.macd_monthly, index);
        sanitize_feature(&mut self.volume_percentile, index);
        sanitize_feature(&mut self.etf_fee, index);
        sanitize_feature(&mut self.etf_scale, index);
        sanitize_feature(&mut self.etf_liquidity, index);
        sanitize_feature(&mut self.etf_premium, index);
        sanitize_feature(&mut self.etf_tracking_error, index);
        sanitize_feature(&mut self.margin, index);
        sanitize_feature(&mut self.breadth, index);
        sanitize_feature(&mut self.quality.roe, index);
        sanitize_feature(&mut self.quality.earnings_growth, index);
        sanitize_feature(&mut self.quality.payout_ratio, index);
    }
}

fn sanitize_feature<T>(feature: &mut Feature<T>, index: &IndexReadiness) {
    if feature.usable() {
        let Some(row) = index.rows.iter().find(|r| r.metric == feature.metric) else {
            feature.value = None;
            feature.status = Status::Missing;
            feature.missing_reason = Some(R_FEATURE_NOT_IN_MATRIX);
            return;
        };
        if row.availability == Status::Available
            && matches!(row.pipeline, Pipeline::Wired | Pipeline::SourceReady)
        {
            return;
        }
        feature.value = None;
        feature.status = if row.availability == Status::Available {
            Status::Missing
        } else {
            row.availability
        };
        feature.missing_reason = Some(row.missing_reason.unwrap_or(R_FEATURE_NOT_READY));
        return;
    }
    feature.value = None;
    if feature.missing_reason.is_none() {
        feature.missing_reason = Some(match feature.status {
            Status::Available => "FEATURE_VALUE_OR_AS_OF_MISSING",
            Status::Stale => "FEATURE_STALE",
            Status::InsufficientSample => R_SAMPLE_INSUFFICIENT,
            Status::Missing => R_NOT_PROVIDED,
            Status::NotApplicable => "FEATURE_NOT_APPLICABLE",
        });
    }
    if feature.status == Status::Available {
        feature.status = Status::Missing;
    }
}

// ---------- 输出类型 ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ValuationState {
    UndervaluedUnconfirmed,
    UndervaluedConfirmed,
    FairHold,
    OvervaluedTighten,
    InsufficientEvidence,
}

impl ValuationState {
    pub fn label(self) -> &'static str {
        match self {
            ValuationState::UndervaluedUnconfirmed => "低估未确认",
            ValuationState::UndervaluedConfirmed => "低估确认",
            ValuationState::FairHold => "合理持有",
            ValuationState::OvervaluedTighten => "高估收紧",
            ValuationState::InsufficientEvidence => "证据不足",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TrendState {
    Uptrend,
    Mixed,
    Downtrend,
    InsufficientEvidence,
}

impl TrendState {
    pub fn label(self) -> &'static str {
        match self {
            TrendState::Uptrend => "上行",
            TrendState::Mixed => "混合",
            TrendState::Downtrend => "下行",
            TrendState::InsufficientEvidence => "证据不足",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityState {
    AvailableEvidenceOnly,
    EvidenceInsufficient,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScenarioId {
    UndervaluedUnconfirmed,
    UndervaluedConfirmed,
    FairUptrend,
    FairMixed,
    FairDowntrend,
    OvervaluedTighten,
    EvidenceInsufficient,
}

pub struct ScenarioRule {
    pub id: ScenarioId,
    pub label: &'static str,
    pub entry: &'static str,
    pub exit: &'static str,
    pub counterfactual: &'static str,
}

/// 预注册情景表：只写观测条件与失效条件，不含买卖指令/目标价/收益承诺。
pub const SCENARIO_RULES: &[ScenarioRule] = &[
    ScenarioRule {
        id: ScenarioId::UndervaluedUnconfirmed,
        label: "低估未确认",
        entry: "PE 分位 ≤ 30%，且趋势确认未成立（未同时满足收盘 > MA200、周线 MACD 柱 > 0）",
        exit: "趋势确认成立 → 低估确认；或 PE 分位 > 30% → 合理持有",
        counterfactual: "若 PE 分位升破 30%，或趋势继续走弱，低估值判断失效。",
    },
    ScenarioRule {
        id: ScenarioId::UndervaluedConfirmed,
        label: "低估确认",
        entry: "PE 分位 ≤ 30%，且收盘 > MA200、周线 MACD 柱 > 0",
        exit: "趋势确认消失 → 低估未确认；或 PE 分位 > 30% → 合理持有",
        counterfactual: "若 PE 分位升破 30%，或趋势确认消失，低估确认失效。",
    },
    ScenarioRule {
        id: ScenarioId::FairUptrend,
        label: "合理持有·趋势上行",
        entry: "30% < PE 分位 < 70%，且趋势上行为主",
        exit: "PE 分位 ≤ 30% → 低估；或 ≥ 70% → 高估收紧；或趋势转为混合/下行",
        counterfactual: "若 PE 分位越过 30%/70% 阈值，或趋势方向改变，情景观测改变。",
    },
    ScenarioRule {
        id: ScenarioId::FairMixed,
        label: "合理持有·趋势混合",
        entry: "30% < PE 分位 < 70%，且趋势信号混合或不足",
        exit: "PE 分位越过 30%/70%，或趋势转为单边",
        counterfactual: "若趋势信号转为一致上行/下行，情景观测改变。",
    },
    ScenarioRule {
        id: ScenarioId::FairDowntrend,
        label: "合理持有·趋势下行",
        entry: "30% < PE 分位 < 70%，且趋势下行为主",
        exit: "PE 分位 ≤ 30% → 低估；或 ≥ 70% → 高估收紧；或趋势转为上行/混合",
        counterfactual: "若 PE 分位越过阈值，或趋势方向改变，情景观测改变。",
    },
    ScenarioRule {
        id: ScenarioId::OvervaluedTighten,
        label: "高估收紧",
        entry: "PE 分位 ≥ 70%",
        exit: "PE 分位 < 70% → 合理持有",
        counterfactual: "若 PE 分位回落至 70% 以下，高估收紧情景失效。",
    },
    ScenarioRule {
        id: ScenarioId::EvidenceInsufficient,
        label: "证据不足",
        entry: "PE 分位缺失、过期或样本 < 500；不判定估值状态",
        exit: "PE 分位恢复可用后，按当前阈值重算",
        counterfactual: "补足同口径 PE 分位前，任何估值状态都不成立。",
    },
];

#[derive(Clone, Debug, Serialize)]
pub struct ValuationAnswer {
    pub state: ValuationState,
    pub label: &'static str,
    pub status: Status,
    pub as_of: String,
    pub pe: Option<f64>,
    pub pb: Option<f64>,
    pub dividend_yield: Option<f64>,
    pub erp: Option<f64>,
    pub pe_percentile: Option<Percentile>,
    pub price_percentile: Option<Percentile>,
    pub confirmation: Option<bool>,
    pub confirmation_detail: String,
    pub evidence_ids: Vec<String>,
    pub missing: Vec<MissingEvidence>,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct QualityItem {
    pub metric: &'static str,
    pub value: f64,
    pub as_of: Option<String>,
    pub evidence_id: String,
    pub source: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct QualityAnswer {
    pub state: QualityState,
    pub status: Status,
    pub as_of: String,
    pub available: Vec<QualityItem>,
    pub evidence_ids: Vec<String>,
    pub missing: Vec<MissingEvidence>,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct TrendAnswer {
    pub state: TrendState,
    pub label: &'static str,
    pub status: Status,
    pub as_of: String,
    pub ma200: Option<Ma200Point>,
    pub ma200_position: Option<&'static str>,
    pub macd_weekly: Option<MacdPoint>,
    pub macd_monthly: Option<MacdPoint>,
    pub volume_percentile: Option<Percentile>,
    pub volume_bucket: Option<&'static str>,
    pub evidence_ids: Vec<String>,
    pub missing: Vec<MissingEvidence>,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct DisciplineAnswer {
    pub status: Status,
    pub as_of: String,
    pub horizon: Option<String>,
    pub risk_budget: Option<String>,
    pub planned_batches: Option<u32>,
    pub triggers: Vec<String>,
    pub counterfactual: Option<String>,
    pub review_date: Option<String>,
    pub missing_fields: Vec<&'static str>,
    pub invalid_fields: Vec<&'static str>,
    pub evidence_ids: Vec<String>,
    pub missing: Vec<MissingEvidence>,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProductAnswer {
    pub status: Status,
    pub as_of: String,
    pub etf_fee: Option<f64>,
    pub etf_scale: Option<f64>,
    pub etf_liquidity: Option<f64>,
    pub etf_premium: Option<f64>,
    pub etf_tracking_error: Option<f64>,
    pub evidence_ids: Vec<String>,
    pub missing: Vec<MissingEvidence>,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ContextAnswer {
    pub status: Status,
    pub as_of: String,
    pub margin_balance: Option<f64>,
    pub advance_decline: Option<f64>,
    pub evidence_ids: Vec<String>,
    pub missing: Vec<MissingEvidence>,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ScenarioView {
    pub id: ScenarioId,
    pub label: &'static str,
    pub entry_condition: &'static str,
    pub exit_condition: &'static str,
    pub counterfactual: &'static str,
    pub valuation_state: ValuationState,
    pub trend_state: TrendState,
    pub quality_state: QualityState,
    pub risk_budget: Option<String>,
    pub as_of: String,
    pub evidence_ids: Vec<String>,
    pub missing: Vec<MissingEvidence>,
    pub detail: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct TransitionView {
    pub from: ValuationState,
    pub to: ValuationState,
    pub allowed: bool,
    pub rule: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct RepresentativeEtf {
    pub fund_code: String,
    pub fund_name: String,
    pub index_code: String,
    pub scale_yi: Option<f64>,
    pub scale_as_of: Option<String>,
    pub management_fee_pct: f64,
    pub custody_fee_pct: f64,
    pub verified_at: String,
    pub source_url: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct CompassAssessment {
    pub rule_version: &'static str,
    pub index_code: String,
    pub as_of: String,
    pub state: ValuationState,
    /// 代表 ETF 来自 1.4.0a 就绪矩阵；这里只读引用，不重排/不改证据。
    pub representative_etf: Option<RepresentativeEtf>,
    pub valuation: ValuationAnswer,
    pub quality: QualityAnswer,
    pub trend: TrendAnswer,
    pub discipline: DisciplineAnswer,
    pub product: ProductAnswer,
    pub context: ContextAnswer,
    pub scenario: ScenarioView,
    pub transition: Option<TransitionView>,
    pub missing: Vec<MissingEvidence>,
    pub evidence_ids: Vec<String>,
    pub notes: Vec<&'static str>,
}

const NOTES: &[&str] = &[
    "阈值预注册：PE 分位 30%/70% 且样本≥500；量能分位 20%/80%；不做事后调参。",
    "价格口径为未复权、不含分红；没有总收益/复权序列，不出策略净收益或 ETF 可交易收益。",
    "质量无同口径数据时明确“质量证据不足”，不编分数。",
    "缺失/过期一律保持 missing，不补 0、不找第三方冒充。",
    "情景只是观测组合与失效条件，不是买卖指令、目标价或收益承诺。",
    "纪律字段由用户填写，系统不代填，不输出系统仓位比例。",
    "历史输入的发布时间未验证：HISTORICAL_AVAILABILITY_UNVERIFIED，不伪称已完整回放。",
];

fn matrix() -> &'static CompassReadiness {
    static MATRIX: OnceLock<CompassReadiness> = OnceLock::new();
    MATRIX.get_or_init(readiness)
}

fn matrix_index(code: &str) -> Result<&'static IndexReadiness, String> {
    matrix()
        .indices
        .iter()
        .find(|i| i.index_code == code)
        .ok_or_else(|| format!("INDEX_NOT_IN_COMPASS：{code}"))
}

fn parse_date(raw: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d")
        .map_err(|e| format!("日期不是 YYYY-MM-DD：{raw}（{e}）"))
}

fn evidence_id(index_code: &str, metric: &str) -> String {
    format!("{index_code}:{metric}")
}

fn missing(index_code: &str, metric: &'static str, reason: &'static str) -> MissingEvidence {
    MissingEvidence {
        evidence_id: evidence_id(index_code, metric),
        metric,
        reason,
    }
}

fn f64_state(feature: &Feature<f64>) -> Result<f64, &'static str> {
    if !feature.usable() {
        return Err(feature.missing_reason.unwrap_or(R_NOT_PROVIDED));
    }
    let value = feature.value.expect("usable 必有值");
    if !value.is_finite() {
        return Err(R_INVALID_VALUE);
    }
    Ok(value)
}

fn percentile_state(
    feature: &Feature<Percentile>,
    min_sample: usize,
) -> Result<&Percentile, &'static str> {
    if !feature.usable() {
        return Err(feature.missing_reason.unwrap_or(R_NOT_PROVIDED));
    }
    let value = feature.value.as_ref().expect("usable 必有值");
    if !value.pct.is_finite() || !(0.0..=1.0).contains(&value.pct) {
        return Err(R_INVALID_VALUE);
    }
    if value.sample < min_sample {
        return Err(R_SAMPLE_INSUFFICIENT);
    }
    Ok(value)
}

fn ma_state(feature: &Feature<Ma200Point>) -> Result<&Ma200Point, &'static str> {
    if !feature.usable() {
        return Err(feature.missing_reason.unwrap_or(R_NOT_PROVIDED));
    }
    let value = feature.value.as_ref().expect("usable 必有值");
    if !value.close.is_finite()
        || !value.ma200.is_finite()
        || value.close <= 0.0
        || value.ma200 <= 0.0
    {
        return Err(R_INVALID_VALUE);
    }
    if value.samples < MIN_MA200_SAMPLES {
        return Err(R_SAMPLE_INSUFFICIENT);
    }
    Ok(value)
}

fn macd_state(feature: &Feature<MacdPoint>) -> Result<&MacdPoint, &'static str> {
    if !feature.usable() {
        return Err(feature.missing_reason.unwrap_or(R_NOT_PROVIDED));
    }
    let value = feature.value.as_ref().expect("usable 必有值");
    if !value.dif.is_finite() || !value.dea.is_finite() || !value.hist.is_finite() {
        return Err(R_INVALID_VALUE);
    }
    if value.bars_used < MIN_MACD_BARS {
        return Err(R_SAMPLE_INSUFFICIENT);
    }
    Ok(value)
}

fn check_feature_as_of<T>(feature: &Feature<T>, eval: NaiveDate) -> Result<(), String> {
    if feature.usable() {
        let raw = feature.as_of.as_ref().expect("usable 必有 as_of");
        let date = parse_date(raw)?;
        if date > eval {
            return Err(format!(
                "{}：{} 的 as_of {} 晚于评估日 {}",
                R_FEATURE_AS_OF_FUTURE, feature.metric, raw, eval
            ));
        }
    }
    Ok(())
}

/// 周/月 MACD 只能来自已完成周期：as_of（最后完成 bar 的结束日）必须严格早于 eval。
fn check_completed_macd(feature: &Feature<MacdPoint>, eval: NaiveDate) -> Result<(), String> {
    if feature.usable() {
        let raw = feature.as_of.as_ref().expect("usable 必有 as_of");
        let date = parse_date(raw)?;
        if date >= eval {
            return Err(format!(
                "{}：{} 的 as_of {} 不早于评估日 {}（未完成周期不得使用）",
                R_FEATURE_BAR_INCOMPLETE, feature.metric, raw, eval
            ));
        }
    }
    Ok(())
}

fn validate_dates(input: &CompassInput, eval: NaiveDate) -> Result<(), String> {
    check_feature_as_of(&input.pe, eval)?;
    check_feature_as_of(&input.pb, eval)?;
    check_feature_as_of(&input.dividend_yield, eval)?;
    check_feature_as_of(&input.erp, eval)?;
    check_feature_as_of(&input.pe_percentile, eval)?;
    check_feature_as_of(&input.price_percentile, eval)?;
    check_feature_as_of(&input.ma200, eval)?;
    check_feature_as_of(&input.macd_weekly, eval)?;
    check_feature_as_of(&input.macd_monthly, eval)?;
    check_completed_macd(&input.macd_weekly, eval)?;
    check_completed_macd(&input.macd_monthly, eval)?;
    check_feature_as_of(&input.volume_percentile, eval)?;
    check_feature_as_of(&input.etf_fee, eval)?;
    check_feature_as_of(&input.etf_scale, eval)?;
    check_feature_as_of(&input.etf_liquidity, eval)?;
    check_feature_as_of(&input.etf_premium, eval)?;
    check_feature_as_of(&input.etf_tracking_error, eval)?;
    check_feature_as_of(&input.margin, eval)?;
    check_feature_as_of(&input.breadth, eval)?;
    check_feature_as_of(&input.quality.roe, eval)?;
    check_feature_as_of(&input.quality.earnings_growth, eval)?;
    check_feature_as_of(&input.quality.payout_ratio, eval)?;
    Ok(())
}

// ---------- 日线 → 趋势特征适配 ----------

/// 由日线收盘计算 MA200；只用 `date <= as_of` 的点，重复日期以后者为准。
/// 不足 200 个有效交易日返回 insufficient_sample，不填 0。
pub fn ma200_feature(points: &[IndexPoint], as_of: &str) -> Result<Feature<Ma200Point>, String> {
    let eval = parse_date(as_of)?;
    let mut by_date: BTreeMap<NaiveDate, (String, f64)> = BTreeMap::new();
    for p in points {
        let date = parse_date(&p.date)?;
        if date > eval {
            continue;
        }
        if !p.close.is_finite() || p.close <= 0.0 {
            return Err(format!("MA200_INVALID：{} close 非有限正数", p.date));
        }
        by_date.insert(date, (date.format("%Y-%m-%d").to_string(), p.close));
    }
    let samples = by_date.len();
    let last_date = by_date
        .keys()
        .next_back()
        .map(|d| d.format("%Y-%m-%d").to_string());
    if samples < MIN_MA200_SAMPLES {
        return Ok(Feature {
            metric: "ma200",
            value: None,
            status: Status::InsufficientSample,
            as_of: last_date,
            missing_reason: Some(R_SAMPLE_INSUFFICIENT),
            source: "IndexDaily",
        });
    }
    let closes: Vec<f64> = by_date.values().map(|(_, c)| *c).collect();
    let close = *closes.last().expect("样本非空");
    let window = &closes[closes.len() - MIN_MA200_SAMPLES..];
    let ma200 = window.iter().sum::<f64>() / window.len() as f64;
    Ok(Feature::available(
        "ma200",
        Ma200Point {
            close,
            ma200,
            samples,
        },
        last_date.expect("样本非空必有日期"),
        "IndexDaily",
    ))
}

/// 由日线聚合周/月线后计算 MACD；复用父模块 `build_bars`/`macd_from_bars`，
/// 当前未完成周期不会进入 MACD。数据不足返回 insufficient_sample。
pub fn macd_feature(
    points: &[IndexPoint],
    period: super::BarPeriod,
    as_of: &str,
) -> Result<Feature<MacdPoint>, String> {
    let metric = match period {
        super::BarPeriod::Weekly => "macd_weekly",
        super::BarPeriod::Monthly => "macd_monthly",
    };
    let outcome = super::macd(points, period, as_of)?;
    if let (Some(dif), Some(dea), Some(hist)) = (outcome.dif, outcome.dea, outcome.hist) {
        return Ok(Feature::available(
            metric,
            MacdPoint {
                dif,
                dea,
                hist,
                bars_used: outcome.bars_used,
            },
            outcome.as_of_bar.unwrap_or_else(|| as_of.to_string()),
            "IndexDaily",
        ));
    }
    Ok(Feature {
        metric,
        value: None,
        status: outcome.status,
        as_of: outcome.as_of_bar,
        missing_reason: Some(outcome.reason.unwrap_or(R_SAMPLE_INSUFFICIENT)),
        source: "IndexDaily",
    })
}

// ---------- 四问 ----------

/// 预注册的低估确认：收盘>MA200 且周线 MACD 柱>0；月线与综合趋势不参与。
fn undervalued_confirmed(trend: &TrendAnswer) -> bool {
    trend.ma200_position == Some("above")
        && trend
            .macd_weekly
            .as_ref()
            .is_some_and(|macd| macd.hist > 0.0)
}

fn build_valuation(input: &CompassInput, trend: &TrendAnswer, index_code: &str) -> ValuationAnswer {
    let pe = f64_state(&input.pe);
    let pb = f64_state(&input.pb);
    let dividend = f64_state(&input.dividend_yield);
    let erp = f64_state(&input.erp);
    let pe_pct = percentile_state(&input.pe_percentile, PE_MIN_SAMPLES);
    let price_pct = percentile_state(&input.price_percentile, MIN_PRICE_PCT_SAMPLES);

    let mut missing_items = Vec::new();
    for (result, metric) in [
        (pe.err(), input.pe.metric),
        (pb.err(), input.pb.metric),
        (dividend.err(), input.dividend_yield.metric),
        (erp.err(), input.erp.metric),
        (pe_pct.err(), input.pe_percentile.metric),
        (price_pct.err(), input.price_percentile.metric),
    ] {
        if let Some(reason) = result {
            missing_items.push(missing(index_code, metric, reason));
        }
    }

    let mut evidence_ids = Vec::new();
    for (result, metric) in [
        (pe.is_ok(), input.pe.metric),
        (pb.is_ok(), input.pb.metric),
        (dividend.is_ok(), input.dividend_yield.metric),
        (erp.is_ok(), input.erp.metric),
        (pe_pct.is_ok(), input.pe_percentile.metric),
        (price_pct.is_ok(), input.price_percentile.metric),
    ] {
        if result {
            evidence_ids.push(evidence_id(index_code, metric));
        }
    }

    let (state, status, confirmation, confirmation_detail, detail) = match pe_pct {
        Err(reason) => {
            let status = if input.pe_percentile.status == Status::Available {
                if reason == R_SAMPLE_INSUFFICIENT {
                    Status::InsufficientSample
                } else {
                    Status::Missing
                }
            } else {
                input.pe_percentile.status
            };
            (
                ValuationState::InsufficientEvidence,
                status,
                None,
                "无可用 PE 分位，不能确认估值。".to_string(),
                "PE 分位缺失、过期或样本不足；估值状态保持证据不足，不用点位分位代替。".to_string(),
            )
        }
        Ok(p) => {
            let confirmed = undervalued_confirmed(trend);
            let state = if p.pct <= BAND_LOW {
                if confirmed {
                    ValuationState::UndervaluedConfirmed
                } else {
                    ValuationState::UndervaluedUnconfirmed
                }
            } else if p.pct >= BAND_HIGH {
                ValuationState::OvervaluedTighten
            } else {
                ValuationState::FairHold
            };
            let confirmation = if matches!(
                state,
                ValuationState::UndervaluedUnconfirmed | ValuationState::UndervaluedConfirmed
            ) {
                Some(confirmed)
            } else {
                None
            };
            let confirmation_detail = match (state, confirmed) {
                (ValuationState::UndervaluedConfirmed, true) => {
                    "低估确认成立：收盘>MA200 且周线 MACD 柱>0。".to_string()
                }
                (ValuationState::UndervaluedUnconfirmed, false) => {
                    match (
                        trend.ma200_position,
                        trend.macd_weekly.as_ref().map(|m| m.hist),
                    ) {
                        (Some("above"), Some(hist)) if hist <= 0.0 => {
                            "周线 MACD 柱未转正，低估值未确认。".to_string()
                        }
                        (Some("above"), None) => {
                            "周线 MACD 柱缺失，低估值未确认。".to_string()
                        }
                        (None, _) => "收盘未站上 MA200，低估值未确认。".to_string(),
                        _ => "趋势确认条件未同时成立，低估值未确认。".to_string(),
                    }
                }
                _ => "趋势确认不适用于当前估值状态。".to_string(),
            };
            let detail = match state {
                ValuationState::UndervaluedConfirmed => {
                    "PE 分位 ≤30% 且趋势确认成立；仅是观测状态，不是买入指令。"
                }
                ValuationState::UndervaluedUnconfirmed => {
                    "PE 分位 ≤30%，但趋势确认未成立；不把低估值单独当确认。"
                }
                ValuationState::FairHold => "30% < PE 分位 < 70%，估值处于中间区间。",
                ValuationState::OvervaluedTighten => "PE 分位 ≥70%；情景为收紧，不输出卖出指令。",
                ValuationState::InsufficientEvidence => "证据不足。",
            }
            .to_string();
            (
                state,
                Status::Available,
                confirmation,
                confirmation_detail,
                format!("{detail} 点位分位仅作价格背景，不参与估值状态。"),
            )
        }
    };

    ValuationAnswer {
        state,
        label: state.label(),
        status,
        as_of: input.as_of.clone(),
        pe: pe.ok(),
        pb: pb.ok(),
        dividend_yield: dividend.ok(),
        erp: erp.ok(),
        pe_percentile: pe_pct.ok().cloned(),
        price_percentile: price_pct.ok().cloned(),
        confirmation,
        confirmation_detail,
        evidence_ids,
        missing: missing_items,
        detail,
    }
}

fn build_quality(input: &CompassInput, index_code: &str) -> QualityAnswer {
    let mut available = Vec::new();
    let mut missing_items = Vec::new();
    let mut statuses = Vec::new();
    for feature in [
        &input.quality.roe,
        &input.quality.earnings_growth,
        &input.quality.payout_ratio,
    ] {
        statuses.push(feature.status);
        match f64_state(feature) {
            Ok(value) => available.push(QualityItem {
                metric: feature.metric,
                value,
                as_of: feature.as_of.clone(),
                evidence_id: evidence_id(index_code, feature.metric),
                source: feature.source,
            }),
            Err(reason) => missing_items.push(missing(index_code, feature.metric, reason)),
        }
    }
    let state = if available.is_empty() {
        QualityState::EvidenceInsufficient
    } else {
        QualityState::AvailableEvidenceOnly
    };
    let status = if available.is_empty() {
        if statuses.contains(&Status::InsufficientSample) {
            Status::InsufficientSample
        } else {
            Status::Missing
        }
    } else {
        Status::Available
    };
    let detail = if available.is_empty() {
        "质量证据不足：ROE/盈利增速/分红率均无可用同口径数据；不编分数。"
    } else {
        "只展示可用质量证据，不合成评分；缺失项保持 missing。"
    };
    QualityAnswer {
        state,
        status,
        as_of: input.as_of.clone(),
        evidence_ids: available.iter().map(|q| q.evidence_id.clone()).collect(),
        available,
        missing: missing_items,
        detail: detail.to_string(),
    }
}

fn build_trend(input: &CompassInput, index_code: &str) -> TrendAnswer {
    let ma = ma_state(&input.ma200);
    let weekly = macd_state(&input.macd_weekly);
    let monthly = macd_state(&input.macd_monthly);
    let volume = percentile_state(&input.volume_percentile, MIN_VOLUME_SAMPLES);
    let mut missing_items = Vec::new();
    for (result, metric) in [
        (ma.err(), input.ma200.metric),
        (weekly.err(), input.macd_weekly.metric),
        (monthly.err(), input.macd_monthly.metric),
        (volume.err(), input.volume_percentile.metric),
    ] {
        if let Some(reason) = result {
            missing_items.push(missing(index_code, metric, reason));
        }
    }

    let above = ma.ok().map(|m| m.close > m.ma200);
    let weekly_signal = weekly.ok().and_then(|m| {
        if m.hist > 0.0 {
            Some(true)
        } else if m.hist < 0.0 {
            Some(false)
        } else {
            None
        }
    });
    let monthly_signal = monthly.ok().and_then(|m| {
        if m.hist > 0.0 {
            Some(true)
        } else if m.hist < 0.0 {
            Some(false)
        } else {
            None
        }
    });
    let signals: Vec<bool> = [above, weekly_signal, monthly_signal]
        .into_iter()
        .flatten()
        .collect();
    let state = if signals.len() < 2 {
        TrendState::InsufficientEvidence
    } else if signals.iter().all(|v| *v) {
        TrendState::Uptrend
    } else if signals.iter().all(|v| !*v) {
        TrendState::Downtrend
    } else {
        TrendState::Mixed
    };
    let status = if state == TrendState::InsufficientEvidence {
        if [
            input.ma200.status,
            input.macd_weekly.status,
            input.macd_monthly.status,
        ]
        .contains(&Status::InsufficientSample)
        {
            Status::InsufficientSample
        } else {
            Status::Missing
        }
    } else {
        Status::Available
    };
    let volume_bucket = volume.ok().map(|p| {
        if p.pct <= VOLUME_LOW_BAND {
            "低"
        } else if p.pct >= VOLUME_HIGH_BAND {
            "高"
        } else {
            "中"
        }
    });
    let ma200_position = above.map(|v| if v { "above" } else { "below" });
    let mut evidence_ids = Vec::new();
    for (ok, metric) in [
        (ma.is_ok(), input.ma200.metric),
        (weekly.is_ok(), input.macd_weekly.metric),
        (monthly.is_ok(), input.macd_monthly.metric),
        (volume.is_ok(), input.volume_percentile.metric),
    ] {
        if ok {
            evidence_ids.push(evidence_id(index_code, metric));
        }
    }
    let detail =
        format!(
        "MA200={}；周线 MACD 柱={}；月线 MACD 柱={}；量能分位={}（{}）。只用可用信号，缺失不填 0。",
        ma200_position.unwrap_or("missing"),
        weekly.ok().map(|m| format!("{:.4}", m.hist)).unwrap_or_else(|| "missing".into()),
        monthly.ok().map(|m| format!("{:.4}", m.hist)).unwrap_or_else(|| "missing".into()),
        volume.ok().map(|p| format!("{:.2}", p.pct)).unwrap_or_else(|| "missing".into()),
        volume_bucket.unwrap_or("missing"),
    );
    TrendAnswer {
        state,
        label: state.label(),
        status,
        as_of: input.as_of.clone(),
        ma200: ma.ok().cloned(),
        ma200_position,
        macd_weekly: weekly.ok().cloned(),
        macd_monthly: monthly.ok().cloned(),
        volume_percentile: volume.ok().cloned(),
        volume_bucket,
        evidence_ids,
        missing: missing_items,
        detail,
    }
}

fn build_discipline(plan: &DisciplinePlan, index_code: &str, as_of: &str) -> DisciplineAnswer {
    let mut missing_fields = Vec::new();
    let mut invalid_fields = Vec::new();
    let mut missing_items = Vec::new();
    let field = |name: &'static str| -> &'static str {
        match name {
            "horizon" => "discipline_horizon",
            "risk_budget" => "discipline_risk_budget",
            "planned_batches" => "discipline_planned_batches",
            "triggers" => "discipline_triggers",
            "counterfactual" => "discipline_counterfactual",
            "review_date" => "discipline_review_date",
            _ => "discipline_field",
        }
    };
    let mut check_text = |field_name: &'static str, value: &Option<String>, invalid: bool| {
        let empty = value.as_deref().map(str::trim).unwrap_or("").is_empty();
        if empty || invalid {
            missing_fields.push(field_name);
            if invalid {
                invalid_fields.push(field_name);
            }
            missing_items.push(missing(
                index_code,
                field(field_name),
                if invalid {
                    R_INVALID_VALUE
                } else {
                    R_DISCIPLINE_INCOMPLETE
                },
            ));
        }
    };
    check_text("horizon", &plan.horizon, false);
    check_text("risk_budget", &plan.risk_budget, false);
    check_text("counterfactual", &plan.counterfactual, false);
    let review_invalid = plan
        .review_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(parse_date)
        .is_some_and(|r| r.is_err());
    check_text("review_date", &plan.review_date, review_invalid);
    if plan.planned_batches.unwrap_or(0) == 0 {
        missing_fields.push("planned_batches");
        missing_items.push(missing(
            index_code,
            field("planned_batches"),
            R_DISCIPLINE_INCOMPLETE,
        ));
    }
    let triggers_ok =
        !plan.triggers.is_empty() && plan.triggers.iter().all(|t| !t.trim().is_empty());
    if !triggers_ok {
        missing_fields.push("triggers");
        missing_items.push(missing(
            index_code,
            field("triggers"),
            R_DISCIPLINE_INCOMPLETE,
        ));
    }
    let status = if missing_fields.is_empty() {
        Status::Available
    } else {
        Status::Missing
    };
    DisciplineAnswer {
        status,
        as_of: as_of.to_string(),
        horizon: plan.horizon.clone(),
        risk_budget: plan.risk_budget.clone(),
        planned_batches: plan.planned_batches,
        triggers: plan.triggers.clone(),
        counterfactual: plan.counterfactual.clone(),
        review_date: plan.review_date.clone(),
        missing_fields,
        invalid_fields,
        evidence_ids: Vec::new(),
        missing: missing_items,
        detail: "纪律字段由用户填写；系统不代填、不生成系统仓位比例。缺失字段保持 missing。"
            .to_string(),
    }
}

fn build_product(input: &CompassInput, index_code: &str) -> ProductAnswer {
    let mut missing_items = Vec::new();
    let mut evidence_ids = Vec::new();
    let mut values = Vec::new();
    for feature in [
        &input.etf_fee,
        &input.etf_scale,
        &input.etf_liquidity,
        &input.etf_premium,
        &input.etf_tracking_error,
    ] {
        match f64_state(feature) {
            Ok(v) => {
                values.push(v);
                evidence_ids.push(evidence_id(index_code, feature.metric));
            }
            Err(reason) => missing_items.push(missing(index_code, feature.metric, reason)),
        }
    }
    let status = if values.is_empty() {
        Status::Missing
    } else {
        Status::Available
    };
    ProductAnswer {
        status,
        as_of: input.as_of.clone(),
        etf_fee: f64_state(&input.etf_fee).ok(),
        etf_scale: f64_state(&input.etf_scale).ok(),
        etf_liquidity: f64_state(&input.etf_liquidity).ok(),
        etf_premium: f64_state(&input.etf_premium).ok(),
        etf_tracking_error: f64_state(&input.etf_tracking_error).ok(),
        evidence_ids,
        missing: missing_items,
        detail: "ETF 产品证据只展示，不参与估值/趋势状态，也不构成交易指令；流动性缺失不补 0。"
            .to_string(),
    }
}

fn build_context(input: &CompassInput, index_code: &str) -> ContextAnswer {
    let mut missing_items = Vec::new();
    let mut evidence_ids = Vec::new();
    for feature in [&input.margin, &input.breadth] {
        match f64_state(feature) {
            Ok(_) => evidence_ids.push(evidence_id(index_code, feature.metric)),
            Err(reason) => missing_items.push(missing(index_code, feature.metric, reason)),
        }
    }
    let status = if evidence_ids.is_empty() {
        Status::Missing
    } else {
        Status::Available
    };
    ContextAnswer {
        status,
        as_of: input.as_of.clone(),
        margin_balance: f64_state(&input.margin).ok(),
        advance_decline: f64_state(&input.breadth).ok(),
        evidence_ids,
        missing: missing_items,
        detail: "两融为市场级余额，涨跌家数为市场宽度；都不是单只 ETF/指数的资金证据。".to_string(),
    }
}

fn scenario_for(valuation: ValuationState, trend: TrendState) -> ScenarioId {
    match valuation {
        ValuationState::InsufficientEvidence => ScenarioId::EvidenceInsufficient,
        ValuationState::UndervaluedUnconfirmed => ScenarioId::UndervaluedUnconfirmed,
        ValuationState::UndervaluedConfirmed => ScenarioId::UndervaluedConfirmed,
        ValuationState::OvervaluedTighten => ScenarioId::OvervaluedTighten,
        ValuationState::FairHold => match trend {
            TrendState::Uptrend => ScenarioId::FairUptrend,
            TrendState::Downtrend => ScenarioId::FairDowntrend,
            TrendState::Mixed | TrendState::InsufficientEvidence => ScenarioId::FairMixed,
        },
    }
}

fn build_scenario(
    input: &CompassInput,
    index_code: &str,
    valuation: &ValuationAnswer,
    trend: &TrendAnswer,
    quality: &QualityAnswer,
    discipline: &DisciplineAnswer,
) -> ScenarioView {
    let id = scenario_for(valuation.state, trend.state);
    let rule = SCENARIO_RULES
        .iter()
        .find(|r| r.id == id)
        .expect("预注册情景必须存在");
    let mut missing_items = valuation.missing.clone();
    missing_items.extend(trend.missing.clone());
    let risk_budget = discipline
        .risk_budget
        .as_ref()
        .filter(|s| !s.trim().is_empty())
        .cloned();
    if risk_budget.is_none() {
        missing_items.push(missing(
            index_code,
            "discipline_risk_budget",
            R_DISCIPLINE_INCOMPLETE,
        ));
    }
    let mut evidence_ids = valuation.evidence_ids.clone();
    evidence_ids.extend(trend.evidence_ids.clone());
    ScenarioView {
        id,
        label: rule.label,
        entry_condition: rule.entry,
        exit_condition: rule.exit,
        counterfactual: rule.counterfactual,
        valuation_state: valuation.state,
        trend_state: trend.state,
        quality_state: quality.state,
        risk_budget,
        as_of: input.as_of.clone(),
        evidence_ids,
        missing: missing_items,
        detail: "情景只描述观测组合、触发/失效条件与用户风险预算；不含买卖指令、目标价或收益承诺。",
    }
}

fn transition_view(from: ValuationState, to: ValuationState) -> TransitionView {
    let (rule, allowed) = match (from, to) {
        _ if from == to => ("状态未变；继续按同一阈值判定", true),
        (ValuationState::InsufficientEvidence, _) | (_, ValuationState::InsufficientEvidence) => {
            ("证据缺失/恢复可随时切换；不保留旧状态", true)
        }
        (ValuationState::UndervaluedUnconfirmed, ValuationState::UndervaluedConfirmed)
        | (ValuationState::UndervaluedConfirmed, ValuationState::UndervaluedUnconfirmed) => {
            ("趋势确认（收盘>MA200 且周线 MACD 柱>0）翻转", true)
        }
        (
            ValuationState::UndervaluedUnconfirmed | ValuationState::UndervaluedConfirmed,
            ValuationState::FairHold,
        )
        | (
            ValuationState::FairHold,
            ValuationState::UndervaluedUnconfirmed | ValuationState::UndervaluedConfirmed,
        ) => ("PE 分位跨 30% 阈值", true),
        (ValuationState::FairHold, ValuationState::OvervaluedTighten)
        | (ValuationState::OvervaluedTighten, ValuationState::FairHold) => {
            ("PE 分位跨 70% 阈值", true)
        }
        _ => (
            "阈值跳变允许；按当前 PE 分位/趋势重算，不依赖历史状态",
            true,
        ),
    };
    TransitionView {
        from,
        to,
        allowed,
        rule,
    }
}

fn merge_missing(items: Vec<MissingEvidence>) -> Vec<MissingEvidence> {
    let mut seen = BTreeSet::new();
    items
        .into_iter()
        .filter(|m| seen.insert(m.evidence_id.clone()))
        .collect()
}

fn merge_ids(items: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    items
        .into_iter()
        .filter(|id| seen.insert(id.clone()))
        .collect()
}

/// 四问评估入口（无历史状态）。
pub fn assess(input: &CompassInput) -> Result<CompassAssessment, String> {
    assess_with_previous(input, None)
}

/// 带上一状态的四问评估：用于状态转移展示；判定仍只看当前观测。
pub fn assess_with_previous(
    input: &CompassInput,
    previous: Option<ValuationState>,
) -> Result<CompassAssessment, String> {
    let index = matrix_index(&input.index_code)?;
    let eval = parse_date(&input.as_of)?;
    let mut work = input.clone();
    work.sanitize(index);
    validate_dates(&work, eval)?;
    let representative_etf = index
        .selection
        .representative
        .as_ref()
        .map(|c| RepresentativeEtf {
            fund_code: c.fund_code.clone(),
            fund_name: c.fund_name.clone(),
            index_code: c.index_code.clone(),
            scale_yi: c.scale_yi,
            scale_as_of: c.scale_as_of.clone(),
            management_fee_pct: c.management_fee_pct,
            custody_fee_pct: c.custody_fee_pct,
            verified_at: c.verified_at.clone(),
            source_url: c.source_url.clone(),
        });

    let trend = build_trend(&work, &work.index_code);
    let valuation = build_valuation(&work, &trend, &work.index_code);
    let quality = build_quality(&work, &work.index_code);
    let discipline = build_discipline(&work.discipline, &work.index_code, &work.as_of);
    let product = build_product(&work, &work.index_code);
    let context = build_context(&work, &work.index_code);
    let scenario = build_scenario(
        &work,
        &work.index_code,
        &valuation,
        &trend,
        &quality,
        &discipline,
    );
    let transition = previous.map(|from| transition_view(from, valuation.state));
    let missing = merge_missing(
        [
            valuation.missing.clone(),
            quality.missing.clone(),
            trend.missing.clone(),
            discipline.missing.clone(),
            product.missing.clone(),
            context.missing.clone(),
        ]
        .concat(),
    );
    let evidence_ids = merge_ids(
        [
            valuation.evidence_ids.clone(),
            quality.evidence_ids.clone(),
            trend.evidence_ids.clone(),
            discipline.evidence_ids.clone(),
            product.evidence_ids.clone(),
            context.evidence_ids.clone(),
        ]
        .concat(),
    );
    Ok(CompassAssessment {
        rule_version: ANALYSIS_RULE_VERSION,
        index_code: work.index_code.clone(),
        as_of: work.as_of.clone(),
        state: valuation.state,
        representative_etf,
        valuation,
        quality,
        trend,
        discipline,
        product,
        context,
        scenario,
        transition,
        missing,
        evidence_ids,
        notes: NOTES.to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const AS_OF: &str = "2026-12-04";

    fn available<T>(metric: &'static str, value: T, as_of: &str) -> Feature<T> {
        Feature::available(metric, value, as_of, "fixture")
    }

    fn pct(pct: f64, sample: usize) -> Percentile {
        Percentile { pct, sample }
    }

    fn ma(close: f64, ma200: f64) -> Ma200Point {
        Ma200Point {
            close,
            ma200,
            samples: 250,
        }
    }

    fn macd(hist: f64) -> MacdPoint {
        MacdPoint {
            dif: hist,
            dea: 0.0,
            hist,
            bars_used: 60,
        }
    }

    fn full_discipline() -> DisciplinePlan {
        DisciplinePlan {
            horizon: Some("3 年".into()),
            risk_budget: Some("用户自定 5%".into()),
            planned_batches: Some(3),
            triggers: vec!["用户自定触发条件".into()],
            counterfactual: Some("用户自定反事实".into()),
            review_date: Some("2027-01-01".into()),
        }
    }

    fn previous_day(date: &str) -> String {
        (NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap()
            - chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string()
    }

    fn set_trend(input: &mut CompassInput, above: bool, weekly: f64, monthly: f64) {
        let as_of = input.as_of.clone();
        let macd_as_of = previous_day(&as_of);
        input.ma200 = available(
            "ma200",
            ma(4000.0, if above { 3800.0 } else { 4200.0 }),
            &as_of,
        );
        input.macd_weekly = available("macd_weekly", macd(weekly), &macd_as_of);
        input.macd_monthly = available("macd_monthly", macd(monthly), &macd_as_of);
    }

    fn full_input(index: &str, as_of: &str, pe_pct: f64, trend_up: bool) -> CompassInput {
        let mut input = CompassInput::empty(index, as_of);
        input.pe = available("index_pe", 12.0, as_of);
        // PB 矩阵全局 missing；故意传值验证会被清空。
        input.pb = available("index_pb", 1.5, as_of);
        input.dividend_yield = available("index_dividend_yield", 3.0, as_of);
        input.erp = available("index_erp", 2.0, as_of);
        input.pe_percentile = available("index_pe_percentile", pct(pe_pct, 600), as_of);
        input.price_percentile = available("price_percentile", pct(0.5, 600), as_of);
        set_trend(
            &mut input,
            trend_up,
            if trend_up { 1.0 } else { -1.0 },
            if trend_up { 1.0 } else { -1.0 },
        );
        input.volume_percentile = available("volume_percentile", pct(0.6, 260), as_of);
        input.etf_fee = available("etf_fee", 0.2, as_of);
        input.etf_scale = available("etf_scale", 1000.0, as_of);
        // 20 日流动性矩阵全局 missing；故意传值验证会被清空。
        input.etf_liquidity = available("etf_liquidity_20d", 5.0, as_of);
        input.etf_premium = available("etf_premium_discount", 0.1, as_of);
        input.etf_tracking_error = available("etf_tracking_error", 0.2, as_of);
        input.margin = available("margin_market_balance", 15000.0, as_of);
        input.breadth = available("market_advance_decline", 0.55, as_of);
        // 质量三件套矩阵全局 missing；故意传值验证不编分数。
        input.quality.roe = available("index_weighted_roe", 10.0, as_of);
        input.quality.earnings_growth = available("index_earnings_growth", 8.0, as_of);
        input.quality.payout_ratio = available("index_payout_ratio", 30.0, as_of);
        input.discipline = full_discipline();
        input
    }

    #[test]
    fn six_indices_use_only_matrix_allowed_features() {
        for code in ["000300", "000016", "000905", "399006", "000688", "H30269"] {
            let a = assess(&full_input(code, AS_OF, 0.20, true)).unwrap();
            assert_eq!(a.index_code, code);
            let expected_rep = match code {
                "000300" => "510300",
                "000016" => "510050",
                "000905" => "510500",
                "399006" => "159915",
                "000688" => "588000",
                "H30269" => "512890",
                _ => unreachable!(),
            };
            assert_eq!(
                a.representative_etf.as_ref().unwrap().fund_code,
                expected_rep
            );
            assert!(a.valuation.pb.is_none(), "{code} PB 必须 missing");
            assert!(a
                .valuation
                .missing
                .iter()
                .any(|m| m.metric == "index_pb" && m.reason == "NO_PB_SERIES"));
            assert!(a.product.etf_liquidity.is_none());
            assert!(a
                .product
                .missing
                .iter()
                .any(|m| m.metric == "etf_liquidity_20d" && m.reason == "NO_ETF_AMOUNT_HISTORY"));
            assert_eq!(a.quality.state, QualityState::EvidenceInsufficient);
            assert!(a.quality.available.is_empty());
            assert_eq!(a.quality.as_of, AS_OF);
            assert_eq!(a.product.etf_fee, Some(0.2));
            assert_eq!(a.product.etf_scale, Some(1000.0));
            assert_eq!(a.product.etf_premium, Some(0.1));
            assert_eq!(a.product.etf_tracking_error, Some(0.2));
            assert!(a.context.margin_balance.is_some());
            assert!(a.context.advance_decline.is_some());
            assert_eq!(a.discipline.status, Status::Available);
            if code == "399006" {
                assert_eq!(a.valuation.state, ValuationState::InsufficientEvidence);
                assert!(a
                    .valuation
                    .missing
                    .iter()
                    .any(|m| { m.metric == "index_pe_percentile" && m.reason == "NO_PE_SOURCE" }));
            } else {
                assert_eq!(a.valuation.state, ValuationState::UndervaluedConfirmed);
            }
            if code == "000688" {
                assert!(a.valuation.price_percentile.is_none());
                assert!(a.valuation.missing.iter().any(|m| {
                    m.metric == "price_percentile" && m.reason == "HISTORY_UNDER_10Y"
                }));
            }
        }
    }

    #[test]
    fn trend_feature_adapters_respect_completed_bar_rules() {
        use crate::core::compass::BarPeriod;

        let first = NaiveDate::from_ymd_opt(2025, 12, 5).unwrap();
        let mut points = Vec::new();
        for i in 0..40 {
            let date = first + chrono::Duration::weeks(i);
            points.push(IndexPoint {
                date: date.format("%Y-%m-%d").to_string(),
                close: 100.0 + i as f64,
                volume: 1.0,
                ..Default::default()
            });
        }
        // 当前周（2026-W37）未结束：不得进入 MACD。
        for (date, close) in [
            ("2026-09-07", 9_000.0),
            ("2026-09-08", 9_100.0),
            ("2026-09-09", 9_200.0),
        ] {
            points.push(IndexPoint {
                date: date.into(),
                close,
                volume: 1.0,
                ..Default::default()
            });
        }
        let macd = macd_feature(&points, BarPeriod::Weekly, "2026-09-10").unwrap();
        assert_eq!(macd.metric, "macd_weekly");
        assert_eq!(macd.value.expect("40 个完成周").bars_used, 40);

        let base = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        let thin: Vec<IndexPoint> = (0..199)
            .map(|i| {
                let date = base + chrono::Duration::days(i);
                IndexPoint {
                    date: date.format("%Y-%m-%d").to_string(),
                    close: 100.0,
                    volume: 1.0,
                    ..Default::default()
                }
            })
            .collect();
        let ma = ma200_feature(&thin, "2026-12-04").unwrap();
        assert_eq!(ma.status, Status::InsufficientSample);
        assert!(ma.value.is_none());
        assert_eq!(ma.missing_reason, Some(R_SAMPLE_INSUFFICIENT));
    }

    #[test]
    fn valuation_thresholds_and_confirmation_are_pre_registered() {
        for (p, expected) in [
            (0.30, ValuationState::UndervaluedConfirmed),
            (0.3000001, ValuationState::FairHold),
            (0.70, ValuationState::OvervaluedTighten),
            (0.6999999, ValuationState::FairHold),
        ] {
            let a = assess(&full_input("000300", AS_OF, p, true)).unwrap();
            assert_eq!(a.valuation.state, expected, "pct={p}");
        }

        let mut mixed = full_input("000300", AS_OF, 0.20, true);
        set_trend(&mut mixed, true, -1.0, -1.0);
        let a = assess(&mixed).unwrap();
        assert_eq!(a.valuation.state, ValuationState::UndervaluedUnconfirmed);
        assert_eq!(a.valuation.confirmation, Some(false));
        assert!(a.valuation.confirmation_detail.contains("未确认"));

        let mut short = full_input("000300", AS_OF, 0.20, true);
        short.pe_percentile = available("index_pe_percentile", pct(0.20, 499), AS_OF);
        let a = assess(&short).unwrap();
        assert_eq!(a.valuation.state, ValuationState::InsufficientEvidence);
        assert_eq!(a.valuation.status, Status::InsufficientSample);
        assert!(a
            .valuation
            .missing
            .iter()
            .any(|m| m.metric == "index_pe_percentile" && m.reason == R_SAMPLE_INSUFFICIENT));
    }

    #[test]
    fn undervalued_confirmation_uses_only_ma200_and_weekly_macd() {
        let mut weekly_positive_monthly_negative = full_input("000300", AS_OF, 0.25, true);
        set_trend(&mut weekly_positive_monthly_negative, true, 1.0, -1.0);
        let a = assess(&weekly_positive_monthly_negative).unwrap();
        assert_eq!(
            a.valuation.state,
            ValuationState::UndervaluedConfirmed,
            "周线转正且收盘>MA200 即确认，月线不参与"
        );
        assert_eq!(a.valuation.confirmation, Some(true));

        let mut weekly_missing = full_input("000300", AS_OF, 0.25, true);
        weekly_missing.macd_weekly =
            Feature::missing("macd_weekly", R_NOT_PROVIDED, "—");
        let a = assess(&weekly_missing).unwrap();
        assert_eq!(
            a.valuation.state,
            ValuationState::UndervaluedUnconfirmed,
            "周线缺失不得由月线正柱补确认"
        );
        assert_eq!(a.valuation.confirmation, Some(false));

        let mut weekly_zero = full_input("000300", AS_OF, 0.25, true);
        weekly_zero.macd_weekly = available(
            "macd_weekly",
            MacdPoint {
                dif: 0.0,
                dea: 0.0,
                hist: 0.0,
                bars_used: 60,
            },
            &previous_day(AS_OF),
        );
        let a = assess(&weekly_zero).unwrap();
        assert_eq!(
            a.valuation.state,
            ValuationState::UndervaluedUnconfirmed,
            "周柱为 0 不算确认"
        );
        assert_eq!(a.valuation.confirmation, Some(false));
    }

    #[test]
    fn eval_date_rejects_incomplete_weekly_bar() {
        let mut input = full_input("000300", AS_OF, 0.20, true);
        input.macd_weekly = available("macd_weekly", macd(1.0), AS_OF);
        let err = assess(&input).unwrap_err();
        assert!(err.contains(R_FEATURE_BAR_INCOMPLETE), "{err}");
    }

    #[test]
    fn eval_date_rejects_future_feature_rows() {
        let mut input = full_input("000300", AS_OF, 0.20, true);
        input.ma200.as_of = Some("2026-12-05".into());
        let err = assess(&input).unwrap_err();
        assert!(err.contains(R_FEATURE_AS_OF_FUTURE), "{err}");
    }

    #[test]
    fn empty_or_invalid_values_stay_missing_not_zero() {
        let a = assess(&CompassInput::empty("000300", AS_OF)).unwrap();
        assert_eq!(a.valuation.state, ValuationState::InsufficientEvidence);
        assert!(a.valuation.pe.is_none());
        assert!(a.valuation.pe_percentile.is_none());
        assert_eq!(a.trend.state, TrendState::InsufficientEvidence);
        assert!(a.trend.ma200.is_none());
        assert_eq!(a.quality.state, QualityState::EvidenceInsufficient);
        assert_eq!(a.discipline.status, Status::Missing);
        assert_eq!(a.scenario.id, ScenarioId::EvidenceInsufficient);
        assert!(a.missing.iter().any(|m| m.metric == "index_pb"));
        assert!(a.missing.iter().any(|m| m.reason == R_NOT_PROVIDED));

        let mut bad = full_input("000300", AS_OF, 0.20, true);
        bad.pe_percentile = available("index_pe_percentile", pct(1.5, 600), AS_OF);
        let a = assess(&bad).unwrap();
        assert_eq!(a.valuation.state, ValuationState::InsufficientEvidence);
        assert!(a.valuation.pe_percentile.is_none());
        assert!(a
            .valuation
            .missing
            .iter()
            .any(|m| m.metric == "index_pe_percentile" && m.reason == R_INVALID_VALUE));

        let mut thin = CompassInput::empty("000300", AS_OF);
        thin.pe_percentile = available("index_pe_percentile", pct(0.20, 600), AS_OF);
        thin.ma200 = available(
            "ma200",
            Ma200Point {
                close: 4000.0,
                ma200: 3800.0,
                samples: 199,
            },
            AS_OF,
        );
        let a = assess(&thin).unwrap();
        assert_eq!(a.trend.state, TrendState::InsufficientEvidence);
        assert!(a
            .trend
            .missing
            .iter()
            .any(|m| m.metric == "ma200" && m.reason == R_SAMPLE_INSUFFICIENT));

        let mut bad_volume = full_input("000300", AS_OF, 0.20, true);
        bad_volume.volume_percentile = available("volume_percentile", pct(1.2, 260), AS_OF);
        let a = assess(&bad_volume).unwrap();
        assert!(a.trend.volume_percentile.is_none());
        assert!(a
            .trend
            .missing
            .iter()
            .any(|m| m.metric == "volume_percentile" && m.reason == R_INVALID_VALUE));
    }

    #[test]
    fn continuous_state_changes_follow_pre_registered_thresholds() {
        let cases = [
            (0.25, ValuationState::UndervaluedConfirmed),
            (0.29, ValuationState::UndervaluedConfirmed),
            (0.31, ValuationState::FairHold),
            (0.69, ValuationState::FairHold),
            (0.71, ValuationState::OvervaluedTighten),
        ];
        let mut previous = None;
        for (i, (p, expected)) in cases.iter().enumerate() {
            let a = assess_with_previous(&full_input("000300", AS_OF, *p, true), previous).unwrap();
            assert_eq!(a.valuation.state, *expected, "pct={p}");
            if i == 0 {
                assert!(a.transition.is_none());
            } else {
                let transition = a.transition.as_ref().unwrap();
                assert!(transition.allowed);
                assert!(!transition.rule.is_empty());
                if *p == 0.71 {
                    assert!(transition.rule.contains("70%"));
                }
            }
            previous = Some(a.valuation.state);
        }

        let up = assess(&full_input("000300", AS_OF, 0.25, true)).unwrap();
        assert_eq!(up.valuation.state, ValuationState::UndervaluedConfirmed);
        let mut mixed = full_input("000300", AS_OF, 0.25, true);
        set_trend(&mut mixed, true, -1.0, -1.0);
        let a = assess_with_previous(&mixed, Some(up.valuation.state)).unwrap();
        assert_eq!(a.valuation.state, ValuationState::UndervaluedUnconfirmed);
        assert!(a.transition.unwrap().rule.contains("趋势"));
    }

    #[test]
    fn discipline_is_user_input_only_and_scenario_carries_it() {
        let mut input = full_input("000300", AS_OF, 0.20, true);
        input.discipline = DisciplinePlan::empty();
        let a = assess(&input).unwrap();
        assert_eq!(a.discipline.status, Status::Missing);
        assert_eq!(a.discipline.missing_fields.len(), 6);
        assert!(a.discipline.detail.contains("不代填"));
        assert!(a.scenario.risk_budget.is_none());
        assert!(a
            .scenario
            .missing
            .iter()
            .any(|m| m.metric == "discipline_risk_budget"));

        let a = assess(&full_input("000300", AS_OF, 0.20, true)).unwrap();
        assert_eq!(a.discipline.status, Status::Available);
        assert_eq!(a.discipline.planned_batches, Some(3));
        assert_eq!(a.scenario.risk_budget.as_deref(), Some("用户自定 5%"));
        assert_eq!(a.scenario.id, ScenarioId::UndervaluedConfirmed);
        assert!(a.scenario.entry_condition.contains("PE 分位"));
        assert!(a.scenario.exit_condition.contains("趋势"));
        assert!(a.scenario.counterfactual.contains("失效"));
    }
}
