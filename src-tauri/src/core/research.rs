//! 研报证据快照、结构化研报与个股财报首版。
//! 计算与验证在 Rust；前端只展示和提交用户选择。

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const SNAPSHOT_VERSION: &str = "shisui-research-snapshot/2";
pub const REPORT_VERSION: &str = "shisui-research-report/1";
pub const FINANCIAL_VERSION: &str = "shisui-financial/2";
pub const RULE_VERSION: &str = "shisui-market-review/1";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EvidenceItem {
    pub id: String,
    pub category: String,
    pub label: String,
    pub value: Option<String>,
    pub unit: String,
    pub as_of: Option<String>,
    pub source: String,
    pub status: String,
    pub reason: String,
    #[serde(default)]
    pub sample: Option<usize>,
    #[serde(default)]
    pub window: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Coverage {
    pub available: usize,
    pub stale: usize,
    pub missing: usize,
    pub insufficient: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EvidenceSnapshot {
    pub id: String,
    pub structure_version: String,
    pub rule_version: String,
    pub eval_date: String,
    pub scope: String,
    pub created_at: String,
    /// 本次快照若引用了本地离线 Pack，透传其 pack_id 与 manifest_sha256（未使用为 None）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_hash: Option<String>,
    pub coverage: Coverage,
    pub items: Vec<EvidenceItem>,
    pub gaps: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct FinancialValue {
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub raw: String,
    #[serde(default)]
    pub page: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FinancialReport {
    pub version: String,
    pub code: String,
    pub market: String,
    pub company: String,
    pub period: String,
    pub disclosed_at: String,
    pub report_version: String,
    pub currency: String,
    pub unit: String,
    pub scope: String,
    pub announcement_url: String,
    /// true 表示 fields.value 已归一为元；再次导入不得重复乘单位。
    #[serde(default)]
    pub normalized: bool,
    pub industry: Option<String>,
    pub is_financial_sector: Option<bool>,
    pub roe: Option<f64>,
    pub dividend_cash: Option<f64>,
    pub total_shares: Option<f64>,
    pub fields: std::collections::BTreeMap<String, FinancialValue>,
    pub notes: Vec<String>,
}

/// 金融行业（银行/保险/券商等）豁免经营现金流/自由现金流折现失真判定。
pub fn is_financial_industry(industry: Option<&str>, explicit_flag: Option<bool>) -> bool {
    if let Some(flag) = explicit_flag {
        return flag;
    }
    let Some(raw) = industry else {
        return false;
    };
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    const KEYWORDS: &[&str] = &[
        "银行",
        "保险",
        "证券",
        "券商",
        "多元金融",
        "信托",
        "期货",
        "bank",
        "insurance",
        "broker",
    ];
    KEYWORDS.iter().any(|k| lower.contains(k))
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FinancialSeries {
    pub code: String,
    pub name: String,
    pub industry: Option<String>,
    pub is_financial_sector: Option<bool>,
    pub reports: Vec<FinancialReport>,
}

impl FinancialSeries {
    /// 严格时间点过滤：`disclosed_at > eval_date` 硬剔除；缺失 `disclosed_at` 在严格回测模式下禁用。
    pub fn filter_as_of(
        &self,
        eval_date: &str,
        strict_backtest: bool,
    ) -> (Vec<FinancialReport>, Vec<String>) {
        let mut warnings = Vec::new();
        let eval = match chrono::NaiveDate::parse_from_str(eval_date.trim(), "%Y-%m-%d") {
            Ok(d) => Some(d),
            Err(_) => {
                if !eval_date.trim().is_empty() {
                    warnings.push(format!("INVALID_EVAL_DATE:{eval_date}"));
                    return (Vec::new(), warnings);
                }
                None
            }
        };
        let mut by_period: std::collections::BTreeMap<String, FinancialReport> =
            std::collections::BTreeMap::new();
        for report in &self.reports {
            let disc_raw = report.disclosed_at.trim();
            if disc_raw.is_empty() {
                if strict_backtest {
                    warnings.push(format!("MISSING_DISCLOSED_AT_EXCLUDED:{}", report.period));
                    continue;
                }
                warnings.push(format!(
                    "MISSING_DISCLOSED_AT_LIVE_WARNING:{}",
                    report.period
                ));
            } else {
                let Ok(disc) = chrono::NaiveDate::parse_from_str(disc_raw, "%Y-%m-%d") else {
                    warnings.push(format!("INVALID_DISCLOSED_AT_EXCLUDED:{}", report.period));
                    continue;
                };
                if let Some(eval_d) = eval {
                    if disc > eval_d {
                        warnings.push(format!(
                            "LOOKAHEAD_DISCLOSED_AT_EXCLUDED:{}:{disc_raw}>{eval_date}",
                            report.period
                        ));
                        continue;
                    }
                }
            }
            let replace = match by_period.get(&report.period) {
                Some(prev) => report.disclosed_at >= prev.disclosed_at,
                None => true,
            };
            if replace {
                by_period.insert(report.period.clone(), report.clone());
            }
        }
        (by_period.into_values().collect(), warnings)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct MultiPeriodQualityMetrics {
    pub periods_used: usize,
    pub is_financial_sector: bool,
    pub oe_proxy_latest: Option<f64>,
    pub cum_oe: Option<f64>,
    pub cum_net_profit: Option<f64>,
    pub cum_oe_ratio: Option<f64>,
    pub roe_median: Option<f64>,
    pub roe_min: Option<f64>,
    pub roe_std: Option<f64>,
    pub consecutive_roe_ge_15: usize,
    pub high_leverage_roe_warning: bool,
    pub dividend_years: usize,
    pub dividend_continuity: Option<f64>,
    pub net_share_change: Option<f64>,
    pub warnings: Vec<String>,
    pub metric_reasons: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct FinancialMetrics {
    pub revenue_yoy: Option<f64>,
    pub profit_yoy: Option<f64>,
    pub debt_ratio: Option<f64>,
    pub cash_profit_ratio: Option<f64>,
    pub free_cash_flow_proxy: Option<f64>,
    pub reasons: Vec<String>,
    #[serde(default)]
    pub metric_reasons: std::collections::BTreeMap<String, String>,
}

impl FinancialMetrics {
    fn set_reason(&mut self, key: &str, msg: String) {
        self.metric_reasons.insert(key.to_string(), msg.clone());
        if !self.reasons.contains(&msg) {
            self.reasons.push(msg);
        }
    }

    pub fn reason_for(&self, key: &str) -> Option<&str> {
        self.metric_reasons.get(key).map(String::as_str)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReportFinding {
    pub text: String,
    #[serde(default)]
    pub evidence_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResearchReport {
    pub report_version: String,
    pub snapshot_id: String,
    pub scope: String,
    pub generated_at: String,
    pub mode: String,
    pub title: String,
    pub overview: String,
    pub findings: Vec<ReportFinding>,
    pub references: Vec<String>,
    pub contradictions: Vec<String>,
    pub gaps: Vec<String>,
    pub checklist: Vec<String>,
    pub disclaimer: String,
    #[serde(default)]
    pub validation_errors: Vec<String>,
    /// 模型失败/格式错误时保留的降级原因；降级本身不记为阻断错误，
    /// 但其文本仍进入 Markdown 禁用表述检查。
    #[serde(default)]
    pub degradation_reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResearchBundle {
    pub report: ResearchReport,
    pub snapshot: EvidenceSnapshot,
}

fn now() -> String { chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%:z").to_string() }

#[allow(clippy::too_many_arguments)]
fn item(
    id: &str, category: &str, label: impl Into<String>, value: Option<String>, unit: &str,
    as_of: Option<String>, source: &str, status: &str, reason: &str,
) -> EvidenceItem {
    EvidenceItem {
        id: id.into(), category: category.into(), label: label.into(), value, unit: unit.into(),
        as_of, source: source.into(), status: status.into(), reason: reason.into(), sample: None, window: None,
    }
}

fn status_of(v: &serde_json::Value) -> String {
    v.get("status").and_then(|x| x.as_str()).unwrap_or("missing").to_string()
}
fn reason_of(v: &serde_json::Value) -> String {
    v.get("reason").and_then(|x| x.as_str()).unwrap_or("").to_string()
}
fn as_of_of(v: &serde_json::Value) -> Option<String> {
    v.get("as_of").and_then(|x| x.as_str()).filter(|s| !s.is_empty()).map(|s| s.to_string())
}

fn build_market_items(market: &serde_json::Value, items: &mut Vec<EvidenceItem>, gaps: &mut Vec<String>) {
    let review = market.get("review").unwrap_or(&serde_json::Value::Null);
    if let Some(pe) = review.get("pe").and_then(|x| x.as_array()) {
        for p in pe {
            let code = p.get("index_code").and_then(|x| x.as_str()).unwrap_or("");
            let name = p.get("name").and_then(|x| x.as_str()).unwrap_or(code);
            let pct = p.get("pct").and_then(|x| x.as_f64());
            let pe = p.get("pe").and_then(|x| x.as_f64());
            let status = status_of(p);
            let mut it = item(
                &format!("pe:{code}"), "valuation", format!("{name} PE 历史分位"),
                pct.map(|x| format!("{:.1}%", x * 100.0)), "percent", as_of_of(p),
                "中证指数官网", &status, &reason_of(p),
            );
            it.sample = p.get("sample").and_then(|x| x.as_u64()).map(|x| x as usize);
            it.window = Some(format!("{} 至 {}", p.get("window_start").and_then(|x| x.as_str()).unwrap_or("—"), p.get("window_end").and_then(|x| x.as_str()).unwrap_or("—")));
            items.push(it);
            items.push(item(&format!("pe:{code}:value"), "valuation", format!("{name} PE 当前值"),
                pe.map(|x| format!("{x:.2}")), "times", as_of_of(p), "中证指数官网", &status, &reason_of(p)));
            if status != "available" { gaps.push(format!("{} PE：{}", name, reason_of(p))); }
        }
    }
    for (key, label, unit) in [
        ("dividend_spread", "股息率差（沪深300 − 10Y 国债）", "percentage_point"),
        ("earnings_spread", "盈利收益率差（1/PE − 10Y 国债）", "percentage_point"),
    ] {
        if let Some(s) = review.get(key) {
            let status = status_of(s);
            let val = s.get("value").and_then(|x| x.as_f64());
            let mut it = item(
                &format!("spread:{key}"), "valuation", label,
                val.map(|x| format!("{x:+.2}")), unit, as_of_of(s), "中证指数/东方财富",
                &status, &reason_of(s),
            );
            it.sample = s.get("history_len").and_then(|x| x.as_u64()).map(|x| x as usize);
            items.push(it);
            if let Some(h) = s.get("history_value").and_then(|x| x.as_f64()) {
                items.push(item(
                    &format!("spread:{key}:history"), "valuation", format!("{label}（较早参考）"),
                    Some(format!("{h:+.2}")), unit, s.get("history_as_of").and_then(|x| x.as_str()).map(|x| x.to_string()),
                    "中证指数/东方财富", "stale", "CURRENT_CONFLICT",
                ));
            }
            if status != "available" { gaps.push(format!("{label}：{}", reason_of(s))); }
        }
    }
    if let Some(obs) = review.get("market").and_then(|x| x.as_array()) {
        for o in obs {
            let key = o.get("key").and_then(|x| x.as_str()).unwrap_or("market:unknown");
            let label = o.get("label").and_then(|x| x.as_str()).unwrap_or(key);
            let status = status_of(o);
            let value = o
                .get("value")
                .and_then(|x| x.as_str())
                .map(|x| x.to_string());
            let as_of = as_of_of(o);
            let source = o.get("source").and_then(|x| x.as_str()).unwrap_or("拾穗实验参数");
            let reason = reason_of(o);
            let (category, unit) = match key {
                "sentiment:temperature" => ("sentiment", "index"),
                "sentiment:volume" => ("sentiment", "percent"),
                "sentiment:breadth" => ("sentiment", "count"),
                "structure:spread20" => ("structure", "percentage_point"),
                _ => ("sentiment", "text"),
            };
            items.push(item(
                key,
                category,
                label,
                value,
                unit,
                as_of,
                source,
                &status,
                &reason,
            ));
            if status != "available" {
                gaps.push(format!("{label}：{reason}"));
            }
        }
    } else {
        gaps.push("市场观察缺失：快照没有 review.market".into());
    }
    if let Some(src) = market.get("sources").and_then(|x| x.as_array()) {
        for s in src {
            let key = s.get("key").and_then(|x| x.as_str()).unwrap_or("unknown");
            let label = s.get("label").and_then(|x| x.as_str()).unwrap_or(key);
            let stale = s.get("stale").and_then(|x| x.as_bool()).unwrap_or(false);
            let data_date = s.get("data_date").and_then(|x| x.as_str()).unwrap_or("");
            let reason = s.get("reason").and_then(|x| x.as_str()).unwrap_or("");
            let status = s.get("status").and_then(|x| x.as_str()).unwrap_or(
                if stale { "stale" } else if data_date.is_empty() && reason != "OK" { "missing" } else { "available" }
            );
            let mut it = item(&format!("source:{key}"), "source", format!("来源：{label}"),
                if data_date.is_empty() { None } else { Some(data_date.to_string()) }, "date", Some(data_date.into()),
                s.get("source").and_then(|x| x.as_str()).unwrap_or("公开接口"), status, reason);
            it.window = s.get("cache_date").and_then(|x| x.as_str()).map(|x| format!("缓存抓取 {x}"));
            items.push(it);
        }
    }
    if let Some(src) = market.get("sources").and_then(|x| x.as_array()) {
        let missing = src.iter().filter(|s| status_of(s) == "missing").count();
        if missing > 0 { gaps.push(format!("{missing} 个数据源缺失")); }
    }
}

fn build_holding_items(holdings: &[serde_json::Value], items: &mut Vec<EvidenceItem>, gaps: &mut Vec<String>) {
    for h in holdings {
        let code = h.pointer("/holding/code").and_then(|x| x.as_str()).unwrap_or("");
        let name = h.pointer("/holding/name").and_then(|x| x.as_str()).unwrap_or(code);
        if let Some(q) = h.get("quote") {
            let price = q.get("price").and_then(|x| x.as_f64());
            items.push(item(&format!("quote:{code}"), "quote", format!("{name} 共享报价"),
                price.map(|x| format!("{x:.3}")), "CNY", q.get("date").and_then(|x| x.as_str()).map(|x| x.to_string()),
                q.get("source").and_then(|x| x.as_str()).unwrap_or("新浪K线"),
                if price.is_some() { "available" } else { "missing" }, q.get("error").and_then(|x| x.as_str()).unwrap_or("")));
        }
        if let Some(t) = h.get("tech").filter(|t| t.is_object()) {
            let tone = t.get("tone").and_then(|x| x.as_str()).unwrap_or("neutral");
            items.push(item(&format!("tech:{code}"), "technical", format!("{name} 技术观察"),
                Some(tone.to_string()), "tone", None, "新浪K线/拾穗实验参数", "available", "OK"));
        } else { gaps.push(format!("{name} 技术观察不可用")); }
    }
}

pub fn build_snapshot(
    scope: &str, market: Option<serde_json::Value>, holdings: Vec<serde_json::Value>, financial: Option<FinancialReport>,
) -> Result<EvidenceSnapshot, String> {
    if !["market", "portfolio", "stock"].contains(&scope) { return Err("研报范围必须是 market/portfolio/stock".into()); }
    let mut items = Vec::new();
    let mut gaps = Vec::new();
    let eval_date = market.as_ref()
        .and_then(|m| m.pointer("/review/eval_date")).and_then(|x| x.as_str())
        .or_else(|| market.as_ref().and_then(|m| m.get("date")).and_then(|x| x.as_str()))
        .unwrap_or("").to_string();
    if let Some(m) = &market { build_market_items(m, &mut items, &mut gaps); }
    if scope == "portfolio" { build_holding_items(&holdings, &mut items, &mut gaps); }
    if scope == "stock" {
        let f = financial.ok_or_else(|| "个股研报需要先导入财报".to_string())?;
        let is_fin = is_financial_industry(f.industry.as_deref(), f.is_financial_sector);
        let metrics = compute_financials(&f);
        for (key, label) in [
            ("revenue", "营业收入"), ("net_profit", "归母净利润"), ("operating_cash_flow", "经营活动现金流量净额"),
            ("total_assets", "总资产"), ("total_liabilities", "总负债"), ("equity", "权益"),
        ] {
            if let Some(v) = f.fields.get(key) {
                items.push(item(&format!("fin:{key}"), "financial", format!("{} {}", f.company, label),
                    v.value.map(|x| format!("{x:.2}")), "CNY", Some(f.period.clone()),
                    "交易所/巨潮资讯", if v.value.is_some() { "available" } else { "missing" }, ""));
            } else { gaps.push(format!("缺少字段：{label}")); }
        }
        for (key, label) in [
            ("revenue_yoy", "营收同比"),
            ("profit_yoy", "归母净利同比"),
            ("debt_ratio", "负债率"),
            ("cash_profit_ratio", "现金利润匹配"),
            ("free_cash_flow_proxy", "自由现金流近似"),
            ("oe_proxy", "所有者盈余近似(OE)"),
        ] {
            let fin_exempt = is_fin && matches!(key, "free_cash_flow_proxy" | "oe_proxy");
            let v = if fin_exempt {
                None
            } else {
                match key {
                    "revenue_yoy" => metrics.revenue_yoy,
                    "profit_yoy" => metrics.profit_yoy,
                    "debt_ratio" => metrics.debt_ratio,
                    "cash_profit_ratio" => metrics.cash_profit_ratio,
                    _ => metrics.free_cash_flow_proxy,
                }
            };
            let (value, unit) = match key {
                "cash_profit_ratio" => (v.map(|x| format!("{x:.2}")), "times"),
                "free_cash_flow_proxy" | "oe_proxy" => (v.map(|x| format!("{x:.2}")), "CNY"),
                _ => (v.map(|x| format!("{x:+.2}%")), "percent"),
            };
            let status = if fin_exempt {
                "not_applicable"
            } else if v.is_some() {
                "available"
            } else {
                "missing"
            };
            let reason = if fin_exempt {
                "FINANCIAL_SECTOR_EXEMPT"
            } else if v.is_some() {
                ""
            } else {
                metrics
                    .reason_for(if key == "oe_proxy" {
                        "free_cash_flow_proxy"
                    } else {
                        key
                    })
                    .unwrap_or("")
            };
            items.push(item(
                &format!("fin:{key}"),
                "financial",
                format!("{} {}", f.company, label),
                value,
                unit,
                Some(f.period.clone()),
                "本地计算",
                status,
                reason,
            ));
        }
        if is_fin {
            gaps.extend(
                metrics
                    .reasons
                    .iter()
                    .filter(|r| !r.contains("自由现金流近似"))
                    .cloned(),
            );
        } else {
            gaps.extend(metrics.reasons.clone());
        }
    }
    let mut hasher = Sha256::new();
    hasher.update(serde_json::to_vec(&items).map_err(|e| e.to_string())?);
    hasher.update(scope.as_bytes());
    let id = format!("{:x}", hasher.finalize());
    let coverage = Coverage {
        available: items.iter().filter(|i| i.status == "available").count(),
        stale: items.iter().filter(|i| i.status == "stale").count(),
        missing: items.iter().filter(|i| i.status == "missing").count(),
        insufficient: items.iter().filter(|i| i.status == "insufficient_sample").count(),
    };
    let pack_id = market
        .as_ref()
        .and_then(|m| m.get("pack_id"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let pack_hash = market
        .as_ref()
        .and_then(|m| m.get("pack_hash"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    Ok(EvidenceSnapshot {
        id: id[..16].to_string(), structure_version: SNAPSHOT_VERSION.into(), rule_version: RULE_VERSION.into(),
        eval_date, scope: scope.into(), created_at: now(), pack_id, pack_hash, coverage, items, gaps,
    })
}

pub fn compute_financials(f: &FinancialReport) -> FinancialMetrics {
    let mut out = FinancialMetrics::default();
    let get = |k: &str| f.fields.get(k).and_then(|v| v.value);
    // 各指标独立计算：缺营收不应阻断已有资产的负债率。
    if let (Some(rev), Some(prev)) = (get("revenue"), get("prev_revenue")) {
        if prev > 0.0 {
            out.revenue_yoy = Some((rev / prev - 1.0) * 100.0);
        } else {
            out.set_reason("revenue_yoy", "上期营收为零或负，同比不适用".into());
        }
    } else {
        out.set_reason("revenue_yoy", "缺少营收或上期营收，营收同比不计算".into());
    }
    if let (Some(profit), Some(prev)) = (get("net_profit"), get("prev_net_profit")) {
        if prev > 0.0 {
            out.profit_yoy = Some((profit / prev - 1.0) * 100.0);
        } else {
            out.set_reason("profit_yoy", "上期归母净利为零或负，同比不适用".into());
        }
    } else {
        out.set_reason("profit_yoy", "缺少归母净利或上期归母净利，净利同比不计算".into());
    }
    if let (Some(a), Some(l)) = (get("total_assets"), get("total_liabilities")) {
        if a > 0.0 {
            out.debt_ratio = Some(l / a * 100.0);
        } else {
            out.set_reason("debt_ratio", "总资产为零或负，负债率不适用".into());
        }
    } else {
        out.set_reason("debt_ratio", "缺少总资产或总负债，负债率不计算".into());
    }
    if let (Some(cf), Some(p)) = (get("operating_cash_flow"), get("net_profit")) {
        if p > 0.0 {
            out.cash_profit_ratio = Some(cf / p);
        } else {
            out.set_reason("cash_profit_ratio", "归母净利为零或负，现金利润匹配不适用".into());
        }
    } else {
        out.set_reason("cash_profit_ratio", "缺少经营现金流或归母净利，现金利润匹配不计算".into());
    }
    if let (Some(cf), Some(capex)) = (get("operating_cash_flow"), get("capex")) {
        if cf.is_finite() && capex.is_finite() {
            // 无论资本开支在原始报表中记为正数还是负数，均按现金流出绝对值扣减。
            out.free_cash_flow_proxy = Some(cf - capex.abs());
        } else {
            out.set_reason("free_cash_flow_proxy", "经营现金流或资本开支非有限值，自由现金流近似不计算".into());
        }
    } else {
        out.set_reason("free_cash_flow_proxy", "缺少经营现金流或资本开支，自由现金流近似不计算".into());
    }
    out
}

fn report_field(f: &FinancialReport, key: &str) -> Option<f64> {
    f.fields
        .get(key)
        .and_then(|v| v.value)
        .filter(|v| v.is_finite())
}

fn report_roe_pct(f: &FinancialReport) -> Option<f64> {
    if let Some(roe) = f.roe.filter(|v| v.is_finite()) {
        return Some(roe);
    }
    match (report_field(f, "net_profit"), report_field(f, "equity")) {
        (Some(np), Some(eq)) if eq > 0.0 => Some(np / eq * 100.0),
        _ => None,
    }
}

fn report_oe_proxy(f: &FinancialReport) -> Option<f64> {
    match (
        report_field(f, "operating_cash_flow"),
        report_field(f, "capex"),
    ) {
        (Some(cf), Some(capex)) => Some(cf - capex.abs()),
        _ => None,
    }
}

/// 3–5 年多期财务质量评估（含防未来函数与金融行业豁免）。
pub fn compute_multi_period_quality(
    series: &FinancialSeries,
    eval_date: &str,
    strict_backtest: bool,
) -> MultiPeriodQualityMetrics {
    let mut out = MultiPeriodQualityMetrics::default();
    let (filtered, filter_warnings) = series.filter_as_of(eval_date, strict_backtest);
    out.warnings.extend(filter_warnings);

    // 多期质量只按年报口径：东财中报/季报是 YTD 累计值，不能与年报混入同一 3–5 年窗口。
    // 最新季报仍用于单期快照/展示，但不得进入累计 OE、ROE 统计和分红连续性。
    let annual: Vec<FinancialReport> = filtered
        .iter()
        .filter(|r| r.period.ends_with("-12-31"))
        .cloned()
        .collect();
    let window: &[FinancialReport] = if annual.len() > 5 {
        &annual[annual.len() - 5..]
    } else {
        &annual
    };
    out.periods_used = window.len();

    let latest_flag = window.last().and_then(|r| r.is_financial_sector);
    let latest_ind = window.last().and_then(|r| r.industry.as_deref());
    let is_fin = is_financial_industry(
        series.industry.as_deref().or(latest_ind),
        series.is_financial_sector.or(latest_flag),
    );
    out.is_financial_sector = is_fin;

    if window.is_empty() {
        let reason = if filtered.is_empty() {
            "NO_REPORTS_AS_OF"
        } else {
            "NO_ANNUAL_REPORTS_AS_OF"
        };
        out.metric_reasons
            .insert("multi_period".into(), reason.into());
        return out;
    }

    if is_fin {
        out.metric_reasons
            .insert("oe_proxy".into(), "FINANCIAL_SECTOR_EXEMPT".into());
        out.metric_reasons
            .insert("cum_oe_ratio".into(), "FINANCIAL_SECTOR_EXEMPT".into());
        out.metric_reasons.insert(
            "high_leverage_roe_warning".into(),
            "FINANCIAL_SECTOR_EXEMPT".into(),
        );
    } else {
        let latest = window.last().expect("非空窗口");
        out.oe_proxy_latest = report_oe_proxy(latest);
        if out.oe_proxy_latest.is_none() {
            out.metric_reasons
                .insert("oe_proxy".into(), "MISSING_OCF_OR_CAPEX".into());
        }
        let mut oe_np_pairs = Vec::new();
        for r in window {
            if let (Some(oe), Some(np)) = (report_oe_proxy(r), report_field(r, "net_profit")) {
                oe_np_pairs.push((oe, np));
            }
        }
        if oe_np_pairs.len() >= 3 {
            let sum_oe: f64 = oe_np_pairs.iter().map(|(oe, _)| *oe).sum();
            let sum_np: f64 = oe_np_pairs.iter().map(|(_, np)| *np).sum();
            out.cum_oe = Some(sum_oe);
            out.cum_net_profit = Some(sum_np);
            if sum_np <= 0.0 {
                out.cum_oe_ratio = None;
                out.metric_reasons
                    .insert("cum_oe_ratio".into(), "CUM_NET_PROFIT_NON_POSITIVE".into());
                out.warnings.push(
                    "3-5年累计归母净利非正，累计 OE/净利比不适用（双负防护）".into(),
                );
            } else {
                out.cum_oe_ratio = Some(sum_oe / sum_np);
            }
        } else {
            out.metric_reasons
                .insert("cum_oe_ratio".into(), "MULTI_PERIOD_SAMPLE_UNDER_3".into());
        }

        let latest_m = compute_financials(latest);
        let (debt_opt, debt_is_proxy) = match latest_m.debt_ratio {
            Some(d) => (Some(d), false),
            None => {
                let liab = latest.fields.get("total_liabilities").and_then(|v| v.value).filter(|v| v.is_finite() && *v >= 0.0);
                let eq = latest.fields.get("equity").and_then(|v| v.value).filter(|v| v.is_finite() && *v > 0.0);
                match (liab, eq) {
                    (Some(l), Some(e)) => (Some(l / (l + e) * 100.0), true),
                    _ => (None, false),
                }
            }
        };
        if let (Some(roe), Some(debt)) = (report_roe_pct(latest), debt_opt) {
            if roe >= 15.0 && debt >= 70.0 {
                out.high_leverage_roe_warning = true;
                if debt_is_proxy {
                    out.warnings.push(
                        "非金融企业高 ROE 伴随高代理资产负债率[负债/(负债+净资产)>=70%]风险观测（缺少 total_assets，仅供参考）".into(),
                    );
                } else {
                    out.warnings
                        .push("非金融企业高 ROE 伴随高资产负债率(>=70%)风险观测".into());
                }
            }
        }
    }

    let roes: Vec<f64> = window.iter().filter_map(report_roe_pct).collect();
    if !roes.is_empty() {
        let mut sorted = roes.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let mid = sorted.len() / 2;
        let median = if sorted.len() % 2 == 1 {
            sorted[mid]
        } else {
            (sorted[mid - 1] + sorted[mid]) / 2.0
        };
        let min_v = sorted[0];
        let mean = roes.iter().sum::<f64>() / roes.len() as f64;
        let var = roes.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / roes.len() as f64;
        out.roe_median = Some(median);
        out.roe_min = Some(min_v);
        out.roe_std = Some(var.sqrt());
    } else {
        out.metric_reasons
            .insert("roe_stability".into(), "MISSING_ROE_SERIES".into());
    }
    out.consecutive_roe_ge_15 = window
        .iter()
        .rev()
        .take_while(|r| report_roe_pct(r).is_some_and(|v| v >= 15.0))
        .count();

    let mut has_div_field = false;
    let mut div_years = 0usize;
    for r in window {
        let d = r
            .dividend_cash
            .filter(|v| v.is_finite())
            .or_else(|| report_field(r, "dividend_cash"))
            .or_else(|| report_field(r, "dividend_yield"))
            .or_else(|| report_field(r, "dividend_per_share"));
        if let Some(val) = d {
            has_div_field = true;
            if val > 0.0 {
                div_years += 1;
            }
        }
    }
    out.dividend_years = div_years;
    if has_div_field {
        out.dividend_continuity = Some(div_years as f64 / window.len() as f64);
    } else {
        out.metric_reasons
            .insert("dividend_continuity".into(), "MISSING_DIVIDEND_DATA".into());
    }

    let shares: Vec<f64> = window
        .iter()
        .filter_map(|r| {
            r.total_shares
                .or_else(|| report_field(r, "total_shares"))
                .filter(|s| s.is_finite() && *s > 0.0)
        })
        .collect();
    if shares.len() >= 2 {
        let first = shares[0];
        let last = *shares.last().unwrap();
        out.net_share_change = Some((last - first) / first);
    } else {
        out.metric_reasons
            .insert("net_share_change".into(), "INSUFFICIENT_SHARE_SERIES".into());
    }

    out
}

/// 基于多期财报序列与防未来函数门槛构建个股证据快照。
pub fn build_stock_series_snapshot(
    series: &FinancialSeries,
    eval_date: &str,
    strict_backtest: bool,
    quote: Option<&serde_json::Value>,
) -> Result<EvidenceSnapshot, String> {
    let (filtered, _) = series.filter_as_of(eval_date, strict_backtest);
    let q = compute_multi_period_quality(series, eval_date, strict_backtest);
    let latest_report = filtered.last().cloned();
    let market_payload = quote.map(|v| serde_json::json!({ "date": eval_date, "quote": v }));

    let mut items = Vec::new();
    let mut gaps = q.warnings.clone();
    if let Some(ref latest) = latest_report {
        let base_snap = build_snapshot("stock", market_payload, vec![], Some(latest.clone()))?;
        items.extend(base_snap.items);
        gaps.extend(
            base_snap
                .gaps
                .into_iter()
                .filter(|g| !(quote.is_some() && g == "市场观察缺失：快照没有 review.market")),
        );
    } else {
        gaps.push("NO_REPORTS_AS_OF".into());
    }

    let period_tag = latest_report.as_ref().map(|r| r.period.clone());
    let company = if !series.name.is_empty() {
        series.name.as_str()
    } else {
        latest_report
            .as_ref()
            .map(|r| r.company.as_str())
            .unwrap_or(&series.code)
    };

    let push_series_metric = |items: &mut Vec<EvidenceItem>,
                              id: &str,
                              label: &str,
                              val: Option<String>,
                              unit: &str,
                              exempt: bool,
                              reason_key: &str| {
        if let Some(existing) = items.iter_mut().find(|it| it.id == id) {
            *existing = item(
                id,
                "financial",
                format!("{company} {label}"),
                val,
                unit,
                period_tag.clone(),
                "本地多期计算",
                if exempt {
                    "not_applicable"
                } else if val_exists(&existing.value) {
                    "available"
                } else {
                    "missing"
                },
                "",
            );
            let _ = reason_key;
            return;
        }
        let status = if exempt {
            "not_applicable"
        } else if val.is_some() {
            "available"
        } else {
            "missing"
        };
        let reason = if exempt {
            "FINANCIAL_SECTOR_EXEMPT".to_string()
        } else if val.is_some() {
            String::new()
        } else {
            q.metric_reasons
                .get(reason_key)
                .cloned()
                .unwrap_or_else(|| "UNAVAILABLE".into())
        };
        items.push(item(
            id,
            "financial",
            format!("{company} {label}"),
            val,
            unit,
            period_tag.clone(),
            "本地多期计算",
            status,
            &reason,
        ));
    };

    fn val_exists(v: &Option<String>) -> bool {
        v.is_some()
    }

    // 只写非金融行业的所有者盈余和多期比率，避免覆盖单期快照中已有的相同项时逻辑冲突
    items.retain(|it| it.id != "fin:oe_proxy");
    push_series_metric(
        &mut items,
        "fin:oe_proxy",
        "所有者盈余近似(OE)",
        q.oe_proxy_latest.map(|v| format!("{v:.2}")),
        "CNY",
        q.is_financial_sector,
        "oe_proxy",
    );
    push_series_metric(
        &mut items,
        "fin:cum_oe_ratio",
        "累计 OE/净利比",
        q.cum_oe_ratio.map(|v| format!("{v:.2}")),
        "times",
        q.is_financial_sector,
        "cum_oe_ratio",
    );
    push_series_metric(
        &mut items,
        "fin:roe_median",
        "ROE 中位数(3-5年)",
        q.roe_median.map(|v| format!("{v:.2}%")),
        "percent",
        false,
        "roe_stability",
    );
    push_series_metric(
        &mut items,
        "fin:roe_min",
        "ROE 最低值(3-5年)",
        q.roe_min.map(|v| format!("{v:.2}%")),
        "percent",
        false,
        "roe_stability",
    );
    push_series_metric(
        &mut items,
        "fin:roe_std",
        "ROE 标准差(3-5年)",
        q.roe_std.map(|v| format!("{v:.2}%")),
        "percent",
        false,
        "roe_stability",
    );
    push_series_metric(
        &mut items,
        "fin:consecutive_roe_ge_15",
        "连续 ROE>=15% 期数",
        if q.roe_median.is_some() {
            Some(q.consecutive_roe_ge_15.to_string())
        } else {
            None
        },
        "periods",
        false,
        "roe_stability",
    );
    push_series_metric(
        &mut items,
        "fin:dividend_continuity",
        "分红连续性",
        q.dividend_continuity.map(|v| format!("{:.2}%", v * 100.0)),
        "percent",
        false,
        "dividend_continuity",
    );
    push_series_metric(
        &mut items,
        "fin:net_share_change",
        "净股本变化率",
        q.net_share_change.map(|v| format!("{:+.2}%", v * 100.0)),
        "percent",
        false,
        "net_share_change",
    );

    let mut hasher = Sha256::new();
    hasher.update(serde_json::to_vec(&items).map_err(|e| e.to_string())?);
    hasher.update(b"stock_series");
    let id = format!("{:x}", hasher.finalize());
    let coverage = Coverage {
        available: items.iter().filter(|i| i.status == "available").count(),
        stale: items.iter().filter(|i| i.status == "stale").count(),
        missing: items.iter().filter(|i| i.status == "missing").count(),
        insufficient: items
            .iter()
            .filter(|i| i.status == "insufficient_sample")
            .count(),
    };
    Ok(EvidenceSnapshot {
        id: id[..16].to_string(),
        structure_version: SNAPSHOT_VERSION.into(),
        rule_version: RULE_VERSION.into(),
        eval_date: eval_date.to_string(),
        scope: "stock".into(),
        created_at: now(),
        pack_id: None,
        pack_hash: None,
        coverage,
        items,
        gaps,
    })
}

pub fn deterministic_report(s: &EvidenceSnapshot) -> ResearchReport {
    let mut findings = Vec::new();
    for i in s.items.iter().filter(|i| i.status == "available").take(6) {
        findings.push(ReportFinding {
            text: format!("{}：{} {}", i.label, i.value.clone().unwrap_or_else(|| "—".into()), i.unit),
            evidence_ids: vec![i.id.clone()],
        });
    }
    let refs = findings.iter().flat_map(|f| f.evidence_ids.clone()).collect();
    ResearchReport {
        report_version: REPORT_VERSION.into(), snapshot_id: s.id.clone(), scope: s.scope.clone(), generated_at: now(),
        mode: "deterministic".into(), title: format!("拾穗{}证据报告", match s.scope.as_str() { "market" => "市场", "portfolio" => "组合", _ => "个股" }),
        overview: format!("本报告基于 {} 条证据，可用 {} 条，缺口 {} 条。", s.items.len(), s.coverage.available, s.gaps.len()),
        findings, references: refs, contradictions: vec![], gaps: s.gaps.clone(),
        checklist: vec!["核对数据日期与来源".into(), "确认缺口是否影响结论".into(), "复核组合暴露与资金纪律".into()],
        disclaimer: "本报告只整理公开证据与缺口，不构成投资建议；不提供交易指令、价位或收益承诺。".into(),
        validation_errors: vec![],
        degradation_reason: None,
    }
}

fn is_clause_separator(ch: char) -> bool {
    matches!(
        ch,
        '，' | '。' | '；' | '！' | '？' | '：' | ',' | '.' | ';' | '!' | '?' | ':' | '(' | '（' | '\n' | '\r'
    )
}

fn contains_unnegated_banned(text: &str, term: &str) -> bool {
    const NEG_PREFIXES: &[&str] = &[
        "不构成", "并非", "绝非", "不提供", "未提供", "不给出", "未给出", "不做", "不作", "未做",
        "未作", "不含", "不包含", "不输出", "不产生", "暂无", "没有", "不承诺",
    ];
    const WU_ALLOWED_PRECEDING: &[&str] = &["且", "并", "亦", "而", "及", "与", "或", "且并"];
    const OPTIONAL_MODIFIERS: &[&str] = &["任何", "具体", "明确", "个股", "直接"];
    const ADVICE_SUFFIXES: &[&str] = &["建议", "指令", "信号", "结论", "推荐", "提示"];

    for (idx, _) in text.match_indices(term) {
        let prefix_full = &text[..idx];
        let clause_start = prefix_full
            .char_indices()
            .rev()
            .find(|(_, ch)| is_clause_separator(*ch))
            .map(|(pos, ch)| pos + ch.len_utf8())
            .unwrap_or(0);
        let mut before = prefix_full[clause_start..].trim_end();
        loop {
            let trimmed = before.trim_end();
            if let Some(m) = OPTIONAL_MODIFIERS.iter().find(|m| trimmed.ends_with(*m)) {
                before = trimmed[..trimmed.len() - m.len()].trim_end();
            } else {
                before = trimmed;
                break;
            }
        }
        let after = text[idx + term.len()..].trim_start();
        let exempted_wu = before.strip_suffix("无").is_some_and(|head| {
            let h = head.trim_end();
            h.is_empty() || WU_ALLOWED_PRECEDING.iter().any(|p| h.ends_with(p))
        });
        let exempted_general = NEG_PREFIXES.iter().any(|p| before.ends_with(p)) || exempted_wu;
        let exempted_guarantee =
            term == "保证收益" && ["不", "无法", "不能"].iter().any(|p| before.ends_with(p));
        let exempted_non_advice =
            before.ends_with("非") && ADVICE_SUFFIXES.iter().any(|s| after.starts_with(s));
        if !(exempted_general || exempted_guarantee || exempted_non_advice) {
            return true;
        }
    }
    false
}

/// 研报唯一校验入口。
///
/// 先对当前（原始）字段收集全部错误，再剔除未知引用；已记录的错误只增不减，
/// 因此同一报告重复校验结果不变，清洗后的引用也不会让首次错误消失。
/// 需要从零开始校验时，应新建报告对象。
pub fn validate_report(r: &mut ResearchReport, s: &EvidenceSnapshot) {
    let allowed: std::collections::BTreeSet<&str> = s.items.iter().map(|i| i.id.as_str()).collect();
    let mut errs = Vec::new();
    if s.id.trim().is_empty() {
        errs.push("快照标识为空".into());
    }
    if r.report_version != REPORT_VERSION {
        errs.push("研报版本不匹配".into());
    }
    if s.structure_version != SNAPSHOT_VERSION {
        errs.push("快照结构版本不匹配".into());
    }
    if r.snapshot_id != s.id {
        errs.push("快照标识不匹配".into());
    }
    if !["market", "portfolio", "stock"].contains(&r.scope.as_str()) {
        errs.push("研报范围无效".into());
    }
    if !["market", "portfolio", "stock"].contains(&s.scope.as_str()) {
        errs.push("快照范围无效".into());
    }
    if r.scope != s.scope {
        errs.push("研报范围与快照范围不一致".into());
    }
    if r.findings.len() > 20 {
        errs.push("发现条目过多".into());
    }
    for f in &mut r.findings {
        let invalid_ids: Vec<&String> = f
            .evidence_ids
            .iter()
            .filter(|id| !allowed.contains(id.as_str()))
            .collect();
        if !invalid_ids.is_empty() {
            let ids = invalid_ids.iter().map(|id| id.as_str()).collect::<Vec<_>>().join(",");
            errs.push(format!("发现包含无效引用（{ids}）：{}", f.text));
        }
        f.evidence_ids.retain(|id| allowed.contains(id.as_str()));
        if f.evidence_ids.is_empty() {
            errs.push(format!("发现缺少有效引用：{}", f.text));
        }
        if f.text.chars().count() > 500 {
            errs.push("发现条目过长".into());
        }
    }
    // 所有会进入 Markdown 的文本逐字段独立做禁用表述检查，防止跨字段拼接误放行或误伤。
    let banned = ["买入", "卖出", "加仓", "减仓", "目标价", "收益预测", "保证收益", "仓位", "评分"];
    let mut fields_to_scan: Vec<&str> = vec![
        &r.title,
        &r.scope,
        &r.overview,
        &r.disclaimer,
        &r.generated_at,
        &r.mode,
        &s.id,
        &s.structure_version,
        &s.rule_version,
        &s.eval_date,
        &s.scope,
    ];
    if let Some(reason) = &r.degradation_reason {
        fields_to_scan.push(reason);
    }
    if let Some(pid) = &s.pack_id {
        fields_to_scan.push(pid);
    }
    if let Some(ph) = &s.pack_hash {
        fields_to_scan.push(ph);
    }
    for f in &r.findings {
        fields_to_scan.push(&f.text);
        for id in &f.evidence_ids {
            fields_to_scan.push(id);
        }
    }
    for text in r
        .contradictions
        .iter()
        .chain(r.gaps.iter())
        .chain(r.checklist.iter())
    {
        fields_to_scan.push(text);
    }
    for b in banned {
        if fields_to_scan.iter().any(|field| contains_unnegated_banned(field, b)) {
            errs.push(format!("包含禁止表述：{b}"));
        }
    }
    r.references = r.findings.iter().flat_map(|f| f.evidence_ids.clone()).collect();
    // 保留首次校验结论；后续清洗/重校验只能追加，不能覆盖。
    let mut merged = Vec::new();
    for err in std::mem::take(&mut r.validation_errors).into_iter().chain(errs) {
        if !merged.contains(&err) {
            merged.push(err);
        }
    }
    r.validation_errors = merged;
    if !r.validation_errors.is_empty() && r.mode != "deterministic" {
        r.mode = "ai_degraded".into();
    }
}

pub fn parse_financial_json(text: &str) -> Result<FinancialReport, String> {
    let mut f: FinancialReport = serde_json::from_str(text).map_err(|e| format!("财报 JSON 解析失败：{e}"))?;
    normalize_financial(&mut f)?;
    Ok(f)
}

fn parse_research_csv_line(line: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars().peekable();
    let mut in_quotes = false;
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(ch);
            }
        } else if ch == '"' {
            if !cur.trim().is_empty() {
                return Err("CSV 引号格式非法".into());
            }
            in_quotes = true;
        } else if ch == ',' {
            out.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    if in_quotes {
        return Err("CSV 引号未闭合".into());
    }
    out.push(cur.trim().to_string());
    Ok(out)
}

pub fn parse_financial_csv(text: &str) -> Result<FinancialReport, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header = lines.next().ok_or("CSV 为空")?;
    let heads = parse_research_csv_line(header)?;
    let row = lines.next().ok_or("CSV 缺少数据行")?;
    if lines.next().is_some() {
        return Err("单期财报 CSV 仅支持 1 条数据行，请改用上证50 多行导入".into());
    }
    let vals = parse_research_csv_line(row)?;
    let mut f = FinancialReport { version: FINANCIAL_VERSION.into(), ..Default::default() };
    let mut fields = std::collections::BTreeMap::new();
    for (i, h) in heads.iter().enumerate() {
        let v = vals.get(i).map(String::as_str).unwrap_or("");
        match h.as_str() {
            "code" => f.code = v.into(), "market" => f.market = v.into(), "company" => f.company = v.into(),
            "period" => f.period = v.into(), "disclosed_at" => f.disclosed_at = v.into(),
            "currency" => f.currency = v.into(), "unit" => f.unit = v.into(), "scope" => f.scope = v.into(),
            "announcement_url" => f.announcement_url = v.into(),
            other => {
                let num = if v.is_empty() {
                    None
                } else {
                    let parsed = v.parse::<f64>().map_err(|_| format!("字段 {other} 不是数字：{v}"))?;
                    if !parsed.is_finite() {
                        return Err(format!("字段 {other} 不是有限数字：{v}"));
                    }
                    Some(parsed)
                };
                fields.insert(other.to_string(), FinancialValue { value: num, raw: v.into(), page: None });
            }
        }
    }
    f.fields = fields;
    normalize_financial(&mut f)?;
    Ok(f)
}

fn is_non_monetary_financial_field(key: &str) -> bool {
    let lower = key.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "roe"
            | "roa"
            | "roic"
            | "eps"
            | "bps"
            | "dps"
            | "dividend_per_share"
            | "dividend_yield"
            | "total_shares"
            | "float_shares"
            | "gross_margin"
            | "net_margin"
            | "operating_margin"
            | "debt_ratio"
            | "payout_ratio"
            | "pe"
            | "pb"
            | "ps"
            | "pcf"
    ) || lower.ends_with("_ratio")
        || lower.ends_with("_pct")
        || lower.ends_with("_rate")
        || lower.ends_with("_margin")
        || lower.ends_with("_yield")
        || lower.ends_with("_per_share")
        || lower.ends_with("_shares")
}

pub fn normalize_financial(f: &mut FinancialReport) -> Result<(), String> {
    if f.code.len() != 6 || !f.code.chars().all(|c| c.is_ascii_digit()) { return Err("证券代码必须是 6 位数字".into()); }
    let period = chrono::NaiveDate::parse_from_str(&f.period, "%Y-%m-%d").map_err(|_| "报告期末必须是合法 YYYY-MM-DD".to_string())?;
    if !f.disclosed_at.is_empty() {
        let disclosed = chrono::NaiveDate::parse_from_str(&f.disclosed_at, "%Y-%m-%d").map_err(|_| "披露时间必须是合法 YYYY-MM-DD".to_string())?;
        if disclosed < period { return Err("披露时间不得早于报告期末".into()); }
    }
    if !f.market.is_empty() && !["SH", "SZ", "BJ"].contains(&f.market.as_str()) { return Err("市场必须是 SH/SZ/BJ".into()); }
    if !["CNY"].contains(&f.currency.as_str()) { return Err("首版只支持 CNY".into()); }
    let mult = match f.unit.as_str() { "元" => 1.0, "万元" => 10_000.0, "亿元" => 100_000_000.0, _ => return Err("单位必须是 元/万元/亿元".into()) };
    if !f.normalized {
        for (k, v) in f.fields.iter_mut() {
            if let Some(x) = v.value {
                if !is_non_monetary_financial_field(k) {
                    let scaled = x * mult;
                    if !scaled.is_finite() {
                        return Err(format!("字段 {k} 单位换算后溢出或非有限值"));
                    }
                    v.value = Some(scaled);
                }
            }
            v.raw = if v.raw.is_empty() { v.value.map(|x| x.to_string()).unwrap_or_default() } else { v.raw.clone() };
        }
        f.unit = "元".into();
        f.normalized = true;
    }
    if f.scope.is_empty() { f.scope = "consolidated".into(); }
    if !["consolidated", "parent"].contains(&f.scope.as_str()) { return Err("报表范围必须是 consolidated/parent".into()); }
    if f.version.is_empty() { f.version = FINANCIAL_VERSION.into(); }
    Ok(())
}

pub fn report_markdown(r: &ResearchReport, s: &EvidenceSnapshot) -> String {
    let mut out = format!("# {}\n\n- 快照：{}（{}）\n- 范围：{}\n- 生成：{} / {}\n- 数据截至：{}\n- 规则：{}\n",
        r.title, s.id, s.structure_version, r.scope, r.generated_at, r.mode, s.eval_date, s.rule_version);
    if s.pack_id.is_some() || s.pack_hash.is_some() {
        out.push_str(&format!(
            "- 本地 Pack：{}（manifest sha256 {}）\n",
            s.pack_id.as_deref().unwrap_or("—"),
            s.pack_hash.as_deref().unwrap_or("—")
        ));
    }
    if let Some(reason) = &r.degradation_reason {
        out.push_str(&format!("- 降级原因：{reason}\n"));
    }
    out.push_str(&format!("\n{}\n\n## 主要发现\n\n", r.overview));
    for f in &r.findings { out.push_str(&format!("- {} [{}]\n", f.text, f.evidence_ids.join(", "))); }
    if !r.validation_errors.is_empty() {
        out.push_str("\n## 校验错误\n\n");
        for e in &r.validation_errors { out.push_str(&format!("- {e}\n")); }
        out.push_str("\n> 校验错误未清零的报告不得保存或导出；本节仅供排查。\n");
    }
    if !r.contradictions.is_empty() { out.push_str("\n## 矛盾\n\n"); for c in &r.contradictions { out.push_str(&format!("- {c}\n")); } }
    if !r.gaps.is_empty() { out.push_str("\n## 缺口\n\n"); for g in &r.gaps { out.push_str(&format!("- {g}\n")); } }
    out.push_str("\n## 待核对\n\n"); for c in &r.checklist { out.push_str(&format!("- {c}\n")); }
    out.push_str(&format!("\n> {}\n", r.disclaimer));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap() -> EvidenceSnapshot {
        build_snapshot("market", Some(serde_json::json!({
            "review": {"eval_date":"2026-11-20","pe":[{"index_code":"000300","name":"沪深300","pe":12.5,"pct":0.25,"status":"available","reason":"OK","as_of":"2026-11-20","sample":500,"window_start":"2021-11-20","window_end":"2026-11-20"}],"dividend_spread":{"value":0.5,"status":"available","reason":"OK","as_of":"2026-11-20"},"earnings_spread":{"value":7.5,"status":"available","reason":"OK","as_of":"2026-11-20"}},
            "temperature": 50.0, "adv": 2000, "dec": 2000, "vol_pct": 0.5, "spread20": 0.01
        })), vec![], None).unwrap()
    }

    #[test]
    fn snapshot_is_deterministic_and_has_ids() {
        let a = snap(); let b = snap();
        assert_eq!(a.id, b.id);
        assert!(a.items.iter().any(|i| i.id == "pe:000300"));
        assert_eq!(a.coverage.available, a.items.iter().filter(|i| i.status == "available").count());
        assert!(a.pack_id.is_none() && a.pack_hash.is_none());
    }

    #[test]
    fn snapshot_and_markdown_propagate_pack_id_and_hash() {
        let s = build_snapshot("market", Some(serde_json::json!({
            "pack_id": "pack-20261221",
            "pack_hash": "a1b2c3d4e5f6",
            "review": {"eval_date":"2026-12-21","pe":[],"dividend_spread":{"status":"missing","reason":"EMPTY"},"earnings_spread":{"status":"missing","reason":"EMPTY"}}
        })), vec![], None).unwrap();
        assert_eq!(s.pack_id.as_deref(), Some("pack-20261221"));
        assert_eq!(s.pack_hash.as_deref(), Some("a1b2c3d4e5f6"));
        let r = deterministic_report(&s);
        let md = report_markdown(&r, &s);
        assert!(md.contains("本地 Pack：pack-20261221（manifest sha256 a1b2c3d4e5f6）"), "{md}");
    }

    #[test]
    fn missing_market_observation_is_exported_as_missing_not_zero() {
        let s = build_snapshot(
            "market",
            Some(serde_json::json!({
                "review": {
                    "eval_date": "2026-11-20",
                    "market": [
                        {"key":"sentiment:temperature","label":"市场温度：数据不可用","status":"missing","value":null,"reason":"TEMPERATURE_INPUT_MISSING","source":"exp:shisui"},
                        {"key":"sentiment:volume","label":"量能 120 日分位：数据不可用","status":"missing","value":null,"reason":"VOLUME_SERIES_EMPTY","source":"exp:shisui"},
                        {"key":"sentiment:breadth","label":"上涨 / 下跌家数：数据不可用","status":"missing","value":null,"reason":"BREADTH_UNAVAILABLE","source":"proxy:etf-agent"}
                    ]
                }
            })),
            vec![],
            None,
        )
        .unwrap();
        let temp = s
            .items
            .iter()
            .find(|i| i.id == "sentiment:temperature")
            .expect("温度证据项必须保留");
        assert_eq!(temp.status, "missing");
        assert!(temp.value.is_none(), "缺失证据不得输出 0 值");
        assert_eq!(temp.reason, "TEMPERATURE_INPUT_MISSING");
        assert!(s.gaps.iter().any(|g| g.contains("BREADTH_UNAVAILABLE")));
        assert_eq!(
            s.coverage.missing,
            s.items.iter().filter(|i| i.status == "missing").count()
        );
    }

    #[test]
    fn stale_market_observation_is_exported_as_stale_not_available() {
        let s = build_snapshot(
            "market",
            Some(serde_json::json!({
                "review": {
                    "eval_date": "2026-11-20",
                    "market": [
                        {"key":"sentiment:temperature","label":"市场温度：数据过期","status":"stale","value":null,"reason":"TEMPERATURE_INPUT_STALE","source":"exp:shisui"},
                        {"key":"sentiment:breadth","label":"上涨 / 下跌家数：数据过期","status":"stale","value":null,"reason":"BREADTH_STALE","source":"proxy:etf-agent"}
                    ]
                }
            })),
            vec![],
            None,
        )
        .unwrap();
        let temp = s
            .items
            .iter()
            .find(|i| i.id == "sentiment:temperature")
            .expect("温度证据项必须保留");
        assert_eq!(temp.status, "stale");
        assert!(temp.value.is_none(), "过期证据不得输出冻结数值");
        assert_eq!(temp.reason, "TEMPERATURE_INPUT_STALE");
        assert!(s.gaps.iter().any(|g| g.contains("BREADTH_STALE")));
    }

    #[test]
    fn deterministic_report_refs_exist() {
        let s = snap(); let r = deterministic_report(&s);
        assert!(r.references.iter().all(|id| s.items.iter().any(|i| &i.id == id)));
        assert!(!r.disclaimer.is_empty());
    }

    #[test]
    fn financial_json_converts_unit_and_metrics() {
        let text = r#"{"code":"600000","market":"SH","company":"示例","period":"2025-12-31","disclosed_at":"2026-03-01","currency":"CNY","unit":"万元","scope":"consolidated","fields":{"revenue":{"value":100},"prev_revenue":{"value":80},"net_profit":{"value":10},"prev_net_profit":{"value":8},"total_assets":{"value":500},"total_liabilities":{"value":200},"operating_cash_flow":{"value":15}}}"#;
        let f = parse_financial_json(text).unwrap();
        assert_eq!(f.fields["revenue"].value, Some(1_000_000.0));
        let m = compute_financials(&f);
        assert!((m.revenue_yoy.unwrap() - 25.0).abs() < 1e-9);
        assert!((m.debt_ratio.unwrap() - 40.0).abs() < 1e-9);
        let round = parse_financial_json(&serde_json::to_string(&f).unwrap()).unwrap();
        assert_eq!(round.fields["revenue"].value, Some(1_000_000.0), "已归一记录不得再次乘单位");
    }


    #[test]
    fn financial_metrics_are_independent_and_cash_ratio_is_times() {
        let text = r#"{"code":"600001","market":"SH","company":"示例","period":"2025-12-31","currency":"CNY","unit":"万元","scope":"consolidated","fields":{"total_assets":{"value":500},"total_liabilities":{"value":200},"operating_cash_flow":{"value":150},"net_profit":{"value":100}}}"#;
        let f = parse_financial_json(text).unwrap();
        let m = compute_financials(&f);
        assert!(m.revenue_yoy.is_none());
        assert!((m.debt_ratio.unwrap() - 40.0).abs() < 1e-9);
        assert!((m.cash_profit_ratio.unwrap() - 1.5).abs() < 1e-9);
        let s = build_snapshot("stock", None, vec![], Some(f)).unwrap();
        let cash = s.items.iter().find(|i| i.id == "fin:cash_profit_ratio").unwrap();
        assert_eq!(cash.unit, "times");
        assert_eq!(cash.value.as_deref(), Some("1.50"));
    }
    #[test]
    fn report_validation_drops_unknown_refs_and_bans_advice() {
        let s = snap(); let mut r = deterministic_report(&s);
        r.findings[0].evidence_ids.push("unknown".into());
        r.overview = "建议买入".into();
        validate_report(&mut r, &s);
        assert!(!r.findings[0].evidence_ids.contains(&"unknown".to_string()));
        assert!(!r.validation_errors.is_empty());
    }

    #[test]
    fn mixed_reference_error_is_idempotent_and_not_cleaned_away() {
        let s = snap();
        let mut r = deterministic_report(&s);
        let valid = r.findings[0].evidence_ids[0].clone();
        r.findings[0].evidence_ids = vec![valid.clone(), "unknown".into()];
        validate_report(&mut r, &s);
        let first = r.validation_errors.clone();
        assert!(
            first.iter().any(|e| e.contains("无效引用") && e.contains("unknown")),
            "{first:?}"
        );
        assert_eq!(r.findings[0].evidence_ids, vec![valid.clone()]);
        assert!(r.references.contains(&valid));
        assert!(!r.references.iter().any(|id| id == "unknown"));
        validate_report(&mut r, &s);
        assert_eq!(r.validation_errors, first, "重复校验不得清除首次错误");
    }

    #[test]
    fn validation_scans_every_markdown_text_field() {
        type Mut = fn(&mut ResearchReport);
        let cases: [(&str, Mut); 8] = [
            ("title", |r| r.title = "建议买入".into()),
            ("overview", |r| r.overview = "建议卖出".into()),
            ("checklist", |r| r.checklist = vec!["目标价 4000".into()]),
            ("contradictions", |r| r.contradictions = vec!["建议加仓".into()]),
            ("gaps", |r| r.gaps = vec!["收益预测".into()]),
            ("disclaimer", |r| r.disclaimer = "保证收益".into()),
            ("finding", |r| r.findings[0].text = "建议减仓".into()),
            ("degradation", |r| r.degradation_reason = Some("卖出".into())),
        ];
        for (tag, mutate) in cases {
            let s = snap();
            let mut r = deterministic_report(&s);
            mutate(&mut r);
            validate_report(&mut r, &s);
            assert!(
                r.validation_errors.iter().any(|e| e.contains("包含禁止表述")),
                "{tag}: {:?}",
                r.validation_errors
            );
        }
    }

    #[test]
    fn validation_checks_scope_against_snapshot() {
        let s = snap();
        let mut r = deterministic_report(&s);
        r.scope = "portfolio".into();
        validate_report(&mut r, &s);
        assert!(r
            .validation_errors
            .iter()
            .any(|e| e.contains("范围与快照范围不一致")));

        let mut r = deterministic_report(&s);
        r.overview = "无".into();
        r.checklist = vec!["买入".into()];
        validate_report(&mut r, &s);
        assert!(r.validation_errors.iter().any(|e| e.contains("包含禁止表述")), "跨字段不得拼接放行");
        let mut r2 = deterministic_report(&s);
        r2.overview = "综合评分 85，建议调整仓位".into();
        validate_report(&mut r2, &s);
        assert!(r2.validation_errors.iter().any(|e| e.contains("评分")), "{:?}", r2.validation_errors);
        assert!(r2.validation_errors.iter().any(|e| e.contains("仓位")), "{:?}", r2.validation_errors);
    }

    #[test]
    fn parse_financial_csv_handles_bom_quotes_and_rejects_multi_row_or_overflow() {
        let bom_csv = "\u{feff}code,market,company,period,disclosed_at,currency,unit,scope,revenue\n600519,SH,\"贵州,茅台\",2025-12-31,2026-04-01,CNY,万元,consolidated,100\n";
        let f = parse_financial_csv(bom_csv).unwrap();
        assert_eq!(f.company, "贵州,茅台");
        assert_eq!(f.fields["revenue"].value, Some(1_000_000.0));
        let multi = "code,market,company,period,currency,unit,revenue\n600519,SH,A,2025-12-31,CNY,元,1\n600519,SH,A,2024-12-31,CNY,元,2\n";
        assert!(parse_financial_csv(multi).is_err());
        let inf_csv = "code,market,company,period,currency,unit,revenue\n600519,SH,A,2025-12-31,CNY,亿元,1e305\n";
        assert!(parse_financial_csv(inf_csv).is_err());
        let mut dps_only = make_annual_report("2024-12-31", "2025-04-01", 100.0, 500.0, 120.0, 20.0);
        dps_only.dividend_cash = None;
        dps_only.total_shares = None;
        dps_only.fields.insert("dividend_per_share".into(), FinancialValue { value: Some(0.5), raw: "0.5".into(), page: None });
        let q = compute_multi_period_quality(&FinancialSeries { code: "600519".into(), name: "A".into(), industry: None, is_financial_sector: None, reports: vec![dps_only] }, "2025-05-01", true);
        assert_eq!(q.dividend_years, 1);
        assert_eq!(q.dividend_continuity, Some(1.0));
    }

    #[test]
    fn markdown_exposes_degradation_reason_without_blocking_gate() {
        let s = snap();
        let mut r = deterministic_report(&s);
        r.mode = "ai_degraded".into();
        r.degradation_reason = Some("AI 请求失败：timeout".into());
        validate_report(&mut r, &s);
        assert!(r.validation_errors.is_empty(), "{:?}", r.validation_errors);
        let md = report_markdown(&r, &s);
        assert!(md.contains("降级原因：AI 请求失败：timeout"));
    }

    #[test]
    fn financial_cash_profit_rejects_negative_profit_and_isolates_reasons() {
        let neg_both = r#"{"code":"600002","market":"SH","company":"示例","period":"2025-12-31","currency":"CNY","unit":"万元","scope":"consolidated","fields":{"operating_cash_flow":{"value":-50},"net_profit":{"value":-100},"total_assets":{"value":500},"total_liabilities":{"value":200}}}"#;
        let f = parse_financial_json(neg_both).unwrap();
        let m = compute_financials(&f);
        assert!(m.cash_profit_ratio.is_none(), "净利与现金流双负不得算出正匹配比");
        assert!(
            m.reason_for("cash_profit_ratio")
                .is_some_and(|r| r.contains("为零或负")),
            "{:?}",
            m.metric_reasons
        );

        let s = build_snapshot("stock", None, vec![], Some(f)).unwrap();
        let debt = s.items.iter().find(|i| i.id == "fin:debt_ratio").unwrap();
        assert_eq!(debt.status, "available");
        assert_eq!(debt.reason, "", "可用指标不得携带其他指标的原因");
        let cash = s.items.iter().find(|i| i.id == "fin:cash_profit_ratio").unwrap();
        assert_eq!(cash.status, "missing");
        assert!(cash.reason.contains("归母净利为零或负"), "{}", cash.reason);
        let profit_yoy = s.items.iter().find(|i| i.id == "fin:profit_yoy").unwrap();
        assert!(profit_yoy.reason.contains("净利同比"), "原因不得串台：{}", profit_yoy.reason);
    }

    #[test]
    fn financial_fcf_proxy_normalizes_capex_sign_and_enters_snapshot() {
        let pos_capex = r#"{"code":"600003","market":"SH","company":"示例","period":"2025-12-31","currency":"CNY","unit":"万元","scope":"consolidated","fields":{"operating_cash_flow":{"value":200},"capex":{"value":60}}}"#;
        let neg_capex = r#"{"code":"600003","market":"SH","company":"示例","period":"2025-12-31","currency":"CNY","unit":"万元","scope":"consolidated","fields":{"operating_cash_flow":{"value":200},"capex":{"value":-60}}}"#;
        let f_pos = parse_financial_json(pos_capex).unwrap();
        let f_neg = parse_financial_json(neg_capex).unwrap();
        let m_pos = compute_financials(&f_pos);
        let m_neg = compute_financials(&f_neg);
        assert_eq!(m_pos.free_cash_flow_proxy, Some(1_400_000.0));
        assert_eq!(m_neg.free_cash_flow_proxy, Some(1_400_000.0));

        let s = build_snapshot("stock", None, vec![], Some(f_pos)).unwrap();
        let fcf = s.items.iter().find(|i| i.id == "fin:free_cash_flow_proxy").unwrap();
        assert_eq!(fcf.status, "available");
        assert_eq!(fcf.unit, "CNY");
        assert_eq!(fcf.value.as_deref(), Some("1400000.00"));
    }

    #[test]
    fn validation_allows_negated_disclaimer_but_still_blocks_advice() {
        let s = snap();
        let mut ok_report = deterministic_report(&s);
        ok_report.overview = "本综述仅整理公开指标，不构成买入建议，未提供目标价，不做收益预测，不保证收益，亦非卖出指令。".into();
        validate_report(&mut ok_report, &s);
        assert!(ok_report.validation_errors.is_empty(), "{:?}", ok_report.validation_errors);

        for bad in [
            "不要错过买入窗口",
            "不构成买入建议，但建议买入",
            "不买入高估品种",
            "目标价 4000",
        ] {
            let mut r = deterministic_report(&s);
            r.overview = bad.into();
            validate_report(&mut r, &s);
            assert!(
                r.validation_errors.iter().any(|e| e.contains("包含禁止表述")),
                "应当拦截 {bad:?}：{:?}",
                r.validation_errors
            );
        }
    }

    fn make_annual_report(
        period: &str,
        disclosed_at: &str,
        np: f64,
        eq: f64,
        ocf: f64,
        capex: f64,
    ) -> FinancialReport {
        let mut fields = std::collections::BTreeMap::new();
        for (k, v) in [
            ("net_profit", np),
            ("equity", eq),
            ("operating_cash_flow", ocf),
            ("capex", capex),
            ("total_assets", eq * 2.0),
            ("total_liabilities", eq),
        ] {
            fields.insert(
                k.to_string(),
                FinancialValue {
                    value: Some(v),
                    raw: v.to_string(),
                    page: None,
                },
            );
        }
        FinancialReport {
            version: FINANCIAL_VERSION.into(),
            code: "600519".into(),
            market: "SH".into(),
            company: "示例公司".into(),
            period: period.into(),
            disclosed_at: disclosed_at.into(),
            currency: "CNY".into(),
            unit: "元".into(),
            scope: "consolidated".into(),
            normalized: true,
            dividend_cash: Some(np * 0.5),
            total_shares: Some(1_000_000.0),
            fields,
            ..Default::default()
        }
    }

    #[test]
    fn multi_period_oe_proxy_normalizes_capex_and_blocks_double_negative() {
        let r1 = make_annual_report("2022-12-31", "2023-04-01", 100.0, 500.0, 120.0, 20.0);
        let r2 = make_annual_report("2023-12-31", "2024-04-01", 110.0, 550.0, 140.0, -30.0);
        let r3 = make_annual_report("2024-12-31", "2025-04-01", 120.0, 600.0, 150.0, 40.0);
        let series = FinancialSeries {
            code: "600519".into(),
            name: "示例公司".into(),
            industry: Some("食品饮料".into()),
            is_financial_sector: None,
            reports: vec![r1, r2, r3],
        };
        let q = compute_multi_period_quality(&series, "2025-05-01", true);
        assert_eq!(q.periods_used, 3);
        assert!(!q.is_financial_sector);
        // r3: 150 - 40 = 110; cum OE = (120-20) + (140-30) + (150-40) = 100 + 110 + 110 = 320
        // cum NP = 100 + 110 + 120 = 330 => ratio = 320 / 330
        assert!((q.oe_proxy_latest.unwrap() - 110.0).abs() < 1e-9);
        assert!((q.cum_oe_ratio.unwrap() - (320.0 / 330.0)).abs() < 1e-9);
        assert_eq!(q.consecutive_roe_ge_15, 3);
        assert!((q.dividend_continuity.unwrap() - 1.0).abs() < 1e-9);

        // 双负防护：sum(net_profit) <= 0 时即使 OE 也为负也不得算出正比值
        let mut neg = series.clone();
        for r in &mut neg.reports {
            r.fields.get_mut("net_profit").unwrap().value = Some(-100.0);
            r.fields.get_mut("operating_cash_flow").unwrap().value = Some(-50.0);
        }
        let q_neg = compute_multi_period_quality(&neg, "2025-05-01", true);
        assert!(q_neg.cum_oe_ratio.is_none());
        assert_eq!(
            q_neg.metric_reasons.get("cum_oe_ratio").map(String::as_str),
            Some("CUM_NET_PROFIT_NON_POSITIVE")
        );
    }

    #[test]
    fn financial_sector_exempts_oe_and_fcf_distortions() {
        let mut r1 = make_annual_report("2022-12-31", "2023-03-30", 100.0, 800.0, -500.0, 50.0);
        let mut r2 = make_annual_report("2023-12-31", "2024-03-30", 110.0, 850.0, -600.0, 50.0);
        let mut r3 = make_annual_report("2024-12-31", "2025-03-30", 120.0, 900.0, -700.0, 50.0);
        for r in [&mut r1, &mut r2, &mut r3] {
            r.industry = Some("银行业".into());
            r.fields.get_mut("total_assets").unwrap().value = Some(10_000.0);
            r.fields.get_mut("total_liabilities").unwrap().value = Some(9_100.0);
        }
        let series = FinancialSeries {
            code: "600036".into(),
            name: "示例银行".into(),
            industry: Some("商业银行".into()),
            is_financial_sector: None,
            reports: vec![r1, r2, r3],
        };
        let q = compute_multi_period_quality(&series, "2025-05-01", true);
        assert!(q.is_financial_sector);
        assert!(q.oe_proxy_latest.is_none());
        assert!(q.cum_oe_ratio.is_none());
        assert!(!q.high_leverage_roe_warning);
        assert_eq!(
            q.metric_reasons.get("oe_proxy").map(String::as_str),
            Some("FINANCIAL_SECTOR_EXEMPT")
        );
        let snap = build_stock_series_snapshot(&series, "2025-05-01", true, None).unwrap();
        assert_eq!(snap.structure_version, SNAPSHOT_VERSION);
        let oe_item = snap.items.iter().find(|i| i.id == "fin:oe_proxy").unwrap();
        assert_eq!(oe_item.status, "not_applicable");
        assert_eq!(oe_item.reason, "FINANCIAL_SECTOR_EXEMPT");
    }

    #[test]
    fn multi_period_quality_uses_annual_reports_only() {
        let reports = vec![
            make_annual_report("2022-12-31", "2023-04-01", 100.0, 500.0, 120.0, 20.0),
            make_annual_report("2023-12-31", "2024-04-01", 110.0, 550.0, 140.0, -30.0),
            make_annual_report("2024-12-31", "2025-04-01", 120.0, 600.0, 150.0, 40.0),
            make_annual_report("2025-12-31", "2026-04-01", 130.0, 650.0, 160.0, 50.0),
            make_annual_report("2025-09-30", "2025-10-30", 1000.0, 1000.0, 2000.0, 0.0),
        ];
        let series = FinancialSeries {
            code: "600519".into(),
            name: "示例公司".into(),
            industry: Some("食品饮料".into()),
            is_financial_sector: None,
            reports,
        };
        let q = compute_multi_period_quality(&series, "2026-05-01", true);
        assert_eq!(q.periods_used, 4, "季报不得计入 3-5 年年报窗口");
        assert!((q.oe_proxy_latest.unwrap() - 110.0).abs() < 1e-9);
        assert!((q.cum_oe.unwrap() - 430.0).abs() < 1e-9);
        assert!((q.cum_net_profit.unwrap() - 460.0).abs() < 1e-9);
        assert!((q.cum_oe_ratio.unwrap() - (430.0 / 460.0)).abs() < 1e-9);
        assert!((q.roe_median.unwrap() - 20.0).abs() < 1e-9);
        assert!((q.roe_min.unwrap() - 20.0).abs() < 1e-9);
        assert_eq!(q.consecutive_roe_ge_15, 4);
        assert!((q.dividend_continuity.unwrap() - 1.0).abs() < 1e-9);
        assert_eq!(q.net_share_change, Some(0.0));
    }

    #[test]
    fn multi_period_quality_without_annual_returns_missing_reason() {
        let interim = make_annual_report("2025-09-30", "2025-10-30", 1000.0, 1000.0, 2000.0, 0.0);
        let series = FinancialSeries {
            code: "600519".into(),
            name: "示例公司".into(),
            industry: Some("食品饮料".into()),
            is_financial_sector: None,
            reports: vec![interim],
        };
        let q = compute_multi_period_quality(&series, "2025-11-01", true);
        assert_eq!(q.periods_used, 0);
        assert!(q.cum_oe_ratio.is_none());
        assert!(q.roe_median.is_none());
        assert!(q.dividend_continuity.is_none());
        assert_eq!(
            q.metric_reasons.get("multi_period").map(String::as_str),
            Some("NO_ANNUAL_REPORTS_AS_OF")
        );

        let empty = FinancialSeries {
            reports: vec![],
            ..series
        };
        let q_empty = compute_multi_period_quality(&empty, "2025-11-01", true);
        assert_eq!(
            q_empty.metric_reasons.get("multi_period").map(String::as_str),
            Some("NO_REPORTS_AS_OF")
        );
    }

    #[test]
    fn disclosed_at_gate_prevents_lookahead_and_strict_mode_bans_missing() {
        let r1 = make_annual_report("2022-12-31", "2023-04-01", 100.0, 500.0, 120.0, 20.0);
        let r2 = make_annual_report("2023-12-31", "", 110.0, 550.0, 140.0, 20.0);
        let r3 = make_annual_report("2024-12-31", "2025-04-20", 120.0, 600.0, 150.0, 20.0);
        let series = FinancialSeries {
            code: "600519".into(),
            name: "示例公司".into(),
            industry: Some("食品饮料".into()),
            is_financial_sector: None,
            reports: vec![r1, r2, r3],
        };
        // eval_date=2025-04-01 必须排除 2025-04-20 才披露的 r3；strict_backtest=true 同时排除无披露日的 r2
        let (strict_list, strict_warns) = series.filter_as_of("2025-04-01", true);
        assert_eq!(strict_list.len(), 1);
        assert_eq!(strict_list[0].period, "2022-12-31");
        assert!(strict_warns.iter().any(|w| w.contains("MISSING_DISCLOSED_AT_EXCLUDED")));
        assert!(strict_warns.iter().any(|w| w.contains("LOOKAHEAD_DISCLOSED_AT_EXCLUDED")));

        // 实盘展示 strict_backtest=false 仍剔除未来披露的 r3，保留 r2 但附带明确警告
        let (live_list, live_warns) = series.filter_as_of("2025-04-01", false);
        assert_eq!(live_list.len(), 2);
        assert!(live_warns.iter().any(|w| w.contains("MISSING_DISCLOSED_AT_LIVE_WARNING")));
        assert!(live_warns.iter().any(|w| w.contains("LOOKAHEAD_DISCLOSED_AT_EXCLUDED")));
    }

    #[test]
    fn high_leverage_roe_warning_activates_via_proxy_when_total_assets_missing() {
        let mut r = make_annual_report("2025-12-31", "2026-04-01", 100.0, 100.0, 100.0, 25.0);
        r.fields.remove("total_assets");
        r.fields.insert(
            "total_liabilities".into(),
            FinancialValue { value: Some(900.0), raw: "900".into(), page: None },
        );
        let series = FinancialSeries {
            code: "600001".into(),
            name: "高杠杆示例".into(),
            industry: Some("制造业".into()),
            is_financial_sector: Some(false),
            reports: vec![r],
        };
        let q = compute_multi_period_quality(&series, "2026-12-16", false);
        assert!(q.high_leverage_roe_warning, "缺少 total_assets 时应使用代理负债率触发高杠杆 ROE 预警");
        assert!(q.warnings.iter().any(|w| w.contains("代理资产负债率")), "warnings={:?}", q.warnings);
    }

    #[test]
    fn bare_wu_does_not_bypass_banned_terms_and_versions_are_validated() {
        assert!(contains_unnegated_banned("有无买入机会", "买入"));
        assert!(contains_unnegated_banned("毫无买入顾虑", "买入"));
        assert!(contains_unnegated_banned("若无目标价则观望", "目标价"));
        assert!(!contains_unnegated_banned("无买入信号", "买入"));
        assert!(!contains_unnegated_banned("并无目标价建议", "目标价"));

        let mut snap = build_snapshot("market", None, vec![], None).unwrap();
        let mut r = deterministic_report(&snap);
        snap.id.clear();
        snap.structure_version = "wrong".into();
        r.report_version = "wrong".into();
        validate_report(&mut r, &snap);
        let joined = r.validation_errors.join("|");
        assert!(joined.contains("快照标识为空"), "{joined}");
        assert!(joined.contains("研报版本不匹配"), "{joined}");
        assert!(joined.contains("快照结构版本不匹配"), "{joined}");
    }

    #[test]
    fn normalize_financial_keeps_ratios_and_per_share_unscaled_and_updates_unit() {
        let text = r#"{
            "code":"600519",
            "market":"SH",
            "company":"示例",
            "period":"2025-12-31",
            "disclosed_at":"2026-04-01",
            "currency":"CNY",
            "unit":"万元",
            "scope":"consolidated",
            "fields":{
                "revenue":{"value":1000},
                "net_profit":{"value":200},
                "roe":{"value":25.5},
                "eps":{"value":12.34},
                "dividend_per_share":{"value":5.5},
                "gross_margin":{"value":91.2},
                "debt_ratio":{"value":18.4},
                "total_shares":{"value":1256197800}
            }
        }"#;
        let f = parse_financial_json(text).unwrap();
        assert_eq!(f.unit, "元", "归一后 unit 字段须更新为元");
        assert_eq!(f.fields["revenue"].value, Some(10_000_000.0));
        assert_eq!(f.fields["net_profit"].value, Some(2_000_000.0));
        assert_eq!(f.fields["roe"].value, Some(25.5), "ROE 比率不得乘以万元系数");
        assert_eq!(f.fields["eps"].value, Some(12.34), "EPS 每股指标不得乘以万元系数");
        assert_eq!(f.fields["dividend_per_share"].value, Some(5.5), "每股股息不得乘以万元系数");
        assert_eq!(f.fields["gross_margin"].value, Some(91.2), "毛利率不得乘以万元系数");
        assert_eq!(f.fields["debt_ratio"].value, Some(18.4), "负债率不得乘以万元系数");
        assert_eq!(f.fields["total_shares"].value, Some(1_256_197_800.0), "总股本不得乘以万元系数");
    }
}
