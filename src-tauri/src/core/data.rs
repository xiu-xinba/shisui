//! 数据层：新浪（主）+ 东方财富 push2ex / 乐咕（备）直连，无 Python 依赖。
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use serde_json::Value;

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

/// 本次行情抓取是否用到了旧日期缓存（用于前端提示，不静默伪装成当日数据）。
static STALE_CACHE_USED: AtomicBool = AtomicBool::new(false);

// ---------- 结构体 ----------
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IndexPoint {
    pub date: String,
    pub close: f64,
    pub volume: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ValuationRow {
    pub name: String,
    pub value: f64,
    pub pct: f64,       // 0..1，10 年点位分位
    pub as_of: String,  // 该指数最后一条 K 线日期（YYYY-MM-DD）
    pub hist: Vec<u32>, // 20 档价格分布（近 10 年收盘价直方图）
    pub min: f64,
    pub max: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct PeRow {
    pub name: String,
    pub pe: f64,
    pub pct: f64,      // 近 10 年 PE 分位 0..1
    pub as_of: String, // PE 序列最后一条日期（YYYY-MM-DD）
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MarginInfo {
    pub rzye_yi: f64,        // 融资余额（亿元）
    pub pct_float: f64,      // 融资余额 / 流通市值（%）
    pub chg20: f64,          // 融资余额 20 日变化（比例）
    pub net_buy_10d_yi: f64, // 近 10 日融资净买入（亿元，负为净卖出）
    #[serde(default)] // 兼容旧缓存中缺少该字段的 JSON
    pub as_of: String, // 最新一行 DIM_DATE 的日期（YYYY-MM-DD）
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DividendInfo {
    pub dy: f64,    // 股息率（总股本口径，%）
    pub chg20: f64, // 相对约 20 个交易日前的股息率变化（百分点）
    pub date: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ErpInfo {
    pub erp: f64, // 盈利收益率(1/PE) − 10Y 国债收益率（百分点）
    pub pct: f64, // 近 10 年分位 0..1
}

#[derive(Clone, Debug, Serialize)]
pub struct IndexQuote {
    pub name: String,
    pub price: f64,
    pub pct: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct RiskItem {
    pub level: &'static str, // 警示 / 关注
    pub text: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct MarketSnapshot {
    pub trade_date: String,
    pub idx_points: Vec<IndexPoint>,
    pub last_price: f64,
    pub last_pct: f64,
    pub adv: u32,
    pub dec: u32,
    pub flat: u32,
    pub amount_yi: f64, // 两市成交额（亿元）
    pub vol_pct: f64,   // 上证量能 120 日分位 0..1
    pub valuations: Vec<ValuationRow>,
    pub pe_rows: Vec<PeRow>,
    pub margin: Option<MarginInfo>,
    pub dividend: Option<DividendInfo>,
    pub etf_vol_pct: Option<f64>, // 宽基ETF(510300) 60日成交量分位
    pub bond10: Option<f64>,
    pub bond_as_of: Option<String>, // 10Y 国债序列最后日期（YYYY-MM-DD）
    pub erp: Option<ErpInfo>,
    pub indices: Vec<IndexQuote>,
    pub spread20: Option<f64>, // 上证50 − 创业板50 的 20 日收益差；抓取失败为 None
    pub temperature: f64,
    pub band: &'static str,
    pub risks: Vec<RiskItem>,
    pub source_note: String,
    pub stale: bool,
}

// ---------- HTTP ----------
fn http_text(url: &str, referer: Option<&str>) -> Result<String> {
    let mut req = ureq::get(url)
        .set("User-Agent", UA)
        .timeout(Duration::from_secs(15));
    if let Some(r) = referer {
        req = req.set("Referer", r);
    }
    let resp = req.call().map_err(|e| anyhow!("{url}: {e}"))?;
    resp.into_string().map_err(|e| anyhow!("{url}: {e}"))
}

fn http_text_gbk(url: &str, referer: Option<&str>) -> Result<String> {
    let mut req = ureq::get(url)
        .set("User-Agent", UA)
        .timeout(Duration::from_secs(15));
    if let Some(r) = referer {
        req = req.set("Referer", r);
    }
    let resp = req.call().map_err(|e| anyhow!("{url}: {e}"))?;
    let mut raw = Vec::new();
    resp.into_reader()
        .read_to_end(&mut raw)
        .map_err(|e| anyhow!("{url}: {e}"))?;
    let (text, _, _) = encoding_rs::GBK.decode(&raw);
    Ok(text.into_owned())
}

// ---------- 新浪：K线 ----------
/// symbol 形如 sh000300 / sh510300；返回近 datalen 个交易日的日线（不复权）。
fn sina_kline_uncached(symbol: &str, datalen: u32) -> Result<Vec<IndexPoint>> {
    let url = format!(
        "https://money.finance.sina.com.cn/quotes_service/api/json_v2.php/CN_MarketData.getKLineData?symbol={symbol}&scale=240&ma=no&datalen={datalen}"
    );
    let text = http_text(&url, Some("https://finance.sina.com.cn/"))?;
    let arr: Value = serde_json::from_str(text.trim())
        .with_context(|| format!("sina kline 解析失败: {}", text.chars().take(80).collect::<String>()))?;
    let mut out = Vec::new();
    for row in arr.as_array().ok_or_else(|| anyhow!("sina kline 非数组"))? {
        let day = row["day"].as_str().unwrap_or_default().to_string();
        let close = row["close"].as_str().unwrap_or("0").parse::<f64>().unwrap_or(0.0);
        let volume = row["volume"].as_str().unwrap_or("0").parse::<f64>().unwrap_or(0.0);
        if !day.is_empty() && close > 0.0 {
            out.push(IndexPoint { date: day, close, volume });
        }
    }
    if out.is_empty() {
        return Err(anyhow!("sina kline 返回空数据"));
    }
    Ok(out)
}

// ---------- 新浪：快照（GBK 编码） ----------
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SinaQuote {
    pub name: String,
    pub price: f64,
    pub pct: f64,
    pub amount_wan: f64, // 成交额（万元）
}

/// symbols 形如 s_sh000001（简称行情：名称,现价,涨跌,涨跌幅,成交量(手),成交额(万元)）
fn sina_quotes_uncached(symbols: &[&str]) -> Result<Vec<SinaQuote>> {
    let url = format!("https://hq.sinajs.cn/list={}", symbols.join(","));
    let text = http_text_gbk(&url, Some("https://finance.sina.com.cn/"))?;
    let mut out = Vec::new();
    for line in text.lines() {
        let Some(start) = line.find('"') else { continue };
        let Some(end) = line.rfind('"') else { continue };
        if end <= start + 1 {
            continue;
        }
        let body = &line[start + 1..end];
        let fields: Vec<&str> = body.split(',').collect();
        if fields.len() < 6 {
            continue;
        }
        out.push(SinaQuote {
            name: fields[0].to_string(),
            price: fields[1].parse().unwrap_or(0.0),
            pct: fields[3].parse().unwrap_or(0.0),
            amount_wan: fields[5].parse().unwrap_or(0.0),
        });
    }
    if out.is_empty() {
        return Err(anyhow!("sina quotes 返回空"));
    }
    Ok(out)
}

pub fn sina_quotes(symbols: &[&str]) -> Result<Vec<SinaQuote>> {
    let key = format!("quotes_{}", symbols.join("_"));
    cached_json(&key, || sina_quotes_uncached(symbols))
}

// ---------- 东方财富：涨跌分布 ----------
pub struct Breadth {
    pub adv: u32,
    pub dec: u32,
    pub flat: u32,
    pub date: String,
}

pub fn breadth_em() -> Result<Breadth> {
    let url = "https://push2ex.eastmoney.com/getTopicZDFenBu?ut=7eea3edcaed734bea9cbfc24409ed989&dpt=wz.ztzt";
    let text = http_text(url, Some("https://quote.eastmoney.com/"))?;
    let v: Value = serde_json::from_str(&text)?;
    let data = v.get("data").ok_or_else(|| anyhow!("push2ex 无 data"))?;
    let qdate = data["qdate"].as_i64().unwrap_or(0);
    let date = if qdate > 0 {
        let s = qdate.to_string();
        if s.len() == 8 {
            format!("{}-{}-{}", &s[0..4], &s[4..6], &s[6..8])
        } else {
            s
        }
    } else {
        String::new()
    };
    let fenbu = data["fenbu"]
        .as_array()
        .ok_or_else(|| anyhow!("push2ex 无 fenbu"))?;
    let (mut adv, mut dec, mut flat) = (0u32, 0u32, 0u32);
    for bucket in fenbu {
        if let Some(obj) = bucket.as_object() {
            for (k, val) in obj {
                let n = val.as_u64().unwrap_or(0) as u32;
                let key: i32 = k.parse().unwrap_or(0);
                if key > 0 {
                    adv += n;
                } else if key < 0 {
                    dec += n;
                } else {
                    flat += n;
                }
            }
        }
    }
    Ok(Breadth { adv, dec, flat, date })
}

/// 判断字符串是否已是 YYYY-MM-DD（只校验形状，不校验自然日合法性）。
fn is_iso_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[0..4].iter().all(|c| c.is_ascii_digit())
        && b[4] == b'-'
        && b[5..7].iter().all(|c| c.is_ascii_digit())
        && b[7] == b'-'
        && b[8..10].iter().all(|c| c.is_ascii_digit())
}

/// 把数据源里的常见日期格式统一成 YYYY-MM-DD。
///
/// - `20261111` -> `2026-11-11`
/// - `2026-11-12 00:00:00` -> `2026-11-12`
/// - `2026-11-11` 保持不变
/// - 空或无法识别时原样返回，避免伪造日期。
fn normalize_date(raw: &str) -> String {
    let s = raw.trim();
    if s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()) {
        return format!("{}-{}-{}", &s[0..4], &s[4..6], &s[6..8]);
    }
    if let Some(head) = s.get(..10) {
        if is_iso_date(head) {
            return head.to_string();
        }
    }
    raw.to_string()
}

/// 从乐咕涨跌家数页面提取截至日期。
///
/// 当前页面用 `<span class="market-activity-time">2026-11-13 15:00:00</span>`
/// 展示日期，旧实现依赖的“统计日期”文案已不存在。
fn parse_legu_date(html: &str) -> Option<String> {
    const MARKER: &str = "market-activity-time";
    let start = html.find(MARKER)? + MARKER.len();
    let after_marker = &html[start..];
    let text_start = after_marker.find('>')? + 1;
    let text = &after_marker[text_start..];
    let text_end = text.find('<')?;
    let raw = text[..text_end].trim();
    let head = raw.get(..10)?;
    if is_iso_date(head) {
        Some(normalize_date(head))
    } else {
        None
    }
}

// ---------- 乐咕：涨跌家数兜底（HTML 表格） ----------
pub fn breadth_legu() -> Result<Breadth> {
    let html = http_text(
        "https://legulegu.com/stockdata/market-activity",
        Some("https://legulegu.com/"),
    )?;
    let cap = |label: &str| -> Option<u32> {
        let pat = format!("{label}</td>");
        let idx = html.find(&pat)?;
        let rest = &html[idx + pat.len()..];
        let re_start = rest.find("<td")?;
        let re_end = rest[re_start..].find('>')? + re_start + 1;
        let cell = &rest[re_end..];
        let cell_end = cell.find('<')?;
        cell[..cell_end].trim().parse().ok()
    };
    let adv = cap("上涨").ok_or_else(|| anyhow!("legu 无上涨家数"))?;
    let dec = cap("下跌").ok_or_else(|| anyhow!("legu 无下跌家数"))?;
    let flat = cap("平盘").unwrap_or(0);
    let date = parse_legu_date(&html).unwrap_or_default();
    Ok(Breadth { adv, dec, flat, date })
}

// ---------- 指标计算 ----------
fn today_yyyymmdd() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let days = secs / 86400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}{m:02}{d:02}")
}

fn cache_dir() -> std::path::PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
    let dir = std::path::PathBuf::from(base)
        .join("ashare-quant")
        .join("cache");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn sanitize_key(key: &str) -> String {
    key.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

/// 当日 JSON 缓存：命中直接返回；抓取失败回退到最近一次旧缓存。
pub fn cached_json<T: Serialize + serde::de::DeserializeOwned>(
    key: &str,
    fetch: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let dir = cache_dir();
    let today = today_yyyymmdd();
    let file = dir.join(format!("{}_{}.json", sanitize_key(key), today));
    if let Ok(text) = std::fs::read_to_string(&file) {
        if let Ok(v) = serde_json::from_str::<T>(&text) {
            return Ok(v);
        }
    }
    match fetch() {
        Ok(v) => {
            if let Ok(text) = serde_json::to_string(&v) {
                let _ = std::fs::write(&file, text);
            }
            Ok(v)
        }
        Err(e) => {
            // 回退：同 key 的最近日期缓存
            let prefix = format!("{}_", sanitize_key(key));
            let mut best: Option<(String, std::path::PathBuf)> = None;
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for ent in rd.flatten() {
                    let name = ent.file_name().to_string_lossy().to_string();
                    if name.starts_with(&prefix) && name.ends_with(".json") {
                        let stem = name.trim_end_matches(".json").to_string();
                        let date = stem.rsplitn(2, '_').next().unwrap_or_default().to_string();
                        let better = best.as_ref().map(|b| date > b.0).unwrap_or(true);
                        if better {
                            best = Some((date, ent.path()));
                        }
                    }
                }
            }
            if let Some((_, path)) = best {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    if let Ok(v) = serde_json::from_str::<T>(&text) {
                        STALE_CACHE_USED.store(true, Ordering::SeqCst);
                        return Ok(v);
                    }
                }
            }
            Err(e)
        }
    }
}

/// 清空缓存目录（刷新按钮调用）
pub fn clear_cache() {
    STALE_CACHE_USED.store(false, Ordering::SeqCst);
    let dir = cache_dir();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for ent in rd.flatten() {
            if ent.path().extension().map(|e| e == "json").unwrap_or(false) {
                let _ = std::fs::remove_file(ent.path());
            }
        }
    }
}

/// 中证指数日线 PE 序列（2011 年起）：date(YYYYMMDD), PE
fn csindex_pe_series_uncached(code: &str) -> Result<Vec<(String, f64)>> {
    let end = today_yyyymmdd();
    let url = format!(
        "https://www.csindex.com.cn/csindex-home/perf/index-perf?indexCode={code}&startDate=20050101&endDate={end}"
    );
    let text = http_text(&url, Some("https://www.csindex.com.cn/"))?;
    let v: Value = serde_json::from_str(&text)?;
    let mut out = Vec::new();
    if let Some(rows) = v["data"].as_array() {
        for r in rows {
            let d = r["tradeDate"].as_str().unwrap_or_default();
            let pe = r["peg"].as_f64().or_else(|| {
                r["peg"].as_str().and_then(|s| s.parse::<f64>().ok())
            });
            if let (false, Some(pe)) = (d.is_empty(), pe) {
                if pe > 0.0 {
                    out.push((d.to_string(), pe));
                }
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    if out.is_empty() {
        return Err(anyhow!("csindex {code} 无 PE 数据"));
    }
    Ok(out)
}

/// 中债 10 年期国债收益率序列（近期，降序接口转升序）
fn bond10_series_uncached() -> Result<Vec<(String, f64)>> {
    let url = "https://datacenter-web.eastmoney.com/api/data/v1/get?reportName=RPTA_WEB_TREASURYYIELD&columns=ALL&sortColumns=SOLAR_DATE&sortTypes=-1&pageNumber=1&pageSize=5000";
    let text = http_text(url, Some("https://data.eastmoney.com/"))?;
    let v: Value = serde_json::from_str(&text)?;
    let mut out = Vec::new();
    if let Some(rows) = v["result"]["data"].as_array() {
        for r in rows {
            let raw = r["SOLAR_DATE"].as_str().unwrap_or_default();
            let date: String = raw.chars().take(10).filter(|c| *c != '-').collect();
            if let Some(y) = r["EMM00166466"].as_f64() {
                out.push((date, y));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    if out.is_empty() {
        return Err(anyhow!("国债收益率无数据"));
    }
    Ok(out)
}

fn cell_f64(cell: &calamine::Data) -> Option<f64> {
    match cell {
        calamine::Data::Float(v) => Some(*v),
        calamine::Data::Int(v) => Some(*v as f64),
        _ => None,
    }
}

/// 中证指数估值文件（含 PE1 与股息率1），文件仅含近约 20 个交易日
fn csindex_indicator_uncached(code: &str) -> Result<Vec<(String, f64, f64)>> {
    use calamine::Reader;
    let url = format!(
        "https://oss-ch.csindex.com.cn/static/html/csindex/public/uploads/file/autofile/indicator/{code}indicator.xls"
    );
    let resp = ureq::get(&url)
        .set("User-Agent", UA)
        .timeout(Duration::from_secs(20))
        .call()
        .map_err(|e| anyhow!("{url}: {e}"))?;
    let mut bytes = Vec::new();
    resp.into_reader()
        .read_to_end(&mut bytes)
        .map_err(|e| anyhow!("{url}: {e}"))?;
    let mut wb = calamine::open_workbook_auto_from_rs(std::io::Cursor::new(bytes))
        .map_err(|e| anyhow!("xls 解析失败: {e}"))?;
    let range = wb
        .worksheet_range_at(0)
        .ok_or_else(|| anyhow!("无工作表"))?
        .map_err(|e| anyhow!("读取工作表失败: {e}"))?;
    let mut out = Vec::new();
    for row in range.rows().skip(1) {
        let date = match row.first() {
            Some(calamine::Data::Int(i)) => i.to_string(),
            Some(calamine::Data::Float(f)) => format!("{:.0}", f),
            Some(calamine::Data::String(s)) => s.trim().to_string(),
            _ => continue,
        };
        let pe = row.get(6).and_then(cell_f64);
        let dy = row.get(8).and_then(cell_f64);
        if let (Some(pe), Some(dy)) = (pe, dy) {
            out.push((date, pe, dy));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    if out.is_empty() {
        return Err(anyhow!("{code} 估值文件无数据"));
    }
    Ok(out)
}

/// 解析两融历史：取最新一行，并用第 21 行计算 20 日变化。
///
/// 接口返回空数组或缺少 result.data 时返回 Err，绝不对 rows[0] 直接索引，
/// 避免 panic 把整个行情请求/报告进程带崩。
fn parse_margin(v: &Value) -> Result<MarginInfo> {
    let rows = v["result"]["data"]
        .as_array()
        .ok_or_else(|| anyhow!("两融无数据"))?;
    let latest = rows
        .first()
        .ok_or_else(|| anyhow!("两融数据为空"))?;
    let rzye = latest["RZYE"].as_f64().unwrap_or(0.0);
    let pct_float = latest["RZYEZB"].as_f64().unwrap_or(0.0);
    let net_buy_10d = latest["RZJME10D"].as_f64().unwrap_or(0.0);
    let as_of = normalize_date(latest["DIM_DATE"].as_str().unwrap_or_default());
    let chg20 = if rows.len() >= 21 {
        let old = rows[20]["RZYE"].as_f64().unwrap_or(rzye);
        if old > 0.0 { rzye / old - 1.0 } else { 0.0 }
    } else {
        0.0
    };
    Ok(MarginInfo {
        rzye_yi: rzye / 1e8,
        pct_float,
        chg20,
        net_buy_10d_yi: net_buy_10d / 1e8,
        as_of,
    })
}

/// 两融：融资余额（亿）、占流通市值、20 日变化
fn margin_info_uncached() -> Result<MarginInfo> {
    let url = "https://datacenter-web.eastmoney.com/api/data/v1/get?reportName=RPTA_RZRQ_LSHJ&columns=ALL&sortColumns=dim_date&sortTypes=-1&pageNumber=1&pageSize=30";
    let text = http_text(url, Some("https://data.eastmoney.com/"))?;
    let v: Value = serde_json::from_str(&text)?;
    parse_margin(&v)
}

/// 价格直方图：把序列按 min..max 分成 bins 档，返回各档计数与区间。
pub fn histogram(values: &[f64], bins: usize) -> (Vec<u32>, f64, f64) {
    if values.is_empty() {
        return (vec![0; bins], 0.0, 0.0);
    }
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    for &v in values {
        min = min.min(v);
        max = max.max(v);
    }
    let span = (max - min).max(1e-9);
    let mut hist = vec![0u32; bins];
    for &v in values {
        let idx = (((v - min) / span) * bins as f64).floor() as usize;
        hist[idx.min(bins - 1)] += 1;
    }
    (hist, min, max)
}

pub fn percentile_last(series: &[f64]) -> f64 {
    let Some(&last) = series.last() else { return 0.0 };
    if series.is_empty() {
        return 0.0;
    }
    let le = series.iter().filter(|&&v| v <= last).count();
    le as f64 / series.len() as f64
}

fn sma_last(series: &[f64], n: usize) -> Option<f64> {
    if series.len() < n {
        return None;
    }
    let sum: f64 = series[series.len() - n..].iter().sum();
    Some(sum / n as f64)
}

fn annual_vol(series: &[f64], window: usize) -> f64 {
    if series.len() < 3 {
        return 0.0;
    }
    let tail_start = series.len().saturating_sub(window + 1);
    let tail = &series[tail_start..];
    let rets: Vec<f64> = tail.windows(2).map(|w| w[1] / w[0] - 1.0).collect();
    if rets.len() < 2 {
        return 0.0;
    }
    let mean = rets.iter().sum::<f64>() / rets.len() as f64;
    let var = rets.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (rets.len() as f64 - 1.0);
    var.sqrt() * 242.0_f64.sqrt()
}

pub fn temp_band(t: f64) -> &'static str {
    if t > 70.0 {
        "过热"
    } else if t < 30.0 {
        "冷却"
    } else {
        "中性"
    }
}

fn build_risks(close: &[f64]) -> Vec<RiskItem> {
    let mut items = Vec::new();
    if close.len() < 70 {
        return items;
    }
    let day_ret = close[close.len() - 1] / close[close.len() - 2] - 1.0;
    if day_ret <= -0.03 {
        items.push(RiskItem {
            level: "警示",
            text: format!("指数单日大跌 {:.1}%，出现急跌行情，注意控制仓位", day_ret * 100.0),
        });
    }
    if let Some(ma20) = sma_last(close, 20) {
        let below = *close.last().unwrap_or(&0.0) < ma20;
        let streak = close[close.len() - 6..]
            .windows(2)
            .all(|w| w[1] < w[0]);
        if below && streak {
            items.push(RiskItem {
                level: "警示",
                text: "指数处于 MA20 下方且连续 5 日下跌，短线情绪偏弱".into(),
            });
        }
    }
    let vol = annual_vol(close, 20);
    if vol > 0.30 {
        items.push(RiskItem {
            level: "关注",
            text: format!("近 20 日年化波动率 {:.0}%，波动显著放大", vol * 100.0),
        });
    }
    items
}

// ---------- 汇总抓取 ----------
const VALUATION_SYMBOLS: &[(&str, &str)] = &[
    ("sh000300", "沪深300"),
    ("sh000905", "中证500"),
    ("sz399673", "创业板50"),
];

/// 两市成交额（亿元）：只统计“上证指数”和“深证成指”两个快照。
///
/// 快照里还有沪深300、上证50、中证500、创业板50，用 `contains("上证")` 之类的宽匹配
/// 会把上证50 重复计入。这里按名称精确匹配；两个名称都缺失时返回 0，不影响行情页其余数据。
fn turnover_yi(quotes: &[SinaQuote]) -> f64 {
    quotes
        .iter()
        .filter(|q| {
            let name = q.name.trim();
            name == "上证指数" || name == "深证成指"
        })
        .map(|q| q.amount_wan / 10_000.0) // 万元 → 亿元
        .sum()
}

pub fn fetch_market() -> Result<MarketSnapshot> {
    STALE_CACHE_USED.store(false, Ordering::SeqCst);
    let mut notes: Vec<&str> = Vec::new();

    // 硬失败项并行执行：任一失败仍然按原来的 context 返回 Err。
    let (hs300_result, quotes_result, breadth_result, sh_index_result) =
        std::thread::scope(|s| {
            let hs300 =
                s.spawn(|| sina_kline("sh000300", 2500).context("沪深300 历史拉取失败"));
            let quotes = s.spawn(|| {
                sina_quotes(&[
                    "s_sh000001", "s_sz399001", "s_sh000300",
                    "s_sh000016", "s_sh000905", "s_sz399673",
                ])
                .context("新浪快照拉取失败")
            });
            let breadth = s.spawn(|| -> Result<(Breadth, &'static str)> {
                match breadth_em() {
                    Ok(b) => Ok((b, "东财")),
                    Err(_) => Ok((breadth_legu().context("涨跌家数双源均失败")?, "乐咕")),
                }
            });
            let sh_index =
                s.spawn(|| sina_kline("sh000001", 130).context("上证指数历史拉取失败"));
            (
                hs300.join().unwrap(),
                quotes.join().unwrap(),
                breadth.join().unwrap(),
                sh_index.join().unwrap(),
            )
        });

    let hs300 = hs300_result?;
    notes.push("新浪K线");
    let quotes = quotes_result?;
    let (breadth, breadth_note) = breadth_result?;
    notes.push(breadth_note);
    let sh_index = sh_index_result?;

    let amount_yi = turnover_yi(&quotes);
    let mut last_pct = 0.0f64;
    for q in &quotes {
        if q.name.contains("沪深300") {
            // 新浪返回的涨跌幅为百分数（如 -0.59），统一换算为小数
            last_pct = q.pct / 100.0;
        }
    }
    let last_price = hs300.last().map(|p| p.close).unwrap_or(0.0);

    // 宽基指数快照（结构分化展示）
    let mut indices = Vec::new();
    for wanted in ["上证指数", "上证50", "沪深300", "中证500", "创业板50"] {
        if let Some(q) = quotes.iter().find(|q| q.name == wanted) {
            indices.push(IndexQuote {
                name: q.name.clone(),
                price: q.price,
                pct: q.pct / 100.0,
            });
        }
    }

    // 软失败项并行执行：单项失败维持现状（跳过 / None / 空表）。
    // 沪深300 长历史已在硬失败组获取，估值第一项复用它，避免重复拉同一缓存 key。
    let (
        valuation_fetches,
        pe_fetches,
        bond_result,
        margin_result,
        dividend_result,
        etf_result,
        spread_a_result,
        spread_b_result,
    ) = std::thread::scope(|s| {
        let mut valuation_handles = Vec::with_capacity(VALUATION_SYMBOLS.len() - 1);
        for (symbol, _) in &VALUATION_SYMBOLS[1..] {
            valuation_handles.push(s.spawn(move || sina_kline(symbol, 2500)));
        }

        let pe_handles: Vec<_> = [
            ("000300", "沪深300"),
            ("000905", "中证500"),
            ("000016", "上证50"),
        ]
        .iter()
        .map(|(code, _)| s.spawn(move || csindex_pe_series(code)))
        .collect();

        let bond_handle = s.spawn(bond10_series);
        let margin_handle = s.spawn(margin_info);
        let dividend_handle = s.spawn(|| csindex_indicator("000300"));
        let etf_handle = s.spawn(|| sina_kline("sh510300", 60));

        let spread_a = s.spawn(|| sina_kline("sh000016", 30));
        let spread_b = s.spawn(|| sina_kline("sz399673", 30));

        let valuations: Vec<Result<Vec<IndexPoint>>> = valuation_handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect();
        let pe_rows: Vec<Result<Vec<(String, f64)>>> =
            pe_handles.into_iter().map(|h| h.join().unwrap()).collect();
        let bond = bond_handle.join().unwrap();
        let margin = margin_handle.join().unwrap();
        let dividend = dividend_handle.join().unwrap();
        let etf = etf_handle.join().unwrap();
        let spread_a = spread_a.join().unwrap();
        let spread_b = spread_b.join().unwrap();
        (
            valuations,
            pe_rows,
            bond,
            margin,
            dividend,
            etf,
            spread_a,
            spread_b,
        )
    });

    // 20 日结构分化：上证50 相对 创业板50 的收益差
    let ret20 = |points: &[IndexPoint]| -> Option<f64> {
        if points.len() >= 21 {
            Some(points[points.len() - 1].close / points[points.len() - 21].close - 1.0)
        } else {
            None
        }
    };
    let spread20 = match (spread_a_result, spread_b_result) {
        (Ok(a), Ok(b)) => match (ret20(&a), ret20(&b)) {
            (Some(ra), Some(rb)) => Some(ra - rb),
            _ => None,
        },
        _ => None,
    };

    // 量能分位：上证指数成交量 120 日分位
    let vols: Vec<f64> = sh_index.iter().map(|p| p.volume).collect();
    let vol_pct = percentile_last(&vols[vols.len().saturating_sub(120)..]);

    // 5) 估值（10 年点位分位）
    let mut valuations = Vec::new();
    for (index, (_symbol, name)) in VALUATION_SYMBOLS.iter().enumerate() {
        let points_result = if index == 0 {
            Ok(hs300.clone())
        } else {
            valuation_fetches[index - 1]
                .as_ref()
                .cloned()
                .map_err(|e| anyhow::anyhow!("{e}"))
        };
        let Ok(points) = points_result else { continue };
        let closes: Vec<f64> = points.iter().map(|p| p.close).collect();
        let (hist, min, max) = histogram(&closes, 20);
        let as_of = points
            .last()
            .map(|p| normalize_date(&p.date))
            .unwrap_or_default();
        valuations.push(ValuationRow {
            name: name.to_string(),
            value: *closes.last().unwrap_or(&0.0),
            pct: percentile_last(&closes),
            as_of,
            hist,
            min,
            max,
        });
    }

    // 6.5) 估值锚增强：PE 分位 / 股债性价比 / 两融杠杆
    let mut pe_rows = Vec::new();
    let mut hs_pe_series: Vec<(String, f64)> = Vec::new();
    let pe_names = ["沪深300", "中证500", "上证50"];
    for (result, name) in pe_fetches.into_iter().zip(pe_names) {
        if let Ok(series) = result {
            let vals: Vec<f64> = series.iter().rev().take(2500).map(|x| x.1).collect();
            if let (Some(last), false) = (vals.first(), vals.is_empty()) {
                let le = vals.iter().filter(|v| *v <= last).count();
                let pct = le as f64 / vals.len() as f64;
                let as_of = series
                    .last()
                    .map(|(d, _)| normalize_date(d))
                    .unwrap_or_default();
                pe_rows.push(PeRow { name: name.to_string(), pe: *last, pct, as_of });
                if name == "沪深300" {
                    hs_pe_series = series;
                }
            }
        }
    }

    let bond_series = bond_result.ok();
    let bond10 = bond_series.as_ref().and_then(|s| s.last().map(|x| x.1));
    let bond_as_of = bond_series
        .as_ref()
        .and_then(|s| s.last())
        .map(|(d, _)| normalize_date(d))
        .filter(|d| !d.is_empty());
    let erp = match (&bond_series, hs_pe_series.is_empty()) {
        (Some(bs), false) => {
            use std::collections::HashMap;
            let map: HashMap<&str, f64> =
                bs.iter().map(|(d, y)| (d.as_str(), *y)).collect();
            let mut erps: Vec<f64> = Vec::new();
            for (d, pe) in hs_pe_series.iter().rev().take(2500) {
                if let Some(y) = map.get(d.as_str()) {
                    erps.push(100.0 / pe - y);
                }
            }
            erps.first().map(|cur| ErpInfo {
                erp: *cur,
                pct: erps.iter().filter(|v| *v <= cur).count() as f64 / erps.len() as f64,
            })
        }
        _ => None,
    };
    let margin = margin_result.ok();
    let dividend = dividend_result.ok().and_then(|rows| {
        if rows.len() < 2 {
            return None;
        }
        let last = rows.last()?;
        let first = rows.first()?;
        Some(DividendInfo {
            dy: last.2,
            chg20: last.2 - first.2,
            date: normalize_date(&last.0),
        })
    });
    let etf_vol_pct = etf_result.ok().map(|pts| {
        let vols: Vec<f64> = pts.iter().map(|p| p.volume).collect();
        let last = *vols.last().unwrap_or(&0.0);
        let le = vols.iter().filter(|v| **v <= last).count();
        le as f64 / vols.len().max(1) as f64
    });

    // 6) 温度与风险
    let total = (breadth.adv + breadth.dec) as f64;
    let adv_ratio = if total > 0.0 { breadth.adv as f64 / total } else { 0.5 };
    let closes: Vec<f64> = hs300.iter().map(|p| p.close).collect();
    let above_ma60 = sma_last(&closes, 60).map(|m| last_price > m).unwrap_or(false);
    let temperature = 0.4 * adv_ratio * 100.0 + 0.3 * vol_pct * 100.0 + 0.3 * if above_ma60 { 65.0 } else { 35.0 };
    let temperature = (temperature * 10.0).round() / 10.0;
    let risks = build_risks(&closes);

    let trade_date = if !breadth.date.is_empty() {
        breadth.date.clone()
    } else {
        hs300.last().map(|p| p.date.clone()).unwrap_or_default()
    };
    let stale = STALE_CACHE_USED.load(Ordering::SeqCst);
    if stale {
        notes.push("部分数据为旧缓存");
    }

    Ok(MarketSnapshot {
        trade_date,
        idx_points: hs300,
        last_price,
        last_pct,
        adv: breadth.adv,
        dec: breadth.dec,
        flat: breadth.flat,
        amount_yi,
        vol_pct,
        valuations,
        pe_rows,
        margin,
        dividend,
        etf_vol_pct,
        bond10,
        bond_as_of,
        erp,
        indices,
        spread20,
        temperature,
        band: temp_band(temperature),
        risks,
        source_note: notes.join(" · "),
        stale,
    })
}

// ---------- 带当日缓存的公开接口 ----------
pub fn sina_kline(symbol: &str, datalen: u32) -> Result<Vec<IndexPoint>> {
    cached_json(&format!("kline_{symbol}_{datalen}"), || {
        sina_kline_uncached(symbol, datalen)
    })
}

pub fn csindex_pe_series(code: &str) -> Result<Vec<(String, f64)>> {
    cached_json(&format!("pe_{code}"), || csindex_pe_series_uncached(code))
}

pub fn bond10_series() -> Result<Vec<(String, f64)>> {
    cached_json("bond10", bond10_series_uncached)
}

pub fn margin_info() -> Result<MarginInfo> {
    cached_json("margin", margin_info_uncached)
}

pub fn csindex_indicator(code: &str) -> Result<Vec<(String, f64, f64)>> {
    cached_json(&format!("div_{code}"), || csindex_indicator_uncached(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quote(name: &str, amount_wan: f64) -> SinaQuote {
        SinaQuote {
            name: name.to_string(),
            amount_wan,
            ..Default::default()
        }
    }

    /// 两市成交额只算上证指数 + 深证成指，不得把上证50 重复计入。
    #[test]
    fn turnover_counts_only_sh_and_sz_index() {
        let quotes = vec![
            quote("上证指数", 77_061_417.0),
            quote("深证成指", 88_505_404.0),
            quote("上证50", 13_004_832.0),
        ];
        let got = turnover_yi(&quotes);
        assert!(
            (got - 16_556.68).abs() <= 0.01,
            "两市成交额应约为 16556.68 亿，实际 {got}"
        );
        assert!(
            got < 16_600.0,
            "不应包含上证50 的约 1300 亿，实际 {got}"
        );
    }

    /// 空列表、只有宽基指数时返回 0；名称两侧空白仍可识别。
    #[test]
    fn turnover_ignores_other_indices_and_empty() {
        assert_eq!(turnover_yi(&[]), 0.0);
        let quotes = vec![
            quote("沪深300", 12_345_678.0),
            quote("中证500", 9_876_543.0),
            quote("上证50", 13_004_832.0),
        ];
        assert_eq!(turnover_yi(&quotes), 0.0);

        let padded = vec![quote(" 上证指数 ", 10_000.0)];
        assert!((turnover_yi(&padded) - 1.0).abs() < 1e-9);
    }

    /// 空数组 / 缺少 data 必须返回 Err，不能索引 rows[0] 导致 panic。
    #[test]
    fn parse_margin_rejects_empty_and_missing_data() {
        let empty = serde_json::json!({"result": {"data": []}});
        let err = parse_margin(&empty).expect_err("空数组必须返回错误而不是 panic");
        assert!(
            format!("{err:#}").contains("两融数据为空"),
            "错误应说明数据为空：{err:#}"
        );

        let missing = serde_json::json!({"result": {}});
        assert!(parse_margin(&missing).is_err());

        let null_data = serde_json::json!({"result": {"data": null}});
        assert!(parse_margin(&null_data).is_err());
    }

    /// 合法 fixture：最新行取字段，第 21 行算 20 日变化；不足 21 行时 chg20 为 0。
    #[test]
    fn parse_margin_reads_latest_row_and_20d_change() {
        let mut rows = Vec::new();
        for i in 0..21 {
            let rzye = if i == 0 {
                2_000_000_000.0
            } else if i == 20 {
                1_600_000_000.0
            } else {
                1_800_000_000.0
            };
            rows.push(serde_json::json!({
                "RZYE": rzye,
                "RZYEZB": if i == 0 { 2.5 } else { 2.0 },
                "RZJME10D": if i == 0 { -1_500_000_000.0 } else { 0.0 },
                "DIM_DATE": if i == 0 { "2026-11-12 00:00:00" } else { "2026-11-11 00:00:00" },
            }));
        }
        let v = serde_json::json!({"result": {"data": rows}});
        let info = parse_margin(&v).expect("合法 fixture 应解析成功");
        assert!((info.rzye_yi - 20.0).abs() < 1e-9);
        assert!((info.pct_float - 2.5).abs() < 1e-9);
        assert!((info.net_buy_10d_yi + 15.0).abs() < 1e-9);
        assert!((info.chg20 - 0.25).abs() < 1e-9);
        assert_eq!(info.as_of, "2026-11-12");

        let short = serde_json::json!({"result": {"data": [
            {"RZYE": 100_000_000.0, "RZYEZB": 1.0, "RZJME10D": 0.0}
        ]}});
        let one = parse_margin(&short).expect("单行也应解析成功");
        assert!((one.rzye_yi - 1.0).abs() < 1e-9);
        assert_eq!(one.chg20, 0.0);
        assert_eq!(one.as_of, "");
    }

    /// 中证 PE 返回 20261111，两融 DIM_DATE 带时间，均在展示前统一为 YYYY-MM-DD。
    #[test]
    fn normalize_date_handles_common_formats() {
        assert_eq!(normalize_date("20261111"), "2026-11-11");
        assert_eq!(normalize_date("2026-11-12 00:00:00"), "2026-11-12");
        assert_eq!(normalize_date("2026-11-11"), "2026-11-11");
        assert_eq!(normalize_date(""), "");
        assert_eq!(normalize_date("not-a-date"), "not-a-date");
        assert_eq!(normalize_date("2026/11/11"), "2026/11/11");
    }

    /// 乐咕页面已不再有“统计日期”，日期在 market-activity-time 的文本里。
    #[test]
    fn parse_legu_date_reads_market_activity_time() {
        let html = r#"<div class="market-activity-meta"><span class="market-activity-time">2026-11-13 15:00:00</span></div>"#;
        assert_eq!(parse_legu_date(html).as_deref(), Some("2026-11-13"));

        let missing = r#"<div class="market-activity-meta">上涨 1234 家</div>"#;
        assert_eq!(parse_legu_date(missing), None);
        assert_eq!(parse_legu_date(""), None);
    }

    /// 旧缓存里的 MarginInfo 没有 as_of，反序列化必须继续可用。
    #[test]
    fn margin_info_old_cache_without_as_of_still_loads() {
        let old = serde_json::json!({
            "rzye_yi": 20.0,
            "pct_float": 2.5,
            "chg20": 0.25,
            "net_buy_10d_yi": -15.0,
        });
        let info: MarginInfo = serde_json::from_value(old).expect("旧缓存应可反序列化");
        assert_eq!(info.as_of, "");
    }
}

