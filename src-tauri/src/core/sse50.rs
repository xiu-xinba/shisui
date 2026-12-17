//! 上证50 最小研究卡：静态名单与五类模板。
//!
//! 名单来源：CSIndex 官方 000016cons.xls（日期列 20261216，快照日期 2026-12-16）。
//! 静态随仓库嵌入，无网络；更新只走人工提交并复核官方文件。
use crate::core::db::ShisuiDb;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const SSE50_INDEX_CODE: &str = "000016";
pub const SSE50_SNAPSHOT_AS_OF: &str = "2026-12-16";
pub const CARD_RULE_VERSION: &str = "sse50-card/v1";
pub const SSE50_CONSTITUENTS_CSV: &str = include_str!("../../../docs/reference/sse50-constituents-2026-12-16.csv");
pub const UNCLASSIFIED_TEMPLATE: &str = "待归类";

const TEMPLATE_SPECS: [(&str, &str, &str, bool); 5] = [
    ("bank", "银行", "资产质量、资本与杠杆、盈利稳定性；金融模板豁免经营现金流/净利润与资本开支类阈值。", true),
    ("insurance", "保险", "偿付能力、利差与投资波动、盈利稳定性；金融模板豁免经营现金流/净利润与资本开支类阈值。", true),
    ("broker", "券商", "市场周期对经纪/自营/投行收入的盈利波动；金融模板豁免经营现金流/净利润与资本开支类阈值。", true),
    ("cyclical", "周期", "商品价格与产能周期导致的盈利波动、经营现金流与杠杆；不适用消费/金融专属指标。", false),
    ("consumer", "消费", "终端需求、库存与现金流、盈利与杠杆；缺少需求/库存输入时列为缺口，不猜测。", false),
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Sse50Constituent {
    pub code: String,
    pub name: String,
    pub as_of: String,
    pub industry_template: String,
    pub source_note: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Sse50TemplateDefinition {
    pub code: String,
    pub label: String,
    pub rule_version: String,
    pub filter: String,
    pub financial_exemption: bool,
}

pub fn template_definitions() -> Vec<Sse50TemplateDefinition> {
    TEMPLATE_SPECS.iter().map(|(code, label, filter, fin)| Sse50TemplateDefinition {
        code: (*code).to_string(), label: (*label).to_string(), rule_version: CARD_RULE_VERSION.to_string(),
        filter: (*filter).to_string(), financial_exemption: *fin,
    }).collect()
}

pub fn is_known_template_assignment(label: &str) -> bool {
    label == UNCLASSIFIED_TEMPLATE || TEMPLATE_SPECS.iter().any(|(_, l, _, _)| *l == label)
}

pub fn is_financial_template(label: &str) -> bool {
    TEMPLATE_SPECS.iter().any(|(_, l, _, fin)| *l == label && *fin)
}

fn parse_csv_line(line: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars().peekable();
    let mut in_quotes = false;
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') { cur.push('"'); chars.next(); }
                else { in_quotes = false; }
            } else { cur.push(ch); }
        } else if ch == '"' {
            if !cur.trim().is_empty() { return Err("SSE50_CONSTITUENT_CSV_QUOTE_INVALID".into()); }
            in_quotes = true;
        } else if ch == ',' {
            out.push(cur.trim().to_string()); cur.clear();
        } else { cur.push(ch); }
    }
    if in_quotes { return Err("SSE50_CONSTITUENT_CSV_UNCLOSED_QUOTE".into()); }
    out.push(cur.trim().to_string());
    Ok(out)
}

/// 解析并整份校验静态名单。任何缺失/重复/非法字段都拒绝整份，不做容错跳过。
pub fn parse_constituents_csv(text: &str) -> Result<Vec<Sse50Constituent>, String> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let header = lines.next().ok_or("SSE50_CONSTITUENT_HEADER_INVALID:empty")?;
    let heads = parse_csv_line(header)?;
    let expected = ["code", "name", "as_of", "industry_template", "source_note"];
    if heads.len() != expected.len() || heads.iter().zip(expected.iter()).any(|(a, b)| a != b) {
        return Err("SSE50_CONSTITUENT_HEADER_INVALID".into());
    }
    let raw: Vec<&str> = lines.collect();
    if raw.len() != 50 { return Err(format!("SSE50_CONSTITUENT_COUNT_NOT_50:{}", raw.len())); }
    let mut codes = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut rows = Vec::with_capacity(50);
    for (i, line) in raw.iter().enumerate() {
        let line_no = i + 2;
        let cols = parse_csv_line(line)?;
        if cols.len() != 5 { return Err(format!("SSE50_CONSTITUENT_COLUMN_COUNT:{line_no}:{}", cols.len())); }
        let (code, name, as_of, tpl, note) = (&cols[0], &cols[1], &cols[2], &cols[3], &cols[4]);
        if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) { return Err(format!("SSE50_CONSTITUENT_INVALID_CODE:{line_no}:{code}")); }
        if name.is_empty() { return Err(format!("SSE50_CONSTITUENT_EMPTY_NAME:{line_no}")); }
        if chrono::NaiveDate::parse_from_str(as_of, "%Y-%m-%d").is_err() { return Err(format!("SSE50_CONSTITUENT_INVALID_AS_OF:{line_no}:{as_of}")); }
        if !is_known_template_assignment(tpl) { return Err(format!("SSE50_CONSTITUENT_UNKNOWN_TEMPLATE:{tpl}")); }
        if note.is_empty() { return Err(format!("SSE50_CONSTITUENT_EMPTY_SOURCE_NOTE:{line_no}")); }
        if !codes.insert(code.clone()) { return Err(format!("SSE50_CONSTITUENT_DUPLICATE_CODE:{code}")); }
        if !names.insert(name.clone()) { return Err(format!("SSE50_CONSTITUENT_DUPLICATE_NAME:{name}")); }
        rows.push(Sse50Constituent { code: code.clone(), name: name.clone(), as_of: as_of.clone(), industry_template: tpl.clone(), source_note: note.clone() });
    }
    Ok(rows)
}

/// 编译期嵌入的静态官方快照；运行时只读，不下载、不自动更新。
pub fn load_static_constituents() -> Result<Vec<Sse50Constituent>, String> {
    parse_constituents_csv(SSE50_CONSTITUENTS_CSV)
}


pub const SSE50_FINANCIAL_CSV_COLUMNS: [&str; 15] = [
    "stock_code", "period_end", "disclosed_at", "report_type", "currency", "unit",
    "revenue", "net_profit", "operating_cash_flow", "capex", "equity", "total_liabilities",
    "total_shares", "dividend_per_share", "roe",
];
pub const SSE50_IMPORT_SOURCE: &str = "sse50_csv_import";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Sse50ImportError {
    pub row: usize,
    pub stock_code: Option<String>,
    pub field: String,
    pub reason: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Sse50PreviewRow {
    pub row: usize,
    pub stock_code: String,
    pub name: String,
    pub period_end: String,
    pub disclosed_at: String,
    pub report_type: String,
    pub currency: String,
    pub unit: String,
    pub revenue: Option<f64>,
    pub net_profit: Option<f64>,
    pub operating_cash_flow: Option<f64>,
    pub capex: Option<f64>,
    pub equity: Option<f64>,
    pub total_liabilities: Option<f64>,
    pub total_shares: Option<f64>,
    pub dividend_per_share: Option<f64>,
    pub roe: Option<f64>,
    /// insert = 新报告期；new_version = 同报告期新增披露版本；update_same_version = 更新同一披露日版本。
    pub action: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Sse50ImportPreview {
    pub total_rows: usize,
    pub valid_rows: usize,
    pub error_rows: usize,
    pub errors: Vec<Sse50ImportError>,
    pub rows: Vec<Sse50PreviewRow>,
    pub can_import: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Sse50ImportCommit {
    pub imported_rows: usize,
    pub message: String,
}

struct ParsedFinancialRow {
    preview: Sse50PreviewRow,
    report: crate::core::research::FinancialReport,
}

#[allow(clippy::too_many_arguments)]
fn push_import_error(
    errors: &mut Vec<Sse50ImportError>, bad_rows: &mut BTreeSet<usize>, row: usize,
    stock_code: &str, field: &str, reason: &str, message: impl Into<String>,
) {
    bad_rows.insert(row);
    errors.push(Sse50ImportError {
        row, stock_code: (!stock_code.trim().is_empty()).then(|| stock_code.trim().to_string()),
        field: field.to_string(), reason: reason.to_string(), message: message.into(),
    });
}

fn optional_finite_number(
    cols: &[String], idx: usize, row: usize, stock_code: &str, errors: &mut Vec<Sse50ImportError>,
    bad_rows: &mut BTreeSet<usize>,
) -> Option<f64> {
    let raw = cols[idx].trim();
    if raw.is_empty() { return None; }
    match raw.parse::<f64>() {
        Ok(v) if v.is_finite() => Some(v),
        _ => {
            push_import_error(errors, bad_rows, row, stock_code, SSE50_FINANCIAL_CSV_COLUMNS[idx], "SSE50_IMPORT_INVALID_NUMBER", format!("{} 不是有限数字：{raw}", SSE50_FINANCIAL_CSV_COLUMNS[idx]));
            None
        }
    }
}

fn valid_report_type_for_period(period_end: &str, report_type: &str) -> Result<(), &'static str> {
    if !matches!(report_type, "annual" | "semi" | "q1" | "q3" | "interim") {
        return Err("SSE50_IMPORT_INVALID_REPORT_TYPE");
    }
    if crate::core::db::infer_report_type(period_end) != report_type {
        return Err("SSE50_IMPORT_REPORT_TYPE_PERIOD_MISMATCH");
    }
    Ok(())
}

fn convert_to_financial_report(row: &Sse50PreviewRow, template: &str) -> Result<crate::core::research::FinancialReport, String> {
    use crate::core::research::{FinancialReport, FinancialValue, FINANCIAL_VERSION};
    use std::collections::BTreeMap;
    let mut fields: BTreeMap<String, FinancialValue> = BTreeMap::new();
    for (key, value) in [
        ("revenue", row.revenue), ("net_profit", row.net_profit),
        ("operating_cash_flow", row.operating_cash_flow), ("capex", row.capex),
        ("equity", row.equity), ("total_liabilities", row.total_liabilities),
    ] {
        if let Some(v) = value {
            fields.insert(key.to_string(), FinancialValue { value: Some(v), raw: String::new(), page: None });
        }
    }
    let mut report = FinancialReport {
        version: FINANCIAL_VERSION.to_string(),
        code: row.stock_code.clone(), market: String::new(), company: row.name.clone(),
        period: row.period_end.clone(), disclosed_at: row.disclosed_at.clone(),
        report_version: row.report_type.clone(), currency: row.currency.clone(), unit: row.unit.clone(),
        scope: "consolidated".to_string(), announcement_url: SSE50_IMPORT_SOURCE.to_string(),
        normalized: false, industry: Some(template.to_string()),
        is_financial_sector: Some(is_financial_template(template)),
        roe: row.roe, dividend_cash: None, total_shares: row.total_shares,
        fields, notes: Vec::new(),
    };
    // 复用现有 research 校验/金额单位归一：只缩放金额字段；股数/每股股利/ROE 是数量或比率，不随“万元/亿元”缩放。
    crate::core::research::normalize_financial(&mut report)?;
    for (key, value) in [("total_shares", row.total_shares), ("dividend_per_share", row.dividend_per_share), ("roe", row.roe)] {
        if let Some(v) = value {
            report.fields.insert(key.to_string(), FinancialValue { value: Some(v), raw: String::new(), page: None });
        }
    }
    Ok(report)
}

fn parse_sse50_import(db: &ShisuiDb, text: &str) -> Result<(usize, Vec<ParsedFinancialRow>, Vec<Sse50ImportError>, BTreeSet<usize>), String> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let header = lines.next().ok_or("SSE50_IMPORT_HEADER_INVALID:empty")?;
    let heads = parse_csv_line(header).map_err(|_| "SSE50_IMPORT_HEADER_INVALID:quote")?;
    if heads.len() != SSE50_FINANCIAL_CSV_COLUMNS.len() || heads.iter().zip(SSE50_FINANCIAL_CSV_COLUMNS.iter()).any(|(a, b)| a != b) {
        return Err(format!("SSE50_IMPORT_HEADER_INVALID:expected={}", SSE50_FINANCIAL_CSV_COLUMNS.join(",")));
    }
    let raw: Vec<&str> = lines.collect();
    if raw.is_empty() { return Err("SSE50_IMPORT_NO_ROWS".to_string()); }
    let universe = load_static_constituents()?;
    let names: std::collections::BTreeMap<&str, (&str, &str)> = universe.iter().map(|c| (c.code.as_str(), (c.name.as_str(), c.industry_template.as_str()))).collect();
    let mut rows = Vec::new();
    let mut errors = Vec::new();
    let mut bad_rows = BTreeSet::new();
    let mut seen_keys = BTreeSet::new();
    for (i, line) in raw.iter().enumerate() {
        let row_no = i + 2;
        let cols = match parse_csv_line(line) {
            Ok(c) => c,
            Err(_) => { push_import_error(&mut errors, &mut bad_rows, row_no, "", "row", "SSE50_IMPORT_CSV_PARSE_ERROR", "CSV 引号不合法"); continue; }
        };
        if cols.len() != SSE50_FINANCIAL_CSV_COLUMNS.len() {
            push_import_error(&mut errors, &mut bad_rows, row_no, cols.first().map(String::as_str).unwrap_or(""), "row", "SSE50_IMPORT_COLUMN_COUNT", format!("列数 {}，需要 15", cols.len()));
            continue;
        }
        let code = cols[0].trim().to_string();
        let before = errors.len();
        let Some(&(name, template)) = names.get(code.as_str()) else {
            let reason = if code.len() == 6 && code.chars().all(|c| c.is_ascii_digit()) { "SSE50_IMPORT_STOCK_NOT_IN_UNIVERSE" } else { "SSE50_IMPORT_INVALID_STOCK_CODE" };
            push_import_error(&mut errors, &mut bad_rows, row_no, &code, "stock_code", reason, format!("证券代码不在 000016 静态名单或格式非法：{code}"));
            continue;
        };
        let period_end = cols[1].trim().to_string();
        let disclosed_at = cols[2].trim().to_string();
        let report_type = cols[3].trim().to_ascii_lowercase();
        let currency = cols[4].trim().to_ascii_uppercase();
        let unit = cols[5].trim().to_string();
        let period_date = chrono::NaiveDate::parse_from_str(&period_end, "%Y-%m-%d").ok();
        if period_date.is_none() { push_import_error(&mut errors, &mut bad_rows, row_no, &code, "period_end", "SSE50_IMPORT_INVALID_DATE", format!("报告期末非法：{period_end}")); }
        let disclosed_date = chrono::NaiveDate::parse_from_str(&disclosed_at, "%Y-%m-%d").ok();
        if disclosed_date.is_none() { push_import_error(&mut errors, &mut bad_rows, row_no, &code, "disclosed_at", "SSE50_IMPORT_INVALID_DATE", format!("披露日非法：{disclosed_at}")); }
        if let (Some(p), Some(d)) = (period_date, disclosed_date) {
            if d < p { push_import_error(&mut errors, &mut bad_rows, row_no, &code, "disclosed_at", "SSE50_IMPORT_DISCLOSED_BEFORE_PERIOD_END", format!("披露日 {disclosed_at} 早于报告期末 {period_end}")); }
        }
        if period_date.is_some() {
            if let Err(reason) = valid_report_type_for_period(&period_end, &report_type) {
                push_import_error(&mut errors, &mut bad_rows, row_no, &code, "report_type", reason, format!("report_type={report_type} 与 period_end={period_end} 不匹配或不受支持"));
            }
        }
        if currency != "CNY" { push_import_error(&mut errors, &mut bad_rows, row_no, &code, "currency", "SSE50_IMPORT_CURRENCY_UNSUPPORTED", format!("币种仅支持 CNY：{currency}")); }
        if !matches!(unit.as_str(), "元" | "万元" | "亿元") { push_import_error(&mut errors, &mut bad_rows, row_no, &code, "unit", "SSE50_IMPORT_UNIT_INVALID", format!("单位必须是 元/万元/亿元：{unit}")); }
        let key = (code.clone(), period_end.clone(), disclosed_at.clone());
        if !seen_keys.insert(key) {
            push_import_error(&mut errors, &mut bad_rows, row_no, &code, "disclosed_at", "SSE50_IMPORT_DUPLICATE_VERSION_ROW", format!("同批次重复的证券/报告期/披露日：{code} {period_end} {disclosed_at}"));
        }
        let revenue = optional_finite_number(&cols, 6, row_no, &code, &mut errors, &mut bad_rows);
        let net_profit = optional_finite_number(&cols, 7, row_no, &code, &mut errors, &mut bad_rows);
        let operating_cash_flow = optional_finite_number(&cols, 8, row_no, &code, &mut errors, &mut bad_rows);
        let capex = optional_finite_number(&cols, 9, row_no, &code, &mut errors, &mut bad_rows);
        let equity = optional_finite_number(&cols, 10, row_no, &code, &mut errors, &mut bad_rows);
        let total_liabilities = optional_finite_number(&cols, 11, row_no, &code, &mut errors, &mut bad_rows);
        let total_shares = optional_finite_number(&cols, 12, row_no, &code, &mut errors, &mut bad_rows);
        let dividend_per_share = optional_finite_number(&cols, 13, row_no, &code, &mut errors, &mut bad_rows);
        let roe = optional_finite_number(&cols, 14, row_no, &code, &mut errors, &mut bad_rows);
        if total_shares.is_some_and(|v| v <= 0.0) {
            push_import_error(&mut errors, &mut bad_rows, row_no, &code, "total_shares", "SSE50_IMPORT_TOTAL_SHARES_NON_POSITIVE", "总股本必须大于 0（留空表示缺失）");
        }
        if errors.len() != before || bad_rows.contains(&row_no) { continue; }
        let existing = db.stock_financial_version_disclosures(&code, &period_end)?;
        let action = if existing.iter().any(|d| d == &disclosed_at) { "update_same_version" } else if !existing.is_empty() { "new_version" } else { "insert" };
        let preview = Sse50PreviewRow {
            row: row_no, stock_code: code.clone(), name: name.to_string(), period_end, disclosed_at, report_type,
            currency, unit, revenue, net_profit, operating_cash_flow, capex, equity, total_liabilities,
            total_shares, dividend_per_share, roe, action: action.to_string(),
        };
        let report = match convert_to_financial_report(&preview, template) {
            Ok(r) => r,
            Err(e) => { push_import_error(&mut errors, &mut bad_rows, row_no, &code, "row", "SSE50_IMPORT_NORMALIZE_FAILED", e); continue; }
        };
        rows.push(ParsedFinancialRow { preview, report });
    }
    Ok((raw.len(), rows, errors, bad_rows))
}

/// Dry-run：只读校验 + 逐行错误 + 与现有 schema v3 版本对比；绝不写库。
pub fn preview_sse50_financials_csv(db: &ShisuiDb, text: &str) -> Result<Sse50ImportPreview, String> {
    let (total_rows, parsed, errors, bad_rows) = parse_sse50_import(db, text)?;
    let rows: Vec<Sse50PreviewRow> = parsed.into_iter().map(|r| r.preview).collect();
    let valid_rows = rows.len();
    Ok(Sse50ImportPreview {
        total_rows, valid_rows, error_rows: bad_rows.len(), can_import: total_rows > 0 && errors.is_empty() && valid_rows == total_rows,
        errors, rows,
    })
}

/// SSE50 专用导入：先整批校验，复用 schema v3 版本写入（stock_financials + stock_financials_versions 同事务）。
/// 任何行错误整批拒绝；数据库中途失败由事务整体回滚。现有财报导入函数行为不变。
pub fn import_sse50_financials_csv(db: &mut ShisuiDb, text: &str) -> Result<Sse50ImportCommit, String> {
    let (total_rows, parsed, errors, bad_rows) = parse_sse50_import(db, text)?;
    if !errors.is_empty() || !bad_rows.is_empty() || total_rows == 0 || parsed.len() != total_rows {
        let first = errors.first().map(|e| format!("row {} {} {} {}", e.row, e.field, e.reason, e.message)).unwrap_or_default();
        return Err(format!("SSE50_IMPORT_HAS_ERRORS:rows={} error_rows={} first={}", total_rows, bad_rows.len(), first));
    }
    let reports: Vec<_> = parsed.iter().map(|r| r.report.clone()).collect();
    let imported_rows = db.upsert_stock_financials(&reports, SSE50_IMPORT_SOURCE).map_err(|e| format!("SSE50_IMPORT_TRANSACTION_FAILED:{e}"))?;
    Ok(Sse50ImportCommit { imported_rows, message: format!("已导入 {imported_rows} 行到 schema v3（保留版本/PIT）；请刷新证据卡") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_sse50_list_has_exactly_50_unique_official_snapshot_rows() {
        let u = parse_constituents_csv(SSE50_CONSTITUENTS_CSV).expect("静态官方名单必须通过校验");
        assert_eq!(u.len(), 50);
        assert_eq!(u.iter().map(|x| x.code.as_str()).collect::<std::collections::BTreeSet<_>>().len(), 50);
        assert_eq!(u.iter().map(|x| x.name.as_str()).collect::<std::collections::BTreeSet<_>>().len(), 50);
        assert_eq!(u.first().unwrap().code, "600028");
        assert_eq!(u.first().unwrap().name, "中国石化");
        assert!(u.iter().all(|x| x.as_of == "2026-12-16"));
        assert!(u.iter().all(|x| x.source_note.contains("000016cons.xls")));
        assert!(u.iter().all(|x| is_known_template_assignment(&x.industry_template)));
        let count = |t: &str| u.iter().filter(|x| x.industry_template == t).count();
        assert_eq!(count("银行"), 6);
        assert_eq!(count("保险"), 3);
        assert_eq!(count("券商"), 3);
        assert_eq!(count("周期"), 14);
        assert_eq!(count("消费"), 4);
        assert_eq!(count("待归类"), 20);
        let templates = template_definitions();
        assert_eq!(templates.len(), 5);
        assert_eq!(templates.iter().map(|t| t.label.as_str()).collect::<Vec<_>>(), vec!["银行", "保险", "券商", "周期", "消费"]);
        assert!(templates.iter().all(|t| t.rule_version == CARD_RULE_VERSION));
        assert_eq!(CARD_RULE_VERSION, "sse50-card/v1");
    }

    #[test]
    fn constituent_csv_rejects_duplicate_code_or_name_and_missing_or_extra_rows() {
        let lines: Vec<&str> = SSE50_CONSTITUENTS_CSV.lines().collect();
        let mut dup_code = lines.clone();
        dup_code[2] = "600028,中信证券,2026-12-16,券商,中证指数官网 000016cons.xls 20261216 快照";
        assert!(parse_constituents_csv(&dup_code.join("\n")).unwrap_err().contains("SSE50_CONSTITUENT_DUPLICATE_CODE:600028"));
        let mut dup_name = lines.clone();
        dup_name[2] = "600030,中国石化,2026-12-16,券商,中证指数官网 000016cons.xls 20261216 快照";
        assert!(parse_constituents_csv(&dup_name.join("\n")).unwrap_err().contains("SSE50_CONSTITUENT_DUPLICATE_NAME:中国石化"));
        assert!(parse_constituents_csv(&lines[..lines.len() - 1].join("\n")).unwrap_err().contains("SSE50_CONSTITUENT_COUNT_NOT_50:49"));
        let mut extra = lines.clone(); extra.push("600000,浦发银行,2026-12-16,银行,extra");
        assert!(parse_constituents_csv(&extra.join("\n")).unwrap_err().contains("SSE50_CONSTITUENT_COUNT_NOT_50:51"));
    }

    #[test]
    fn constituent_csv_rejects_invalid_field_values_and_bad_header() {
        let lines: Vec<&str> = SSE50_CONSTITUENTS_CSV.lines().collect();
        let mut bad_code = lines.clone(); bad_code[1] = "60002X,中国石化,2026-12-16,周期,中证指数官网 000016cons.xls 20261216 快照";
        assert!(parse_constituents_csv(&bad_code.join("\n")).unwrap_err().contains("SSE50_CONSTITUENT_INVALID_CODE"));
        let mut bad_tpl = lines.clone(); bad_tpl[1] = "600028,中国石化,2026-12-16,科技,中证指数官网 000016cons.xls 20261216 快照";
        assert!(parse_constituents_csv(&bad_tpl.join("\n")).unwrap_err().contains("SSE50_CONSTITUENT_UNKNOWN_TEMPLATE:科技"));
        let mut bad_date = lines.clone(); bad_date[1] = "600028,中国石化,2026-13-40,周期,中证指数官网 000016cons.xls 20261216 快照";
        assert!(parse_constituents_csv(&bad_date.join("\n")).unwrap_err().contains("SSE50_CONSTITUENT_INVALID_AS_OF"));
        let mut bad_header = lines.clone(); bad_header[0] = "code,name,as_of,industry_template";
        assert!(parse_constituents_csv(&bad_header.join("\n")).unwrap_err().contains("SSE50_CONSTITUENT_HEADER_INVALID"));
    }

    fn sse50_temp(tag: &str) -> std::path::PathBuf {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-tmp").join(format!("sse50-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn sse50_row(code: &str, period: &str, disclosed: &str, rtype: &str, unit: &str, revenue: &str, np: &str, ocf: &str, capex: &str, equity: &str, liab: &str, shares: &str, dps: &str, roe: &str) -> String {
        format!("{code},{period},{disclosed},{rtype},CNY,{unit},{revenue},{np},{ocf},{capex},{equity},{liab},{shares},{dps},{roe}")
    }

    fn sse50_csv(rows: &[String]) -> String {
        format!("{}\n{}\n", SSE50_FINANCIAL_CSV_COLUMNS.join(","), rows.join("\n"))
    }

    fn sse50_bank_row(disclosed: &str, np: &str) -> String {
        sse50_row("600036", "2024-12-31", disclosed, "annual", "万元", "100", np, "25", "5", "50", "200", "10000", "0.5", "10.5")
    }

    #[test]
    fn manual_sse50_csv_preview_validates_rows_and_actions_without_writing() {
        use crate::core::db::ShisuiDb;
        let dir = sse50_temp("preview");
        let db = ShisuiDb::open_at(&dir).unwrap();
        let text = sse50_csv(&[sse50_bank_row("2025-03-20", "20"), sse50_row("600030", "2025-09-30", "2025-10-30", "q3", "元", "", "", "", "", "", "", "", "", "")]);
        assert_eq!(SSE50_FINANCIAL_CSV_COLUMNS, ["stock_code", "period_end", "disclosed_at", "report_type", "currency", "unit", "revenue", "net_profit", "operating_cash_flow", "capex", "equity", "total_liabilities", "total_shares", "dividend_per_share", "roe"]);
        let pv = preview_sse50_financials_csv(&db, &text).unwrap();
        assert_eq!(pv.total_rows, 2);
        assert_eq!(pv.valid_rows, 2);
        assert_eq!(pv.error_rows, 0);
        assert!(pv.can_import && pv.errors.is_empty());
        assert_eq!(pv.rows[0].name, "招商银行");
        assert_eq!(pv.rows[0].action, "insert");
        assert_eq!(pv.rows[0].unit, "万元");
        assert_eq!(pv.rows[0].revenue, Some(100.0));
        assert_eq!(pv.rows[0].net_profit, Some(20.0));
        assert_eq!(pv.rows[1].action, "insert");
        assert_eq!(pv.rows[1].net_profit, None);
        assert!(db.query_stock_financial_versions_at("600036", "2026-12-31").unwrap().series.reports.is_empty(), "dry-run 不得写入");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manual_sse50_csv_import_preserves_versions_and_point_in_time_knowledge() {
        use crate::core::db::ShisuiDb;
        let dir = sse50_temp("versions");
        let mut db = ShisuiDb::open_at(&dir).unwrap();
        let first = sse50_bank_row("2025-03-20", "20");
        let commit1 = import_sse50_financials_csv(&mut db, &sse50_csv(&[first.clone()])).unwrap();
        assert_eq!(commit1.imported_rows, 1);
        let early = db.query_stock_financial_versions_at("600036", "2025-06-01").unwrap();
        assert_eq!(early.series.reports.len(), 1);
        let r = &early.series.reports[0];
        assert_eq!(r.period, "2024-12-31");
        assert_eq!(r.report_version, "annual");
        assert_eq!(r.disclosed_at, "2025-03-20");
        assert_eq!(r.fields["revenue"].value, Some(1_000_000.0));
        assert_eq!(r.fields["net_profit"].value, Some(200_000.0));
        assert_eq!(r.fields["operating_cash_flow"].value, Some(250_000.0));
        assert_eq!(r.fields["capex"].value, Some(50_000.0));
        assert_eq!(r.fields["equity"].value, Some(500_000.0));
        assert_eq!(r.fields["total_liabilities"].value, Some(2_000_000.0));
        assert_eq!(r.total_shares, Some(10000.0), "股数不按金额单位缩放");
        assert_eq!(r.dividend_cash, Some(5000.0), "每股股利不被万元缩放");
        assert_eq!(r.roe, Some(10.5));
        let pv_repeat = preview_sse50_financials_csv(&db, &sse50_csv(&[first])).unwrap();
        assert_eq!(pv_repeat.rows[0].action, "update_same_version");
        let revision = sse50_bank_row("2025-08-15", "22");
        let pv_revision = preview_sse50_financials_csv(&db, &sse50_csv(&[revision.clone()])).unwrap();
        assert_eq!(pv_revision.rows[0].action, "new_version");
        let commit2 = import_sse50_financials_csv(&mut db, &sse50_csv(&[revision])).unwrap();
        assert_eq!(commit2.imported_rows, 1);
        let early = db.query_stock_financial_versions_at("600036", "2025-06-01").unwrap();
        assert_eq!(early.series.reports[0].fields["net_profit"].value, Some(200_000.0), "cutoff 前不能看见 8 月修订");
        let late = db.query_stock_financial_versions_at("600036", "2025-12-31").unwrap();
        assert_eq!(late.series.reports.len(), 1, "每期取 cutoff 前最新版本");
        assert_eq!(late.series.reports[0].disclosed_at, "2025-08-15");
        assert_eq!(late.series.reports[0].fields["net_profit"].value, Some(220_000.0));
        let mut keys = db.stock_financial_version_disclosures("600036", "2024-12-31").unwrap();
        keys.sort();
        assert_eq!(keys, vec!["2025-03-20".to_string(), "2025-08-15".to_string()], "两个披露版本都保留");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manual_sse50_csv_reports_row_errors_and_rejects_entire_batch_without_partial_write() {
        use crate::core::db::ShisuiDb;
        let dir = sse50_temp("errors");
        let mut db = ShisuiDb::open_at(&dir).unwrap();
        let valid = sse50_bank_row("2025-03-20", "20");
        let bad_date = sse50_row("600036", "2024-12-31", "2024-12-30", "annual", "万元", "1", "", "", "", "", "", "", "", "");
        let unknown = sse50_row("510300", "2024-12-31", "2025-03-20", "annual", "元", "1", "", "", "", "", "", "", "", "");
        let bad_type = sse50_row("600036", "2024-06-30", "2025-08-30", "annual", "元", "1", "", "", "", "", "", "", "", "");
        let bad_currency = sse50_row("600036", "2024-12-31", "2025-03-21", "annual", "元", "1", "", "", "", "", "", "", "", "").replace(",CNY,", ",USD,");
        let bad_unit = sse50_row("600036", "2024-12-31", "2025-03-22", "annual", "元", "1", "", "", "", "", "", "", "", "").replace(",CNY,元,", ",CNY,千元,");
        let bad_number = sse50_row("600036", "2024-12-31", "2025-03-23", "annual", "元", "NaN", "", "", "", "", "", "", "", "");
        let bad_shares = sse50_row("600036", "2024-12-31", "2025-03-24", "annual", "元", "1", "", "", "", "", "", "0", "", "");
        let dup1 = sse50_bank_row("2025-03-20", "20");
        let text = sse50_csv(&[valid, bad_date, unknown, bad_type, bad_currency, bad_unit, bad_number, bad_shares, dup1]);
        let pv = preview_sse50_financials_csv(&db, &text).unwrap();
        assert!(!pv.can_import);
        assert_eq!(pv.total_rows, 9);
        assert_eq!(pv.valid_rows, 1, "仅第一条有效，重复版本的第二行和错误行无效");
        assert!(pv.error_rows >= 7);
        let joined = pv.errors.iter().map(|e| format!("{}:{}:{}", e.row, e.field, e.reason)).collect::<Vec<_>>().join("|");
        for code in ["SSE50_IMPORT_DISCLOSED_BEFORE_PERIOD_END", "SSE50_IMPORT_STOCK_NOT_IN_UNIVERSE", "SSE50_IMPORT_REPORT_TYPE_PERIOD_MISMATCH", "SSE50_IMPORT_CURRENCY_UNSUPPORTED", "SSE50_IMPORT_UNIT_INVALID", "SSE50_IMPORT_INVALID_NUMBER", "SSE50_IMPORT_TOTAL_SHARES_NON_POSITIVE", "SSE50_IMPORT_DUPLICATE_VERSION_ROW"] {
            assert!(joined.contains(code), "缺少原因码 {code}: {joined}");
        }
        let err = import_sse50_financials_csv(&mut db, &text).unwrap_err();
        assert!(err.contains("SSE50_IMPORT_HAS_ERRORS"), "{err}");
        assert!(db.query_stock_financial_versions_at("600036", "2026-12-31").unwrap().series.reports.is_empty(), "含错误的批次整批拒绝，有效行也不能落盘");
        let bad_header = "stock_code,period_end\n600036,2024-12-31\n";
        assert!(preview_sse50_financials_csv(&db, bad_header).unwrap_err().contains("SSE50_IMPORT_HEADER_INVALID"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manual_sse50_csv_rolls_back_transaction_on_mid_batch_database_failure() {
        use crate::core::db::{db_path_at, ShisuiDb};
        let dir = sse50_temp("rollback");
        let mut db = ShisuiDb::open_at(&dir).unwrap();
        {
            let conn = rusqlite::Connection::open(db_path_at(&dir)).unwrap();
            conn.execute_batch("CREATE TRIGGER sse50_inject_failure BEFORE INSERT ON stock_financials_versions WHEN NEW.stock_code = '600030' BEGIN SELECT RAISE(ABORT, 'injected sse50 failure'); END;").unwrap();
        }
        let row1 = sse50_bank_row("2025-03-20", "20");
        let row2 = sse50_row("600030", "2024-12-31", "2025-03-21", "annual", "元", "100", "20", "25", "5", "50", "200", "10000", "0.5", "10.5");
        let err = import_sse50_financials_csv(&mut db, &sse50_csv(&[row1, row2])).unwrap_err();
        assert!(err.contains("SSE50_IMPORT_TRANSACTION_FAILED"), "{err}");
        assert!(db.query_stock_financial_versions_at("600036", "2026-12-31").unwrap().series.reports.is_empty(), "第二行数据库失败后第一行必须回滚");
        assert!(db.stock_financial_version_disclosures("600036", "2024-12-31").unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
