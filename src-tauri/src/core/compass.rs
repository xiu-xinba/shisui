//! 1.4.0a「ETF 罗盘」数据就绪矩阵与准入口径（只读；不产出阶段结论）。
//!
//! 目标：在写阈值/状态机/回测之前，先把六个指数（沪深300、上证50、中证500、
//! 创业板、科创50、红利低波）的**数据能否取得、口径是否同源、缺什么**说清楚。
//! 本模块只做三件事：
//! 1. 逐指数输出指标就绪矩阵（来源/数据集/字段/频率/as_of/许可/可用性/缺失原因/回退/样本）；
//! 2. 用「规模/流动性优先」的确定性规则选代表 ETF，并列出已核验备选；
//! 3. 提供防未来函数的周/月线聚合、MACD、价格收益与总收益/复权口径守卫。
//!
//! 关键边界（与任务书一致）：
//! - **指数收益不是 ETF 可交易收益**：指数只作归因；ETF 端费用、跟踪偏离、
//!   折溢价、交易税费不得混入指数收益。
//! - **缺失不填 0**：`Status::Missing` / `Stale` / `InsufficientSample` 沿用
//!   `valuation::Status`；矩阵只声明数据可得性，运行时 as_of 过期仍按既有
//!   stale 阈值判 stale。`availability` 与 `pipeline` 分开：前者是「公开源能否
//!   取得同口径数据」，后者是「当前生产路径是否已接入」。
//! - **不凭空指定 ETF**：候选必须经基金档案页「跟踪标的/费率」核验，证据在
//!   `compass/etf_evidence.json`（2026-12-03 复核，规模截至 2026-09-30）。
//!   `H30269`（中证红利低波动）只有 CSIndex 提供；新浪/腾讯对 `shH30269`
//!   分别返回 `null` / `param error`，因此不能把 6 位数字符号规则套上去。
//!   `399006` 的 CSIndex `index-perf` 返回空数组、`indicator.xls` 为 404，
//!   所以创业板 PE/PB/股息相关分位保持 missing。
//! - **许可未核对**：所有来源 `license_url` 均未提供（与 source_registry 一致），
//!   矩阵如实标 `unverified`；发布/再分发前必须逐源确认。
//!
//! 本模块不读写网络、不读写 APPDATA；测试只用内联 fixture 与证据 JSON。

pub mod analysis;

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::core::data::IndexPoint;
use crate::core::trading_calendar::TradingCalendar;
use crate::core::valuation::Status;

pub const COMPASS_RULE_VERSION: &str = "shisui-compass-readiness/1";
pub const EVIDENCE_SCHEMA: &str = "shisui-compass-evidence/1";
pub const EVIDENCE_SCALE_AS_OF: &str = "2026-09-30";

/// PE 分位窗口升级为近 10 自然年（优先长周期，≥500 有效样本）。
pub const PE_PERCENTILE_WINDOW_YEARS: u32 = 10;
/// 价格分位沿用现有 2500 个交易日（约 10 年）窗口。
pub const PRICE_PERCENTILE_BARS: usize = 2500;
/// 周/月 MACD 至少 35 个已完成 bar（12/26/9 的稳定起步样本）。
pub const MIN_MACD_BARS: usize = 35;

// ---- 稳定原因码（前端/日报/测试只认代码，不认文案） ----
pub const R_NO_VERIFIED_ETF: &str = "NO_VERIFIED_ETF";
pub const R_ETF_SCALE_AND_TURNOVER_MISSING: &str = "ETF_SCALE_AND_TURNOVER_MISSING";
pub const R_NO_TOTAL_RETURN_SERIES: &str = "NO_TOTAL_RETURN_SERIES";
pub const R_NO_ADJUSTED_PRICE_SERIES: &str = "NO_ADJUSTED_PRICE_SERIES";
pub const R_NO_ETF_ADJUSTED_SERIES: &str = "NO_ETF_ADJUSTED_SERIES";
pub const R_NO_ETF_TOTAL_RETURN_SERIES: &str = "NO_ETF_TOTAL_RETURN_SERIES";
pub const R_NO_FEE_TAX_EXECUTION_MODEL: &str = "NO_FEE_TAX_EXECUTION_MODEL";
pub const R_NO_PE_SOURCE: &str = "NO_PE_SOURCE";
pub const R_NO_PB_SERIES: &str = "NO_PB_SERIES";
pub const R_NO_DIVIDEND_SOURCE: &str = "NO_DIVIDEND_SOURCE";
pub const R_NO_ETF_AMOUNT_HISTORY: &str = "NO_ETF_AMOUNT_HISTORY";
pub const R_NO_ETF_SHARE_SERIES: &str = "NO_ETF_SHARE_SERIES";
pub const R_NO_ETF_FLOW_SERIES: &str = "NO_ETF_FLOW_SERIES";
pub const R_NO_ETF_MARGIN_SERIES: &str = "NO_ETF_MARGIN_SERIES";
pub const R_NO_CONSTITUENT_BREADTH: &str = "NO_CONSTITUENT_BREADTH";
pub const R_NO_FUNDAMENTAL_WEIGHTS: &str = "NO_FUNDAMENTAL_WEIGHTS";
pub const R_NO_FUNDAMENTAL_SERIES: &str = "NO_FUNDAMENTAL_SERIES";
pub const R_NO_DIVIDEND_PAYOUT_SERIES: &str = "NO_DIVIDEND_PAYOUT_SERIES";
pub const R_HISTORY_UNDER_10Y: &str = "HISTORY_UNDER_10Y";
pub const R_INSUFFICIENT_COMPLETED_BARS: &str = "INSUFFICIENT_COMPLETED_BARS";
pub const R_INSUFFICIENT_PRICE_POINTS: &str = "INSUFFICIENT_PRICE_POINTS";
pub const R_INDEX_PRICE_NO_ADJUSTMENT: &str = "INDEX_PRICE_NO_ADJUSTMENT";

// ---- 许可说明：全部 license_url 未核对，禁止把这里的文字当许可结论 ----
const LICENSE_CSINDEX: &str = "中证指数网站公开数据；许可/再分发条款未核对（license_url 未提供）";
const LICENSE_SINA_TENCENT: &str =
    "新浪/腾讯公开行情接口；许可/再分发条款未核对（license_url 未提供）";
const LICENSE_MARKET: &str =
    "CSIndex/新浪/腾讯公开接口；许可/再分发条款均未核对（license_url 未提供）";
const LICENSE_EASTMONEY: &str =
    "东方财富基金档案公开页（转载基金公开文件）；再分发许可未核对，仅作本地研究证据";
const LICENSE_DANJUAN: &str =
    "蛋卷基金公开估值接口；许可/再分发条款未核对（license_url 未提供）";
const LICENSE_NOT_APPLICABLE: &str = "无数据源，许可不适用";

/// 数据/生产路径状态。与 `Status` 分开：`Status` 是数据可用性，`Pipeline` 是接入状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Pipeline {
    /// 当前生产快照/命令已产出该指标。
    Wired,
    /// 公开源可取，但当前生产路径未接入（1.4.0b 接入前仍需测试）。
    SourceReady,
    /// 无可用公开源。
    Missing,
    /// 指标本身不适用（如价格指数无复权）。
    NotApplicable,
}

/// 数据归属，防止指数收益与 ETF 可交易收益混写。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TradableBasis {
    /// 指数归因（价格指数/估值/技术），不是可交易净收益。
    IndexAttribution,
    /// ETF 价格（未复权/复权口径必须另注）。
    EtfPrice,
    /// ETF 产品指标（费率/规模/折溢价/跟踪）。
    EtfProduct,
    /// 市场级情绪/资金背景。
    MarketContext,
    /// 缺失或不适用。
    Unavailable,
}

/// `as_of` 的含义：运行时数据日期 / 固定证据日期 / 不适用。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AsOfBasis {
    Runtime,
    FixedEvidence,
    NotApplicable,
}

/// 单行就绪矩阵。字段按任务书最低要求保留；`detail` 只解释口径，不写结论。
#[derive(Clone, Debug, Serialize)]
pub struct MetricRow {
    pub metric: &'static str,
    pub group: &'static str,
    pub source: &'static str,
    pub dataset: &'static str,
    pub field: &'static str,
    pub cadence: &'static str,
    pub as_of: Option<String>,
    pub as_of_basis: AsOfBasis,
    pub license: &'static str,
    pub license_status: &'static str,
    pub availability: Status,
    pub pipeline: Pipeline,
    pub missing_reason: Option<&'static str>,
    pub fallback: &'static str,
    pub sample_window: &'static str,
    pub tradable_basis: TradableBasis,
    pub detail: String,
}

struct RowDraft {
    row: MetricRow,
}

impl RowDraft {
    fn new(
        metric: &'static str,
        group: &'static str,
        source: &'static str,
        dataset: &'static str,
        field: &'static str,
        cadence: &'static str,
    ) -> Self {
        Self {
            row: MetricRow {
                metric,
                group,
                source,
                dataset,
                field,
                cadence,
                as_of: None,
                as_of_basis: AsOfBasis::NotApplicable,
                license: LICENSE_MARKET,
                license_status: "unverified",
                availability: Status::Missing,
                pipeline: Pipeline::Missing,
                missing_reason: Some("UNSET"),
                fallback: "none",
                sample_window: "—",
                tradable_basis: TradableBasis::Unavailable,
                detail: String::new(),
            },
        }
    }

    fn license(mut self, license: &'static str) -> Self {
        self.row.license = license;
        self
    }

    fn runtime_as_of(mut self) -> Self {
        self.row.as_of_basis = AsOfBasis::Runtime;
        self
    }

    fn fixed_as_of(mut self, date: &str) -> Self {
        self.row.as_of = Some(date.to_string());
        self.row.as_of_basis = AsOfBasis::FixedEvidence;
        self
    }

    fn available(mut self, pipeline: Pipeline) -> Self {
        self.row.availability = Status::Available;
        self.row.pipeline = pipeline;
        self.row.missing_reason = None;
        self
    }

    fn insufficient(mut self, reason: &'static str, pipeline: Pipeline) -> Self {
        self.row.availability = Status::InsufficientSample;
        self.row.pipeline = pipeline;
        self.row.missing_reason = Some(reason);
        self.row.as_of_basis = AsOfBasis::Runtime;
        self
    }

    fn missing(mut self, reason: &'static str, fallback: &'static str) -> Self {
        self.row.availability = Status::Missing;
        self.row.pipeline = Pipeline::Missing;
        self.row.missing_reason = Some(reason);
        self.row.fallback = fallback;
        self.row.license = LICENSE_NOT_APPLICABLE;
        self.row.license_status = "not_applicable";
        self.row.as_of = None;
        self.row.as_of_basis = AsOfBasis::NotApplicable;
        self.row.tradable_basis = TradableBasis::Unavailable;
        self
    }

    fn not_applicable(mut self, reason: &'static str) -> Self {
        self.row.availability = Status::NotApplicable;
        self.row.pipeline = Pipeline::NotApplicable;
        self.row.missing_reason = Some(reason);
        self.row.license = LICENSE_NOT_APPLICABLE;
        self.row.license_status = "not_applicable";
        self.row.as_of = None;
        self.row.as_of_basis = AsOfBasis::NotApplicable;
        self.row.tradable_basis = TradableBasis::Unavailable;
        self
    }

    fn fallback(mut self, fallback: &'static str) -> Self {
        self.row.fallback = fallback;
        self
    }

    fn sample(mut self, sample_window: &'static str) -> Self {
        self.row.sample_window = sample_window;
        self
    }

    fn tradable(mut self, tradable_basis: TradableBasis) -> Self {
        self.row.tradable_basis = tradable_basis;
        self
    }

    fn detail(mut self, detail: impl Into<String>) -> Self {
        self.row.detail = detail.into();
        self
    }

    fn build(self) -> MetricRow {
        self.row
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Capability {
    Wired,
    SourceReady,
    Missing,
}

impl Capability {
    fn pipeline(self) -> Pipeline {
        match self {
            Capability::Wired => Pipeline::Wired,
            Capability::SourceReady => Pipeline::SourceReady,
            Capability::Missing => Pipeline::Missing,
        }
    }
}

#[derive(Clone, Copy)]
struct IndexSpec {
    id: &'static str,
    name: &'static str,
    code: &'static str,
    quote_symbol: &'static str,
    daily: Capability,
    daily_source: &'static str,
    daily_fallback: &'static str,
    pe: Capability,
    dividend: Capability,
    erp: Capability,
    price_pct: Capability,
    pe_pct: Capability,
    price_pct_status: Status,
    price_pct_reason: Option<&'static str>,
    is_dividend: bool,
}

/// 判定指数是否属于红利/高股息策略指数。
/// 仅红利高息指数可用低股息率差触发高估边界；普通宽基/成长指数禁用股息率差否决权。
pub fn is_dividend_index(code: &str) -> bool {
    let raw = code.trim().to_ascii_uppercase();
    let base = raw.split('.').next().unwrap_or("");
    let norm = base
        .strip_prefix("SH")
        .or_else(|| base.strip_prefix("SZ"))
        .or_else(|| base.strip_prefix("CSI"))
        .unwrap_or(base);
    matches!(
        norm,
        "H30269" | "000922" | "000015" | "930955" | "931157" | "931468"
    )
}

const INDEX_SPECS: &[IndexSpec] = &[
    IndexSpec {
        id: "hs300",
        name: "沪深300",
        code: "000300",
        quote_symbol: "sh000300",
        daily: Capability::Wired,
        daily_source: "csindex",
        daily_fallback: "sina → tencent",
        pe: Capability::Wired,
        dividend: Capability::Wired,
        erp: Capability::Wired,
        price_pct: Capability::Wired,
        pe_pct: Capability::Wired,
        price_pct_status: Status::Available,
        price_pct_reason: None,
        is_dividend: false,
    },
    IndexSpec {
        id: "sse50",
        name: "上证50",
        code: "000016",
        quote_symbol: "sh000016",
        daily: Capability::Wired,
        daily_source: "csindex",
        daily_fallback: "sina → tencent",
        pe: Capability::Wired,
        dividend: Capability::SourceReady,
        erp: Capability::SourceReady,
        price_pct: Capability::SourceReady,
        pe_pct: Capability::Wired,
        price_pct_status: Status::Available,
        price_pct_reason: None,
        is_dividend: false,
    },
    IndexSpec {
        id: "csi500",
        name: "中证500",
        code: "000905",
        quote_symbol: "sh000905",
        daily: Capability::Wired,
        daily_source: "csindex",
        daily_fallback: "sina → tencent",
        pe: Capability::Wired,
        dividend: Capability::SourceReady,
        erp: Capability::SourceReady,
        price_pct: Capability::Wired,
        pe_pct: Capability::Wired,
        price_pct_status: Status::Available,
        price_pct_reason: None,
        is_dividend: false,
    },
    IndexSpec {
        id: "chinext",
        name: "创业板",
        code: "399006",
        quote_symbol: "sz399006",
        daily: Capability::Wired,
        daily_source: "sina",
        daily_fallback: "tencent → cnindex",
        pe: Capability::Wired,
        dividend: Capability::Wired,
        erp: Capability::Wired,
        price_pct: Capability::Wired,
        pe_pct: Capability::Wired,
        price_pct_status: Status::Available,
        price_pct_reason: None,
        is_dividend: false,
    },
    IndexSpec {
        id: "star50",
        name: "科创50",
        code: "000688",
        quote_symbol: "sh000688",
        daily: Capability::SourceReady,
        daily_source: "sina",
        daily_fallback: "tencent；CSIndex 000688 亦可用（未接入）",
        pe: Capability::SourceReady,
        dividend: Capability::SourceReady,
        erp: Capability::SourceReady,
        price_pct: Capability::SourceReady,
        pe_pct: Capability::SourceReady,
        price_pct_status: Status::InsufficientSample,
        price_pct_reason: Some(R_HISTORY_UNDER_10Y),
        is_dividend: false,
    },
    IndexSpec {
        id: "dividend_lowvol",
        name: "红利低波",
        code: "H30269",
        quote_symbol: "H30269（CSIndex 专用）",
        daily: Capability::SourceReady,
        daily_source: "csindex",
        daily_fallback: "none：新浪/腾讯不支持 H30269（已实测）",
        pe: Capability::SourceReady,
        dividend: Capability::SourceReady,
        erp: Capability::SourceReady,
        price_pct: Capability::SourceReady,
        pe_pct: Capability::SourceReady,
        price_pct_status: Status::Available,
        price_pct_reason: None,
        is_dividend: true,
    },
];

/// 全局 unavailable 指标（每个指数矩阵都会出现；ETF 份额/净申购在 ETF 行内单列）。
#[derive(Clone, Copy, Debug, Serialize)]
pub struct UnavailableMetric {
    pub metric: &'static str,
    pub missing_reason: &'static str,
    pub detail: &'static str,
}

pub const UNAVAILABLE_METRICS: &[UnavailableMetric] = &[
    UnavailableMetric {
        metric: "index_weighted_roe",
        missing_reason: R_NO_FUNDAMENTAL_WEIGHTS,
        detail: "指数加权 ROE 需要成份股权重与财务数据；当前数据层没有成份股权重/财务序列，保持 missing。",
    },
    UnavailableMetric {
        metric: "index_earnings_growth",
        missing_reason: R_NO_FUNDAMENTAL_SERIES,
        detail: "指数整体盈利增速需要成份股财报聚合；当前无该数据集，保持 missing。",
    },
    UnavailableMetric {
        metric: "index_payout_ratio",
        missing_reason: R_NO_DIVIDEND_PAYOUT_SERIES,
        detail: "分红率需要成份股分红与净利润序列；当前只有指数股息率，不能倒推分红率。",
    },
    UnavailableMetric {
        metric: "etf_shares_outstanding",
        missing_reason: R_NO_ETF_SHARE_SERIES,
        detail: "ETF 份额需要交易所/基金公司份额序列；当前只有价格与净值，保持 missing。",
    },
    UnavailableMetric {
        metric: "etf_net_subscription",
        missing_reason: R_NO_ETF_FLOW_SERIES,
        detail: "ETF 净申购需要份额变化/申赎清单；当前无该数据集，不得用成交额冒充。",
    },
    UnavailableMetric {
        metric: "market_pct_above_ma200",
        missing_reason: R_NO_CONSTITUENT_BREADTH,
        detail: "全市场站上 MA200 比例需要逐只成份股/全市场日线与均线；当前只有涨跌家数，保持 missing。",
    },
];

// ---------- ETF 证据与代表选择 ----------

#[derive(Clone, Debug, Serialize)]
pub struct EtfCandidateView {
    pub fund_code: String,
    pub fund_name: String,
    pub index_code: String,
    pub scale_yi: Option<f64>,
    pub scale_as_of: Option<String>,
    pub turnover_20d_yi: Option<f64>,
    pub management_fee_pct: f64,
    pub custody_fee_pct: f64,
    pub tracking_error_annualized: Option<f64>,
    pub dividend_note: String,
    pub source_url: String,
    pub verified_at: String,
    pub verified: bool,
}

impl EtfCandidateView {
    pub fn total_fee_pct(&self) -> f64 {
        self.management_fee_pct + self.custody_fee_pct
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct EtfSelection {
    pub status: Status,
    pub reason: Option<&'static str>,
    pub representative: Option<EtfCandidateView>,
    pub alternatives: Vec<EtfCandidateView>,
    pub ranking_rule: &'static str,
    pub detail: String,
}

pub const ADEQUATE_SCALE_YI: f64 = 10.0;
pub const ADEQUATE_TURNOVER_20D_YI: f64 = 0.5;

const RANKING_RULE: &str =
    "流动性/规模达标后低费率优先：满足门槛（净资产 ≥ 10 亿元且已知 20 日成交额 ≥ 0.5 亿元，缺净资产时 20 日成交额 ≥ 0.5 亿元）的候选，按综合费率（管理+托管）升序 → 跟踪误差升序 → 净资产降序 → 20 日成交额降序 → 代码升序；未达标候选排在达标之后按规模/成交额降序；全部缺失不得以 0 代替。";

fn positive(v: Option<f64>) -> Option<f64> {
    v.filter(|x| x.is_finite() && *x > 0.0)
}

fn non_negative(v: Option<f64>) -> Option<f64> {
    v.filter(|x| x.is_finite() && *x >= 0.0)
}

fn meets_liquidity_threshold(c: &EtfCandidateView) -> bool {
    if let Some(s) = positive(c.scale_yi) {
        let turnover_ok = match positive(c.turnover_20d_yi) {
            Some(t) => t >= ADEQUATE_TURNOVER_20D_YI,
            None => true,
        };
        s >= ADEQUATE_SCALE_YI && turnover_ok
    } else if let Some(t) = positive(c.turnover_20d_yi) {
        t >= ADEQUATE_TURNOVER_20D_YI
    } else {
        false
    }
}

fn cmp_opt_desc(a: Option<f64>, b: Option<f64>) -> Ordering {
    match (a, b) {
        (Some(x), Some(y)) => y.partial_cmp(&x).unwrap_or(Ordering::Equal),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn cmp_opt_asc(a: Option<f64>, b: Option<f64>) -> Ordering {
    match (a, b) {
        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn compare_candidates(a: &EtfCandidateView, b: &EtfCandidateView) -> Ordering {
    let a_ok = meets_liquidity_threshold(a);
    let b_ok = meets_liquidity_threshold(b);
    b_ok.cmp(&a_ok).then_with(|| {
        if a_ok {
            let fee_cmp = if (a.total_fee_pct() - b.total_fee_pct()).abs() <= 1e-9 {
                Ordering::Equal
            } else {
                a.total_fee_pct()
                    .partial_cmp(&b.total_fee_pct())
                    .unwrap_or(Ordering::Equal)
            };
            fee_cmp
                .then_with(|| {
                    cmp_opt_asc(
                        non_negative(a.tracking_error_annualized),
                        non_negative(b.tracking_error_annualized),
                    )
                })
                .then_with(|| cmp_opt_desc(positive(a.scale_yi), positive(b.scale_yi)))
                .then_with(|| {
                    cmp_opt_desc(positive(a.turnover_20d_yi), positive(b.turnover_20d_yi))
                })
                .then_with(|| a.fund_code.cmp(&b.fund_code))
        } else {
            cmp_opt_desc(positive(a.scale_yi), positive(b.scale_yi))
                .then_with(|| {
                    cmp_opt_desc(positive(a.turnover_20d_yi), positive(b.turnover_20d_yi))
                })
                .then_with(|| {
                    a.total_fee_pct()
                        .partial_cmp(&b.total_fee_pct())
                        .unwrap_or(Ordering::Equal)
                })
                .then_with(|| {
                    cmp_opt_asc(
                        non_negative(a.tracking_error_annualized),
                        non_negative(b.tracking_error_annualized),
                    )
                })
                .then_with(|| a.fund_code.cmp(&b.fund_code))
        }
    })
}

/// 确定性代表 ETF 选择。只接受已核验候选；未核验一律不参与。
pub fn select_representative(candidates: &[EtfCandidateView]) -> EtfSelection {
    let mut eligible: Vec<&EtfCandidateView> = candidates.iter().filter(|c| c.verified).collect();
    if eligible.is_empty() {
        return EtfSelection {
            status: Status::Missing,
            reason: Some(R_NO_VERIFIED_ETF),
            representative: None,
            alternatives: Vec::new(),
            ranking_rule: RANKING_RULE,
            detail: "没有已核验候选 ETF；不得按名称/涨跌猜指数。".into(),
        };
    }
    eligible.sort_by(|a, b| compare_candidates(a, b));
    let has_primary = eligible
        .iter()
        .any(|c| positive(c.scale_yi).is_some() || positive(c.turnover_20d_yi).is_some());
    if !has_primary {
        return EtfSelection {
            status: Status::Missing,
            reason: Some(R_ETF_SCALE_AND_TURNOVER_MISSING),
            representative: None,
            alternatives: eligible.into_iter().cloned().collect(),
            ranking_rule: RANKING_RULE,
            detail: "候选均无净资产/20 日成交额证据，未选代表；缺失不填 0。".into(),
        };
    }
    let representative = eligible[0].clone();
    let criterion = if meets_liquidity_threshold(&representative) {
        "流动性达标后低费率与低跟踪误差优先"
    } else if positive(representative.scale_yi).is_some() {
        "未达门槛，按净资产规模兜底"
    } else {
        "未达门槛，按 20 日成交额兜底"
    };
    let alternatives: Vec<EtfCandidateView> = eligible[1..].iter().map(|c| (*c).clone()).collect();
    EtfSelection {
        status: Status::Available,
        reason: None,
        detail: format!(
            "按{criterion}选中 {}（{}）；备选 {} 只。跟踪误差/成交额缺失时只影响后续排序，不用 0 代替。",
            representative.fund_code,
            representative.fund_name,
            alternatives.len()
        ),
        representative: Some(representative),
        alternatives,
        ranking_rule: RANKING_RULE,
    }
}

// ---------- 内置证据 JSON ----------

#[derive(Clone, Debug, Deserialize)]
struct EvidenceFile {
    schema: String,
    checked_at: String,
    scale_as_of: String,
    source: String,
    license: String,
    index_code_verification: String,
    indices: Vec<EvidenceIndex>,
}

#[derive(Clone, Debug, Deserialize)]
struct EvidenceIndex {
    index_code: String,
    index_name: String,
    candidates: Vec<EvidenceCandidate>,
}

#[derive(Clone, Debug, Deserialize)]
struct EvidenceCandidate {
    fund_code: String,
    fund_name: String,
    scale_yi: Option<f64>,
    #[serde(default)]
    turnover_20d_yi: Option<f64>,
    management_fee_pct: f64,
    custody_fee_pct: f64,
    #[serde(default)]
    tracking_error_annualized: Option<f64>,
    dividend_note: String,
    source_url: String,
    verified_at: String,
    verified: bool,
}

const EVIDENCE_JSON: &str = include_str!("compass/etf_evidence.json");

fn load_evidence() -> &'static EvidenceFile {
    static EVIDENCE: OnceLock<EvidenceFile> = OnceLock::new();
    EVIDENCE.get_or_init(|| parse_evidence(EVIDENCE_JSON).expect("内置 ETF 证据 JSON 必须有效"))
}

fn parse_ymd(raw: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d")
        .map_err(|e| format!("日期不是 YYYY-MM-DD：{raw}（{e}）"))
}

fn is_fund_code(code: &str) -> bool {
    code.len() == 6 && code.chars().all(|c| c.is_ascii_digit())
}

fn validate_positive_opt(value: Option<f64>, label: &str, code: &str) -> Result<(), String> {
    if let Some(v) = value {
        if !v.is_finite() || v <= 0.0 {
            return Err(format!("{code} 的 {label} 必须为有限正数，实际 {v}"));
        }
    }
    Ok(())
}

fn validate_non_negative_opt(value: Option<f64>, label: &str, code: &str) -> Result<(), String> {
    if let Some(v) = value {
        if !v.is_finite() || v < 0.0 {
            return Err(format!("{code} 的 {label} 必须为有限非负数，实际 {v}"));
        }
    }
    Ok(())
}

/// 解析并校验 ETF 证据。独立于 `readiness()`，测试可直接喂 fixture。
fn parse_evidence(text: &str) -> Result<EvidenceFile, String> {
    let file: EvidenceFile =
        serde_json::from_str(text).map_err(|e| format!("ETF 证据 JSON 解析失败：{e}"))?;
    if file.schema != EVIDENCE_SCHEMA {
        return Err(format!(
            "证据 schema 不匹配：期望 {EVIDENCE_SCHEMA}，实际 {}",
            file.schema
        ));
    }
    parse_ymd(&file.checked_at)?;
    parse_ymd(&file.scale_as_of)?;
    if file.source.trim().is_empty() || file.license.trim().is_empty() {
        return Err("证据 source/license 不能为空".into());
    }
    if file.index_code_verification.trim().is_empty() {
        return Err("证据 index_code_verification 不能为空".into());
    }
    if file.indices.is_empty() {
        return Err("证据 indices 不能为空".into());
    }
    let mut seen_indices = BTreeSet::new();
    let mut seen_codes = BTreeSet::new();
    for index in &file.indices {
        let code = index.index_code.trim();
        if code.is_empty() {
            return Err("证据 index_code 不能为空".into());
        }
        if !seen_indices.insert(code.to_string()) {
            return Err(format!("证据 index_code 重复：{code}"));
        }
        if index.index_name.trim().is_empty() {
            return Err(format!("证据 {code} 的 index_name 不能为空"));
        }
        if index.candidates.is_empty() {
            return Err(format!("证据 {code} 没有候选 ETF"));
        }
        for c in &index.candidates {
            let fund = c.fund_code.trim();
            if !is_fund_code(fund) {
                return Err(format!("{code} 的基金代码必须是 6 位数字：{fund}"));
            }
            if !seen_codes.insert(fund.to_string()) {
                return Err(format!("基金代码重复：{fund}"));
            }
            if c.fund_name.trim().is_empty() {
                return Err(format!("{fund} 的 fund_name 不能为空"));
            }
            if !c.source_url.starts_with("https://") {
                return Err(format!("{fund} 的 source_url 必须是 https 地址"));
            }
            parse_ymd(&c.verified_at)?;
            validate_positive_opt(c.scale_yi, "scale_yi", fund)?;
            validate_positive_opt(c.turnover_20d_yi, "turnover_20d_yi", fund)?;
            validate_non_negative_opt(
                c.tracking_error_annualized,
                "tracking_error_annualized",
                fund,
            )?;
            for (label, fee) in [
                ("management_fee_pct", c.management_fee_pct),
                ("custody_fee_pct", c.custody_fee_pct),
            ] {
                if !fee.is_finite() || !(0.0..=100.0).contains(&fee) {
                    return Err(format!("{fund} 的 {label} 不合理：{fee}"));
                }
            }
            if c.dividend_note.trim().is_empty() {
                return Err(format!("{fund} 的 dividend_note 不能为空"));
            }
        }
    }
    Ok(file)
}

fn candidate_view(c: &EvidenceCandidate, index_code: &str, scale_as_of: &str) -> EtfCandidateView {
    EtfCandidateView {
        fund_code: c.fund_code.clone(),
        fund_name: c.fund_name.clone(),
        index_code: index_code.to_string(),
        scale_yi: c.scale_yi,
        scale_as_of: c.scale_yi.map(|_| scale_as_of.to_string()),
        turnover_20d_yi: c.turnover_20d_yi,
        management_fee_pct: c.management_fee_pct,
        custody_fee_pct: c.custody_fee_pct,
        tracking_error_annualized: c.tracking_error_annualized,
        dividend_note: c.dividend_note.clone(),
        source_url: c.source_url.clone(),
        verified_at: c.verified_at.clone(),
        verified: c.verified,
    }
}

// ---------- 就绪矩阵 ----------

#[derive(Clone, Debug, Serialize)]
pub struct IndexReadiness {
    pub index_id: &'static str,
    pub index_name: &'static str,
    pub index_code: &'static str,
    pub index_quote_symbol: &'static str,
    pub evidence_index_name: String,
    pub selection: EtfSelection,
    pub rows: Vec<MetricRow>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CompassReadiness {
    pub rule_version: &'static str,
    pub evidence_schema: String,
    pub evidence_checked_at: String,
    pub evidence_source: String,
    pub evidence_license: String,
    pub index_code_verification: String,
    pub scale_as_of: String,
    pub indices: Vec<IndexReadiness>,
    pub unavailable_metrics: Vec<UnavailableMetric>,
    /// 矩阵级缺口摘要：`index_code:metric:missing_reason`；不替代逐行 detail。
    pub gaps: Vec<String>,
    pub notes: Vec<&'static str>,
}

const NOTES: &[&str] = &[
    "availability 表示按既定公开源能否取得同口径数据；pipeline 表示当前生产路径是否已接入，两者不能混用。",
    "指数收益只作指数归因；ETF 可交易净收益需另扣费用、跟踪偏离、折溢价与交易税费，不得用指数收益冒充。",
    "未复权价格遇分红会跳减；当前无分红金额/除权日序列，禁止重建总收益或复权价。",
    "缺失/过期运行时必须沿用 Status::Missing/Stale 与既有 stale 阈值，数值缺失一律 null，禁止填 0。",
    "H30269 仅 CSIndex 提供；新浪/腾讯对 H30269 已实测无数据，需专用代码路径，不能套 6 位数字符号映射。",
    "399006 创业板指已接入蛋卷历史/日快照与国证指数备用日线，补齐 PE、PB 与股息率；数据不足时仍保持 missing。",
    "本矩阵不产出阶段结论、评分、仓位或交易指令。",
    "所有来源 license_url 均未核对，发布/再分发前需逐源确认许可。",
];

/// 生成只读就绪矩阵。无网络、无文件写入；证据来自内置 JSON。
pub fn readiness() -> CompassReadiness {
    let evidence = load_evidence();
    let indices: Vec<IndexReadiness> = INDEX_SPECS
        .iter()
        .map(|spec| {
            let evidence_index = evidence.indices.iter().find(|i| i.index_code == spec.code);
            let candidates: Vec<EtfCandidateView> = evidence_index
                .map(|i| {
                    i.candidates
                        .iter()
                        .map(|c| candidate_view(c, &i.index_code, &evidence.scale_as_of))
                        .collect()
                })
                .unwrap_or_default();
            let selection = select_representative(&candidates);
            let rows = rows_for(spec, &selection);
            IndexReadiness {
                index_id: spec.id,
                index_name: spec.name,
                index_code: spec.code,
                index_quote_symbol: spec.quote_symbol,
                evidence_index_name: evidence_index
                    .map(|i| i.index_name.clone())
                    .unwrap_or_default(),
                selection,
                rows,
            }
        })
        .collect();
    let mut gaps = Vec::new();
    for index in &indices {
        for row in &index.rows {
            if row.availability != Status::Available {
                gaps.push(format!(
                    "{}:{}:{}",
                    index.index_code,
                    row.metric,
                    row.missing_reason.unwrap_or("MISSING")
                ));
            }
        }
    }
    CompassReadiness {
        rule_version: COMPASS_RULE_VERSION,
        evidence_schema: evidence.schema.clone(),
        evidence_checked_at: evidence.checked_at.clone(),
        evidence_source: evidence.source.clone(),
        evidence_license: evidence.license.clone(),
        index_code_verification: evidence.index_code_verification.clone(),
        scale_as_of: evidence.scale_as_of.clone(),
        indices,
        unavailable_metrics: UNAVAILABLE_METRICS.to_vec(),
        gaps,
        notes: NOTES.to_vec(),
    }
}

fn capability_row(
    mut draft: RowDraft,
    capability: Capability,
    missing_reason: &'static str,
    missing_fallback: &'static str,
    source_ready_note: &'static str,
) -> MetricRow {
    match capability {
        Capability::Wired => draft.available(Pipeline::Wired).runtime_as_of().build(),
        Capability::SourceReady => {
            if !source_ready_note.is_empty() {
                if !draft.row.detail.is_empty() {
                    draft.row.detail.push(' ');
                }
                draft.row.detail.push_str(source_ready_note);
            }
            draft
                .available(Pipeline::SourceReady)
                .runtime_as_of()
                .build()
        }
        Capability::Missing => draft.missing(missing_reason, missing_fallback).build(),
    }
}

fn rep_code(selection: &EtfSelection) -> String {
    selection
        .representative
        .as_ref()
        .map(|c| c.fund_code.clone())
        .unwrap_or_else(|| "—".to_string())
}

fn rows_for(spec: &IndexSpec, selection: &EtfSelection) -> Vec<MetricRow> {
    let mut rows = Vec::with_capacity(32);
    rows.extend(index_quote_rows(spec));
    rows.extend(valuation_rows(spec));
    rows.extend(technical_rows(spec));
    rows.extend(etf_rows(spec, selection));
    rows.extend(fund_rows(spec));
    rows.extend(unavailable_rows());
    rows
}

fn index_quote_rows(spec: &IndexSpec) -> Vec<MetricRow> {
    let mut daily_detail = format!(
        "价格指数点位，不含分红；指数代码 {}，行情符号 {}。",
        spec.code, spec.quote_symbol
    );
    if spec.code == "H30269" {
        daily_detail.push_str(
            " 新浪/腾讯对 H30269 已实测无数据（null/param error），只能走 CSIndex；当前 6 位数字符号映射不适用。",
        );
    }
    let close = RowDraft::new(
        "index_close_price",
        "index_quote",
        spec.daily_source,
        "IndexDaily",
        "close",
        "daily",
    )
    .license(if spec.daily_source == "csindex" {
        LICENSE_CSINDEX
    } else {
        LICENSE_SINA_TENCENT
    })
    .fallback(spec.daily_fallback)
    .sample("全部历史；价格分位约 10 年（2500 交易日）")
    .tradable(TradableBasis::IndexAttribution)
    .detail(daily_detail);
    let close = capability_row(close, spec.daily, "NO_INDEX_DAILY_SOURCE", "none", "");

    let total_return = RowDraft::new("index_total_return", "index_quote", "—", "—", "—", "—")
        .missing(
            R_NO_TOTAL_RETURN_SERIES,
            "none（禁止用价格指数或 ETF 净值代替总收益）",
        )
        .sample("—")
        .detail("总收益需要分红再投资序列；当前只有价格指数与分红文本，不能重建。")
        .build();

    let adjusted = RowDraft::new("index_adjusted_price", "index_quote", "—", "—", "—", "—")
        .not_applicable(R_INDEX_PRICE_NO_ADJUSTMENT)
        .sample("—")
        .detail("指数点位无公司行为复权；不要把 ETF 复权价/净值当作指数复权点位。")
        .build();

    vec![close, total_return, adjusted]
}

fn valuation_rows(spec: &IndexSpec) -> Vec<MetricRow> {
    let pe_note = if spec.code == "000688" || spec.code == "H30269" {
        "CSIndex index-perf 对该代码已实测返回 PE（2026-12-02），但当前快照只接入 000300/000905/000016；1.4.0b 接入前需补路由与测试。"
    } else {
        ""
    };
    let pe = RowDraft::new(
        "index_pe",
        "valuation",
        "csindex",
        "IndexPe",
        "peg",
        "daily",
    )
    .license(LICENSE_CSINDEX)
    .fallback("none（无同口径备用源）")
    .sample("全历史；PE 分位近 10 自然年且 ≥500 有效样本")
    .tradable(TradableBasis::IndexAttribution)
    .detail("CSIndex `peg` 字段（沿用 parse_csindex_pe_payload 口径）。");
    let pe = capability_row(
        pe,
        spec.pe,
        R_NO_PE_SOURCE,
        "none（未找到同口径 PE 源）",
        pe_note,
    );

    let pb = RowDraft::new("index_pb", "valuation", "danjuan + sqlite", "IndexPb", "pb", "daily+weekly")
        .license(LICENSE_DANJUAN)
        .fallback("sqlite_local（全源失败回退本地库）")
        .sample("全历史 + 当日快照")
        .tradable(TradableBasis::IndexAttribution)
        .detail("6 核心指数已接入同口径 PB 序列并持久化至 SQLite，用于辅助估值与隐含 ROE (PB/PE) 代理参考。")
        .available(Pipeline::Wired)
        .runtime_as_of()
        .build();

    let dividend_note = if spec.code == "399006" {
        "创业板指已接入蛋卷日估值股息率并持久化至 SQLite。"
    } else if spec.code == "000300" {
        "当前快照已接入沪深300股息率（CSIndex + 蛋卷备源）。"
    } else {
        "已接入 CSIndex / 蛋卷股息率并持久化至 SQLite。"
    };
    let dividend = RowDraft::new(
        "index_dividend_yield",
        "valuation",
        "csindex",
        "IndexDividend",
        "股息率1（indicator.xls 第 8 列）",
        "daily（文件仅约 20 交易日）",
    )
    .license(LICENSE_CSINDEX)
    .fallback("none（无同口径备用源）")
    .sample("近约 20 交易日；历史分位需累积或另源")
    .tradable(TradableBasis::IndexAttribution)
    .detail(dividend_note);
    let dividend = capability_row(
        dividend,
        spec.dividend,
        R_NO_DIVIDEND_SOURCE,
        "none（未找到同口径股息率源）",
        "",
    );

    let erp_detail = if spec.code == "000300" {
        "当前 ErpInfo 已产出：1/PE − 10Y 国债收益率（百分点）。"
    } else if spec.erp == Capability::Missing {
        "缺少同口径 PE，ERP 无法计算；不得用其他指数 PE 代替。"
    } else {
        "PE 与 10Y 国债序列均可得，但当前快照只产出沪深300 ERP；1.4.0b 接入前需补同日对齐与测试。"
    };
    let erp = RowDraft::new(
        "index_erp",
        "valuation",
        "csindex + 国债",
        "IndexPe/Bond10",
        "1/PE − 10Y（百分点）",
        "daily",
    )
    .license(LICENSE_CSINDEX)
    .fallback("none（禁止跨指数 PE 代替）")
    .sample("近 10 年 PE 序列 + 同日 10Y 国债")
    .tradable(TradableBasis::IndexAttribution)
    .detail(erp_detail);
    let erp = capability_row(erp, spec.erp, R_NO_PE_SOURCE, "none（缺少 PE）", "");

    let pe_pct = RowDraft::new(
        "index_pe_percentile",
        "valuation",
        "csindex",
        "IndexPe",
        "PE 分位（0..1）",
        "daily",
    )
    .license(LICENSE_CSINDEX)
    .fallback("none（无同口径备用源）")
    .sample("近 10 自然年、≥500 有效样本（优先长周期历史）")
    .tradable(TradableBasis::IndexAttribution)
    .detail(format!(
        "窗口 {} 年（不足 10 年则用全部可用历史，≥500 样本）；只用评估日前可得历史，禁止未来数据。",
        PE_PERCENTILE_WINDOW_YEARS
    ));
    let pe_pct = capability_row(
        pe_pct,
        spec.pe_pct,
        R_NO_PE_SOURCE,
        "none（缺少 PE 序列）",
        if spec.pe_pct == Capability::SourceReady {
            "PE 序列已实测可用，当前未接入分位计算。"
        } else {
            ""
        },
    );

    let dy_spread = RowDraft::new(
        "index_dy_spread",
        "valuation",
        "csindex + 国债",
        "IndexDividend/Bond10",
        "股息率 − 10Y（百分点）",
        "daily",
    )
    .license(LICENSE_CSINDEX)
    .fallback("none（禁止跨指数股息率代替）")
    .sample("同日股息率与 10Y 国债收益率对齐")
    .tradable(TradableBasis::IndexAttribution)
    .detail(if spec.dividend == Capability::Missing {
        "缺少同口径股息率，股息率利差无法计算。".to_string()
    } else {
        "同日股息率 − 10Y 国债收益率，作为高股息/核心宽基绝对回报锚。".to_string()
    });
    let dy_spread = capability_row(
        dy_spread,
        spec.dividend,
        R_NO_DIVIDEND_SOURCE,
        "none（缺少股息率）",
        "",
    );

    let pb_pct = RowDraft::new(
        "index_pb_percentile",
        "valuation",
        "danjuan + sqlite",
        "IndexPb",
        "PB 分位（0..1）",
        "weekly+daily",
    )
    .license(LICENSE_DANJUAN)
    .fallback("sqlite_local")
    .sample("近 10 自然年、≥500 有效样本")
    .tradable(TradableBasis::IndexAttribution)
    .detail("已接入 PB 历史分位并在有充足样本（≥500）时启用。")
    .available(Pipeline::Wired)
    .runtime_as_of()
    .build();

    let mut price_detail = format!(
        "窗口 {} 个交易日（约 10 年）；只用评估日前收盘，点位分位只作价格背景，不充当估值证据。",
        PRICE_PERCENTILE_BARS
    );
    if spec.code == "000688" {
        price_detail
            .push_str(" 科创50 指数 2019-12-31 起，约 7 年 < 10 年；不得缩窗后冒充 10 年分位。");
    }
    let price_pct = RowDraft::new(
        "price_percentile",
        "valuation",
        spec.daily_source,
        "IndexDaily",
        "close",
        "daily",
    )
    .license(if spec.daily_source == "csindex" {
        LICENSE_CSINDEX
    } else {
        LICENSE_SINA_TENCENT
    })
    .fallback(spec.daily_fallback)
    .sample("近 2500 交易日（约 10 年）；000688 仅约 7 年")
    .tradable(TradableBasis::IndexAttribution)
    .detail(price_detail);
    let price_pct = match spec.price_pct_status {
        Status::Available => price_pct
            .available(spec.price_pct.pipeline())
            .runtime_as_of()
            .build(),
        Status::InsufficientSample => price_pct
            .insufficient(
                spec.price_pct_reason.unwrap_or(R_HISTORY_UNDER_10Y),
                spec.price_pct.pipeline(),
            )
            .build(),
        _ => price_pct
            .missing(R_HISTORY_UNDER_10Y, "none（历史不足不得缩窗冒充）")
            .build(),
    };

    vec![pe, pb, dividend, erp, dy_spread, pe_pct, pb_pct, price_pct]
}

fn technical_rows(spec: &IndexSpec) -> Vec<MetricRow> {
    let source = spec.daily_source;
    let source_license = if source == "csindex" {
        LICENSE_CSINDEX
    } else {
        LICENSE_SINA_TENCENT
    };
    let ma200 = RowDraft::new("ma200", "technical", source, "IndexDaily", "close", "daily")
        .license(source_license)
        .fallback(spec.daily_fallback)
        .sample("≥200 交易日")
        .tradable(TradableBasis::IndexAttribution)
        .detail("本地由日线计算 MA200；不足 200 日返回 insufficient_sample，不填 0。")
        .available(Pipeline::SourceReady)
        .runtime_as_of()
        .build();
    let weekly = RowDraft::new(
        "macd_weekly",
        "technical",
        source,
        "IndexDaily",
        "OHLC 聚合",
        "weekly",
    )
    .license(source_license)
    .fallback(spec.daily_fallback)
    .sample("≥35 个已完成周线")
    .tradable(TradableBasis::IndexAttribution)
    .detail(
        "ISO 周（周一至周日）；周期结束日（周日）< 评估日才算完成；MACD 12/26/9，柱=2×(DIF−DEA)；只用已完成 bar。",
    )
    .available(Pipeline::SourceReady)
    .runtime_as_of()
    .build();
    let monthly = RowDraft::new(
        "macd_monthly",
        "technical",
        source,
        "IndexDaily",
        "OHLC 聚合",
        "monthly",
    )
    .license(source_license)
    .fallback(spec.daily_fallback)
    .sample("≥35 个已完成月线")
    .tradable(TradableBasis::IndexAttribution)
    .detail(
        "自然月；周期结束日（月末）< 评估日才算完成；只用已完成 bar，禁止把当月未完成 bar 当收盘。",
    )
    .available(Pipeline::SourceReady)
    .runtime_as_of()
    .build();
    let volume = RowDraft::new(
        "volume_percentile",
        "technical",
        source,
        "IndexDaily",
        "volume",
        "daily",
    )
    .license(source_license)
    .fallback(spec.daily_fallback)
    .sample("近 250 交易日（建议；参数待 1.4.0b 冻结）")
    .tradable(TradableBasis::IndexAttribution)
    .detail("只做同源内比较；CSIndex tradingVol 与新浪 volume 同为股，换源必须重算，不得混用。")
    .available(Pipeline::SourceReady)
    .runtime_as_of()
    .build();
    vec![ma200, weekly, monthly, volume]
}

fn etf_rows(spec: &IndexSpec, selection: &EtfSelection) -> Vec<MetricRow> {
    let rep = rep_code(selection);
    let rep_name = selection
        .representative
        .as_ref()
        .map(|c| c.fund_name.clone())
        .unwrap_or_else(|| "—".to_string());
    let h30269_note = if spec.code == "H30269" {
        " H30269 指数只有 CSIndex 可用（新浪/腾讯实测无数据），跟踪计算需专用指数序列路径。"
    } else {
        ""
    };

    let close = RowDraft::new(
        "etf_close_price",
        "etf_quote",
        "sina/tencent",
        "EtfDaily",
        "close",
        "daily",
    )
    .license(LICENSE_SINA_TENCENT)
    .fallback("sina → tencent")
    .sample("≥250 交易日")
    .tradable(TradableBasis::EtfPrice)
    .detail(format!(
        "代表 ETF {rep}（{rep_name}）的未复权收盘价；未登记映射的 ETF 只展示行情，不套指数估值。"
    ))
    .available(Pipeline::SourceReady)
    .runtime_as_of()
    .build();
    let adjusted = RowDraft::new("etf_adjusted_price", "etf_quote", "—", "—", "—", "—")
        .missing(
            R_NO_ETF_ADJUSTED_SERIES,
            "none（不以前复权近似；需分红/除权因子）",
        )
        .sample("—")
        .detail("现有 ETF K 线为未复权价；分红会使价格跳减，不能把未复权当复权。")
        .build();
    let total_return = RowDraft::new("etf_total_return", "etf_quote", "—", "—", "—", "—")
        .missing(R_NO_ETF_TOTAL_RETURN_SERIES, "none（不得用指数总收益代替）")
        .sample("—")
        .detail("ETF 总收益需要分红再投资与复权因子；当前数据层没有该序列。")
        .build();
    let tradable = RowDraft::new("etf_tradable_return_net", "etf_quote", "—", "—", "—", "—")
        .missing(
            R_NO_FEE_TAX_EXECUTION_MODEL,
            "none（指数收益只作归因，不得冒充交易净收益）",
        )
        .sample("—")
        .detail("可交易净收益需扣管理/托管费、跟踪偏离、折溢价、交易税费与执行价差。")
        .build();
    let premium = RowDraft::new(
        "etf_premium_discount",
        "etf_product",
        "eastmoney NAV + sina close",
        "EtfNav/EtfDaily",
        "close/nav − 1",
        "daily",
    )
    .license(LICENSE_EASTMONEY)
    .fallback("净值滞后→stale（沿用 etf_metrics MR-ETF-02）")
    .sample("同日收盘/净值；日期不一致不算")
    .tradable(TradableBasis::EtfProduct)
    .detail("折溢价只算同日；T−1 净值不得冒充 T 日。")
    .available(Pipeline::SourceReady)
    .runtime_as_of()
    .build();
    let tracking_dev = RowDraft::new(
        "etf_tracking_deviation",
        "etf_product",
        "eastmoney NAV + 指数日线",
        "EtfNav/IndexDaily",
        "基金累计 − 指数累计（pp）",
        "daily",
    )
    .license(LICENSE_EASTMONEY)
    .fallback("共同日期不足→insufficient_sample")
    .sample("60 个共同交易日")
    .tradable(TradableBasis::EtfProduct)
    .detail(format!(
        "算术差（百分点），不是相对比值；指数为价格指数、净值为未复权，分红跳减需标注。{h30269_note}"
    ))
    .available(Pipeline::SourceReady)
    .runtime_as_of()
    .build();
    let tracking_err = RowDraft::new(
        "etf_tracking_error",
        "etf_product",
        "eastmoney NAV + 指数日线",
        "EtfNav/IndexDaily",
        "日差年化标准差",
        "daily",
    )
    .license(LICENSE_EASTMONEY)
    .fallback("样本<30 或间隔>14 日→insufficient_sample")
    .sample("≥30 个日差；窗口内最大间隔 ≤14 自然日")
    .tradable(TradableBasis::EtfProduct)
    .detail(format!(
        "只用共同日期的日收益差；口径为价格指数 vs 未复权净值，结果只作参考。{h30269_note}"
    ))
    .available(Pipeline::SourceReady)
    .runtime_as_of()
    .build();
    let fee = match &selection.representative {
        Some(c) => RowDraft::new(
            "etf_fee",
            "etf_product",
            "fund profile/registry",
            "FundProfile",
            "管理费 + 托管费",
            "static（核验日）",
        )
        .license(LICENSE_EASTMONEY)
        .fallback("none（未核验费率不得估算）")
        .sample("核验日 2026-12-03")
        .tradable(TradableBasis::EtfProduct)
        .detail(format!(
            "代表 ETF {}：管理费 {:.2}%/年 + 托管费 {:.2}%/年 = 综合 {:.2}%/年；来源 {}。",
            c.fund_code,
            c.management_fee_pct,
            c.custody_fee_pct,
            c.total_fee_pct(),
            c.source_url
        ))
        .available(Pipeline::SourceReady)
        .fixed_as_of(&c.verified_at)
        .build(),
        None => RowDraft::new("etf_fee", "etf_product", "—", "—", "—", "—")
            .missing(
                selection.reason.unwrap_or(R_NO_VERIFIED_ETF),
                "none（无代表 ETF）",
            )
            .sample("—")
            .detail("无已核验代表 ETF，费率不得估算。")
            .build(),
    };
    let scale = match &selection.representative {
        Some(c) if c.scale_yi.is_some() => RowDraft::new(
            "etf_scale",
            "etf_product",
            "eastmoney fund profile",
            "FundProfile",
            "净资产（亿元）",
            "quarterly",
        )
        .license(LICENSE_EASTMONEY)
        .fallback("none（缺失不填 0）")
        .sample("最新披露季度")
        .tradable(TradableBasis::EtfProduct)
        .detail(format!(
            "代表 ETF {}：净资产 {:.2} 亿元，截至 {}。",
            c.fund_code,
            c.scale_yi.unwrap_or_default(),
            c.scale_as_of.as_deref().unwrap_or(EVIDENCE_SCALE_AS_OF)
        ))
        .available(Pipeline::SourceReady)
        .fixed_as_of(c.scale_as_of.as_deref().unwrap_or(EVIDENCE_SCALE_AS_OF))
        .build(),
        _ => RowDraft::new(
            "etf_scale",
            "etf_product",
            "eastmoney fund profile",
            "FundProfile",
            "净资产（亿元）",
            "quarterly",
        )
        .license(LICENSE_EASTMONEY)
        .missing(
            selection.reason.unwrap_or(R_ETF_SCALE_AND_TURNOVER_MISSING),
            "none（缺失不填 0）",
        )
        .sample("最新披露季度")
        .detail("代表 ETF 未披露净资产；不选代表、不填 0。")
        .build(),
    };
    let liquidity = RowDraft::new(
        "etf_liquidity_20d",
        "etf_product",
        "eastmoney ETF kline",
        "EtfDaily",
        "近 20 日均成交额（亿元）",
        "daily",
    )
    .license(LICENSE_EASTMONEY)
    .fallback("sqlite_local（禁止以 volume×close 冒充）")
    .sample("近 20 个交易日真实成交额（amount_yi）")
    .tradable(TradableBasis::EtfProduct)
    .detail("代表 ETF 近 20 个交易日真实成交额均值（亿元）；样本不足或缺失保持 missing，不填 0。")
    .available(Pipeline::Wired)
    .runtime_as_of()
    .build();
    let shares = RowDraft::new("etf_shares_outstanding", "etf_product", "—", "—", "—", "—")
        .missing(R_NO_ETF_SHARE_SERIES, "none（禁止用规模/净值倒推份额）")
        .sample("—")
        .detail("ETF 份额需要交易所/基金公司份额序列；当前没有。")
        .build();
    let net_sub = RowDraft::new("etf_net_subscription", "etf_product", "—", "—", "—", "—")
        .missing(R_NO_ETF_FLOW_SERIES, "none（不得用成交额冒充净申购）")
        .sample("—")
        .detail("ETF 净申购需要份额变化/申赎清单；当前没有。")
        .build();

    vec![
        close,
        adjusted,
        total_return,
        tradable,
        premium,
        tracking_dev,
        tracking_err,
        fee,
        scale,
        liquidity,
        shares,
        net_sub,
    ]
}

fn fund_rows(_spec: &IndexSpec) -> Vec<MetricRow> {
    let margin = RowDraft::new(
        "margin_market_balance",
        "funds",
        "eastmoney",
        "Margin",
        "rzye_yi",
        "daily",
    )
    .license(LICENSE_EASTMONEY)
    .fallback("none（市场级两融，不是单只 ETF）")
    .sample("最新交易日 + 20 日变化")
    .tradable(TradableBasis::MarketContext)
    .detail("市场级融资余额/20 日变化；不能当作单只 ETF 或指数的融资余额。")
    .available(Pipeline::Wired)
    .runtime_as_of()
    .build();
    let etf_margin = RowDraft::new("margin_etf_balance", "funds", "—", "—", "—", "—")
        .missing(R_NO_ETF_MARGIN_SERIES, "none（不得用市场两融合计代替）")
        .sample("—")
        .detail("单只 ETF 的融资余额/两融数据不在当前数据集；保持 missing。")
        .build();
    let margin_pct = RowDraft::new(
        "margin_pct_float",
        "funds",
        "eastmoney",
        "Margin",
        "pct_float",
        "daily",
    )
    .license(LICENSE_EASTMONEY)
    .fallback("none（市场级两融占比）")
    .sample("最新交易日")
    .tradable(TradableBasis::MarketContext)
    .detail("融资余额占流通市值比（%）；参考杠杆水位，不作单只 ETF 融资依据。")
    .available(Pipeline::Wired)
    .runtime_as_of()
    .build();
    let ah_premium = RowDraft::new(
        "ah_premium",
        "funds",
        "eastmoney",
        "AhPremium",
        "HSAHP",
        "daily",
    )
    .license(LICENSE_EASTMONEY)
    .fallback("none（恒生 AH 溢价指数）")
    .sample("近 1500 交易日")
    .tradable(TradableBasis::MarketContext)
    .detail("恒生沪深港通 AH 股溢价指数及历史分位；逆向跨市场温差参考锚。")
    .available(Pipeline::SourceReady)
    .runtime_as_of()
    .build();
    let ah_premium_pct = RowDraft::new(
        "ah_premium_pct",
        "funds",
        "eastmoney",
        "AhPremium",
        "HSAHP 5Y 分位",
        "daily",
    )
    .license(LICENSE_EASTMONEY)
    .fallback("none（恒生 AH 溢价指数 5 年分位）")
    .sample("近 5 年")
    .tradable(TradableBasis::MarketContext)
    .detail("恒生沪深港通 AH 股溢价指数 5 年历史分位；与现值独立记录，避免证据与缺口 ID 碰撞。")
    .available(Pipeline::SourceReady)
    .runtime_as_of()
    .build();
    let valuation_scissors = RowDraft::new(
        "valuation_scissors",
        "funds",
        "csindex",
        "IndexPe",
        "style_pe / core_pe",
        "daily",
    )
    .license(LICENSE_CSINDEX)
    .fallback("none（同源核心宽基与风格 PE 比值）")
    .sample("同日交集历史")
    .tradable(TradableBasis::MarketContext)
    .detail("核心宽基（沪深300/上证50）与中小创风格指数 PE 比值及历史分位；衡量核心资产相对估值剪刀差。")
    .available(Pipeline::SourceReady)
    .runtime_as_of()
    .build();
    let breadth = RowDraft::new(
        "market_advance_decline",
        "breadth",
        "eastmoney/legu",
        "Breadth",
        "上涨/下跌家数",
        "daily",
    )
    .license(LICENSE_EASTMONEY)
    .fallback("eastmoney → legu")
    .sample("当日")
    .tradable(TradableBasis::MarketContext)
    .detail("涨跌家数，是市场宽度背景；不是「站上 MA200 比例」。")
    .available(Pipeline::Wired)
    .runtime_as_of()
    .build();
    vec![margin, margin_pct, ah_premium, ah_premium_pct, valuation_scissors, etf_margin, breadth]
}

fn unavailable_rows() -> Vec<MetricRow> {
    UNAVAILABLE_METRICS
        .iter()
        .filter(|u| !matches!(u.metric, "etf_shares_outstanding" | "etf_net_subscription"))
        .map(|u| {
            let group = if u.metric == "market_pct_above_ma200" {
                "breadth"
            } else {
                "fundamental_unavailable"
            };
            RowDraft::new(u.metric, group, "—", "—", "—", "—")
                .missing(u.missing_reason, "none（禁止代填或找第三方冒充）")
                .sample("—")
                .detail(u.detail)
                .build()
        })
        .collect()
}

// ---------- 防未来函数的 bar / MACD / 收益口径 ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarPeriod {
    Weekly,
    Monthly,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Bar {
    /// `YYYY-Www`（ISO 周）或 `YYYY-MM`。
    pub label: String,
    pub start: String,
    pub end: String,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
    /// 组内任一点缺成交额 → None（不填 0）。
    pub amount_yi: Option<f64>,
    /// 周期结束日（周线=ISO 周周日，月线=自然月最后一天）严格早于评估日才为 true。
    /// 组内最后一条数据日不决定完成；当前周/月即使已有周一到周三数据，也不得标完成。
    pub complete: bool,
    pub samples: usize,
}

fn bar_key(date: NaiveDate, period: BarPeriod) -> String {
    match period {
        BarPeriod::Weekly => {
            let iso = date.iso_week();
            format!("{:04}-W{:02}", iso.year(), iso.week())
        }
        BarPeriod::Monthly => format!("{:04}-{:02}", date.year(), date.month()),
    }
}

/// 周期起始日（含）：周线为 ISO 周周一，月线为自然月 1 日。
pub(crate) fn period_start_date(date: NaiveDate, period: BarPeriod) -> NaiveDate {
    match period {
        BarPeriod::Weekly => {
            let days_from_monday = date.weekday().num_days_from_monday() as i64;
            date - chrono::Duration::days(days_from_monday)
        }
        BarPeriod::Monthly => {
            NaiveDate::from_ymd_opt(date.year(), date.month(), 1).expect("每月 1 日必须有效")
        }
    }
}

/// 周期结束日（含）：周线为 ISO 周周日，月线为自然月最后一天。
pub(crate) fn period_end_date(date: NaiveDate, period: BarPeriod) -> NaiveDate {
    match period {
        BarPeriod::Weekly => {
            let days_to_sunday = 6 - date.weekday().num_days_from_monday() as i64;
            date + chrono::Duration::days(days_to_sunday)
        }
        BarPeriod::Monthly => {
            let (year, month) = if date.month() == 12 {
                (date.year() + 1, 1)
            } else {
                (date.year(), date.month() + 1)
            };
            NaiveDate::from_ymd_opt(year, month, 1).expect("下月 1 日必须有效")
                - chrono::Duration::days(1)
        }
    }
}

pub(crate) fn default_bar_calendar() -> &'static TradingCalendar {
    static CAL: OnceLock<TradingCalendar> = OnceLock::new();
    CAL.get_or_init(TradingCalendar::builtin)
}

/// 计算某根聚合 bar 从哪个评估日起视作「已完成」（`as_of >= complete_from`）：
/// - 若存在已验证交易日历且区间 `[period_start, period_end]` 的最后一个交易日 `last_td` 已知：
///   - 当 `bar_end == last_td`（标准交易日序列已覆盖当期最后交易日），自 `last_td` 收盘当日起即完结，
///     彻底消除每周五收盘、月末最后交易日及长假前复盘的整周/整月滞后；
///   - 若 `bar_end > last_td`（例如含周六/周日点的全自然日合成测试序列），则自 `bar_end + 1 天` 起完结，
///     防止周末测试点提前泄露到周五；
/// - 若尚未覆盖 `last_td` 或遇到未加载官方日历的历史年份，则回退到自然周期结束次日（`period_end + 1 天`）。
pub(crate) fn bar_complete_from_date(
    bar_end: NaiveDate,
    period: BarPeriod,
    calendar: Option<&TradingCalendar>,
) -> NaiveDate {
    let p_start = period_start_date(bar_end, period);
    let p_end = period_end_date(bar_end, period);
    if let Some(cal) = calendar {
        if let Some(last_td) = cal.last_trading_day_in_range(p_start, p_end) {
            if bar_end == last_td {
                return last_td;
            } else if bar_end > last_td {
                return bar_end.succ_opt().unwrap_or(bar_end);
            }
        }
    }
    p_end.succ_opt().unwrap_or(p_end)
}

fn validate_point(p: &IndexPoint) -> Result<(), String> {
    if !p.close.is_finite() || p.close <= 0.0 {
        return Err(format!("{} close 必须是有限正数", p.date));
    }
    if !p.volume.is_finite() || p.volume < 0.0 {
        return Err(format!("{} volume 必须是有限非负数", p.date));
    }
    for (label, value) in [("open", p.open), ("high", p.high), ("low", p.low)] {
        if let Some(v) = value {
            if !v.is_finite() || v <= 0.0 {
                return Err(format!("{} {label} 必须是有限正数", p.date));
            }
        }
    }
    if let Some(v) = p.amount_yi {
        if !v.is_finite() || v < 0.0 {
            return Err(format!("{} amount_yi 必须是有限非负数", p.date));
        }
    }
    Ok(())
}

/// 日线 → 周/月线。规则：
/// - 只使用 `date <= as_of` 的点；未来点直接丢弃（防未来函数）。
/// - 同一天重复时以后出现的点为准（与数据层“重复日期后者覆盖”一致）。
/// - 周线按 ISO 周聚合，月线按自然月；open=首点 open（缺则 close），
///   high/low=组内极值（缺则 close），close=末点 close，volume=求和，
///   amount=组内全部有值才求和，否则 None。
/// - 完结判定接入交易日历（内置 2026 官方休市日历）：若当期已覆盖该周期最后一个交易日，
///   自该最后交易日收盘日起即完结；未覆盖日历的年份或尚缺末日数据时安全退回自然周期结束次日。
pub fn build_bars(
    points: &[IndexPoint],
    period: BarPeriod,
    as_of: &str,
) -> Result<Vec<Bar>, String> {
    build_bars_with_calendar(points, period, as_of, Some(default_bar_calendar()))
}

pub fn build_bars_with_calendar(
    points: &[IndexPoint],
    period: BarPeriod,
    as_of: &str,
    calendar: Option<&TradingCalendar>,
) -> Result<Vec<Bar>, String> {
    let as_of_date = parse_ymd(as_of)?;
    let mut by_date: BTreeMap<NaiveDate, (String, &IndexPoint)> = BTreeMap::new();
    for p in points {
        validate_point(p)?;
        let date = parse_ymd(&p.date)?;
        if date <= as_of_date {
            by_date.insert(date, (date.format("%Y-%m-%d").to_string(), p));
        }
    }
    let mut bars: Vec<Bar> = Vec::new();
    for (date, (normalized, p)) in by_date {
        let key = bar_key(date, period);
        let point_open = p.open.unwrap_or(p.close);
        let point_high = p.high.unwrap_or(p.close);
        let point_low = p.low.unwrap_or(p.close);
        match bars.last_mut() {
            Some(bar) if bar.label == key => {
                bar.end = normalized;
                bar.high = bar.high.max(point_high);
                bar.low = bar.low.min(point_low);
                bar.close = p.close;
                bar.volume += p.volume;
                bar.amount_yi = match (bar.amount_yi, p.amount_yi) {
                    (Some(a), Some(b)) => Some(a + b),
                    _ => None,
                };
                bar.samples += 1;
            }
            _ => bars.push(Bar {
                label: key,
                start: normalized.clone(),
                end: normalized,
                open: point_open,
                high: point_high,
                low: point_low,
                close: p.close,
                volume: p.volume,
                amount_yi: p.amount_yi,
                complete: false,
                samples: 1,
            }),
        }
    }
    for bar in &mut bars {
        let end_date = parse_ymd(&bar.end)?;
        bar.complete = bar_complete_from_date(end_date, period, calendar) <= as_of_date;
    }
    Ok(bars)
}

#[derive(Clone, Debug, Serialize)]
pub struct MacdOutcome {
    pub status: Status,
    pub bars_used: usize,
    pub required: usize,
    pub as_of_bar: Option<String>,
    pub dif: Option<f64>,
    pub dea: Option<f64>,
    pub hist: Option<f64>,
    pub reason: Option<&'static str>,
    pub detail: String,
}

pub(crate) fn ema(values: &[f64], period: usize) -> Vec<f64> {
    let alpha = 2.0 / (period as f64 + 1.0);
    let mut out = Vec::with_capacity(values.len());
    let mut prev = values[0];
    for (i, value) in values.iter().enumerate() {
        if i == 0 {
            out.push(*value);
        } else {
            prev = *value * alpha + prev * (1.0 - alpha);
            out.push(prev);
        }
    }
    out
}

/// 对已完成 bar 计算 MACD(12,26,9)：DIF=EMA12−EMA26，DEA=EMA9(DIF)，
/// 柱=2×(DIF−DEA)。不足 35 个完成 bar → insufficient_sample，值全部 None。
pub fn macd_from_bars(bars: &[Bar]) -> MacdOutcome {
    let completed: Vec<&Bar> = bars.iter().filter(|b| b.complete).collect();
    if completed.len() < MIN_MACD_BARS {
        return MacdOutcome {
            status: Status::InsufficientSample,
            bars_used: completed.len(),
            required: MIN_MACD_BARS,
            as_of_bar: completed.last().map(|b| b.end.clone()),
            dif: None,
            dea: None,
            hist: None,
            reason: Some(R_INSUFFICIENT_COMPLETED_BARS),
            detail: format!(
                "已完成 bar {} 个 < {}；不计算 MACD，缺失不用 0 代替。",
                completed.len(),
                MIN_MACD_BARS
            ),
        };
    }
    let closes: Vec<f64> = completed.iter().map(|b| b.close).collect();
    let ema12 = ema(&closes, 12);
    let ema26 = ema(&closes, 26);
    let dif: Vec<f64> = ema12.iter().zip(ema26.iter()).map(|(a, b)| a - b).collect();
    let dea = ema(&dif, 9);
    let last = dif.len() - 1;
    let hist = 2.0 * (dif[last] - dea[last]);
    MacdOutcome {
        status: Status::Available,
        bars_used: completed.len(),
        required: MIN_MACD_BARS,
        as_of_bar: completed.last().map(|b| b.end.clone()),
        dif: Some(dif[last]),
        dea: Some(dea[last]),
        hist: Some(hist),
        reason: None,
        detail: format!(
            "使用 {} 个已完成 bar；MACD 12/26/9，柱=2×(DIF−DEA)。",
            completed.len()
        ),
    }
}

pub fn macd(points: &[IndexPoint], period: BarPeriod, as_of: &str) -> Result<MacdOutcome, String> {
    macd_with_calendar(points, period, as_of, Some(default_bar_calendar()))
}

pub fn macd_with_calendar(
    points: &[IndexPoint],
    period: BarPeriod,
    as_of: &str,
    calendar: Option<&TradingCalendar>,
) -> Result<MacdOutcome, String> {
    let bars = build_bars_with_calendar(points, period, as_of, calendar)?;
    Ok(macd_from_bars(&bars))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReturnBasis {
    /// 未复权价格收益，只作指数归因。
    Price,
    /// 总收益（分红再投资）；当前无该序列。
    TotalReturn,
    /// 复权价格收益；当前无 ETF 复权因子。
    AdjustedPrice,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReturnOutcome {
    pub status: Status,
    pub basis: ReturnBasis,
    pub value: Option<f64>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub reason: Option<&'static str>,
    pub detail: String,
}

/// 收益口径守卫：价格收益显式标注未复权；总收益/复权价没有序列就 missing，
/// 绝不回退到价格收益。缺失不填 0。
pub fn return_between(
    points: &[IndexPoint],
    basis: ReturnBasis,
    start: &str,
    end: &str,
) -> Result<ReturnOutcome, String> {
    match basis {
        ReturnBasis::TotalReturn => {
            return Ok(ReturnOutcome {
                status: Status::Missing,
                basis,
                value: None,
                start: Some(start.to_string()),
                end: Some(end.to_string()),
                reason: Some(R_NO_TOTAL_RETURN_SERIES),
                detail: "没有分红再投资序列；禁止用价格收益或 ETF 净值替代总收益。".into(),
            });
        }
        ReturnBasis::AdjustedPrice => {
            return Ok(ReturnOutcome {
                status: Status::Missing,
                basis,
                value: None,
                start: Some(start.to_string()),
                end: Some(end.to_string()),
                reason: Some(R_NO_ADJUSTED_PRICE_SERIES),
                detail: "没有分红/除权因子；禁止用未复权价格替代复权价。".into(),
            });
        }
        ReturnBasis::Price => {}
    }
    let start_date = parse_ymd(start)?;
    let end_date = parse_ymd(end)?;
    if start_date > end_date {
        return Err(format!("收益区间起点晚于终点：{start} > {end}"));
    }
    let mut by_date: BTreeMap<NaiveDate, (&str, f64)> = BTreeMap::new();
    for p in points {
        validate_point(p)?;
        let date = parse_ymd(&p.date)?;
        if date >= start_date && date <= end_date {
            by_date.insert(date, (p.date.trim(), p.close));
        }
    }
    if by_date.len() < 2 {
        return Ok(ReturnOutcome {
            status: Status::InsufficientSample,
            basis,
            value: None,
            start: Some(start.to_string()),
            end: Some(end.to_string()),
            reason: Some(R_INSUFFICIENT_PRICE_POINTS),
            detail: format!("区间内有效收盘点 {} 个 < 2，不计算收益。", by_date.len()),
        });
    }
    let first = by_date.values().next().expect("非空");
    let last = by_date.values().next_back().expect("非空");
    Ok(ReturnOutcome {
        status: Status::Available,
        basis,
        value: Some(last.1 / first.1 - 1.0),
        start: Some(first.0.to_string()),
        end: Some(last.0.to_string()),
        reason: None,
        detail: "未复权价格收益（不含分红），只作指数归因；不是 ETF 可交易净收益。".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAR_FIXTURE: &str = r#"[
        {"date":"2026-11-23","open":100,"high":103,"low":99,"close":102,"volume":10,"amount_yi":1.0},
        {"date":"2026-11-27","open":102,"high":105,"low":101,"close":104,"volume":20,"amount_yi":2.0},
        {"date":"2026-11-30","open":104,"high":106,"low":103,"close":105,"volume":30,"amount_yi":3.0},
        {"date":"2026-12-01","open":105,"high":107,"low":104,"close":106,"volume":40},
        {"date":"2026-12-02","open":106,"high":108,"low":105,"close":107,"volume":50,"amount_yi":5.0},
        {"date":"2026-12-03","open":107,"high":110,"low":106,"close":109,"volume":60,"amount_yi":6.0}
    ]"#;

    fn points_fixture() -> Vec<IndexPoint> {
        serde_json::from_str(BAR_FIXTURE).expect("bar fixture 必须可解析")
    }

    fn point(date: &str, close: f64) -> IndexPoint {
        IndexPoint {
            date: date.into(),
            close,
            volume: 1.0,
            ..Default::default()
        }
    }

    fn candidate(
        code: &str,
        scale: Option<f64>,
        turnover: Option<f64>,
        fee: f64,
        tracking: Option<f64>,
        verified: bool,
    ) -> EtfCandidateView {
        EtfCandidateView {
            fund_code: code.into(),
            fund_name: format!("ETF{code}"),
            index_code: "000300".into(),
            scale_yi: scale,
            scale_as_of: scale.map(|_| "2026-09-30".into()),
            turnover_20d_yi: turnover,
            management_fee_pct: fee,
            custody_fee_pct: 0.0,
            tracking_error_annualized: tracking,
            dividend_note: "—".into(),
            source_url: "https://fundf10.eastmoney.com/jbgk_000000.html".into(),
            verified_at: "2026-12-03".into(),
            verified,
        }
    }

    fn row<'a>(index: &'a IndexReadiness, metric: &str) -> &'a MetricRow {
        index
            .rows
            .iter()
            .find(|r| r.metric == metric)
            .unwrap_or_else(|| panic!("缺少矩阵行 {metric}"))
    }

    #[test]
    fn bars_are_lookahead_safe_and_mark_partial_groups() {
        let bars = build_bars(&points_fixture(), BarPeriod::Weekly, "2026-12-02").unwrap();
        assert_eq!(bars.len(), 2);
        assert_eq!(bars[0].label, "2026-W48");
        assert!(bars[0].complete);
        assert_eq!(bars[0].open, 100.0);
        assert_eq!(bars[0].high, 105.0);
        assert_eq!(bars[0].low, 99.0);
        assert_eq!(bars[0].close, 104.0);
        assert_eq!(bars[0].volume, 30.0);
        assert_eq!(bars[0].amount_yi, Some(3.0));
        assert_eq!(bars[0].samples, 2);
        assert_eq!(bars[1].label, "2026-W49");
        assert!(!bars[1].complete, "评估日所在周一律未完成");
        assert_eq!(bars[1].close, 107.0);
        assert_eq!(bars[1].volume, 120.0);
        assert_eq!(bars[1].amount_yi, None, "组内有缺额时不得填 0");
        assert_eq!(bars[1].samples, 3);

        let monthly = build_bars(&points_fixture(), BarPeriod::Monthly, "2026-12-02").unwrap();
        assert_eq!(monthly.len(), 2);
        assert_eq!(monthly[0].label, "2026-11");
        assert!(monthly[0].complete);
        assert_eq!(monthly[0].close, 105.0);
        assert_eq!(monthly[0].amount_yi, Some(6.0));
        assert_eq!(monthly[1].label, "2026-12");
        assert!(!monthly[1].complete);
        assert!(monthly[1].samples > 0);
    }

    #[test]
    fn complete_is_decided_by_period_end_not_last_data_day() {
        let week = [
            point("2026-11-30", 101.0),
            point("2026-12-01", 102.0),
            point("2026-12-02", 103.0),
        ];
        let midweek = build_bars(&week, BarPeriod::Weekly, "2026-12-03").unwrap();
        assert_eq!(midweek.len(), 1);
        assert_eq!(midweek[0].label, "2026-W49");
        assert_eq!(midweek[0].end, "2026-12-02");
        assert!(
            !midweek[0].complete,
            "as_of 周四、数据只到周三：当前周必须 incomplete"
        );

        let at_sunday = build_bars(&week, BarPeriod::Weekly, "2026-12-06").unwrap();
        assert!(
            !at_sunday[0].complete,
            "ISO 周结束日等于 as_of 时仍不完成（必须严格早于）"
        );

        let after_week = build_bars(&week, BarPeriod::Weekly, "2026-12-07").unwrap();
        assert!(
            after_week[0].complete,
            "ISO 周结束日 12-06 严格早于 12-07，前一周应完成"
        );

        let month = [
            point("2026-12-01", 101.0),
            point("2026-12-14", 102.0),
            point("2026-12-31", 103.0),
        ];
        let before_month_end = build_bars(&month, BarPeriod::Monthly, "2026-12-15").unwrap();
        assert_eq!(before_month_end[0].label, "2026-12");
        assert_eq!(before_month_end[0].end, "2026-12-14");
        assert!(
            !before_month_end[0].complete,
            "as_of 月中、数据只到前一天：当前月必须 incomplete"
        );

        let at_month_end = build_bars(&month, BarPeriod::Monthly, "2026-12-31").unwrap();
        assert!(
            at_month_end[0].complete,
            "2026-12-31 为该月最后交易日且数据已覆盖，月末收盘当日应立即完结"
        );

        let oct_month = [
            point("2026-10-08", 100.0),
            point("2026-10-30", 104.0),
        ];
        assert!(
            build_bars(&oct_month, BarPeriod::Monthly, "2026-10-30").unwrap()[0].complete,
            "2026-10 月最后交易日为 10-30（周五），当日收盘即完结"
        );

        let after_month = build_bars(&month, BarPeriod::Monthly, "2027-01-04").unwrap();
        assert!(
            after_month[0].complete,
            "自然月末 12-31 严格早于 2027-01-04，前月应完成"
        );

        let full_week = [
            point("2026-11-30", 101.0),
            point("2026-12-01", 102.0),
            point("2026-12-02", 103.0),
            point("2026-12-03", 104.0),
            point("2026-12-04", 105.0),
        ];
        let at_friday = build_bars(&full_week, BarPeriod::Weekly, "2026-12-04").unwrap();
        assert!(
            at_friday[0].complete,
            "周五收盘且无周末溢出点时，周五当晚即应完结"
        );
        let at_saturday = build_bars(&full_week, BarPeriod::Weekly, "2026-12-05").unwrap();
        assert!(at_saturday[0].complete, "周六复盘本周周线应立即完结");
        let at_sunday = build_bars(&full_week, BarPeriod::Weekly, "2026-12-06").unwrap();
        assert!(at_sunday[0].complete, "周日复盘本周周线应立即完结，不再滞后到下周一");

        // 节前最后交易周（2026-09-28..30，10-01..10-07 休市）周三收盘当日即立即完结
        let pre_holiday_week = [
            point("2026-09-28", 100.0),
            point("2026-09-29", 101.0),
            point("2026-09-30", 102.0),
        ];
        let at_sep30 = build_bars(&pre_holiday_week, BarPeriod::Weekly, "2026-09-30").unwrap();
        assert!(at_sep30[0].complete, "节前最后交易日收盘当日周线即应完结");

        // 无日历覆盖的历史年份（2020）安全退回自然周期结束次日口径
        let hist_week = [
            point("2020-11-30", 100.0),
            point("2020-12-04", 104.0),
        ];
        assert!(
            !build_bars(&hist_week, BarPeriod::Weekly, "2020-12-05").unwrap()[0].complete
        );
        assert!(
            build_bars(&hist_week, BarPeriod::Weekly, "2020-12-07").unwrap()[0].complete
        );

        assert_eq!(
            period_end_date(
                NaiveDate::from_ymd_opt(2026, 12, 2).unwrap(),
                BarPeriod::Weekly
            ),
            NaiveDate::from_ymd_opt(2026, 12, 6).unwrap()
        );
        assert_eq!(
            period_end_date(
                NaiveDate::from_ymd_opt(2026, 12, 14).unwrap(),
                BarPeriod::Monthly
            ),
            NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()
        );
        assert_eq!(
            period_end_date(
                NaiveDate::from_ymd_opt(2028, 2, 10).unwrap(),
                BarPeriod::Monthly
            ),
            NaiveDate::from_ymd_opt(2028, 2, 29).unwrap(),
            "闰年 2 月末必须是 29 日"
        );
    }

    #[test]
    fn macd_ignores_current_incomplete_week_data() {
        let mut completed = Vec::new();
        let first = NaiveDate::from_ymd_opt(2025, 12, 5).unwrap();
        for i in 0..40 {
            let date = first + chrono::Duration::weeks(i);
            completed.push(point(
                &date.format("%Y-%m-%d").to_string(),
                100.0 + i as f64,
            ));
        }
        let baseline = macd(&completed, BarPeriod::Weekly, "2026-09-10").unwrap();
        assert_eq!(baseline.status, Status::Available);
        assert_eq!(baseline.bars_used, 40);

        // 当前周（2026-W37）已有周一到周三数据，但周期结束日 09-13 尚未到。
        let mut with_current = completed.clone();
        for (date, close) in [
            ("2026-09-07", 9_000.0),
            ("2026-09-08", 9_100.0),
            ("2026-09-09", 9_200.0),
        ] {
            with_current.push(point(date, close));
        }
        let bars = build_bars(&with_current, BarPeriod::Weekly, "2026-09-10").unwrap();
        let current = bars.last().expect("当前周 bar");
        assert_eq!(current.label, "2026-W37");
        assert!(!current.complete, "当前周尚未结束，不得完成");

        let guarded = macd(&with_current, BarPeriod::Weekly, "2026-09-10").unwrap();
        assert_eq!(guarded.bars_used, baseline.bars_used);
        assert_eq!(guarded.dif, baseline.dif);
        assert_eq!(guarded.dea, baseline.dea);
        assert_eq!(guarded.hist, baseline.hist);
    }

    #[test]
    fn bars_drop_future_points_and_keep_last_duplicate() {
        let mut points = points_fixture();
        points.push(IndexPoint {
            date: "2026-12-04".into(),
            close: 500.0,
            volume: 1.0,
            ..Default::default()
        });
        points.push(IndexPoint {
            date: "2026-11-27".into(),
            close: 200.0,
            volume: 2.0,
            ..Default::default()
        });
        let bars = build_bars(&points, BarPeriod::Weekly, "2026-12-02").unwrap();
        let w48 = bars.iter().find(|b| b.label == "2026-W48").expect("W48");
        assert_eq!(w48.close, 200.0, "重复日期以后出现的点为准");
        assert!(
            bars.iter().all(|b| b.end.as_str() <= "2026-12-02"),
            "未来点必须被截断"
        );
    }

    #[test]
    fn macd_requires_completed_bars_and_is_zero_when_flat() {
        let mut bars = Vec::new();
        for i in 0..MIN_MACD_BARS {
            bars.push(Bar {
                label: format!("2024-W{:02}", i + 1),
                start: "2024-01-01".into(),
                end: "2024-01-05".into(),
                open: 100.0,
                high: 100.0,
                low: 100.0,
                close: 100.0,
                volume: 1.0,
                amount_yi: Some(1.0),
                complete: true,
                samples: 5,
            });
        }
        let out = macd_from_bars(&bars);
        assert_eq!(out.status, Status::Available);
        assert_eq!(out.bars_used, MIN_MACD_BARS);
        assert_eq!(out.dif, Some(0.0));
        assert_eq!(out.dea, Some(0.0));
        assert_eq!(out.hist, Some(0.0), "真零是事实，不是缺失");

        let short = macd_from_bars(&bars[..MIN_MACD_BARS - 1]);
        assert_eq!(short.status, Status::InsufficientSample);
        assert_eq!(short.reason, Some(R_INSUFFICIENT_COMPLETED_BARS));
        assert_eq!(short.dif, None);
        assert_eq!(short.dea, None);
        assert_eq!(short.hist, None);
    }

    #[test]
    fn macd_ignores_partial_and_future_weeks() {
        let mut points = Vec::new();
        for i in 0..40 {
            let date = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap() + chrono::Duration::weeks(i);
            points.push(IndexPoint {
                date: date.format("%Y-%m-%d").to_string(),
                close: 100.0 + i as f64,
                volume: 1.0,
                ..Default::default()
            });
        }
        let baseline = macd(&points, BarPeriod::Weekly, "2026-10-12").unwrap();
        let mut with_future = points.clone();
        with_future.push(IndexPoint {
            date: "2026-12-31".into(),
            close: 10_000.0,
            volume: 1.0,
            ..Default::default()
        });
        let guarded = macd(&with_future, BarPeriod::Weekly, "2026-10-12").unwrap();
        assert_eq!(baseline.status, Status::Available);
        assert_eq!(baseline.bars_used, guarded.bars_used);
        assert_eq!(baseline.dif, guarded.dif);
        assert_eq!(baseline.dea, guarded.dea);
        assert_eq!(baseline.hist, guarded.hist);
    }

    #[test]
    fn price_return_is_explicit_and_total_return_is_missing() {
        let points = points_fixture();
        let price =
            return_between(&points, ReturnBasis::Price, "2026-11-23", "2026-11-27").unwrap();
        assert_eq!(price.status, Status::Available);
        assert!((price.value.unwrap() - (104.0 / 102.0 - 1.0)).abs() < 1e-12);
        assert!(price.detail.contains("未复权"));
        assert_eq!(price.reason, None);

        let total = return_between(
            &points,
            ReturnBasis::TotalReturn,
            "2026-11-23",
            "2026-11-27",
        )
        .unwrap();
        assert_eq!(total.status, Status::Missing);
        assert_eq!(total.reason, Some(R_NO_TOTAL_RETURN_SERIES));
        assert_eq!(total.value, None);

        let adjusted = return_between(
            &points,
            ReturnBasis::AdjustedPrice,
            "2026-11-23",
            "2026-11-27",
        )
        .unwrap();
        assert_eq!(adjusted.status, Status::Missing);
        assert_eq!(adjusted.reason, Some(R_NO_ADJUSTED_PRICE_SERIES));

        let short =
            return_between(&points, ReturnBasis::Price, "2026-11-23", "2026-11-23").unwrap();
        assert_eq!(short.status, Status::InsufficientSample);
        assert_eq!(short.reason, Some(R_INSUFFICIENT_PRICE_POINTS));
        assert_eq!(short.value, None);
    }

    #[test]
    fn selection_is_deterministic_by_threshold_then_fee_tracking_scale_code() {
        // 均达标（≥10亿且成交达标）：低费率优先于更大规模
        let large_expensive = candidate("512890", Some(312.87), Some(5.0), 0.60, Some(0.02), true);
        let adequate_cheap = candidate("563020", Some(124.48), Some(2.0), 0.20, Some(0.02), true);
        let sel = select_representative(&[large_expensive, adequate_cheap]);
        assert_eq!(sel.status, Status::Available);
        assert_eq!(
            sel.representative.unwrap().fund_code,
            "563020",
            "规模/流动性达标后低费率应压过更高规模的高费率基金"
        );
        assert_eq!(sel.alternatives.len(), 1);

        // 未达标小规模低费率不得压过已达标基金
        let tiny_cheap = candidate("159922", Some(2.0), Some(0.1), 0.05, None, true);
        let adequate_mid = candidate("510500", Some(100.0), Some(10.0), 0.20, None, true);
        let sel = select_representative(&[tiny_cheap, adequate_mid]);
        assert_eq!(
            sel.representative.unwrap().fund_code,
            "510500",
            "未达标候选不得因低费率排在已达标候选之前"
        );

        // 同为达标且同费率：低跟踪误差优先
        let c = candidate("000003", Some(100.0), Some(10.0), 0.20, Some(0.01), true);
        let d = candidate("000004", Some(200.0), Some(10.0), 0.20, Some(0.02), true);
        let sel = select_representative(&[d, c]);
        assert_eq!(
            sel.representative.unwrap().fund_code,
            "000003",
            "同费率低跟踪误差优先"
        );

        // 达标、同费率、误差都缺失：更大规模优先
        let small_ok = candidate("000001", Some(50.0), Some(10.0), 0.20, None, true);
        let big_ok = candidate("000002", Some(150.0), Some(10.0), 0.20, None, true);
        let sel = select_representative(&[small_ok, big_ok]);
        assert_eq!(
            sel.representative.unwrap().fund_code,
            "000002",
            "同费率同误差条件下更大规模优先"
        );

        // 全部打平按代码升序
        let e = candidate("000006", Some(100.0), Some(10.0), 0.20, None, true);
        let f = candidate("000005", Some(100.0), Some(10.0), 0.20, None, true);
        let sel = select_representative(&[e, f]);
        assert_eq!(
            sel.representative.unwrap().fund_code,
            "000005",
            "全部打平按代码升序"
        );
    }

    #[test]
    fn selection_never_invents_and_excludes_unverified() {
        let unverified = candidate("510300", Some(999.0), None, 0.10, None, false);
        let verified = candidate("159919", Some(1.0), None, 0.20, None, true);
        let sel = select_representative(&[unverified, verified]);
        assert_eq!(sel.representative.unwrap().fund_code, "159919");

        let only_unverified = candidate("510300", Some(999.0), None, 0.10, None, false);
        let sel = select_representative(&[only_unverified]);
        assert_eq!(sel.status, Status::Missing);
        assert_eq!(sel.reason, Some(R_NO_VERIFIED_ETF));
        assert!(sel.representative.is_none());

        let no_primary = candidate("510300", None, None, 0.10, None, true);
        let sel = select_representative(&[no_primary]);
        assert_eq!(sel.status, Status::Missing);
        assert_eq!(sel.reason, Some(R_ETF_SCALE_AND_TURNOVER_MISSING));
        assert!(sel.representative.is_none());
        assert_eq!(sel.alternatives.len(), 1, "备选仍展示，只是不选代表");
    }

    #[test]
    fn readiness_covers_six_indices_and_verified_representatives() {
        let matrix = readiness();
        assert_eq!(matrix.rule_version, COMPASS_RULE_VERSION);
        assert_eq!(matrix.evidence_schema, EVIDENCE_SCHEMA);
        assert!(!matrix.index_code_verification.is_empty());
        assert!(matrix.index_code_verification.contains("H30269"));
        assert_eq!(matrix.indices.len(), 6);
        assert!(!matrix.gaps.is_empty());
        assert!(matrix
            .gaps
            .iter()
            .any(|g| g.contains("index_total_return:NO_TOTAL_RETURN_SERIES")));
        let expected = [
            ("000300", "510300"),
            ("000016", "510050"),
            ("000905", "510500"),
            ("399006", "159915"),
            ("000688", "588000"),
            ("H30269", "563020"),
        ];
        for (code, rep) in expected {
            let index = matrix
                .indices
                .iter()
                .find(|i| i.index_code == code)
                .unwrap_or_else(|| panic!("缺少指数 {code}"));
            let selection = &index.selection;
            assert_eq!(selection.status, Status::Available, "{code}");
            assert_eq!(
                selection.representative.as_ref().unwrap().fund_code,
                rep,
                "{code} 代表 ETF"
            );
            assert!(!index.evidence_index_name.is_empty());
            assert!(!selection.alternatives.is_empty(), "{code} 应展示备选");
        }
        let h30269 = matrix
            .indices
            .iter()
            .find(|i| i.index_code == "H30269")
            .unwrap();
        assert!(h30269
            .selection
            .alternatives
            .iter()
            .any(|c| c.fund_code == "512890"));
        assert!(h30269
            .selection
            .alternatives
            .iter()
            .any(|c| c.fund_code == "159547"));
    }

    #[test]
    fn readiness_rows_have_required_fields_and_reason_semantics() {
        let matrix = readiness();
        let required = [
            "index_close_price",
            "index_total_return",
            "index_adjusted_price",
            "index_pe",
            "index_pb",
            "index_dividend_yield",
            "index_erp",
            "index_dy_spread",
            "index_pe_percentile",
            "index_pb_percentile",
            "price_percentile",
            "ma200",
            "macd_weekly",
            "macd_monthly",
            "volume_percentile",
            "etf_close_price",
            "etf_adjusted_price",
            "etf_total_return",
            "etf_tradable_return_net",
            "etf_premium_discount",
            "etf_tracking_deviation",
            "etf_tracking_error",
            "etf_fee",
            "etf_scale",
            "etf_liquidity_20d",
            "etf_shares_outstanding",
            "etf_net_subscription",
            "margin_market_balance",
            "margin_pct_float",
            "ah_premium",
            "ah_premium_pct",
            "valuation_scissors",
            "margin_etf_balance",
            "index_weighted_roe",
            "index_earnings_growth",
            "index_payout_ratio",
            "market_advance_decline",
            "market_pct_above_ma200",
        ];
        for index in &matrix.indices {
            let mut seen = BTreeSet::new();
            for row in &index.rows {
                assert!(seen.insert(row.metric), "{} 行重复", row.metric);
                for (label, value) in [
                    ("source", row.source),
                    ("dataset", row.dataset),
                    ("field", row.field),
                    ("cadence", row.cadence),
                    ("license", row.license),
                    ("fallback", row.fallback),
                    ("sample_window", row.sample_window),
                ] {
                    assert!(!value.trim().is_empty(), "{} {label} 为空", row.metric);
                }
                assert_ne!(row.missing_reason, Some("UNSET"), "{} 未填原因", row.metric);
                match row.availability {
                    Status::Available | Status::Stale => {
                        assert!(row.missing_reason.is_none(), "{} 可用却有原因", row.metric);
                    }
                    Status::Missing | Status::InsufficientSample | Status::NotApplicable => {
                        assert!(
                            row.missing_reason.is_some_and(|r| !r.trim().is_empty()),
                            "{} 缺失/不足/不适用必须有原因",
                            row.metric
                        );
                    }
                }
            }
            for metric in required {
                assert!(
                    index.rows.iter().any(|r| r.metric == metric),
                    "{} 缺少 {metric}",
                    index.index_code
                );
            }
        }
    }

    #[test]
    fn missing_metrics_are_explicit_and_never_filled() {
        let matrix = readiness();
        for index in &matrix.indices {
            assert_eq!(
                row(index, "index_total_return").reason_code(),
                R_NO_TOTAL_RETURN_SERIES
            );
            assert_eq!(row(index, "index_pb").availability, Status::Available);
            assert_eq!(
                row(index, "etf_tradable_return_net").reason_code(),
                R_NO_FEE_TAX_EXECUTION_MODEL
            );
            assert_eq!(row(index, "etf_liquidity_20d").availability, Status::Available);
            assert_eq!(
                row(index, "etf_shares_outstanding").reason_code(),
                R_NO_ETF_SHARE_SERIES
            );
            assert_eq!(
                row(index, "etf_net_subscription").reason_code(),
                R_NO_ETF_FLOW_SERIES
            );
            assert_eq!(
                row(index, "margin_etf_balance").reason_code(),
                R_NO_ETF_MARGIN_SERIES
            );
            for metric in [
                "index_weighted_roe",
                "index_earnings_growth",
                "index_payout_ratio",
                "market_pct_above_ma200",
            ] {
                assert_eq!(row(index, metric).availability, Status::Missing);
            }
        }
        assert_eq!(matrix.unavailable_metrics.len(), 6);
    }

    #[test]
    fn index_specific_gaps_are_encoded() {
        let matrix = readiness();
        let chinext = matrix
            .indices
            .iter()
            .find(|i| i.index_code == "399006")
            .unwrap();
        assert_eq!(row(chinext, "index_pe").availability, Status::Available);
        assert_eq!(row(chinext, "index_pb").availability, Status::Available);
        assert_eq!(row(chinext, "index_dividend_yield").availability, Status::Available);

        let star = matrix
            .indices
            .iter()
            .find(|i| i.index_code == "000688")
            .unwrap();
        assert_eq!(
            row(star, "price_percentile").availability,
            Status::InsufficientSample
        );
        assert_eq!(
            row(star, "price_percentile").missing_reason,
            Some(R_HISTORY_UNDER_10Y)
        );
        assert_eq!(
            row(star, "index_pe_percentile").availability,
            Status::Available,
            "PE 分位是 5 年窗口，7 年历史足够"
        );

        let lowvol = matrix
            .indices
            .iter()
            .find(|i| i.index_code == "H30269")
            .unwrap();
        assert_eq!(
            row(lowvol, "index_close_price").fallback,
            "none：新浪/腾讯不支持 H30269（已实测）"
        );
        assert!(row(lowvol, "index_close_price")
            .detail
            .contains("新浪/腾讯"));
        assert_eq!(row(lowvol, "index_pe").availability, Status::Available);
        assert_eq!(row(lowvol, "index_pe").pipeline, Pipeline::SourceReady);
    }

    #[test]
    fn tradable_basis_separates_index_and_etf() {
        let matrix = readiness();
        for index in &matrix.indices {
            assert_eq!(
                row(index, "index_close_price").tradable_basis,
                TradableBasis::IndexAttribution
            );
            assert_eq!(
                row(index, "index_total_return").tradable_basis,
                TradableBasis::Unavailable
            );
            assert_eq!(
                row(index, "etf_close_price").tradable_basis,
                TradableBasis::EtfPrice
            );
            assert_eq!(
                row(index, "etf_premium_discount").tradable_basis,
                TradableBasis::EtfProduct
            );
        }
    }

    #[test]
    fn evidence_parser_rejects_bad_fixtures() {
        let good = r#"{
            "schema":"shisui-compass-evidence/1",
            "checked_at":"2026-12-03",
            "scale_as_of":"2026-09-30",
            "source":"fixture",
            "license":"fixture",
            "index_code_verification":"fixture",
            "indices":[{
                "index_code":"000300","index_name":"沪深300指数",
                "candidates":[{
                    "fund_code":"510300","fund_name":"ETF",
                    "scale_yi":1.0,"management_fee_pct":0.15,"custody_fee_pct":0.05,
                    "dividend_note":"—","source_url":"https://example.com",
                    "verified_at":"2026-12-03","verified":true
                }]
            }]
        }"#;
        assert!(parse_evidence(good).is_ok());

        let bad_schema = good.replace("shisui-compass-evidence/1", "other/1");
        assert!(parse_evidence(&bad_schema).is_err());

        let zero_scale = good.replace("\"scale_yi\":1.0", "\"scale_yi\":0.0");
        assert!(parse_evidence(&zero_scale).is_err());

        let bad_code = good.replace("\"fund_code\":\"510300\"", "\"fund_code\":\"51030\"");
        assert!(parse_evidence(&bad_code).is_err());

        let duplicate = r#"{
            "schema":"shisui-compass-evidence/1",
            "checked_at":"2026-12-03",
            "scale_as_of":"2026-09-30",
            "source":"fixture",
            "license":"fixture",
            "index_code_verification":"fixture",
            "indices":[
                {"index_code":"000300","index_name":"沪深300指数","candidates":[{
                    "fund_code":"510300","fund_name":"ETF",
                    "scale_yi":1.0,"management_fee_pct":0.15,"custody_fee_pct":0.05,
                    "dividend_note":"—","source_url":"https://example.com",
                    "verified_at":"2026-12-03","verified":true
                }]},
                {"index_code":"000301","index_name":"另一指数","candidates":[{
                    "fund_code":"510300","fund_name":"ETF",
                    "scale_yi":2.0,"management_fee_pct":0.15,"custody_fee_pct":0.05,
                    "dividend_note":"—","source_url":"https://example.com",
                    "verified_at":"2026-12-03","verified":true
                }]}
            ]
        }"#;
        assert!(parse_evidence(duplicate).is_err());
    }

    impl MetricRow {
        fn reason_code(&self) -> &'static str {
            self.missing_reason.unwrap_or("")
        }
    }
}
