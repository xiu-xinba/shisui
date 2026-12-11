//! 研报证据快照、结构化研报与个股财报首版。
//! 计算与验证在 Rust；前端只展示和提交用户选择。

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const SNAPSHOT_VERSION: &str = "shisui-research-snapshot/1";
pub const REPORT_VERSION: &str = "shisui-research-report/1";
pub const FINANCIAL_VERSION: &str = "shisui-financial/1";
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
    pub fields: std::collections::BTreeMap<String, FinancialValue>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct FinancialMetrics {
    pub revenue_yoy: Option<f64>,
    pub profit_yoy: Option<f64>,
    pub debt_ratio: Option<f64>,
    pub cash_profit_ratio: Option<f64>,
    pub free_cash_flow_proxy: Option<f64>,
    pub reasons: Vec<String>,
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
        for (key, label) in [("revenue_yoy", "营收同比"), ("profit_yoy", "归母净利同比"), ("debt_ratio", "负债率"), ("cash_profit_ratio", "现金利润匹配")] {
            let v = match key {
                "revenue_yoy" => metrics.revenue_yoy, "profit_yoy" => metrics.profit_yoy,
                "debt_ratio" => metrics.debt_ratio, _ => metrics.cash_profit_ratio,
            };
            let (value, unit) = if key == "cash_profit_ratio" {
                (v.map(|x| format!("{x:.2}")), "times")
            } else {
                (v.map(|x| format!("{x:+.2}%")), "percent")
            };
            items.push(item(&format!("fin:{key}"), "financial", format!("{} {}", f.company, label),
                value, unit, Some(f.period.clone()), "本地计算", if v.is_some() { "available" } else { "missing" },
                metrics.reasons.first().map(|s| s.as_str()).unwrap_or("")));
        }
        gaps.extend(metrics.reasons.clone());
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
    Ok(EvidenceSnapshot {
        id: id[..16].to_string(), structure_version: SNAPSHOT_VERSION.into(), rule_version: RULE_VERSION.into(),
        eval_date, scope: scope.into(), created_at: now(), coverage, items, gaps,
    })
}

pub fn compute_financials(f: &FinancialReport) -> FinancialMetrics {
    let mut out = FinancialMetrics::default();
    let get = |k: &str| f.fields.get(k).and_then(|v| v.value);
    // 各指标独立计算：缺营收不应阻断已有资产的负债率。
    if let (Some(rev), Some(prev)) = (get("revenue"), get("prev_revenue")) {
        if prev > 0.0 { out.revenue_yoy = Some((rev / prev - 1.0) * 100.0); }
        else { out.reasons.push("上期营收为零或负，同比不适用".into()); }
    } else { out.reasons.push("缺少营收或上期营收，营收同比不计算".into()); }
    if let (Some(profit), Some(prev)) = (get("net_profit"), get("prev_net_profit")) {
        if prev > 0.0 { out.profit_yoy = Some((profit / prev - 1.0) * 100.0); }
        else { out.reasons.push("上期归母净利为零或负，同比不适用".into()); }
    } else { out.reasons.push("缺少归母净利或上期归母净利，净利同比不计算".into()); }
    if let (Some(a), Some(l)) = (get("total_assets"), get("total_liabilities")) {
        if a > 0.0 { out.debt_ratio = Some(l / a * 100.0); } else { out.reasons.push("总资产为零，负债率不适用".into()); }
    }
    if let (Some(cf), Some(p)) = (get("operating_cash_flow"), get("net_profit")) {
        if p != 0.0 { out.cash_profit_ratio = Some(cf / p); } else { out.reasons.push("归母净利为零，现金利润匹配不适用".into()); }
    }
    if let Some(cf) = get("operating_cash_flow") {
        if let Some(capex) = get("capex") { out.free_cash_flow_proxy = Some(cf - capex); }
    }
    out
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

/// 研报唯一校验入口。
///
/// 先对当前（原始）字段收集全部错误，再剔除未知引用；已记录的错误只增不减，
/// 因此同一报告重复校验结果不变，清洗后的引用也不会让首次错误消失。
/// 需要从零开始校验时，应新建报告对象。
pub fn validate_report(r: &mut ResearchReport, s: &EvidenceSnapshot) {
    let allowed: std::collections::BTreeSet<&str> = s.items.iter().map(|i| i.id.as_str()).collect();
    let mut errs = Vec::new();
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
    // 所有会进入 Markdown 的文本都做禁用表述检查；不只看 overview/findings。
    let banned = ["买入", "卖出", "加仓", "减仓", "目标价", "收益预测", "保证收益"];
    let mut markdown_text = String::new();
    for text in [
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
    ] {
        markdown_text.push_str(text);
        markdown_text.push(' ');
    }
    if let Some(reason) = &r.degradation_reason {
        markdown_text.push_str(reason);
        markdown_text.push(' ');
    }
    for f in &r.findings {
        markdown_text.push_str(&f.text);
        markdown_text.push(' ');
        for id in &f.evidence_ids {
            markdown_text.push_str(id);
            markdown_text.push(' ');
        }
    }
    for text in r
        .contradictions
        .iter()
        .chain(r.gaps.iter())
        .chain(r.checklist.iter())
    {
        markdown_text.push_str(text);
        markdown_text.push(' ');
    }
    for b in banned {
        if markdown_text.contains(b) {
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

pub fn parse_financial_csv(text: &str) -> Result<FinancialReport, String> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header = lines.next().ok_or("CSV 为空")?;
    let heads: Vec<&str> = header.split(',').map(|s| s.trim()).collect();
    let row = lines.next().ok_or("CSV 缺少数据行")?;
    let vals: Vec<&str> = row.split(',').map(|s| s.trim()).collect();
    let mut f = FinancialReport { version: FINANCIAL_VERSION.into(), ..Default::default() };
    let mut fields = std::collections::BTreeMap::new();
    for (i, h) in heads.iter().enumerate() {
        let v = vals.get(i).copied().unwrap_or("");
        match *h {
            "code" => f.code = v.into(), "market" => f.market = v.into(), "company" => f.company = v.into(),
            "period" => f.period = v.into(), "disclosed_at" => f.disclosed_at = v.into(),
            "currency" => f.currency = v.into(), "unit" => f.unit = v.into(), "scope" => f.scope = v.into(),
            "announcement_url" => f.announcement_url = v.into(),
            other => {
                let num = if v.is_empty() { None } else { Some(v.parse::<f64>().map_err(|_| format!("字段 {other} 不是数字：{v}"))?) };
                fields.insert(other.to_string(), FinancialValue { value: num, raw: v.into(), page: None });
            }
        }
    }
    f.fields = fields;
    normalize_financial(&mut f)?;
    Ok(f)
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
        for v in f.fields.values_mut() {
            if let Some(x) = v.value { v.value = Some(x * mult); }
            v.raw = if v.raw.is_empty() { v.value.map(|x| x.to_string()).unwrap_or_default() } else { v.raw.clone() };
        }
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
        r.scope = "其他".into();
        validate_report(&mut r, &s);
        assert!(r.validation_errors.iter().any(|e| e.contains("研报范围无效")));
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
}
