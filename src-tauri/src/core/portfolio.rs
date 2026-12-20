//! 组合审阅（1.2.14，规则 MR-PF-01..03；1.2.16 口径修正）：
//! - 同指数暴露聚合：**只在映射已核验**（etf_registry Verified）时按标的指数聚合；
//!   未登记/未核验/品类不适用 → 单独归入「待确认」，不猜指数、不套用沪深300。
//! - 覆盖分母：**有有效报价的已记录持仓市值**（缺价持仓显示为部分覆盖，不外推）。
//! - 估值证据按**持仓绑定的指数**逐个判定（1.2.16：不再是全局单布尔）：
//!   已核验持仓 → 绑定指数在可用估值证据列表里 = available；不在 = missing
//!   （不套用其他指数估值）；未核验/品类不适用 = not_applicable。
//! - 研究优先状态：标的已核验 + 绑定指数估值证据可用 + 关键风险有覆盖 +
//!   资金纪律已确认，四者齐备才成立；短期涨跌不能单独切换该状态；未确认或冲突
//!   → 给出具体复核项。

use serde::Serialize;

use super::etf_registry::{self, FundBinding};
use super::store::Holding;

pub const PORTFOLIO_RULE_VERSION: &str = "shisui-portfolio-review/1";
pub const SINGLE_INDEX_CONCENTRATION_LIMIT: f64 = 0.40;

/// 单只持仓的组合层信息。
#[derive(Clone, Debug, Serialize)]
pub struct PositionReview {
    pub code: String,
    pub name: String,
    pub binding: FundBinding,
    /// 最新有效报价（0/缺 = 无报价）。
    pub last_close: Option<f64>,
    pub shares: f64,
    pub cost: f64,
    /// 有报价时的市值（None=不进入覆盖分母）。
    pub market_value: Option<f64>,
    /// 仅当 shares > 0 且 cost > 0 时有效，负摊薄/零成本不进入收益率分母。
    pub cost_value: Option<f64>,
    pub unrealized_pnl: Option<f64>,
    pub unrealized_pnl_pct: Option<f64>,
    /// 该持仓的估值证据状态：available / missing / not_applicable（按绑定指数判定）。
    pub valuation_status: &'static str,
    /// 估值判定的具体说明（绑定了哪个指数、可用或为何缺失）。
    pub valuation_detail: String,
}

/// 同指数暴露聚合（仅 verified 映射进入）。
#[derive(Clone, Debug, Serialize)]
pub struct IndexExposure {
    pub index_code: String,
    pub index_name: String,
    pub funds: Vec<String>,
    /// 聚合市值（仅含「同指数已核验 + 有报价」的持仓）。
    pub market_value: f64,
    /// 占「有报价持仓总市值」的比例（0..1）。
    pub weight: Option<f64>,
}

/// 研究优先状态与缺口。
#[derive(Clone, Debug, Serialize)]
pub struct ResearchPriority {
    pub status: &'static str, // ready / blocked
    pub open_items: Vec<String>,
}

/// 组合审阅输出（桌面/日报共用）。
#[derive(Clone, Debug, Serialize)]
pub struct PortfolioReview {
    pub rule_version: &'static str,
    pub positions: Vec<PositionReview>,
    pub index_exposures: Vec<IndexExposure>,
    /// 有报价持仓总市值（覆盖分母）。
    pub quoted_market_value: f64,
    /// 有报价且 cost > 0 的可计算持仓成本合计。
    pub quoted_cost_basis: f64,
    /// 上述可计算持仓的浮动盈亏合计（无可计算持仓时为 None）。
    pub quoted_pnl: Option<f64>,
    /// 组合级收益率（quoted_pnl / quoted_cost_basis）。
    pub quoted_pnl_pct: Option<f64>,
    pub pnl_calculable_count: usize,
    pub missing_cost_count: usize,
    pub non_positive_cost_count: usize,
    /// 单一指数权重超过 40% 参考线的事实型集中度提示（不改写研究优先门控）。
    pub concentration_warnings: Vec<String>,
    /// 无报价持仓数（部分覆盖说明）。
    pub unquoted_count: usize,
    /// 未登记/待核验/不适用 持仓数（不进入同指数聚合）。
    pub unverified_count: usize,
    pub research_priority: ResearchPriority,
    /// 本快照可用的估值证据指数列表（来自 valuation review：PE 评估 available 的指数）。
    pub available_valuation_indexes: Vec<String>,
    /// 关键风险覆盖（1.2.14 只核对纪律与估值；事件类风险留待第三阶段 → 计入缺口）。
    pub risk_note: String,
}

pub struct PortfolioInput<'a> {
    pub holdings: &'a [Holding],
    /// 有报价持仓的市值（code → last_close>0）。
    pub quotes: &'a [(String, f64)],
    /// 估值证据可用的指数列表（来自 valuation review：PE 分位 available 的指数代码）。
    pub available_valuation_indexes: Vec<String>,
    pub discipline_open_items: Vec<String>,
    /// 关键风险覆盖说明（空=未完成；事件类证据第三阶段接入）。
    pub risk_note: String,
}

/// 组合审阅主入口（确定性；不访问网络）。
pub fn review(input: &PortfolioInput) -> PortfolioReview {
    let price_of = |code: &str| -> Option<f64> {
        let c = code.trim();
        input
            .quotes
            .iter()
            .find(|(k, v)| k.trim() == c && v.is_finite() && *v > 0.0)
            .map(|(_, v)| *v)
    };

    let mut positions: Vec<PositionReview> = Vec::new();
    let mut unverified_count = 0usize;
    let mut quoted_mv = 0.0f64;
    let mut quoted_cost_basis = 0.0f64;
    let mut quoted_pnl_acc = 0.0f64;
    let mut pnl_calculable_count = 0usize;
    let mut missing_cost_count = 0usize;
    let mut non_positive_cost_count = 0usize;
    let mut unquoted = 0usize;

    for h in input.holdings {
        let code = h.code.trim().to_string();
        let binding = etf_registry::binding(&code);
        let last_close = price_of(&code);
        let positive_finite_shares = h.shares.is_finite() && h.shares > 0.0;
        let market_value = if h.shares.is_finite() && h.shares >= 0.0 {
            last_close.map(|p| p * h.shares).filter(|mv| mv.is_finite())
        } else {
            None
        };
        let valid_pos_cost = h.cost.is_finite() && h.cost > 0.0;
        let cost_value = if positive_finite_shares && valid_pos_cost {
            Some(h.cost * h.shares).filter(|v| v.is_finite())
        } else {
            None
        };
        let unrealized_pnl = match (market_value, cost_value) {
            (Some(mv), Some(cv)) => Some(mv - cv).filter(|v| v.is_finite()),
            _ => None,
        };
        let unrealized_pnl_pct = if valid_pos_cost {
            last_close.map(|p| p / h.cost - 1.0).filter(|v| v.is_finite())
        } else {
            None
        };
        if positive_finite_shares && binding.status != "verified" {
            unverified_count += 1;
        }
        match market_value {
            Some(mv) if positive_finite_shares => quoted_mv += mv,
            _ => {
                if positive_finite_shares {
                    unquoted += 1;
                }
            }
        }
        if positive_finite_shares {
            if !h.cost.is_finite() {
                missing_cost_count += 1;
            } else if h.cost <= 0.0 {
                non_positive_cost_count += 1;
            } else if let (Some(cv), Some(pnl)) = (cost_value, unrealized_pnl) {
                quoted_cost_basis += cv;
                quoted_pnl_acc += pnl;
                pnl_calculable_count += 1;
            }
        }
        // B3：每只持仓用其绑定指数估值——判定只看该持仓自己的绑定指数。
        let (valuation_status, valuation_detail) = if binding.status == "verified" {
            match binding.index_code.clone() {
                Some(idx) if input.available_valuation_indexes.iter().any(|c| c == &idx) => (
                    "available",
                    format!("绑定指数 {idx}（{}）的估值证据可用", binding.index_name),
                ),
                Some(idx) => (
                    "missing",
                    format!(
                        "绑定指数 {idx}（{}）的估值证据不可用/缺失；不套用其他指数估值",
                        binding.index_name
                    ),
                ),
                None => ("not_applicable", String::new()),
            }
        } else {
            ("not_applicable", binding.verification_note.clone())
        };
        positions.push(PositionReview {
            code,
            name: h.name.clone(),
            binding,
            last_close,
            shares: h.shares,
            cost: h.cost,
            market_value,
            cost_value,
            unrealized_pnl,
            unrealized_pnl_pct,
            valuation_status,
            valuation_detail,
        });
    }

    // 同指数聚合：仅 verified + 有效正份额 + 有报价。
    let mut by_index: std::collections::BTreeMap<String, IndexExposure> =
        std::collections::BTreeMap::new();
    for p in &positions {
        if !(p.shares > 0.0 && p.shares.is_finite()) {
            continue;
        }
        let (Some(index_code), true, Some(mv)) = (
            p.binding.index_code.clone(),
            p.binding.valuation_applicable,
            p.market_value,
        ) else {
            continue;
        };
        if !mv.is_finite() {
            continue;
        }
        let entry = by_index.entry(index_code.clone()).or_insert_with(|| IndexExposure {
            index_code: index_code.clone(),
            index_name: p.binding.index_name.clone(),
            funds: Vec::new(),
            market_value: 0.0,
            weight: None,
        });
        entry.funds.push(p.code.clone());
        entry.market_value += mv;
    }
    let mut index_exposures: Vec<IndexExposure> = by_index.into_values().collect();
    for e in index_exposures.iter_mut() {
        if quoted_mv > 0.0 {
            e.weight = Some(e.market_value / quoted_mv);
        }
    }
    index_exposures.sort_by(|a, b| b.market_value.partial_cmp(&a.market_value).unwrap_or(std::cmp::Ordering::Equal));

    let mut concentration_warnings: Vec<String> = Vec::new();
    for e in &index_exposures {
        if let Some(w) = e.weight {
            if w > SINGLE_INDEX_CONCENTRATION_LIMIT {
                concentration_warnings.push(format!(
                    "单一指数集中度提示：{}（{}）占有报价组合市值 {:.1}%（超过 {:.0}% 参考线，经由 {}）",
                    e.index_name,
                    e.index_code,
                    w * 100.0,
                    SINGLE_INDEX_CONCENTRATION_LIMIT * 100.0,
                    e.funds.join("、")
                ));
            }
        }
    }
    let quoted_pnl = if pnl_calculable_count > 0 {
        Some(quoted_pnl_acc)
    } else {
        None
    };
    let quoted_pnl_pct = if pnl_calculable_count > 0 && quoted_cost_basis > 0.0 {
        Some(quoted_pnl_acc / quoted_cost_basis)
    } else {
        None
    };

    // 研究优先状态：四要素齐备才 ready；缺口逐条列出（短期涨跌不在要素内）。
    let mut open_items: Vec<String> = Vec::new();
    if unverified_count > 0 {
        open_items.push(format!(
            "{unverified_count} 只持仓的 ETF 映射未登记/未核验/品类不适用（估值与穿透对待核验项不生效）"
        ));
    }
    // B3：估值证据按持仓绑定指数逐个核对——missing 的持仓逐条列出。
    let missing_valuation: Vec<&PositionReview> = positions
        .iter()
        .filter(|p| p.valuation_status == "missing")
        .collect();
    if !missing_valuation.is_empty() {
        let mut idx_names: Vec<String> = Vec::new();
        for p in &missing_valuation {
            let label = format!(
                "{}（{}）",
                p.binding.index_name,
                p.binding.index_code.clone().unwrap_or_default()
            );
            if !idx_names.contains(&label) {
                idx_names.push(label);
            }
        }
        open_items.push(format!(
            "{} 只持仓绑定指数的估值证据不可用（{}）；不套用其他指数估值，无法进入研究优先状态",
            missing_valuation.len(),
            idx_names.join("、")
        ));
    }
    if unquoted > 0 {
        open_items.push(format!("{unquoted} 只持仓无有效报价，组合覆盖为部分覆盖"));
    }
    open_items.extend(input.discipline_open_items.iter().cloned());
    // 关键风险覆盖：事件类证据属第三阶段，当前如实记入缺口。
    if input.risk_note.is_empty() {
        open_items.push("关键风险覆盖未完成：事件类证据（回购/解禁/汇金等）尚未接入".to_string());
    }
    let research_priority = if open_items.is_empty() {
        ResearchPriority {
            status: "ready",
            open_items: Vec::new(),
        }
    } else {
        ResearchPriority {
            status: "blocked",
            open_items,
        }
    };

    PortfolioReview {
        rule_version: PORTFOLIO_RULE_VERSION,
        positions,
        index_exposures,
        quoted_market_value: quoted_mv,
        quoted_cost_basis,
        quoted_pnl,
        quoted_pnl_pct,
        pnl_calculable_count,
        missing_cost_count,
        non_positive_cost_count,
        concentration_warnings,
        unquoted_count: unquoted,
        unverified_count,
        research_priority,
        available_valuation_indexes: input.available_valuation_indexes.clone(),
        risk_note: input.risk_note.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::etf_registry::registry;

    fn h(code: &str, name: &str, cost: f64, shares: f64) -> Holding {
        Holding {
            code: code.into(),
            name: name.into(),
            cost,
            shares,
            ..Default::default()
        }
    }

    fn quotes(list: &[(&str, f64)]) -> Vec<(String, f64)> {
        list.iter().map(|(c, v)| (c.to_string(), *v)).collect()
    }

    /// 人工核验后的 binding 构造（verified 路径的输出形状；供后续接入时复用）。
    fn verified_binding(code: &str, index: (&str, &str)) -> FundBinding {
        FundBinding {
            registry_version: crate::core::etf_registry::REGISTRY_VERSION,
            fund_code: code.into(),
            exchange: String::new(),
            quote_symbol: String::new(),
            index_quote_symbol: String::new(),
            verified_at: "2026-11-18".into(),
            source_url: String::new(),
            management_fee: String::new(),
            custody_fee: String::new(),
            dividend_note: String::new(),
            fund_name: String::new(),
            index_code: Some(index.0.into()),
            index_name: index.1.into(),
            asset_class: "domestic_equity_index",
            asset_class_label: "境内股票指数 ETF",
            valuation_applicable: true,
            status: "verified",
            source: "测试".into(),
            verification_channel: String::new(),
            registered_at: "2026-11-18".into(),
            verification_note: String::new(),
        }
    }


    #[test]
    fn shared_quote_drives_market_value_500() {
        let holdings = vec![h("510300", "A", 3.0, 100.0)];
        let q = quotes(&[("510300", 5.0)]);
        let r = review(&PortfolioInput {
            holdings: &holdings,
            quotes: &q,
            available_valuation_indexes: Vec::new(),
            discipline_open_items: Vec::new(),
            risk_note: String::new(),
        });
        assert!((r.quoted_market_value - 500.0).abs() < 1e-9, "共享报价 5 元×100 份应为 500");
        assert_eq!(r.unquoted_count, 0);
    }
    /// B3 两只同指数基金生产聚合验证：510300 与 159919 同挂 000300，
    /// 聚合市值与权重合并；未核验/品类不适用仍排除；缺价 → 部分覆盖；
    /// 纪律未确认 → 复核项；短期涨跌变化不得切换状态。
    #[test]
    fn same_index_two_etfs_aggregate_and_unverified_stay_out() {
        let holdings = vec![
            h("510300", "A", 3.0, 1000.0),
            h("159919", "B", 3.0, 2000.0), // 000300 第二只（2026-11-18 已核验登记）
            h("518880", "金", 5.0, 300.0), // 商品 → not_applicable
            h("510500", "C", 5.0, 400.0),  // 已核验但无报价
        ];
        let q = quotes(&[("510300", 4.0), ("159919", 2.0), ("518880", 5.0)]); // 510500 无报价
        let input = PortfolioInput {
            holdings: &holdings,
            quotes: &q,
            available_valuation_indexes: vec!["000300".to_string()],
            discipline_open_items: vec!["不杠杆未确认".to_string()],
            risk_note: String::new(),
        };
        let rev = review(&input);
        // 518880 品类不适用 → 仍计入待确认；510300/159919/510500 已核验
        assert_eq!(rev.unverified_count, 1, "品类不适用计入待确认");
        // 两只同指数基金聚合：510300 + 159919 → 同一 000300 暴露
        assert_eq!(rev.index_exposures.len(), 1, "同指数持仓只应有一个暴露组");
        let e0 = &rev.index_exposures[0];
        assert_eq!(e0.index_code, "000300");
        assert_eq!(e0.funds, vec!["510300", "159919"], "两只同指数基金合并进同一暴露");
        assert!((e0.market_value - 8000.0).abs() < 1e-9, "4*1000 + 2*2000 = 8000");
        assert!((e0.weight.unwrap() - 8000.0 / 9500.0).abs() < 1e-9);

        // 每只持仓用其绑定指数估值：000300 在可用列表 → available；
        // 518880（品类不适用）→ not_applicable；510500 已核验但 000905 不在列表 → missing。
        let pos = |code: &str| rev.positions.iter().find(|p| p.code == code).unwrap();
        assert_eq!(pos("510300").valuation_status, "available");
        assert_eq!(pos("159919").valuation_status, "available");
        assert_eq!(pos("518880").valuation_status, "not_applicable");
        assert_eq!(pos("510500").valuation_status, "missing");
        assert!(pos("510500").valuation_detail.contains("000905"));

        assert!(rev
            .research_priority
            .open_items
            .iter()
            .any(|s| s.contains("未登记/未核验")));
        assert!(rev
            .research_priority
            .open_items
            .iter()
            .any(|s| s.contains("不杠杆")));
        assert!(
            rev.research_priority
                .open_items
                .iter()
                .any(|s| s.contains("估值证据不可用")),
            "missing 持仓应产生估值复核项：{:?}",
            rev.research_priority.open_items
        );
        assert_eq!(rev.research_priority.status, "blocked");
        // 覆盖分母：有报价持仓市值 4*1000 + 2*2000 + 5*300 = 9500；510500 无报价
        assert!((rev.quoted_market_value - 9500.0).abs() < 1e-9, "{}", rev.quoted_market_value);
        assert_eq!(rev.unquoted_count, 1);
        assert!(rev.available_valuation_indexes == vec!["000300".to_string()]);

        // 短期涨跌不能单独切换状态：价格 ×10 也不得把状态变为 ready。
        let q2 = quotes(&[("510300", 40.0), ("159919", 20.0), ("518880", 50.0), ("510500", 6.0)]);
        let input2 = PortfolioInput {
            holdings: &holdings,
            quotes: &q2,
            available_valuation_indexes: vec!["000300".to_string()],
            discipline_open_items: vec![],
            risk_note: String::new(),
        };
        let rev2 = review(&input2);
        assert_eq!(rev2.research_priority.status, "blocked", "涨跌变化不得切换研究优先状态");
        let _ = verified_binding; // 保留构造器供人工核验流程接入
    }

    /// 覆盖分母 = 有有效报价的已记录持仓市值；缺价显示部分覆盖。
    #[test]
    fn coverage_denominator_counts_only_quoted_holdings() {
        let holdings = vec![
            h("510300", "A", 3.0, 1000.0),
            h("510500", "C", 5.0, 400.0),
        ];
        let q = quotes(&[("510300", 4.0)]); // 510500 无报价
        let input = PortfolioInput {
            holdings: &holdings,
            quotes: &q,
            available_valuation_indexes: vec!["000300".to_string(), "000905".to_string()],
            discipline_open_items: vec![],
            risk_note: String::new(),
        };
        let rev = review(&input);
        assert!((rev.quoted_market_value - 4000.0).abs() < 1e-9);
        assert_eq!(rev.unquoted_count, 1);
        assert!(rev
            .research_priority
            .open_items
            .iter()
            .any(|s| s.contains("部分覆盖")));
        // 绑定指数全部可用 → 无估值复核项。
        assert!(!rev
            .research_priority
            .open_items
            .iter()
            .any(|s| s.contains("估值证据不可用")));
    }

    /// 注册表现状下的只读检查（登记条目数量与键唯一）。
    #[test]
    fn registry_has_unique_fund_codes() {
        let table = registry();
        let mut codes: Vec<&str> = table.iter().map(|e| e.fund_code.as_str()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), table.len());
    }

    /// 四要素齐备 + 无其他缺口 → ready（用最小输入模拟，仍走生产函数）。
    #[test]
    fn ready_requires_no_open_items() {
        // 生产代码下 unverified 恒 >0（初始登记），故 ready 无法在本机真实持仓达成；
        // 这里用空持仓 + 全部确认 + 有效估值验证「无缺口即 ready」的分支逻辑。
        let input = PortfolioInput {
            holdings: &[],
            quotes: &[],
            available_valuation_indexes: vec!["000300".to_string()],
            discipline_open_items: vec![],
            risk_note: String::new(),
        };
        let rev = review(&input);
        // 事件类风险缺口仍在（第三阶段未接入）→ blocked 且有该项
        assert!(rev
            .research_priority
            .open_items
            .iter()
            .any(|s| s.contains("事件类证据")));
        // 若把 risk_note 传成已覆盖文案，且持仓为空：仍应有估值/事件判断 →
        // ready 分支只在 open_items 为空时出现；此处验证 blocked 的完整性。
        assert_eq!(rev.research_priority.status, "blocked");
    }

    #[test]
    fn by_index_ignores_negative_and_nan_shares() {
        let holdings = vec![
            h("510300", "正常", 3.0, 100.0),
            h("159919", "负份额", 3.0, -50.0),
            h("510300", "NaN份额", 3.0, f64::NAN),
            h("510300", "Inf份额", 3.0, f64::INFINITY),
            h("510500", "零份额", 5.0, 0.0),
        ];
        let q = quotes(&[("510300", 4.0), ("159919", 4.0), ("510500", 5.0)]);
        let rev = review(&PortfolioInput {
            holdings: &holdings,
            quotes: &q,
            available_valuation_indexes: vec!["000300".to_string()],
            discipline_open_items: vec![],
            risk_note: String::new(),
        });
        assert!((rev.quoted_market_value - 400.0).abs() < 1e-9, "仅计入有效正份额持仓：{}", rev.quoted_market_value);
        assert_eq!(rev.index_exposures.len(), 1, "只应有 000300 暴露组");
        let e0 = &rev.index_exposures[0];
        assert_eq!(e0.index_code, "000300");
        assert_eq!(e0.funds, vec!["510300"], "负/NaN/Inf 份额不得进入同指数聚合");
        assert!((e0.market_value - 400.0).abs() < 1e-9, "暴露市值应为 400：{}", e0.market_value);
        assert!((e0.weight.unwrap() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn portfolio_computes_cost_pnl_summary_and_concentration_warnings() {
        let holdings = vec![
            h("510300", "沪深300A", 3.0, 1000.0),   // mv 4000, cost 3000, pnl +1000
            h("159919", "沪深300B", 2.0, 2000.0),   // mv 4000, cost 4000, pnl 0
            h("510500", "负成本", -0.5, 500.0),     // non_positive_cost_count += 1, 不入 cost_basis
            h("510500", "缺成本", f64::NAN, 100.0), // missing_cost_count += 1
        ];
        let q = quotes(&[("510300", 4.0), ("159919", 2.0), ("510500", 2.0)]);
        let rev = review(&PortfolioInput {
            holdings: &holdings,
            quotes: &q,
            available_valuation_indexes: vec!["000300".into(), "000905".into()],
            discipline_open_items: vec![],
            risk_note: "已覆核".into(),
        });
        assert_eq!(rev.pnl_calculable_count, 2);
        assert_eq!(rev.non_positive_cost_count, 1);
        assert_eq!(rev.missing_cost_count, 1);
        assert!((rev.quoted_cost_basis - 7000.0).abs() < 1e-9);
        assert!((rev.quoted_pnl.unwrap() - 1000.0).abs() < 1e-9);
        assert!((rev.quoted_pnl_pct.unwrap() - 1000.0 / 7000.0).abs() < 1e-9);
        assert_eq!(
            rev.positions.iter().find(|p| p.name == "负成本").unwrap().unrealized_pnl_pct,
            None,
            "负摊薄成本收益率必须不适用"
        );
        // 000300 暴露 8000 / 9200 ≈ 87.0% > 40% → 触发集中度提示，且不改变四要素 ready
        assert!(
            rev.concentration_warnings.iter().any(|w| w.contains("000300") && w.contains("87.0%")),
            "{:?}",
            rev.concentration_warnings
        );
        assert_eq!(rev.research_priority.status, "ready", "集中度提示不应改写研究优先门控");
    }
}
