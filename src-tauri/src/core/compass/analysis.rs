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
use serde::{Deserialize, Serialize};

use crate::core::data::IndexPoint;
use crate::core::valuation::{Status, PE_MIN_SAMPLES};

use super::{
    default_bar_calendar, readiness, BarPeriod,
    CompassReadiness, IndexReadiness, Pipeline, MIN_MACD_BARS,
};

pub mod real_data;
pub mod walk_forward;

pub const ANALYSIS_RULE_VERSION: &str = "shisui-compass-analysis/2";
/// 相对与绝对估值联合定档阈值（v2 预注册具名常量）。
pub const PE_DEEP_UNDERVALUED_PCT: f64 = 0.20;
pub const PE_UNDERVALUED_PCT: f64 = 0.30;
pub const PE_ABS_UNDERVALUED_PCT: f64 = 0.40;
pub const PE_OVERVALUED_PCT: f64 = 0.70;
pub const ERP_UNDERVALUED_MIN: f64 = 5.0;
pub const ERP_OVERVALUED_MAX: f64 = 1.5;
pub const DY_SPREAD_UNDERVALUED_MIN: f64 = 1.0;
pub const DY_SPREAD_OVERVALUED_MAX: f64 = -1.0;
/// Tier 2 巴菲特指数警戒线预留（120% / 130% / 150%）。
pub const BUFFETT_WARN_1: f64 = 120.0;
pub const BUFFETT_WARN_2: f64 = 130.0;
pub const BUFFETT_WARN_3: f64 = 150.0;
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
    pub pb_percentile: Feature<Percentile>,
    pub dividend_yield: Feature<f64>,
    pub erp: Feature<f64>,
    pub dy_spread: Feature<f64>,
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
    pub margin_pct_float: Feature<f64>,
    pub ah_premium: Feature<f64>,
    pub ah_premium_pct: Feature<f64>,
    pub valuation_scissors: Feature<f64>,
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
            pb_percentile: Feature::missing("index_pb_percentile", R_NOT_PROVIDED, "—"),
            dividend_yield: Feature::missing("index_dividend_yield", R_NOT_PROVIDED, "—"),
            erp: Feature::missing("index_erp", R_NOT_PROVIDED, "—"),
            dy_spread: Feature::missing("index_dy_spread", R_NOT_PROVIDED, "—"),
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
            margin_pct_float: Feature::missing("margin_pct_float", R_NOT_PROVIDED, "—"),
            ah_premium: Feature::missing("ah_premium", R_NOT_PROVIDED, "—"),
            ah_premium_pct: Feature::missing("ah_premium_pct", R_NOT_PROVIDED, "—"),
            valuation_scissors: Feature::missing("valuation_scissors", R_NOT_PROVIDED, "—"),
            breadth: Feature::missing("market_advance_decline", R_NOT_PROVIDED, "—"),
            quality: QualityFeatures::empty(),
            discipline: DisciplinePlan::empty(),
        }
    }

    /// 矩阵准入：矩阵不允许或状态非 available 的特征一律清值，保留原 reason。
    fn sanitize(&mut self, index: &IndexReadiness) {
        sanitize_feature(&mut self.pe, index);
        sanitize_feature(&mut self.pb, index);
        sanitize_feature(&mut self.pb_percentile, index);
        sanitize_feature(&mut self.dividend_yield, index);
        sanitize_feature(&mut self.erp, index);
        sanitize_feature(&mut self.dy_spread, index);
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
        sanitize_feature(&mut self.margin_pct_float, index);
        sanitize_feature(&mut self.ah_premium, index);
        sanitize_feature(&mut self.ah_premium_pct, index);
        sanitize_feature(&mut self.valuation_scissors, index);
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
    DeepUndervalued,
    Undervalued,
    Fair,
    Overvalued,
    InsufficientData,
}

impl ValuationState {
    pub fn label(self) -> &'static str {
        match self {
            ValuationState::DeepUndervalued => "深度低估",
            ValuationState::Undervalued => "低估",
            ValuationState::Fair => "合理",
            ValuationState::Overvalued => "高估",
            ValuationState::InsufficientData => "证据不足",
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
    InsufficientData,
}

#[derive(Clone, Debug, Serialize)]
pub struct ImpliedRoeProxy {
    pub value: f64,
    pub is_proxy: bool,
    pub note: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScenarioId {
    DeepUndervalued,
    Undervalued,
    Fair,
    Overvalued,
    OvervaluedHighVolume,
    InsufficientData,
}

pub struct ScenarioRule {
    pub id: ScenarioId,
    pub label: &'static str,
    pub entry: &'static str,
    pub exit: &'static str,
    pub counterfactual: &'static str,
}

/// 预注册情景表：只写客观观测条件与失效条件，彻底剥离右侧技术门控，不含买卖指令/目标价/收益承诺。
pub const SCENARIO_RULES: &[ScenarioRule] = &[
    ScenarioRule {
        id: ScenarioId::DeepUndervalued,
        label: "深度低估",
        entry: "PE 分位 ≤ 20% 且（ERP ≥ 5.0% 或股息率差 ≥ 1.0%）",
        exit: "PE 分位升破 20% 或绝对回报安全垫收窄 → 低估/合理",
        counterfactual: "若估值折价收窄或绝对回报回落，深度低估观测失效。",
    },
    ScenarioRule {
        id: ScenarioId::Undervalued,
        label: "低估",
        entry: "PE 分位 ≤ 30%（且绝对锚未恶化），或 PE 分位 ≤ 40% 且绝对回报安全垫充足",
        exit: "PE 分位升破对应区间 → 合理；或符合深度低估双条件 → 深度低估",
        counterfactual: "若 PE 分位继续抬升且绝对回报下降，低估值观测失效。",
    },
    ScenarioRule {
        id: ScenarioId::Fair,
        label: "合理",
        entry: "满足最小样本要求，处于中间估值区间且绝对回报未恶化（趋势仅作背景观察）",
        exit: "PE 分位/绝对回报跨入低估或高估阈值",
        counterfactual: "若相对分位或股债性价比越过预注册边界，合理情景失效。",
    },
    ScenarioRule {
        id: ScenarioId::Overvalued,
        label: "高估",
        entry: "PE 分位 ≥ 70%，或 ERP ≤ 1.5% / 股息率差 ≤ -1.0%",
        exit: "PE 分位回落至 70% 以下且绝对回报脱离恶化区间 → 合理",
        counterfactual: "若估值或无风险利率差修复脱离高估区间，高估情景失效。",
    },
    ScenarioRule {
        id: ScenarioId::OvervaluedHighVolume,
        label: "高估·高位放量波动",
        entry: "高估区间同时伴随量能分位 ≥ 80% 与短期动量转弱",
        exit: "估值回落至高估阈值之下或量能脱离极端高位",
        counterfactual: "若估值回落或量能均值回归，高位放量观测失效。",
    },
    ScenarioRule {
        id: ScenarioId::InsufficientData,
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
    pub pb_percentile: Option<Percentile>,
    pub dividend_yield: Option<f64>,
    pub erp: Option<f64>,
    pub dy_spread: Option<f64>,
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
    pub implied_roe_proxy: Option<ImpliedRoeProxy>,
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
    pub role_note: &'static str,
    pub stagnation_warning: Option<String>,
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BuffettIndexReserve {
    pub market_cap_to_gdp: Option<f64>,
    pub warn_thresholds: [f64; 3],
    pub gdp_published_at: Option<String>,
    pub status: Status,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SupplyDemandReserve {
    pub net_inflow_yi: Option<f64>,
    pub as_of: Option<String>,
    pub status: Status,
}

#[derive(Clone, Debug, Serialize)]
pub struct ContextAnswer {
    pub status: Status,
    pub as_of: String,
    pub margin_balance: Option<f64>,
    pub margin_pct_float: Option<f64>,
    pub margin_level: Option<&'static str>,
    pub ah_premium: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ah_premium_pct: Option<f64>,
    pub valuation_scissors: Option<f64>,
    pub advance_decline: Option<f64>,
    #[serde(default)]
    pub buffett_index: Option<BuffettIndexReserve>,
    #[serde(default)]
    pub supply_demand: Option<SupplyDemandReserve>,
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
    "阈值预注册（v2）：PE 相对分位 20%/30%/70% 联合 ERP（5.0%/1.5%）与股息率差（+1.0%/-1.0%）定档；彻底剥离右侧技术门控，趋势仅作背景观察。",
    "价格口径为未复权、不含分红；没有总收益/复权序列，不出策略净收益或 ETF 可交易收益。",
    "质量只展示可用证据；指数无同口径成份股财报时保持 insufficient_data，PB/PE 隐含 ROE 仅作代理参考，不参与评分。",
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

/// 周/月 MACD 只能来自已完成周期：只要 `date` 所属周期经交易日历判定尚未在 `eval` 完成
/// （即使 `date < eval`，如周三在周四评估、月中在次日评估），一律拒绝。
fn check_completed_macd(
    feature: &Feature<MacdPoint>,
    period: BarPeriod,
    eval: NaiveDate,
) -> Result<(), String> {
    if feature.usable() {
        let raw = feature.as_of.as_ref().expect("usable 必有 as_of");
        let date = parse_date(raw)?;
        if date > eval {
            return Err(format!(
                "{}：{} 的 as_of {} 晚于评估日 {}",
                R_FEATURE_AS_OF_FUTURE, feature.metric, raw, eval
            ));
        }
        let complete_from =
            super::bar_complete_from_date(date, period, Some(default_bar_calendar()));
        if complete_from > eval {
            return Err(format!(
                "{}：{} 的 as_of {} 所属周期在评估日 {} 尚未完成（最早可用 {}）",
                R_FEATURE_BAR_INCOMPLETE, feature.metric, raw, eval, complete_from
            ));
        }
    }
    Ok(())
}

fn validate_dates(input: &CompassInput, eval: NaiveDate) -> Result<(), String> {
    check_feature_as_of(&input.pe, eval)?;
    check_feature_as_of(&input.pb, eval)?;
    check_feature_as_of(&input.pb_percentile, eval)?;
    check_feature_as_of(&input.dividend_yield, eval)?;
    check_feature_as_of(&input.erp, eval)?;
    check_feature_as_of(&input.dy_spread, eval)?;
    check_feature_as_of(&input.pe_percentile, eval)?;
    check_feature_as_of(&input.price_percentile, eval)?;
    check_feature_as_of(&input.ma200, eval)?;
    check_feature_as_of(&input.macd_weekly, eval)?;
    check_feature_as_of(&input.macd_monthly, eval)?;
    check_completed_macd(&input.macd_weekly, BarPeriod::Weekly, eval)?;
    check_completed_macd(&input.macd_monthly, BarPeriod::Monthly, eval)?;
    check_feature_as_of(&input.volume_percentile, eval)?;
    check_feature_as_of(&input.etf_fee, eval)?;
    check_feature_as_of(&input.etf_scale, eval)?;
    check_feature_as_of(&input.etf_liquidity, eval)?;
    check_feature_as_of(&input.etf_premium, eval)?;
    check_feature_as_of(&input.etf_tracking_error, eval)?;
    check_feature_as_of(&input.margin, eval)?;
    check_feature_as_of(&input.margin_pct_float, eval)?;
    check_feature_as_of(&input.ah_premium, eval)?;
    check_feature_as_of(&input.ah_premium_pct, eval)?;
    check_feature_as_of(&input.valuation_scissors, eval)?;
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
    let last_day = by_date.keys().next_back().copied().expect("样本非空");
    let last_str = last_day.format("%Y-%m-%d").to_string();
    if (eval - last_day).num_days() > crate::core::valuation::STALE_AFTER_DAYS {
        return Ok(Feature {
            metric: "ma200",
            value: None,
            status: Status::Stale,
            as_of: Some(last_str),
            missing_reason: Some("DATA_STALE"),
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
        last_str,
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

fn eval_margin_level(pct_float: f64) -> &'static str {
    if pct_float < 2.0 {
        "低杠杆 (<2.0%)"
    } else if pct_float < 3.0 {
        "中性 (2.0%-3.0%)"
    } else if pct_float < 4.0 {
        "偏高 (3.0%-4.0%)"
    } else {
        "极高 (>=4.0%)"
    }
}

fn build_valuation(input: &CompassInput, index_code: &str) -> ValuationAnswer {
    let pe = f64_state(&input.pe);
    let pb = f64_state(&input.pb);
    let pb_pct = percentile_state(&input.pb_percentile, PE_MIN_SAMPLES);
    let dividend = f64_state(&input.dividend_yield);
    let erp = f64_state(&input.erp);
    let dy_spread = f64_state(&input.dy_spread);
    let pe_pct = percentile_state(&input.pe_percentile, PE_MIN_SAMPLES);
    let price_pct = percentile_state(&input.price_percentile, MIN_PRICE_PCT_SAMPLES);

    let mut missing_items = Vec::new();
    for (result, metric) in [
        (pe.err(), input.pe.metric),
        (pb.err(), input.pb.metric),
        (pb_pct.err(), input.pb_percentile.metric),
        (dividend.err(), input.dividend_yield.metric),
        (erp.err(), input.erp.metric),
        (dy_spread.err(), input.dy_spread.metric),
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
        (pb_pct.is_ok(), input.pb_percentile.metric),
        (dividend.is_ok(), input.dividend_yield.metric),
        (erp.is_ok(), input.erp.metric),
        (dy_spread.is_ok(), input.dy_spread.metric),
        (pe_pct.is_ok(), input.pe_percentile.metric),
        (price_pct.is_ok(), input.price_percentile.metric),
    ] {
        if result {
            evidence_ids.push(evidence_id(index_code, metric));
        }
    }

    let erp_val = erp.ok();
    let dy_spread_val = dy_spread.ok();
    let is_dividend = super::is_dividend_index(index_code);
    let abs_good = erp_val.is_some_and(|v| v >= ERP_UNDERVALUED_MIN)
        || dy_spread_val.is_some_and(|v| v >= DY_SPREAD_UNDERVALUED_MIN);
    // 仅红利高息指数允许低股息率差独立触发高估；普通宽基/成长指数只认低 ERP。
    let abs_bad = if is_dividend {
        erp_val.is_some_and(|v| v <= ERP_OVERVALUED_MAX)
            || dy_spread_val.is_some_and(|v| v <= DY_SPREAD_OVERVALUED_MAX)
    } else {
        erp_val.is_some_and(|v| v <= ERP_OVERVALUED_MAX)
    };
    let abs_missing = erp_val.is_none() && dy_spread_val.is_none();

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
                ValuationState::InsufficientData,
                status,
                None,
                "无可用 PE 分位，无法判定估值状态（右侧趋势仅作背景观察）。".to_string(),
                "PE 分位缺失、过期或样本不足；估值状态保持证据不足，不用点位分位代替。".to_string(),
            )
        }
        Ok(p) => {
            let state = if p.pct >= PE_OVERVALUED_PCT || abs_bad {
                ValuationState::Overvalued
            } else if p.pct <= PE_DEEP_UNDERVALUED_PCT && abs_good {
                ValuationState::DeepUndervalued
            } else if p.pct <= PE_UNDERVALUED_PCT || (p.pct <= PE_ABS_UNDERVALUED_PCT && abs_good) {
                ValuationState::Undervalued
            } else {
                ValuationState::Fair
            };
            let confirmation = match state {
                ValuationState::DeepUndervalued => Some(true),
                ValuationState::Undervalued => Some(abs_good),
                ValuationState::Fair
                | ValuationState::Overvalued
                | ValuationState::InsufficientData => None,
            };
            let confirmation_detail = match state {
                ValuationState::DeepUndervalued => {
                    "PE 分位 ≤20% 且绝对回报安全垫充足（ERP ≥5.0% 或股息率差 ≥1.0%），联合定档深度低估；已剥离右侧趋势门控。".to_string()
                }
                ValuationState::Undervalued => {
                    if p.pct <= PE_DEEP_UNDERVALUED_PCT && abs_missing {
                        "PE 分位 ≤20%，但绝对锚（ERP/股息率差）缺失，按保守规则封顶为低估。".to_string()
                    } else if p.pct <= PE_UNDERVALUED_PCT {
                        "PE 分位 ≤30% 且绝对锚未恶化，定档低估；右侧趋势仅作背景观察。".to_string()
                    } else {
                        "PE 分位 ≤40% 且绝对回报安全垫充足，联合定档低估。".to_string()
                    }
                }
                ValuationState::Fair => {
                    "处于合理估值区间且绝对回报未恶化；右侧趋势仅作背景观察。".to_string()
                }
                ValuationState::Overvalued => {
                    if abs_bad && p.pct < PE_OVERVALUED_PCT {
                        if is_dividend {
                            "ERP ≤1.5% 或股息率差 ≤-1.0%，绝对回报进入高估边界；不输出卖出指令。".to_string()
                        } else {
                            "ERP ≤1.5%，绝对回报进入高估边界；不输出卖出指令。".to_string()
                        }
                    } else {
                        "PE 分位 ≥70%；进入高估观测区间，不输出卖出指令。".to_string()
                    }
                }
                ValuationState::InsufficientData => "证据不足。".to_string(),
            };
            let detail = match state {
                ValuationState::DeepUndervalued => {
                    "PE 分位 ≤20% 且绝对回报安全垫充足（深度低估）。"
                }
                ValuationState::Undervalued => {
                    "处于低估联合观测区间（相对分位与绝对回报边界匹配）。"
                }
                ValuationState::Fair => "30% < PE 分位 < 70%（或 30%-40% 无绝对加成），处于合理区间。",
                ValuationState::Overvalued => "PE 分位 ≥70% 或绝对回报安全垫恶化，估值处于高估区间。",
                ValuationState::InsufficientData => "证据不足。",
            };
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
        pb_percentile: pb_pct.ok().cloned(),
        dividend_yield: dividend.ok(),
        erp: erp_val,
        dy_spread: dy_spread_val,
        pe_percentile: pe_pct.ok().cloned(),
        price_percentile: price_pct.ok().cloned(),
        confirmation,
        confirmation_detail,
        evidence_ids,
        missing: missing_items,
        detail,
    }
}

fn build_quality(input: &CompassInput, valuation: &ValuationAnswer, index_code: &str) -> QualityAnswer {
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
    let implied_roe_proxy = match (valuation.pb, valuation.pe) {
        (Some(pb), Some(pe)) if pb.is_finite() && pe.is_finite() && pb > 0.0 && pe > 0.0 => {
            Some(ImpliedRoeProxy {
                value: pb / pe,
                is_proxy: true,
                note: "隐含 ROE（PB/PE 推算，仅供参考，不参与质量评分）",
            })
        }
        _ => None,
    };
    let state = if available.is_empty() {
        QualityState::InsufficientData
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
        "质量证据不足：ROE/盈利增速/分红率均无可用同口径数据；不编分数（PB/PE 隐含 ROE 仅作代理参考）。"
    } else {
        "只展示可用质量证据，不合成评分；缺失项保持 missing。"
    };
    QualityAnswer {
        state,
        status,
        as_of: input.as_of.clone(),
        evidence_ids: available.iter().map(|q| q.evidence_id.clone()).collect(),
        available,
        implied_roe_proxy,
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

    let above = ma.ok().and_then(|m| {
        if (m.close - m.ma200).abs() <= 1e-12 {
            None
        } else {
            Some(m.close > m.ma200)
        }
    });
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
    let ma200_position = ma.ok().map(|m| {
        if (m.close - m.ma200).abs() <= 1e-12 {
            "at"
        } else if m.close > m.ma200 {
            "above"
        } else {
            "below"
        }
    });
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
        role_note: "仅作背景观察，不参与估值定档",
        stagnation_warning: None,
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
    for feature in [
        &input.margin,
        &input.margin_pct_float,
        &input.ah_premium,
        &input.ah_premium_pct,
        &input.valuation_scissors,
        &input.breadth,
    ] {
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
    let margin_pct_float = f64_state(&input.margin_pct_float).ok();
    let margin_level = margin_pct_float.map(eval_margin_level);
    ContextAnswer {
        status,
        as_of: input.as_of.clone(),
        margin_balance: f64_state(&input.margin).ok(),
        margin_pct_float,
        margin_level,
        ah_premium: f64_state(&input.ah_premium).ok(),
        ah_premium_pct: f64_state(&input.ah_premium_pct).ok(),
        valuation_scissors: f64_state(&input.valuation_scissors).ok(),
        advance_decline: f64_state(&input.breadth).ok(),
        buffett_index: None,
        supply_demand: None,
        evidence_ids,
        missing: missing_items,
        detail: "两融余额与流通市值占比、AH溢价、估值剪刀差与涨跌家数为市场级结构观测；均不构成单只 ETF 买卖信号，Tier 2 巴菲特指数/供需口径暂作结构预留。".to_string(),
    }
}

fn scenario_for(valuation: ValuationState, trend: &TrendAnswer) -> ScenarioId {
    match valuation {
        ValuationState::InsufficientData => ScenarioId::InsufficientData,
        ValuationState::DeepUndervalued => ScenarioId::DeepUndervalued,
        ValuationState::Undervalued => ScenarioId::Undervalued,
        ValuationState::Fair => ScenarioId::Fair,
        ValuationState::Overvalued => {
            if trend.stagnation_warning.is_some() {
                ScenarioId::OvervaluedHighVolume
            } else {
                ScenarioId::Overvalued
            }
        }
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
    let id = scenario_for(valuation.state, trend);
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
        (ValuationState::InsufficientData, _) | (_, ValuationState::InsufficientData) => {
            ("证据缺失/恢复可随时切换；不保留旧状态", true)
        }
        (ValuationState::DeepUndervalued, ValuationState::Undervalued)
        | (ValuationState::Undervalued, ValuationState::DeepUndervalued) => {
            ("PE 分位跨 20% 边界或绝对回报安全垫变化", true)
        }
        (ValuationState::Undervalued, ValuationState::Fair)
        | (ValuationState::Fair, ValuationState::Undervalued) => {
            ("PE 分位跨 30%/40% 边界或绝对回报安全垫变化", true)
        }
        (ValuationState::Fair, ValuationState::Overvalued)
        | (ValuationState::Overvalued, ValuationState::Fair) => {
            ("PE 分位跨 70% 边界或绝对回报安全垫落入高估阈值", true)
        }
        _ => (
            "阈值跳变允许；按当前 PE 分位与绝对回报联合边界重算，不依赖右侧趋势与历史状态",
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

    let mut trend = build_trend(&work, &work.index_code);
    let valuation = build_valuation(&work, &work.index_code);
    let momentum_weakening = trend.ma200_position == Some("below")
        || trend.macd_weekly.as_ref().is_some_and(|m| m.hist <= 0.0)
        || trend.macd_monthly.as_ref().is_some_and(|m| m.hist <= 0.0)
        || matches!(trend.state, TrendState::Downtrend | TrendState::Mixed);
    if valuation.state == ValuationState::Overvalued
        && trend
            .volume_percentile
            .as_ref()
            .is_some_and(|p| p.pct >= VOLUME_HIGH_BAND)
        && momentum_weakening
    {
        trend.stagnation_warning = Some(
            "高估区间叠加量能分位 ≥80% 且动量转弱（高位放量波动风险观测，仅作背景提示）。"
                .to_string(),
        );
    }
    let quality = build_quality(&work, &valuation, &work.index_code);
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
    use chrono::Datelike;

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

    fn completed_period_day(date: &str, period: BarPeriod) -> String {
        let d = NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap();
        let prev = match period {
            BarPeriod::Weekly => d - chrono::Duration::days(d.weekday().num_days_from_monday() as i64 + 1),
            BarPeriod::Monthly => NaiveDate::from_ymd_opt(d.year(), d.month(), 1).unwrap() - chrono::Duration::days(1),
        };
        prev.format("%Y-%m-%d").to_string()
    }

    fn set_trend(input: &mut CompassInput, above: bool, weekly: f64, monthly: f64) {
        let as_of = input.as_of.clone();
        let wk_as_of = completed_period_day(&as_of, BarPeriod::Weekly);
        let mo_as_of = completed_period_day(&as_of, BarPeriod::Monthly);
        input.ma200 = available(
            "ma200",
            ma(4000.0, if above { 3800.0 } else { 4200.0 }),
            &as_of,
        );
        input.macd_weekly = available("macd_weekly", macd(weekly), &wk_as_of);
        input.macd_monthly = available("macd_monthly", macd(monthly), &mo_as_of);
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
                "H30269" => "563020",
                _ => unreachable!(),
            };
            assert_eq!(
                a.representative_etf.as_ref().unwrap().fund_code,
                expected_rep
            );
            assert_eq!(a.valuation.pb, Some(1.5), "{code} PB 已打通");
            assert_eq!(a.product.etf_liquidity, Some(5.0), "{code} 20日成交额已打通");
            assert_eq!(a.quality.state, QualityState::InsufficientData);
            assert!(a.quality.available.is_empty());
            let proxy = a
                .quality
                .implied_roe_proxy
                .as_ref()
                .expect("PB 与 PE 可用时应激活隐含 ROE 代理");
            assert!((proxy.value - (1.5 / 12.0)).abs() < 1e-12);
            assert_eq!(a.quality.as_of, AS_OF);
            assert_eq!(a.product.etf_fee, Some(0.2));
            assert_eq!(a.product.etf_scale, Some(1000.0));
            assert_eq!(a.product.etf_premium, Some(0.1));
            assert_eq!(a.product.etf_tracking_error, Some(0.2));
            assert!(a.context.margin_balance.is_some());
            assert!(a.context.advance_decline.is_some());
            assert_eq!(a.discipline.status, Status::Available);
            assert_eq!(a.valuation.state, ValuationState::Undervalued, "{code} 包括 399006");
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
    fn valuation_thresholds_and_trend_orthogonality_follow_v2_matrix() {
        // 1. 仅 PE 分位 + 默认中性绝对锚（erp = 2.0, dy_spread = missing）
        for (p, expected) in [
            (0.20, ValuationState::Undervalued),
            (0.30, ValuationState::Undervalued),
            (0.3000001, ValuationState::Fair),
            (0.6999999, ValuationState::Fair),
            (0.70, ValuationState::Overvalued),
        ] {
            let a = assess(&full_input("000300", AS_OF, p, true)).unwrap();
            assert_eq!(a.valuation.state, expected, "pct={p}");
        }

        // 2. 深度低估需要 PE<=20% 且（ERP>=5.0% 或 股息率差>=1.0%）
        let mut deep_erp = full_input("000300", AS_OF, 0.20, false);
        deep_erp.erp = available("index_erp", 5.0, AS_OF);
        let a_deep = assess(&deep_erp).unwrap();
        assert_eq!(a_deep.valuation.state, ValuationState::DeepUndervalued);
        assert_eq!(a_deep.scenario.id, ScenarioId::DeepUndervalued);

        let mut deep_dy = full_input("000300", AS_OF, 0.18, false);
        deep_dy.erp = Feature::missing("index_erp", R_NOT_PROVIDED, "—");
        deep_dy.dy_spread = available("index_dy_spread", 1.0, AS_OF);
        let a_deep_dy = assess(&deep_dy).unwrap();
        assert_eq!(a_deep_dy.valuation.state, ValuationState::DeepUndervalued);

        // 3. PE<=20% 但绝对锚全缺失 -> 封顶为 Undervalued，不得升为 DeepUndervalued
        let mut abs_missing = full_input("000300", AS_OF, 0.15, true);
        abs_missing.erp = Feature::missing("index_erp", R_NOT_PROVIDED, "—");
        abs_missing.dy_spread = Feature::missing("index_dy_spread", R_NOT_PROVIDED, "—");
        let a_capped = assess(&abs_missing).unwrap();
        assert_eq!(a_capped.valuation.state, ValuationState::Undervalued);
        assert!(a_capped.valuation.confirmation_detail.contains("封顶"));

        // 4. PE<=40% + 绝对回报安全垫充足 -> Undervalued；否则 Fair
        let mut mild_with_abs = full_input("000300", AS_OF, 0.40, false);
        mild_with_abs.erp = available("index_erp", 5.2, AS_OF);
        assert_eq!(assess(&mild_with_abs).unwrap().valuation.state, ValuationState::Undervalued);
        let mild_neutral = full_input("000300", AS_OF, 0.40, true);
        assert_eq!(assess(&mild_neutral).unwrap().valuation.state, ValuationState::Fair);

        // 5. 绝对锚恶化（ERP<=1.5% 或红利指数 dy_spread<=-1.0%）覆盖偏低相对分位 -> Overvalued
        let mut erp_bad = full_input("000300", AS_OF, 0.25, true);
        erp_bad.erp = available("index_erp", 1.5, AS_OF);
        assert_eq!(assess(&erp_bad).unwrap().valuation.state, ValuationState::Overvalued);
        let mut dy_bad_div = full_input("H30269", AS_OF, 0.25, true);
        dy_bad_div.dy_spread = available("index_dy_spread", -1.0, AS_OF);
        assert_eq!(assess(&dy_bad_div).unwrap().valuation.state, ValuationState::Overvalued);
        let mut dy_bad_broad = full_input("000300", AS_OF, 0.25, true);
        dy_bad_broad.dy_spread = available("index_dy_spread", -1.0, AS_OF);
        assert_eq!(assess(&dy_bad_broad).unwrap().valuation.state, ValuationState::Undervalued);

        // 6. 右侧趋势彻底正交：翻转 MA200/MACD 不影响估值定档
        let mut down_trend = full_input("000300", AS_OF, 0.20, false);
        down_trend.erp = available("index_erp", 5.5, AS_OF);
        let a_down = assess(&down_trend).unwrap();
        assert_eq!(a_down.trend.state, TrendState::Downtrend);
        assert_eq!(a_down.trend.role_note, "仅作背景观察，不参与估值定档");
        assert_eq!(a_down.valuation.state, ValuationState::DeepUndervalued);

        // 7. 样本不足 < 500 -> InsufficientData
        let mut short = full_input("000300", AS_OF, 0.20, true);
        short.pe_percentile = available("index_pe_percentile", pct(0.20, 499), AS_OF);
        let a_short = assess(&short).unwrap();
        assert_eq!(a_short.valuation.state, ValuationState::InsufficientData);
        assert_eq!(a_short.valuation.status, Status::InsufficientSample);
        assert!(a_short
            .valuation
            .missing
            .iter()
            .any(|m| m.metric == "index_pe_percentile" && m.reason == R_SAMPLE_INSUFFICIENT));
    }

    #[test]
    fn overvalued_high_volume_weakening_triggers_stagnation_warning_and_implied_roe_proxy() {
        let mut ov_warn = full_input("000300", AS_OF, 0.78, false);
        ov_warn.volume_percentile = available("volume_percentile", pct(0.85, 260), AS_OF);
        let a_warn = assess(&ov_warn).unwrap();
        assert_eq!(a_warn.valuation.state, ValuationState::Overvalued);
        assert!(a_warn.trend.stagnation_warning.is_some());
        assert_eq!(a_warn.scenario.id, ScenarioId::OvervaluedHighVolume);

        // 量能未达 80% 时不触发
        let mut ov_calm = full_input("000300", AS_OF, 0.78, false);
        ov_calm.volume_percentile = available("volume_percentile", pct(0.79, 260), AS_OF);
        let a_calm = assess(&ov_calm).unwrap();
        assert!(a_calm.trend.stagnation_warning.is_none());
        assert_eq!(a_calm.scenario.id, ScenarioId::Overvalued);

        // PB/PE 隐含 ROE 代理计算
        let mut val_with_pb = a_calm.valuation.clone();
        val_with_pb.pb = Some(1.5);
        val_with_pb.pe = Some(10.0);
        let q = build_quality(&CompassInput::empty("000300", AS_OF), &val_with_pb, "000300");
        assert_eq!(q.state, QualityState::InsufficientData);
        let proxy = q.implied_roe_proxy.expect("正 pb/pe 应产出隐含 ROE 代理");
        assert!((proxy.value - 0.15).abs() < 1e-12);
        assert!(proxy.is_proxy);
        assert!(proxy.note.contains("不参与质量评分"));
    }

    #[test]
    fn eval_date_rejects_incomplete_weekly_bar_and_allows_friday_close() {
        // 2026-12-03 为周四：当周未完成，macd_weekly as_of == eval 必须拦截
        let thursday = "2026-12-03";
        let mut incomplete = full_input("000300", thursday, 0.20, true);
        incomplete.macd_weekly = available("macd_weekly", macd(1.0), thursday);
        let err = assess(&incomplete).unwrap_err();
        assert!(err.contains(R_FEATURE_BAR_INCOMPLETE), "{err}");

        // 2026-12-04 为周五收盘：日历确认为该周最后交易日，允许当周完成 MACD
        let mut friday_close = full_input("000300", AS_OF, 0.20, true);
        friday_close.macd_weekly = available("macd_weekly", macd(1.0), AS_OF);
        assert!(assess(&friday_close).is_ok());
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
        assert_eq!(a.valuation.state, ValuationState::InsufficientData);
        assert!(a.valuation.pe.is_none());
        assert!(a.valuation.pe_percentile.is_none());
        assert_eq!(a.trend.state, TrendState::InsufficientEvidence);
        assert!(a.trend.ma200.is_none());
        assert_eq!(a.quality.state, QualityState::InsufficientData);
        assert_eq!(a.discipline.status, Status::Missing);
        assert_eq!(a.scenario.id, ScenarioId::InsufficientData);
        assert!(a.quality.implied_roe_proxy.is_none());
        assert!(a.valuation.pb.is_none());
        assert!(a.missing.iter().any(|m| m.metric == "index_pb"));
        assert!(a.missing.iter().any(|m| m.reason == R_NOT_PROVIDED));

        let mut bad = full_input("000300", AS_OF, 0.20, true);
        bad.pe_percentile = available("index_pe_percentile", pct(1.5, 600), AS_OF);
        let a = assess(&bad).unwrap();
        assert_eq!(a.valuation.state, ValuationState::InsufficientData);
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
        let mut deep = full_input("000300", AS_OF, 0.18, true);
        deep.erp = available("index_erp", 5.5, AS_OF);
        let a_deep = assess_with_previous(&deep, None).unwrap();
        assert_eq!(a_deep.valuation.state, ValuationState::DeepUndervalued);
        assert!(a_deep.transition.is_none());

        let cases = [
            (0.25, ValuationState::Undervalued),
            (0.29, ValuationState::Undervalued),
            (0.31, ValuationState::Fair),
            (0.69, ValuationState::Fair),
            (0.71, ValuationState::Overvalued),
        ];
        let mut previous = Some(a_deep.valuation.state);
        for (p, expected) in cases {
            let a = assess_with_previous(&full_input("000300", AS_OF, p, true), previous).unwrap();
            assert_eq!(a.valuation.state, expected, "pct={p}");
            let transition = a.transition.as_ref().unwrap();
            assert!(transition.allowed);
            assert!(!transition.rule.is_empty());
            if (p - 0.71).abs() < 1e-12 {
                assert!(transition.rule.contains("70%"));
            }
            previous = Some(a.valuation.state);
        }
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
        assert_eq!(a.scenario.id, ScenarioId::Undervalued);
        assert!(a.scenario.entry_condition.contains("PE 分位"));
        assert!(a.scenario.exit_condition.contains("合理"));
        assert!(a.scenario.counterfactual.contains("失效"));
    }

    #[test]
    fn ma200_exact_equality_maps_to_at_and_does_not_block_undervalued() {
        let mut input = full_input("000300", AS_OF, 0.20, true);
        input.ma200 = available(
            "ma200",
            Ma200Point {
                close: 3800.0,
                ma200: 3800.0,
                samples: MIN_MA200_SAMPLES,
            },
            AS_OF,
        );
        let a = assess(&input).unwrap();
        assert_eq!(a.trend.ma200_position, Some("at"));
        assert_eq!(a.trend.state, TrendState::Uptrend);
        assert_eq!(a.valuation.state, ValuationState::Undervalued);
    }

    #[test]
    fn broad_growth_low_dy_spread_does_not_trigger_overvalued_while_dividend_index_does() {
        assert!(crate::core::compass::is_dividend_index("H30269"));
        assert!(crate::core::compass::is_dividend_index("000922"));
        assert!(!crate::core::compass::is_dividend_index("000905"));
        assert!(!crate::core::compass::is_dividend_index("000688"));

        for code in ["000905", "000688"] {
            let mut input = full_input(code, AS_OF, 0.15, false);
            input.erp = available("index_erp", 5.5, AS_OF);
            input.dy_spread = available("index_dy_spread", -1.2, AS_OF);
            let a = assess(&input).unwrap();
            assert_eq!(
                a.valuation.state,
                ValuationState::DeepUndervalued,
                "{code} 在低估值高 ERP 下不得被低股息率差误判高估"
            );
        }

        let mut div_input = full_input("H30269", AS_OF, 0.15, true);
        div_input.erp = available("index_erp", 5.5, AS_OF);
        div_input.dy_spread = available("index_dy_spread", -1.2, AS_OF);
        let a_div = assess(&div_input).unwrap();
        assert_eq!(a_div.valuation.state, ValuationState::Overvalued);
    }

    #[test]
    fn check_completed_macd_rejects_mid_week_and_mid_month_even_when_earlier_than_eval() {
        let mut wk_input = full_input("000300", "2026-12-03", 0.5, true);
        wk_input.macd_weekly = available("macd_weekly", macd(1.0), "2026-12-02");
        let err_wk = assess(&wk_input).expect_err("周三未完成周线在周四评估必须拒绝");
        assert!(err_wk.contains(R_FEATURE_BAR_INCOMPLETE), "{err_wk}");

        let mut mo_input = full_input("000300", "2026-12-15", 0.5, true);
        mo_input.macd_monthly = available("macd_monthly", macd(1.0), "2026-12-14");
        let err_mo = assess(&mo_input).expect_err("月中未完成月线在次日评估必须拒绝");
        assert!(err_mo.contains(R_FEATURE_BAR_INCOMPLETE), "{err_mo}");
    }
}
