//! 持仓文件导入（同花顺等导出的制表符文本 / CSV）。
//!
//! 只信任文件内容，不信任 `.xls` 扩展名：先嗅探二进制格式，再按 UTF-8/UTF-16/GB18030
//! 解码成文本。整个文件先统一确定一个分隔符（\t / , / ;），再按该分隔符做引号感知
//! 切分，避免同一文件的数据行各自猜出不同分隔符、也避免 `"1,000"` 这类带引号
//! 字段被逗号切碎。成本列区分「成本价（单价）」与「成本金额（总价）」：
//! 两者同时出现时用成本价；只出现成本金额时按 金额/份额 换算单价；表头只写「成本」
//! 等含义不明的列名时直接报错提示映射，不做静默猜测。
//!
//! 数据日期（as_of）：只有文件内容里出现明确标注的日期（如「数据日期：2026-11-18」）
//! 才会写入 `as_of`；否则为空（未知）。文件修改时间单独放在 `file_modified` 字段，
//! 只作展示参考，绝不冒充持仓数据截至日期。
use encoding_rs::{GB18030, UTF_16BE, UTF_16LE};
use serde::Serialize;
use std::io::Read;
use std::path::Path;

use super::store::Holding;

const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct ParsedHoldings {
    pub rows: Vec<Holding>,
    pub skipped: usize,
    /// 文件内容里是否找到明确的数据日期（决定合并时是否清除旧 as_of）。
    #[serde(default)]
    pub as_of_known: bool,
    /// 可读的跳过原因（最多 5 条 + 汇总），供导入预览展示。
    #[serde(default)]
    pub skipped_detail: Vec<String>,
    pub source: String,
    /// 持仓数据截至日期（YYYY-MM-DD）。文件内容没有明确日期时为 None（未知）。
    pub as_of: Option<String>,
    /// 文件修改时间（YYYY-MM-DD HH:MM，本地时间）。仅作展示，不是数据日期。
    pub file_modified: Option<String>,
}

/// 文件内可能出现的分隔符；按表头行实际使用哪一个来决定。
const DELIMITERS: [char; 3] = ['\t', ',', ';'];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColumnKind {
    Code,
    Name,
    /// 成本单价：成本价 / 买入成本价 / 摊薄成本价 / 买入均价 等。
    CostPrice,
    /// 成本总额：仅「成本金额」这类明确金额列。
    CostAmount,
    /// 只写了「成本」等无法区分单价/金额的列名。
    AmbiguousCost,
    Shares,
    SharesFallback,
}

fn read_bounded_stream<R: Read>(reader: R, max_bytes: u64) -> Result<Vec<u8>, String> {
    let mut raw = Vec::new();
    reader
        .take(max_bytes + 1)
        .read_to_end(&mut raw)
        .map_err(|e| format!("读取持仓文件失败：{e}"))?;
    if raw.len() as u64 > max_bytes {
        return Err(format!(
            "持仓文件过大（超过 {} 字节），最大支持 {} 字节",
            max_bytes, max_bytes
        ));
    }
    Ok(raw)
}

pub fn parse_holdings_file(path: &Path) -> Result<ParsedHoldings, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("读取持仓文件失败：{e}"))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("读取持仓文件信息失败：{e}"))?;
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
    let raw = read_bounded_stream(file, MAX_FILE_BYTES)?;
    if raw.is_empty() {
        return Err("持仓文件为空".to_string());
    }
    let text = decode_text(&raw)?;
    let source = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("持仓文件")
        .to_string();
    let file_modified = modified_timestamp_from_meta(&meta).ok();
    let as_of = content_date(&text);
    let parsed = parse_holdings_text(&text, &source, as_of.as_deref())?;
    Ok(ParsedHoldings {
        rows: parsed.rows,
        skipped: parsed.skipped,
        as_of_known: as_of.is_some(),
        skipped_detail: parsed.skipped_detail,
        source: parsed.source,
        as_of,
        file_modified,
    })
}

fn decode_text(raw: &[u8]) -> Result<String, String> {
    if raw.starts_with(&[0xEF, 0xBB, 0xBF]) {
        let text = std::str::from_utf8(&raw[3..])
            .map_err(|_| "持仓文件包含无法解码的 UTF-8 字符".to_string())?;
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
    if key.is_empty() {
        return None;
    }
    if key.contains("证券代码") || key.contains("股票代码") || key == "代码" {
        return Some(ColumnKind::Code);
    }
    if key.contains("证券名称") || key.contains("股票名称") || key == "名称" {
        return Some(ColumnKind::Name);
    }
    // 明确金额列（先于单价判断，避免「成本金额」被「成本」泛称吞掉）。
    if key.contains("成本金额") {
        return Some(ColumnKind::CostAmount);
    }
    // 明确单价列：「买入成本价」「摊薄成本价」都以「成本价」结尾，必须是单价。
    if key.contains("成本价") || key.contains("摊薄成本") || key.contains("买入均价") {
        return Some(ColumnKind::CostPrice);
    }
    // 泛称（「买入成本」「持仓成本」「成本」）：无法可靠区分单价/金额，报歧义而不是猜。
    if key.contains("买入成本") || key.contains("持仓成本") || key.contains("成本") {
        return Some(ColumnKind::AmbiguousCost);
    }
    if key.contains("股票余额")
        || key.contains("持仓数量")
        || key.contains("持有数量")
        || key.contains("持股数量")
        || key.contains("持仓份额")
        || key.contains("持有份额")
        || key.contains("基金份额")
    {
        return Some(ColumnKind::Shares);
    }
    if key.contains("可用余额") || key.contains("可用数量") || key.contains("可用份额") {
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

/// 文件修改时间（本地时区），仅供 `file_modified` 展示，不进入 as_of。
fn modified_timestamp_from_meta(meta: &std::fs::Metadata) -> Result<String, String> {
    let modified = meta.modified().map_err(|e| format!("读取文件修改时间失败：{e}"))?;
    let local: chrono::DateTime<chrono::Local> = modified.into();
    Ok(local.format("%Y-%m-%d %H:%M").to_string())
}

/// 从文件内容里提取「明确标注」的快照日期。只认快照类标签：
/// 数据日期 / 截至 / 快照日期 / 持仓日期。首次买入日期、成交日期等
/// 交易日期不是快照日期，不能写入 as_of（B1 反例）。
/// 候选必须通过真实日历校验（parse_ymd）；所有切片都在字符边界上。
fn content_date(text: &str) -> Option<String> {
    const LABELS: [&str; 4] = ["数据日期", "截至", "快照日期", "持仓日期"];
    for line in text.lines().take(30) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((label_pos, label)) = LABELS
            .iter()
            .filter_map(|label| trimmed.find(label).map(|p| (p, *label)))
            .min_by_key(|(p, _)| *p)
        else {
            continue;
        };
        // 日期必须与标签相邻：只允许分隔符/空白，遇到“未知”或其他文字立即放弃，
        // 不能越过后续「首次买入日期」再取一个日期。
        let after = &trimmed[label_pos + label.len()..];
        let after = after.trim_start_matches(|c: char| {
            c.is_whitespace() || matches!(c, ':' | '：' | ',' | '，' | ';' | '；' | '=' | '\t')
        });
        if after.is_empty() || after.starts_with("未知") || after.starts_with("未提供") || after.starts_with("未披露") {
            continue;
        }
        // 日期必须紧邻标签：只接受以 8 位数字或 YYYY-MM-DD 开头的内容，
        // 不能从“未披露，首次买入日期：20260120”里扫出后面的日期。
        let bytes = after.as_bytes();
        let starts_iso = bytes.len() >= 10 && bytes.get(4) == Some(&b'-');
        let starts_8 = bytes.len() >= 8 && bytes[..8].iter().all(|b| b.is_ascii_digit());
        // 短横线形状但长度不足/日历非法：直接未知，不能继续扫后面的标签。
        if !starts_iso && !starts_8 {
            if bytes.len() >= 5 && bytes.get(4) == Some(&b'-') { return None; }
            continue;
        }
        // 8 位日期必须是完整 token，202611180 不得截成 2026-11-18。
        if starts_8 && bytes.len() > 8 && bytes[8].is_ascii_digit() { return None; }
        // 只解析紧邻标签的前 8/10 个字符，禁止 parse_ymd 从后面“首次买入日期”里扫出日期。
        if starts_iso {
            if !after.is_char_boundary(10) { return None; }
            // ISO 日期后必须是非数字边界：2026-11-180 不得截成 2026-11-18。
            if bytes.len() > 10 && bytes[10].is_ascii_digit() { return None; }
            let tail = &after[10..];
            if tail.starts_with('T') || tail.starts_with(' ') {
                // 只接受完整时间戳；Tgarbage / 半截时间一律未知。
                for fmt in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S"] {
                    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(after, fmt) {
                        return Some(dt.date().format("%Y-%m-%d").to_string());
                    }
                }
                return None;
            }
        }
        let date_head = if starts_8 { &after[..8] } else { &after[..10] };
        if let Some(d) = crate::core::valuation::parse_ymd(date_head) {
            return Some(d.format("%Y-%m-%d").to_string());
        }
        if starts_8 {
            return None;
        }
        // ISO 日期可带中文尾注，但 T/空格 开头的时间后缀必须完整。
        let bytes = after.as_bytes();
        if bytes.len() >= 10 && after.is_char_boundary(10) {
            let rest = &after[10..];
            let time_like = rest.starts_with('T') || rest.starts_with(' ');
            if !time_like {
                if let Ok(d) = chrono::NaiveDate::parse_from_str(&after[..10], "%Y-%m-%d") {
                    return Some(d.format("%Y-%m-%d").to_string());
                }
            }
        }
        // 日期形状开头但完全无效：未知，不得继续扫后续标签。
        return None;
    }
    None
}

/// 引号感知切分：`"` 包裹的字段里可以出现分隔符，`""` 表示字面引号。
/// 不依赖 csv crate：导入文件只有 tab/逗号/分号三种分隔符，手工解析足够且零依赖。
fn split_delimited(line: &str, delim: char) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    current.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                current.push(c);
            }
        } else if c == '"' {
            in_quotes = true;
        } else if c == delim {
            fields.push(std::mem::take(&mut current));
        } else {
            current.push(c);
        }
    }
    fields.push(current);
    fields
}

/// 一行表头在给定分隔符下能否映射出完整列；返回列映射。
struct ColumnMap {
    code: Option<usize>,
    name: Option<usize>,
    price: Option<usize>,
    amount: Option<usize>,
    shares: Option<usize>,
}

/// 表头列扫描结果（含歧义列，用于报错提示）。
struct HeaderScan {
    map: ColumnMap,
    ambiguous: Option<(usize, String)>,
}

fn scan_header_row(cells: &[String]) -> HeaderScan {
    let mut map = ColumnMap {
        code: None,
        name: None,
        price: None,
        amount: None,
        shares: None,
    };
    let mut fallback: Option<usize> = None;
    let mut ambiguous: Option<(usize, String)> = None;
    let mut thin_price: Option<usize> = None; // 成本价 / 买入均价
    let mut diluted_price: Option<usize> = None; // 摊薄成本价（优先）
    for (col, cell) in cells.iter().enumerate() {
        match column_kind(cell) {
            Some(ColumnKind::Code) if map.code.is_none() => map.code = Some(col),
            Some(ColumnKind::Name) if map.name.is_none() => map.name = Some(col),
            Some(ColumnKind::CostPrice) => {
                let key = normalize_header(cell);
                if key.contains("摊薄") {
                    if diluted_price.is_none() {
                        diluted_price = Some(col);
                    }
                } else if thin_price.is_none() {
                    thin_price = Some(col);
                }
            }
            Some(ColumnKind::CostAmount) if map.amount.is_none() => map.amount = Some(col),
            Some(ColumnKind::AmbiguousCost) if ambiguous.is_none() => {
                ambiguous = Some((col, cell.trim().to_string()));
            }
            Some(ColumnKind::Shares) if map.shares.is_none() => map.shares = Some(col),
            Some(ColumnKind::SharesFallback) if fallback.is_none() => fallback = Some(col),
            _ => {}
        }
    }
    // 股票余额/持仓数量优先；没有时才允许用可用余额兜底。
    map.shares = map.shares.or(fallback);
    // 摊薄成本价 > 成本价/买入均价；只取一列。
    map.price = diluted_price.or(thin_price);
    HeaderScan { map, ambiguous }
}

fn parse_holdings_text(
    text: &str,
    source: &str,
    as_of: Option<&str>,
) -> Result<ParsedHoldings, String> {
    // 保留原始行号（含空行），坏行提示才能对上用户看到的行。
    let lines: Vec<(usize, &str)> = text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .collect();
    if lines.is_empty() {
        return Err("持仓文件没有有效内容".to_string());
    }

    // ---------- 1. 定位表头行并确定全文件唯一的分隔符 ----------
    let mut header_index = None;
    let mut delimiter = '\t';
    let mut header_cells: Vec<String> = Vec::new();
    let mut header_scan: Option<HeaderScan> = None;

    'outer: for (index, (_, line)) in lines.iter().enumerate() {
        for delim in DELIMITERS {
            let cells = split_delimited(line, delim);
            let scan = scan_header_row(&cells);
            if scan.map.code.is_some() && scan.map.shares.is_some() {
                let cost_ready = scan.map.price.is_some() || scan.map.amount.is_some();
                if cost_ready {
                    header_index = Some(index);
                    delimiter = delim;
                    header_cells = cells;
                    header_scan = Some(scan);
                    break 'outer;
                }
                // 有代码和数量但成本列歧义：先记住这个候选，继续找更好的表头；
                // 整个文件找不到明确成本列时再用它报错。
                if header_scan.is_none() {
                    header_index = Some(index);
                    delimiter = delim;
                    header_cells = cells.clone();
                    header_scan = Some(scan);
                }
            }
        }
    }

    let Some(header_index) = header_index else {
        return Err(
            "未识别到持仓表头；请确认包含「代码 / 名称 / 成本价 / 股票余额」等列。".to_string(),
        );
    };
    let scan = header_scan.expect("header_scan 已在上方赋值");

    // 成本列歧义必须报错，不能静默猜测。
    if scan.map.price.is_none() && scan.map.amount.is_none() {
        if let Some((col, name)) = scan.ambiguous {
            return Err(format!(
                "表头第 {} 列「{}」无法区分是成本单价还是成本金额；请用券商软件导出包含「成本价」（或「摊薄成本价」/「成本金额」）的持仓表后再导入。",
                col + 1,
                name
            ));
        }
        return Err(
            "未识别到成本列；请确认导出的持仓表包含「成本价 / 摊薄成本价 / 成本金额」列。"
                .to_string(),
        );
    }
    let using_amount = scan.map.price.is_none();
    let as_of = as_of.filter(|d| !d.trim().is_empty()).map(|d| d.to_string());

    // ---------- 2. 用同一个分隔符解析数据行 ----------
    let mut parsed = Vec::new();
    let mut skipped = 0usize;
    let mut skip_detail: Vec<String> = Vec::new();
    let header_cols = header_cells.len();
    let push_skip = |skipped: &mut usize, detail: &mut Vec<String>, reason: String| {
        *skipped += 1;
        if detail.len() < 5 {
            detail.push(reason);
        } else if detail.len() == 5 {
            detail.push("……其余跳过原因已省略".to_string());
        }
    };

    for (line_no, line) in lines.iter().skip(header_index + 1) {
        let row_no = line_no + 1;
        // 引号未闭合（引号数为奇数）：该行不是合法分隔记录，按坏行剔除并说明。
        if line.matches('"').count() % 2 == 1 {
            push_skip(
                &mut skipped,
                &mut skip_detail,
                format!("第 {row_no} 行：引号未闭合，无法按分隔符解析"),
            );
            continue;
        }
        let cells = split_delimited(line, delimiter);
        if cells.len() != header_cols {
            let got = cells.len();
            push_skip(
                &mut skipped,
                &mut skip_detail,
                format!("第 {row_no} 行：{got} 列，与表头 {header_cols} 列不符"),
            );
            continue;
        }
        let cell = |map_col: Option<usize>| -> String {
            map_col
                .and_then(|index| cells.get(index))
                .cloned()
                .unwrap_or_default()
        };
        let raw_code = cell(scan.map.code);
        let code = normalize_code(&raw_code);
        let name = cell(scan.map.name);
        let shares_raw = cell(scan.map.shares);
        let shares = parse_number(&shares_raw);

        if is_summary_row(&cells, &code, &name) {
            push_skip(&mut skipped, &mut skip_detail, format!("第 {row_no} 行：合计行"));
            continue;
        }
        if code.is_empty() {
            push_skip(&mut skipped, &mut skip_detail, format!("第 {row_no} 行：代码为空"));
            continue;
        }
        if !code.chars().all(|c| c.is_ascii_digit()) || code.len() != 6 {
            push_skip(
                &mut skipped,
                &mut skip_detail,
                format!("第 {row_no} 行：代码「{code}」不是 6 位数字"),
            );
            continue;
        }
        let Some(shares) = shares else {
            push_skip(
                &mut skipped,
                &mut skip_detail,
                format!("第 {row_no} 行：份额「{shares_raw}」不是数字"),
            );
            continue;
        };
        if !shares.is_finite() || shares <= 0.0 {
            push_skip(
                &mut skipped,
                &mut skip_detail,
                format!("第 {row_no} 行：份额无效（{shares_raw}）"),
            );
            continue;
        }

        // 成本：单价列优先；只有成本金额时按 金额/份额 换算单价。
        let cost = if using_amount {
            let amount_raw = cell(scan.map.amount);
            let amount = parse_number(&amount_raw);
            match amount {
                Some(amount) if amount.is_finite() && shares > 0.0 => {
                    let unit = amount / shares;
                    if unit.is_finite() {
                        Some(unit)
                    } else {
                        push_skip(
                            &mut skipped,
                            &mut skip_detail,
                            format!("第 {row_no} 行：成本金额「{amount_raw}」换算单价溢出"),
                        );
                        continue;
                    }
                }
                Some(_) => {
                    push_skip(
                        &mut skipped,
                        &mut skip_detail,
                        format!("第 {row_no} 行：成本金额「{amount_raw}」无效"),
                    );
                    continue;
                }
                None => {
                    push_skip(
                        &mut skipped,
                        &mut skip_detail,
                        format!("第 {row_no} 行：成本金额缺失"),
                    );
                    continue;
                }
            }
        } else {
            let price_raw = cell(scan.map.price);
            match parse_number(&price_raw) {
                Some(price) if price.is_finite() => Some(price),
                _ => {
                    push_skip(
                        &mut skipped,
                        &mut skip_detail,
                        format!("第 {row_no} 行：成本价「{price_raw}」无效"),
                    );
                    continue;
                }
            }
        };
        let Some(cost) = cost else {
            push_skip(&mut skipped, &mut skip_detail, format!("第 {row_no} 行：成本无效"));
            continue;
        };

        parsed.push(Holding {
            code,
            name: name.trim().to_string(),
            cost,
            shares,
            source: Some(source.to_string()),
            as_of: as_of.clone(),
        });
    }

    Ok(ParsedHoldings {
        rows: parsed,
        skipped,
        as_of_known: as_of.is_some(),
        skipped_detail: skip_detail,
        source: source.to_string(),
        as_of,
        file_modified: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use encoding_rs::GB18030;

    fn parse(text: &str) -> ParsedHoldings {
        parse_holdings_text(text, "table.xls", None).expect("示例持仓文本应能解析")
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
        assert_eq!(parsed.rows[0].as_of, None);
    }

    /// 反例1：CSV 引号里的千分位数字必须解析为 1000 / 3.9，而不是 1 / 0。
    #[test]
    fn quoted_thousands_survive_csv_split() {
        let text = "证券代码,证券名称,股票余额,成本价\n510300,沪深300ETF,\"1,000\",3.900";
        let parsed = parse(text);
        assert_eq!(parsed.rows.len(), 1);
        assert_eq!(parsed.rows[0].shares, 1000.0);
        assert_eq!(parsed.rows[0].cost, 3.9);
    }

    /// 反例1 变体：名称里带引号转义与逗号。
    #[test]
    fn csv_escapes_and_comma_names() {
        let text = "证券代码,证券名称,股票余额,成本价\n159915,\"创业板\"\"50\",800,2.500\n510300,\"华安,黄金ETF\",400,5.100";
        let parsed = parse(text);
        assert_eq!(parsed.rows.len(), 2);
        assert_eq!(parsed.rows[0].name, "创业板\"50");
        assert_eq!(parsed.rows[0].shares, 800.0);
        assert_eq!(parsed.rows[1].name, "华安,黄金ETF");
        assert_eq!(parsed.rows[1].cost, 5.1);
    }

    /// 反例2：同时出现成本金额与成本价时，必须取成本价（3.9），不能拿 3900。
    #[test]
    fn cost_price_wins_over_cost_amount() {
        let text = "证券代码\t证券名称\t股票余额\t成本金额\t成本价\n510300\tETF\t1000\t3900\t3.9";
        let parsed = parse(text);
        assert_eq!(parsed.rows.len(), 1);
        assert_eq!(parsed.rows[0].cost, 3.9);
    }

    /// 只有成本金额：按 金额/份额 换算单价（金额含费用时的摊薄成本口径）。
    #[test]
    fn amount_column_derives_unit_cost() {
        let text = "证券代码\t证券名称\t股票余额\t成本金额\n510300\tETF\t1000\t3900\n159915\t创业板\t500\t2,650.00";
        let parsed = parse(text);
        assert_eq!(parsed.rows.len(), 2);
        assert_eq!(parsed.rows[0].cost, 3.9);
        assert!((parsed.rows[1].cost - 5.3).abs() < 1e-9);
    }

    /// A1 反例：`买入成本价` 是单价（此前被「买入成本」泛称抢先判成金额）。
    #[test]
    fn buy_cost_price_is_unit_price() {
        let text = "证券代码	证券名称	股票余额	买入成本价
510300	ETF	\"1,000\"	3.900";
        let parsed = parse(text);
        assert_eq!(parsed.rows.len(), 1);
        assert_eq!(parsed.rows[0].shares, 1000.0, "份额 1,000 → 1000");
        assert_eq!(parsed.rows[0].cost, 3.9, "买入成本价=3.900 → 单价 3.9");
    }

    /// A1 反例：金额列放在单价列之前，结果不受列序影响（仍取单价）。
    #[test]
    fn amount_column_before_price_column_still_prefers_price() {
        let text = "证券代码	证券名称	成本金额	股票余额	成本价
510300	ETF	3900	1000	3.900";
        let parsed = parse(text);
        assert_eq!(parsed.rows.len(), 1);
        assert_eq!(parsed.rows[0].cost, 3.9, "单价优先，与列序无关");
    }

    /// A1 反例：裸「买入成本」是泛称 → 歧义报错，不静默猜。
    #[test]
    fn bare_buy_cost_header_is_ambiguous() {
        let text = "证券代码	证券名称	股票余额	买入成本
510300	ETF	1000	3.900";
        let err = parse_holdings_text(text, "table.xls", None).unwrap_err();
        assert!(err.contains("买入成本"), "错误应指向该列：{err}");
        assert!(err.contains("无法区分") || err.contains("歧义"), "{err}");
    }

    /// A1 反例：引号未闭合的行 → 坏行剔除并说明，不入库。
    #[test]
    fn unclosed_quote_row_is_skipped_with_reason() {
        let text = "证券代码	证券名称	股票余额	成本价
510300,沪深300ETF,\"1,000,3.900
510500	ETF	800	6.300";
        let parsed = parse(text);
        assert_eq!(parsed.rows.len(), 1, "只有 510500 正常入库");
        assert_eq!(parsed.rows[0].code, "510500");
        assert!(parsed
            .skipped_detail
            .iter()
            .any(|d| d.contains("引号未闭合")), "{:?}", parsed.skipped_detail);
    }

    /// B1：`数据日期：20261118导出` 能识别有效日期，不中止导入。
    #[test]
    fn content_date_recovers_date_with_trailing_text() {
        assert_eq!(
            content_date("数据日期：20261118导出
证券代码	证券名称"),
            Some("2026-11-18".to_string())
        );
        assert_eq!(
            content_date("截至2026-11-18中"),
            Some("2026-11-18".to_string())
        );
        // 真日历校验：非法日期不产出
        assert_eq!(content_date("日期：2026-02-31"), None);
        assert_eq!(content_date("日期：2026-13-01"), None);
    }

    /// 表头只写「成本」：含义不明，必须报错提示映射，不能静默猜。
    #[test]
    fn ambiguous_cost_header_is_rejected() {
        let text = "证券代码\t证券名称\t股票余额\t成本\n510300\tETF\t1000\t3900";
        let err = parse_holdings_text(text, "table.xls", None).unwrap_err();
        assert!(err.contains("成本"), "错误应指向成本列：{err}");
        assert!(err.contains("第 4 列"), "错误应给出列位置：{err}");
    }

    /// 分号文件 + 千分位 + 逗号名称（引号包裹）。
    #[test]
    fn semicolon_file_with_thousands_and_quoted_name() {
        let text = "证券代码;证券名称;股票余额;成本价\n510300;\"沪深300,ETF\";\"1,000\";3.900";
        let parsed = parse(text);
        assert_eq!(parsed.rows.len(), 1);
        assert_eq!(parsed.rows[0].name, "沪深300,ETF");
        assert_eq!(parsed.rows[0].shares, 1000.0);
        assert_eq!(parsed.rows[0].cost, 3.9);
    }

    /// 同一文件不允许数据行各自换分隔符：表头是逗号，数据行里出现分号也不切换。
    #[test]
    fn delimiter_is_fixed_by_header_not_per_row() {
        let text = "证券代码,证券名称,股票余额,成本价\n510300,沪深300ETF,1000,3.900\n159915;创业板ETF;800;2.500";
        let parsed = parse(text);
        assert_eq!(parsed.rows.len(), 1);
        assert_eq!(parsed.skipped, 1);
        assert!(
            parsed.skipped_detail.iter().any(|d| d.contains("列")),
            "坏行原因应说明列数问题：{:?}",
            parsed.skipped_detail
        );
    }

    /// GB18030 编码仍可解码。
    #[test]
    fn gb18030_text_is_decoded() {
        let text = "证券代码\t证券名称\t股票余额\t成本价\n159915\t中证500ETF\t1200\t5.600";
        let (encoded, _, _) = GB18030.encode(text);
        let decoded = decode_text(&encoded).expect("GB18030 应能解码");
        let parsed = parse_holdings_text(&decoded, "table.xls", None).expect("应能解析");
        assert_eq!(parsed.rows.len(), 1);
        assert_eq!(parsed.rows[0].name, "中证500ETF");
    }

    /// UTF-16LE BOM 与 UTF-8 BOM。
    #[test]
    fn utf16_and_bom_text_is_decoded() {
        let text = "证券代码\t证券名称\t股票余额\t成本价\n159915\t中证500ETF\t1200\t5.600";
        let mut le = vec![0xFF, 0xFE];
        for unit in text.encode_utf16() {
            le.extend_from_slice(&unit.to_le_bytes());
        }
        let decoded = decode_text(&le).expect("UTF-16LE 应能解码");
        let parsed = parse_holdings_text(&decoded, "table.xls", None).expect("应能解析");
        assert_eq!(parsed.rows[0].shares, 1200.0);

        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice(text.as_bytes());
        let parsed2 = parse_holdings_text(&decode_text(&bom).unwrap(), "t.xls", None).unwrap();
        assert_eq!(parsed2.rows[0].cost, 5.6);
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
        assert_eq!(parsed.skipped, 4);
    }

    /// 股票余额与可用余额同时存在：优先股票余额。
    #[test]
    fn prefers_holding_shares_over_available_shares() {
        let text = "证券代码\t证券名称\t可用余额\t股票余额\t成本价\n\
                    510300\t沪深300ETF\t800\t1000\t3.900";
        let parsed = parse(text);
        assert_eq!(parsed.rows.len(), 1);
        assert_eq!(parsed.rows[0].shares, 1000.0);
    }

    /// 只有可用余额时兜底。
    #[test]
    fn uses_available_shares_only_when_needed() {
        let text = "证券代码\t证券名称\t可用余额\t成本价\n\
                    510300\t沪深300ETF\t800\t3.900";
        let parsed = parse(text);
        assert_eq!(parsed.rows.len(), 1);
        assert_eq!(parsed.rows[0].shares, 800.0);
    }

    /// 前导零与负摊薄成本。
    #[test]
    fn preserves_leading_zero_and_negative_cost() {
        let text = "证券代码\t证券名称\t股票余额\t成本价\n\
                    013210\t某基金\t1000\t-1.250";
        let parsed = parse(text);
        assert_eq!(parsed.rows.len(), 1);
        assert_eq!(parsed.rows[0].code, "013210");
        assert_eq!(parsed.rows[0].cost, -1.25);
    }

    /// 非有限数值（inf/nan 文本）按无效行处理。
    #[test]
    fn rejects_non_finite_numbers() {
        let text = "证券代码\t证券名称\t股票余额\t成本价\n510300\tETF\tinf\t3.9\n510500\tETF2\t1000\tnan";
        let parsed = parse(text);
        assert_eq!(parsed.rows.len(), 0);
        assert_eq!(parsed.skipped, 2);
    }

    #[test]
    fn rejects_excel_binary_sniffing() {
        let error = decode_text(&[0xD0, 0xCF, 0x11, 0xE0, 0x00]).unwrap_err();
        assert!(error.contains("二进制 Excel"));
        let error = decode_text(b"PK\x03\x04zip").unwrap_err();
        assert!(error.contains("ZIP 格式"));
    }

    /// 空表：解析成功但无有效行（上层转成可读错误）。
    #[test]
    fn empty_result_is_reported_with_skip_reasons() {
        let parsed =
            parse_holdings_text("证券代码\t证券名称\t股票余额\t成本价\n", "table.xls", None)
                .expect("解析应成功但无有效行");
        assert!(parsed.rows.is_empty());
    }

    /// 文件内容里带明确「数据日期」标注时才会写入 as_of；否则为 None。
    #[test]
    fn content_date_only_from_explicit_label() {
        assert_eq!(
            content_date("持仓导出\n数据日期：2026-11-18\n证券代码\t证券名称"),
            Some("2026-11-18".to_string())
        );
        assert_eq!(content_date("证券代码\t证券名称\t股票余额\t成本价\n510300\tETF\t1000\t3.9"), None);
        assert_eq!(
            content_date("截至 20261118"),
            Some("2026-11-18".to_string())
        );
        // 无标注的普通数字行不能当日期。
        assert_eq!(content_date("510300\t3.900\t20261118"), None);
        assert_eq!(
            content_date("数据日期,未知,首次买入日期,2026-01-20"),
            None,
            "未知数据日期不能借后面的买入日期"
        );
        assert_eq!(
            content_date("数据日期：未披露，首次买入日期：20260120"),
            None,
            "未披露数据日期不能借后面的买入日期"
        );
        assert_eq!(
            content_date("数据日期：99999999，首次买入日期：20260120"),
            None,
            "无效日期形状不能借后面的买入日期"
        );

        assert_eq!(content_date("数据日期：2026-1-1中"), None);
        assert_eq!(content_date("数据日期：2026-11-中"), None);
        assert_eq!(content_date("数据日期：202611180"), None);
        assert_eq!(content_date("数据日期：2026-11-180"), None);
        assert_eq!(content_date("数据日期：2026-11-18Tgarbage"), None);
        assert_eq!(content_date("数据日期：2026-02-31"), None);
        assert_eq!(content_date("数据日期：2026-11-18 12:30:00"), Some("2026-11-18".to_string()));
        assert_eq!(content_date("数据日期：20261118导出"), Some("2026-11-18".to_string()));

    }

    #[test]
    fn decode_text_rejects_invalid_utf8_with_bom() {
        let bad = [0xEF, 0xBB, 0xBF, 0xFF, 0xFE, b'a'];
        let err = decode_text(&bad).expect_err("UTF-8 BOM 后出现非法字节序列必须拒绝");
        assert!(err.contains("UTF-8"), "{err}");
    }

    #[test]
    fn parse_holdings_file_and_bounded_reader_reject_oversized_input() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("holdings-limit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let big = dir.join("oversized.csv");
        let file = std::fs::File::create(&big).unwrap();
        file.set_len(MAX_FILE_BYTES + 1).unwrap();

        let err = parse_holdings_file(&big).expect_err("超过 MAX_FILE_BYTES 的文件必须拒绝");
        assert!(err.contains("过大"), "{err}");

        let stream_err = read_bounded_stream(std::io::repeat(b'a'), 1024)
            .expect_err("流式读取超过上限时必须在有界读取后拒绝");
        assert!(stream_err.contains("过大"), "{stream_err}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn amount_over_subnormal_shares_is_skipped_instead_of_infinite_cost() {
        let csv = "证券代码,证券名称,持仓数量,成本金额\n510300,沪深300ETF,1e-320,1e100\n510500,中证500ETF,1000,5000\n";
        let res = parse_holdings_text(csv, "subnormal.csv", None).unwrap();
        assert_eq!(res.rows.len(), 1);
        assert_eq!(res.rows[0].code, "510500");
        assert_eq!(res.skipped, 1);
        assert!(res.skipped_detail.iter().any(|s| s.contains("溢出")), "{:?}", res.skipped_detail);
    }
}
