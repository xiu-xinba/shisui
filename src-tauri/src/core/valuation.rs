//! 价值研判模块（1.2.13）：规则化市场观察，桌面与 `--report` 共用，JS 只展示不复算。
//!
//! 设计约束（对应任务书第一阶段）：
//! - 输入为「固定时点的数据快照」所需原始序列；输出**规则版本、评估日、观察对象、
//!   事实数值、状态、原因码与来源**，全部可序列化、可复现。
//! - 状态至少区分：`available`（可用）/ `stale`（过期）/ `missing`（缺失）/
//!   `insufficient_sample`（样本不足）/ `not_applicable`（不适用）。
//!   **真零与缺失分开**：数值为 0 是事实（`value=0`），缺失一律 `null`。
//! - PE 分位：同指数、同口径的有限正 PE；窗口=近 5 个自然年（实验参数）、
//!   只用评估日前可得历史、样本 ≥500；并列用 `(低于当前 + 0.5×等于当前)/样本数`。
//!   ≤30% 历史低位、≥70% 历史高位、中间历史中段；展示实际窗口与样本数。
//!   点位分位只作价格背景，不充当估值证据。
//! - 股息率差 / 盈利收益率差：同标的、同币种、同口径、**同一有效日期**（取最近
//!   共同日期并标注）；不得冒充当日；历史不足只给数值不给分位。
//! - 估值未知就写未知；情绪/量能/技术观察各自独立、可并存；冲突时两条事实都保留。
//! - 本模块不输出加减仓、仓位比例或交易指令。
//!
//! 来源分类约定（登记在 docs/rules/market-review-rules.md）：
//! - `book:lidaxiao` —— 李大霄《投资战略（第三版）》（引用页码，不含原文）
//! - `proxy:etf-agent` —— 以代理指标近似书中框架的工程实现
//! - `exp:shisui` —— 拾穗实验参数（窗口/阈值/聚合方式，可被后续核验推翻）

use chrono::{Datelike, NaiveDate, NaiveTime};
use serde::Serialize;
use std::collections::BTreeMap;

/// 规则版本：任何结论都必须带它，前端/日报/AI 摘要共用。
pub const RULE_VERSION: &str = "shisui-market-review/1";

// ---- 拾穗实验参数（全部登记在规则文档，调整需改文档并过测试） ----
/// PE 分位窗口：近 5 个自然年。
pub const PE_WINDOW_YEARS: i64 = 5;
/// PE 分位最小样本：≥500 个有效交易日。
pub const PE_MIN_SAMPLES: usize = 500;
/// 低位/高位阈值（原书口径：钻石底=估值低位区、地球顶=估值高位区）。
pub const BAND_LOW: f64 = 0.30;
pub const BAND_HIGH: f64 = 0.70;
/// 数据「过期」判定：序列截至日早于评估日 6 个日历日（跨长假）视为过期（实验参数）。
pub const STALE_AFTER_DAYS: i64 = 6;
/// 价差历史分位的最小共同日期样本（约 1 年交易日；不足只给数值）。
pub const SPREAD_MIN_HISTORY_FOR_PCT: usize = 250;
/// 数值合理域（防单位误填）：PE [0.01,10000]、股息率 (0,50]、国债 (0,50]。
/// PE 下限同时挡住 0 与极小正值参与 100/PE（避免派生值溢出/失真）。
pub const PE_MIN: f64 = 0.01;
pub const PE_MAX: f64 = 10_000.0;
pub const YIELD_MAX: f64 = 50.0;
/// 派生价差的合理上限（百分点）；超出视为输入/派生异常，不进入当期或历史。
pub const SPREAD_DERIVED_MAX: f64 = 1_000.0;

/// 观察状态。真零是事实（value="0"），缺失一律 null + 状态说明。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Available,
    Stale,
    Missing,
    InsufficientSample,
    NotApplicable,
}

/// 单条市场观察。
#[derive(Clone, Debug, Serialize, serde::Deserialize)]
pub struct Observation {
    /// 稳定键（前端/测试定位用），如 `pe:000300`、`spread:dividend`。
    pub key: String,
    /// 展示文案（事实，不含指令）。
    pub label: String,
    /// 可用性状态。
    pub status: Status,
    /// 事实数值（含单位；缺失为 None，真零为 Some("0…")）。
    pub value: Option<String>,
    /// 数据截至日（YYYY-MM-DD；价差=最近共同日期）。
    pub as_of: Option<String>,
    /// 分档（仅 PE：历史低位/中段/高位；过期或样本不足时为 None）。
    pub band: Option<String>,
    /// 口径说明（窗口、样本数、来源与参数）。
    pub detail: String,
    /// 来源分类：book:lidaxiao / proxy:etf-agent / exp:shisui。
    pub source: String,
    /// 原因码（见 docs/rules/market-review-rules.md 原因码表）。
    pub reason: String,
}

/// 单个指数的 PE 分位评估结果。
#[derive(Clone, Debug, Serialize, serde::Deserialize)]
pub struct PeAssess {
    pub index_code: String,
    pub name: String,
    pub status: Status,
    /// 最新有效 PE（真零/无效过滤后为 None）。
    pub pe: Option<f64>,
    /// 分位（0..1；样本不足或序列为空时 None）。
    pub pct: Option<f64>,
    /// 历史低位/历史中段/历史高位（仅 status=Available 时有值）。
    pub band: Option<String>,
    pub sample: usize,
    pub window_start: Option<String>,
    pub window_end: Option<String>,
    /// 序列最后一日（已完成交易日）。
    pub as_of: Option<String>,
    pub reason: String,
    /// 口径说明（窗口、样本、点位背景）。
    pub detail: String,
}

/// 价差评估结果（股息率差 / 盈利收益率差）。
#[derive(Clone, Debug, Serialize, serde::Deserialize)]
pub struct SpreadAssess {
    pub status: Status,
    /// 价差（百分点；缺失为 None）。
    pub value: Option<f64>,
    /// 最近共同候选日期（YYYY-MM-DD），绝不冒充评估当日。
    pub as_of: Option<String>,
    /// 共同日期历史样本数。
    pub history_len: usize,
    /// 历史分位（历史不足 SPREAD_MIN_HISTORY_FOR_PCT 时为 None）。
    pub pct: Option<f64>,
    /// B3：最新共同候选日冲突时，较早的合法价差单列为历史参考。
    #[serde(default)]
    pub history_value: Option<f64>,
    #[serde(default)]
    pub history_as_of: Option<String>,
    pub reason: String,
    pub detail: String,
}

/// 市场观察汇总：快照 → 桌面 UI / 日报 / AI 摘要共用同一份结构。
#[derive(Clone, Debug, Serialize, serde::Deserialize)]
pub struct MarketReview {
    pub rule_version: String,
    /// 评估日（本地日期；数据只用 ≤ 该日的历史）。
    pub eval_date: String,
    /// PE 分位（每指数各算各的）。
    pub pe: Vec<PeAssess>,
    /// 股息率差（股息率 − 国债，同日）。
    pub dividend_spread: SpreadAssess,
    /// 盈利收益率差（1/PE − 国债，同日；沪深300）。
    pub earnings_spread: SpreadAssess,
    /// 情绪 / 量能 / 结构 / 杠杆 / 风向标观察。
    pub market: Vec<Observation>,
    /// 估值与情绪并存冲突（两条事实都保留时的说明）。
    pub conflicts: Vec<String>,
    /// 情绪与量能组成的事实徽标（不含估值断言）。
    pub badge: String,
    /// 事实摘要（不含加减仓/仓位比例）。
    pub summary: String,
    /// Tier 2 巴菲特指数结构预留。
    #[serde(default)]
    pub buffett_index: Option<crate::core::compass::analysis::BuffettIndexReserve>,
    /// Tier 2 资金供需结构预留。
    #[serde(default)]
    pub supply_demand: Option<crate::core::compass::analysis::SupplyDemandReserve>,
    /// 恒生 AH 股溢价近 5 年历史分位（0..1，样本不足 250 日为 None）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ah_premium_pct: Option<f64>,
}

impl MarketReview {
    pub fn apply_ah_premium_pct(&mut self, pct: Option<f64>) {
        let Some(p) = pct.filter(|v| v.is_finite() && (0.0..=1.0).contains(v)) else {
            self.ah_premium_pct = None;
            return;
        };
        self.ah_premium_pct = Some(p);
        if let Some(obs) = self
            .market
            .iter_mut()
            .find(|o| o.key == "macro:ah_premium" && o.status == Status::Available)
        {
            obs.detail = format!(
                "恒生沪深港通 AH 股溢价指数（HSAHP）当日收盘观测（近 5 年历史分位 {:.1}%）。",
                p * 100.0
            );
        }
    }
}

impl Default for MarketReview {
    fn default() -> Self {
        MarketReview {
            rule_version: RULE_VERSION.to_string(),
            eval_date: String::new(),
            pe: Vec::new(),
            dividend_spread: empty_spread("SPREAD_INPUT_MISSING"),
            earnings_spread: empty_spread("SPREAD_INPUT_MISSING"),
            market: Vec::new(),
            conflicts: Vec::new(),
            badge: "证据模块未运行".into(),
            summary: "价值研判模块未运行，本快照无市场观察。".into(),
            buffett_index: None,
            supply_demand: None,
            ah_premium_pct: None,
        }
    }
}

fn empty_spread(reason: &'static str) -> SpreadAssess {
    SpreadAssess {
        status: Status::Missing,
        value: None,
        as_of: None,
        history_len: 0,
        pct: None,
        history_value: None,
        history_as_of: None,
        reason: reason.to_string(),
        detail: "缺少输入序列，无法计算。".into(),
    }
}

// ---------- 日期与序列工具 ----------

/// 把数据源常见日期统一成 YYYY-MM-DD；无法识别返回 None（不用垃圾日期）。
/// 支持 20261118、2026-11-18、2026-11-18 00:00:00、2026-11-18T00:00:00。
/// 严格：拒绝尾随垃圾（2026-11-18Tgarbage）、分散数字（xx2026oo11zz18）、
/// 非法日历日与未来值由调用方按评估日过滤。
pub fn parse_ymd(raw: &str) -> Option<NaiveDate> {
    let s = raw.trim();
    if s.len() >= 10 && s.as_bytes().get(4) == Some(&b'-') && s.is_char_boundary(10) {
        let head = &s[..10];
        if let Ok(d) = NaiveDate::parse_from_str(head, "%Y-%m-%d") {
            let rest = &s[10..];
            if rest.is_empty() {
                return Some(d);
            }
            // 只允许完整时间：空格/T + HH:MM 或 HH:MM:SS（可带小数秒）。
            let time_part = if let Some(x) = rest.strip_prefix('T') {
                x
            } else {
                rest.strip_prefix(' ')?
            };
            if time_part.is_empty() {
                return None;
            }
            let ok = NaiveTime::parse_from_str(time_part, "%H:%M").is_ok()
                || NaiveTime::parse_from_str(time_part, "%H:%M:%S").is_ok()
                || NaiveTime::parse_from_str(time_part, "%H:%M:%S%.f").is_ok();
            return if ok { Some(d) } else { None };
        }
        return None;
    }
    // 连续 8 位数字：必须是前后都不是数字的独立 8 位串（允许尾随中文注释）。
    let bytes = s.as_bytes();
    if bytes.len() >= 8 {
        for i in 0..=bytes.len() - 8 {
            let window = &bytes[i..i + 8];
            if !window.iter().all(|b| b.is_ascii_digit()) {
                continue;
            }
            let before_ok = i == 0 || !bytes[i - 1].is_ascii_digit();
            let after_ok = i + 8 == bytes.len() || !bytes[i + 8].is_ascii_digit();
            if before_ok && after_ok {
                if let Ok(d) = NaiveDate::parse_from_str(&s[i..i + 8], "%Y%m%d") {
                    return Some(d);
                }
            }
        }
    }
    None
}

fn ymd(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// 评估日 − N 个自然年（2-29 折 2-28）。
fn shift_years(d: NaiveDate, years: i64) -> NaiveDate {
    let y = d.year() - years as i32;
    let m = d.month();
    let day = d.day().min(days_in_month(y, m));
    NaiveDate::from_ymd_opt(y, m, day).unwrap_or(d)
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 31,
    }
}

/// 并列处理分位：(低于当前 + 0.5×等于当前) / 样本数。
pub fn percentile_rank(samples: &[f64], x: f64) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let below = samples.iter().filter(|&&v| v < x).count() as f64;
    let equal = samples.iter().filter(|&&v| v == x).count() as f64;
    (below + 0.5 * equal) / samples.len() as f64
}

/// 序列清洗结果：有效升序行、剔除统计与同日冲突日期。
struct Sanitized {
    rows: Vec<(NaiveDate, f64)>,
    dropped_date: usize,
    dropped_value: usize,
    /// 同日出现两个不同值（冲突）：这些日期整体剔除，不按输入顺序/最大值挑选。
    conflict_dates: Vec<NaiveDate>,
    /// 所有可解析且 ≤ 评估日的候选日期（无论数值是否在域内）。
    candidate_dates: std::collections::BTreeSet<NaiveDate>,
    /// 最近一个「有有效值或冲突」的日期：下一日域外值不能把前一日冲突掩盖掉。
    latest_evidence: Option<NaiveDate>,
}

impl Sanitized {
    fn dropped_dates(&self) -> usize {
        self.dropped_date
    }
}

/// 过滤无效行：日期可解析（真日历）、日期 ≤ 评估日、数值有限且在 [lo,hi]
/// （lo_inclusive=true 时 lo 可取，用于股息率真零；false 时 lo 排除，用于 PE）。
/// 同日完全重复 → 去重；同日冲突值 → 整个日期剔除并记录（A5：不按顺序/最大值/随机选）。
fn sanitize_series(
    raw: &[(String, f64)],
    eval: NaiveDate,
    lo: f64,
    hi: f64,
    lo_inclusive: bool,
) -> Sanitized {
    let mut bad_date = 0usize;
    let mut bad_value = 0usize;
    let mut future = 0usize;
    let mut seen: BTreeMap<NaiveDate, f64> = BTreeMap::new();
    let mut conflict: std::collections::BTreeSet<NaiveDate> = std::collections::BTreeSet::new();
    let mut candidate_dates: std::collections::BTreeSet<NaiveDate> = std::collections::BTreeSet::new();
    let mut latest_evidence: Option<NaiveDate> = None;
    for (d, v) in raw {
        let Some(date) = parse_ymd(d) else {
            bad_date += 1;
            continue;
        };
        if date > eval {
            future += 1;
            continue;
        }
        let in_range = if lo_inclusive {
            v.is_finite() && *v >= lo && *v <= hi
        } else {
            v.is_finite() && *v > lo && *v <= hi
        };
        candidate_dates.insert(date);
        if !in_range {
            bad_value += 1;
            continue;
        }
        latest_evidence = Some(latest_evidence.map_or(date, |d| d.max(date)));
        match seen.get(&date) {
            Some(prev) if (*prev - *v).abs() < 1e-9 => {} // 数值等价重复：去重
            Some(_) => {
                conflict.insert(date); // 冲突：剔除该日期，两条值都不采用
                latest_evidence = Some(latest_evidence.map_or(date, |d| d.max(date)));
            }
            None => {
                seen.insert(date, *v);
            }
        }
    }
    for d in &conflict {
        seen.remove(d);
    }
    Sanitized {
        rows: seen.into_iter().collect(),
        dropped_date: bad_date + future,
        dropped_value: bad_value,
        conflict_dates: conflict.into_iter().collect(),
        candidate_dates,
        latest_evidence,
    }
}

// ---------- PE 分位 ----------

/// 单指数 PE 分位（规则 MR-PE-01，见 docs/rules/market-review-rules.md）。
///
/// `raw`：该指数的 PE 历史序列（日期任意常见格式，值=PE）。
/// 只统计：日期 ≤ 评估日、有限正 PE、在合理域内；窗口=近 [`PE_WINDOW_YEARS`]
/// 自然年；样本 < [`PE_MIN_SAMPLES`] → `insufficient_sample`（未知）；
/// 序列截至早于评估日 [`STALE_AFTER_DAYS`] 天 → `stale`（给数值但不出分档）。
pub fn pe_assess(
    index_code: &str,
    name: &str,
    raw: Option<&[(String, f64)]>,
    eval: NaiveDate,
) -> PeAssess {
    let mut base = PeAssess {
        index_code: index_code.into(),
        name: name.into(),
        status: Status::Missing,
        pe: None,
        pct: None,
        band: None,
        sample: 0,
        window_start: Some(ymd(shift_years(eval, PE_WINDOW_YEARS))),
        window_end: Some(ymd(eval)),
        as_of: None,
        reason: "PE_FETCH_FAILED".to_string(),
        detail: "供应商单项拉取失败，该指数估值缺失（不能用价格分位补估值）。".to_string(),
    };
    let Some(raw) = raw else {
        return base;
    };
    let san = sanitize_series(raw, eval, PE_MIN, PE_MAX, false);
    let all = &san.rows;
    let window_start = shift_years(eval, PE_WINDOW_YEARS);
    let windowed: Vec<&(NaiveDate, f64)> = all
        .iter()
        .filter(|(d, _)| *d >= window_start)
        .collect();
    let as_of = all.last().map(|(d, _)| ymd(*d));
    base.sample = windowed.len();
    base.as_of = as_of.clone();
    if all.is_empty() {
        return PeAssess {
            reason: if san.dropped_value + san.dropped_dates() > 0 {
                "PE_SERIES_EMPTY_AFTER_FILTER".to_string()
            } else {
                "PE_SERIES_EMPTY".to_string()
            },
            detail: format!(
                "序列为空（无效日期 {} 行、无效数值 {} 行、同日冲突 {} 个日期被剔除）；估值未知。",
                san.dropped_dates(),
                san.dropped_value,
                san.conflict_dates.len()
            ),
            ..base
        };
    }
    if windowed.len() < PE_MIN_SAMPLES {
        return PeAssess {
            status: Status::InsufficientSample,
            reason: "PE_SAMPLE_INSUFFICIENT".to_string(),
            detail: format!(
                "近 {} 个自然年窗口内有效样本 {}（需 ≥{}），估值未知。",
                PE_WINDOW_YEARS,
                windowed.len(),
                PE_MIN_SAMPLES
            ),
            ..base
        };
    }
    let last_date = all.last().unwrap().0;
    let last_pe = all.last().unwrap().1;
    let status = if (eval - last_date).num_days() > STALE_AFTER_DAYS {
        Status::Stale
    } else {
        Status::Available
    };
    let samples: Vec<f64> = windowed.iter().map(|(_, v)| *v).collect();
    let pct = percentile_rank(&samples, last_pe);
    // 分档只在「可用」时给出；过期/样本不足一律未知（旧缓存不得生成有效估值）。
    let band = if status == Status::Available {
        Some(pe_band(pct).to_string())
    } else {
        None
    };
    let mut out = PeAssess {
        status,
        pe: Some(last_pe),
        pct: Some(pct),
        band,
        sample: windowed.len(),
        as_of,
        reason: "OK".to_string(),
        detail: format!(
            "窗口 {}…{}，有效样本 {}；并列按「低于 + 0.5×等于」计。",
            ymd(window_start),
            ymd(eval),
            windowed.len()
        ),
        ..base
    };
    if status == Status::Stale {
        out.reason = "DATA_STALE".to_string();
        out.detail = format!("序列截至 {}，超过 {} 天未更新：只展示数值，不出分档（旧缓存不生成有效估值）。", out.as_of.clone().unwrap_or_default(), STALE_AFTER_DAYS);
    }
    // A5：同日冲突值——整个日期剔除，不按顺序/最大值/随机挑选；
    // 最新“有证据”的日期被冲突污染时，本期不出分档（此前可靠值仅作历史参考）。
    // 关键：latest_evidence 不受“下一日域外值”影响——域外行不能把前一日的
    // 冲突掩盖成正常结论。
    let latest_candidate = san.candidate_dates.iter().next_back().copied();
    if !san.conflict_dates.is_empty() || latest_candidate > san.latest_evidence {
        let list: Vec<String> = san
            .conflict_dates
            .iter()
            .map(|d| ymd(*d))
            .collect();
        let newest_conflicted = san
            .latest_evidence
            .map(|d| san.conflict_dates.contains(&d))
            .unwrap_or(false);
        let latest_invalid = latest_candidate > san.latest_evidence;
        let historical = format!(
            "较早有效值 {:.2}（{}）仅作历史参考",
            last_pe,
            ymd(last_date)
        );
        let tail = if newest_conflicted {
            format!("最新有证据日期被冲突污染，本期不出分档（估值未知）；{historical}。")
        } else if latest_invalid {
            format!(
                "最新候选日 {} 无有效 PE（域外/坏值），本期不出分档；{historical}。",
                latest_candidate.map(ymd).unwrap_or_default()
            )
        } else {
            String::new()
        };
        out.detail = format!(
            "{} 同日冲突值 {} 个（{}）：这些日期已剔除，不按顺序/最大值挑选。{}",
            out.detail,
            san.conflict_dates.len(),
            list.join("、"),
            tail
        );
        if newest_conflicted || latest_invalid {
            out.status = Status::Missing;
            out.reason = if newest_conflicted {
                "PE_VALUE_CONFLICT".to_string()
            } else {
                "PE_LATEST_INVALID".to_string()
            };
            out.pe = None;
            out.pct = None;
            out.band = None;
        }
    }
    out
}


/// 估值剪刀差的完整评估（供数据层保持 `ValuationScissorsInfo` 结构不变）。
#[derive(Clone, Debug, PartialEq)]
pub struct ValuationScissorsAssessment {
    pub core_pe: f64,
    pub style_pe: f64,
    pub spread: f64,
    pub as_of: String,
}

/// 估值剪刀差（中证500 PE - 沪深300 PE）的唯一生产判定入口。
/// 复用 `pe_assess` 的日期过滤、同日冲突剔除、最新无效值拒用、样本与过期规则；
/// 两个指数必须同为 `Available`、都有有限 `pe`，且 `as_of` 非空且相同，否则保持缺失。
pub fn valuation_scissors_detail_from_series(
    core_series: Option<&[(String, f64)]>,
    style_series: Option<&[(String, f64)]>,
    eval: NaiveDate,
) -> Option<ValuationScissorsAssessment> {
    let core = pe_assess("000300", "沪深300", core_series, eval);
    let style = pe_assess("000905", "中证500", style_series, eval);
    if core.status != Status::Available || style.status != Status::Available {
        return None;
    }
    let core_pe = core.pe?;
    let style_pe = style.pe?;
    if !core_pe.is_finite() || !style_pe.is_finite() {
        return None;
    }
    let (Some(core_as_of), Some(style_as_of)) = (core.as_of.as_deref(), style.as_of.as_deref())
    else {
        return None;
    };
    if core_as_of.is_empty() || core_as_of != style_as_of {
        return None;
    }
    Some(ValuationScissorsAssessment {
        core_pe,
        style_pe,
        spread: style_pe - core_pe,
        as_of: core_as_of.to_string(),
    })
}

/// 仅需 (spread, as_of) 的调用方（ReviewInput/诊断）。
pub fn valuation_scissors_from_series(
    core_series: Option<&[(String, f64)]>,
    style_series: Option<&[(String, f64)]>,
    eval: NaiveDate,
) -> Option<(f64, String)> {
    valuation_scissors_detail_from_series(core_series, style_series, eval)
        .map(|s| (s.spread, s.as_of))
}

pub fn pe_band(pct: f64) -> &'static str {
    if pct <= BAND_LOW {
        "历史低位"
    } else if pct >= BAND_HIGH {
        "历史高位"
    } else {
        "历史中段"
    }
}

// ---------- 价差 ----------

/// 同日交集：把两列序列按 YYYY-MM-DD 对齐，返回共同日期（升序）上的 (a, b)。
fn common_dates(
    a: &[(NaiveDate, f64)],
    b: &[(NaiveDate, f64)],
) -> Vec<(NaiveDate, f64, f64)> {
    let map: BTreeMap<NaiveDate, f64> = b.iter().cloned().collect();
    a.iter()
        .filter_map(|(d, va)| map.get(d).map(|vb| (*d, *va, *vb)))
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn spread_assess(
    raw_a: &[(String, f64)],
    raw_b: &[(String, f64)],
    eval: NaiveDate,
    combine: impl Fn(f64, f64) -> f64,
    a_min: f64,
    a_min_inclusive: bool,
    value_max: f64,
    reason_empty: &'static str,
    value_label: &str,
) -> SpreadAssess {
    // 股息率允许真零（0 是事实）；PE 不允许 0/极小正值参与 100/PE。
    let sa = sanitize_series(raw_a, eval, a_min, value_max, a_min_inclusive);
    let sb = sanitize_series(raw_b, eval, 0.0, YIELD_MAX, false);
    let (a, drop_a_date, drop_a_value) = (&sa.rows, sa.dropped_dates(), sa.dropped_value);
    let (b, drop_b_date, drop_b_value) = (&sb.rows, sb.dropped_dates(), sb.dropped_value);
    if a.is_empty() || b.is_empty() {
        // 同日冲突可能把某一列全部剔除；此时必须保留“冲突”语义，不能退化成输入缺失。
        if !sa.conflict_dates.is_empty() || !sb.conflict_dates.is_empty() {
            return SpreadAssess {
                reason: "SPREAD_DATE_CONFLICT".to_string(),
                detail: "最新共同候选日存在冲突值，本期价差不可用；不得按最后一条取值。".into(),
                ..empty_spread("SPREAD_DATE_CONFLICT")
            };
        }
        // 「空序列」与「域外数值被过滤」分别说明，原因可辨（真零/单位误填 ≠ 缺失）。
        let mut parts: Vec<String> = Vec::new();
        if drop_a_date + drop_b_date > 0 {
            parts.push(format!(
                "无效/未来日期 a/b={}/{}",
                drop_a_date, drop_b_date
            ));
        }
        if drop_a_value + drop_b_value > 0 {
            parts.push(format!(
                "域外数值 a/b={}/{}",
                drop_a_value, drop_b_value
            ));
        }
        let detail = if parts.is_empty() {
            "输入序列为空（数据源未提供有效数据）。".to_string()
        } else {
            format!("输入序列为空或过滤后为空（{}）。", parts.join("；"))
        };
        return SpreadAssess {
            reason: reason_empty.to_string(),
            detail,
            ..empty_spread(reason_empty)
        };
    }
    let pairs = common_dates(a, b);
    if pairs.is_empty() {
        let conflict_erased_common = sa
            .candidate_dates
            .intersection(&sb.candidate_dates)
            .any(|d| sa.conflict_dates.contains(d) || sb.conflict_dates.contains(d));
        if conflict_erased_common {
            return SpreadAssess {
                reason: "SPREAD_DATE_CONFLICT".to_string(),
                detail: "两列序列的共同候选日因同日冲突值被剔除，本期价差不可用；不得按最后一条取值。".into(),
                ..empty_spread("SPREAD_DATE_CONFLICT")
            };
        }
        return SpreadAssess {
            reason: "NO_COMMON_DATE".to_string(),
            detail: "两列序列没有同一有效日期，不得生成价差（防止日期错配）。".into(),
            ..empty_spread("NO_COMMON_DATE")
        };
    }
    // 派生值必须有限且在合理域内；极小 PE 造成的巨大/无穷盈利收益率差不得进入结论。
    let valid_pairs: Vec<(NaiveDate, f64, f64)> = pairs
        .iter()
        .filter(|(_, x, y)| {
            let v = combine(*x, *y);
            v.is_finite() && v.abs() <= SPREAD_DERIVED_MAX
        })
        .cloned()
        .collect();
    if valid_pairs.is_empty() {
        return SpreadAssess {
            reason: "SPREAD_DERIVED_INVALID".to_string(),
            detail: format!(
                "两列同日数据存在，但派生价差不是有限合理值（上限 ±{SPREAD_DERIVED_MAX} 个百分点），本期不可用。"
            ),
            ..empty_spread("SPREAD_DERIVED_INVALID")
        };
    }
    let history: Vec<f64> = valid_pairs.iter().map(|(_, x, y)| combine(*x, *y)).collect();
    // A5：最近共同“候选”日期（含域外/冲突）——不能因为后续域外值就退回更早日期冒充当期。
    let latest_candidate = sa
        .candidate_dates
        .iter()
        .filter(|d| sb.candidate_dates.contains(d))
        .max()
        .copied();
    let latest_conflicted = latest_candidate
        .map(|d| sa.conflict_dates.contains(&d) || sb.conflict_dates.contains(&d))
        .unwrap_or(false);
    let (last_d, value) = (valid_pairs.last().unwrap().0, *history.last().unwrap());
    let latest_valid = Some(last_d) == latest_candidate;
    let history_ref = if !latest_valid {
        valid_pairs.last().map(|(d, _, _)| (ymd(*d), *history.last().unwrap()))
    } else {
        None
    };
    let (status, reason, value_out, pct_out, as_of, tail) = if latest_conflicted {
        (
            Status::Missing,
            "SPREAD_DATE_CONFLICT",
            None,
            None,
            latest_candidate.map(ymd).or_else(|| Some(ymd(last_d))),
            " 最新共同候选日存在冲突值，本期价差不可用；较早合法值仅作历史参考。",
        )
    } else if !latest_valid {
        (
            Status::Missing,
            "SPREAD_LATEST_INVALID",
            None,
            None,
            latest_candidate.map(ymd).or_else(|| Some(ymd(last_d))),
            " 最新共同候选日没有有效值（域外/坏值），本期价差不可用；较早合法值仅作历史参考。",
        )
    } else {
        let pct = if history.len() >= SPREAD_MIN_HISTORY_FOR_PCT {
            Some(percentile_rank(&history, value))
        } else {
            None
        };
        let stale = (eval - last_d).num_days() > STALE_AFTER_DAYS;
        (
            if stale { Status::Stale } else { Status::Available },
            if stale { "DATA_STALE" } else { "OK" },
            Some(value),
            pct,
            Some(ymd(last_d)),
            if stale { " 数据已超过过期阈值，仅作历史参考。" } else { "" },
        )
    };
    let pct_note = if pct_out.is_some() {
        format!("历史分位基于 {} 个共同日期样本（并列按 0.5 计）。", history.len())
    } else {
        format!(
            "共同日期历史 {} 个有效样本（<{} 或本期不可用），只给数值不给分位。",
            history.len(),
            SPREAD_MIN_HISTORY_FOR_PCT
        )
    };
    SpreadAssess {
        status,
        value: value_out,
        as_of,
        history_len: history.len(),
        pct: pct_out,
        history_value: history_ref.as_ref().map(|(_, v)| *v),
        history_as_of: history_ref.as_ref().map(|(d, _)| d.clone()),
        reason: reason.to_string(),
        detail: format!(
            "取最近共同候选日期 {} 的 {}；两列均为同标的、同币种、同口径且同日有效数据。{}{}",
            latest_candidate
                .map(ymd)
                .or_else(|| Some(ymd(last_d)))
                .unwrap_or_default(),
            value_label,
            pct_note,
            tail
        ),
    }
}

/// 股息率差 = 股息率 − 10Y 国债（同日；规则 MR-SPREAD-01）。
pub fn dividend_spread(
    dividend_rows: &[(String, f64)],
    bond: &[(String, f64)],
    eval: NaiveDate,
) -> SpreadAssess {
    spread_assess(
        dividend_rows,
        bond,
        eval,
        |dy, bond| dy - bond,
        0.0,
        true,
        YIELD_MAX,
        "DIV_SERIES_EMPTY",
        "股息率 − 国债",
    )
}

/// 盈利收益率差 = 100/PE − 10Y 国债（同日；规则 MR-SPREAD-02）。
pub fn earnings_spread(
    pe_rows: &[(String, f64)],
    bond: &[(String, f64)],
    eval: NaiveDate,
) -> SpreadAssess {
    spread_assess(
        pe_rows,
        bond,
        eval,
        |pe, bond| 100.0 / pe - bond,
        PE_MIN,
        false,
        PE_MAX,
        "PE_SERIES_EMPTY",
        "盈利收益率 − 国债",
    )
}

// ---------- 汇总 ----------

/// 单个 PE 序列的评估输入条目（指数代码、展示名、序列）。
pub type PeSeriesRef<'a> = (&'a str, &'a str, Option<&'a [(String, f64)]>);

/// 评估输入：数据层已抓好的原始序列 + 快照事实字段。
pub struct ReviewInput<'a> {
    pub eval: NaiveDate,
    /// (指数代码, 展示名, PE 序列)
    pub pe_series: Vec<PeSeriesRef<'a>>,
    /// 沪深300 股息率序列 (日期, 股息率%)
    pub dividend_rows: &'a [(String, f64)],
    /// 10Y 国债序列 (日期, 收益率%)
    pub bond: &'a [(String, f64)],
    /// 市场温度（0..100）；None=价格/量能/涨跌家数缺失，不计算温度。
    pub temperature: Option<f64>,
    /// 温度关键输入（价格/量能/涨跌家数）来自旧缓存/旧日期。
    pub temperature_stale: bool,
    /// 量能 120 日分位（0..1）；None=上证量能序列缺失。
    pub vol_pct: Option<f64>,
    /// 上证量能来自旧缓存。
    pub vol_stale: bool,
    /// 涨/跌家数；None=涨跌家数缺失。
    pub adv: Option<u32>,
    pub dec: Option<u32>,
    /// 涨跌家数日期早于核心行情日。
    pub breadth_stale: bool,
    /// 结构分化（上证50 − 创业板50 近 20 日收益差；None=不可用）
    pub spread20: Option<f64>,
    /// 沪深300 点位分位（价格背景；None=不可用）
    pub hs300_price_pct: Option<f64>,
    /// Tier 1：融资余额占流通市值（%）及日期
    pub margin_pct_float: Option<(f64, String)>,
    /// Tier 1：AH 股溢价指数及日期
    pub ah_premium: Option<(f64, String)>,
    /// Tier 1：风格 vs 核心 PE 估值剪刀差及日期
    pub valuation_scissors: Option<(f64, String)>,
}

/// 依据输入产出完整市场观察（规则版本/状态/原因码齐全，确定性可复现）。
pub fn build_review(input: &ReviewInput) -> MarketReview {
    let mut pe: Vec<PeAssess> = input
        .pe_series
        .iter()
        .map(|(code, name, series)| pe_assess(code, name, series.as_deref(), input.eval))
        .collect();

    let dividend_spread = dividend_spread(input.dividend_rows, input.bond, input.eval);
    // 盈利收益率差以沪深300 PE 为准（同标的）；无沪深300序列时该观察缺失。
    let earnings_spread = match input.pe_series.iter().find(|(code, _, _)| *code == "000300") {
        Some((_, _, Some(series))) => earnings_spread(series, input.bond, input.eval),
        _ => empty_spread("PE_SERIES_EMPTY"),
    };

    // 价格背景：沪深300 点位分位只作参考，并入第一条 PE 观察的口径说明。
    if let Some(first) = pe.first_mut() {
        if first.index_code == "000300" {
            if let Some(p) = input.hs300_price_pct {
                first.detail = format!(
                    "{} 点位分位 {:.0}% 仅作价格背景，不充当估值证据。",
                    first.detail,
                    p * 100.0
                );
            }
        }
    }

    let mut market: Vec<Observation> = Vec::new();
    // 情绪（温度）：输入缺失时只给 Missing，不用默认值伪造温度。
    let temp_observation = match input.temperature {
        Some(temperature) if !input.temperature_stale => {
            let temp_band = if temperature > 70.0 {
                "交易偏热（温度 >70）"
            } else if temperature < 30.0 {
                "情绪冰点（温度 <30）"
            } else {
                "情绪与量能常态"
            };
            Observation {
                key: "sentiment:temperature".into(),
                label: format!("市场温度 {:.1}：{}", temperature, temp_band),
                status: Status::Available,
                value: Some(format!("{:.1}", temperature)),
                as_of: None,
                band: None,
                detail: "温度=0.4×上涨占比+0.3×量能分位+0.3×MA60 偏离连续分（±15% 映射 0–100，拾穗实验参数，反向指标）。"
                    .into(),
                source: "exp:shisui".to_string(),
                reason: "OK".to_string(),
            }
        }
        Some(_) => Observation {
            key: "sentiment:temperature".into(),
            label: "市场温度：数据过期".into(),
            status: Status::Stale,
            value: None,
            as_of: None,
            band: None,
            detail: "温度关键输入来自旧缓存/旧日期，不把冻结数据当作当日证据。".into(),
            source: "exp:shisui".to_string(),
            reason: "TEMPERATURE_INPUT_STALE".to_string(),
        },
        None => Observation {
            key: "sentiment:temperature".into(),
            label: "市场温度：数据不可用".into(),
            status: Status::Missing,
            value: None,
            as_of: None,
            band: None,
            detail: "缺少有效的沪深300价格、量能分位或涨跌家数，未计算温度。".into(),
            source: "exp:shisui".to_string(),
            reason: "TEMPERATURE_INPUT_MISSING".to_string(),
        },
    };
    market.push(temp_observation);
    // 量能
    let volume_observation = match input.vol_pct {
        Some(vol_pct) if !input.vol_stale => {
            let vol_band = if vol_pct < 0.30 {
                "量能地量（分位 <30%）"
            } else if vol_pct > 0.70 {
                "量能放量（分位 >70%）"
            } else {
                "量能常态"
            };
            Observation {
                key: "sentiment:volume".into(),
                label: format!("量能 120 日分位 {:.0}%：{}", vol_pct * 100.0, vol_band),
                status: Status::Available,
                value: Some(format!("{:.0}%", vol_pct * 100.0)),
                as_of: None,
                band: None,
                detail: "上证指数成交量 120 日分位（拾穗实验参数，反向指标）。".into(),
                source: "exp:shisui".to_string(),
                reason: "OK".to_string(),
            }
        }
        Some(_) => Observation {
            key: "sentiment:volume".into(),
            label: "量能 120 日分位：数据过期".into(),
            status: Status::Stale,
            value: None,
            as_of: None,
            band: None,
            detail: "上证指数成交量来自旧缓存，不把冻结量能当作当日证据。".into(),
            source: "exp:shisui".to_string(),
            reason: "VOLUME_STALE".to_string(),
        },
        None => Observation {
            key: "sentiment:volume".into(),
            label: "量能 120 日分位：数据不可用".into(),
            status: Status::Missing,
            value: None,
            as_of: None,
            band: None,
            detail: "上证指数成交量序列为空，无法计算量能分位。".into(),
            source: "exp:shisui".to_string(),
            reason: "VOLUME_SERIES_EMPTY".to_string(),
        },
    };
    market.push(volume_observation);
    // 涨跌家数（事实）：0/0 不作为有效事实；缺失时只给 Missing。
    let breadth_observation = match (input.adv, input.dec) {
        (Some(adv), Some(dec)) if adv as u64 + dec as u64 > 0 && !input.breadth_stale => {
            Observation {
                key: "sentiment:breadth".into(),
                label: format!("上涨 {} 家 / 下跌 {} 家", adv, dec),
                status: Status::Available,
                value: Some(format!("{adv}/{dec}")),
                as_of: None,
                band: None,
                detail: "东财/乐咕涨跌分布（当日事实，不参与估值判定）。".into(),
                source: "proxy:etf-agent".to_string(),
                reason: "OK".to_string(),
            }
        }
        _ if input.breadth_stale => Observation {
            key: "sentiment:breadth".into(),
            label: "上涨 / 下跌家数：数据过期".into(),
            status: Status::Stale,
            value: None,
            as_of: None,
            band: None,
            detail: "涨跌家数日期早于核心行情日，不把冻结分布当作当日事实。".into(),
            source: "proxy:etf-agent".to_string(),
            reason: "BREADTH_STALE".to_string(),
        },
        _ => Observation {
            key: "sentiment:breadth".into(),
            label: "上涨 / 下跌家数：数据不可用".into(),
            status: Status::Missing,
            value: None,
            as_of: None,
            band: None,
            detail: "东财与乐咕均未返回有效涨跌分布，0/0/0 不当作有效事实。".into(),
            source: "proxy:etf-agent".to_string(),
            reason: "BREADTH_UNAVAILABLE".to_string(),
        },
    };
    market.push(breadth_observation);
    // 结构分化
    match input.spread20 {
        Some(s) => {
            let band = if s > 0.02 {
                "核心资产相对占优（>2%）"
            } else if s < -0.02 {
                "高估品种相对占优（<-2%）"
            } else {
                "结构分化不显著"
            };
            market.push(Observation {
                key: "structure:spread20".into(),
                label: format!("结构分化 {:+.1}%：{}", s * 100.0, band),
                status: Status::Available,
                value: Some(format!("{:+.1}%", s * 100.0)),
                as_of: None,
                band: None,
                detail: "上证50 − 创业板50 近 20 日收益差（实验参数阈值 ±2%）。".into(),
                source: "exp:shisui".to_string(),
                reason: "OK".to_string(),
            });
        }
        None => market.push(Observation {
            key: "structure:spread20".into(),
            label: "结构分化：数据不可用".into(),
            status: Status::Missing,
            value: None,
            as_of: None,
            band: None,
            detail: "上证50/创业板50 序列不足 21 日或拉取失败。".into(),
            source: "exp:shisui".to_string(),
            reason: "SPREAD20_UNAVAILABLE".to_string(),
        }),
    }
    // Tier 1 宏观与杠杆观测
    match &input.margin_pct_float {
        Some((pct, as_of)) if pct.is_finite() && *pct >= 0.0 => {
            let band = if *pct < 2.0 {
                "低杠杆 (<2.0%)"
            } else if *pct < 3.0 {
                "中性 (2.0%-3.0%)"
            } else if *pct < 4.0 {
                "偏高 (3.0%-4.0%)"
            } else {
                "极高 (>=4.0%)"
            };
            market.push(Observation {
                key: "macro:margin_pct_float".into(),
                label: format!("两融占流通市值 {pct:.2}%：{band}"),
                status: Status::Available,
                value: Some(format!("{pct:.2}%")),
                as_of: (!as_of.is_empty()).then(|| as_of.clone()),
                band: Some(band.into()),
                detail: "全市场融资余额占 A 股流通市值比重（四档杠杆阈值 2%/3%/4%，仅作杠杆水平观测）。".into(),
                source: "eastmoney".to_string(),
                reason: "OK".to_string(),
            });
        }
        _ => market.push(Observation {
            key: "macro:margin_pct_float".into(),
            label: "两融占流通市值：数据不可用".into(),
            status: Status::Missing,
            value: None,
            as_of: None,
            band: None,
            detail: "两融占流通市值占比缺失，不补 0。".into(),
            source: "eastmoney".to_string(),
            reason: "MARGIN_PCT_FLOAT_UNAVAILABLE".to_string(),
        }),
    }
    match &input.ah_premium {
        Some((val, as_of)) if val.is_finite() && *val > 0.0 => {
            let band = if *val >= 145.0 {
                "AH溢价偏高"
            } else if *val <= 115.0 {
                "AH溢价偏低"
            } else {
                "AH溢价常态"
            };
            market.push(Observation {
                key: "macro:ah_premium".into(),
                label: format!("AH 股溢价指数 {val:.2}：{band}"),
                status: Status::Available,
                value: Some(format!("{val:.2}")),
                as_of: (!as_of.is_empty()).then(|| as_of.clone()),
                band: Some(band.into()),
                detail: "恒生沪深港通 AH 股溢价指数（HSAHP）当日收盘观测。".into(),
                source: "eastmoney/HSAHP".to_string(),
                reason: "OK".to_string(),
            });
        }
        _ => market.push(Observation {
            key: "macro:ah_premium".into(),
            label: "AH 股溢价指数：数据不可用".into(),
            status: Status::Missing,
            value: None,
            as_of: None,
            band: None,
            detail: "HSAHP 数据未获取或非正，不补 0。".into(),
            source: "eastmoney/HSAHP".to_string(),
            reason: "AH_PREMIUM_UNAVAILABLE".to_string(),
        }),
    }
    match &input.valuation_scissors {
        Some((spread, as_of)) if spread.is_finite() => {
            let band = if *spread >= 15.0 {
                "风格估值剪刀差偏阔"
            } else if *spread <= 3.0 {
                "风格估值剪刀差偏窄"
            } else {
                "估值剪刀差常态"
            };
            market.push(Observation {
                key: "macro:valuation_scissors".into(),
                label: format!("估值剪刀差 {spread:+.2}：{band}"),
                status: Status::Available,
                value: Some(format!("{spread:+.2}")),
                as_of: (!as_of.is_empty()).then(|| as_of.clone()),
                band: Some(band.into()),
                detail: "中盘风格(000905) PE 减核心宽基(000300) PE 差值，只陈述结构分化。".into(),
                source: "csindex".to_string(),
                reason: "OK".to_string(),
            });
        }
        _ => market.push(Observation {
            key: "macro:valuation_scissors".into(),
            label: "估值剪刀差：数据不可用".into(),
            status: Status::Missing,
            value: None,
            as_of: None,
            band: None,
            detail: "核心与风格指数 PE 尚未同时就绪，剪刀差保持缺失。".into(),
            source: "csindex".to_string(),
            reason: "VALUATION_SCISSORS_UNAVAILABLE".to_string(),
        }),
    }

    // 冲突：全市场温度与估值冲突优先依据核心宽基指数判定，避免单一风格指数极值误报；
    // 若输入中没有任何可用核心宽基，则退回全部可用指数以保持单指数测试兼容。
    const CORE_BROAD_INDEX_CODES: &[&str] = &["000300", "000016", "000905", "000852"];
    let mut conflicts: Vec<String> = Vec::new();
    let core_pe: Vec<&PeAssess> = pe
        .iter()
        .filter(|p| p.band.is_some() && CORE_BROAD_INDEX_CODES.contains(&p.index_code.as_str()))
        .collect();
    let conflict_scope: Vec<&PeAssess> = if core_pe.is_empty() {
        pe.iter().filter(|p| p.band.is_some()).collect()
    } else {
        core_pe
    };
    let low_names: Vec<&str> = conflict_scope
        .iter()
        .filter(|p| p.band.as_deref() == Some("历史低位"))
        .map(|p| p.name.as_str())
        .collect();
    let high_names: Vec<&str> = conflict_scope
        .iter()
        .filter(|p| p.band.as_deref() == Some("历史高位"))
        .map(|p| p.name.as_str())
        .collect();
    if let Some(temperature) = input.temperature {
        if !input.temperature_stale {
            if temperature > 70.0 && !low_names.is_empty() {
                conflicts.push(format!(
                    "情绪偏热与 PE 历史低位（{}）并存：两者为不同维度的事实，均保留；估值不因情绪改判，情绪不因估值改判。",
                    low_names.join("、")
                ));
            }
            if temperature < 30.0 && !high_names.is_empty() {
                conflicts.push(format!(
                    "情绪冰点与 PE 历史高位（{}）并存：两者为不同维度的事实，均保留。",
                    high_names.join("、")
                ));
            }
        }
    }

    // 徽标：只由可用情绪与量能组成；缺失/过期都不当作可用事实。
    let temperature_usable = input.temperature.is_some() && !input.temperature_stale;
    let volume_usable = input.vol_pct.is_some() && !input.vol_stale;
    let badge = match (temperature_usable, volume_usable) {
        (true, true) => {
            let temperature = input.temperature.unwrap_or_default();
            let vol_pct = input.vol_pct.unwrap_or_default();
            match (temperature > 70.0, temperature < 30.0, vol_pct > 0.70, vol_pct < 0.30) {
                (true, _, _, _) => "交易偏热".to_string(),
                (_, true, _, true) => "情绪冰点 · 量能地量".to_string(),
                (_, true, _, _) => "情绪冰点".to_string(),
                (false, false, true, _) => "量能放量".to_string(),
                (false, false, _, true) => "量能地量".to_string(),
                _ => "情绪与量能常态".to_string(),
            }
        }
        (true, false) => {
            let temperature = input.temperature.unwrap_or_default();
            if temperature > 70.0 {
                "交易偏热 · 量能缺失".to_string()
            } else if temperature < 30.0 {
                "情绪冰点 · 量能缺失".to_string()
            } else {
                "情绪常态 · 量能缺失".to_string()
            }
        }
        (false, true) => {
            let vol_pct = input.vol_pct.unwrap_or_default();
            if vol_pct > 0.70 {
                "量能放量 · 温度缺失".to_string()
            } else if vol_pct < 0.30 {
                "量能地量 · 温度缺失".to_string()
            } else {
                "量能常态 · 温度缺失".to_string()
            }
        }
        (false, false) => "情绪与量能数据缺失".to_string(),
    };

    // 事实摘要：把各观察拼成一段可读文本（无指令、无固定百分比）。
    let mut summary = String::from("市场观察：");
    for (i, p) in pe.iter().enumerate() {
        if i > 0 {
            summary.push('；');
        }
        summary.push_str(&format!(
            "{} PE 分位 {}",
            p.name,
            match (p.status, p.pct) {
                (Status::Available, Some(v)) => format!("{:.0}%（{}，样本 {}）", v * 100.0, p.band.as_deref().unwrap_or("—"), p.sample),
                (Status::Stale, _) => format!("数据过期（截至 {}，不出分档）", p.as_of.clone().unwrap_or_default()),
                (Status::InsufficientSample, _) => format!("样本不足（{}/{}），未知", p.sample, PE_MIN_SAMPLES),
                _ => "数据缺失，未知".to_string(),
            }
        ));
    }
    match dividend_spread.status {
        Status::Available | Status::Stale => {
            summary.push_str(&format!(
                "；股息率差 {:+.2} 个百分点（截至 {}{}）",
                dividend_spread.value.unwrap_or(f64::NAN),
                dividend_spread.as_of.clone().unwrap_or_default(),
                if dividend_spread.status == Status::Stale { "，数据过期" } else { "" }
            ));
        }
        _ => summary.push_str("；股息率差：数据缺失，未知"),
    }
    match earnings_spread.status {
        Status::Available | Status::Stale => {
            summary.push_str(&format!(
                "；盈利收益率差 {:+.2} 个百分点（截至 {}{}）",
                earnings_spread.value.unwrap_or(f64::NAN),
                earnings_spread.as_of.clone().unwrap_or_default(),
                if earnings_spread.status == Status::Stale { "，数据过期" } else { "" }
            ));
        }
        _ => summary.push_str("；盈利收益率差：数据缺失，未知"),
    }
    let mut sentiment_summary = String::new();
    match input.temperature {
        Some(temperature) if !input.temperature_stale => {
            let band = if temperature > 70.0 {
                "交易偏热"
            } else if temperature < 30.0 {
                "情绪冰点"
            } else {
                "情绪与量能常态"
            };
            sentiment_summary.push_str(&format!("市场温度 {:.1}，{}", temperature, band));
        }
        Some(_) => sentiment_summary.push_str("市场温度：数据过期"),
        None => sentiment_summary.push_str("市场温度：数据缺失，未知"),
    }
    if input.vol_pct.is_none() {
        sentiment_summary.push_str("；量能：数据缺失，未知");
    } else if input.vol_stale {
        sentiment_summary.push_str("；量能：数据过期");
    }
    if input.breadth_stale {
        sentiment_summary.push_str("；涨跌家数：数据过期");
    } else if input.adv.is_none() || input.dec.is_none() {
        sentiment_summary.push_str("；涨跌家数：数据缺失，未知");
    }
    summary.push_str(&format!(
        "；{}。估值与情绪证据并列展示；本工具只陈述证据与缺口，不提供任何交易建议。",
        sentiment_summary
    ));

    MarketReview {
        rule_version: RULE_VERSION.to_string(),
        eval_date: ymd(input.eval),
        pe,
        dividend_spread,
        earnings_spread,
        market,
        conflicts,
        badge,
        summary,
        buffett_index: None,
        supply_demand: None,
        ah_premium_pct: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    const EVAL: NaiveDate = match NaiveDate::from_ymd_opt(2026, 11, 18) {
        Some(d) => d,
        None => panic!("bad const date"),
    };

    /// 以评估日收尾的逐日序列（值 = base + i*step，升序）。
    fn series_asc(n: usize, base: f64, eval: NaiveDate) -> Vec<(String, f64)> {
        (0..n)
            .map(|i| {
                (
                    ymd(eval - Duration::days((n - 1 - i) as i64)),
                    base + i as f64 * 0.01,
                )
            })
            .collect()
    }

    /// 以评估日收尾、值随时间递减（当前值=最低）。
    fn series_desc(n: usize, base: f64, eval: NaiveDate) -> Vec<(String, f64)> {
        series_asc(n, base, eval)
            .into_iter()
            .enumerate()
            .map(|(i, (d, _))| (d, base + (n - 1 - i) as f64 * 0.01))
            .collect()
    }

    // ---- 日期工具 ----
    #[test]
    fn parse_ymd_handles_common_formats() {
        assert_eq!(parse_ymd("20261118"), Some(date(2026, 11, 18)));
        assert_eq!(parse_ymd("2026-11-18"), Some(date(2026, 11, 18)));
        assert_eq!(parse_ymd("2026-11-18 00:00:00"), Some(date(2026, 11, 18)));
        assert_eq!(parse_ymd("garbage"), None);
        assert_eq!(parse_ymd(""), None);
    }

    #[test]
    fn percentile_rank_uses_half_credit_for_ties() {
        let s: Vec<f64> = (1..=10).map(|v| v as f64).collect();
        assert!((percentile_rank(&s, 5.5) - 0.5).abs() < 1e-12);
        let same = vec![2.0f64; 7];
        assert!((percentile_rank(&same, 2.0) - 0.5).abs() < 1e-12);
        assert!((percentile_rank(&s, 100.0) - 1.0).abs() < 1e-12);
    }

    // ---- PE 分位 ----
    #[test]
    fn pe_percentile_low_mid_high_bands() {
        // 升序：当前=最高 → 分位≈1 → 高位
        let up = series_asc(600, 10.0, EVAL);
        let a = pe_assess("000300", "沪深300", Some(&up), EVAL);
        assert_eq!(a.status, Status::Available);
        assert_eq!(a.band.as_deref(), Some("历史高位"));
        assert_eq!(a.sample, 600);
        assert!(a.pct.unwrap() >= 0.70);

        // 降序：当前=最低 → 分位≈0.5/600 → 低位
        let down = series_desc(600, 20.0, EVAL);
        let b = pe_assess("000905", "中证500", Some(&down), EVAL);
        assert_eq!(b.band.as_deref(), Some("历史低位"));
        assert!(b.pct.unwrap() <= 0.30);

        // 中段：把当前值设在序列 50% 位置附近
        let mut mid = series_asc(600, 10.0, EVAL);
        let last = mid.len() - 1;
        mid[last].1 = 13.0; // 低于该值的约 300/600 → 分位≈0.5
        let c = pe_assess("000016", "上证50", Some(&mid), EVAL);
        assert_eq!(c.band.as_deref(), Some("历史中段"));
        assert!(c.pct.unwrap() > 0.30 && c.pct.unwrap() < 0.70);
    }

    #[test]
    fn pe_window_limits_to_five_natural_years_and_requires_min_samples() {
        // 10 年逐日合成序列：窗口只应取近 5 个自然年。
        let mut long: Vec<(String, f64)> = Vec::new();
        let start = EVAL - Duration::days(3650);
        for i in 0..=3650usize {
            long.push((
                ymd(start + Duration::days(i as i64)),
                10.0 + (i as f64 % 500.0) * 0.02,
            ));
        }
        let a = pe_assess("000300", "沪深300", Some(&long), EVAL);
        assert_eq!(a.status, Status::Available);
        assert_eq!(a.window_start.as_deref(), Some("2021-11-18"));
        // 合成序列逐自然日：窗口内天数 = 2021-11-18..=2026-11-18 = 1827。
        assert_eq!(a.sample, 1827, "窗口必须截断到近 5 个自然年");

        // 样本不足（499 天）→ 未知
        let short = series_asc(499, 10.0, EVAL);
        let b = pe_assess("000905", "中证500", Some(&short), EVAL);
        assert_eq!(b.status, Status::InsufficientSample);
        assert_eq!(b.reason, "PE_SAMPLE_INSUFFICIENT");
        assert!(b.pct.is_none() && b.band.is_none());
    }

    #[test]
    fn pe_stale_series_gives_value_but_no_band() {
        // 序列截至评估日前 17 天 → 过期；数值保留、分档不出。
        let mut old = series_asc(600, 10.0, EVAL);
        old.truncate(600 - 17);
        let a = pe_assess("000300", "沪深300", Some(&old), EVAL);
        assert_eq!(a.status, Status::Stale);
        assert_eq!(a.reason, "DATA_STALE");
        assert_eq!(a.as_of.as_deref(), Some("2026-11-01"));
        assert!(a.pe.is_some() && a.pct.is_some(), "数值保留用于透明展示");
        assert!(a.band.is_none(), "过期数据不得生成分档结论");
    }

    #[test]
    fn spread_reports_conflict_when_conflict_erases_only_common_date() {
        let div = vec![
            (ymd(EVAL - Duration::days(2)), 2.5),
            (ymd(EVAL), 2.8),
            (ymd(EVAL), 3.4), // 唯一共同日同日冲突
        ];
        let bond = vec![
            (ymd(EVAL - Duration::days(1)), 1.9),
            (ymd(EVAL), 1.8),
        ];
        let s = dividend_spread(&div, &bond, EVAL);
        assert_eq!(s.status, Status::Missing);
        assert_eq!(s.reason, "SPREAD_DATE_CONFLICT");
    }

    #[test]
    fn summary_prefers_breadth_stale_even_when_counts_are_none() {
        let review = build_review(&ReviewInput {
            eval: EVAL,
            pe_series: vec![("000300", "沪深300", None)],
            dividend_rows: &[],
            bond: &[],
            temperature: None,
            temperature_stale: false,
            vol_pct: None,
            vol_stale: false,
            adv: None,
            dec: None,
            breadth_stale: true,
            spread20: None,
            hs300_price_pct: None,
            margin_pct_float: None,
            ah_premium: None,
            valuation_scissors: None,
        });
        assert!(review.summary.contains("涨跌家数：数据过期"), "{}", review.summary);
        assert!(!review.summary.contains("涨跌家数：数据缺失"), "{}", review.summary);
    }

    #[test]
    fn pe_filters_non_positive_and_future_rows() {
        let mut raw = series_asc(600, 10.0, EVAL);
        raw.push((ymd(EVAL + Duration::days(2)), 10.0)); // 未来日期
        raw.push((ymd(EVAL - Duration::days(3)), 0.0)); // 零 PE
        raw.push((ymd(EVAL - Duration::days(4)), -3.0)); // 负 PE
        raw.push((ymd(EVAL - Duration::days(5)), f64::NAN)); // 非有限
        let a = pe_assess("000300", "沪深300", Some(&raw), EVAL);
        assert_eq!(a.status, Status::Available);
        assert_eq!(a.as_of.as_deref(), Some("2026-11-18"));
        assert!((a.pe.unwrap() - 15.99).abs() < 1e-9);
    }

    // ---- 价差 ----
    #[test]
    fn spreads_require_common_date_and_use_it() {
        // 任务书示例：PE=10、股息率 3.0%、国债 2.5%
        // → 股息率差 +0.5、盈利收益率差 +7.5 个百分点。
        let d = ymd(EVAL - Duration::days(1)); // 2026-11-17
        let div = vec![(d.clone(), 3.0f64)];
        let pe = vec![(d.clone(), 10.0f64)];
        let bond = vec![
            (ymd(EVAL - Duration::days(2)), 2.4f64),
            (d.clone(), 2.5f64),
        ];

        let ds = dividend_spread(&div, &bond, EVAL);
        assert_eq!(ds.status, Status::Available);
        assert_eq!(ds.as_of.as_deref(), Some("2026-11-17"));
        assert!((ds.value.unwrap() - 0.5).abs() < 1e-9);

        let es = earnings_spread(&pe, &bond, EVAL);
        assert_eq!(es.status, Status::Available);
        assert!((es.value.unwrap() - 7.5).abs() < 1e-9);
        assert!(es.pct.is_none(), "共同日期历史只有 1 个样本 → 不给分位");
        assert!(es.detail.contains("2026-11-17"), "必须标注共同日期");
    }

    #[test]
    fn spreads_missing_when_no_common_date() {
        let div = vec![(ymd(EVAL - Duration::days(1)), 3.0)];
        let bond = vec![(ymd(EVAL - Duration::days(2)), 2.5)];
        let ds = dividend_spread(&div, &bond, EVAL);
        assert_eq!(ds.status, Status::Missing);
        assert_eq!(ds.reason, "NO_COMMON_DATE");
        assert!(ds.value.is_none());
    }

    #[test]
    fn earnings_spread_gives_percentile_with_enough_history() {
        // 300 个共同日期（以评估日收尾）：PE 10..13 线性升 → 盈利收益率递减，
        // 最后一天盈利收益率最低 → 分位接近 0。
        let pe: Vec<(String, f64)> = series_asc(300, 10.0, EVAL);
        let bond: Vec<(String, f64)> = series_asc(300, 2.5, EVAL)
            .into_iter()
            .map(|(d, _)| (d, 2.5f64))
            .collect();
        let es = earnings_spread(&pe, &bond, EVAL);
        assert_eq!(es.status, Status::Available);
        assert!(es.pct.is_some(), "共同日期 ≥250 应给历史分位");
        assert!(es.pct.unwrap() < 0.05);
        assert_eq!(es.history_len, 300);
    }

    #[test]
    fn spread_rejects_out_of_range_values() {
        // 股息率 300% 显然是单位误填 → 过滤后序列为空 → 不得生成价差。
        let div = vec![(ymd(EVAL - Duration::days(1)), 300.0)];
        let bond = vec![(ymd(EVAL - Duration::days(1)), 2.5)];
        let ds = dividend_spread(&div, &bond, EVAL);
        assert_eq!(ds.status, Status::Missing);
        assert_eq!(ds.reason, "DIV_SERIES_EMPTY");
        assert!(ds.detail.contains("域外数值"), "应说明过滤原因：{}", ds.detail);
    }

    // ---- 汇总 ----
    #[test]
    fn build_review_marks_conflicts_and_keeps_both_facts() {
        let div: Vec<(String, f64)> = series_asc(300, 3.0, EVAL)
            .into_iter()
            .map(|(d, _)| (d, 3.0f64))
            .collect();
        let bond: Vec<(String, f64)> = series_asc(300, 2.5, EVAL)
            .into_iter()
            .map(|(d, _)| (d, 2.5f64))
            .collect();

        // 冰点情绪 + PE 高位（升序序列当前=最高）→ 冲突记录，两条事实都保留。
        let up_pe = series_asc(600, 10.0, EVAL);
        let review = build_review(&ReviewInput {
            eval: EVAL,
            pe_series: vec![("000300", "沪深300", Some(&up_pe[..]))],
            dividend_rows: &div,
            bond: &bond,
            temperature: Some(20.0),
            temperature_stale: false,
            vol_pct: Some(0.2),
            vol_stale: false,
            adv: Some(1000),
            dec: Some(2000),
            breadth_stale: false,
            spread20: Some(0.03),
            hs300_price_pct: Some(0.10),
            margin_pct_float: None,
            ah_premium: None,
            valuation_scissors: None,
        });
        assert!(!review.conflicts.is_empty(), "冰点+高位应记录冲突");
        assert!(review.badge.contains("冰点"));
        assert_eq!(review.pe[0].band.as_deref(), Some("历史高位"), "估值分档不被情绪改写");
        assert!(
            review.summary.contains("只陈述证据与缺口"),
            "摘要必须声明无指令：{}",
            review.summary
        );
        assert!(review.pe[0].detail.contains("点位分位 10% 仅作价格背景"));

        // 偏热情绪 + PE 低位 → 另一类冲突。
        let down_pe = series_desc(600, 20.0, EVAL);
        let review2 = build_review(&ReviewInput {
            eval: EVAL,
            pe_series: vec![("000300", "沪深300", Some(&down_pe[..]))],
            dividend_rows: &div,
            bond: &bond,
            temperature: Some(80.0),
            temperature_stale: false,
            vol_pct: Some(0.8),
            vol_stale: false,
            adv: Some(3000),
            dec: Some(300),
            breadth_stale: false,
            spread20: None,
            hs300_price_pct: None,
            margin_pct_float: None,
            ah_premium: None,
            valuation_scissors: None,
        });
        assert!(!review2.conflicts.is_empty());
        assert_eq!(review2.pe[0].band.as_deref(), Some("历史低位"));
        assert!(review2.badge.contains("偏热"));
    }

    #[test]
    fn missing_soft_data_is_explicitly_missing_not_zero_or_defaults() {
        let review = build_review(&ReviewInput {
            eval: EVAL,
            pe_series: vec![("000300", "沪深300", None)],
            dividend_rows: &[],
            bond: &[],
            temperature: None,
            temperature_stale: false,
            vol_pct: None,
            vol_stale: false,
            adv: None,
            dec: None,
            breadth_stale: false,
            spread20: None,
            hs300_price_pct: None,
            margin_pct_float: None,
            ah_premium: None,
            valuation_scissors: None,
        });
        for (key, reason) in [
            ("sentiment:temperature", "TEMPERATURE_INPUT_MISSING"),
            ("sentiment:volume", "VOLUME_SERIES_EMPTY"),
            ("sentiment:breadth", "BREADTH_UNAVAILABLE"),
        ] {
            let o = review
                .market
                .iter()
                .find(|o| o.key == key)
                .unwrap_or_else(|| panic!("缺少 {key}"));
            assert_eq!(o.status, Status::Missing, "{key}");
            assert!(o.value.is_none(), "{key} 不得给默认值");
            assert_eq!(o.reason, reason, "{key}");
            assert!(!o.label.contains("0 家"), "{key} 不得展示 0/0：{}", o.label);
        }
        assert!(review.summary.contains("市场温度：数据缺失"));
        assert!(review.summary.contains("量能：数据缺失"));
        assert!(review.summary.contains("涨跌家数：数据缺失"));
        assert_eq!(review.badge, "情绪与量能数据缺失");
    }

    #[test]
    fn stale_key_inputs_are_never_available() {
        let review = build_review(&ReviewInput {
            eval: EVAL,
            pe_series: vec![("000300", "沪深300", None)],
            dividend_rows: &[],
            bond: &[],
            temperature: Some(80.0),
            temperature_stale: true,
            vol_pct: Some(0.8),
            vol_stale: true,
            adv: Some(3000),
            dec: Some(300),
            breadth_stale: true,
            spread20: None,
            hs300_price_pct: None,
            margin_pct_float: None,
            ah_premium: None,
            valuation_scissors: None,
        });
        for (key, reason) in [
            ("sentiment:temperature", "TEMPERATURE_INPUT_STALE"),
            ("sentiment:volume", "VOLUME_STALE"),
            ("sentiment:breadth", "BREADTH_STALE"),
        ] {
            let o = review
                .market
                .iter()
                .find(|o| o.key == key)
                .unwrap_or_else(|| panic!("缺少 {key}"));
            assert_eq!(o.status, Status::Stale, "{key}");
            assert!(o.value.is_none(), "{key} 过期时不得输出冻结数值");
            assert_eq!(o.reason, reason, "{key}");
        }
        assert!(review.summary.contains("市场温度：数据过期"));
        assert!(review.summary.contains("量能：数据过期"));
        assert!(review.summary.contains("涨跌家数：数据过期"));
        assert!(review.conflicts.is_empty(), "冻结温度不得触发情绪/估值冲突");
    }

    #[test]
    fn partial_stale_only_disables_that_observation() {
        let review = build_review(&ReviewInput {
            eval: EVAL,
            pe_series: vec![("000300", "沪深300", None)],
            dividend_rows: &[],
            bond: &[],
            temperature: Some(50.0),
            temperature_stale: false,
            vol_pct: None,
            vol_stale: false,
            adv: Some(1500),
            dec: Some(1500),
            breadth_stale: true,
            spread20: None,
            hs300_price_pct: None,
            margin_pct_float: None,
            ah_premium: None,
            valuation_scissors: None,
        });
        let volume = review
            .market
            .iter()
            .find(|o| o.key == "sentiment:volume")
            .unwrap();
        let breadth = review
            .market
            .iter()
            .find(|o| o.key == "sentiment:breadth")
            .unwrap();
        assert_eq!(volume.status, Status::Missing);
        assert_eq!(breadth.status, Status::Stale);
        assert!(breadth.value.is_none());
        assert!(review.badge.contains("量能缺失"));
    }

    #[test]
    fn review_pe_missing_keeps_valuation_unknown_and_no_directives() {
        let review = build_review(&ReviewInput {
            eval: EVAL,
            pe_series: vec![("000300", "沪深300", None)],
            dividend_rows: &[],
            bond: &[],
            temperature: Some(50.0),
            temperature_stale: false,
            vol_pct: Some(0.5),
            vol_stale: false,
            adv: Some(1500),
            dec: Some(1500),
            breadth_stale: false,
            spread20: None,
            hs300_price_pct: None,
            margin_pct_float: None,
            ah_premium: None,
            valuation_scissors: None,
        });
        assert_eq!(review.pe[0].status, Status::Missing);
        assert!(review.pe[0].pct.is_none());
        assert_eq!(review.dividend_spread.reason, "DIV_SERIES_EMPTY");
        assert_eq!(review.earnings_spread.reason, "PE_SERIES_EMPTY");
        assert_eq!(
            review
                .market
                .iter()
                .find(|o| o.key == "structure:spread20")
                .unwrap()
                .reason,
            "SPREAD20_UNAVAILABLE"
        );
        assert!(
            !review.summary.contains("加仓")
                && !review.summary.contains("减仓")
                && !review.summary.contains("仓位比例"),
            "任何渠道不得出现加减仓/仓位比例：{}",
            review.summary
        );
        assert!(
            review.summary.contains("只陈述证据与缺口"),
            "摘要必须声明无指令：{}",
            review.summary
        );
    }

    /// A5 反例：同一日期出现 3 和 100 两个冲突值 → 无论顺序如何结果一致，
    /// 且都不得输出「可用的历史高位/低位」。
    #[test]
    fn pe_conflict_values_are_order_independent_and_never_band() {
        // 600 个正常日（升序，当前=最高），最后一天给出两个冲突值 3 和 100。
        let eval = EVAL;
        let mut base = series_asc(600, 10.0, eval);
        base.pop();
        let last_day = ymd(eval);
        // 顺序 1：…3, 100
        let mut a = base.clone();
        a.push((last_day.clone(), 3.0));
        a.push((last_day.clone(), 100.0));
        let ra = pe_assess("000300", "沪深300", Some(&a), eval);
        // 顺序 2：…100, 3
        let mut b = base.clone();
        b.push((last_day.clone(), 100.0));
        b.push((last_day.clone(), 3.0));
        let rb = pe_assess("000300", "沪深300", Some(&b), eval);
        // 顺序无关：两者状态/原因/分档一致
        assert_eq!(ra.status, rb.status);
        assert_eq!(ra.reason, rb.reason);
        assert_eq!(ra.band, rb.band);
        assert_eq!(ra.pe, rb.pe);
        // 最新日期被冲突污染 → 不出可用分档
        assert_eq!(ra.status, Status::Missing);
        assert_eq!(ra.reason, "PE_VALUE_CONFLICT");
        assert!(ra.band.is_none() && ra.pct.is_none());
        assert!(ra.detail.contains("冲突"));
        // 正常序列对照：冲突消除后仍能输出可用分档（这里用不带冲突的序列）
        let clean = series_asc(600, 10.0, eval);
        let rc = pe_assess("000300", "沪深300", Some(&clean), eval);
        assert_eq!(rc.status, Status::Available);
        assert!(rc.band.is_some());
    }

    /// A5：中间日期冲突单独剔除，不影响其余样本的可用分位。
    #[test]
    fn mid_series_conflict_dates_are_dropped_but_series_stays_usable() {
        let eval = EVAL;
        let mut raw = series_asc(600, 10.0, eval);
        // 中间某日给两个冲突值（该日被剔除），首尾不动
        let mid_day = ymd(eval - chrono::Duration::days(300));
        raw.push((mid_day.clone(), 99.0));
        let t = pe_assess("000300", "沪深300", Some(&raw), eval);
        assert_eq!(t.status, Status::Available);
        assert!(t.detail.contains("冲突"));
        assert!(t.band.is_some());
    }

    /// A5 反例：parse_ymd 拒绝尾随垃圾/非法日历日期；多字节输入不 panic。
    #[test]
    fn parse_ymd_strict_calendar_and_no_panic() {
        assert_eq!(parse_ymd("2026-11-18garbage"), None);
        assert_eq!(parse_ymd("2026-02-31"), None);
        assert_eq!(parse_ymd("2026-13-01"), None);
        // 多字节尾巴：不得 panic，也不得误判
        assert_eq!(parse_ymd("2026-1-1中"), None);
        assert_eq!(parse_ymd("2026-11-18中"), None);
        // 合法形态保持
        assert_eq!(parse_ymd("2026-11-18"), Some(date(2026, 11, 18)));
        assert_eq!(parse_ymd("2026-11-18 00:00:00"), Some(date(2026, 11, 18)));
        assert_eq!(parse_ymd("20261118导出"), Some(date(2026, 11, 18)));
    }

    /// A5：股息率差与盈利收益率差的任务书数值反例。
    #[test]
    fn spreads_match_task_book_example() {
        let d = ymd(EVAL - Duration::days(1));
        let pe = vec![(d.clone(), 10.0f64)];
        let div = vec![(d.clone(), 3.0f64)];
        let bond = vec![(d.clone(), 2.5f64)];
        let ds = dividend_spread(&div, &bond, EVAL);
        assert!((ds.value.unwrap() - 0.5).abs() < 1e-9, "股息率差 +0.5");
        let es = earnings_spread(&pe, &bond, EVAL);
        assert!((es.value.unwrap() - 7.5).abs() < 1e-9, "盈利收益率差 +7.5");
    }

    /// A5：真零是有效事实（股息率 0% → 价差 −2.5 个百分点），与缺失分开；
    /// 域外负值有独立过滤原因；空序列又是另一分支。
    #[test]
    fn true_zero_is_a_fact_and_distinguished_from_missing() {
        let bond = vec![(ymd(EVAL - Duration::days(1)), 2.5f64)];

        // 真零：股息率 0% 是有效值 → 价差 −2.5（不静默过滤、不当缺失）。
        let div0 = vec![(ymd(EVAL - Duration::days(1)), 0.0f64)];
        let ds0 = dividend_spread(&div0, &bond, EVAL);
        assert_eq!(ds0.status, Status::Available);
        assert_eq!(ds0.reason, "OK");
        let v = ds0.value.expect("真零必须产出价差");
        assert!((v - (-2.5)).abs() < 1e-9, "0−2.5 = −2.5，实际 {v}");

        // 域外负值：过滤并给出独立原因（不是缺失、不是真零参与）。
        let divneg = vec![(ymd(EVAL - Duration::days(1)), -1.0f64)];
        let dsneg = dividend_spread(&divneg, &bond, EVAL);
        assert_eq!(dsneg.reason, "DIV_SERIES_EMPTY");
        assert!(dsneg.detail.contains("域外数值"), "{}", dsneg.detail);

        // 空序列：无域外说明，与上面两种可区分。
        let ds2 = dividend_spread(&[], &bond, EVAL);
        assert_eq!(ds2.reason, "DIV_SERIES_EMPTY");
        assert!(!ds2.detail.contains("域外数值"), "{}", ds2.detail);
    }

    /// A5 反例：最新共同候选日（11-18）股息率 3%/5% 冲突、同日国债 2.5%，
    /// 11-17 历史差 +0.5。交换行顺序结果一致；当期不得为 Available/OK +0.5，
    /// 较早合法值只能单列为历史参考。
    #[test]
    fn spread_latest_conflict_is_unavailable_with_history_reference() {
        let eval = date(2026, 11, 18);
        let mut div: Vec<(String, f64)> = series_asc(300, 3.0, eval)
            .into_iter()
            .map(|(d, _)| (d, 3.0))
            .collect();
        let mut bond: Vec<(String, f64)> = series_asc(300, 2.5, eval)
            .into_iter()
            .map(|(d, _)| (d, 2.5))
            .collect();
        let last = ymd(eval);
        let prev = ymd(eval - Duration::days(1));
        // 11-17 历史 +0.5 已由 series 覆盖；11-18 冲突。
        div.retain(|(d, _)| d != &last);
        div.push((last.clone(), 3.0));
        div.push((last.clone(), 5.0));
        bond.retain(|(d, _)| d != &last);
        bond.push((last.clone(), 2.5));
        let a = dividend_spread(&div, &bond, eval);
        // 交换冲突行顺序
        let mut swapped = div.clone();
        swapped.retain(|(d, v)| !(d == &last && *v == 3.0));
        swapped.insert(swapped.len() - 1, (last.clone(), 3.0));
        let b = dividend_spread(&swapped, &bond, eval);
        for s in [&a, &b] {
            assert_eq!(s.status, Status::Missing, "最新共同候选日冲突不得可用：{s:?}");
            assert_eq!(s.reason, "SPREAD_DATE_CONFLICT");
            assert!(s.value.is_none(), "当期值必须为空");
            assert_eq!(s.as_of.as_deref(), Some(last.as_str()));
            assert!((s.history_value.unwrap() - 0.5).abs() < 1e-9);
            assert_eq!(s.history_as_of.as_deref(), Some(prev.as_str()));
            assert!(s.detail.contains("历史参考"));
        }
    }

    /// P0.3：最新共同候选日的股息率为 -1 哨兵（缺失）时，不得回退到更早日期。
    #[test]
    fn dividend_spread_latest_sentinel_does_not_fallback() {
        let eval = date(2026, 11, 24);
        let mut div = series_asc(30, 3.0, eval);
        div.retain(|(d, _)| d != &ymd(eval));
        div.push((ymd(eval), -1.0));
        let bond = series_asc(30, 2.0, eval);
        let s = dividend_spread(&div, &bond, eval);
        assert_eq!(s.status, Status::Missing);
        assert_eq!(s.reason, "SPREAD_LATEST_INVALID");
        assert!(s.value.is_none(), "不得用较早日期冒充当期");
        assert_eq!(s.as_of.as_deref(), Some(ymd(eval).as_str()));
    }

    /// A5 反例：PE 最新日冲突后，下一日域外值（10001）不能把冲突掩盖成正常结论。
    #[test]
    fn pe_next_day_out_of_domain_does_not_mask_conflict() {
        let eval = date(2026, 11, 19);
        let mut raw = series_asc(600, 10.0, eval);
        raw.retain(|(d, _)| d != &ymd(eval - Duration::days(1)) && d != &ymd(eval));
        raw.push((ymd(eval - Duration::days(1)), 3.0));
        raw.push((ymd(eval - Duration::days(1)), 100.0));
        raw.push((ymd(eval), 10001.0));
        let a = pe_assess("000300", "沪深300", Some(&raw), eval);
        assert_eq!(a.status, Status::Missing);
        assert_eq!(a.reason, "PE_VALUE_CONFLICT");
        assert!(a.pe.is_none() && a.band.is_none());
        assert!(a.detail.contains("历史参考"), "{}", a.detail);

        // 最新日只有域外值（无冲突）→ 也不得用更早值冒充当期。
        let mut raw2 = series_asc(600, 10.0, eval);
        raw2.retain(|(d, _)| d != &ymd(eval));
        raw2.push((ymd(eval), 10001.0));
        let b = pe_assess("000300", "沪深300", Some(&raw2), eval);
        assert_eq!(b.status, Status::Missing);
        assert_eq!(b.reason, "PE_LATEST_INVALID");
        assert!(b.pe.is_none() && b.band.is_none());
    }

    /// A5：极小正 PE 参与 100/PE 产生非有限/超域派生值 → 当期不可用。
    #[test]
    fn earnings_spread_rejects_tiny_pe_derived_values() {
        let d = ymd(EVAL - Duration::days(1));
        let bond = vec![(d.clone(), 2.5f64)];
        // 低于 PE_MIN 的极小正值在输入域即被拒绝，不参与 100/PE。
        let tiny = vec![(d.clone(), 1e-12f64)];
        let es_tiny = earnings_spread(&tiny, &bond, EVAL);
        assert_eq!(es_tiny.reason, "PE_SERIES_EMPTY");
        assert!(es_tiny.value.is_none());

        // 通过输入域但派生值超出合理上限 → 派生值校验拒绝。
        let pe = vec![(d.clone(), 0.0101f64)];
        let es = earnings_spread(&pe, &bond, EVAL);
        assert_eq!(es.status, Status::Missing);
        assert_eq!(es.reason, "SPREAD_DERIVED_INVALID");
        assert!(es.value.is_none());

        // PE=0 直接被域过滤；不能参与 100/PE。
        let zero = vec![(d.clone(), 0.0f64)];
        let es0 = earnings_spread(&zero, &bond, EVAL);
        assert_eq!(es0.reason, "PE_SERIES_EMPTY");
    }

    /// A5：日期解析拒绝分散数字/尾随垃圾，接受完整时间格式。
    #[test]
    fn parse_ymd_rejects_scattered_digits_and_bad_time_suffix() {
        assert_eq!(parse_ymd("xx2026oo11zz18"), None);
        assert_eq!(parse_ymd("2026-11-18Tgarbage"), None);
        assert_eq!(parse_ymd("2026-11-18T00:00:00garbage"), None);
        assert_eq!(parse_ymd("2026-11-18 00:00"), Some(date(2026, 11, 18)));
        assert_eq!(parse_ymd("2026-11-18T00:00:00"), Some(date(2026, 11, 18)));
        assert_eq!(parse_ymd("20261118导出"), Some(date(2026, 11, 18)));
    }

    #[test]
    fn conflicts_distinguish_core_broad_indices_from_style_indices() {
        let div: Vec<(String, f64)> = series_asc(300, 3.0, EVAL)
            .into_iter()
            .map(|(d, _)| (d, 3.0f64))
            .collect();
        let bond: Vec<(String, f64)> = series_asc(300, 2.5, EVAL)
            .into_iter()
            .map(|(d, _)| (d, 2.5f64))
            .collect();
        // 沪深300 处于历史中段（当前 PE 为中位数）
        let mut mid_pe = series_asc(600, 10.0, EVAL);
        let mid_val = mid_pe[300].1;
        mid_pe.last_mut().unwrap().1 = mid_val;
        // 仅风格指数创业板50处于历史高位
        let high_style_pe = series_asc(600, 20.0, EVAL);

        let no_market_conflict = build_review(&ReviewInput {
            eval: EVAL,
            pe_series: vec![
                ("000300", "沪深300", Some(&mid_pe[..])),
                ("399673", "创业板50", Some(&high_style_pe[..])),
            ],
            dividend_rows: &div,
            bond: &bond,
            temperature: Some(20.0),
            temperature_stale: false,
            vol_pct: Some(0.2),
            vol_stale: false,
            adv: Some(1000),
            dec: Some(2000),
            breadth_stale: false,
            spread20: Some(0.03),
            hs300_price_pct: Some(0.50),
            margin_pct_float: None,
            ah_premium: None,
            valuation_scissors: None,
        });
        assert!(
            no_market_conflict.conflicts.is_empty(),
            "核心宽基未极端时单一风格指数不得触发全市场冲突：{:?}",
            no_market_conflict.conflicts
        );

        let core_conflict = build_review(&ReviewInput {
            eval: EVAL,
            pe_series: vec![
                ("000300", "沪深300", Some(&high_style_pe[..])),
                ("399673", "创业板50", Some(&mid_pe[..])),
            ],
            dividend_rows: &div,
            bond: &bond,
            temperature: Some(20.0),
            temperature_stale: false,
            vol_pct: Some(0.2),
            vol_stale: false,
            adv: Some(1000),
            dec: Some(2000),
            breadth_stale: false,
            spread20: Some(0.03),
            hs300_price_pct: Some(0.90),
            margin_pct_float: None,
            ah_premium: None,
            valuation_scissors: None,
        });
        assert!(
            core_conflict.conflicts.iter().any(|c| c.contains("沪深300")),
            "核心宽基高位与冰点并存应点名具体宽基：{:?}",
            core_conflict.conflicts
        );
    }

    #[test]
    fn macro_tier1_observations_emit_all_four_margin_bands_and_scissors() {
        for (pct, expected_band) in [
            (1.8, "低杠杆 (<2.0%)"),
            (2.5, "中性 (2.0%-3.0%)"),
            (3.4, "偏高 (3.0%-4.0%)"),
            (4.2, "极高 (>=4.0%)"),
        ] {
            let review = build_review(&ReviewInput {
                eval: EVAL,
                pe_series: vec![("000300", "沪深300", None)],
                dividend_rows: &[],
                bond: &[],
                temperature: None,
                temperature_stale: false,
                vol_pct: None,
                vol_stale: false,
                adv: None,
                dec: None,
                breadth_stale: false,
                spread20: None,
                hs300_price_pct: None,
                margin_pct_float: Some((pct, "2026-11-18".into())),
                ah_premium: Some((134.5, "2026-11-18".into())),
                valuation_scissors: Some((16.2, "2026-11-18".into())),
            });
            let margin = review
                .market
                .iter()
                .find(|o| o.key == "macro:margin_pct_float")
                .unwrap();
            assert_eq!(margin.band.as_deref(), Some(expected_band));
            let ah = review
                .market
                .iter()
                .find(|o| o.key == "macro:ah_premium")
                .unwrap();
            assert_eq!(ah.status, Status::Available);
            assert_eq!(ah.value.as_deref(), Some("134.50"));
            let sci = review
                .market
                .iter()
                .find(|o| o.key == "macro:valuation_scissors")
                .unwrap();
            assert_eq!(sci.band.as_deref(), Some("风格估值剪刀差偏阔"));
            assert!(review.buffett_index.is_none());
            assert!(review.supply_demand.is_none());
        }
    }

    #[test]
    fn valuation_scissors_requires_same_day_available_pe() {
        let core = series_asc(600, 10.0, EVAL);
        let style = series_asc(600, 20.0, EVAL);
        let (spread, as_of) = valuation_scissors_from_series(Some(&core), Some(&style), EVAL)
            .expect("同日双 PE 可用时应算出剪刀差");
        assert!((spread - 10.0).abs() < 1e-9);
        assert_eq!(as_of, ymd(EVAL));

        let mut sentinel = core.clone();
        sentinel.last_mut().unwrap().1 = -1.0;
        let core_assess = pe_assess("000300", "沪深300", Some(&sentinel), EVAL);
        assert_eq!(core_assess.status, Status::Missing, "最新日 -1 不得被跳过");
        assert_eq!(core_assess.reason, "PE_LATEST_INVALID");
        assert!(valuation_scissors_from_series(Some(&sentinel), Some(&style), EVAL).is_none());

        let mut shorter_style = style.clone();
        shorter_style.pop();
        assert!(
            valuation_scissors_from_series(Some(&core), Some(&shorter_style), EVAL).is_none(),
            "两指数 PE 日期不同不得出数"
        );

        let later = EVAL + Duration::days(10);
        assert!(
            valuation_scissors_from_series(Some(&core), Some(&style), later).is_none(),
            "过期 PE 不得出剪刀差"
        );

        let short_core = series_asc(400, 10.0, EVAL);
        assert!(
            valuation_scissors_from_series(Some(&short_core), Some(&style), EVAL).is_none(),
            "样本不足不得出数"
        );
        assert!(valuation_scissors_from_series(None, Some(&style), EVAL).is_none());
    }
}
