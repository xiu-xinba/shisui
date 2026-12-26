//! 拾穗只读上下文装配器：把客观事实、既有算法参考（advisory_only）与用户画像脱敏写入隔离 context.json。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::Serialize;

use crate::core::advisor_profile::{AdvisorConfig, AdvisorStyleInfo, InvestorProfile};
use crate::core::app_prefs::DisciplinePrefs;
use crate::core::data::{MarketSnapshot, QuotePoint};
use crate::core::signals::{TechTone, TechView};
use crate::core::store::{self, Holding};
use crate::core::valuation::Status;

#[derive(Clone, Debug, Serialize)]
pub struct MetricField<T: Serialize> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<T>,
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub as_of: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PortfolioItemFact {
    pub code: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pnl_pct: Option<f64>,
    /// 仅当 share_absolute_amounts = true 时输出，否则省略（防隐私泄漏）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shares: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_price: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub market_value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_total: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PortfolioSummaryFact {
    pub holdings_count: usize,
    pub top1_weight_pct: Option<f64>,
    pub top3_weight_pct: Option<f64>,
    pub total_pnl_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_market_value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_cost: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct IndexFact {
    pub name: String,
    pub price: f64,
    pub pct: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct MarketObjectiveFacts {
    pub core_date: String,
    pub trade_date: String,
    pub data_mode: String,
    pub stale: bool,
    pub indices: Vec<IndexFact>,
    pub amount_yi: MetricField<f64>,
    pub bond10_pct: MetricField<f64>,
    pub margin_rzye_yi: MetricField<f64>,
    pub margin_pct_float: MetricField<f64>,
    pub breadth_adv: Option<u32>,
    pub breadth_dec: Option<u32>,
    pub breadth_status: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct HistoryBriefItem {
    pub date: String,
    pub summary: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ObjectiveFacts {
    pub share_absolute_amounts: bool,
    pub portfolio: Vec<PortfolioItemFact>,
    pub portfolio_summary: PortfolioSummaryFact,
    pub market: MarketObjectiveFacts,
    pub discipline_commitments: DisciplinePrefs,
    pub history_briefs: Vec<HistoryBriefItem>,
}

#[derive(Clone, Debug, Serialize)]
pub struct LegacyTechRef {
    pub code: String,
    pub name: String,
    pub tone: String,
    pub reasons: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct LegacyPeRef {
    pub name: String,
    pub pe: Option<f64>,
    pub pct: Option<f64>,
    pub band: Option<String>,
    pub as_of: Option<String>,
    pub status: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct LegacyAlgoReferences {
    pub advisory_only: bool,
    pub disclaimer: &'static str,
    pub temperature: MetricField<f64>,
    pub band: Option<String>,
    pub rule_badge: Option<String>,
    pub rule_summary: Option<String>,
    pub pe_references: Vec<LegacyPeRef>,
    pub tech_observations: Vec<LegacyTechRef>,
}

#[derive(Clone, Debug, Serialize)]
pub struct UserContextBlock {
    pub profile: InvestorProfile,
    pub style: AdvisorStyleInfo,
    pub allow_web_search: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct AdvisorContextPacket {
    pub schema_version: &'static str,
    pub generated_at: String,
    pub report_date: Option<String>,
    pub objective_facts: ObjectiveFacts,
    pub legacy_algo_references: LegacyAlgoReferences,
    pub user_context: UserContextBlock,
}

pub struct AdvisorContextInput<'a> {
    pub report_date: Option<&'a str>,
    pub snap: Option<&'a MarketSnapshot>,
    pub holdings: &'a [Holding],
    pub quotes: &'a [QuotePoint],
    pub tech_views: &'a [TechView],
    pub discipline: DisciplinePrefs,
    pub config: &'a AdvisorConfig,
    pub style: &'a AdvisorStyleInfo,
    pub history_briefs: Vec<HistoryBriefItem>,
}

const LEGACY_ALGO_DISCLAIMER: &str =
    "以下指标（市场温度、PE分位、技术观察等）仅作拾穗本地规则参考（advisory_only），不作为独立投资决策依据，AI 顾问可质疑或推翻。";

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn finite_opt(v: Option<f64>) -> Option<f64> {
    v.filter(|x| x.is_finite())
}

fn metric_missing<T: Serialize>(reason: Option<String>) -> MetricField<T> {
    MetricField {
        value: None,
        status: "missing",
        as_of: None,
        reason,
    }
}

fn metric_from_flag(
    val: f64,
    missing: bool,
    stale: bool,
    as_of: Option<String>,
    reason: Option<String>,
) -> MetricField<f64> {
    if missing || !val.is_finite() {
        return metric_missing(reason);
    }
    MetricField {
        value: Some(round2(val)),
        status: if stale { "stale" } else { "available" },
        as_of,
        reason: if stale { reason } else { None },
    }
}

fn status_str(st: Status) -> &'static str {
    match st {
        Status::Available => "available",
        Status::Stale => "stale",
        Status::Missing => "missing",
        Status::InsufficientSample => "insufficient_sample",
        Status::NotApplicable => "not_applicable",
    }
}

fn tech_tone_str(t: TechTone) -> &'static str {
    match t {
        TechTone::Strong => "strong",
        TechTone::Weak => "weak",
        TechTone::Neutral => "neutral",
    }
}

pub fn build_advisor_context(input: AdvisorContextInput<'_>) -> AdvisorContextPacket {
    let share_abs = input.config.share_absolute_amounts;
    let quote_map: BTreeMap<&str, &QuotePoint> = input
        .quotes
        .iter()
        .map(|q| (q.code.trim(), q))
        .collect();

    // 第一遍：按每只持仓计算市值与盈亏基础（仅用于比例计算，绝不盲目外泄绝对额）。
    struct RawRow<'a> {
        h: &'a Holding,
        price: Option<f64>,
        quote_date: Option<String>,
        mv: Option<f64>,
        cost_total: Option<f64>,
        pnl_pct: Option<f64>,
    }

    let mut rows: Vec<RawRow<'_>> = Vec::with_capacity(input.holdings.len());
    let mut total_mv = 0.0_f64;
    let mut mv_count = 0usize;
    let mut total_cost = 0.0_f64;
    let mut cost_count = 0usize;
    let mut pnl_mv = 0.0_f64;
    let mut pnl_cost = 0.0_f64;

    for h in input.holdings {
        let q = quote_map.get(h.code.trim()).copied();
        let price = q.and_then(|qp| finite_opt(qp.price)).filter(|p| *p > 0.0);
        let quote_date = q
            .map(|qp| qp.date.trim())
            .filter(|d| !d.is_empty())
            .map(|d| d.to_string());
        let shares_ok = h.shares.is_finite() && h.shares > 0.0;
        let cost_ok = h.cost.is_finite() && h.cost > 0.0;

        let mv = if shares_ok {
            price.map(|p| p * h.shares)
        } else {
            None
        };
        let cost_total = if shares_ok && cost_ok {
            Some(h.cost * h.shares)
        } else {
            None
        };
        let pnl_pct = match (price, cost_ok) {
            (Some(p), true) => Some(round2((p / h.cost - 1.0) * 100.0)),
            _ => None,
        };

        if let Some(m) = mv {
            total_mv += m;
            mv_count += 1;
        }
        if let Some(ct) = cost_total {
            total_cost += ct;
            cost_count += 1;
        }
        if let (Some(m), Some(ct)) = (mv, cost_total) {
            pnl_mv += m;
            pnl_cost += ct;
        }
        rows.push(RawRow {
            h,
            price,
            quote_date,
            mv,
            cost_total,
            pnl_pct,
        });
    }

    let mut weights: Vec<f64> = Vec::new();
    let mut portfolio = Vec::with_capacity(rows.len());
    for r in rows {
        let weight_pct = if total_mv > 0.0 {
            r.mv.map(|m| {
                let w = round2(m / total_mv * 100.0);
                weights.push(w);
                w
            })
        } else {
            None
        };
        portfolio.push(PortfolioItemFact {
            code: r.h.code.clone(),
            name: r.h.name.clone(),
            price: r.price,
            quote_date: r.quote_date,
            weight_pct,
            pnl_pct: r.pnl_pct,
            shares: if share_abs && r.h.shares.is_finite() {
                Some(r.h.shares)
            } else {
                None
            },
            cost_price: if share_abs && r.h.cost.is_finite() && r.h.cost > 0.0 {
                Some(r.h.cost)
            } else {
                None
            },
            market_value: if share_abs { r.mv.map(round2) } else { None },
            cost_total: if share_abs {
                r.cost_total.map(round2)
            } else {
                None
            },
        });
    }
    weights.sort_by(|a, b| b.total_cmp(a));
    let top1_weight_pct = weights.first().copied();
    let top3_weight_pct = if weights.is_empty() {
        None
    } else {
        Some(round2(weights.iter().take(3).sum()))
    };
    let total_pnl_pct = if pnl_cost > 0.0 && pnl_mv.is_finite() {
        Some(round2((pnl_mv / pnl_cost - 1.0) * 100.0))
    } else {
        None
    };

    let portfolio_summary = PortfolioSummaryFact {
        holdings_count: input.holdings.len(),
        top1_weight_pct,
        top3_weight_pct,
        total_pnl_pct,
        total_market_value: if share_abs && mv_count > 0 {
            Some(round2(total_mv))
        } else {
            None
        },
        total_cost: if share_abs && cost_count > 0 {
            Some(round2(total_cost))
        } else {
            None
        },
    };

    let (market, legacy_algo_references) = match input.snap {
        Some(snap) => {
            let core_as_of = if snap.core_date.trim().is_empty() {
                None
            } else {
                Some(snap.core_date.clone())
            };
            let amount_yi = metric_from_flag(
                snap.amount_yi,
                snap.amount_missing,
                snap.core_quote_stale,
                core_as_of.clone(),
                None,
            );
            let bond10_pct = match finite_opt(snap.bond10) {
                Some(b) => MetricField {
                    value: Some(round2(b)),
                    status: "available",
                    as_of: snap.bond_as_of.clone(),
                    reason: None,
                },
                None => metric_missing(Some("bond10_unavailable".to_string())),
            };
            let (margin_rzye_yi, margin_pct_float) = match &snap.margin {
                Some(m) => {
                    let as_of = if m.as_of.trim().is_empty() {
                        None
                    } else {
                        Some(m.as_of.clone())
                    };
                    let rzye = match finite_opt(m.rzye_yi) {
                        Some(v) => MetricField {
                            value: Some(round2(v)),
                            status: "available",
                            as_of: as_of.clone(),
                            reason: None,
                        },
                        None => metric_missing(Some("margin_rzye_missing".to_string())),
                    };
                    let pct = match finite_opt(m.pct_float) {
                        Some(v) => MetricField {
                            value: Some(round2(v)),
                            status: "available",
                            as_of,
                            reason: None,
                        },
                        None => metric_missing(Some("margin_pct_float_missing".to_string())),
                    };
                    (rzye, pct)
                }
                None => (
                    metric_missing(Some("margin_unavailable".to_string())),
                    metric_missing(Some("margin_unavailable".to_string())),
                ),
            };
            let (breadth_adv, breadth_dec, breadth_status) = if snap.breadth_missing {
                (None, None, "missing")
            } else if snap.breadth_stale {
                (Some(snap.adv), Some(snap.dec), "stale")
            } else {
                (Some(snap.adv), Some(snap.dec), "available")
            };
            let market = MarketObjectiveFacts {
                core_date: snap.core_date.clone(),
                trade_date: snap.trade_date.clone(),
                data_mode: if snap.data_mode.trim().is_empty() {
                    "unknown".to_string()
                } else {
                    snap.data_mode.clone()
                },
                stale: snap.stale,
                indices: snap
                    .indices
                    .iter()
                    .filter(|i| i.price.is_finite() && i.pct.is_finite())
                    .map(|i| IndexFact {
                        name: i.name.clone(),
                        price: round2(i.price),
                        // MarketSnapshot.indices[i].pct 为小数比例（如 +1.25% 存为 0.0125），
                        // 输出到 context.json 须换算为百分点数，与 report.rs 保持一致。
                        pct: round2(i.pct * 100.0),
                    })
                    .collect(),
                amount_yi,
                bond10_pct,
                margin_rzye_yi,
                margin_pct_float,
                breadth_adv,
                breadth_dec,
                breadth_status,
            };

            // macro_feeds.rs 在 temperature_stale==true 时会将数值置零哨兵；
            // 与 valuation.rs / report.rs 保持一致，过期或缺失时均不输出伪造 0.0。
            let temperature = if snap.temperature_missing || snap.temperature_stale {
                MetricField {
                    value: None,
                    status: if snap.temperature_missing {
                        "missing"
                    } else {
                        "stale"
                    },
                    as_of: core_as_of,
                    reason: if snap.temperature_reason.trim().is_empty() {
                        None
                    } else {
                        Some(snap.temperature_reason.clone())
                    },
                }
            } else {
                metric_from_flag(
                    snap.temperature,
                    false,
                    false,
                    core_as_of,
                    if snap.temperature_reason.trim().is_empty() {
                        None
                    } else {
                        Some(snap.temperature_reason.clone())
                    },
                )
            };
            let pe_references = snap
                .review
                .pe
                .iter()
                .map(|p| LegacyPeRef {
                    name: p.name.clone(),
                    pe: finite_opt(p.pe).map(round2),
                    pct: finite_opt(p.pct).map(|v| round2(v * 100.0)),
                    band: p.band.clone(),
                    as_of: p.as_of.clone(),
                    status: status_str(p.status).to_string(),
                })
                .collect();
            let tech_observations = input
                .tech_views
                .iter()
                .map(|t| LegacyTechRef {
                    code: t.code.clone(),
                    name: t.name.clone(),
                    tone: tech_tone_str(t.tone).to_string(),
                    reasons: t.observations.iter().map(|o| o.label.clone()).collect(),
                })
                .collect();
            let legacy = LegacyAlgoReferences {
                advisory_only: true,
                disclaimer: LEGACY_ALGO_DISCLAIMER,
                temperature,
                band: if snap.temperature_missing || snap.band.is_empty() {
                    None
                } else {
                    Some(snap.band.to_string())
                },
                rule_badge: if snap.review.badge.trim().is_empty() {
                    None
                } else {
                    Some(snap.review.badge.clone())
                },
                rule_summary: if snap.review.summary.trim().is_empty() {
                    None
                } else {
                    Some(snap.review.summary.clone())
                },
                pe_references,
                tech_observations,
            };
            (market, legacy)
        }
        None => {
            let market = MarketObjectiveFacts {
                core_date: String::new(),
                trade_date: String::new(),
                data_mode: "unavailable".to_string(),
                stale: true,
                indices: Vec::new(),
                amount_yi: metric_missing(Some("snapshot_unavailable".to_string())),
                bond10_pct: metric_missing(Some("snapshot_unavailable".to_string())),
                margin_rzye_yi: metric_missing(Some("snapshot_unavailable".to_string())),
                margin_pct_float: metric_missing(Some("snapshot_unavailable".to_string())),
                breadth_adv: None,
                breadth_dec: None,
                breadth_status: "missing",
            };
            let tech_observations = input
                .tech_views
                .iter()
                .map(|t| LegacyTechRef {
                    code: t.code.clone(),
                    name: t.name.clone(),
                    tone: tech_tone_str(t.tone).to_string(),
                    reasons: t.observations.iter().map(|o| o.label.clone()).collect(),
                })
                .collect();
            let legacy = LegacyAlgoReferences {
                advisory_only: true,
                disclaimer: LEGACY_ALGO_DISCLAIMER,
                temperature: metric_missing(Some("snapshot_unavailable".to_string())),
                band: None,
                rule_badge: None,
                rule_summary: None,
                pe_references: Vec::new(),
                tech_observations,
            };
            (market, legacy)
        }
    };

    AdvisorContextPacket {
        schema_version: "shisui-advisor-context/1",
        generated_at: Utc::now().to_rfc3339(),
        report_date: input.report_date.map(|s| s.to_string()),
        objective_facts: ObjectiveFacts {
            share_absolute_amounts: share_abs,
            portfolio,
            portfolio_summary,
            market,
            discipline_commitments: input.discipline,
            history_briefs: input.history_briefs,
        },
        legacy_algo_references,
        user_context: UserContextBlock {
            profile: input.config.profile.clone(),
            style: input.style.clone(),
            allow_web_search: input.config.allow_web_search,
        },
    }
}

/// 抽取历史研报的紧凑摘要（单期最多 400 字，防止上下文膨胀）。
fn extract_report_brief(content: &str) -> String {
    let mut lines = Vec::new();
    let mut in_comment = false;
    for raw in content.lines() {
        let trimmed = raw.trim();
        if trimmed.starts_with("<!--") {
            if !trimmed.ends_with("-->") {
                in_comment = true;
            }
            continue;
        }
        if in_comment {
            if trimmed.ends_with("-->") {
                in_comment = false;
            }
            continue;
        }
        if trimmed.is_empty() || trimmed == "---" {
            continue;
        }
        lines.push(trimmed);
        if lines.len() >= 6 {
            break;
        }
    }
    let joined = lines.join(" | ");
    let mut out = String::new();
    for (idx, ch) in joined.chars().enumerate() {
        if idx >= 400 {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
pub fn collect_recent_history_briefs(reports_dir: &Path, limit: usize) -> Vec<HistoryBriefItem> {
    collect_recent_history_briefs_excluding(reports_dir, limit, None)
}

pub fn collect_recent_history_briefs_excluding(
    reports_dir: &Path,
    limit: usize,
    exclude_date: Option<&str>,
) -> Vec<HistoryBriefItem> {
    if limit == 0 {
        return Vec::new();
    }
    let exclude_norm: Option<String> = exclude_date
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
            if digits.len() == 8 {
                format!("{}-{}-{}", &digits[0..4], &digits[4..6], &digits[6..8])
            } else {
                s.to_string()
            }
        });
    let Ok(rd) = std::fs::read_dir(reports_dir) else {
        return Vec::new();
    };
    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Some(rest) = name.strip_prefix("report_").and_then(|s| s.strip_suffix(".md")) {
            if rest.len() == 8 && rest.bytes().all(|b| b.is_ascii_digit()) {
                let date = format!("{}-{}-{}", &rest[0..4], &rest[4..6], &rest[6..8]);
                if exclude_norm.as_deref() == Some(date.as_str()) {
                    continue;
                }
                entries.push((date, path));
            }
        }
    }
    entries.sort_by(|a, b| b.0.cmp(&a.0));
    entries.truncate(limit);

    let mut out = Vec::with_capacity(entries.len());
    for (date, path) in entries {
        if let Ok(text) = std::fs::read_to_string(&path) {
            let summary = extract_report_brief(&text);
            if !summary.is_empty() {
                out.push(HistoryBriefItem { date, summary });
            }
        }
    }
    out
}

pub fn write_session_context_atomic(
    session_dir: &Path,
    packet: &AdvisorContextPacket,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(session_dir).map_err(|e| format!("创建隔离会话目录失败：{e}"))?;
    let bytes = serde_json::to_vec_pretty(packet)
        .map_err(|e| format!("序列化投顾上下文失败：{e}"))?;
    let target = session_dir.join("context.json");
    store::write_atomic(&target, &bytes).map_err(|e| format!("写入投顾上下文失败：{e:#}"))?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::advisor_profile::AdvisorConfig;

    fn sample_style() -> AdvisorStyleInfo {
        AdvisorStyleInfo {
            id: "lidaxiao-value".to_string(),
            name: "李大霄书籍稳健价值风".to_string(),
            description: "desc".to_string(),
            builtin: true,
            body: "style body".to_string(),
        }
    }

    #[test]
    fn privacy_mask_omits_all_absolute_amounts_when_disabled() {
        let holdings = vec![
            Holding {
                code: "510300".to_string(),
                name: "沪深300ETF".to_string(),
                cost: 3.456,
                shares: 12345.0,
                source: None,
                as_of: None,
            },
            Holding {
                code: "510880".to_string(),
                name: "红利ETF".to_string(),
                cost: 2.500,
                shares: 10000.0,
                source: None,
                as_of: None,
            },
        ];
        let quotes = vec![
            QuotePoint {
                code: "510300".to_string(),
                price: Some(3.700),
                date: "2026-12-25".to_string(),
                source: "sina".to_string(),
                error: None,
            },
            QuotePoint {
                code: "510880".to_string(),
                price: Some(2.600),
                date: "2026-12-25".to_string(),
                source: "sina".to_string(),
                error: None,
            },
        ];
        let mut cfg = AdvisorConfig {
            share_absolute_amounts: false,
            ..Default::default()
        };
        let style = sample_style();

        let masked = build_advisor_context(AdvisorContextInput {
            report_date: Some("2026-12-25"),
            snap: None,
            holdings: &holdings,
            quotes: &quotes,
            tech_views: &[],
            discipline: DisciplinePrefs::default(),
            config: &cfg,
            style: &style,
            history_briefs: vec![],
        });
        let masked_json = serde_json::to_string(&masked).unwrap();
        assert!(!masked.objective_facts.share_absolute_amounts);
        assert!(masked.objective_facts.portfolio[0].shares.is_none());
        assert!(masked.objective_facts.portfolio[0].market_value.is_none());
        assert!(masked.objective_facts.portfolio[0].cost_total.is_none());
        assert!(masked.objective_facts.portfolio_summary.total_market_value.is_none());
        assert!(masked.objective_facts.portfolio_summary.total_cost.is_none());
        assert!(!masked_json.contains("12345"), "脱敏输出不得包含真实份额：{masked_json}");
        assert!(!masked_json.contains("45676"), "脱敏输出不得包含真实市值：{masked_json}");
        assert!(masked.objective_facts.portfolio[0].weight_pct.unwrap() > 60.0);
        assert!(masked.objective_facts.portfolio[0].pnl_pct.unwrap() > 0.0);

        cfg.share_absolute_amounts = true;
        let unmasked = build_advisor_context(AdvisorContextInput {
            report_date: Some("2026-12-25"),
            snap: None,
            holdings: &holdings,
            quotes: &quotes,
            tech_views: &[],
            discipline: DisciplinePrefs::default(),
            config: &cfg,
            style: &style,
            history_briefs: vec![],
        });
        assert_eq!(unmasked.objective_facts.portfolio[0].shares, Some(12345.0));
        assert!(unmasked.objective_facts.portfolio_summary.total_market_value.is_some());
    }

    #[test]
    fn missing_and_stale_metrics_never_become_zero() {
        let snap = MarketSnapshot {
            core_date: "2026-12-25".to_string(),
            trade_date: "2026-12-25".to_string(),
            amount_missing: true,
            amount_yi: 0.0,
            temperature_missing: true,
            temperature: 0.0,
            bond10: None,
            breadth_missing: true,
            ..Default::default()
        };
        let cfg = AdvisorConfig::default();
        let style = sample_style();

        let pkt = build_advisor_context(AdvisorContextInput {
            report_date: Some("2026-12-25"),
            snap: Some(&snap),
            holdings: &[],
            quotes: &[],
            tech_views: &[],
            discipline: DisciplinePrefs::default(),
            config: &cfg,
            style: &style,
            history_briefs: vec![],
        });
        assert_eq!(pkt.objective_facts.market.amount_yi.value, None);
        assert_eq!(pkt.objective_facts.market.amount_yi.status, "missing");
        assert_eq!(pkt.objective_facts.market.bond10_pct.value, None);
        assert_eq!(pkt.objective_facts.market.bond10_pct.status, "missing");
        assert_eq!(pkt.legacy_algo_references.temperature.value, None);
        assert_eq!(pkt.legacy_algo_references.temperature.status, "missing");
        assert_eq!(pkt.objective_facts.market.breadth_adv, None);
    }

    #[test]
    fn legacy_algorithms_are_explicitly_marked_advisory_only() {
        let cfg = AdvisorConfig::default();
        let style = sample_style();
        let disc = DisciplinePrefs {
            surplus_confirmed: Some(true),
            no_leverage: Some(true),
            understandable: Some(false),
            risk_budget: None,
        };
        let pkt = build_advisor_context(AdvisorContextInput {
            report_date: None,
            snap: None,
            holdings: &[],
            quotes: &[],
            tech_views: &[],
            discipline: disc,
            config: &cfg,
            style: &style,
            history_briefs: vec![],
        });
        assert!(pkt.legacy_algo_references.advisory_only);
        assert_eq!(pkt.objective_facts.discipline_commitments.no_leverage, Some(true));
        assert_eq!(pkt.objective_facts.discipline_commitments.understandable, Some(false));
    }

    #[test]
    fn history_briefs_limit_and_atomic_context_write_work() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("advisor-ctx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let reports = dir.join("reports");
        std::fs::create_dir_all(&reports).unwrap();
        std::fs::write(
            reports.join("report_20261224.md"),
            "<!-- shisui-report-meta: {} -->\n# 2026-12-24 深度研报\n\n核心结论：蓝筹估值处于中低位。",
        )
        .unwrap();
        std::fs::write(
            reports.join("report_20261225.md"),
            "# 2026-12-25 深度研报\n\n成交温和放大，注意分散配置。",
        )
        .unwrap();
        std::fs::write(reports.join("latest.md"), "ignored").unwrap();

        let briefs = collect_recent_history_briefs(&reports, 1);
        assert_eq!(briefs.len(), 1);
        assert_eq!(briefs[0].date, "2026-12-25");
        assert!(briefs[0].summary.contains("成交温和放大"));

        let cfg = AdvisorConfig::default();
        let style = sample_style();
        let pkt = build_advisor_context(AdvisorContextInput {
            report_date: Some("2026-12-25"),
            snap: None,
            holdings: &[],
            quotes: &[],
            tech_views: &[],
            discipline: DisciplinePrefs::default(),
            config: &cfg,
            style: &style,
            history_briefs: briefs,
        });
        let session_dir = dir.join("session_1");
        let path = write_session_context_atomic(&session_dir, &pkt).unwrap();
        assert!(path.exists());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("shisui-advisor-context/1"));
        assert!(text.contains("advisory_only"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn indices_pct_scales_decimal_to_percentage_points_and_stale_temperature_is_none() {
        use crate::core::data::IndexQuote;
        let snap = MarketSnapshot {
            core_date: "2026-12-25".to_string(),
            trade_date: "2026-12-25".to_string(),
            indices: vec![
                IndexQuote {
                    name: "沪深300".to_string(),
                    price: 4123.456,
                    pct: 0.0125, // +1.25% stored as decimal
                },
                IndexQuote {
                    name: "中证500".to_string(),
                    price: 5800.0,
                    pct: -0.0084, // -0.84% stored as decimal
                },
            ],
            temperature: 0.0,
            temperature_missing: false,
            temperature_stale: true,
            temperature_reason: "BREADTH_STALE".to_string(),
            band: "数据过期",
            ..Default::default()
        };
        let cfg = AdvisorConfig::default();
        let style = sample_style();
        let pkt = build_advisor_context(AdvisorContextInput {
            report_date: Some("2026-12-25"),
            snap: Some(&snap),
            holdings: &[],
            quotes: &[],
            tech_views: &[],
            discipline: DisciplinePrefs::default(),
            config: &cfg,
            style: &style,
            history_briefs: vec![],
        });
        assert_eq!(pkt.objective_facts.market.indices.len(), 2);
        assert_eq!(pkt.objective_facts.market.indices[0].pct, 1.25);
        assert_eq!(pkt.objective_facts.market.indices[1].pct, -0.84);
        assert_eq!(
            pkt.legacy_algo_references.temperature.value, None,
            "过期温度哨兵 0.0 不得伪装为冰点 0"
        );
        assert_eq!(pkt.legacy_algo_references.temperature.status, "stale");
    }

    #[test]
    fn collect_recent_history_briefs_excluding_skips_target_date() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("advisor-ctx-excl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("report_20261224.md"), "# 2026-12-24\n昨日结论").unwrap();
        std::fs::write(dir.join("report_20261225.md"), "# 2026-12-25\n今日底账").unwrap();

        let briefs = collect_recent_history_briefs_excluding(&dir, 5, Some("2026-12-25"));
        assert_eq!(briefs.len(), 1);
        assert_eq!(briefs[0].date, "2026-12-24");

        let briefs2 = collect_recent_history_briefs_excluding(&dir, 5, Some("20261225"));
        assert_eq!(briefs2.len(), 1);
        assert_eq!(briefs2[0].date, "2026-12-24");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
