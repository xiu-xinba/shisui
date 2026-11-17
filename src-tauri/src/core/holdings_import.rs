//! 持仓文件导入（同花顺等导出的制表符文本）。
//!
//! 只信任文件内容，不信任 `.xls` 扩展名：先嗅探二进制格式，再按 UTF-8/UTF-16/GB18030
//! 解码成文本，按表头映射列名。当前版本只导入当前持仓，不解析交割单。
use encoding_rs::{GB18030, UTF_16BE, UTF_16LE};
use serde::Serialize;
use std::path::Path;

use super::store::Holding;

const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct ParsedHoldings {
    pub rows: Vec<Holding>,
    pub skipped: usize,
    pub source: String,
    pub as_of: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColumnKind {
    Code,
    Name,
    Cost,
    Shares,
    SharesFallback,
}

pub fn parse_holdings_file(path: &Path) -> Result<ParsedHoldings, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("读取持仓文件信息失败：{e}"))?;
    if !meta.is_file() {
        return Err("所选路径不是文件".to_string());
    }
    if meta.len() == 0 {
        return Err("持仓文件为空".to_string());
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!(
            "持仓文件过大（{} 字节），最大支持 {} 字节",
            meta.len(),
            MAX_FILE_BYTES
        ));
    }
    let raw = std::fs::read(path).map_err(|e| format!("读取持仓文件失败：{e}"))?;
    let text = decode_text(&raw)?;
    let source = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("持仓文件")
        .to_string();
    let as_of = modified_date(path)?;
    let parsed = parse_holdings_text(&text, &source, &as_of)?;
    if parsed.rows.is_empty() {
        return Err(format!(
            "未识别到有效持仓行（跳过 {} 行）；请确认文件是当前持仓表，而不是交割单或空表。",
            parsed.skipped
        ));
    }
    Ok(parsed)
}

fn decode_text(raw: &[u8]) -> Result<String, String> {
    if raw.starts_with(&[0xEF, 0xBB, 0xBF]) {
        let text = String::from_utf8_lossy(&raw[3..]).into_owned();
        return Ok(text.trim_start_matches('\u{feff}').to_string());
    }
    if raw.starts_with(&[0xFF, 0xFE]) {
        let (text, _, had_errors) = UTF_16LE.decode(&raw[2..]);
        if had_errors {
            return Err("持仓文件包含无法解码的字符".to_string());
        }
        return Ok(text.trim_start_matches('\u{feff}').to_owned());
    }
    if raw.starts_with(&[0xFE, 0xFF]) {
        let (text, _, had_errors) = UTF_16BE.decode(&raw[2..]);
        if had_errors {
            return Err("持仓文件包含无法解码的字符".to_string());
        }
        return Ok(text.trim_start_matches('\u{feff}').to_owned());
    }
    if raw.starts_with(b"PK\x03\x04") {
        return Err("这是 ZIP 格式的 Excel 文件，当前版本暂不支持；请导出为制表符文本或截图识别。".to_string());
    }
    if raw.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return Err("这是二进制 Excel 文件，当前版本暂不支持；请导出为制表符文本或截图识别。".to_string());
    }
    if let Ok(text) = std::str::from_utf8(raw) {
        return Ok(text.trim_start_matches('\u{feff}').to_string());
    }
    let (text, _, had_errors) = GB18030.decode(raw);
    if had_errors {
        return Err("持仓文件编码无法识别；请用 UTF-8 或 GB18030 导出".to_string());
    }
    Ok(text.trim_start_matches('\u{feff}').to_owned())
}

fn column_kind(header: &str) -> Option<ColumnKind> {
    let key = normalize_header(header);
    if key.contains("证券代码") || key.contains("股票代码") || key == "代码" {
        return Some(ColumnKind::Code);
    }
    if key.contains("证券名称") || key.contains("股票名称") || key == "名称" {
        return Some(ColumnKind::Name);
    }
    if key.contains("摊薄成本价")
        || key.contains("成本价")
        || key.contains("持仓成本")
        || key.contains("成本")
    {
        return Some(ColumnKind::Cost);
    }
    if key.contains("股票余额")
        || key.contains("持仓数量")
        || key.contains("持有数量")
        || key.contains("持股数量")
    {
        return Some(ColumnKind::Shares);
    }
    if key.contains("可用余额") || key.contains("可用数量") {
        return Some(ColumnKind::SharesFallback);
    }
    None
}

fn normalize_header(value: &str) -> String {
    value
        .trim()
        .trim_start_matches('\u{feff}')
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_lowercase()
}

fn normalize_code(value: &str) -> String {
    value
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim()
        .split(['.', '：', ':'])
        .next()
        .unwrap_or("")
        .trim()
        .to_string()
}

fn parse_number(value: &str) -> Option<f64> {
    let cleaned = value
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',' && *c != '，')
        .collect::<String>();
    let negative_parentheses = cleaned.starts_with('(') && cleaned.ends_with(')');
    let body = if negative_parentheses && cleaned.len() >= 2 {
        &cleaned[1..cleaned.len() - 1]
    } else {
        &cleaned[..]
    };
    let parsed = body.parse::<f64>().ok()?;
    Some(if negative_parentheses {
        -parsed.abs()
    } else {
        parsed
    })
}

fn is_summary_row(cells: &[String], code: &str, name: &str) -> bool {
    let joined = format!("{} {} {}", cells.join(" "), code, name);
    ["合计", "总计", "小计"].iter().any(|word| joined.contains(word))
}

fn modified_date(path: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("读取持仓文件信息失败：{e}"))?;
    let modified = meta.modified().map_err(|e| format!("读取文件修改时间失败：{e}"))?;
    let local: chrono::DateTime<chrono::Local> = modified.into();
    Ok(local.format("%Y-%m-%d").to_string())
}

fn parse_holdings_text(
    text: &str,
    source: &str,
    as_of: &str,
) -> Result<ParsedHoldings, String> {
    let rows: Vec<Vec<String>> = text
        .lines()
        .map(|line| {
            let delimiter = if line.contains('\t') {
                '\t'
            } else if line.contains(',') {
                ','
            } else {
                ';'
            };
            line.split(delimiter)
                .map(|cell| cell.trim().trim_matches('"').trim_matches('\'').to_string())
                .collect()
        })
        .collect();

    let mut header_index = None;
    let mut columns = [None; 4];
    for (index, row) in rows.iter().enumerate() {
        let mut found = [None; 5];
        for (col, cell) in row.iter().enumerate() {
            if let Some(kind) = column_kind(cell) {
                let slot = match kind {
                    ColumnKind::Code => 0,
                    ColumnKind::Name => 1,
                    ColumnKind::Cost => 2,
                    ColumnKind::Shares => 3,
                    ColumnKind::SharesFallback => 4,
                };
                if found[slot].is_none() {
                    found[slot] = Some(col);
                }
            }
        }
        // 股票余额/持仓数量优先；没有时才允许用可用余额兜底。
        let shares = found[3].or(found[4]);
        if found[0].is_some() && found[2].is_some() && shares.is_some() {
            header_index = Some(index);
            columns = [found[0], found[1], found[2], shares];
            break;
        }
    }

    let Some(header_index) = header_index else {
        return Err(
            "未识别到持仓表头；请确认包含「代码 / 名称 / 成本价 / 股票余额」等列。".to_string(),
        );
    };

    let mut parsed = Vec::new();
    let mut skipped = 0usize;
    for row in rows.iter().skip(header_index + 1) {
        let cell = |kind: usize| -> String {
            columns[kind]
                .and_then(|index| row.get(index))
                .cloned()
                .unwrap_or_default()
        };
        let code = normalize_code(&cell(0));
        let name = cell(1);
        let cost = parse_number(&cell(2));
        let shares = parse_number(&cell(3));

        if is_summary_row(row, &code, &name)
            || code.is_empty()
            || !code.chars().all(|c| c.is_ascii_digit())
            || code.len() != 6
        {
            skipped += 1;
            continue;
        }
        let (Some(cost), Some(shares)) = (cost, shares) else {
            skipped += 1;
            continue;
        };
        if !cost.is_finite() || !shares.is_finite() || shares <= 0.0 {
            skipped += 1;
            continue;
        }
        parsed.push(Holding {
            code,
            name: name.trim().to_string(),
            cost,
            shares,
            source: Some(source.to_string()),
            as_of: Some(as_of.to_string()),
        });
    }

    Ok(ParsedHoldings {
        rows: parsed,
        skipped,
        source: source.to_string(),
        as_of: as_of.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use encoding_rs::GB18030;

    fn parse(text: &str) -> ParsedHoldings {
        parse_holdings_text(text, "table.xls", "2026-11-18")
            .expect("示例持仓文本应能解析")
    }

    #[test]
    fn parses_ths_holdings_headers_and_maps_rows() {
        let text = "证券代码\t证券名称\t股票余额\t可用余额\t成本价\t市价\t市值\t盈亏\t仓位占比\t持股天数\n\
                    510300\t沪深300ETF\t1000\t800\t3.900\t4.000\t4,000.00\t100.00\t10%\t1\n\
                    159915\t创业板ETF\t1,200\t1,200\t5.600\t6.000\t7,200.00\t480.00\t18%\t3";
        let parsed = parse(text);
        assert_eq!(parsed.rows.len(), 2);
        assert_eq!(parsed.skipped, 0);
        assert_eq!(parsed.rows[0].code, "510300");
        assert_eq!(parsed.rows[0].name, "沪深300ETF");
        assert_eq!(parsed.rows[0].shares, 1000.0);
        assert_eq!(parsed.rows[1].code, "159915");
        assert_eq!(parsed.rows[1].shares, 1200.0);
        assert_eq!(parsed.rows[0].source.as_deref(), Some("table.xls"));
        assert_eq!(parsed.rows[0].as_of.as_deref(), Some("2026-11-18"));
    }

    #[test]
    fn gb18030_text_is_decoded() {
        let text = "证券代码\t证券名称\t股票余额\t成本价\n159915\t中证500ETF\t1200\t5.600";
        let (encoded, _, _) = GB18030.encode(text);
        let decoded = decode_text(&encoded).expect("GB18030 应能解码");
        let parsed = parse_holdings_text(&decoded, "table.xls", "2026-11-18")
            .expect("GB18030 持仓文本应能解析");
        assert_eq!(parsed.rows.len(), 1);
        assert_eq!(parsed.rows[0].name, "中证500ETF");
    }

    #[test]
    fn skips_summary_zero_and_invalid_rows() {
        let text = "证券代码\t证券名称\t股票余额\t成本价\n\
                    510300\t沪深300ETF\t1000\t3.900\n\
                    159915\t创业板ETF\t0\t5.600\n\
                    \t合计\t1000\t4.000\n\
                    ABC123\t坏代码\t1000\t3.900\n\
                    512880\t证券ETF\t500\t无效成本";
        let parsed = parse(text);
        assert_eq!(parsed.rows.len(), 1);
        assert_eq!(parsed.rows[0].code, "510300");
        assert_eq!(parsed.skipped, 4);
    }

    #[test]
    fn preserves_leading_zero_and_negative_cost() {
        let text = "证券代码\t证券名称\t股票余额\t成本价\n\
                    013210\t某基金\t1000\t-1.250";
        let parsed = parse(text);
        assert_eq!(parsed.rows.len(), 1);
        assert_eq!(parsed.rows[0].code, "013210");
        assert_eq!(parsed.rows[0].cost, -1.25);
    }

    #[test]
    fn uses_available_shares_only_when_needed() {
        let text = "证券代码\t证券名称\t可用余额\t成本价\n\
                    510300\t沪深300ETF\t800\t3.900";
        let parsed = parse(text);
        assert_eq!(parsed.rows.len(), 1);
        assert_eq!(parsed.rows[0].shares, 800.0);
    }

    #[test]
    fn prefers_holding_shares_over_available_shares() {
        let text = "证券代码\t证券名称\t可用余额\t股票余额\t成本价\n\
                    510300\t沪深300ETF\t800\t1000\t3.900";
        let parsed = parse(text);
        assert_eq!(parsed.rows.len(), 1);
        assert_eq!(parsed.rows[0].shares, 1000.0);
    }

    #[test]
    fn rejects_excel_binary_sniffing() {
        let error = decode_text(&[0xD0, 0xCF, 0x11, 0xE0, 0x00]).unwrap_err();
        assert!(error.contains("二进制 Excel"));
        let error = decode_text(b"PK\x03\x04zip").unwrap_err();
        assert!(error.contains("ZIP 格式"));
    }

    #[test]
    fn empty_result_is_rejected_by_file_parser() {
        let parsed = parse_holdings_text("证券代码\t证券名称\t股票余额\t成本价\n", "table.xls", "2026-11-18")
            .expect("解析应成功但无有效行");
        assert!(parsed.rows.is_empty());
    }
}
