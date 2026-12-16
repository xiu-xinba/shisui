#![allow(dead_code)]
//! 1.6.0 沪深300研究数据层：PIT 成分/权重、SSE 份额与估算、MA200 广度、公告元数据与只读证据。
//! 规则：缺失/未覆盖一律显式 missing/partial，不用当前快照回填历史，不猜测份额/净值/披露日。
use crate::core::data::{normalize_date, now_cst};
use crate::core::db::{
    valid_iso_date, EtfShareDailyRow, ShisuiDb, ResearchIndexConstituent, ResearchIndexWeight,
};
use std::collections::BTreeMap;
use crate::core::source_registry::DatasetId;
use calamine::Reader;
use serde::{Deserialize, Serialize};
use std::io::Cursor;

pub const HS300_CODE: &str = "000300";
pub const BREADTH_METHOD_VERSION: &str = "hs300-ma200-v1";
pub const BREADTH_MA_WINDOW: usize = 200;
/// 已登记且经本次 SSE 探测确认可用的沪市 HS300 ETF；深市 159919 因官方接口不可用保持 missing。
pub const DEFAULT_FUND_CODES: &[&str] = &["510300"];
pub const FLOW_NOTE: &str = "份额变动估算，非官方净流入；仅相邻交易日、份额与当日单位净值均可用且无拆分/合并标记时计算；null 表示缺失";
pub const CSINDEX_CONS_URL: &str = "https://oss-ch.csindex.com.cn/static/html/csindex/public/uploads/file/autofile/cons/{code}cons.xls";
pub const CSINDEX_WEIGHT_URL: &str = "https://oss-ch.csindex.com.cn/static/html/csindex/public/uploads/file/autofile/closeweight/{code}closeweight.xls";
pub const SSE_ETF_SHARE_URL: &str = "https://query.sse.com.cn/commonQuery.do?isPagination=true&sqlId=COMMON_SSE_ZQPZ_ETFZL_ETFJBXX_JJGM_MOREN_L&SEC_CODE={code}&pageHelp.pageSize=30";
pub const SSE_REFERER: &str = "https://www.sse.com.cn/";
pub const EASTMONEY_KLINE_URL: &str = "https://push2his.eastmoney.com/api/qt/stock/kline/get?secid={secid}&fields1=f1,f2,f3,f4,f5,f6&fields2=f51,f52,f53,f54,f55,f56,f57&klt=101&fqt=1&end=20500101&lmt={datalen}";
pub const CNINFO_QUERY_URL: &str = "https://www.cninfo.com.cn/new/hisAnnouncement/query";
pub const CNINFO_REFERER: &str = "https://www.cninfo.com.cn/new/commonUrl?url=disclosure/list/notice";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SourceSyncOutcome {
    pub source: String,
    pub dataset: String,
    pub ok: bool,
    pub rows: usize,
    pub as_of: Option<String>,
    pub status: String,
    pub error: Option<String>,
}

fn fetched_at_now() -> String {
    now_cst().format("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

fn cell_text(cell: &calamine::Data) -> String {
    match cell {
        calamine::Data::String(s) => s.trim().to_string(),
        calamine::Data::Float(f) if f.is_finite() && (f.fract() == 0.0) && f.abs() < 1e15 => format!("{f:.0}"),
        calamine::Data::Float(f) if f.is_finite() => format!("{f}"),
        calamine::Data::Int(i) => i.to_string(),
        calamine::Data::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

fn parse_yyyymmdd_date(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() { return None; }
    let digits: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() == 8 && !t.contains('-') {
        return chrono::NaiveDate::parse_from_str(&digits, "%Y%m%d").ok().map(|d| d.format("%Y-%m-%d").to_string());
    }
    if valid_iso_date(t) { return Some(t.to_string()); }
    if digits.len() >= 8 {
        let head = &digits[..8];
        return chrono::NaiveDate::parse_from_str(head, "%Y%m%d").ok().map(|d| d.format("%Y-%m-%d").to_string());
    }
    None
}

fn normalize_code_cell(raw: &str) -> Option<String> {
    let t = raw.trim().trim_matches('"').trim_matches('\'');
    let digits: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() || digits.len() > 6 { return None; }
    if digits.len() < 6 { return Some(format!("{digits:0>6}")); }
    Some(digits)
}

fn find_header<'a>(range: &'a calamine::Range<calamine::Data>) -> Option<(usize, &'a [calamine::Data])> {
    for (idx, row) in range.rows().take(25).enumerate() {
        let joined = row.iter().map(cell_text).collect::<Vec<_>>().join("|").to_lowercase();
        if joined.contains("成份券代码") || joined.contains("成分券代码") || joined.contains("constituent code") || joined.contains("证券代码") {
            return Some((idx, row));
        }
    }
    None
}

fn header_col(headers: &[calamine::Data], needles: &[&str]) -> Option<usize> {
    headers.iter().position(|c| {
        let t = cell_text(c).to_lowercase();
        needles.iter().any(|n| t.contains(n))
    })
}

pub struct CsindexConsSnapshot {
    pub snapshot_date: Option<String>,
    pub rows: Vec<ResearchIndexConstituent>,
}

pub struct CsindexWeightSnapshot {
    pub weight_as_of: Option<String>,
    pub rows: Vec<ResearchIndexWeight>,
}

/// 解析 CSIndex 当前成分 .xls（按表头中文/英文列名定位，不依赖固定列序号）。
/// 仅当前快照：effective_from = observed_as_of = 文件样本日期；绝不伪造历史生效区间。
pub fn parse_csindex_cons_xls(index_code: &str, bytes: &[u8]) -> Result<CsindexConsSnapshot, String> {
    if index_code.trim().is_empty() || !index_code.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("CSINDEX_INVALID_INDEX_CODE".to_string());
    }
    let mut wb = calamine::open_workbook_auto_from_rs(Cursor::new(bytes.to_vec()))
        .map_err(|e| format!("CSINDEX_XLS_PARSE_FAILED: {e}"))?;
    let range = wb.worksheet_range_at(0).ok_or_else(|| "CSINDEX_XLS_NO_SHEET".to_string())?
        .map_err(|e| format!("CSINDEX_XLS_READ_FAILED: {e}"))?;
    let (hdr_idx, headers) = find_header(&range).ok_or_else(|| "CSINDEX_XLS_SCHEMA_CHANGED: 缺少成份券代码表头".to_string())?;
    let code_idx = header_col(headers, &["成份券代码", "成分券代码", "constituent code", "证券代码"]).ok_or_else(|| "CSINDEX_XLS_SCHEMA_CHANGED: code".to_string())?;
    let date_idx = header_col(headers, &["日期", "date", "样本日期"]);
    let fetched_at = fetched_at_now();
    let mut rows = Vec::new();
    for row in range.rows().skip(hdr_idx + 1) {
        let Some(code_cell) = row.get(code_idx) else { continue; };
        let code_raw = cell_text(code_cell);
        let Some(con_code) = normalize_code_cell(&code_raw) else { continue; };
        let row_date = date_idx.and_then(|i| row.get(i)).and_then(|c| parse_yyyymmdd_date(&cell_text(c)));
        let snapshot_date = row_date.ok_or_else(|| "CSINDEX_XLS_DATE_MISSING".to_string())?;
        if snapshot_date.len() != 10 || !valid_iso_date(&snapshot_date) {
            return Err("CSINDEX_XLS_DATE_INVALID".to_string());
        }
        rows.push(ResearchIndexConstituent {
            index_code: index_code.trim().to_string(),
            con_code,
            effective_from: snapshot_date.clone(),
            effective_to: None,
            announced_at: None,
            observed_as_of: snapshot_date.clone(),
            source: "csindex_official".to_string(),
            fetched_at: fetched_at.clone(),
        });
    }
    if rows.is_empty() { return Err("CSINDEX_XLS_EMPTY: 成份表无有效行".to_string()); }
    let mut dates: Vec<String> = rows.iter().map(|r| r.observed_as_of.clone()).collect();
    dates.sort();
    dates.dedup();
    let snapshot_date = dates.last().cloned();
    Ok(CsindexConsSnapshot { snapshot_date, rows })
}

/// 解析 CSIndex 权重快照 .xls；权重缺失存 None，不填 0；weight_as_of 来自文件日期。
pub fn parse_csindex_weight_xls(index_code: &str, bytes: &[u8], fallback_date: Option<&str>) -> Result<CsindexWeightSnapshot, String> {
    if index_code.trim().is_empty() || !index_code.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("CSINDEX_INVALID_INDEX_CODE".to_string());
    }
    let mut wb = calamine::open_workbook_auto_from_rs(Cursor::new(bytes.to_vec()))
        .map_err(|e| format!("CSINDEX_WEIGHT_XLS_PARSE_FAILED: {e}"))?;
    let range = wb.worksheet_range_at(0).ok_or_else(|| "CSINDEX_WEIGHT_XLS_NO_SHEET".to_string())?
        .map_err(|e| format!("CSINDEX_WEIGHT_XLS_READ_FAILED: {e}"))?;
    let (hdr_idx, headers) = find_header(&range).ok_or_else(|| "CSINDEX_WEIGHT_XLS_SCHEMA_CHANGED: 缺少代码表头".to_string())?;
    let code_idx = header_col(headers, &["成份券代码", "成分券代码", "constituent code", "证券代码"]).ok_or_else(|| "CSINDEX_WEIGHT_XLS_SCHEMA_CHANGED: code".to_string())?;
    let date_idx = header_col(headers, &["日期", "date", "样本日期"]);
    let weight_idx = header_col(headers, &["权重", "weight"]).ok_or_else(|| "CSINDEX_WEIGHT_XLS_SCHEMA_CHANGED: weight".to_string())?;
    let mut rows = Vec::new();
    let fetched_at = fetched_at_now();
    for row in range.rows().skip(hdr_idx + 1) {
        let Some(code_cell) = row.get(code_idx) else { continue; };
        let Some(con_code) = normalize_code_cell(&cell_text(code_cell)) else { continue; };
        let as_of = date_idx.and_then(|i| row.get(i)).and_then(|c| parse_yyyymmdd_date(&cell_text(c)))
            .or_else(|| fallback_date.and_then(parse_yyyymmdd_date))
            .ok_or_else(|| "CSINDEX_WEIGHT_XLS_DATE_MISSING".to_string())?;
        let weight = row.get(weight_idx).and_then(|c| {
            match c {
                calamine::Data::Float(f) if f.is_finite() => Some(*f),
                calamine::Data::Int(i) => Some(*i as f64),
                other => cell_text(other).parse::<f64>().ok().filter(|v| v.is_finite()),
            }
        }).filter(|v| *v >= 0.0 && *v <= 100.0);
        rows.push(ResearchIndexWeight { index_code: index_code.trim().to_string(), con_code, weight_as_of: as_of.clone(), weight, source: "csindex_official".to_string(), observed_as_of: as_of, fetched_at: fetched_at.clone() });
    }
    if rows.is_empty() { return Err("CSINDEX_WEIGHT_XLS_EMPTY: 权重表无有效行".to_string()); }
    let mut dates: Vec<String> = rows.iter().map(|r| r.weight_as_of.clone()).collect();
    dates.sort();
    dates.dedup();
    Ok(CsindexWeightSnapshot { weight_as_of: dates.last().cloned(), rows })
}

fn parse_csv_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            if ch == '"' {
                if chars.peek() == Some(&'"') { cur.push('"'); chars.next(); } else { quoted = false; }
            } else { cur.push(ch); }
        } else if ch == '"' {
            quoted = true;
        } else if ch == ',' {
            out.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    out.push(cur.trim().to_string());
    out
}

/// 手动/CSV 调整事件导入（Q2）：必须给出 announced_at / observed_as_of / source，
/// 严格校验日期；只入库，不自动补全未覆盖的历史区间。
pub fn parse_constituents_csv(text: &str) -> Result<Vec<ResearchIndexConstituent>, String> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
    let header_line = lines.next().ok_or_else(|| "CONSTITUENTS_CSV_EMPTY".to_string())?;
    let headers: Vec<String> = parse_csv_line(header_line).into_iter().map(|h| h.trim().trim_start_matches('\u{feff}').to_lowercase()).collect();
    let need = |name: &str| -> Result<usize, String> {
        headers.iter().position(|h| h == name).ok_or_else(|| format!("CONSTITUENTS_CSV_HEADER_MISSING: {name}"))
    };
    let i_index = if headers.iter().any(|h| h == "index_code") { need("index_code")? } else { usize::MAX };
    let i_code = need("con_code")?;
    let i_from = need("effective_from")?;
    let i_to = headers.iter().position(|h| h == "effective_to");
    let i_ann = need("announced_at")?;
    let i_obs = need("observed_as_of")?;
    let i_src = need("source")?;
    let fetched_at = fetched_at_now();
    let mut rows = Vec::new();
    for (n, line) in lines.enumerate() {
        let cols = parse_csv_line(line);
        let get = |i: usize| cols.get(i).map(|s| s.as_str()).unwrap_or("");
        let index_code = if i_index == usize::MAX { HS300_CODE.to_string() } else { get(i_index).to_string() };
        let con_code = get(i_code).to_string();
        let effective_from = get(i_from).to_string();
        let effective_to = i_to.map(get).filter(|s| !s.is_empty()).map(str::to_string);
        let announced_at = get(i_ann).to_string();
        let observed_as_of = get(i_obs).to_string();
        let source = get(i_src).to_string();
        if index_code.is_empty() || normalize_code_cell(&con_code).as_deref() != Some(con_code.as_str()) || source.is_empty() {
            return Err(format!("CONSTITUENTS_CSV_INVALID_ROW: {} (code/source)", n + 2));
        }
        if !valid_iso_date(&effective_from) || !valid_iso_date(&announced_at) || !valid_iso_date(&observed_as_of) {
            return Err(format!("CONSTITUENTS_CSV_INVALID_DATE: {}", n + 2));
        }
        if observed_as_of.as_str() < effective_from.as_str() {
            return Err(format!("CONSTITUENTS_CSV_OBSERVED_BEFORE_EFFECTIVE: {}", n + 2));
        }
        if let Some(to) = effective_to.as_deref() {
            if !valid_iso_date(to) || to <= effective_from.as_str() {
                return Err(format!("CONSTITUENTS_CSV_INVALID_INTERVAL: {}", n + 2));
            }
        }
        rows.push(ResearchIndexConstituent { index_code, con_code, effective_from, effective_to, announced_at: Some(announced_at), observed_as_of, source, fetched_at: fetched_at.clone() });
    }
    if rows.is_empty() { return Err("CONSTITUENTS_CSV_NO_ROWS".to_string()); }
    Ok(rows)
}

pub fn fetch_csindex_cons_bytes(index_code: &str) -> Result<Vec<u8>, String> {
    if index_code.is_empty() || !index_code.chars().all(|c| c.is_ascii_alphanumeric()) { return Err("CSINDEX_INVALID_INDEX_CODE".to_string()); }
    let url = CSINDEX_CONS_URL.replace("{code}", index_code);
    crate::core::data::http_bytes(&url, Some("https://www.csindex.com.cn/"), "csindex_official", DatasetId::IndexConstituents)
        .map_err(|e| format!("CSINDEX_CONS_FETCH_FAILED: {e:#}"))
}

pub fn fetch_csindex_weight_bytes(index_code: &str) -> Result<Vec<u8>, String> {
    if index_code.is_empty() || !index_code.chars().all(|c| c.is_ascii_alphanumeric()) { return Err("CSINDEX_INVALID_INDEX_CODE".to_string()); }
    let url = CSINDEX_WEIGHT_URL.replace("{code}", index_code);
    crate::core::data::http_bytes(&url, Some("https://www.csindex.com.cn/"), "csindex_official", DatasetId::IndexWeights)
        .map_err(|e| format!("CSINDEX_WEIGHT_FETCH_FAILED: {e:#}"))
}

/// 同步官方当前成分与权重快照（CSIndex）。只写当前快照观测；不承诺历史 PIT 覆盖。
pub fn sync_csindex_snapshot(db: &mut ShisuiDb) -> Vec<SourceSyncOutcome> {
    let mut out = Vec::new();
    match fetch_csindex_cons_bytes(HS300_CODE).and_then(|b| parse_csindex_cons_xls(HS300_CODE, &b)).and_then(|snap| {
        let n = db.upsert_index_constituents(&snap.rows)?;
        Ok((n, snap.snapshot_date))
    }) {
        Ok((rows, as_of)) => {
            let _ = db.record_sync_success(DatasetId::IndexConstituents.as_str(), HS300_CODE, as_of.as_deref(), "csindex_official");
            out.push(SourceSyncOutcome { source: "csindex_official".into(), dataset: "IndexConstituents".into(), ok: true, rows, as_of: as_of.clone(), status: "available".into(), error: None });
        }
        Err(e) => {
            let _ = db.record_sync_failure(DatasetId::IndexConstituents.as_str(), HS300_CODE, "csindex_official", &e);
            out.push(SourceSyncOutcome { source: "csindex_official".into(), dataset: "IndexConstituents".into(), ok: false, rows: 0, as_of: None, status: "missing".into(), error: Some(e) });
        }
    }
    match fetch_csindex_weight_bytes(HS300_CODE).and_then(|b| parse_csindex_weight_xls(HS300_CODE, &b, None)).and_then(|snap| {
        let n = db.upsert_index_weights(&snap.rows)?;
        Ok((n, snap.weight_as_of))
    }) {
        Ok((rows, as_of)) => {
            let _ = db.record_sync_success(DatasetId::IndexWeights.as_str(), HS300_CODE, as_of.as_deref(), "csindex_official");
            out.push(SourceSyncOutcome { source: "csindex_official".into(), dataset: "IndexWeights".into(), ok: true, rows, as_of: as_of.clone(), status: "available".into(), error: None });
        }
        Err(e) => {
            let _ = db.record_sync_failure(DatasetId::IndexWeights.as_str(), HS300_CODE, "csindex_official", &e);
            out.push(SourceSyncOutcome { source: "csindex_official".into(), dataset: "IndexWeights".into(), ok: false, rows: 0, as_of: None, status: "missing".into(), error: Some(e) });
        }
    }
    out
}

pub fn import_constituents_csv(db: &mut ShisuiDb, text: &str) -> Result<usize, String> {
    let rows = parse_constituents_csv(text)?;
    db.upsert_index_constituents(&rows)
}

fn parse_decimal_fixed(raw: &str) -> Option<(i128, u32)> {
    let s = raw.trim();
    if s.is_empty() { return None; }
    let mut parts = s.split('.');
    let whole = parts.next()?;
    let frac = parts.next();
    if parts.next().is_some() { return None; }
    if whole.is_empty() && frac.is_none() { return None; }
    if !whole.chars().all(|c| c.is_ascii_digit()) && !whole.is_empty() { return None; }
    let frac = frac.unwrap_or("");
    if !frac.chars().all(|c| c.is_ascii_digit()) { return None; }
    let scale = frac.len() as u32;
    let digits = format!("{whole}{frac}");
    if digits.is_empty() || digits.len() > 30 { return None; }
    let v: i128 = digits.parse().ok()?;
    Some((v, scale))
}

fn format_scaled(mut value: i128, scale: u32) -> String {
    let neg = value < 0;
    if neg { value = -value; }
    let s = value.to_string();
    let mut out = if scale == 0 {
        s
    } else if s.len() <= scale as usize {
        format!("0.{}{}", "0".repeat(scale as usize - s.len()), s)
    } else {
        let cut = s.len() - scale as usize;
        format!("{}.{}", &s[..cut], &s[cut..])
    };
    if out.contains('.') {
        while out.ends_with('0') { out.pop(); }
        if out.ends_with('.') { out.pop(); }
    }
    if neg && out != "0" { format!("-{out}") } else { out }
}

fn subtract_decimal_strings(latest: &str, prev: &str) -> Option<String> {
    let (a, sa) = parse_decimal_fixed(latest)?;
    let (b, sb) = parse_decimal_fixed(prev)?;
    let scale = sa.max(sb);
    let a = a.checked_mul(10i128.checked_pow(scale - sa)?)?;
    let b = b.checked_mul(10i128.checked_pow(scale - sb)?)?;
    a.checked_sub(b).map(|v| format_scaled(v, scale))
}

pub fn build_sse_etf_share_url(fund_code: &str) -> Result<String, String> {
    if fund_code.len() != 6 || !fund_code.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("SSE_INVALID_FUND_CODE: {fund_code}"));
    }
    Ok(SSE_ETF_SHARE_URL.replace("{code}", fund_code))
}

/// 解析 SSE 官方 ETF 规模查询 JSON；字段变化/缺失/非十进制份额显式失败，不用价格替代份额。
/// TOT_VOL 以字符串保存原值（万份），不经过二进制浮点。
pub fn parse_sse_etf_share_payload(text: &str, fund_code: &str) -> Result<Vec<EtfShareDailyRow>, String> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("SSE_SCHEMA_CHANGED: invalid json: {e}"))?;
    let arr = v.get("result").and_then(|r| r.as_array()).ok_or_else(|| "SSE_SCHEMA_CHANGED: missing result[]".to_string())?;
    let fetched_at = fetched_at_now();
    let mut rows: BTreeMap<String, EtfShareDailyRow> = BTreeMap::new();
    let mut saw_code = false;
    for item in arr {
        let Some(obj) = item.as_object() else { return Err("SSE_SCHEMA_CHANGED: result item".to_string()); };
        let code = obj.get("SEC_CODE").map(|x| x.as_str().map(str::to_string).or_else(|| x.as_i64().map(|n| n.to_string())).unwrap_or_default()).unwrap_or_default();
        if code.trim() != fund_code { continue; }
        saw_code = true;
        let raw_date = obj.get("STAT_DATE").and_then(|x| x.as_str()).ok_or_else(|| "SSE_SCHEMA_CHANGED: STAT_DATE".to_string())?.trim();
        let date = normalize_date(raw_date);
        if !valid_iso_date(&date) { return Err(format!("SSE_FIELD_INVALID: STAT_DATE={raw_date}")); }
        let shares = match obj.get("TOT_VOL") {
            Some(serde_json::Value::String(s)) => s.trim().to_string(),
            Some(serde_json::Value::Number(n)) => n.to_string(),
            _ => return Err("SSE_SCHEMA_CHANGED: TOT_VOL".to_string()),
        };
        if parse_decimal_fixed(&shares).is_none() { return Err(format!("SSE_FIELD_INVALID: TOT_VOL={shares}")); }
        rows.insert(date.clone(), EtfShareDailyRow {
            fund_code: fund_code.to_string(),
            trade_date: date.clone(),
            total_shares_10k: shares,
            unit: "10k".to_string(),
            source: "sse_official".to_string(),
            provisional: false,
            fetched_at: fetched_at.clone(),
            available_at: Some(date),
        });
    }
    if !saw_code || rows.is_empty() { return Err(format!("SSE_EMPTY_FOR_FUND: {fund_code}")); }
    Ok(rows.into_values().collect())
}

pub fn fetch_sse_etf_shares(fund_code: &str) -> Result<Vec<EtfShareDailyRow>, String> {
    let url = build_sse_etf_share_url(fund_code)?;
    let text = crate::core::data::http_text(&url, Some(SSE_REFERER), "sse_official", DatasetId::EtfShares)
        .map_err(|e| format!("SSE_FETCH_FAILED: {e:#}"))?;
    parse_sse_etf_share_payload(&text, fund_code)
}

/// 同步 SSE 官方份额（深市/未验证源不自动调用，保持 missing）。
pub fn sync_sse_etf_shares(db: &mut ShisuiDb, fund_codes: Option<&[String]>) -> Vec<SourceSyncOutcome> {
    let codes: Vec<String> = match fund_codes {
        Some(list) if !list.is_empty() => list.iter().map(|s| s.trim().to_string()).collect(),
        _ => DEFAULT_FUND_CODES.iter().map(|s| s.to_string()).collect(),
    };
    let mut out = Vec::new();
    for code in codes {
        match fetch_sse_etf_shares(&code).and_then(|rows| {
            let latest = rows.last().map(|r| r.trade_date.clone());
            let n = db.upsert_etf_share_daily(&rows)?;
            Ok((n, latest))
        }) {
            Ok((rows, as_of)) => {
                let _ = db.record_sync_success(DatasetId::EtfShares.as_str(), &code, as_of.as_deref(), "sse_official");
                out.push(SourceSyncOutcome { source: format!("sse_official:{code}"), dataset: "EtfShares".into(), ok: true, rows, as_of, status: "available".into(), error: None });
            }
            Err(e) => {
                let _ = db.record_sync_failure(DatasetId::EtfShares.as_str(), &code, "sse_official", &e);
                out.push(SourceSyncOutcome { source: format!("sse_official:{code}"), dataset: "EtfShares".into(), ok: false, rows: 0, as_of: None, status: "missing".into(), error: Some(e) });
            }
        }
    }
    out
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ShareFlowEstimate {
    pub share_delta_10k: Option<String>,
    pub estimated_net_flow_cny: Option<f64>,
    pub reason: Option<String>,
}

/// 纯估算：仅相邻交易日、最新份额非临时、份额精确十进制有效、当日单位净值有效且无拆分/合并标记时计算。
pub fn estimate_share_flow(
    latest: &EtfShareDailyRow,
    prev: Option<&EtfShareDailyRow>,
    unit_nav: Option<f64>,
    nav_date: Option<&str>,
    adjacent_trading_days: bool,
    split_or_merge_flag: bool,
) -> ShareFlowEstimate {
    if latest.provisional {
        return ShareFlowEstimate { share_delta_10k: None, estimated_net_flow_cny: None, reason: Some("PROVISIONAL_SHARES_NOT_FINAL".into()) };
    }
    if latest.unit != "10k" {
        return ShareFlowEstimate { share_delta_10k: None, estimated_net_flow_cny: None, reason: Some("UNSUPPORTED_SHARE_UNIT".into()) };
    }
    let Some(prev) = prev else {
        return ShareFlowEstimate { share_delta_10k: None, estimated_net_flow_cny: None, reason: Some("NO_PREV_SHARE_RECORD".into()) };
    };
    if !adjacent_trading_days {
        return ShareFlowEstimate { share_delta_10k: None, estimated_net_flow_cny: None, reason: Some("NON_ADJACENT_TRADING_DAYS".into()) };
    }
    if split_or_merge_flag {
        return ShareFlowEstimate { share_delta_10k: None, estimated_net_flow_cny: None, reason: Some("SPLIT_OR_MERGE_MARKED".into()) };
    }
    let Some(delta_text) = subtract_decimal_strings(&latest.total_shares_10k, &prev.total_shares_10k) else {
        return ShareFlowEstimate { share_delta_10k: None, estimated_net_flow_cny: None, reason: Some("INVALID_SHARE_DECIMAL".into()) };
    };
    let (Some(nav), Some(nd)) = (unit_nav, nav_date) else {
        return ShareFlowEstimate { share_delta_10k: Some(delta_text), estimated_net_flow_cny: None, reason: Some("NO_UNIT_NAV".into()) };
    };
    if nd != latest.trade_date {
        return ShareFlowEstimate { share_delta_10k: Some(delta_text), estimated_net_flow_cny: None, reason: Some("UNIT_NAV_DATE_MISMATCH".into()) };
    }
    if !nav.is_finite() || nav <= 0.0 {
        return ShareFlowEstimate { share_delta_10k: Some(delta_text), estimated_net_flow_cny: None, reason: Some("INVALID_UNIT_NAV".into()) };
    }
    let delta: f64 = delta_text.parse().unwrap_or(f64::NAN);
    let flow = delta * 10_000.0 * nav;
    if !flow.is_finite() {
        return ShareFlowEstimate { share_delta_10k: Some(delta_text), estimated_net_flow_cny: None, reason: Some("ESTIMATE_NON_FINITE".into()) };
    }
    ShareFlowEstimate { share_delta_10k: Some(delta_text), estimated_net_flow_cny: Some(flow), reason: None }
}

/// 判定两日是否为相邻交易日；优先磁盘日历（覆盖年份），回退内置 2026 官方日历；未知返回 false（不猜）。
fn are_adjacent_trading_days(prev: &str, latest: &str) -> bool {
    let (Ok(pd), Ok(ld)) = (chrono::NaiveDate::parse_from_str(prev, "%Y-%m-%d"), chrono::NaiveDate::parse_from_str(latest, "%Y-%m-%d")) else { return false; };
    if pd >= ld { return false; }
    use chrono::Datelike;
    let disk = crate::core::trading_calendar::TradingCalendar::load(&crate::core::trading_calendar::calendar_dir(), ld.year());
    let disk_known = !matches!(disk.is_trading_day(ld), crate::core::trading_calendar::DayStatus::Unknown);
    let cal = if disk_known { disk } else { crate::core::trading_calendar::TradingCalendar::builtin() };
    if !matches!(cal.is_trading_day(ld), crate::core::trading_calendar::DayStatus::Trading) { return false; }
    cal.previous_trading_day(ld) == Some(pd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-tmp").join(format!("hs300-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    #[test]
    fn csindex_cell_and_date_normalization_keeps_exact_dates_and_six_digit_codes() {
        assert_eq!(parse_yyyymmdd_date("20261215"), Some("2026-12-15".into()));
        assert_eq!(parse_yyyymmdd_date("2026-12-15"), Some("2026-12-15".into()));
        assert_eq!(parse_yyyymmdd_date("20261340"), None);
        assert_eq!(normalize_code_cell("600519"), Some("600519".into()));
        assert_eq!(normalize_code_cell("1"), Some("000001".into()));
        assert_eq!(normalize_code_cell("600519.0"), Some("600519".into()));
        assert_eq!(normalize_code_cell("ABC"), None);
    }

    #[test]
    fn manual_constituents_csv_validates_pit_fields_and_persists_intervals() {
        let dir = TempDir::new("csv-import");
        let mut db = ShisuiDb::open_at(&dir.0).unwrap();
        let csv = "index_code,con_code,effective_from,effective_to,announced_at,observed_as_of,source\n000300,600519,2025-01-02,,2024-12-20,2025-01-02,csindex_notice\n000300,000001,2025-01-02,2025-06-30,2024-12-20,2025-01-02,csindex_notice\n";
        let rows = parse_constituents_csv(csv).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].effective_to, None);
        assert_eq!(rows[0].announced_at.as_deref(), Some("2024-12-20"));
        assert_eq!(db.upsert_index_constituents(&rows).unwrap(), 2);
        assert!(db.query_index_constituents_at(HS300_CODE, "2024-12-31", None).unwrap().is_empty(), "覆盖起点前必须 missing");
        assert_eq!(db.query_index_constituents_at(HS300_CODE, "2025-01-02", Some("2024-12-19")).unwrap().len(), 0, "公告前不得泄漏");
        assert_eq!(db.query_index_constituents_at(HS300_CODE, "2025-01-02", Some("2024-12-20")).unwrap().len(), 2);
        assert_eq!(db.query_index_constituents_at(HS300_CODE, "2025-06-30", Some("2024-12-20")).unwrap().len(), 1, "effective_to 半开区间");
        assert!(parse_constituents_csv("index_code,con_code,effective_from,announced_at,observed_as_of,source\n000300,600519,2025-01-02,2024-12-20,2025-01-02,\n").is_err());
        assert!(parse_constituents_csv("index_code,con_code,effective_from,announced_at,observed_as_of,source\n000300,600519,2025-13-02,2024-12-20,2025-01-02,x\n").is_err());
        assert!(parse_constituents_csv("con_code,effective_from,announced_at,observed_as_of,source\n600519,2025-01-02,2024-12-20,2025-01-02,x\n").is_ok(), "index_code 缺省为 000300");
        assert!(parse_constituents_csv("index_code,con_code,effective_from,announced_at,observed_as_of,source\n000300,600519,2025-01-02,2024-12-20,2024-12-01,x\n").is_err());
    }

    #[test]
    fn sse_payload_keeps_exact_decimal_strings_and_rejects_field_changes() {
        let payload = r#"{"result":[{"STAT_DATE":"2026-12-15","ETF_TYPE":"ETF","SEC_CODE":"510300","SEC_NAME":"沪深300ETF","TOT_VOL":"5993238.77","FUND_EXPANSION_ABBR":""},{"STAT_DATE":"2026-12-16","SEC_CODE":"510300","TOT_VOL":"6000000.00"},{"STAT_DATE":"2026-12-16","SEC_CODE":"159919","TOT_VOL":"123"}]}"#;
        let rows = parse_sse_etf_share_payload(payload, "510300").unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].total_shares_10k, "5993238.77");
        assert_eq!(rows[1].total_shares_10k, "6000000.00");
        assert_eq!(rows[1].available_at.as_deref(), Some("2026-12-16"));
        assert_eq!(rows[0].source, "sse_official");
        let renamed = r#"{"result":[{"STAT_DATE":"2026-12-15","SEC_CODE":"510300","SHARE_CHANGE":"1"}]}"#;
        assert!(parse_sse_etf_share_payload(renamed, "510300").unwrap_err().contains("SCHEMA_CHANGED"));
        let comma = r#"{"result":[{"STAT_DATE":"2026-12-15","SEC_CODE":"510300","TOT_VOL":"5,993,238.77"}]}"#;
        assert!(parse_sse_etf_share_payload(comma, "510300").unwrap_err().contains("FIELD_INVALID"));
        let empty = r#"{"result":[],"error":"no data"}"#;
        assert!(parse_sse_etf_share_payload(empty, "510300").unwrap_err().contains("SSE_EMPTY_FOR_FUND"));
        assert!(build_sse_etf_share_url("510300").unwrap().contains("SEC_CODE=510300"));
        assert!(build_sse_etf_share_url("510300&x=1").is_err());
    }

    #[test]
    fn share_flow_requires_adjacent_final_shares_and_same_day_unit_nav() {
        let latest = EtfShareDailyRow { fund_code: "510300".into(), trade_date: "2026-12-16".into(), total_shares_10k: "6000000.00".into(), unit: "10k".into(), source: "sse_official".into(), provisional: false, fetched_at: "x".into(), available_at: Some("2026-12-16".into()) };
        let prev = EtfShareDailyRow { fund_code: "510300".into(), trade_date: "2026-12-15".into(), total_shares_10k: "5993238.77".into(), unit: "10k".into(), source: "sse_official".into(), provisional: false, fetched_at: "x".into(), available_at: Some("2026-12-15".into()) };
        let ok = estimate_share_flow(&latest, Some(&prev), Some(4.0), Some("2026-12-16"), true, false);
        assert_eq!(ok.share_delta_10k.as_deref(), Some("6761.23"));
        assert!((ok.estimated_net_flow_cny.unwrap() - 270_449_200.0).abs() < 1e-3);
        assert_eq!(ok.reason, None);
        let gap = estimate_share_flow(&latest, Some(&prev), Some(4.0), Some("2026-12-16"), false, false);
        assert!(gap.share_delta_10k.is_none() && gap.estimated_net_flow_cny.is_none());
        assert_eq!(gap.reason.as_deref(), Some("NON_ADJACENT_TRADING_DAYS"));
        let no_nav = estimate_share_flow(&latest, Some(&prev), None, None, true, false);
        assert_eq!(no_nav.share_delta_10k.as_deref(), Some("6761.23"));
        assert!(no_nav.estimated_net_flow_cny.is_none());
        assert_eq!(no_nav.reason.as_deref(), Some("NO_UNIT_NAV"));
        let stale_nav = estimate_share_flow(&latest, Some(&prev), Some(4.0), Some("2026-12-15"), true, false);
        assert!(stale_nav.estimated_net_flow_cny.is_none());
        assert_eq!(stale_nav.reason.as_deref(), Some("UNIT_NAV_DATE_MISMATCH"));
        let mut prov = latest.clone();
        prov.provisional = true;
        assert_eq!(estimate_share_flow(&prov, Some(&prev), Some(4.0), Some("2026-12-16"), true, false).reason.as_deref(), Some("PROVISIONAL_SHARES_NOT_FINAL"));
        assert_eq!(estimate_share_flow(&latest, Some(&prev), Some(4.0), Some("2026-12-16"), true, true).reason.as_deref(), Some("SPLIT_OR_MERGE_MARKED"));
        assert_eq!(estimate_share_flow(&latest, None, Some(4.0), Some("2026-12-16"), true, false).reason.as_deref(), Some("NO_PREV_SHARE_RECORD"));
    }
}
