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
pub const MAX_SSE50_CSV_BYTES: usize = 2 * 1024 * 1024;
const MAX_SSE50_CSV_ROWS: usize = 5_000;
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

#[derive(Clone, Debug, Serialize, Deserialize)]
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
    if text.len() > MAX_SSE50_CSV_BYTES { return Err("SSE50_CONSTITUENT_CSV_TOO_LARGE: limit=2MiB".into()); }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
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
        if !crate::core::db::valid_iso_date(as_of) { return Err(format!("SSE50_CONSTITUENT_INVALID_AS_OF:{line_no}:{as_of}")); }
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

struct ParsedImport {
    total_rows: usize,
    rows: Vec<ParsedFinancialRow>,
    errors: Vec<Sse50ImportError>,
    bad_rows: BTreeSet<usize>,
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

fn parse_sse50_import(db: &ShisuiDb, text: &str) -> Result<ParsedImport, String> {
    if text.len() > MAX_SSE50_CSV_BYTES {
        return Err("SSE50_IMPORT_TOO_LARGE: limit=2MiB".to_string());
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let header = lines.next().ok_or("SSE50_IMPORT_HEADER_INVALID:empty")?;
    let heads = parse_csv_line(header).map_err(|_| "SSE50_IMPORT_HEADER_INVALID:quote")?;
    if heads.len() != SSE50_FINANCIAL_CSV_COLUMNS.len() || heads.iter().zip(SSE50_FINANCIAL_CSV_COLUMNS.iter()).any(|(a, b)| a != b) {
        return Err(format!("SSE50_IMPORT_HEADER_INVALID:expected={}", SSE50_FINANCIAL_CSV_COLUMNS.join(",")));
    }
    let raw: Vec<&str> = lines.collect();
    if raw.is_empty() { return Err("SSE50_IMPORT_NO_ROWS".to_string()); }
    if raw.len() > MAX_SSE50_CSV_ROWS {
        return Err(format!("SSE50_IMPORT_TOO_MANY_ROWS:{} limit={MAX_SSE50_CSV_ROWS}", raw.len()));
    }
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
        let period_date = crate::core::db::valid_iso_date(&period_end)
            .then(|| chrono::NaiveDate::parse_from_str(&period_end, "%Y-%m-%d").ok())
            .flatten();
        if period_date.is_none() { push_import_error(&mut errors, &mut bad_rows, row_no, &code, "period_end", "SSE50_IMPORT_INVALID_DATE", format!("报告期末非法（需 YYYY-MM-DD）：{period_end}")); }
        let disclosed_date = crate::core::db::valid_iso_date(&disclosed_at)
            .then(|| chrono::NaiveDate::parse_from_str(&disclosed_at, "%Y-%m-%d").ok())
            .flatten();
        if disclosed_date.is_none() { push_import_error(&mut errors, &mut bad_rows, row_no, &code, "disclosed_at", "SSE50_IMPORT_INVALID_DATE", format!("披露日非法（需 YYYY-MM-DD）：{disclosed_at}")); }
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
        if total_liabilities.is_some_and(|v| v < 0.0) {
            push_import_error(&mut errors, &mut bad_rows, row_no, &code, "total_liabilities", "SSE50_IMPORT_LIABILITIES_NEGATIVE", "总负债不得为负数（留空表示缺失）");
        }
        if dividend_per_share.is_some_and(|v| v < 0.0) {
            push_import_error(&mut errors, &mut bad_rows, row_no, &code, "dividend_per_share", "SSE50_IMPORT_DIVIDEND_NEGATIVE", "每股股利不得为负数（留空表示缺失）");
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
    Ok(ParsedImport { total_rows: raw.len(), rows, errors, bad_rows })
}

/// Dry-run：只读校验 + 逐行错误 + 与现有 schema v3 版本对比；绝不写库。
pub fn preview_sse50_financials_csv(db: &ShisuiDb, text: &str) -> Result<Sse50ImportPreview, String> {
    let parsed = parse_sse50_import(db, text)?;
    let valid_rows = parsed.rows.len();
    let rows: Vec<Sse50PreviewRow> = parsed.rows.into_iter().map(|r| r.preview).collect();
    Ok(Sse50ImportPreview {
        total_rows: parsed.total_rows, valid_rows, error_rows: parsed.bad_rows.len(), can_import: parsed.total_rows > 0 && parsed.errors.is_empty() && valid_rows == parsed.total_rows,
        errors: parsed.errors, rows,
    })
}

/// SSE50 专用导入：先整批校验，复用 schema v3 版本写入（stock_financials + stock_financials_versions 同事务）。
/// 任何行错误整批拒绝；数据库中途失败由事务整体回滚。现有财报导入函数行为不变。
pub fn import_sse50_financials_csv(db: &mut ShisuiDb, text: &str) -> Result<Sse50ImportCommit, String> {
    let parsed = parse_sse50_import(db, text)?;
    if !parsed.errors.is_empty() || !parsed.bad_rows.is_empty() || parsed.total_rows == 0 || parsed.rows.len() != parsed.total_rows {
        let first = parsed.errors.first().map(|e| format!("row {} {} {} {}", e.row, e.field, e.reason, e.message)).unwrap_or_default();
        return Err(format!("SSE50_IMPORT_HAS_ERRORS:rows={} error_rows={} first={}", parsed.total_rows, parsed.bad_rows.len(), first));
    }
    let reports: Vec<_> = parsed.rows.iter().map(|r| r.report.clone()).collect();
    let imported_rows = db.upsert_stock_financials(&reports, SSE50_IMPORT_SOURCE).map_err(|e| format!("SSE50_IMPORT_TRANSACTION_FAILED:{e}"))?;
    Ok(Sse50ImportCommit { imported_rows, message: format!("已导入 {imported_rows} 行到 schema v3（保留版本/PIT）；请刷新证据卡") })
}

pub const VALUATION_MAX_AGE_DAYS: i64 = 30;
pub const QUALITY_MIN_ANNUAL_YEARS: usize = 3;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Sse50ValuationFact {
    pub stock_code: String,
    pub as_of: String,
    pub pe: Option<f64>,
    pub pb: Option<f64>,
    pub dividend_yield: Option<f64>,
    pub source: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Sse50Gap {
    pub field: String,
    pub reason: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Sse50CardFact {
    pub key: String,
    pub label: String,
    pub value: String,
    pub status: String,
    pub reason: Option<String>,
    pub message: Option<String>,
    pub as_of: Option<String>,
    pub source: Option<String>,
    pub reference: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Sse50CardView {
    pub kind: String,
    pub title: String,
    pub conclusion: String,
    pub facts: Vec<Sse50CardFact>,
    pub gaps: Vec<Sse50Gap>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Sse50PitView {
    pub status: String,
    pub reports_count: usize,
    pub annual_reports_used: usize,
    pub latest_disclosed_at: Option<String>,
    pub coverage_start: String,
    pub knowledge_cutoff: String,
    pub coverage_partial: bool,
    pub coverage_reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Sse50Cards {
    pub quality: Sse50CardView,
    pub valuation: Sse50CardView,
    pub risk: Sse50CardView,
    pub gap: Sse50CardView,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Sse50StockEvidence {
    pub code: String,
    pub name: String,
    pub industry_template: String,
    pub template_known: bool,
    pub universe_source_note: String,
    pub financials: Sse50PitView,
    pub cards: Sse50Cards,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Sse50Evidence {
    pub index_code: String,
    pub index_name: String,
    pub as_of: String,
    pub knowledge_cutoff: String,
    pub generated_at: String,
    pub rule_version: String,
    pub universe_as_of: String,
    pub selected_code: String,
    pub constituents: Vec<Sse50Constituent>,
    pub templates: Vec<Sse50TemplateDefinition>,
    pub stock: Sse50StockEvidence,
    #[serde(default)]
    pub demo: bool,
}

fn fact_available(key: &str, label: &str, value: impl Into<String>) -> Sse50CardFact {
    Sse50CardFact { key: key.into(), label: label.into(), value: value.into(), status: "available".into(), reason: None, message: None, as_of: None, source: None, reference: None }
}

fn fact_missing(key: &str, label: &str, reason: &str, message: impl Into<String>) -> Sse50CardFact {
    Sse50CardFact { key: key.into(), label: label.into(), value: "暂无".into(), status: "missing".into(), reason: Some(reason.into()), message: Some(message.into()), as_of: None, source: None, reference: None }
}

fn fact_not_applicable(key: &str, label: &str, reason: &str, message: impl Into<String>) -> Sse50CardFact {
    Sse50CardFact { key: key.into(), label: label.into(), value: "不适用".into(), status: "not_applicable".into(), reason: Some(reason.into()), message: Some(message.into()), as_of: None, source: None, reference: None }
}

fn gap(field: &str, reason: &str, message: impl Into<String>) -> Sse50Gap {
    Sse50Gap { field: field.into(), reason: reason.into(), message: message.into() }
}

fn is_known_template(template: &str) -> bool {
    template != UNCLASSIFIED_TEMPLATE && is_known_template_assignment(template)
}

fn annual_reports_at(reports: &[crate::core::research::FinancialReport]) -> Vec<&crate::core::research::FinancialReport> {
    reports.iter().filter(|r| r.period.ends_with("-12-31")).collect()
}

fn annual_debt_ratio(reports: &[crate::core::research::FinancialReport]) -> Result<f64, &'static str> {
    let annual = annual_reports_at(reports);
    let latest = annual.last().ok_or("MISSING_TOTAL_LIABILITIES_OR_EQUITY")?;
    let fv = |key: &str| latest.fields.get(key).and_then(|f| f.value).filter(|v| v.is_finite());
    let liab = fv("total_liabilities").ok_or("MISSING_TOTAL_LIABILITIES_OR_EQUITY")?;
    let equity = fv("equity").ok_or("MISSING_TOTAL_LIABILITIES_OR_EQUITY")?;
    let denom = liab + equity;
    if equity <= 0.0 || denom <= 0.0 { return Err("NON_POSITIVE_EQUITY"); }
    Ok(liab / denom * 100.0)
}

fn quality_ocf_reason(metrics: &crate::core::research::MultiPeriodQualityMetrics) -> String {
    match metrics.metric_reasons.get("cum_oe_ratio").map(String::as_str) {
        Some("CUM_NET_PROFIT_NON_POSITIVE") => "CUM_NET_PROFIT_NON_POSITIVE".to_string(),
        _ => "MISSING_OPERATING_CASH_FLOW_OR_NET_PROFIT".to_string(),
    }
}

fn build_quality_card(
    template: &str, metrics: &crate::core::research::MultiPeriodQualityMetrics,
    reports: &[crate::core::research::FinancialReport], reports_available: bool,
) -> Sse50CardView {
    let title = "质量卡";
    if !is_known_template(template) {
        return Sse50CardView { kind: "quality".into(), title: title.into(), conclusion: "不在能力圈".into(), facts: Vec::new(), gaps: Vec::new(), notes: vec!["模板待归类，不套用质量筛选规则，不猜测行业口径。".into()] };
    }
    let fin = is_financial_template(template);
    let mut facts = Vec::new();
    let mut gaps = Vec::new();
    let periods = metrics.periods_used;
    facts.push(fact_available("annual_reports", "可用年报期数", format!("{periods} 年")));
    if periods < QUALITY_MIN_ANNUAL_YEARS {
        let reason = if reports_available { "QUALITY_ANNUAL_REPORTS_UNDER_3" } else { "NO_DISCLOSED_FINANCIALS_KNOWN_AT_CUTOFF" };
        gaps.push(gap("annual_reports", reason, format!("知识截止日前仅 {periods} 年可见年报；质量筛选至少需要 3 年（最多取最近 5 年）")));
    }
    let roe_median = metrics.roe_median;
    if let Some(v) = roe_median {
        facts.push(fact_available("roe_median", "ROE 中位数（年报）", format!("{v:.2}%")));
    } else {
        let f = fact_missing("roe_median", "ROE 中位数（年报）", "MISSING_ROE_SERIES", "可见年报缺少 ROE；不以推测值补齐");
        gaps.push(gap("roe", "MISSING_ROE_SERIES", f.message.clone().unwrap_or_default()));
        facts.push(f);
    }
    if fin {
        facts.push(fact_not_applicable("cum_oe_ratio", "3–5 年累计经营盈余/净利润", "FINANCIAL_TEMPLATE_EXEMPT", "金融模板（银行/保险/券商）经营现金流受业务结构影响，不套用统一阈值"));
    } else if let Some(v) = metrics.cum_oe_ratio {
        facts.push(fact_available("cum_oe_ratio", "3–5 年累计经营盈余/净利润", format!("{v:.2}")));
    } else {
        let reason = quality_ocf_reason(metrics);
        let f = fact_missing("cum_oe_ratio", "3–5 年累计经营盈余/净利润", &reason, "需要 3–5 年年报的经营现金流、资本开支与净利润；缺失不按 0 处理");
        gaps.push(gap("cum_oe_ratio", &reason, f.message.clone().unwrap_or_default()));
        facts.push(f);
    }
    let debt = annual_debt_ratio(reports);
    match debt {
        Ok(v) => facts.push(fact_available("debt_ratio", "资产负债率（最近年报）", format!("{v:.1}%"))),
        Err(reason) => {
            let f = fact_missing("debt_ratio", "资产负债率（最近年报）", reason, "最近可见年报缺少负债或净资产，或净资产非正，无法计算");
            gaps.push(gap("equity", reason, f.message.clone().unwrap_or_default()));
            facts.push(f);
        }
    }
    match metrics.dividend_continuity {
        Some(v) => facts.push(fact_available("dividend_continuity", "年度分红记录", format!("{:.0}%（{}/{} 年有分红记录）", v * 100.0, metrics.dividend_years, periods))),
        None => {
            let f = fact_missing("dividend_continuity", "年度分红记录", "MISSING_DIVIDEND_DATA", "可见年报缺少每股股利或分红现金记录");
            gaps.push(gap("dividend_per_share", "MISSING_DIVIDEND_DATA", f.message.clone().unwrap_or_default()));
            facts.push(f);
        }
    }
    let roe_ok = roe_median.is_some_and(|v| v >= 10.0);
    let div_ok = metrics.dividend_continuity.is_some() && metrics.dividend_years >= 3;
    let ocf_ok = fin || metrics.cum_oe_ratio.is_some_and(|v| v >= 0.8);
    let debt_ok = debt.as_ref().is_ok_and(|v| fin || *v <= 70.0);
    let conclusion = if periods < QUALITY_MIN_ANNUAL_YEARS {
        "需要更多证据"
    } else if roe_ok && div_ok && ocf_ok && debt_ok {
        "值得研究"
    } else {
        "需要更多证据"
    };
    Sse50CardView {
        kind: "quality".into(), title: title.into(), conclusion: conclusion.into(), facts, gaps,
        notes: vec![
            format!("模板筛选：{template}。仅用知识截止日前可见的年报（最近 3–5 年），缺失显示「暂无」。"),
            "研究筛选线（sse50-card/v1）：ROE 中位数 ≥10%；至少 3 个年度有分红记录；非金融模板累计经营盈余/净利润 ≥0.8 且资产负债率 ≤70%；金融模板豁免前两类现金流/资本开支指标并陈列事实。仅作研究证据筛选，不保证结论。".into(),
        ],
    }
}

#[derive(Clone, Copy)]
struct ValuationReference { pe_min: f64, pe_max: f64, pb_min: f64, pb_max: f64, dy_min: f64 }
fn valuation_reference(template: &str) -> Option<ValuationReference> {
    match template {
        "银行" => Some(ValuationReference { pe_min: 4.0, pe_max: 10.0, pb_min: 0.4, pb_max: 1.2, dy_min: 3.0 }),
        "保险" => Some(ValuationReference { pe_min: 5.0, pe_max: 15.0, pb_min: 0.6, pb_max: 2.0, dy_min: 2.0 }),
        "券商" => Some(ValuationReference { pe_min: 8.0, pe_max: 25.0, pb_min: 0.8, pb_max: 2.5, dy_min: 1.0 }),
        "周期" => Some(ValuationReference { pe_min: 5.0, pe_max: 20.0, pb_min: 0.5, pb_max: 2.5, dy_min: 1.0 }),
        "消费" => Some(ValuationReference { pe_min: 10.0, pe_max: 35.0, pb_min: 1.5, pb_max: 8.0, dy_min: 1.0 }),
        _ => None,
    }
}

fn build_valuation_card(code: &str, template: &str, as_of: &str, cutoff: &str, all_facts: &[Sse50ValuationFact]) -> Sse50CardView {
    let title = "估值卡";
    if !is_known_template(template) {
        return Sse50CardView { kind: "valuation".into(), title: title.into(), conclusion: "不在能力圈".into(), facts: Vec::new(), gaps: Vec::new(), notes: vec!["模板待归类，不套用估值参考区间。".into()] };
    }
    let reference = valuation_reference(template);
    let mut facts = Vec::new();
    let mut gaps = Vec::new();
    let code_facts: Vec<&Sse50ValuationFact> = all_facts.iter().filter(|f| f.stock_code.trim() == code).collect();
    let cutoff_d = chrono::NaiveDate::parse_from_str(cutoff.trim(), "%Y-%m-%d").unwrap_or(chrono::NaiveDate::MIN);
    let mut visible: Option<(chrono::NaiveDate, &Sse50ValuationFact)> = None;
    let mut same_day_conflict = false;
    let mut invalid_as_of = false;
    let mut future_seen = false;
    for f in &code_facts {
        let trimmed = f.as_of.trim();
        if !crate::core::db::valid_iso_date(trimmed) {
            invalid_as_of = true;
            gaps.push(gap("as_of", "VALUATION_AS_OF_INVALID", "本地估值事实的 as_of 不是合法 YYYY-MM-DD，已忽略"));
            continue;
        }
        let d = chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").expect("已校验 ISO 日期");
        if d <= cutoff_d {
            match visible {
                None => {
                    visible = Some((d, f));
                    same_day_conflict = false;
                }
                Some((prev_d, _)) if d > prev_d => {
                    visible = Some((d, f));
                    same_day_conflict = false;
                }
                Some((prev_d, prev_f)) if d == prev_d => {
                    let same = prev_f.pe == f.pe
                        && prev_f.pb == f.pb
                        && prev_f.dividend_yield == f.dividend_yield
                        && prev_f.source.trim() == f.source.trim();
                    if !same {
                        same_day_conflict = true;
                    }
                }
                _ => {}
            }
        } else {
            future_seen = true;
        }
    }
    let Some((fact_date, fact)) = visible else {
        let reason = if future_seen { "VALUATION_FACT_AFTER_CUTOFF" } else { "VALUATION_FACTS_MISSING" };
        let message = if future_seen { "本地估值事实的日期晚于知识截止日，不可见，不用未来数据或旧值代替" } else { "本机没有该证券已导入/可见的 PE、PB、股息率估值事实；不联网抓取" };
        for (key, label) in [("pe", "PE"), ("pb", "PB"), ("dividend_yield", "股息率")] {
            facts.push(fact_missing(key, label, reason, message));
        }
        gaps.push(gap("valuation", reason, message));
        return Sse50CardView { kind: "valuation".into(), title: title.into(), conclusion: "需要更多证据".into(), facts, gaps, notes: vec![format!("估值事实仅取本地导入/已有记录（PE/PB/股息率 + as_of + source），不发起网络请求；as_of={as_of}。")] };
    };
    let fact_as_of = fact.as_of.trim();
    if same_day_conflict {
        let message = format!("同一日期 {fact_as_of} 存在冲突的估值事实，已拒绝对冲突记录择一");
        for (key, label) in [("pe", "PE"), ("pb", "PB"), ("dividend_yield", "股息率")] {
            let mut f = fact_missing(key, label, "VALUATION_SAME_DATE_CONFLICT", message.clone());
            f.as_of = Some(fact_as_of.to_string());
            facts.push(f);
        }
        gaps.push(gap("valuation", "VALUATION_SAME_DATE_CONFLICT", message));
        return Sse50CardView { kind: "valuation".into(), title: title.into(), conclusion: "需要更多证据".into(), facts, gaps, notes: vec![format!("估值冲突防护（{CARD_RULE_VERSION}）：同日多条不同估值记录必须人工核对后导入。")] };
    }
    let as_of_date = chrono::NaiveDate::parse_from_str(as_of.trim(), "%Y-%m-%d").unwrap_or(chrono::NaiveDate::MIN);
    let stale = (as_of_date - fact_date).num_days() > VALUATION_MAX_AGE_DAYS;
    if stale {
        let message = format!("估值事实日期 {fact_as_of} 距评估日 {as_of} 超过 {VALUATION_MAX_AGE_DAYS} 天，已过期；视同暂无，不冒充最新");
        for (key, label) in [("pe", "PE"), ("pb", "PB"), ("dividend_yield", "股息率")] {
            let mut f = fact_missing(key, label, "VALUATION_FACT_STALE", message.clone());
            f.as_of = Some(fact_as_of.to_string()); f.source = (!fact.source.trim().is_empty()).then(|| fact.source.clone());
            facts.push(f);
        }
        gaps.push(gap("valuation", "VALUATION_FACT_STALE", message));
        return Sse50CardView { kind: "valuation".into(), title: title.into(), conclusion: "需要更多证据".into(), facts, gaps, notes: vec![format!("估值过期阈值（{CARD_RULE_VERSION}）：事实 as_of 距评估日超过 {VALUATION_MAX_AGE_DAYS} 天即视为过期。")] };
    }
    let reference = reference.unwrap_or(ValuationReference { pe_min: f64::NAN, pe_max: f64::NAN, pb_min: f64::NAN, pb_max: f64::NAN, dy_min: f64::NAN });
    let mut out_of_range = false;
    let mut add_metric = |key: &str, label: &str, value: Option<f64>, valid: bool, missing_reason: &str, invalid_reason: &str, reference_label: String, within: bool| {
        if let Some(v) = value.filter(|_| valid).filter(|v| v.is_finite()) {
            let mut f = fact_available(key, label, if key == "dividend_yield" { format!("{v:.2}%") } else { format!("{v:.2}") });
            f.reference = Some(reference_label.clone());
            f.as_of = Some(fact_as_of.to_string());
            f.source = Some(fact.source.clone());
            if !within {
                out_of_range = true;
                gaps.push(gap(key, "VALUATION_OUTSIDE_TEMPLATE_REFERENCE", format!("{label}={} 超出 {template} 模板参考区间 {reference_label}；仅表示需要更多证据", f.value)));
            }
            facts.push(f);
        } else {
            let (reason_code, msg) = if value.is_some() {
                (invalid_reason, "本地估值事实该字段数值非正或非有限，不作有效估值")
            } else {
                (missing_reason, "本地估值事实缺少该字段，显示暂无而非猜测")
            };
            let f = fact_missing(key, label, reason_code, msg);
            gaps.push(gap(key, reason_code, f.message.clone().unwrap_or_default()));
            facts.push(f);
        }
    };
    add_metric("pe", "PE", fact.pe, fact.pe.is_some_and(|v| v.is_finite() && v > 0.0), "VALUATION_PE_MISSING", "VALUATION_PE_NON_POSITIVE", format!("{}–{} 倍", reference.pe_min, reference.pe_max), fact.pe.is_some_and(|v| (reference.pe_min..=reference.pe_max).contains(&v)));
    add_metric("pb", "PB", fact.pb, fact.pb.is_some_and(|v| v.is_finite() && v > 0.0), "VALUATION_PB_MISSING", "VALUATION_PB_NON_POSITIVE", format!("{}–{} 倍", reference.pb_min, reference.pb_max), fact.pb.is_some_and(|v| (reference.pb_min..=reference.pb_max).contains(&v)));
    add_metric("dividend_yield", "股息率", fact.dividend_yield, fact.dividend_yield.is_some_and(|v| v.is_finite() && v >= 0.0), "VALUATION_DIVIDEND_YIELD_MISSING", "VALUATION_DIVIDEND_YIELD_NEGATIVE", format!("≥{}%", reference.dy_min), fact.dividend_yield.is_some_and(|v| v >= reference.dy_min));
    let source_ok = !fact.source.trim().is_empty();
    if !source_ok { gaps.push(gap("source", "VALUATION_SOURCE_MISSING", "估值事实缺少来源，不可作为可追溯证据")); }
    let all_available = facts.iter().all(|f| f.status == "available");
    let conclusion = if all_available && source_ok && !out_of_range && !invalid_as_of { "值得研究" } else { "需要更多证据" };
    Sse50CardView {
        kind: "valuation".into(), title: title.into(), conclusion: conclusion.into(), facts, gaps,
        notes: vec![
            format!("本地估值事实截至 {fact_as_of}，来源：{}；仅用 as_of ≤ 知识截止日 {cutoff} 的可见记录，不联网请求。", if source_ok { fact.source.as_str() } else { "暂无" }),
            format!("模板参考区间（{CARD_RULE_VERSION}，仅供证据筛选，不保证回报）：PE {}–{} 倍 / PB {}–{} 倍 / 股息率 ≥{}%。缺失或过期显示「暂无」并给原因码。", reference.pe_min, reference.pe_max, reference.pb_min, reference.pb_max, reference.dy_min),
        ],
    }
}

fn build_risk_card(
    template: &str, metrics: &crate::core::research::MultiPeriodQualityMetrics,
    reports: &[crate::core::research::FinancialReport], template_defs: &[Sse50TemplateDefinition],
) -> Sse50CardView {
    let title = "风险卡";
    if !is_known_template(template) {
        let f = fact_missing("template_scope", "模板适用范围", "TEMPLATE_UNCLASSIFIED", "待归类股票不套用任何行业风险模板；缺口卡解释原因");
        return Sse50CardView {
            kind: "risk".into(), title: title.into(), conclusion: "不在能力圈".into(), facts: vec![f], gaps: Vec::new(),
            notes: vec!["模板待归类：不强行匹配银行/保险/券商/周期/消费规则，不猜测行业。".into()],
        };
    }
    let fin = is_financial_template(template);
    let mut facts = Vec::new();
    let mut gaps = Vec::new();
    let push_missing = |facts: &mut Vec<Sse50CardFact>, gaps: &mut Vec<Sse50Gap>, key: &str, label: &str, reason: &str, msg: &str| {
        facts.push(fact_missing(key, label, reason, msg));
        gaps.push(gap(key, reason, msg));
    };
    match template {
        "银行" => push_missing(&mut facts, &mut gaps, "asset_quality", "资产质量（不良率/拨备覆盖）", "RISK_ASSET_QUALITY_INPUTS_MISSING", "当前最小财报 CSV 未包含不良率/拨备覆盖字段；列为模板风险缺口，不猜测数值"),
        "保险" => {
            push_missing(&mut facts, &mut gaps, "solvency", "偿付能力（核心/综合偿付能力）", "RISK_SOLVENCY_INPUTS_MISSING", "当前最小财报 CSV 未包含偿付能力字段；列为模板风险缺口");
            push_missing(&mut facts, &mut gaps, "spread", "投资端利差/久期错配", "RISK_SPREAD_INPUTS_MISSING", "当前最小财报 CSV 未包含利差/久期错配字段；列为模板风险缺口");
        }
        "消费" => push_missing(&mut facts, &mut gaps, "demand_inventory", "终端需求与库存", "RISK_DEMAND_INVENTORY_INPUTS_MISSING", "当前最小财报 CSV 未包含需求/库存字段；列为模板风险缺口，不猜测"),
        _ => {}
    }
    let profits: Vec<f64> = annual_reports_at(reports).iter().filter_map(|r| r.fields.get("net_profit").and_then(|f| f.value).filter(|v| v.is_finite())).collect();
    if profits.is_empty() {
        push_missing(&mut facts, &mut gaps, "profit_record", "年报净利润区间", "MISSING_NET_PROFIT_SERIES", "可见年报缺少净利润；不用 0 或旧值代替");
    } else {
        let min = profits.iter().copied().fold(f64::INFINITY, f64::min);
        let max = profits.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let label = match template { "券商" => "市场周期下的年报净利润区间", "周期" => "周期品盈利波动（年报净利润区间）", _ => "年报净利润区间" };
        facts.push(fact_available("profit_record", label, format!("{} 年有净利润记录：最低 {:.2} 亿元，最高 {:.2} 亿元", profits.len(), min / 1e8, max / 1e8)));
    }
    let debt = annual_debt_ratio(reports);
    let (leverage_label, leverage_note) = if fin { ("杠杆（资产负债率，仅陈列）", "金融模板仅陈列，不设统一阈值") } else { ("杠杆（资产负债率）", "高于 70% 时作为事实观察，仅供风险核查") };
    match debt {
        Ok(v) => {
            let mut f = fact_available("leverage", leverage_label, format!("{v:.1}%"));
            f.message = Some(leverage_note.to_string());
            facts.push(f);
        }
        Err(reason) => push_missing(&mut facts, &mut gaps, "leverage", leverage_label, reason, "最近可见年报缺少负债/净资产或净资产非正，无法计算"),
    }
    if matches!(template, "周期" | "消费") {
        if let Some(v) = metrics.cum_oe_ratio {
            facts.push(fact_available("cash_conversion", "累计所有者盈余/净利润（3–5 年）", format!("{v:.2}")));
        } else {
            let reason = quality_ocf_reason(metrics);
            push_missing(&mut facts, &mut gaps, "cash_conversion", "累计所有者盈余/净利润（3–5 年）", &reason, "需要 3–5 年年报的经营现金流、资本开支与净利润；缺失不按 0 处理");
        }
    }
    let conclusion = if facts.iter().all(|f| f.status == "available") { "值得研究" } else { "需要更多证据" };
    let filter = template_defs.iter().find(|t| t.label == template).map(|t| t.filter.as_str()).unwrap_or("模板特定风险清单");
    Sse50CardView {
        kind: "risk".into(), title: title.into(), conclusion: conclusion.into(), facts, gaps,
        notes: vec![format!("模板风险筛选（{}）：{filter}", CARD_RULE_VERSION), "仅列示模板特定风险事实与缺失项；不构成交易判断。".into()],
    }
}

fn dedup_gaps(gaps: Vec<Sse50Gap>) -> Vec<Sse50Gap> {
    let mut seen = BTreeSet::new();
    gaps.into_iter().filter(|g| seen.insert((g.field.clone(), g.reason.clone()))).collect()
}

/// 只读聚合：按 as_of/knowledge_cutoff 从本地 SQLite v3 可见版本 + 传入的本地估值事实构建研究证据；无网络、不写库。
pub fn build_sse50_evidence(
    db: &ShisuiDb, code: Option<&str>, as_of: &str, knowledge_cutoff: Option<&str>,
    valuation_facts: &[Sse50ValuationFact],
) -> Result<Sse50Evidence, String> {
    let as_of = as_of.trim();
    if !crate::core::db::valid_iso_date(as_of) { return Err(format!("INVALID_AS_OF: {as_of}")); }
    let cutoff = knowledge_cutoff.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(as_of);
    if !crate::core::db::valid_iso_date(cutoff) { return Err(format!("INVALID_KNOWLEDGE_CUTOFF: {cutoff}")); }
    if cutoff > as_of { return Err("KNOWLEDGE_CUTOFF_AFTER_AS_OF".to_string()); }
    let constituents = load_static_constituents()?;
    let selected = code.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(constituents[0].code.as_str());
    let constituent = constituents.iter().find(|c| c.code == selected).ok_or_else(|| format!("SSE50_STOCK_NOT_IN_UNIVERSE: {selected}"))?.clone();
    let template = constituent.industry_template.clone();
    let template_known = is_known_template(&template);
    let templates = template_definitions();
    let q = db.query_stock_financial_versions_at(selected, cutoff)?;
    let mut series = q.series.clone();
    series.industry = Some(template.clone());
    series.is_financial_sector = Some(is_financial_template(&template));
    let metrics = crate::core::research::compute_multi_period_quality(&series, as_of, true);
    let reports = &q.series.reports;
    let latest_disclosed = reports.iter().map(|r| r.disclosed_at.clone()).filter(|s| !s.is_empty()).max();
    let pit_status = if reports.is_empty() { "missing" } else if q.coverage_partial { "partial" } else { "available" };
    let pit = Sse50PitView {
        status: pit_status.into(), reports_count: reports.len(), annual_reports_used: metrics.periods_used,
        latest_disclosed_at: latest_disclosed, coverage_start: q.coverage_start.clone(), knowledge_cutoff: q.knowledge_cutoff.clone(),
        coverage_partial: q.coverage_partial, coverage_reason: q.coverage_reason.clone(),
    };
    let quality = build_quality_card(&template, &metrics, reports, !reports.is_empty());
    let valuation = build_valuation_card(selected, &template, as_of, cutoff, valuation_facts);
    let risk = build_risk_card(&template, &metrics, reports, &templates);
    let mut gap_list = Vec::new();
    if !template_known { gap_list.push(gap("template", "TEMPLATE_UNCLASSIFIED", "行业模板为「待归类」，显示缺口而不猜测模板")); }
    if reports.is_empty() { gap_list.push(gap("financials", "NO_DISCLOSED_FINANCIALS_KNOWN_AT_CUTOFF", format!("知识截止日 {cutoff} 前没有可见财报版本"))); }
    if q.coverage_partial { gap_list.push(gap("financials", q.coverage_reason.as_deref().unwrap_or("PIT_PARTIAL_RESTATEMENTS_BEFORE_V3"), format!("knowledge_cutoff={cutoff} 早于 schema v3 覆盖起点 {}；仅部分覆盖", q.coverage_start))); }
    gap_list.extend(quality.gaps.clone());
    gap_list.extend(valuation.gaps.clone());
    gap_list.extend(risk.gaps.clone());
    let gap_list = dedup_gaps(gap_list);
    let gap_conclusion = if !template_known { "不在能力圈" } else if gap_list.is_empty() { "值得研究" } else { "需要更多证据" };
    let gap_card = Sse50CardView {
        kind: "gap".into(), title: "缺口卡".into(), conclusion: gap_conclusion.into(), facts: Vec::new(), gaps: gap_list,
        notes: vec![format!("缺口来自模板适配、可见财报版本、本地估值事实与模板特定风险输入；缺失显示「暂无」+ 原因码，不用 0 或旧值补齐。知识截止日 {cutoff}。")],
    };
    let cards = Sse50Cards { quality, valuation, risk, gap: gap_card };
    let stock = Sse50StockEvidence {
        code: constituent.code.clone(), name: constituent.name.clone(), industry_template: template.clone(), template_known,
        universe_source_note: constituent.source_note.clone(), financials: pit, cards,
    };
    Ok(Sse50Evidence {
        index_code: SSE50_INDEX_CODE.to_string(), index_name: "上证50".to_string(), as_of: as_of.to_string(), knowledge_cutoff: cutoff.to_string(),
        generated_at: crate::core::data::now_cst().format("%Y-%m-%dT%H:%M:%S%:z").to_string(), rule_version: CARD_RULE_VERSION.to_string(),
        universe_as_of: SSE50_SNAPSHOT_AS_OF.to_string(), selected_code: selected.to_string(), constituents, templates, stock, demo: false,
    })
}

/// 可选本地估值事实（只读）：<data_dir>/sse50/valuation-facts.json，数组，字段 stock_code/as_of/pe/pb/dividend_yield/source。
/// 文件缺失时返回空集合，由卡片显示「暂无」+ 原因码；此路径不联网、不创建文件。
pub fn load_local_sse50_valuation_facts(data_dir: &std::path::Path) -> Result<Vec<Sse50ValuationFact>, String> {
    let path = data_dir.join("sse50").join("valuation-facts.json");
    if !path.is_file() { return Ok(Vec::new()); }
    let meta = std::fs::metadata(&path).map_err(|e| format!("SSE50_VALUATION_FACTS_READ_FAILED: {e}"))?;
    if meta.len() > 2 * 1024 * 1024 { return Err("SSE50_VALUATION_FACTS_TOO_LARGE: limit=2MiB".to_string()); }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("SSE50_VALUATION_FACTS_READ_FAILED: {e}"))?;
    let facts: Vec<Sse50ValuationFact> = serde_json::from_str(&text).map_err(|e| format!("SSE50_VALUATION_FACTS_INVALID_JSON: {e}"))?;
    Ok(facts)
}

/// Tauri/--serve 只读入口：不联网、不写库；默认 as_of 取本地日期，选中第一只；估值事实只读本地可选文件。
pub fn get_sse50_research(as_of: Option<String>, knowledge_cutoff: Option<String>, code: Option<String>) -> Result<Sse50Evidence, String> {
    let data_dir = crate::core::store::data_dir();
    let db = ShisuiDb::open_at(&data_dir)?;
    let as_of = as_of.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| crate::core::data::current_kline_target().format("%Y-%m-%d").to_string());
    let facts = load_local_sse50_valuation_facts(&data_dir)?;
    build_sse50_evidence(&db, code.as_deref(), &as_of, knowledge_cutoff.as_deref(), &facts)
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

    #[allow(clippy::too_many_arguments)]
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
        let commit1 = import_sse50_financials_csv(&mut db, &sse50_csv(std::slice::from_ref(&first))).unwrap();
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
        let pv_revision = preview_sse50_financials_csv(&db, &sse50_csv(std::slice::from_ref(&revision))).unwrap();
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
        let bad_liab = sse50_row("600036", "2024-12-31", "2025-03-25", "annual", "元", "1", "", "", "", "", "-10", "", "", "");
        let bad_div = sse50_row("600036", "2024-12-31", "2025-03-26", "annual", "元", "1", "", "", "", "", "", "", "-0.1", "");
        let dup1 = sse50_bank_row("2025-03-20", "20");
        let text = sse50_csv(&[valid, bad_date, unknown, bad_type, bad_currency, bad_unit, bad_number, bad_shares, bad_liab, bad_div, dup1]);
        let pv = preview_sse50_financials_csv(&db, &text).unwrap();
        assert!(!pv.can_import);
        assert_eq!(pv.total_rows, 11);
        assert_eq!(pv.valid_rows, 1, "仅第一条有效，重复版本的第二行和错误行无效");
        assert!(pv.error_rows >= 9);
        let joined = pv.errors.iter().map(|e| format!("{}:{}:{}", e.row, e.field, e.reason)).collect::<Vec<_>>().join("|");
        for code in ["SSE50_IMPORT_DISCLOSED_BEFORE_PERIOD_END", "SSE50_IMPORT_STOCK_NOT_IN_UNIVERSE", "SSE50_IMPORT_REPORT_TYPE_PERIOD_MISMATCH", "SSE50_IMPORT_CURRENCY_UNSUPPORTED", "SSE50_IMPORT_UNIT_INVALID", "SSE50_IMPORT_INVALID_NUMBER", "SSE50_IMPORT_TOTAL_SHARES_NON_POSITIVE", "SSE50_IMPORT_LIABILITIES_NEGATIVE", "SSE50_IMPORT_DIVIDEND_NEGATIVE", "SSE50_IMPORT_DUPLICATE_VERSION_ROW"] {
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

    fn sse50_three_year_bank_rows() -> Vec<String> {
        vec![
            sse50_row("600036", "2022-12-31", "2023-03-20", "annual", "万元", "100", "20", "", "", "50", "200", "10000", "0.5", "10"),
            sse50_row("600036", "2023-12-31", "2024-03-20", "annual", "万元", "110", "22", "", "", "55", "210", "10000", "0.5", "11"),
            sse50_row("600036", "2024-12-31", "2025-03-20", "annual", "万元", "120", "25", "", "", "60", "220", "10000", "0.5", "12"),
        ]
    }

    fn sse50_fact<'a>(card: &'a Sse50CardView, key: &str) -> &'a Sse50CardFact {
        card.facts.iter().find(|f| f.key == key).unwrap_or_else(|| panic!("missing fact {key} in {:?}", card.facts.iter().map(|f| f.key.as_str()).collect::<Vec<_>>()))
    }

    fn sse50_has_gap(card: &Sse50CardView, reason: &str) -> bool {
        card.gaps.iter().any(|g| g.reason == reason)
    }

    #[test]
    fn sse50_quality_card_uses_three_to_five_annual_reports_and_template_exemptions() {
        use crate::core::db::ShisuiDb;
        let dir = sse50_temp("quality");
        let mut db = ShisuiDb::open_at(&dir).unwrap();
        let rows = sse50_three_year_bank_rows();
        import_sse50_financials_csv(&mut db, &sse50_csv(&rows)).unwrap();
        // 使用远未来日期避开 schema_migrations.applied_at（墙钟日期）导致的测试漂移，同 db.rs:3089。
        let ev = build_sse50_evidence(&db, Some("600036"), "2099-01-01", Some("2099-01-01"), &[]).unwrap();
        assert_eq!(ev.stock.code, "600036");
        assert_eq!(ev.stock.industry_template, "银行");
        assert_eq!(ev.stock.financials.status, "available");
        assert_eq!(ev.stock.financials.annual_reports_used, 3);
        let q = &ev.stock.cards.quality;
        assert_eq!(q.title, "质量卡");
        assert_eq!(q.conclusion, "值得研究");
        assert_eq!(sse50_fact(q, "annual_reports").value, "3 年");
        assert_eq!(sse50_fact(q, "annual_reports").status, "available");
        assert_eq!(sse50_fact(q, "roe_median").value, "11.00%");
        let ocf = sse50_fact(q, "cum_oe_ratio");
        assert_eq!(ocf.status, "not_applicable");
        assert_eq!(ocf.value, "不适用");
        assert_eq!(ocf.reason.as_deref(), Some("FINANCIAL_TEMPLATE_EXEMPT"));
        assert_eq!(sse50_fact(q, "debt_ratio").status, "available");
        assert!(sse50_fact(q, "dividend_continuity").value.contains("3/3"));
        assert!(!sse50_has_gap(q, "FINANCIAL_TEMPLATE_EXEMPT"), "豁免不是缺失缺口");
        let early = build_sse50_evidence(&db, Some("600036"), "2026-12-17", Some("2024-06-01"), &[]).unwrap();
        assert!(early.stock.financials.coverage_partial);
        assert_eq!(early.stock.financials.coverage_reason.as_deref(), Some("PIT_PARTIAL_RESTATEMENTS_BEFORE_V3"));
        assert_eq!(early.stock.cards.quality.conclusion, "需要更多证据");
        assert_eq!(sse50_fact(&early.stock.cards.quality, "annual_reports").value, "2 年");
        assert!(sse50_has_gap(&early.stock.cards.quality, "QUALITY_ANNUAL_REPORTS_UNDER_3"));
        assert!(sse50_has_gap(&early.stock.cards.gap, "PIT_PARTIAL_RESTATEMENTS_BEFORE_V3"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sse50_valuation_card_is_missing_then_uses_visible_local_facts_only() {
        use crate::core::db::ShisuiDb;
        let dir = sse50_temp("valuation");
        let mut db = ShisuiDb::open_at(&dir).unwrap();
        import_sse50_financials_csv(&mut db, &sse50_csv(&sse50_three_year_bank_rows())).unwrap();
        let missing = build_sse50_evidence(&db, Some("600036"), "2026-12-17", Some("2026-12-17"), &[]).unwrap();
        let v = &missing.stock.cards.valuation;
        assert_eq!(v.conclusion, "需要更多证据");
        assert_eq!(sse50_fact(v, "pe").value, "暂无");
        assert_eq!(sse50_fact(v, "pe").reason.as_deref(), Some("VALUATION_FACTS_MISSING"));
        assert_eq!(sse50_fact(v, "pb").value, "暂无");
        assert_eq!(sse50_fact(v, "dividend_yield").value, "暂无");
        assert!(sse50_has_gap(v, "VALUATION_FACTS_MISSING"));
        assert!(sse50_has_gap(&missing.stock.cards.gap, "VALUATION_FACTS_MISSING"));
        let facts = vec![Sse50ValuationFact { stock_code: "600036".into(), as_of: "2026-12-16".into(), pe: Some(6.5), pb: Some(0.8), dividend_yield: Some(4.2), source: "manual-local-facts-test".into() }];
        let ok = build_sse50_evidence(&db, Some("600036"), "2026-12-17", Some("2026-12-17"), &facts).unwrap();
        assert_eq!(ok.stock.cards.valuation.conclusion, "值得研究");
        let pe = sse50_fact(&ok.stock.cards.valuation, "pe");
        assert_eq!(pe.value, "6.50");
        assert_eq!(pe.status, "available");
        assert_eq!(pe.as_of.as_deref(), Some("2026-12-16"));
        assert_eq!(pe.source.as_deref(), Some("manual-local-facts-test"));
        assert_eq!(sse50_fact(&ok.stock.cards.valuation, "pb").value, "0.80");
        assert_eq!(sse50_fact(&ok.stock.cards.valuation, "dividend_yield").value, "4.20%");
        assert!(!sse50_has_gap(&ok.stock.cards.valuation, "VALUATION_FACTS_MISSING"));
        let future = build_sse50_evidence(&db, Some("600036"), "2026-12-17", Some("2026-12-01"), &facts).unwrap();
        assert_eq!(future.stock.cards.valuation.conclusion, "需要更多证据");
        assert_eq!(sse50_fact(&future.stock.cards.valuation, "pe").value, "暂无");
        assert!(sse50_has_gap(&future.stock.cards.valuation, "VALUATION_FACT_AFTER_CUTOFF"));
        let stale = vec![Sse50ValuationFact { stock_code: "600036".into(), as_of: "2026-10-01".into(), pe: Some(6.5), pb: None, dividend_yield: Some(4.2), source: "manual-local-facts-test".into() }];
        let stale_ev = build_sse50_evidence(&db, Some("600036"), "2026-12-17", Some("2026-12-17"), &stale).unwrap();
        assert_eq!(stale_ev.stock.cards.valuation.conclusion, "需要更多证据");
        assert_eq!(sse50_fact(&stale_ev.stock.cards.valuation, "pe").value, "暂无");
        assert_eq!(sse50_fact(&stale_ev.stock.cards.valuation, "pe").reason.as_deref(), Some("VALUATION_FACT_STALE"));
        assert!(sse50_has_gap(&stale_ev.stock.cards.valuation, "VALUATION_FACT_STALE"));
        let partial = vec![Sse50ValuationFact { stock_code: "600036".into(), as_of: "2026-12-16".into(), pe: Some(25.0), pb: Some(2.5), dividend_yield: Some(4.2), source: "manual-local-facts-test".into() }];
        let partial_ev = build_sse50_evidence(&db, Some("600036"), "2026-12-17", Some("2026-12-17"), &partial).unwrap();
        assert_eq!(partial_ev.stock.cards.valuation.conclusion, "需要更多证据");
        assert!(sse50_has_gap(&partial_ev.stock.cards.valuation, "VALUATION_OUTSIDE_TEMPLATE_REFERENCE"));
        let no_pb = vec![Sse50ValuationFact { stock_code: "600036".into(), as_of: "2026-12-16".into(), pe: Some(6.5), pb: None, dividend_yield: Some(4.2), source: "manual-local-facts-test".into() }];
        let no_pb_ev = build_sse50_evidence(&db, Some("600036"), "2026-12-17", Some("2026-12-17"), &no_pb).unwrap();
        assert_eq!(sse50_fact(&no_pb_ev.stock.cards.valuation, "pb").value, "暂无");
        assert_eq!(sse50_fact(&no_pb_ev.stock.cards.valuation, "pb").reason.as_deref(), Some("VALUATION_PB_MISSING"));
        assert!(sse50_has_gap(&no_pb_ev.stock.cards.valuation, "VALUATION_PB_MISSING"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sse50_unclassified_template_is_outside_capability_circle_and_bank_risk_lists_missing_asset_quality() {
        use crate::core::db::ShisuiDb;
        let dir = sse50_temp("templates-risk");
        let mut db = ShisuiDb::open_at(&dir).unwrap();
        import_sse50_financials_csv(&mut db, &sse50_csv(&sse50_three_year_bank_rows())).unwrap();
        let bank = build_sse50_evidence(&db, Some("600036"), "2026-12-17", Some("2026-12-17"), &[]).unwrap();
        let risk = &bank.stock.cards.risk;
        assert_eq!(risk.title, "风险卡");
        assert_eq!(risk.conclusion, "需要更多证据");
        assert_eq!(sse50_fact(risk, "asset_quality").value, "暂无");
        assert_eq!(sse50_fact(risk, "asset_quality").reason.as_deref(), Some("RISK_ASSET_QUALITY_INPUTS_MISSING"));
        assert_eq!(sse50_fact(risk, "leverage").status, "available");
        assert!(sse50_has_gap(risk, "RISK_ASSET_QUALITY_INPUTS_MISSING"));
        assert!(sse50_has_gap(&bank.stock.cards.gap, "RISK_ASSET_QUALITY_INPUTS_MISSING"));
        let unknown = build_sse50_evidence(&db, Some("600089"), "2026-12-17", Some("2026-12-17"), &[]).unwrap();
        assert_eq!(unknown.stock.code, "600089");
        assert_eq!(unknown.stock.industry_template, "待归类");
        for card in [&unknown.stock.cards.quality, &unknown.stock.cards.valuation, &unknown.stock.cards.risk, &unknown.stock.cards.gap] {
            assert_eq!(card.conclusion, "不在能力圈", "{} 应直接说明能力圈外", card.title);
        }
        assert!(sse50_has_gap(&unknown.stock.cards.gap, "TEMPLATE_UNCLASSIFIED"));
        assert_eq!(sse50_fact(&unknown.stock.cards.risk, "template_scope").status, "missing");
        let invalid = build_sse50_evidence(&db, Some("510300"), "2026-12-17", Some("2026-12-17"), &[]).unwrap_err();
        assert!(invalid.contains("SSE50_STOCK_NOT_IN_UNIVERSE"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sse50_evidence_is_neutral_readonly_and_selects_first_constituent_by_default() {
        use crate::core::db::ShisuiDb;
        let dir = sse50_temp("neutral");
        let mut db = ShisuiDb::open_at(&dir).unwrap();
        import_sse50_financials_csv(&mut db, &sse50_csv(&sse50_three_year_bank_rows())).unwrap();
        let ev = build_sse50_evidence(&db, None, "2026-12-17", Some("2026-12-17"), &[]).unwrap();
        assert_eq!(ev.selected_code, "600028");
        assert_eq!(ev.constituents.len(), 50);
        assert_eq!(ev.templates.len(), 5);
        assert_eq!(ev.rule_version, "sse50-card/v1");
        assert_eq!(ev.knowledge_cutoff, "2026-12-17");
        assert_eq!(ev.stock.cards.gap.title, "缺口卡");
        let all = serde_json::to_string(&ev).unwrap();
        for banned in ["买入", "卖出", "加仓", "减仓", "目标价", "仓位", "评分"] {
            assert!(!all.contains(banned), "输出不得包含 {banned}: {all}");
        }
        let bad_date = build_sse50_evidence(&db, Some("600036"), "2026-13-01", Some("2026-12-17"), &[]).unwrap_err();
        assert!(bad_date.contains("INVALID_AS_OF"));
        let bad_cutoff = build_sse50_evidence(&db, Some("600036"), "2026-12-17", Some("2026-12-18"), &[]).unwrap_err();
        assert!(bad_cutoff.contains("KNOWLEDGE_CUTOFF_AFTER_AS_OF"));
        let unpadded = build_sse50_evidence(&db, Some("600036"), "2026-1-5", None, &[]).unwrap_err();
        assert!(unpadded.contains("INVALID_AS_OF"));
        let bom_pv = preview_sse50_financials_csv(&db, &format!("\u{feff}{}", sse50_csv(&[sse50_bank_row("2025-03-20", "20")]))).unwrap();
        assert!(bom_pv.can_import);
        let too_big = "x".repeat(MAX_SSE50_CSV_BYTES + 1);
        assert!(preview_sse50_financials_csv(&db, &too_big).unwrap_err().contains("SSE50_IMPORT_TOO_LARGE"));
        let unpadded_csv = sse50_csv(&[sse50_row("600036", "2024-12-31", "2025-3-1", "annual", "万元", "100", "20", "", "", "50", "200", "10000", "0.5", "10")]);
        assert!(!preview_sse50_financials_csv(&db, &unpadded_csv).unwrap().can_import);
        let conflict_facts = vec![
            Sse50ValuationFact { stock_code: "600036".into(), as_of: "2026-12-16".into(), pe: Some(6.5), pb: Some(0.8), dividend_yield: Some(4.2), source: "s1".into() },
            Sse50ValuationFact { stock_code: "600036".into(), as_of: " 2026-12-16 ".into(), pe: Some(7.0), pb: Some(0.8), dividend_yield: Some(4.2), source: "s1".into() },
        ];
        let conf_ev = build_sse50_evidence(&db, Some("600036"), "2026-12-17", Some("2026-12-17"), &conflict_facts).unwrap();
        assert!(sse50_has_gap(&conf_ev.stock.cards.valuation, "VALUATION_SAME_DATE_CONFLICT"));
        let non_pos = vec![
            Sse50ValuationFact { stock_code: "600036".into(), as_of: "2026-12-16".into(), pe: Some(0.0), pb: Some(-1.0), dividend_yield: Some(-0.5), source: "s1".into() },
            Sse50ValuationFact { stock_code: "600036".into(), as_of: "bad".into(), pe: None, pb: None, dividend_yield: None, source: "s1".into() },
        ];
        let np_ev = build_sse50_evidence(&db, Some("600036"), "2026-12-17", Some("2026-12-17"), &non_pos).unwrap();
        assert_eq!(sse50_fact(&np_ev.stock.cards.valuation, "pe").reason.as_deref(), Some("VALUATION_PE_NON_POSITIVE"));
        assert_eq!(sse50_fact(&np_ev.stock.cards.valuation, "pb").reason.as_deref(), Some("VALUATION_PB_NON_POSITIVE"));
        assert_eq!(sse50_fact(&np_ev.stock.cards.valuation, "dividend_yield").reason.as_deref(), Some("VALUATION_DIVIDEND_YIELD_NEGATIVE"));
        let cyc_rows = vec![
            sse50_row("600028", "2024-12-31", "2025-03-20", "annual", "万元", "100", "20", "25", "5", "50", "100", "10000", "0.5", "10"),
        ];
        import_sse50_financials_csv(&mut db, &sse50_csv(&cyc_rows)).unwrap();
        let cyc_ev = build_sse50_evidence(&db, Some("600028"), "2026-12-17", Some("2026-12-17"), &[]).unwrap();
        let cyc_all = serde_json::to_string(&cyc_ev).unwrap();
        for banned in ["买入", "卖出", "加仓", "减仓", "目标价", "仓位", "评分"] {
            assert!(!cyc_all.contains(banned), "周期股输出不得包含 {banned}: {cyc_all}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
