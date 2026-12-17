//! 上证50 最小研究卡：静态名单与五类模板。
//!
//! 名单来源：CSIndex 官方 000016cons.xls（日期列 20261216，快照日期 2026-12-16）。
//! 静态随仓库嵌入，无网络；更新只走人工提交并复核官方文件。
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
}
