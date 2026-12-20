//! 1.6.0 沪深300研究数据层：PIT 成分/权重、SSE 份额与估算、MA200 广度、公告元数据与只读证据。
//! 规则：缺失/未覆盖一律显式 missing/partial，不用当前快照回填历史，不猜测份额/净值/披露日。
use crate::core::data::{normalize_date, now_cst};
use crate::core::db::{
    valid_iso_date, AnnouncementRow, EtfShareDailyRow, IndexBreadthDailyRow, ShisuiDb,
    ResearchIndexConstituent, ResearchIndexWeight, StockDailyAdjRow,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use crate::core::source_registry::DatasetId;
use calamine::Reader;
use serde::{Deserialize, Serialize};
use std::io::Cursor;

pub const HS300_CODE: &str = "000300";
pub const BREADTH_METHOD_VERSION: &str = "hs300-ma200-v1";
pub const BREADTH_MA_WINDOW: usize = 200;
/// 已登记且经本次 SSE 探测确认可用的沪市 HS300 ETF；深市 159919 因官方接口不可用保持 missing。
pub const DEFAULT_FUND_CODES: &[&str] = &["510300"];
pub const FLOW_NOTE: &str = "份额变动估算，非官方净流入；仅相邻交易日、份额与当日单位净值均可用时计算（当前未自动接入拆分/合并事件检测，异常跳变请人工核对）；null 表示缺失";
const MAX_XLS_BYTES: usize = 10 * 1024 * 1024;
const MAX_XLS_ROWS: usize = 10_000;
const MAX_XLS_COLS: usize = 100;
const MAX_CSV_ROWS: usize = 10_000;
const MAX_SYNC_CODES: usize = 50;
const MAX_CNINFO_PAGES: u32 = 5;
const CNINFO_PAGE_SIZE: u32 = 30;
static RESEARCH_SYNC_RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

struct SyncFlightGuard;
impl SyncFlightGuard {
    fn acquire() -> Result<Self, String> {
        use std::sync::atomic::Ordering;
        if RESEARCH_SYNC_RUNNING.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_err() {
            return Err("RESEARCH_SYNC_BUSY: 已有研究数据同步任务正在运行".to_string());
        }
        Ok(Self)
    }
}
impl Drop for SyncFlightGuard {
    fn drop(&mut self) {
        RESEARCH_SYNC_RUNNING.store(false, std::sync::atomic::Ordering::Release);
    }
}
pub const CSINDEX_CONS_URL: &str = "https://oss-ch.csindex.com.cn/static/html/csindex/public/uploads/file/autofile/cons/{code}cons.xls";
pub const CSINDEX_WEIGHT_URL: &str = "https://oss-ch.csindex.com.cn/static/html/csindex/public/uploads/file/autofile/closeweight/{code}closeweight.xls";
pub const SSE_ETF_SHARE_URL: &str = "https://query.sse.com.cn/commonQuery.do?isPagination=true&sqlId=COMMON_SSE_ZQPZ_ETFZL_ETFJBXX_JJGM_MOREN_L&SEC_CODE={code}&pageHelp.pageSize=30";
pub const SSE_REFERER: &str = "https://www.sse.com.cn/";
pub const EASTMONEY_KLINE_URL: &str = "https://push2his.eastmoney.com/api/qt/stock/kline/get?secid={secid}&fields1=f1,f2,f3,f4,f5,f6&fields2=f51,f52,f53,f54,f55,f56,f57&klt=101&fqt=1&end={end}&lmt={datalen}";
pub const CNINFO_QUERY_URL: &str = "https://www.cninfo.com.cn/new/hisAnnouncement/query";
pub const CNINFO_REFERER: &str = "https://www.cninfo.com.cn/new/commonUrl?url=disclosure/list/notice";
pub const CNINFO_TOP_SEARCH_URL: &str = "https://www.cninfo.com.cn/new/information/topSearch/query";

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

fn find_header(range: &calamine::Range<calamine::Data>) -> Option<(usize, &[calamine::Data])> {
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
    if bytes.len() > MAX_XLS_BYTES {
        return Err("CSINDEX_XLS_TOO_LARGE: limit=10MiB".to_string());
    }
    let mut wb = calamine::open_workbook_auto_from_rs(Cursor::new(bytes.to_vec()))
        .map_err(|e| format!("CSINDEX_XLS_PARSE_FAILED: {e}"))?;
    let range = wb.worksheet_range_at(0).ok_or_else(|| "CSINDEX_XLS_NO_SHEET".to_string())?
        .map_err(|e| format!("CSINDEX_XLS_READ_FAILED: {e}"))?;
    if range.height() > MAX_XLS_ROWS || range.width() > MAX_XLS_COLS {
        return Err(format!("CSINDEX_XLS_DIMENSION_LIMIT: {}x{}", range.height(), range.width()));
    }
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
    if bytes.len() > MAX_XLS_BYTES {
        return Err("CSINDEX_WEIGHT_XLS_TOO_LARGE: limit=10MiB".to_string());
    }
    let mut wb = calamine::open_workbook_auto_from_rs(Cursor::new(bytes.to_vec()))
        .map_err(|e| format!("CSINDEX_WEIGHT_XLS_PARSE_FAILED: {e}"))?;
    let range = wb.worksheet_range_at(0).ok_or_else(|| "CSINDEX_WEIGHT_XLS_NO_SHEET".to_string())?
        .map_err(|e| format!("CSINDEX_WEIGHT_XLS_READ_FAILED: {e}"))?;
    if range.height() > MAX_XLS_ROWS || range.width() > MAX_XLS_COLS {
        return Err(format!("CSINDEX_WEIGHT_XLS_DIMENSION_LIMIT: {}x{}", range.height(), range.width()));
    }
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

fn parse_csv_line(line: &str) -> Result<Vec<String>, String> {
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
            if !cur.trim().is_empty() { return Err("CONSTITUENTS_CSV_INVALID_QUOTE".to_string()); }
            quoted = true;
        } else if ch == ',' {
            out.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    if quoted { return Err("CONSTITUENTS_CSV_UNCLOSED_QUOTE".to_string()); }
    out.push(cur.trim().to_string());
    Ok(out)
}

/// 手动/CSV 调整事件导入（Q2）：必须给出 announced_at / observed_as_of / source，
/// 严格校验日期；只入库，不自动补全未覆盖的历史区间。
pub fn parse_constituents_csv(text: &str) -> Result<Vec<ResearchIndexConstituent>, String> {
    if text.len() > 4 * 1024 * 1024 { return Err("CONSTITUENTS_CSV_TOO_LARGE: limit=4MiB".to_string()); }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
    let header_line = lines.next().ok_or_else(|| "CONSTITUENTS_CSV_EMPTY".to_string())?;
    let headers: Vec<String> = parse_csv_line(header_line)?.into_iter().map(|h| h.trim().to_lowercase()).collect();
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
        if n >= MAX_CSV_ROWS { return Err(format!("CONSTITUENTS_CSV_TOO_MANY_ROWS: limit={MAX_CSV_ROWS}")); }
        let cols = parse_csv_line(line)?;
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
        let n = match snap.snapshot_date.as_deref() {
            Some(date) => db.sync_csindex_constituents_snapshot(HS300_CODE, date, &snap.rows)?,
            None => db.upsert_index_constituents(&snap.rows)?,
        };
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
    if prev.provisional {
        return ShareFlowEstimate { share_delta_10k: None, estimated_net_flow_cny: None, reason: Some("PROVISIONAL_SHARES_NOT_FINAL".into()) };
    }
    if prev.unit != "10k" {
        return ShareFlowEstimate { share_delta_10k: None, estimated_net_flow_cny: None, reason: Some("UNSUPPORTED_SHARE_UNIT".into()) };
    }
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

/// 判定两日是否为相邻交易日；跨年加载 `[year - 1, year]` 磁盘日历，回退内置日历；未知返回 false（不猜）。
fn are_adjacent_trading_days_in(cal_dir: &std::path::Path, prev: &str, latest: &str) -> bool {
    let (Ok(pd), Ok(ld)) = (chrono::NaiveDate::parse_from_str(prev, "%Y-%m-%d"), chrono::NaiveDate::parse_from_str(latest, "%Y-%m-%d")) else { return false; };
    if pd >= ld { return false; }
    use chrono::Datelike;
    let disk = crate::core::trading_calendar::TradingCalendar::load_years(cal_dir, [ld.year() - 1, ld.year()]);
    let disk_known = !matches!(disk.is_trading_day(ld), crate::core::trading_calendar::DayStatus::Unknown);
    let cal = if disk_known { disk } else { crate::core::trading_calendar::TradingCalendar::builtin() };
    if !matches!(cal.is_trading_day(ld), crate::core::trading_calendar::DayStatus::Trading) { return false; }
    cal.previous_trading_day(ld) == Some(pd)
}

fn are_adjacent_trading_days(prev: &str, latest: &str) -> bool {
    are_adjacent_trading_days_in(&crate::core::trading_calendar::calendar_dir(), prev, latest)
}

pub fn eastmoney_secid_for_stock(stock_code: &str) -> Result<String, String> {
    let code = stock_code.trim();
    if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("EASTMONEY_INVALID_STOCK_CODE: {stock_code}"));
    }
    let prefix = match code.chars().next().unwrap() {
        '6' | '5' | '9' => "1",
        '0' | '3' | '2' | '1' => "0",
        _ => return Err(format!("EASTMONEY_UNSUPPORTED_MARKET: {stock_code}")),
    };
    Ok(format!("{prefix}.{code}"))
}

/// 东财个股前复权日线（fqt=1）；end 固定为 as_of，禁止读取其后数据。
pub fn build_eastmoney_stock_kline_url(stock_code: &str, datalen: u32, as_of: &str) -> Result<String, String> {
    if !valid_iso_date(as_of) { return Err(format!("INVALID_AS_OF: {as_of}")); }
    let secid = eastmoney_secid_for_stock(stock_code)?;
    let end = as_of.replace('-', "");
    Ok(EASTMONEY_KLINE_URL.replace("{secid}", &secid).replace("{end}", &end).replace("{datalen}", &datalen.max(1).to_string()))
}

/// 解析东财前复权日线 JSON（日期,开,收,高,低,量,额）；字段/数值异常显式失败，不静默补值。
pub fn parse_eastmoney_stock_kline_payload(text: &str, stock_code: &str) -> Result<Vec<StockDailyAdjRow>, String> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("EASTMONEY_KLINE_SCHEMA_CHANGED: invalid json: {e}"))?;
    let data = v.get("data").and_then(|d| d.as_object()).ok_or_else(|| "EASTMONEY_KLINE_EMPTY: data=null".to_string())?;
    if let Some(ret_code) = data.get("code").and_then(|c| c.as_str()) {
        if ret_code.trim() != stock_code {
            return Err(format!("EASTMONEY_KLINE_CODE_MISMATCH: expected {stock_code}, got {ret_code}"));
        }
    }
    let klines = data.get("klines").and_then(|k| k.as_array()).ok_or_else(|| "EASTMONEY_KLINE_SCHEMA_CHANGED: missing data.klines[]".to_string())?;
    if klines.is_empty() { return Err(format!("EASTMONEY_KLINE_EMPTY_FOR_CODE: {stock_code}")); }
    let fetched_at = fetched_at_now();
    let mut rows = Vec::new();
    for item in klines {
        let line = item.as_str().ok_or_else(|| "EASTMONEY_KLINE_SCHEMA_CHANGED: kline row".to_string())?;
        let parts: Vec<&str> = line.split(',').collect();
        if parts.len() < 7 { return Err("EASTMONEY_KLINE_SCHEMA_CHANGED: row fields".to_string()); }
        let date = normalize_date(parts[0]);
        if !valid_iso_date(&date) { return Err(format!("EASTMONEY_KLINE_INVALID_DATE: {}", parts[0])); }
        let close: f64 = parts[2].trim().parse().map_err(|_| format!("EASTMONEY_KLINE_INVALID_CLOSE: {}", parts[2]))?;
        if !close.is_finite() || close <= 0.0 { return Err(format!("EASTMONEY_KLINE_INVALID_CLOSE: {}", parts[2])); }
        let open: f64 = parts[1].trim().parse().map_err(|_| "EASTMONEY_KLINE_INVALID_OPEN".to_string())?;
        let high: f64 = parts[3].trim().parse().map_err(|_| "EASTMONEY_KLINE_INVALID_HIGH".to_string())?;
        let low: f64 = parts[4].trim().parse().map_err(|_| "EASTMONEY_KLINE_INVALID_LOW".to_string())?;
        if ![open, high, low].iter().all(|v| v.is_finite()) { return Err("EASTMONEY_KLINE_INVALID_OHL".to_string()); }
        rows.push(StockDailyAdjRow { stock_code: stock_code.trim().to_string(), trade_date: date, close, adj_kind: "qfq".to_string(), source: "eastmoney_qfq".to_string(), fetched_at: fetched_at.clone() });
    }
    rows.sort_by(|a, b| a.trade_date.cmp(&b.trade_date));
    Ok(rows)
}

pub fn fetch_stock_daily_qfq(stock_code: &str, datalen: u32, as_of: &str) -> Result<Vec<StockDailyAdjRow>, String> {
    let url = build_eastmoney_stock_kline_url(stock_code, datalen, as_of)?;
    let text = crate::core::data::http_text(&url, Some("https://quote.eastmoney.com/"), "eastmoney_qfq", DatasetId::StockDaily)
        .map_err(|e| format!("EASTMONEY_KLINE_FETCH_FAILED: {stock_code}: {e:#}"))?;
    let mut rows = parse_eastmoney_stock_kline_payload(&text, stock_code)?;
    rows.retain(|r| r.trade_date.as_str() <= as_of);
    if rows.is_empty() { return Err(format!("EASTMONEY_KLINE_EMPTY_UPTO_AS_OF: {stock_code} {as_of}")); }
    Ok(rows)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BreadthCalculation {
    pub expected_count: i64,
    pub eligible_count: i64,
    pub above_count: Option<i64>,
    pub missing_count: i64,
    pub above_ma200_pct: Option<f64>,
    pub status: String,
    pub reason: Option<String>,
}

/// 纯计算 HS300 成分等权 % above MA200：前复权、每只 >=200 个有效收盘且最后样本日=as_of；
/// 缺失样本不计入 eligible/above，不当作“未站上”；eligible=0 时 above/pct 均为 None。
pub fn compute_ma200_breadth_from_series(
    constituents: &[ResearchIndexConstituent],
    series_by_code: &BTreeMap<String, Vec<StockDailyAdjRow>>,
    as_of: &str,
) -> BreadthCalculation {
    let mut codes: BTreeSet<String> = BTreeSet::new();
    for c in constituents { codes.insert(c.con_code.trim().to_string()); }
    let expected = codes.len() as i64;
    if codes.is_empty() {
        return BreadthCalculation { expected_count: 0, eligible_count: 0, above_count: None, missing_count: 0, above_ma200_pct: None, status: "missing".into(), reason: Some("NO_CONSTITUENTS_FOR_AS_OF".into()) };
    }
    let mut eligible = 0i64;
    let mut above = 0i64;
    for code in &codes {
        let Some(rows) = series_by_code.get(code) else { continue; };
        let mut by_date: BTreeMap<String, f64> = BTreeMap::new();
        for r in rows {
            if r.adj_kind != "qfq" || r.trade_date.as_str() > as_of || !r.close.is_finite() || r.close <= 0.0 { continue; }
            by_date.insert(r.trade_date.clone(), r.close);
        }
        let closes: Vec<(String, f64)> = by_date.into_iter().collect();
        if closes.len() < BREADTH_MA_WINDOW { continue; }
        let Some((last_date, last_close)) = closes.last() else { continue; };
        if last_date.as_str() != as_of { continue; }
        let window = &closes[closes.len() - BREADTH_MA_WINDOW..];
        let sum: f64 = window.iter().map(|(_, c)| *c).sum();
        let ma = sum / BREADTH_MA_WINDOW as f64;
        if !ma.is_finite() || ma <= 0.0 { continue; }
        eligible += 1;
        if *last_close > ma { above += 1; }
    }
    let missing = expected - eligible;
    if eligible == 0 {
        return BreadthCalculation { expected_count: expected, eligible_count: 0, above_count: None, missing_count: missing, above_ma200_pct: None, status: "missing".into(), reason: Some("NO_ELIGIBLE_MA200_SAMPLES".into()) };
    }
    let pct = (above as f64 / eligible as f64) * 100.0;
    let status = if missing > 0 { "partial" } else { "available" }.to_string();
    let reason = (missing > 0).then(|| "PARTIAL_SAMPLE_COVERAGE".to_string());
    BreadthCalculation { expected_count: expected, eligible_count: eligible, above_count: Some(above), missing_count: missing, above_ma200_pct: Some(pct), status, reason }
}

/// 抓取 PIT 成分的前复权日线并计算/存储 HS300 MA200 广度；单只失败仅计入缺失，不以 0 代填。
pub fn sync_hs300_breadth(db: &mut ShisuiDb, as_of: &str) -> SourceSyncOutcome {
    if !valid_iso_date(as_of) {
        return SourceSyncOutcome { source: "eastmoney_qfq+csindex_pit".into(), dataset: "BreadthMa200".into(), ok: false, rows: 0, as_of: None, status: "missing".into(), error: Some(format!("INVALID_AS_OF: {as_of}")) };
    }
    let constituents = match db.query_index_constituents_at(HS300_CODE, as_of, Some(as_of)) {
        Ok(c) if !c.is_empty() => c,
        Ok(_) => {
            let e = "NO_CONSTITUENT_PIT_COVERAGE: 当前 as_of 无已知 HS300 成分；拒绝以当前快照回填历史".to_string();
            let _ = db.record_sync_failure(DatasetId::BreadthMa200.as_str(), HS300_CODE, "computed:eastmoney_kline+csindex_pit", &e);
            return SourceSyncOutcome { source: "eastmoney_qfq+csindex_pit".into(), dataset: "BreadthMa200".into(), ok: false, rows: 0, as_of: Some(as_of.into()), status: "missing".into(), error: Some(e) };
        }
        Err(e) => return SourceSyncOutcome { source: "eastmoney_qfq+csindex_pit".into(), dataset: "BreadthMa200".into(), ok: false, rows: 0, as_of: Some(as_of.into()), status: "missing".into(), error: Some(e) },
    };
    let mut fetched_rows: Vec<(String, Vec<StockDailyAdjRow>)> = Vec::new();
    let mut fetch_errors = 0usize;
    let mut last_err: Option<String> = None;
    for (idx, row) in constituents.iter().enumerate() {
        match fetch_stock_daily_qfq(&row.con_code, 320, as_of) {
            Ok(rows) => fetched_rows.push((row.con_code.clone(), rows)),
            Err(e) => { fetch_errors += 1; last_err = Some(e); }
        }
        if idx + 1 < constituents.len() { std::thread::sleep(std::time::Duration::from_millis(30)); }
    }
    let mut series_by_code: BTreeMap<String, Vec<StockDailyAdjRow>> = BTreeMap::new();
    for (code, rows) in fetched_rows {
        if let Err(e) = db.upsert_stock_daily_adj(&rows) { fetch_errors += 1; last_err = Some(e); }
        else { series_by_code.insert(code, rows); }
    }
    let calc = compute_ma200_breadth_from_series(&constituents, &series_by_code, as_of);
    let db_row = IndexBreadthDailyRow {
        index_code: HS300_CODE.into(), trade_date: as_of.into(), universe_as_of: as_of.into(),
        method_version: BREADTH_METHOD_VERSION.into(), expected_count: calc.expected_count, eligible_count: calc.eligible_count,
        above_count: calc.above_count, pct: calc.above_ma200_pct, status: calc.status.clone(),
        source: "computed:eastmoney_kline+csindex_pit".into(), calculated_at: fetched_at_now(),
    };
    let store_err = db.upsert_index_breadth_daily(&db_row).err();
    let mut errs = Vec::new();
    if let Some(e) = calc.reason.clone() { errs.push(e); }
    if fetch_errors > 0 { errs.push(format!("HISTORY_FETCH_FAILURES:{fetch_errors}")); }
    if let Some(e) = last_err { let short: String = e.chars().take(160).collect(); errs.push(short); }
    if let Some(e) = store_err { let _ = db.record_sync_failure(DatasetId::BreadthMa200.as_str(), HS300_CODE, "computed:eastmoney_kline+csindex_pit", &e); return SourceSyncOutcome { source: "eastmoney_qfq+csindex_pit".into(), dataset: "BreadthMa200".into(), ok: false, rows: calc.eligible_count as usize, as_of: Some(as_of.into()), status: "missing".into(), error: Some(e) }; }
    if calc.status == "missing" {
        let e = errs.join("; ");
        let _ = db.record_sync_failure(DatasetId::BreadthMa200.as_str(), HS300_CODE, "computed:eastmoney_kline+csindex_pit", &e);
    } else {
        let _ = db.record_sync_success(DatasetId::BreadthMa200.as_str(), HS300_CODE, Some(as_of), "computed:eastmoney_kline+csindex_pit");
    }
    SourceSyncOutcome { source: "eastmoney_qfq+csindex_pit".into(), dataset: "BreadthMa200".into(), ok: calc.status != "missing", rows: calc.eligible_count as usize, as_of: Some(as_of.into()), status: calc.status, error: if errs.is_empty() { None } else { Some(errs.join("; ")) } }
}

fn announcement_ms_to_cst_date(ms: i64) -> Option<String> {
    let dt = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms)?;
    let cst = dt.with_timezone(&crate::core::data::cst_offset());
    Some(cst.format("%Y-%m-%d").to_string())
}

fn metadata_fingerprint(id: &str, title: &str, at: &str, url: &str, size: Option<i64>) -> String {
    let mut h = Sha256::new();
    h.update(id.as_bytes());
    h.update(b"|");
    h.update(title.as_bytes());
    h.update(b"|");
    h.update(at.as_bytes());
    h.update(b"|");
    h.update(url.as_bytes());
    h.update(b"|");
    h.update(size.unwrap_or(-1).to_string().as_bytes());
    let digest = h.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// 解析巨潮公告查询 JSON 元数据：只保留标题/公告时间(Asia/Shanghai)/公告 ID/链接/大小/元数据哈希；
/// 不下载或解析 PDF 正文。字段缺失显式失败；空结果返回空 vec 由上层标 missing。
pub fn parse_cninfo_announcements_payload(text: &str, stock_code: &str, category: Option<&str>) -> Result<Vec<AnnouncementRow>, String> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("CNINFO_SCHEMA_CHANGED: invalid json: {e}"))?;
    let arr = match v.get("announcements") {
        None | Some(serde_json::Value::Null) => return Ok(Vec::new()),
        Some(serde_json::Value::Array(a)) => a,
        Some(_) => return Err("CNINFO_SCHEMA_CHANGED: announcements not array".to_string()),
    };
    let fetched_at = fetched_at_now();
    let mut by_id: BTreeMap<String, AnnouncementRow> = BTreeMap::new();
    for item in arr {
        let obj = item.as_object().ok_or_else(|| "CNINFO_SCHEMA_CHANGED: announcement item".to_string())?;
        let id = match obj.get("announcementId") {
            Some(serde_json::Value::String(s)) => s.trim().to_string(),
            Some(serde_json::Value::Number(n)) => n.to_string(),
            _ => return Err("CNINFO_SCHEMA_CHANGED: announcementId".to_string()),
        };
        if id.is_empty() { return Err("CNINFO_SCHEMA_CHANGED: empty announcementId".to_string()); }
        let title = obj.get("announcementTitle").and_then(|x| x.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| "CNINFO_SCHEMA_CHANGED: announcementTitle".to_string())?.to_string();
        let time_raw = obj.get("announcementTime").ok_or_else(|| "CNINFO_SCHEMA_CHANGED: announcementTime".to_string())?;
        let ms = time_raw.as_i64().or_else(|| time_raw.as_str().and_then(|s| s.trim().parse().ok())).ok_or_else(|| "CNINFO_SCHEMA_CHANGED: announcementTime".to_string())?;
        let announcement_at = announcement_ms_to_cst_date(ms).ok_or_else(|| format!("CNINFO_INVALID_ANNOUNCEMENT_TIME: {ms}"))?;
        let adjunct_url = obj.get("adjunctUrl").and_then(|x| x.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let adjunct_size = match obj.get("adjunctSize") {
            Some(serde_json::Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)).filter(|v| *v >= 0),
            Some(serde_json::Value::String(s)) => s.trim().parse::<i64>().ok().filter(|v| *v >= 0),
            _ => None,
        };
        let org_id = obj.get("orgId").and_then(|x| x.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let cat = category.map(str::to_string).or_else(|| obj.get("announcementType").and_then(|x| x.as_str()).map(str::to_string));
        let url_for_hash = adjunct_url.clone().unwrap_or_default();
        let hash = Some(metadata_fingerprint(&id, &title, &announcement_at, &url_for_hash, adjunct_size));
        by_id.insert(id.clone(), AnnouncementRow { announcement_id: id, security_code: stock_code.trim().to_string(), org_id, title, announcement_at, category: cat, adjunct_url, adjunct_size, source: "cninfo_public_query".to_string(), fetched_at: fetched_at.clone(), hash });
    }
    Ok(by_id.into_values().collect())
}

/// 解析巨潮证券检索 JSON，取与 6 位代码完全匹配的 orgId（只用于定向公告查询，不做全市场抓取）。
pub fn parse_cninfo_org_id_lookup(text: &str, stock_code: &str) -> Result<String, String> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("CNINFO_ORG_LOOKUP_INVALID_JSON: {e}"))?;
    let arr = v.as_array().ok_or_else(|| "CNINFO_ORG_LOOKUP_SCHEMA_CHANGED: expected array".to_string())?;
    for item in arr {
        let Some(obj) = item.as_object() else { continue; };
        let code = obj.get("code").and_then(|x| x.as_str()).unwrap_or("").trim();
        if code == stock_code {
            if let Some(org) = obj.get("orgId").and_then(|x| x.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
                return Ok(org.to_string());
            }
        }
    }
    Err(format!("CNINFO_ORG_ID_NOT_FOUND: {stock_code}"))
}

pub fn fetch_cninfo_org_id(stock_code: &str) -> Result<String, String> {
    if stock_code.len() != 6 || !stock_code.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("CNINFO_INVALID_STOCK_CODE: {stock_code}"));
    }
    let text = crate::core::data::http_post_form(CNINFO_TOP_SEARCH_URL, Some(CNINFO_REFERER), &[("keyWord", stock_code), ("maxNum", "10")], "cninfo_public_query", DatasetId::Announcements)
        .map_err(|e| format!("CNINFO_ORG_LOOKUP_FAILED: {e:#}"))?;
    parse_cninfo_org_id_lookup(&text, stock_code)
}

fn cninfo_column_for_code(code: &str) -> &'static str {
    if code.starts_with("92") || code.starts_with('4') || code.starts_with('8') {
        "bjse"
    } else if code.starts_with('6') || code.starts_with('5') || code.starts_with('9') {
        "sse"
    } else {
        "szse"
    }
}

pub fn build_cninfo_form_page(stock_code: &str, org_id: Option<&str>, category: Option<&str>, start_date: &str, end_date: &str, page_num: u32) -> Result<Vec<(String, String)>, String> {
    let code = stock_code.trim();
    if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) { return Err(format!("CNINFO_INVALID_STOCK_CODE: {stock_code}")); }
    if !valid_iso_date(start_date) || !valid_iso_date(end_date) || start_date > end_date { return Err("CNINFO_INVALID_DATE_RANGE".to_string()); }
    let stock = match org_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(org) => format!("{code},{org}"),
        None => code.to_string(),
    };
    let se_date = format!("{start_date}~{end_date}");
    Ok(vec![
        ("stock".into(), stock),
        ("tabName".into(), "fulltext".into()),
        ("pageSize".into(), CNINFO_PAGE_SIZE.to_string()),
        ("pageNum".into(), page_num.max(1).to_string()),
        ("column".into(), cninfo_column_for_code(code).into()),
        ("category".into(), category.unwrap_or("").to_string()),
        ("plate".into(), String::new()),
        ("seDate".into(), se_date),
        ("searchkey".into(), String::new()),
        ("secid".into(), String::new()),
        ("sortName".into(), String::new()),
        ("sortType".into(), String::new()),
        ("isHLtitle".into(), "true".into()),
    ])
}

#[cfg(test)]
pub fn build_cninfo_form(stock_code: &str, org_id: Option<&str>, category: Option<&str>, start_date: &str, end_date: &str) -> Result<Vec<(String, String)>, String> {
    build_cninfo_form_page(stock_code, org_id, category, start_date, end_date, 1)
}

/// opt-in 定向公告元数据查询（仅调用方显式传入代码/日期范围；默认路径不调用）。
pub fn fetch_cninfo_announcements(stock_code: &str, org_id: Option<&str>, category: Option<&str>, start_date: &str, end_date: &str) -> Result<Vec<AnnouncementRow>, String> {
    let resolved;
    let org = match org_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(o) => Some(o),
        None => { resolved = fetch_cninfo_org_id(stock_code)?; Some(resolved.as_str()) }
    };
    let mut by_id: BTreeMap<String, AnnouncementRow> = BTreeMap::new();
    for page_num in 1..=MAX_CNINFO_PAGES {
        let pairs = build_cninfo_form_page(stock_code, org, category, start_date, end_date, page_num)?;
        let refs: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let text = crate::core::data::http_post_form(CNINFO_QUERY_URL, Some(CNINFO_REFERER), &refs, "cninfo_public_query", DatasetId::Announcements)
            .map_err(|e| format!("CNINFO_FETCH_FAILED: {e:#}"))?;
        let has_more = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| v.get("hasMore").and_then(|h| h.as_bool()))
            .unwrap_or(false);
        let rows = parse_cninfo_announcements_payload(&text, stock_code, category)?;
        let count = rows.len();
        for row in rows {
            by_id.insert(row.announcement_id.clone(), row);
        }
        if !has_more && count < CNINFO_PAGE_SIZE as usize {
            break;
        }
        if count == 0 {
            break;
        }
    }
    Ok(by_id.into_values().collect())
}

/// 仅由显式 opt-in 路径调用；codes 为空不发起任何网络请求。
pub fn sync_cninfo_announcements_for_codes(db: &mut ShisuiDb, stock_codes: &[String], start_date: &str, end_date: &str) -> Vec<SourceSyncOutcome> {
    let mut out = Vec::new();
    for code in stock_codes {
        match fetch_cninfo_announcements(code, None, None, start_date, end_date).and_then(|rows| {
            if rows.is_empty() { return Err(format!("CNINFO_EMPTY_FOR_QUERY: {code}")); }
            let latest = rows.iter().map(|r| r.announcement_at.clone()).max();
            let n = db.upsert_announcements(&rows)?;
            Ok((n, latest))
        }) {
            Ok((rows, as_of)) => {
                let _ = db.record_sync_success(DatasetId::Announcements.as_str(), code, as_of.as_deref(), "cninfo_public_query");
                out.push(SourceSyncOutcome { source: format!("cninfo_public_query:{code}"), dataset: "Announcements".into(), ok: true, rows, as_of, status: "available".into(), error: None });
            }
            Err(e) => {
                let _ = db.record_sync_failure(DatasetId::Announcements.as_str(), code, "cninfo_public_query", &e);
                out.push(SourceSyncOutcome { source: format!("cninfo_public_query:{code}"), dataset: "Announcements".into(), ok: false, rows: 0, as_of: None, status: "missing".into(), error: Some(e) });
            }
        }
    }
    out
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ConstituentItemView {
    pub code: String, pub effective_from: String, pub effective_to: Option<String>,
    pub announced_at: Option<String>, pub observed_as_of: String, pub source: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ConstituentsView {
    pub status: String, pub reason: Option<String>, pub coverage_start: Option<String>,
    pub observed_as_of: Option<String>, pub source: Option<String>, pub count: usize,
    pub items: Vec<ConstituentItemView>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WeightItemView {
    pub code: String, pub weight: Option<f64>, pub weight_as_of: String, pub observed_as_of: String, pub source: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WeightsView {
    pub status: String, pub reason: Option<String>, pub weight_as_of: Option<String>,
    pub observed_as_of: Option<String>, pub source: Option<String>, pub count: usize,
    pub weighted_count: usize, pub total_weight: Option<f64>, pub items: Vec<WeightItemView>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BreadthView {
    pub status: String, pub reason: Option<String>, pub trade_date: Option<String>,
    pub latest_available_trade_date: Option<String>, pub universe_as_of: Option<String>,
    pub method_version: String, pub expected_count: i64, pub eligible_count: i64,
    pub above_count: Option<i64>, pub missing_count: i64, pub above_ma200_pct: Option<f64>, pub source: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FundShareItemView {
    pub fund_code: String, pub status: String, pub reason: Option<String>, pub trade_date: Option<String>,
    pub total_shares_10k: Option<String>, pub source: Option<String>, pub provisional: bool,
    pub share_delta_10k: Option<String>, pub estimated_net_flow_cny: Option<f64>,
    pub unit_nav: Option<f64>, pub nav_date: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EtfSharesView {
    pub status: String, pub reason: Option<String>, pub note: String, pub as_of: Option<String>,
    pub funds: Vec<FundShareItemView>, pub szse_status: String, pub szse_reason: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AnnouncementItemView {
    pub announcement_id: String, pub security_code: String, pub title: String, pub announcement_at: String,
    pub category: Option<String>, pub adjunct_url: Option<String>, pub adjunct_size: Option<i64>,
    pub source: String, pub hash: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AnnouncementsView {
    pub status: String, pub reason: Option<String>, pub security_code: Option<String>,
    pub knowledge_cutoff: String, pub count: usize, pub items: Vec<AnnouncementItemView>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FinancialsPitView {
    pub status: String, pub reason: Option<String>, pub coverage_start: String,
    pub knowledge_cutoff: String, pub coverage_partial: bool, pub coverage_reason: Option<String>,
    pub sample_code: Option<String>, pub reports_count: usize, pub latest_disclosed_at: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Hs300Evidence {
    pub index_code: String, pub as_of: String, pub knowledge_cutoff: String, pub generated_at: String,
    pub constituents: ConstituentsView, pub weights: WeightsView, pub breadth: BreadthView,
    pub etf_shares: EtfSharesView, pub announcements: AnnouncementsView, pub financials_pit: FinancialsPitView,
    pub gaps: Vec<String>, pub notes: Vec<String>,
}

fn push_gap(gaps: &mut Vec<String>, name: &str, status: &str, reason: &Option<String>) {
    if status != "available" {
        let r = reason.as_deref().unwrap_or(if status == "partial" { "PARTIAL" } else { "MISSING" });
        gaps.push(format!("{name}: {status}: {r}"));
    }
}

/// 只读构建沪深300研究证据：所有组件按 as_of + knowledge_cutoff 从本地 SQLite 过滤；
/// 缺数据/未同步/未覆盖均显式 missing/partial，绝不联网、不写库、不代填。
pub fn build_hs300_evidence(db: &ShisuiDb, as_of: &str, knowledge_cutoff: Option<&str>) -> Result<Hs300Evidence, String> {
    let as_of = as_of.trim();
    if !valid_iso_date(as_of) { return Err(format!("INVALID_AS_OF: {as_of}")); }
    let cutoff = knowledge_cutoff.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(as_of);
    if !valid_iso_date(cutoff) { return Err(format!("INVALID_KNOWLEDGE_CUTOFF: {cutoff}")); }
    if cutoff > as_of { return Err("KNOWLEDGE_CUTOFF_AFTER_AS_OF".to_string()); }
    let mut gaps = Vec::new();
    let mut notes = vec![
        FLOW_NOTE.to_string(),
        "广度口径：沪深300 PIT 成分等权 % above MA200（东财前复权 fqt=1，每只 >=200 个有效收盘样本）；缺失不计入分母也不当作未站上。".to_string(),
        "全市场 A 股广度本轮不做，保持 missing。".to_string(),
        "仅展示研究证据/缺口，不构成统一评分、买卖指令或收益承诺。".to_string(),
        "公告仅 opt-in 元数据查询，不下载/解析 PDF 正文、不重分发。".to_string(),
    ];

    let coverage_start = db.index_constituent_coverage_start(HS300_CODE)?;
    let (constituents, constituent_rows) = match db.query_index_constituents_at(HS300_CODE, as_of, Some(cutoff)) {
        Ok(rows) if !rows.is_empty() => {
            let observed = rows.iter().map(|r| r.observed_as_of.clone()).max();
            let source = rows.first().map(|r| r.source.clone());
            let items = rows.iter().map(|r| ConstituentItemView { code: r.con_code.clone(), effective_from: r.effective_from.clone(), effective_to: r.effective_to.clone(), announced_at: r.announced_at.clone(), observed_as_of: r.observed_as_of.clone(), source: r.source.clone() }).collect::<Vec<_>>();
            let view = ConstituentsView { status: "available".into(), reason: None, coverage_start: coverage_start.clone(), observed_as_of: observed, source, count: rows.len(), items };
            (view, rows)
        }
        Ok(_) => {
            let reason = if coverage_start.as_deref().is_some_and(|s| as_of < s) { "AS_OF_BEFORE_CONSTITUENT_COVERAGE_START" } else if cutoff < as_of { "NO_CONSTITUENT_KNOWN_AT_KNOWLEDGE_CUTOFF" } else { "NO_CONSTITUENT_SNAPSHOT_OR_ADJUSTMENT_EVENTS" };
            (ConstituentsView { status: "missing".into(), reason: Some(reason.into()), coverage_start: coverage_start.clone(), ..Default::default() }, Vec::new())
        }
        Err(e) => return Err(e),
    };
    push_gap(&mut gaps, "constituents", &constituents.status, &constituents.reason);

    let weights = match db.query_index_weights_latest(HS300_CODE, cutoff)? {
        rows if !rows.is_empty() => {
            let weighted_count = rows.iter().filter(|r| r.weight.is_some()).count();
            let count = rows.len();
            let weight_as_of = rows.iter().map(|r| r.weight_as_of.clone()).max();
            let observed_as_of = rows.iter().map(|r| r.observed_as_of.clone()).max();
            let source = rows.first().map(|r| r.source.clone());
            let total_weight = if weighted_count == count { Some(rows.iter().filter_map(|r| r.weight).sum::<f64>()) } else { None };
            let status = if weighted_count == count { "available" } else { "partial" };
            let reason = if weighted_count == count { None } else { Some("WEIGHT_VALUE_MISSING".to_string()) };
            let items = rows.iter().map(|r| WeightItemView { code: r.con_code.clone(), weight: r.weight, weight_as_of: r.weight_as_of.clone(), observed_as_of: r.observed_as_of.clone(), source: r.source.clone() }).collect();
            WeightsView { status: status.into(), reason, weight_as_of, observed_as_of, source, count, weighted_count, total_weight, items }
        }
        _ => WeightsView { status: "missing".into(), reason: Some("NO_WEIGHT_SNAPSHOT".into()), ..Default::default() },
    };
    push_gap(&mut gaps, "weights", &weights.status, &weights.reason);

    let breadth = match db.query_index_breadth_latest(HS300_CODE, as_of)? {
        Some(row) if row.trade_date == as_of => {
            let reason = match row.status.as_str() {
                "available" => None,
                "partial" => Some("PARTIAL_SAMPLE_COVERAGE".to_string()),
                _ => Some("NO_ELIGIBLE_MA200_SAMPLES".to_string()),
            };
            BreadthView { status: row.status.clone(), reason, trade_date: Some(row.trade_date.clone()), latest_available_trade_date: Some(row.trade_date), universe_as_of: Some(row.universe_as_of), method_version: row.method_version, expected_count: row.expected_count, eligible_count: row.eligible_count, above_count: row.above_count, missing_count: (row.expected_count - row.eligible_count).max(0), above_ma200_pct: row.pct, source: Some(row.source) }
        }
        Some(row) => BreadthView { status: "missing".into(), reason: Some("NO_BREADTH_FOR_AS_OF".into()), trade_date: None, latest_available_trade_date: Some(row.trade_date), method_version: BREADTH_METHOD_VERSION.into(), ..Default::default() },
        None => BreadthView { status: "missing".into(), reason: Some("NO_BREADTH_FOR_AS_OF".into()), method_version: BREADTH_METHOD_VERSION.into(), ..Default::default() },
    };
    push_gap(&mut gaps, "breadth", &breadth.status, &breadth.reason);

    let mut fund_codes: BTreeSet<String> = DEFAULT_FUND_CODES.iter().map(|s| s.to_string()).collect();
    for c in db.list_etf_share_fund_codes()? { fund_codes.insert(c); }
    let mut fund_items = Vec::new();
    for fund_code in fund_codes {
        let history = db.query_etf_share_history(&fund_code, cutoff, 5)?;
        let Some(latest) = history.last() else {
            fund_items.push(FundShareItemView { fund_code, status: "missing".into(), reason: Some("NO_SSE_SHARE_RECORD".into()), ..Default::default() });
            continue;
        };
        let nav_rows = db.query_etf_daily_nav(&fund_code).unwrap_or_default();
        let nav_row = nav_rows.iter().find(|r| r.trade_date == latest.trade_date);
        let nav = nav_row.and_then(|r| r.unit_nav).filter(|v| v.is_finite() && *v > 0.0);
        let nav_date = nav.map(|_| latest.trade_date.clone());
        let prev = if history.len() >= 2 { Some(&history[history.len() - 2]) } else { None };
        let adjacent = prev.map(|p| are_adjacent_trading_days(&p.trade_date, &latest.trade_date)).unwrap_or(false);
        let mut item = FundShareItemView {
            fund_code: fund_code.clone(), status: "available".into(), reason: None,
            trade_date: Some(latest.trade_date.clone()), total_shares_10k: Some(latest.total_shares_10k.clone()),
            source: Some(latest.source.clone()), provisional: latest.provisional,
            share_delta_10k: None, estimated_net_flow_cny: None, unit_nav: nav, nav_date,
        };
        if latest.trade_date != as_of {
            item.status = "stale".into();
            item.reason = Some("NO_FINALIZED_SHARE_FOR_AS_OF".into());
        } else {
            let est = estimate_share_flow(latest, prev, nav, item.nav_date.as_deref(), adjacent, false);
            item.share_delta_10k = est.share_delta_10k;
            item.estimated_net_flow_cny = est.estimated_net_flow_cny;
            if est.reason.is_some() {
                item.status = "partial".into();
                item.reason = est.reason;
            }
        }
        fund_items.push(item);
    }
    let any_available = fund_items.iter().any(|f| f.status == "available");
    let all_available = !fund_items.is_empty() && fund_items.iter().all(|f| f.status == "available");
    let reason = if all_available { None } else {
        let parts: Vec<String> = fund_items.iter().filter(|f| f.status != "available").map(|f| format!("{}:{}:{}", f.fund_code, f.status, f.reason.clone().unwrap_or_default())).collect();
        Some(if any_available { format!("PARTIAL: {}", parts.join("; ")) } else { parts.join("; ") })
    };
    let etf_status = if all_available { "available" } else if any_available { "partial" } else { "missing" };
    let etf_shares = EtfSharesView {
        status: etf_status.into(), reason: reason.clone(), note: FLOW_NOTE.into(), as_of: Some(as_of.to_string()),
        funds: fund_items.clone(), szse_status: "missing".into(), szse_reason: Some("SSE_ONLY_CONFIRMED_SOURCE_SZSE_UNAVAILABLE".into()),
    };
    for f in &fund_items {
        let name = format!("etf_shares.{}", f.fund_code);
        push_gap(&mut gaps, &name, &f.status, &f.reason);
    }
    gaps.push("etf_shares.szse: missing: SSE_ONLY_CONFIRMED_SOURCE_SZSE_UNAVAILABLE".into());

    let announcements = match constituent_rows.first() {
        None => AnnouncementsView { status: "missing".into(), reason: Some("NO_CONSTITUENT_FOR_ANNOUNCEMENT_QUERY".into()), security_code: None, knowledge_cutoff: cutoff.into(), count: 0, items: Vec::new() },
        Some(sample) => {
            let codes: Vec<String> = constituent_rows.iter().map(|c| c.con_code.clone()).collect();
            let all_rows = db.query_announcements_for_codes_at(&codes, cutoff, 20)?;
            if all_rows.is_empty() {
                AnnouncementsView { status: "missing".into(), reason: Some("ANNOUNCEMENT_METADATA_DISABLED_OR_EMPTY".into()), security_code: Some(sample.con_code.clone()), knowledge_cutoff: cutoff.into(), count: 0, items: Vec::new() }
            } else {
                let items = all_rows.iter().map(|r| AnnouncementItemView { announcement_id: r.announcement_id.clone(), security_code: r.security_code.clone(), title: r.title.clone(), announcement_at: r.announcement_at.clone(), category: r.category.clone(), adjunct_url: r.adjunct_url.clone(), adjunct_size: r.adjunct_size, source: r.source.clone(), hash: r.hash.clone() }).collect();
                AnnouncementsView { status: "available".into(), reason: None, security_code: Some(sample.con_code.clone()), knowledge_cutoff: cutoff.into(), count: all_rows.len(), items }
            }
        }
    };
    push_gap(&mut gaps, "announcements", &announcements.status, &announcements.reason);

    let coverage_start_fin = db.financial_coverage_start()?;
    let coverage_partial = !coverage_start_fin.is_empty() && cutoff < coverage_start_fin.as_str();
    let coverage_reason = coverage_partial.then(|| "PIT_PARTIAL_RESTATEMENTS_BEFORE_V3".to_string());
    let financials_pit = match constituent_rows.first() {
        None => FinancialsPitView { status: "missing".into(), reason: Some("NO_CONSTITUENT_SAMPLE_FOR_FINANCIALS".into()), coverage_start: coverage_start_fin, knowledge_cutoff: cutoff.into(), coverage_partial, coverage_reason, sample_code: None, reports_count: 0, latest_disclosed_at: None },
        Some(sample) => match db.query_stock_financial_versions_at(&sample.con_code, cutoff) {
            Ok(q) => {
                let reports = q.series.reports;
                let latest_disclosed_at = reports.iter().map(|r| r.disclosed_at.clone()).max().filter(|s| !s.is_empty());
                let reason = if let Some(ref partial_reason) = q.coverage_reason { Some(partial_reason.clone()) } else if reports.is_empty() { Some("NO_DISCLOSED_FINANCIALS_KNOWN_AT_CUTOFF".into()) } else { None };
                let status = if reports.is_empty() { "missing" } else if coverage_partial { "partial" } else { "available" };
                FinancialsPitView { status: status.into(), reason, coverage_start: q.coverage_start, knowledge_cutoff: q.knowledge_cutoff, coverage_partial, coverage_reason: q.coverage_reason, sample_code: Some(sample.con_code.clone()), reports_count: reports.len(), latest_disclosed_at }
            }
            Err(e) => FinancialsPitView { status: "missing".into(), reason: Some(e), coverage_start: coverage_start_fin, knowledge_cutoff: cutoff.into(), coverage_partial, coverage_reason, sample_code: Some(sample.con_code.clone()), reports_count: 0, latest_disclosed_at: None },
        }
    };
    push_gap(&mut gaps, "financials_pit", &financials_pit.status, &financials_pit.reason);
    if coverage_partial && !notes.iter().any(|n| n.contains("PIT_PARTIAL_RESTATEMENTS_BEFORE_V3")) {
        notes.push("PIT_PARTIAL_RESTATEMENTS_BEFORE_V3：v3 版本历史起点之前被 v2 覆盖的旧版本无法恢复，历史知识截止日查询只是部分覆盖。".to_string());
    }
    let _ = etf_shares.status.len();
    Ok(Hs300Evidence { index_code: HS300_CODE.into(), as_of: as_of.into(), knowledge_cutoff: cutoff.into(), generated_at: fetched_at_now(), constituents, weights, breadth, etf_shares, announcements, financials_pit, gaps, notes })
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SyncResearchOptions {
    pub as_of: Option<String>,
    /// 空 = 默认 ["csindex", "sse", "breadth"]；announcements 永不默认开启。
    pub sources: Vec<String>,
    pub fund_codes: Option<Vec<String>>,
    pub announcement_codes: Vec<String>,
    pub announcement_start: Option<String>,
    pub announcement_end: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SyncResearchReport {
    pub ok: bool, pub as_of: String, pub generated_at: String,
    pub results: Vec<SourceSyncOutcome>,
}

/// 统一同步入口：默认 csindex + sse + breadth；公告仅在显式 sources 包含 announcements 且提供 codes 时运行。
pub fn sync_research_data(db: &mut ShisuiDb, opts: &SyncResearchOptions) -> SyncResearchReport {
    let _sync_guard = match SyncFlightGuard::acquire() {
        Ok(g) => g,
        Err(e) => return SyncResearchReport { ok: false, as_of: opts.as_of.clone().unwrap_or_default(), generated_at: fetched_at_now(), results: vec![SourceSyncOutcome { source: "sync".into(), dataset: "all".into(), ok: false, rows: 0, as_of: None, status: "missing".into(), error: Some(e) }] },
    };
    if opts.fund_codes.as_ref().is_some_and(|v| v.len() > MAX_SYNC_CODES) {
        return SyncResearchReport { ok: false, as_of: opts.as_of.clone().unwrap_or_default(), generated_at: fetched_at_now(), results: vec![SourceSyncOutcome { source: "sync".into(), dataset: "EtfShares".into(), ok: false, rows: 0, as_of: None, status: "missing".into(), error: Some(format!("TOO_MANY_FUND_CODES: limit={MAX_SYNC_CODES}")) }] };
    }
    if opts.announcement_codes.len() > MAX_SYNC_CODES {
        return SyncResearchReport { ok: false, as_of: opts.as_of.clone().unwrap_or_default(), generated_at: fetched_at_now(), results: vec![SourceSyncOutcome { source: "sync".into(), dataset: "Announcements".into(), ok: false, rows: 0, as_of: None, status: "missing".into(), error: Some(format!("TOO_MANY_ANNOUNCEMENT_CODES: limit={MAX_SYNC_CODES}")) }] };
    }
    let as_of = match opts.as_of.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) if valid_iso_date(s) => s.to_string(),
        Some(s) => return SyncResearchReport { ok: false, as_of: s.to_string(), generated_at: fetched_at_now(), results: vec![SourceSyncOutcome { source: "sync".into(), dataset: "all".into(), ok: false, rows: 0, as_of: None, status: "missing".into(), error: Some(format!("INVALID_AS_OF: {s}")) }] },
        None => crate::core::data::current_kline_target().format("%Y-%m-%d").to_string(),
    };
    let requested: Vec<String> = if opts.sources.is_empty() { vec!["csindex".into(), "sse".into(), "breadth".into()] } else { opts.sources.iter().map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect() };
    let mut results = Vec::new();
    for src in requested {
        match src.as_str() {
            "csindex" | "constituents" | "weights" | "csindex_official" => results.extend(sync_csindex_snapshot(db)),
            "sse" | "etf_shares" | "sse_official" => results.extend(sync_sse_etf_shares(db, opts.fund_codes.as_deref())),
            "breadth" | "ma200" | "eastmoney" | "breadth_ma200" => results.push(sync_hs300_breadth(db, &as_of)),
            "announcements" | "cninfo" => {
                if opts.announcement_codes.is_empty() {
                    results.push(SourceSyncOutcome { source: "cninfo_public_query".into(), dataset: "Announcements".into(), ok: false, rows: 0, as_of: None, status: "missing".into(), error: Some("ANNOUNCEMENT_OPT_IN_REQUIRES_CODES".into()) });
                } else {
                    let end = opts.announcement_end.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&as_of).to_string();
                    let start = match opts.announcement_start.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                        Some(s) => s.to_string(),
                        None => chrono::NaiveDate::parse_from_str(&end, "%Y-%m-%d").ok().and_then(|d| d.checked_sub_days(chrono::Days::new(30))).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_else(|| end.clone()),
                    };
                    results.extend(sync_cninfo_announcements_for_codes(db, &opts.announcement_codes, &start, &end));
                }
            }
            other => results.push(SourceSyncOutcome { source: other.into(), dataset: "unknown".into(), ok: false, rows: 0, as_of: None, status: "missing".into(), error: Some(format!("UNKNOWN_RESEARCH_SOURCE: {other}")) }),
        }
    }
    let ok = !results.is_empty() && results.iter().all(|r| r.ok);
    SyncResearchReport { ok, as_of, generated_at: fetched_at_now(), results }
}

/// Tauri/--serve 只读命令：不联网、不写库；as_of 缺省取本地最新完整交易日。
pub fn get_hs300_research(as_of: Option<String>, knowledge_cutoff: Option<String>) -> Result<Hs300Evidence, String> {
    let data_dir = crate::core::store::data_dir();
    let db = ShisuiDb::open_at(&data_dir)?;
    let as_of = as_of.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| crate::core::data::current_kline_target().format("%Y-%m-%d").to_string());
    build_hs300_evidence(&db, &as_of, knowledge_cutoff.as_deref())
}

/// UI 手动同步：仅 hs300 默认范围（csindex+sse+breadth）；公告永不由此入口自动触发。
pub fn sync_research_data_for_ui(scope: Option<String>) -> Result<SyncResearchReport, String> {
    if let Some(s) = scope.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if s != "hs300" { return Err(format!("UNSUPPORTED_RESEARCH_SCOPE: {s}")); }
    }
    let data_dir = crate::core::store::data_dir();
    let mut db = ShisuiDb::open_at(&data_dir)?;
    let report = sync_research_data(&mut db, &SyncResearchOptions::default());
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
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

    fn kline_series(code: &str, start_day: i32, n: usize, rising: bool) -> Vec<StockDailyAdjRow> {
        let base = chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        (0..n).map(|i| {
            let d = base + chrono::Duration::days((start_day as usize + i) as i64);
            let close = if rising { 10.0 + i as f64 * 0.1 } else { 100.0 - i as f64 * 0.1 };
            StockDailyAdjRow { stock_code: code.into(), trade_date: d.format("%Y-%m-%d").to_string(), close, adj_kind: "qfq".into(), source: "eastmoney_qfq".into(), fetched_at: "x".into() }
        }).collect()
    }

    #[test]
    fn eastmoney_kline_parser_enforces_qfq_fixture_shape_and_market_mapping() {
        let payload = r#"{"data":{"code":"600519","name":"贵州茅台","klines":["2026-12-15,1520.00,1525.52,1530.00,1510.00,28976,4424914467.00","2026-12-16,1525.52,1530.00,1535.00,1520.00,30000,4500000000.00"]}}"#;
        let rows = parse_eastmoney_stock_kline_payload(payload, "600519").unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].trade_date, "2026-12-16");
        assert_eq!(rows[1].close, 1530.0);
        assert_eq!(rows[1].adj_kind, "qfq");
        assert_eq!(eastmoney_secid_for_stock("600519").unwrap(), "1.600519");
        assert_eq!(eastmoney_secid_for_stock("000001").unwrap(), "0.000001");
        let url = build_eastmoney_stock_kline_url("600519", 320, "2026-12-16").unwrap();
        assert!(url.contains("fqt=1") && url.contains("end=20261216") && url.contains("secid=1.600519"));
        assert!(parse_eastmoney_stock_kline_payload(r#"{"data":null}"#, "600519").is_err());
        assert!(parse_eastmoney_stock_kline_payload(r#"{"data":{"code":"000001","klines":["2026-12-16,1,2,1,1,1,1"]}}"#, "600519").is_err());
        assert!(parse_eastmoney_stock_kline_payload(r#"{"data":{"code":"600519","klines":["2026-12-16,1,-2,1,1,1,1"]}}"#, "600519").is_err());
    }

    #[test]
    fn hs300_ma200_breadth_is_partial_or_missing_without_fabricating_zeros() {
        let latest = chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap() + chrono::Duration::days(199);
        let as_of = latest.format("%Y-%m-%d").to_string();
        let constituents: Vec<ResearchIndexConstituent> = ["600519", "000001", "000002"].iter().map(|c| ResearchIndexConstituent { index_code: HS300_CODE.into(), con_code: (*c).into(), effective_from: "2025-01-01".into(), effective_to: None, announced_at: None, observed_as_of: "2025-01-01".into(), source: "x".into(), fetched_at: "x".into() }).collect();
        let mut map = BTreeMap::new();
        map.insert("600519".to_string(), kline_series("600519", 0, 200, true));
        map.insert("000001".to_string(), kline_series("000001", 0, 200, false));
        let partial = compute_ma200_breadth_from_series(&constituents, &map, &as_of);
        assert_eq!(partial.status, "partial");
        assert_eq!(partial.expected_count, 3);
        assert_eq!(partial.eligible_count, 2);
        assert_eq!(partial.missing_count, 1);
        assert_eq!(partial.above_count, Some(1));
        assert_eq!(partial.above_ma200_pct, Some(50.0));
        assert_eq!(partial.reason.as_deref(), Some("PARTIAL_SAMPLE_COVERAGE"));
        // 只有 199 根 -> 不足样本；缺失不得当作未站上
        let mut map_short = BTreeMap::new();
        map_short.insert("600519".to_string(), kline_series("600519", 0, 199, true));
        let missing = compute_ma200_breadth_from_series(&constituents[..1], &map_short, &as_of);
        assert_eq!(missing.status, "missing");
        assert_eq!(missing.eligible_count, 0);
        assert_eq!(missing.above_count, None);
        assert_eq!(missing.above_ma200_pct, None);
        assert_eq!(missing.reason.as_deref(), Some("NO_ELIGIBLE_MA200_SAMPLES"));
        // 最后样本日不是 as_of（停牌/陈旧）不得使用
        let mut stale_rows = kline_series("600519", 0, 200, true);
        stale_rows.last_mut().unwrap().trade_date = "2025-12-31".into();
        let mut stale_map = BTreeMap::new();
        stale_map.insert("600519".to_string(), stale_rows);
        assert_eq!(compute_ma200_breadth_from_series(&constituents[..1], &stale_map, &as_of).status, "missing");
        // 非前复权不得混入
        let mut bad_adj = kline_series("600519", 0, 200, true);
        for r in &mut bad_adj { r.adj_kind = "none".into(); }
        let mut bad_map = BTreeMap::new();
        bad_map.insert("600519".to_string(), bad_adj);
        assert_eq!(compute_ma200_breadth_from_series(&constituents[..1], &bad_map, &as_of).status, "missing");
    }

    #[test]
    fn cninfo_metadata_parser_uses_cst_dates_dedupes_ids_and_never_fetches_pdf() {
        let t1 = chrono::Utc.with_ymd_and_hms(2026, 3, 20, 16, 30, 0).unwrap().timestamp_millis();
        let t2 = chrono::Utc.with_ymd_and_hms(2026, 3, 20, 15, 59, 59).unwrap().timestamp_millis();
        let payload = format!(r#"{{"totalAnnouncement":3,"announcements":[{{"announcementId":"A1","announcementTitle":"2025年年度报告","announcementTime":{t1},"adjunctUrl":"finalpage/2026-03-21/A1.PDF","adjunctSize":1975076,"orgId":"gssz0000001","announcementType":"category_ndbg_szsh"}},{{"announcementId":"A2","announcementTitle":"临时公告","announcementTime":{t2}}},{{"announcementId":"A1","announcementTitle":"2025年年度报告（更新）","announcementTime":{t1},"adjunctUrl":"finalpage/2026-03-21/A1.PDF","adjunctSize":1975076}}]}}"#);
        let rows = parse_cninfo_announcements_payload(&payload, "000001", None).unwrap();
        assert_eq!(rows.len(), 2, "announcement_id 去重");
        let a1 = rows.iter().find(|r| r.announcement_id == "A1").unwrap();
        assert_eq!(a1.announcement_at, "2026-03-21", "UTC 16:30 必须换算到 Asia/Shanghai 次日");
        assert_eq!(a1.adjunct_url.as_deref(), Some("finalpage/2026-03-21/A1.PDF"));
        assert_eq!(a1.adjunct_size, Some(1975076));
        assert_eq!(a1.hash.as_ref().unwrap().len(), 64);
        let a2 = rows.iter().find(|r| r.announcement_id == "A2").unwrap();
        assert_eq!(a2.announcement_at, "2026-03-20");
        assert!(parse_cninfo_announcements_payload(r#"{"announcements":null}"#, "000001", None).unwrap().is_empty());
        let bad = format!(r#"{{"announcements":[{{"announcementId":"A1","announcementTime":{t1}}}]}}"#);
        assert!(parse_cninfo_announcements_payload(&bad, "000001", None).is_err());
        let form = build_cninfo_form("000001", Some("gssz0000001"), Some("category_ndbg_szsh"), "2026-01-01", "2026-03-31").unwrap();
        assert!(form.iter().any(|(k, v)| k == "stock" && v == "000001,gssz0000001"));
        assert!(form.iter().any(|(k, v)| k == "seDate" && v == "2026-01-01~2026-03-31"));
        assert!(form.iter().any(|(k, v)| k == "column" && v == "szse"));
        let sh_form = build_cninfo_form("600519", None, None, "2026-01-01", "2026-03-31").unwrap();
        assert!(sh_form.iter().any(|(k, v)| k == "column" && v == "sse"));
        let bj_form = build_cninfo_form("920001", None, None, "2026-01-01", "2026-03-31").unwrap();
        assert!(bj_form.iter().any(|(k, v)| k == "column" && v == "bjse"));
        assert!(parse_constituents_csv("index_code,con_code,effective_from,announced_at,observed_as_of,source\n000300,\"600519,2025-01-02,2024-12-20,2025-01-02,x\n").is_err());
        assert!(build_cninfo_form("000001", None, None, "2026-04-01", "2026-03-01").is_err());
        assert!(build_cninfo_form("000001;drop", None, None, "2026-03-01", "2026-04-01").is_err());
        let lookup = r#"[{"code":"000001","orgId":"gssz0000001","category":"A股"},{"code":"159919","orgId":"other"}]"#;
        assert_eq!(parse_cninfo_org_id_lookup(lookup, "000001").unwrap(), "gssz0000001");
        assert!(parse_cninfo_org_id_lookup(lookup, "600519").unwrap_err().contains("CNINFO_ORG_ID_NOT_FOUND"));
        assert!(parse_cninfo_org_id_lookup("{}", "000001").is_err());
    }

    #[test]
    fn evidence_builder_reports_missing_and_never_invents_data_on_empty_db() {
        let dir = TempDir::new("evidence-empty");
        let db = ShisuiDb::open_at(&dir.0).unwrap();
        let ev = build_hs300_evidence(&db, "2026-12-16", None).unwrap();
        assert_eq!(ev.constituents.status, "missing");
        assert_eq!(ev.weights.status, "missing");
        assert_eq!(ev.breadth.status, "missing");
        assert_eq!(ev.breadth.above_count, None);
        assert_eq!(ev.breadth.above_ma200_pct, None);
        assert_eq!(ev.etf_shares.status, "missing");
        assert_eq!(ev.etf_shares.szse_status, "missing");
        assert!(ev.etf_shares.note.contains("份额变动估算，非官方净流入"));
        assert_eq!(ev.etf_shares.funds[0].fund_code, "510300");
        assert_eq!(ev.etf_shares.funds[0].estimated_net_flow_cny, None);
        assert_eq!(ev.announcements.status, "missing");
        assert_eq!(ev.financials_pit.status, "missing");
        assert!(!ev.gaps.is_empty());
        assert!(ev.notes.iter().any(|n| n.contains("全市场 A 股广度")));
        assert!(build_hs300_evidence(&db, "2026-12-16", Some("2026-12-17")).is_err(), "cutoff 不得晚于 as_of");
        assert!(build_hs300_evidence(&db, "bad-date", None).is_err());
    }

    #[test]
    fn evidence_builder_joins_pit_constituents_weights_breadth_flow_announcements_and_partial_coverage() {
        let dir = TempDir::new("evidence-full");
        let mut db = ShisuiDb::open_at(&dir.0).unwrap();
        db.upsert_index_constituents(&[ResearchIndexConstituent { index_code: HS300_CODE.into(), con_code: "600519".into(), effective_from: "2025-01-01".into(), effective_to: None, announced_at: Some("2024-12-20".into()), observed_as_of: "2025-01-01".into(), source: "csindex_notice".into(), fetched_at: "x".into() }]).unwrap();
        db.upsert_index_weights(&[ResearchIndexWeight { index_code: HS300_CODE.into(), con_code: "600519".into(), weight_as_of: "2026-11-30".into(), weight: Some(2.5), source: "csindex_official".into(), observed_as_of: "2026-11-30".into(), fetched_at: "x".into() }]).unwrap();
        db.upsert_index_breadth_daily(&IndexBreadthDailyRow { index_code: HS300_CODE.into(), trade_date: "2026-12-16".into(), universe_as_of: "2026-12-16".into(), method_version: BREADTH_METHOD_VERSION.into(), expected_count: 1, eligible_count: 1, above_count: Some(1), pct: Some(100.0), status: "available".into(), source: "computed:eastmoney_kline+csindex_pit".into(), calculated_at: "2026-12-16T16:00:00+08:00".into() }).unwrap();
        let share = |date: &str, vol: &str| EtfShareDailyRow { fund_code: "510300".into(), trade_date: date.into(), total_shares_10k: vol.into(), unit: "10k".into(), source: "sse_official".into(), provisional: false, fetched_at: "2026-12-16T18:00:00+08:00".into(), available_at: Some(date.into()) };
        db.upsert_etf_share_daily(&[share("2026-12-15", "5993238.77"), share("2026-12-16", "6000000.00")]).unwrap();
        db.upsert_etf_daily_nav("510300", &[crate::core::db::EtfDailyNavRow { fund_code: "510300".into(), trade_date: "2026-12-16".into(), close: None, amount_yi: None, unit_nav: Some(4.0), acc_nav: None, is_dividend_day: Some(false), premium_pct: None, source: "eastmoney_fund".into(), fetched_at: "x".into() }], "eastmoney_fund").unwrap();
        let report = crate::core::research::FinancialReport { version: "v".into(), code: "600519".into(), market: String::new(), company: String::new(), period: "2025-12-31".into(), disclosed_at: "2026-03-21".into(), report_version: "annual".into(), currency: "CNY".into(), unit: "元".into(), scope: "consolidated".into(), announcement_url: "x".into(), normalized: true, industry: None, is_financial_sector: None, roe: None, dividend_cash: None, total_shares: None, fields: BTreeMap::new(), notes: Vec::new() };
        db.upsert_stock_financials(&[report], "eastmoney_f10").unwrap();
        db.upsert_announcements(&[AnnouncementRow { announcement_id: "A1".into(), security_code: "600519".into(), org_id: Some("g".into()), title: "年度报告".into(), announcement_at: "2026-03-21".into(), category: Some("category_ndbg_szsh".into()), adjunct_url: Some("finalpage/x.PDF".into()), adjunct_size: Some(100), source: "cninfo_public_query".into(), fetched_at: "x".into(), hash: Some("h".into()) }]).unwrap();
        // v3 coverage starts at migration day; this fixture fixes as_of=2026-12-16, so pin the
        // fresh test DB migration day to the same date to avoid a midnight-rollover flake.
        {
            let raw = rusqlite::Connection::open(dir.0.join("shisui.db")).expect("open fixture db");
            raw.execute(
                "UPDATE schema_migrations SET applied_at = '2026-12-16T00:00:00+08:00' WHERE version = 3",
                [],
            )
            .expect("pin v3 coverage day");
        }
        let ev = build_hs300_evidence(&db, "2026-12-16", None).unwrap();
        assert_eq!(ev.constituents.status, "available");
        assert_eq!(ev.constituents.coverage_start.as_deref(), Some("2025-01-01"));
        assert_eq!(ev.weights.status, "available");
        assert_eq!(ev.weights.total_weight, Some(2.5));
        assert_eq!(ev.weights.weight_as_of.as_deref(), Some("2026-11-30"));
        assert_eq!(ev.breadth.status, "available");
        assert_eq!(ev.breadth.above_ma200_pct, Some(100.0));
        let fund = &ev.etf_shares.funds[0];
        assert_eq!(fund.status, "available", "2026-12-15/16 应为相邻交易日；reason={:?}", fund.reason);
        assert_eq!(fund.share_delta_10k.as_deref(), Some("6761.23"));
        assert!(fund.estimated_net_flow_cny.is_some());
        assert_eq!(fund.total_shares_10k.as_deref(), Some("6000000.00"));
        assert_eq!(ev.announcements.status, "available");
        assert_eq!(ev.financials_pit.status, "available");
        assert_eq!(ev.financials_pit.reports_count, 1);
        // cutoff 早于 v3 覆盖起点：必须显式部分覆盖；且 2025-01-01 财报尚未披露 -> missing
        let early = build_hs300_evidence(&db, "2026-12-16", Some("2025-01-01")).unwrap();
        assert!(early.financials_pit.coverage_partial);
        assert_eq!(early.financials_pit.coverage_reason.as_deref(), Some("PIT_PARTIAL_RESTATEMENTS_BEFORE_V3"));
        assert_eq!(early.financials_pit.status, "missing");
        assert_eq!(early.weights.status, "missing", "cutoff 早于权重观察日时不得泄漏未来权重");
        assert_eq!(early.etf_shares.status, "missing", "cutoff 早于份额可得日时不得泄漏未来份额");
        assert_eq!(early.constituents.count, 1, "公告在 cutoff 前已知且生效日未到也应可用");
        assert!(early.notes.iter().any(|n| n.contains("PIT_PARTIAL_RESTATEMENTS_BEFORE_V3")));
    }

    #[test]
    fn prev_provisional_or_bad_unit_is_rejected_and_cross_year_adjacent_days_work() {
        let mk = |date: &str, prov: bool, unit: &str, shares: &str| EtfShareDailyRow {
            fund_code: "510300".into(),
            trade_date: date.into(),
            total_shares_10k: shares.into(),
            unit: unit.into(),
            source: "sse_official".into(),
            provisional: prov,
            fetched_at: "2026-12-16T18:00:00+08:00".into(),
            available_at: Some(date.into()),
        };
        let latest = mk("2026-12-16", false, "10k", "100.00");
        assert_eq!(
            estimate_share_flow(&latest, Some(&mk("2026-12-15", true, "10k", "99.00")), Some(4.0), Some("2026-12-16"), true, false).reason.as_deref(),
            Some("PROVISIONAL_SHARES_NOT_FINAL")
        );
        assert_eq!(
            estimate_share_flow(&latest, Some(&mk("2026-12-15", false, "share", "99.00")), Some(4.0), Some("2026-12-16"), true, false).reason.as_deref(),
            Some("UNSUPPORTED_SHARE_UNIT")
        );

        let cal_dir = TempDir::new("cross-year-adj");
        let write_cal = |year: i32, days: &[&str]| {
            let f = serde_json::json!({
                "year": year,
                "market": "cn",
                "source": "exchange_notice",
                "source_urls": ["https://www.sse.com.cn/"],
                "published_at": "2025-12-01",
                "generated_at": "2025-12-01T00:00:00+08:00",
                "inferred": false,
                "open_days": days,
            });
            std::fs::write(cal_dir.0.join(format!("{year}.json")), f.to_string()).unwrap();
        };
        write_cal(2025, &["2025-12-30", "2025-12-31"]);
        write_cal(2026, &["2026-01-05", "2026-01-06"]);
        assert!(are_adjacent_trading_days_in(&cal_dir.0, "2025-12-31", "2026-01-05"));
        assert!(!are_adjacent_trading_days_in(&cal_dir.0, "2025-12-30", "2026-01-05"));
    }

    #[test]
    fn announcements_across_constituents_return_newest_without_alphabetical_starvation() {
        let dir = TempDir::new("ann-multi-code");
        let mut db = ShisuiDb::open_at(&dir.0).unwrap();
        let mut cons = Vec::new();
        for code in ["000001", "600519"] {
            cons.push(crate::core::db::ResearchIndexConstituent {
                index_code: HS300_CODE.into(),
                con_code: code.into(),
                effective_from: "2025-01-01".into(),
                effective_to: None,
                announced_at: Some("2025-01-01".into()),
                observed_as_of: "2026-12-16".into(),
                source: "csindex_official".into(),
                fetched_at: "2026-12-16T18:00:00+08:00".into(),
            });
        }
        db.upsert_index_constituents(&cons).unwrap();
        let mut anns = Vec::new();
        for i in 0..25 {
            anns.push(AnnouncementRow {
                announcement_id: format!("old-{i:02}"),
                security_code: "000001".into(),
                org_id: Some("org1".into()),
                title: "旧公告".into(),
                announcement_at: format!("2026-01-{:02}", (i % 25) + 1),
                category: None,
                adjunct_url: Some("https://static.cninfo.com.cn/a.pdf".into()),
                adjunct_size: None,
                source: "cninfo".into(),
                fetched_at: "2026-12-16T18:00:00+08:00".into(),
                hash: Some("h".into()),
            });
        }
        anns.push(AnnouncementRow {
            announcement_id: "newest-600519".into(),
            security_code: "600519".into(),
            org_id: Some("org2".into()),
            title: "最新公告".into(),
            announcement_at: "2026-12-15".into(),
            category: None,
            adjunct_url: Some("https://static.cninfo.com.cn/b.pdf".into()),
            adjunct_size: None,
            source: "cninfo".into(),
            fetched_at: "2026-12-16T18:00:00+08:00".into(),
            hash: Some("h2".into()),
        });
        db.upsert_announcements(&anns).unwrap();
        let ev = build_hs300_evidence(&db, "2026-12-16", None).unwrap();
        assert_eq!(ev.announcements.items.first().map(|i| i.announcement_id.as_str()), Some("newest-600519"));
    }

    #[test]
    fn sync_orchestrator_never_calls_announcements_without_opt_in_codes() {
        let dir = TempDir::new("sync-optin");
        let mut db = ShisuiDb::open_at(&dir.0).unwrap();
        let rep = sync_research_data(&mut db, &SyncResearchOptions { as_of: Some("2026-12-16".into()), sources: vec!["announcements".into()], ..Default::default() });
        assert!(!rep.ok);
        assert_eq!(rep.results.len(), 1);
        assert_eq!(rep.results[0].error.as_deref(), Some("ANNOUNCEMENT_OPT_IN_REQUIRES_CODES"));
        assert_eq!(rep.results[0].status, "missing");
        let bad = sync_research_data(&mut db, &SyncResearchOptions { as_of: Some("bad".into()), ..Default::default() });
        assert!(!bad.ok);
        assert!(bad.results[0].error.as_ref().unwrap().contains("INVALID_AS_OF"));
        let unknown = sync_research_data(&mut db, &SyncResearchOptions { as_of: Some("2026-12-16".into()), sources: vec!["unknown".into()], ..Default::default() });
        assert!(unknown.results[0].error.as_ref().unwrap().contains("UNKNOWN_RESEARCH_SOURCE"));
    }
}
