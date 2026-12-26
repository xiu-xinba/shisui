//! 宏观/估值/ETF/组合与市场快照（T5 纯移动自 core/data.rs；外部路径由 core::data 重导出保持兼容）。
#![allow(unused_imports)]
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Read;
use std::time::Duration;
use super::valuation;
use super::*;

/// A 股全市场不可能上涨/下跌/平盘三者全为 0；带日期也视为缺失。
pub fn breadth_counts_ok(b: &Breadth) -> bool {
    u64::from(b.adv) + u64::from(b.dec) + u64::from(b.flat) > 0
}
pub fn breadth_em() -> Result<Breadth> {
    let url = "https://push2ex.eastmoney.com/getTopicZDFenBu?ut=7eea3edcaed734bea9cbfc24409ed989&dpt=wz.ztzt";
    let text = http_text(
        url,
        Some("https://quote.eastmoney.com/"),
        "eastmoney",
        crate::core::source_registry::DatasetId::Breadth,
    )?;
    let v: Value = serde_json::from_str(&text)?;
    parse_breadth_em(&v)
}
/// 解析东财涨跌分布；空数组、无效 bucket、全 0 都视为缺失，不返回伪造的 0/0/0。
pub fn parse_breadth_em(v: &Value) -> Result<Breadth> {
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
    if !is_iso_date(&date) {
        return Err(anyhow!("push2ex 缺少有效交易日期（qdate={qdate}）"));
    }
    let fenbu = data["fenbu"]
        .as_array()
        .ok_or_else(|| anyhow!("push2ex 无 fenbu"))?;
    let (mut adv, mut dec, mut flat) = (0u32, 0u32, 0u32);
    let (mut seen_adv, mut seen_dec, mut seen_flat) = (false, false, false);
    let mut valid_buckets = 0usize;
    let mut total_count = 0u64;
    for bucket in fenbu {
        let Some(obj) = bucket.as_object() else {
            continue;
        };
        for (k, val) in obj {
            let Ok(key) = k.parse::<i32>() else {
                continue;
            };
            let Some(n) = val.as_u64() else {
                continue;
            };
            valid_buckets += 1;
            total_count = total_count.saturating_add(n);
            let n = n.min(u32::MAX as u64) as u32;
            if key > 0 {
                seen_adv = true;
                adv = adv.saturating_add(n);
            } else if key < 0 {
                seen_dec = true;
                dec = dec.saturating_add(n);
            } else {
                seen_flat = true;
                flat = flat.saturating_add(n);
            }
        }
    }
    if valid_buckets == 0 || total_count == 0 || !(seen_adv && seen_dec && seen_flat) {
        return Err(anyhow!("push2ex 无有效/完整 fenbu bucket"));
    }
    Ok(Breadth { adv, dec, flat, date })
}
/// 判断字符串是否已是 YYYY-MM-DD（只校验形状，不校验自然日合法性）。
pub fn is_iso_date(s: &str) -> bool {
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}
/// A5：原始展示与估值共用评估日/取值域/同日去重规则；最新候选无效则不回退。
pub fn bond_display(series: &[(String, f64)], eval: &str) -> Option<(String, f64)> {
    let last_date = series
        .iter()
        .map(|(d, _)| normalize_date(d))
        .filter(|d| !d.is_empty() && d.as_str() <= eval)
        .max()?;
    let mut vals: Vec<f64> = Vec::new();
    for (_, v) in series.iter().filter(|(d, _)| normalize_date(d) == last_date) {
        if !vals.iter().any(|u| (*u - *v).abs() < 1e-9) { vals.push(*v); }
    }
    if vals.len() != 1 { return None; }
    series
        .iter()
        .find(|(d, _)| normalize_date(d) == last_date)
        .map(|(_, v)| *v)
        .filter(|v| v.is_finite() && *v > 0.0 && *v <= crate::core::valuation::YIELD_MAX)
        .map(|v| (last_date, v))
}
/// 把数据源里的常见日期格式统一成 YYYY-MM-DD。
///
/// - `20261111` -> `2026-11-11`
/// - `2026-11-12 00:00:00` -> `2026-11-12`
/// - `2026-11-11` 保持不变
/// - 空或无法识别时原样返回，避免伪造日期。
pub fn normalize_date(raw: &str) -> String {
    let s = raw.trim();
    if s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()) {
        if let Ok(d) = chrono::NaiveDate::parse_from_str(s, "%Y%m%d") {
            return d.format("%Y-%m-%d").to_string();
        }
        return String::new();
    }
    if let Some(head) = s.get(..10) {
        if is_iso_date(head) {
            return head.to_string();
        }
        if head.as_bytes().get(4) == Some(&b'-') {
            return String::new();
        }
        let normalized = head.replace(['/', '.'], "-");
        if is_iso_date(&normalized) {
            return normalized;
        }
    }
    // 只保留能按已知供应商格式解析的日期；not-a-date 等标签不得冒充数据日期。
    String::new()
}
/// 从乐咕涨跌家数页面提取截至日期。
///
/// 当前页面用 `<span class="market-activity-time">2026-11-13 15:00:00</span>`
/// 展示日期，旧实现依赖的“统计日期”文案已不存在。
pub fn parse_legu_date(html: &str) -> Option<String> {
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
        "legu",
        crate::core::source_registry::DatasetId::Breadth,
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
    let flat = cap("平盘").ok_or_else(|| anyhow!("legu 无平盘家数"))?;
    let date = parse_legu_date(&html).unwrap_or_default();
    if !is_iso_date(&date) {
        return Err(anyhow!("legu 缺少有效交易日期"));
    }
    let breadth = Breadth { adv, dec, flat, date };
    if !breadth_counts_ok(&breadth) {
        return Err(anyhow!("legu 涨跌家数全零（即使带日期也视为缺失）"));
    }
    Ok(breadth)
}
pub fn breadth_online_cached() -> Result<Cached<(Breadth, String)>> {
    use crate::core::source_registry::{DatasetId, SourceRouter};
    let router = SourceRouter::global();
    let outcome = router
        .route(
            DatasetId::Breadth,
            "cn",
            None,
            |src| match src {
                "eastmoney" => breadth_em()
                    .map(|b| (b, "东财".to_string()))
                    .map_err(|e| format!("{e:#}")),
                "legu" => breadth_legu()
                    .map(|b| (b, "乐咕".to_string()))
                    .map_err(|e| format!("{e:#}")),
                other => Err(format!("未知涨跌家数源：{other}")),
            },
            || {
                let db = crate::core::db::ShisuiDb::open()?;
                let rows = db.query_macro_series("breadth_adv_ratio", None)?;
                let Some(last) = rows.last() else {
                    return Ok(None);
                };
                if let Some(meta) = last.meta_json.as_deref() {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(meta) {
                        let (Some(adv), Some(dec), Some(flat)) = (
                            v.get("adv").and_then(|x| x.as_u64()).and_then(|n| u32::try_from(n).ok()),
                            v.get("dec").and_then(|x| x.as_u64()).and_then(|n| u32::try_from(n).ok()),
                            v.get("flat").and_then(|x| x.as_u64()).and_then(|n| u32::try_from(n).ok()),
                        ) else {
                            return Ok(None);
                        };
                        let b = Breadth {
                            adv,
                            dec,
                            flat,
                            date: last.trade_date.clone(),
                        };
                        if breadth_counts_ok(&b) {
                            return Ok(Some(((b, "sqlite_local".to_string()), last.trade_date.clone())));
                        }
                    }
                }
                Ok(None)
            },
        )
        .map_err(|e| anyhow!("{e}"))?;
    if !outcome.stale {
        let (ref b, ref src_label) = outcome.value;
        if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
            let total = b.adv.saturating_add(b.dec) as f64;
            let ratio = (total > 0.0).then_some(b.adv as f64 / total);
            let meta = serde_json::json!({ "adv": b.adv, "dec": b.dec, "flat": b.flat }).to_string();
            let _ = db.upsert_macro_series(
                "breadth_adv_ratio",
                &[(b.date.as_str(), ratio, None, Some(meta.as_str()))],
                src_label,
            );
            let _ = db.record_sync_success("Breadth", "cn", Some(&b.date), &outcome.active_source);
        }
    } else {
        record_stale_route("Breadth", "cn", &outcome);
    }
    let stale = outcome.stale;
    let active_source = outcome.active_source.clone();
    Ok(Cached::from_route(outcome.value, stale, active_source))
}
/// 在线失败时读取最后有效 breadth 缓存；SQLite 降级保留 `stale=true` 与 `DataOrigin::Sqlite` 且不污染当日缓存。
pub fn breadth_with_cache_cached_in(
    dir: &std::path::Path,
    fetch: impl FnOnce() -> Result<Cached<(Breadth, String)>>,
) -> BreadthOutcome {
    let fetched = fetch().and_then(|cached| {
        let (breadth, source) = cached.value;
        if breadth_counts_ok(&breadth) {
            Ok(Cached {
                value: (breadth, source),
                stale: cached.stale,
                cache_date: cached.cache_date,
                origin: cached.origin,
                active_source: cached.active_source,
            })
        } else {
            Err(anyhow!("BREADTH_ALL_ZERO：涨跌平全零，即使带日期也视为缺失"))
        }
    });
    match fetched {
        Ok(cached) => {
            let (breadth, source) = cached.value;
            let is_fresh_online = cached.origin == DataOrigin::Online && !cached.stale;
            if is_fresh_online {
                let file = dir.join(format!("breadth_{}.json", today_yyyymmdd()));
                let payload = BreadthCacheFile {
                    breadth: breadth.clone(),
                    source: source.clone(),
                };
                if let Ok(text) = serde_json::to_string(&payload) {
                    let _ = write_cache_atomic(&file, &text);
                }
            }
            let cache_date = if is_fresh_online {
                None
            } else {
                cached
                    .cache_date
                    .or_else(|| (!breadth.date.trim().is_empty()).then(|| breadth.date.replace('-', "")))
            };
            BreadthOutcome {
                breadth: Some(breadth),
                source,
                stale: !is_fresh_online,
                cache_date,
                error: String::new(),
                origin: cached.origin,
            }
        }
        Err(e) => {
            let mut candidates: Vec<(String, std::path::PathBuf)> = Vec::new();
            if let Ok(rd) = std::fs::read_dir(dir) {
                for ent in rd.flatten() {
                    let name = ent.file_name().to_string_lossy().to_string();
                    if !name.starts_with("breadth_") || !name.ends_with(".json") {
                        continue;
                    }
                    let date = name
                        .trim_start_matches("breadth_")
                        .trim_end_matches(".json")
                        .to_string();
                    if date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()) {
                        candidates.push((date, ent.path()));
                    }
                }
            }
            candidates.sort_by(|a, b| b.0.cmp(&a.0));
            for (date, path) in candidates {
                let Ok(text) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let Ok(cached) = serde_json::from_str::<BreadthCacheFile>(&text) else {
                    continue;
                };
                if cached.breadth.date.is_empty() || !breadth_counts_ok(&cached.breadth) {
                    continue;
                }
                return BreadthOutcome {
                    breadth: Some(cached.breadth),
                    source: cached.source,
                    stale: true,
                    cache_date: Some(date),
                    error: String::new(),
                    origin: DataOrigin::Cache,
                };
            }
            BreadthOutcome {
                breadth: None,
                source: "东方财富/乐咕".to_string(),
                stale: false,
                cache_date: None,
                error: format!("{e:#}"),
                origin: DataOrigin::Online,
            }
        }
    }
}
#[cfg(test)]
pub fn breadth_with_cache_in(
    dir: &std::path::Path,
    fetch: impl FnOnce() -> Result<(Breadth, String)>,
) -> BreadthOutcome {
    breadth_with_cache_cached_in(dir, || fetch().map(Cached::plain_online))
}
pub fn breadth_with_cache() -> BreadthOutcome {
    breadth_with_cache_cached_in(&cache_dir(), breadth_online_cached)
}
/// 供罗盘等核心模块复用同一套 breadth 校验/缓存/stale 语义。
pub fn breadth_current() -> BreadthOutcome {
    breadth_with_cache()
}
/// 供应商日期只接受完整合法日期（可带完整时间）；不能先截前 10 位再解析。
pub fn normalize_supplier_date(raw: &str) -> Option<String> {
    let d = crate::core::valuation::parse_ymd(raw)?;
    Some(d.format("%Y%m%d").to_string())
}
/// 中证指数 PE 解析（生产入口与测试共用）。
/// 日期合法但 PE 缺失/非数字/为 0 时写入 -1 哨兵，保留“最新候选日不可用”证据；
/// 下游 valuation 看到 -1 会判 PE_LATEST_INVALID，而不是退回更早的合法值。
pub fn parse_csindex_pe_payload(text: &str) -> Result<Vec<(String, f64)>> {
    let v: Value = serde_json::from_str(text)?;
    let mut out = Vec::new();
    if let Some(rows) = v["data"].as_array() {
        for r in rows {
            let Some(date) = r["tradeDate"].as_str().and_then(normalize_supplier_date) else {
                continue;
            };
            let pe = r["peg"].as_f64().or_else(|| {
                r["peg"].as_str().and_then(|s| s.parse::<f64>().ok())
            });
            let value = match pe {
                Some(v) if v.is_finite() && v > 0.0 => v,
                _ => -1.0,
            };
            out.push((date, value));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    if out.is_empty() {
        return Err(anyhow!("csindex 无 PE 数据"));
    }
    Ok(out)
}
/// 中证指数日线 PE 序列（2005/2011 年起全量 JSON 约 1.7-2.0MB；增量同步时从水位回退 14 天起拉取）：date(YYYYMMDD), PE
pub fn csindex_pe_series_with_start(code: &str, start_yyyymmdd: &str) -> Result<Vec<(String, f64)>> {
    let end = today_yyyymmdd();
    let url = format!(
        "https://www.csindex.com.cn/csindex-home/perf/index-perf?indexCode={code}&startDate={start_yyyymmdd}&endDate={end}"
    );
    let text = http_text_with_timeout(
        &url,
        Some("https://www.csindex.com.cn/"),
        "csindex",
        crate::core::source_registry::DatasetId::IndexPe,
        25,
    )?;
    parse_csindex_pe_payload(&text)
}
pub fn incremental_start_yyyymmdd(last_trade_date: Option<&str>, default_start: &str) -> String {
    let Some(raw) = last_trade_date else {
        return default_start.to_string();
    };
    let Ok(d) = chrono::NaiveDate::parse_from_str(&normalize_date(raw), "%Y-%m-%d") else {
        return default_start.to_string();
    };
    let since = d - chrono::Duration::days(14);
    since.format("%Y%m%d").to_string()
}
/// 10 年期国债收益率解析：实际数据源为东方财富 RPTA_WEB_TREASURYYIELD（生产入口与测试共用）。
pub fn parse_bond10_payload(text: &str) -> Result<Vec<(String, f64)>> {
    let v: Value = serde_json::from_str(text)?;
    let mut out = Vec::new();
    if let Some(rows) = v["result"]["data"].as_array() {
        for r in rows {
            let Some(date) = r["SOLAR_DATE"].as_str().and_then(normalize_supplier_date) else {
                continue;
            };
            // 日期合法但收益率缺失/非法时保留该日候选（-999 哨兵），
            // 不能让上游抹掉最新日、把较早价差当成当期结论。
            let value = match r["EMM00166466"].as_f64() {
                Some(y) if y.is_finite() => y,
                _ => -999.0,
            };
            out.push((date, value));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    if out.is_empty() {
        return Err(anyhow!("国债收益率无数据"));
    }
    Ok(out)
}
/// 10 年期国债收益率序列（东方财富，近期，降序接口转升序）
pub fn bond10_series_uncached() -> Result<Vec<(String, f64)>> {
    let url = "https://datacenter-web.eastmoney.com/api/data/v1/get?reportName=RPTA_WEB_TREASURYYIELD&columns=ALL&sortColumns=SOLAR_DATE&sortTypes=-1&pageNumber=1&pageSize=5000";
    let text = http_text(
        url,
        Some("https://data.eastmoney.com/"),
        "eastmoney",
        crate::core::source_registry::DatasetId::Bond10,
    )?;
    parse_bond10_payload(&text)
}
pub fn cell_f64(cell: &calamine::Data) -> Option<f64> {
    match cell {
        calamine::Data::Float(v) if v.is_finite() => Some(*v),
        calamine::Data::Int(v) => Some(*v as f64),
        _ => None,
    }
}
pub fn indicator_date_cell(cell: Option<&calamine::Data>) -> Option<String> {
    match cell? {
        calamine::Data::Int(i) => Some(i.to_string()),
        calamine::Data::Float(f) if f.is_finite() => Some(format!("{:.0}", f)),
        calamine::Data::String(s) => Some(s.trim().to_string()),
        _ => None,
    }
}
/// 中证指数估值文件（含 PE1 与股息率1），文件仅含近约 20 个交易日
/// P0.3：日期非空即保留该行；PE/股息率缺失或非法写 -1 哨兵，避免最新行被整行丢弃。
pub fn indicator_row(date: String, pe: Option<f64>, dy: Option<f64>) -> Option<(String, f64, f64)> {
    let date = date.trim().to_string();
    if date.is_empty() {
        return None;
    }
    let pe = pe.filter(|v| v.is_finite() && *v > 0.0).unwrap_or(-1.0);
    let dy = dy.filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(-1.0);
    Some((date, pe, dy))
}
pub fn csindex_indicator_uncached(code: &str) -> Result<Vec<(String, f64, f64)>> {
    use calamine::Reader;
    if !valid_csindex_code(code) {
        return Err(anyhow!("CSIndex 代码不合法：{code}"));
    }
    let url = format!(
        "https://oss-ch.csindex.com.cn/static/html/csindex/public/uploads/file/autofile/indicator/{code}indicator.xls"
    );
    let bytes = http_bytes(
        &url,
        Some("https://www.csindex.com.cn/"),
        "csindex",
        crate::core::source_registry::DatasetId::IndexDividend,
    )?;
    let mut wb = calamine::open_workbook_auto_from_rs(std::io::Cursor::new(bytes))
        .map_err(|e| anyhow!("xls 解析失败: {e}"))?;
    let range = wb
        .worksheet_range_at(0)
        .ok_or_else(|| anyhow!("无工作表"))?
        .map_err(|e| anyhow!("读取工作表失败: {e}"))?;
    let mut out = Vec::new();
    for row in range.rows().skip(1) {
        let Some(date) = indicator_date_cell(row.first()) else {
            continue;
        };
        let pe = row.get(6).and_then(cell_f64);
        let dy = row.get(8).and_then(cell_f64);
        if let Some(kept) = indicator_row(date, pe, dy) {
            out.push(kept);
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    if out.is_empty() {
        return Err(anyhow!("{code} 估值文件无数据"));
    }
    Ok(out)
}
/// P0.3：最新行股息率无效时不生成 DividendInfo；chg20 的对照值取
/// “距最新约 20 个交易日”的有效行（当前 XLS 约 20 行，即最早有效行），
/// 跳过历史 -1 哨兵，不用上一有效日。
pub fn dividend_info_from_rows(rows: &[(String, f64, f64)]) -> Option<DividendInfo> {
    if rows.len() < 2 {
        return None;
    }
    let last = rows.last()?;
    if !(last.2.is_finite() && last.2 >= 0.0) {
        return None;
    }
    // 最新行之外，向前最多 20 行作为对照窗口；哨兵行不参与。
    let start = rows.len().saturating_sub(21);
    let reference = rows[start..rows.len() - 1]
        .iter()
        .find(|(_, _, dy)| dy.is_finite() && *dy >= 0.0)?;
    Some(DividendInfo {
        dy: last.2,
        chg20: last.2 - reference.2,
        date: normalize_date(&last.0),
    })
}
/// 解析两融历史：取最新一行，并用第 21 行计算 20 日变化。
///
/// P0.2：每个数值字段独立判定；缺失/非法 → None 并记入 missing_fields，
/// 不再用 0 兜底（0 对 rzye/pct 视为缺失，net_buy 允许真 0/负数）。
/// 接口返回空数组或缺少 result.data 时返回 Err，绝不对 rows[0] 直接索引。
pub fn parse_margin(v: &Value) -> Result<MarginInfo> {
    let rows = v["result"]["data"]
        .as_array()
        .ok_or_else(|| anyhow!("两融无数据"))?;
    let latest = rows
        .first()
        .ok_or_else(|| anyhow!("两融数据为空"))?;
    let mut missing = Vec::new();

    let rzye_raw = latest["RZYE"]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.0);
    if rzye_raw.is_none() {
        missing.push("rzye_yi".to_string());
    }
    let pct_float = latest["RZYEZB"]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.0 && *v <= 100.0);
    if pct_float.is_none() {
        missing.push("pct_float".to_string());
    }
    let net_buy_10d = latest["RZJME10D"]
        .as_f64()
        .filter(|v| v.is_finite());
    if net_buy_10d.is_none() {
        missing.push("net_buy_10d_yi".to_string());
    }
    // 20 日变化必须有满 21 行且第 21 行融资余额有效；不得用当前值回填成 0。
    let chg20 = if rows.len() >= 21 {
        let old = rows[20]["RZYE"]
            .as_f64()
            .filter(|v| v.is_finite() && *v > 0.0);
        match (rzye_raw, old) {
            (Some(cur), Some(old)) => Some(cur / old - 1.0),
            _ => None,
        }
    } else {
        None
    };
    if chg20.is_none() {
        missing.push("chg20".to_string());
    }
    let as_of = normalize_date(latest["DIM_DATE"].as_str().unwrap_or_default());

    Ok(MarginInfo {
        rzye_yi: rzye_raw.map(|v| v / 1e8),
        pct_float,
        chg20,
        net_buy_10d_yi: net_buy_10d.map(|v| v / 1e8),
        as_of,
        missing_fields: missing,
    })
}
/// 两融：融资余额（亿）、占流通市值、20 日变化
pub fn margin_info_uncached() -> Result<MarginInfo> {
    let url = "https://datacenter-web.eastmoney.com/api/data/v1/get?reportName=RPTA_RZRQ_LSHJ&columns=ALL&sortColumns=dim_date&sortTypes=-1&pageNumber=1&pageSize=30";
    let text = http_text(
        url,
        Some("https://data.eastmoney.com/"),
        "eastmoney",
        crate::core::source_registry::DatasetId::Margin,
    )?;
    let v: Value = serde_json::from_str(&text)?;
    parse_margin(&v)
}
/// 解析东财 `f10/lsjz` 净值分页 JSON 为 `NavRow` 列表（`eastmoney_fund` 备源）。
pub fn parse_lsjz_nav_rows(text: &str) -> Result<Vec<crate::core::etf_metrics::NavRow>> {
    let v: Value = serde_json::from_str(text)?;
    let rows = v
        .pointer("/Data/LSJZList")
        .and_then(|x| x.as_array())
        .ok_or_else(|| anyhow!("lsjz 无 Data.LSJZList"))?;
    let today = now_cst().date_naive();
    let mut by_date: BTreeMap<chrono::NaiveDate, (f64, bool)> = BTreeMap::new();
    let mut conflicts: std::collections::BTreeSet<chrono::NaiveDate> =
        std::collections::BTreeSet::new();
    for r in rows {
        let Some(date_str) = r.get("FSRQ").and_then(|x| x.as_str()).map(normalize_date) else {
            continue;
        };
        let Ok(d) = chrono::NaiveDate::parse_from_str(&date_str, "%Y-%m-%d") else {
            continue;
        };
        if d > today {
            continue;
        }
        let nav = r
            .get("DWJZ")
            .and_then(|x| {
                x.as_f64()
                    .or_else(|| x.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
            })
            .filter(|n| n.is_finite() && *n >= crate::core::etf_metrics::MIN_NAV);
        let Some(nav_val) = nav else { continue };
        let fhsp = r.get("FHSP").and_then(|x| x.as_str()).unwrap_or("").trim();
        let is_div = !fhsp.is_empty();
        if let Some((prev_nav, prev_div)) = by_date.get(&d) {
            if (*prev_nav - nav_val).abs() > 1e-9 || *prev_div != is_div {
                conflicts.insert(d);
            }
        } else {
            by_date.insert(d, (nav_val, is_div));
        }
    }
    for d in conflicts {
        by_date.remove(&d);
    }
    if by_date.is_empty() {
        return Err(anyhow!("lsjz 无有效净值记录"));
    }
    Ok(by_date
        .into_iter()
        .map(|(d, (nav, is_div))| (d, nav, is_div))
        .collect())
}
/// ETF 带真实成交额（`amount_yi`）的日线序列（优先东财日 K，备选新浪/腾讯，全失败回退 SQLite）。
pub fn etf_daily_with_amount(fund_code: &str, datalen: u32) -> Result<Cached<Vec<IndexPoint>>> {
    let code = fund_code.trim();
    let sym = crate::core::store::sina_symbol(code)
        .ok_or_else(|| anyhow!("无效 ETF 代码：{fund_code}"))?;
    let key = format!("etf_daily_amt_{code}_{datalen}");
    cached_json_route_with(&key, false, || {
        use crate::core::source_registry::{DatasetId, SourceRouter};
        let router = SourceRouter::global();
        let outcome = router
            .route(
                DatasetId::EtfDaily,
                code,
                Some(&["eastmoney", "sina", "tencent"]),
                |src| match src {
                    "eastmoney" => eastmoney_kline_uncached(&sym, datalen).map_err(|e| format!("{e:#}")),
                    "sina" => sina_kline_primary(&sym, datalen).map_err(|e| format!("{e:#}")),
                    "tencent" => tencent_kline_uncached(&sym, datalen).map_err(|e| format!("{e:#}")),
                    other => Err(format!("未知 ETF 日线源：{other}")),
                },
                || {
                    let db = crate::core::db::ShisuiDb::open()?;
                    let rows = db.query_etf_daily_nav(code)?;
                    let pts: Vec<IndexPoint> = rows
                        .into_iter()
                        .filter_map(|r| {
                            let close = r.close.filter(|c| c.is_finite() && *c > 0.0)?;
                            Some(IndexPoint {
                                date: r.trade_date,
                                close,
                                volume: 0.0,
                                amount_yi: r.amount_yi,
                                provider: Some("sqlite_local".to_string()),
                                ..Default::default()
                            })
                        })
                        .collect();
                    if pts.is_empty() {
                        return Ok(None);
                    }
                    let last = pts.last().map(|p| p.date.clone()).unwrap_or_default();
                    Ok(Some((pts, last)))
                },
            )
            .map_err(|e| anyhow!("{e}"))?;
        if !outcome.stale {
            if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
                let db_rows: Vec<crate::core::db::EtfDailyNavRow> = outcome
                    .value
                    .iter()
                    .map(|p| crate::core::db::EtfDailyNavRow {
                        fund_code: code.to_string(),
                        trade_date: p.date.clone(),
                        close: Some(p.close),
                        amount_yi: p.amount_yi,
                        unit_nav: None,
                        acc_nav: None,
                        is_dividend_day: None,
                        premium_pct: None,
                        source: outcome.active_source.clone(),
                        fetched_at: String::new(),
                    })
                    .collect();
                let _ = db.upsert_etf_daily_nav(code, &db_rows, &outcome.active_source);
                let _ = db.record_sync_success(
                    DatasetId::EtfDaily.as_str(),
                    code,
                    outcome.value.last().map(|p| p.date.as_str()),
                    &outcome.active_source,
                );
            }
        } else {
            record_stale_route(DatasetId::EtfDaily.as_str(), code, &outcome);
        }
        let stale = outcome.stale;
        let active_source = outcome.active_source.clone();
        Ok(Cached::from_route(outcome.value, stale, active_source))
    })
}
/// 统一获取 ETF 原始 `pingzhongdata/{code}.js`（保留供 `get_etf_metrics` 兼容调用，同时写 SQLite）。
pub fn etf_nav_raw(fund_code: &str, eval: chrono::NaiveDate) -> Result<Cached<String>> {
    let code = fund_code.trim().to_string();
    let nav_key = format!("nav_{code}");
    let nav_url = format!("https://fund.eastmoney.com/pingzhongdata/{code}.js");
    let res = cached_json_checked(
        &nav_key,
        |text: &String| {
            crate::core::etf_metrics::validate_nav_response(text, &code, eval)
                .map(|_| ())
                .map_err(|e| anyhow!("{e}"))
        },
        || {
            let text = http_text(
                &nav_url,
                Some("https://fund.eastmoney.com/"),
                "eastmoney_fund",
                crate::core::source_registry::DatasetId::EtfNav,
            )?;
            if let Ok(rows) = crate::core::etf_metrics::validate_nav_response(&text, &code, eval) {
                let div_set: std::collections::HashSet<chrono::NaiveDate> =
                    crate::core::etf_metrics::parse_dividend_dates(&text)
                        .into_iter()
                        .collect();
                if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
                    let db_rows: Vec<crate::core::db::EtfDailyNavRow> = rows
                        .iter()
                        .map(|(d, nav, is_div)| crate::core::db::EtfDailyNavRow {
                            fund_code: code.clone(),
                            trade_date: d.format("%Y-%m-%d").to_string(),
                            close: None,
                            amount_yi: None,
                            unit_nav: Some(*nav),
                            acc_nav: None,
                            is_dividend_day: Some(*is_div || div_set.contains(d)),
                            premium_pct: None,
                            source: "eastmoney_fund".to_string(),
                            fetched_at: String::new(),
                        })
                        .collect();
                    let _ = db.upsert_etf_daily_nav(&code, &db_rows, "eastmoney_fund");
                    let _ = db.record_sync_success(
                        crate::core::source_registry::DatasetId::EtfNav.as_str(),
                        &code,
                        db_rows.last().map(|r| r.trade_date.as_str()),
                        "eastmoney_fund",
                    );
                }
            }
            Ok(text)
        },
    );
    res
}
/// 解析后的 ETF 净值与分红日（路由：`eastmoney_fund` → `tiantian` `lsjz` → SQLite `etf_daily_nav`）。
pub fn etf_nav_rows(
    fund_code: &str,
    eval: chrono::NaiveDate,
) -> Result<(Vec<crate::core::etf_metrics::NavRow>, Vec<chrono::NaiveDate>, bool)> {
    let code = fund_code.trim();
    if let Ok(cached) = etf_nav_raw(code, eval) {
        if let Ok(rows) = crate::core::etf_metrics::parse_nav_response(&cached.value, code) {
            let divs = crate::core::etf_metrics::parse_dividend_dates(&cached.value);
            return Ok((rows, divs, cached.stale));
        }
    }
    // 主源失败时走 SourceRouter（tiantian 备源 + SQLite 兜底）
    use crate::core::source_registry::{DatasetId, SourceRouter};
    let router = SourceRouter::global();
    let outcome = router
        .route(
            DatasetId::EtfNav,
            code,
            Some(&["tiantian"]),
            |src| match src {
                "tiantian" => {
                    let url = format!(
                        "https://api.fund.eastmoney.com/f10/lsjz?fundCode={code}&pageIndex=1&pageSize=120"
                    );
                    let text = http_text(
                        &url,
                        Some("https://fundf10.eastmoney.com/"),
                        "tiantian",
                        DatasetId::EtfNav,
                    )
                    .map_err(|e| format!("{e:#}"))?;
                    let rows = parse_lsjz_nav_rows(&text).map_err(|e| format!("{e:#}"))?;
                    let divs = rows
                        .iter()
                        .filter(|(_, _, is_div)| *is_div)
                        .map(|(d, _, _)| *d)
                        .collect();
                    Ok((rows, divs))
                }
                _ => Err("主源已由 etf_nav_raw 尝试".to_string()),
            },
            || {
                let db = crate::core::db::ShisuiDb::open()?;
                let db_rows = db.query_etf_daily_nav(code)?;
                let mut rows = Vec::new();
                let mut divs = Vec::new();
                for r in db_rows {
                    let Ok(d) = chrono::NaiveDate::parse_from_str(&r.trade_date, "%Y-%m-%d") else {
                        continue;
                    };
                    let is_div = r.is_dividend_day.unwrap_or(false);
                    if is_div {
                        divs.push(d);
                    }
                    if let Some(nav) = r.unit_nav.filter(|n| n.is_finite() && *n >= crate::core::etf_metrics::MIN_NAV) {
                        rows.push((d, nav, is_div));
                    }
                }
                if rows.is_empty() {
                    return Ok(None);
                }
                let last = rows.last().map(|(d, _, _)| d.format("%Y-%m-%d").to_string()).unwrap_or_default();
                Ok(Some(((rows, divs), last)))
            },
        )
        .map_err(|e| anyhow!("{e}"))?;
    let stale = outcome.stale;
    let active_source = outcome.active_source.clone();
    if stale {
        record_stale_route(DatasetId::EtfNav.as_str(), code, &outcome);
    }
    let (rows, divs) = outcome.value;
    if !stale {
        if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
            let db_rows: Vec<crate::core::db::EtfDailyNavRow> = rows
                .iter()
                .map(|(d, nav, is_div)| crate::core::db::EtfDailyNavRow {
                    fund_code: code.to_string(),
                    trade_date: d.format("%Y-%m-%d").to_string(),
                    close: None,
                    amount_yi: None,
                    unit_nav: Some(*nav),
                    acc_nav: None,
                    is_dividend_day: Some(*is_div),
                    premium_pct: None,
                    source: active_source.clone(),
                    fetched_at: now_cst().format("%Y-%m-%dT%H:%M:%S%:z").to_string(),
                })
                .collect();
            let _ = db.upsert_etf_daily_nav(code, &db_rows, &active_source);
            let last = db_rows.last().map(|r| r.trade_date.as_str());
            let _ = db.record_sync_success(DatasetId::EtfNav.as_str(), code, last, &active_source);
        }
    }
    Ok((rows, divs, stale))
}
/// 纯解析蛋卷单个指数估值快照：`(YYYY-MM-DD, pe, pb, dividend_yield_pct)`。
pub fn parse_danjuan_detail(
    text: &str,
) -> Result<crate::core::db::IndexValuationPoint> {
    let v: Value = serde_json::from_str(text)?;
    let d = v
        .get("data")
        .ok_or_else(|| anyhow!("danjuan detail 无 data 对象"))?;
    let ts_ms = d
        .get("ts")
        .and_then(|x| x.as_i64())
        .ok_or_else(|| anyhow!("danjuan detail 缺 ts"))?;
    let dt = chrono::DateTime::from_timestamp_millis(ts_ms)
        .ok_or_else(|| anyhow!("danjuan ts 非法：{ts_ms}"))?;
    let date = dt.with_timezone(&cst_offset()).format("%Y-%m-%d").to_string();
    let pos = |k: &str| d.get(k).and_then(|x| x.as_f64()).filter(|val| val.is_finite() && *val > 0.0);
    let pe = pos("pe");
    let pb = pos("pb");
    // 蛋卷 yeild 字段为小数（如 0.0138 表示 1.38%），统一转换为百分点。
    let dy_pct = d
        .get("yeild")
        .and_then(|x| x.as_f64())
        .filter(|val| val.is_finite() && *val >= 0.0)
        .map(|y| y * 100.0);
    Ok((date, pe, pb, dy_pct))
}
/// 纯解析蛋卷历史估值序列（`index_eva_pe_growths` / `index_eva_pb_growths`）。
pub fn parse_danjuan_history(
    text: &str,
    array_key: &str,
    value_key: &str,
) -> Result<Vec<(String, f64)>> {
    let v: Value = serde_json::from_str(text)?;
    let rows = v
        .pointer(&format!("/data/{array_key}"))
        .and_then(|x| x.as_array())
        .ok_or_else(|| anyhow!("danjuan 无 /data/{array_key}"))?;
    let mut by_date: BTreeMap<String, f64> = BTreeMap::new();
    for r in rows {
        let Some(ts_ms) = r.get("ts").and_then(|x| x.as_i64()) else { continue };
        let Some(dt) = chrono::DateTime::from_timestamp_millis(ts_ms) else { continue };
        let Some(val) = r.get(value_key).and_then(|x| x.as_f64()).filter(|x| x.is_finite() && *x > 0.0) else {
            continue;
        };
        let date = dt.with_timezone(&cst_offset()).format("%Y-%m-%d").to_string();
        by_date.insert(date, val);
    }
    if by_date.is_empty() {
        return Err(anyhow!("danjuan {array_key} 空序列"));
    }
    Ok(by_date.into_iter().collect())
}
pub fn danjuan_pe_series_uncached(code: &str) -> Result<Vec<(String, f64)>> {
    let dj = danjuan_symbol(code).ok_or_else(|| anyhow!("蛋卷不支持指数：{code}"))?;
    let hist_url = format!("https://danjuanfunds.com/djapi/index_eva/pe_history/{dj}?day=all");
    let hist_text = http_text(
        &hist_url,
        Some("https://danjuanfunds.com/"),
        "danjuan",
        crate::core::source_registry::DatasetId::IndexPe,
    )?;
    let mut by_date: BTreeMap<String, f64> = parse_danjuan_history(&hist_text, "index_eva_pe_growths", "pe")?
        .into_iter()
        .collect();
    let detail_url = format!("https://danjuanfunds.com/djapi/index_eva/detail/{dj}");
    if let Ok(detail_text) = http_text(
        &detail_url,
        Some("https://danjuanfunds.com/"),
        "danjuan",
        crate::core::source_registry::DatasetId::IndexPe,
    ) {
        if let Ok((date, Some(pe), _, _)) = parse_danjuan_detail(&detail_text) {
            by_date.insert(date, pe);
        }
    }
    Ok(by_date.into_iter().collect())
}
pub fn danjuan_pb_series_uncached(code: &str) -> Result<Vec<(String, f64)>> {
    let dj = danjuan_symbol(code).ok_or_else(|| anyhow!("蛋卷不支持指数：{code}"))?;
    let hist_url = format!("https://danjuanfunds.com/djapi/index_eva/pb_history/{dj}?day=all");
    let hist_text = http_text(
        &hist_url,
        Some("https://danjuanfunds.com/"),
        "danjuan",
        crate::core::source_registry::DatasetId::IndexPb,
    )?;
    let mut by_date: BTreeMap<String, f64> = parse_danjuan_history(&hist_text, "index_eva_pb_growths", "pb")?
        .into_iter()
        .collect();
    let detail_url = format!("https://danjuanfunds.com/djapi/index_eva/detail/{dj}");
    if let Ok(detail_text) = http_text(
        &detail_url,
        Some("https://danjuanfunds.com/"),
        "danjuan",
        crate::core::source_registry::DatasetId::IndexPb,
    ) {
        if let Ok((date, _, Some(pb), _)) = parse_danjuan_detail(&detail_text) {
            by_date.insert(date, pb);
        }
    }
    Ok(by_date.into_iter().collect())
}
pub fn danjuan_dividend_uncached(code: &str) -> Result<Vec<(String, f64)>> {
    let dj = danjuan_symbol(code).ok_or_else(|| anyhow!("蛋卷不支持指数：{code}"))?;
    let detail_url = format!("https://danjuanfunds.com/djapi/index_eva/detail/{dj}");
    let detail_text = http_text(
        &detail_url,
        Some("https://danjuanfunds.com/"),
        "danjuan",
        crate::core::source_registry::DatasetId::IndexDividend,
    )?;
    let (date, _, _, dy) = parse_danjuan_detail(&detail_text)?;
    let val = dy.ok_or_else(|| anyhow!("danjuan {code} 缺少股息率"))?;
    Ok(vec![(date, val)])
}
/// 统一获取指数 PE 序列（按指数代码路由：399006 走 danjuan；其余 csindex → danjuan；合并 SQLite 持久化历史并支持断网降级）。
pub fn index_pe_series_for(code: &str) -> Result<Cached<Vec<(String, f64)>>> {
    cached_json_route_with(&format!("pe_{code}"), false, || {
        use crate::core::source_registry::{DatasetId, SourceRouter};
        let router = SourceRouter::global();
        let preferred: &[&str] = if code == "399006" {
            &["danjuan", "cnindex"]
        } else {
            &["csindex", "danjuan"]
        };
        let mut merged: BTreeMap<String, f64> = BTreeMap::new();
        let mut pe_watermark_date: Option<String> = None;
        if let Ok(db_read) = crate::core::db::ShisuiDb::open() {
            if let Ok(Some(wm)) = db_read.get_watermark(DatasetId::IndexPe.as_str(), code) {
                pe_watermark_date = wm.last_trade_date;
            }
            if let Ok(existing) = db_read.query_index_valuation(code) {
                for r in existing {
                    if let Some(pe) = r.pe {
                        merged.insert(r.trade_date, pe);
                    }
                }
            }
        }
        let cs_start = if merged.len() >= 120 {
            incremental_start_yyyymmdd(pe_watermark_date.as_deref(), "20050101")
        } else {
            "20050101".to_string()
        };
        let outcome = router
            .route(
                DatasetId::IndexPe,
                code,
                Some(preferred),
                |src| match src {
                    "csindex" => csindex_pe_series_with_start(code, &cs_start).map_err(|e| format!("{e:#}")),
                    "danjuan" => danjuan_pe_series_uncached(code).map_err(|e| format!("{e:#}")),
                    other => Err(format!("{other} 暂不支持 {code} PE 序列")),
                },
                || {
                    let db = crate::core::db::ShisuiDb::open()?;
                    let rows = db.query_index_valuation(code)?;
                    let series: Vec<(String, f64)> = rows
                        .into_iter()
                        .filter_map(|r| r.pe.map(|pe| (r.trade_date, pe)))
                        .collect();
                    if series.is_empty() {
                        return Ok(None);
                    }
                    let last = series.last().map(|r| r.0.clone()).unwrap_or_default();
                    Ok(Some((series, last)))
                },
            )
            .map_err(|e| anyhow!("{e}"))?;

        let mut seen_online_dates: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        let mut combined: Vec<(String, f64)> = Vec::new();
        for (raw_d, v) in &outcome.value {
            let d = normalize_date(raw_d);
            if d.len() == 10 {
                seen_online_dates.insert(d.clone());
                combined.push((d, *v));
            }
        }
        for (d, v) in &merged {
            if !seen_online_dates.contains(d) {
                combined.push((d.clone(), *v));
            }
        }
        combined.sort_by(|a, b| a.0.cmp(&b.0));
        if !outcome.stale {
            if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
                let mut online_by_date: BTreeMap<String, Vec<f64>> = BTreeMap::new();
                for (raw_d, pe) in &outcome.value {
                    let d = normalize_date(raw_d);
                    if d.len() == 10 {
                        online_by_date.entry(d).or_default().push(*pe);
                    }
                }
                let db_rows: Vec<crate::core::db::IndexValuationPoint> = online_by_date
                    .into_iter()
                    .filter_map(|(d, vals)| {
                        let valid: Vec<f64> = vals
                            .into_iter()
                            .filter(|v| v.is_finite() && *v > 0.0 && *v <= crate::core::valuation::PE_MAX)
                            .collect();
                        if !valid.is_empty() && valid.iter().all(|v| (*v - valid[0]).abs() < 1e-9) {
                            Some((d, Some(valid[0]), None, None))
                        } else {
                            None
                        }
                    })
                    .collect();
                let _ = db.upsert_index_valuation(code, &db_rows, &outcome.active_source);
                let _ = db.record_sync_success(
                    DatasetId::IndexPe.as_str(),
                    code,
                    db_rows.last().map(|r| r.0.as_str()),
                    &outcome.active_source,
                );
            }
        } else {
            record_stale_route(DatasetId::IndexPe.as_str(), code, &outcome);
        }
        let stale = outcome.stale;
        let active_source = outcome.active_source.clone();
        Ok(Cached::from_route(combined, stale, active_source))
    })
}
/// 统一获取指数 PB 序列（danjuan 历史+快照，写入/读取 SQLite `index_valuation` 增量库）。
pub fn index_pb_series_for(code: &str) -> Result<Cached<Vec<(String, f64)>>> {
    cached_json_route_with(&format!("pb_{code}"), false, || {
        use crate::core::source_registry::{DatasetId, SourceRouter};
        let router = SourceRouter::global();
        let outcome = router
            .route(
                DatasetId::IndexPb,
                code,
                Some(&["danjuan", "cnindex"]),
                |src| match src {
                    "danjuan" => danjuan_pb_series_uncached(code).map_err(|e| format!("{e:#}")),
                    other => Err(format!("{other} 暂不支持 {code} PB 序列")),
                },
                || {
                    let db = crate::core::db::ShisuiDb::open()?;
                    let rows = db.query_index_valuation(code)?;
                    let series: Vec<(String, f64)> = rows
                        .into_iter()
                        .filter_map(|r| r.pb.map(|pb| (r.trade_date, pb)))
                        .collect();
                    if series.is_empty() {
                        return Ok(None);
                    }
                    let last = series.last().map(|r| r.0.clone()).unwrap_or_default();
                    Ok(Some((series, last)))
                },
            )
            .map_err(|e| anyhow!("{e}"))?;

        let mut merged: BTreeMap<String, f64> = BTreeMap::new();
        if let Ok(db_read) = crate::core::db::ShisuiDb::open() {
            if let Ok(existing) = db_read.query_index_valuation(code) {
                for r in existing {
                    if let Some(pb) = r.pb {
                        merged.insert(r.trade_date, pb);
                    }
                }
            }
        }
        let mut seen_online_dates: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        let mut combined: Vec<(String, f64)> = Vec::new();
        for (raw_d, v) in &outcome.value {
            let d = normalize_date(raw_d);
            if d.len() == 10 {
                seen_online_dates.insert(d.clone());
                combined.push((d, *v));
            }
        }
        for (d, v) in &merged {
            if !seen_online_dates.contains(d) {
                combined.push((d.clone(), *v));
            }
        }
        combined.sort_by(|a, b| a.0.cmp(&b.0));
        if !outcome.stale {
            if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
                let mut online_by_date: BTreeMap<String, Vec<f64>> = BTreeMap::new();
                for (raw_d, pb) in &outcome.value {
                    let d = normalize_date(raw_d);
                    if d.len() == 10 {
                        online_by_date.entry(d).or_default().push(*pb);
                    }
                }
                let db_rows: Vec<crate::core::db::IndexValuationPoint> = online_by_date
                    .into_iter()
                    .filter_map(|(d, vals)| {
                        let valid: Vec<f64> = vals
                            .into_iter()
                            .filter(|v| v.is_finite() && *v > 0.0 && *v <= 200.0)
                            .collect();
                        if !valid.is_empty() && valid.iter().all(|v| (*v - valid[0]).abs() < 1e-9) {
                            Some((d, None, Some(valid[0]), None))
                        } else {
                            None
                        }
                    })
                    .collect();
                let _ = db.upsert_index_valuation(code, &db_rows, &outcome.active_source);
                let _ = db.record_sync_success(
                    DatasetId::IndexPb.as_str(),
                    code,
                    db_rows.last().map(|r| r.0.as_str()),
                    &outcome.active_source,
                );
            }
        } else {
            record_stale_route(DatasetId::IndexPb.as_str(), code, &outcome);
        }
        let stale = outcome.stale;
        let active_source = outcome.active_source.clone();
        Ok(Cached::from_route(combined, stale, active_source))
    })
}
/// 统一获取指数股息率序列（csindex indicator.xls / danjuan 备源 + SQLite 持久化与降级）。
pub fn index_dividend_series_for(code: &str) -> Result<Cached<Vec<(String, f64)>>> {
    cached_json_route_with(&format!("div_series_{code}"), false, || {
        use crate::core::source_registry::{DatasetId, SourceRouter};
        let router = SourceRouter::global();
        let preferred: &[&str] = if code == "399006" {
            &["danjuan"]
        } else {
            &["csindex", "danjuan"]
        };
        let outcome = router
            .route(
                DatasetId::IndexDividend,
                code,
                Some(preferred),
                |src| match src {
                    "csindex" => csindex_indicator_uncached(code)
                        .map(|rows| {
                            rows.into_iter()
                                .filter(|(_, _, dy)| dy.is_finite() && *dy >= 0.0)
                                .map(|(d, _, dy)| (normalize_date(&d), dy))
                                .filter(|(d, _)| d.len() == 10)
                                .collect()
                        })
                        .map_err(|e| format!("{e:#}")),
                    "danjuan" => danjuan_dividend_uncached(code).map_err(|e| format!("{e:#}")),
                    other => Err(format!("{other} 暂不支持 {code} 股息率")),
                },
                || {
                    let db = crate::core::db::ShisuiDb::open()?;
                    let rows = db.query_index_valuation(code)?;
                    let series: Vec<(String, f64)> = rows
                        .into_iter()
                        .filter_map(|r| r.dividend_yield.map(|dy| (r.trade_date, dy)))
                        .collect();
                    if series.is_empty() {
                        return Ok(None);
                    }
                    let last = series.last().map(|r| r.0.clone()).unwrap_or_default();
                    Ok(Some((series, last)))
                },
            )
            .map_err(|e| anyhow!("{e}"))?;

        let mut merged: BTreeMap<String, f64> = BTreeMap::new();
        if let Ok(db_read) = crate::core::db::ShisuiDb::open() {
            if let Ok(existing) = db_read.query_index_valuation(code) {
                for r in existing {
                    if let Some(dy) = r.dividend_yield {
                        merged.insert(r.trade_date, dy);
                    }
                }
            }
        }
        let mut seen_online_dates: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        let mut combined: Vec<(String, f64)> = Vec::new();
        for (raw_d, v) in &outcome.value {
            let d = normalize_date(raw_d);
            if d.len() == 10 {
                seen_online_dates.insert(d.clone());
                combined.push((d, *v));
            }
        }
        for (d, v) in &merged {
            if !seen_online_dates.contains(d) {
                combined.push((d.clone(), *v));
            }
        }
        combined.sort_by(|a, b| a.0.cmp(&b.0));
        if !outcome.stale {
            if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
                let mut online_by_date: BTreeMap<String, Vec<f64>> = BTreeMap::new();
                for (raw_d, dy) in &outcome.value {
                    let d = normalize_date(raw_d);
                    if d.len() == 10 {
                        online_by_date.entry(d).or_default().push(*dy);
                    }
                }
                let db_rows: Vec<crate::core::db::IndexValuationPoint> = online_by_date
                    .into_iter()
                    .filter_map(|(d, vals)| {
                        let valid: Vec<f64> = vals
                            .into_iter()
                            .filter(|v| v.is_finite() && *v >= 0.0 && *v <= crate::core::valuation::YIELD_MAX)
                            .collect();
                        if !valid.is_empty() && valid.iter().all(|v| (*v - valid[0]).abs() < 1e-9) {
                            Some((d, None, None, Some(valid[0])))
                        } else {
                            None
                        }
                    })
                    .collect();
                let _ = db.upsert_index_valuation(code, &db_rows, &outcome.active_source);
                let _ = db.record_sync_success(
                    DatasetId::IndexDividend.as_str(),
                    code,
                    db_rows.last().map(|r| r.0.as_str()),
                    &outcome.active_source,
                );
            }
        } else {
            record_stale_route(DatasetId::IndexDividend.as_str(), code, &outcome);
        }
        let stale = outcome.stale;
        let active_source = outcome.active_source.clone();
        Ok(Cached::from_route(combined, stale, active_source))
    })
}
pub fn ah_premium_from_series(series: &[(String, f64)]) -> Result<AhPremiumInfo> {
    let mut parsed: Vec<(chrono::NaiveDate, f64)> = series
        .iter()
        .filter_map(|(raw_d, v)| {
            let d = chrono::NaiveDate::parse_from_str(&normalize_date(raw_d), "%Y-%m-%d").ok()?;
            v.is_finite().then_some((d, *v))
        })
        .collect();
    parsed.sort_by_key(|(d, _)| *d);
    let (eval_date, value) = parsed
        .last()
        .copied()
        .ok_or_else(|| anyhow!("AH_PREMIUM_PARSE_FAILED"))?;
    let start_date = eval_date
        .checked_sub_months(chrono::Months::new(60))
        .unwrap_or(eval_date - chrono::Duration::days(365 * 5));
    let vals: Vec<f64> = parsed
        .into_iter()
        .filter(|(d, _)| *d >= start_date && *d <= eval_date)
        .map(|(_, v)| v)
        .collect();
    let ah_premium_pct = if vals.len() >= 250 {
        Some(valuation::percentile_rank(&vals, value))
    } else {
        None
    };
    Ok(AhPremiumInfo {
        value,
        as_of: eval_date.format("%Y-%m-%d").to_string(),
        source: "东方财富 HSAHP".into(),
        ah_premium_pct,
        sample_days: vals.len(),
    })
}
pub fn ah_premium_info_uncached() -> Result<Cached<AhPremiumInfo>> {
    let url = "https://push2his.eastmoney.com/api/qt/stock/kline/get?secid=100.HSAHP&fields1=f1,f2,f3,f4,f5,f6&fields2=f51,f52,f53,f54,f55,f56&klt=101&fqt=0&end=20500101&lmt=1250";
    use crate::core::source_registry::{DatasetId, SourceRouter};
    let router = SourceRouter::global();
    let outcome = router
        .route(
            DatasetId::AhPremium,
            "HSAHP",
            None,
            |_| {
                let text = http_text(
                    url,
                    Some("https://quote.eastmoney.com/"),
                    "eastmoney",
                    DatasetId::AhPremium,
                )
                .map_err(|e| format!("{e:#}"))?;
                parse_eastmoney_kline_series(&text).map_err(|e| format!("{e:#}"))
            },
            || {
                let db = crate::core::db::ShisuiDb::open()?;
                let rows = db.query_macro_series("ah_premium", None)?;
                let series: Vec<(String, f64)> = rows
                    .into_iter()
                    .filter_map(|r| r.value.map(|v| (r.trade_date, v)))
                    .collect();
                if series.is_empty() {
                    return Ok(None);
                }
                let last = series.last().map(|r| r.0.clone()).unwrap_or_default();
                Ok(Some((series, last)))
            },
        )
        .map_err(|e| anyhow!("{e}"))?;

    let mut merged: BTreeMap<String, f64> = BTreeMap::new();
    if let Ok(db_read) = crate::core::db::ShisuiDb::open() {
        if let Ok(existing) = db_read.query_macro_series("ah_premium", None) {
            for r in existing {
                if let Some(v) = r.value {
                    merged.insert(r.trade_date, v);
                }
            }
        }
    }
    for (d, v) in &outcome.value {
        merged.insert(d.clone(), *v);
    }
    let full_series: Vec<(String, f64)> = merged.into_iter().collect();
    if !outcome.stale {
        if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
            let db_rows: Vec<crate::core::db::MacroPointInput<'_>> = outcome
                .value
                .iter()
                .map(|(d, v)| (d.as_str(), Some(*v), Some(d.as_str()), None))
                .collect();
            let _ = db.upsert_macro_series("ah_premium", &db_rows, &outcome.active_source);
            let _ = db.record_sync_success(
                DatasetId::AhPremium.as_str(),
                "HSAHP",
                full_series.last().map(|r| r.0.as_str()),
                &outcome.active_source,
            );
        }
    } else {
        record_stale_route(DatasetId::AhPremium.as_str(), "HSAHP", &outcome);
    }
    let mut info = ah_premium_from_series(&full_series)?;
    if outcome.stale {
        info.source = "本地 SQLite（HSAHP）".into();
    }
    let stale = outcome.stale;
    let active_source = outcome.active_source.clone();
    Ok(Cached::from_route(info, stale, active_source))
}
/// 沪深300 核心资产 PE 与成长/中盘风格指数 PE 的估值剪刀差（纯计算，缺失不补 0）。
pub fn compute_valuation_scissors(
    core_code: &str,
    core_pe: f64,
    style_code: &str,
    style_pe: f64,
    as_of: &str,
) -> Option<ValuationScissorsInfo> {
    if !core_pe.is_finite() || core_pe <= 0.0 || !style_pe.is_finite() || style_pe <= 0.0 {
        return None;
    }
    Some(ValuationScissorsInfo {
        core_code: core_code.to_string(),
        style_code: style_code.to_string(),
        core_pe,
        style_pe,
        spread: style_pe - core_pe,
        ratio: style_pe / core_pe,
        as_of: as_of.to_string(),
    })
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
    if !last.is_finite() {
        return 0.0;
    }
    valuation::percentile_rank(series, last)
}
/// 只在整个窗口都有样本时计算末值分位；短历史返回 None，不拿短序列冒充长窗口。
pub fn percentile_last_window(series: &[f64], window: usize) -> Option<f64> {
    if window == 0 || series.len() < window {
        return None;
    }
    Some(percentile_last(&series[series.len() - window..]))
}
pub fn sma_last(series: &[f64], n: usize) -> Option<f64> {
    if series.len() < n {
        return None;
    }
    let sum: f64 = series[series.len() - n..].iter().sum();
    Some(sum / n as f64)
}
pub fn annual_vol(series: &[f64], window: usize) -> f64 {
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
pub fn compute_market_temperature(
    adv_ratio: f64,
    vol_pct: f64,
    last_price: f64,
    ma60: Option<f64>,
) -> f64 {
    let adv_score = adv_ratio.clamp(0.0, 1.0) * 100.0;
    let vol_score = vol_pct.clamp(0.0, 1.0) * 100.0;
    let ma60_score = match ma60 {
        Some(m) if m.is_finite() && m > 0.0 && last_price.is_finite() => {
            50.0 + 50.0 * ((last_price / m - 1.0) / 0.15).clamp(-1.0, 1.0)
        }
        _ => 50.0,
    };
    let raw = (0.4 * adv_score + 0.3 * vol_score + 0.3 * ma60_score).clamp(0.0, 100.0);
    (raw * 10.0).round() / 10.0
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
pub fn build_risks_with_profile(close: &[f64], profile: RiskProfile) -> Vec<RiskItem> {
    let mut items = Vec::new();
    if close.len() < 70 {
        return items;
    }
    let day_ret = close[close.len() - 1] / close[close.len() - 2] - 1.0;
    if day_ret <= profile.day_drop_limit {
        items.push(RiskItem {
            level: "警示",
            text: format!("指数单日大跌 {:.1}%，短期波动显著放大（仅作事实风险提示）", day_ret * 100.0),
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
    if vol > profile.ann_vol_limit {
        items.push(RiskItem {
            level: "关注",
            text: format!("近 20 日年化波动率 {:.0}%，波动显著放大", vol * 100.0),
        });
    }
    items
}
pub fn build_risks(close: &[f64]) -> Vec<RiskItem> {
    build_risks_with_profile(close, RiskProfile::for_index("000300"))
}
/// 两市成交额（亿元）：只统计“上证指数”和“深证成指”两个快照。
///
/// 快照里还有沪深300、上证50、中证500、创业板50，用 `contains("上证")` 之类的宽匹配
/// 会把上证50 重复计入。这里按名称精确匹配；两个名称都缺失时返回 0，不影响行情页其余数据。
pub fn turnover_yi(quotes: &[SinaQuote]) -> f64 {
    quotes
        .iter()
        .filter(|q| {
            let name = q.name.trim();
            name == "上证指数" || name == "深证成指"
        })
        .filter_map(|q| q.amount_wan)
        .map(|amount_wan| amount_wan / 10_000.0) // 万元 → 亿元
        .sum()
}
/// 规范化日期后的收盘序列；重复日期以输入中最后一条为准（确定性规则）。
pub fn spread_closes(points: &[IndexPoint]) -> BTreeMap<String, f64> {
    let mut closes = BTreeMap::new();
    for p in points {
        let date = normalize_date(&p.date);
        if date.is_empty() || !p.close.is_finite() || p.close <= 0.0 {
            continue;
        }
        closes.insert(date, p.close);
    }
    closes
}
/// 20 日结构分化：两侧先取规范化日期的交集，以最新共同日为终点；
/// 至少 21 个共同交易日才计算，不把两侧各自窗口拼接，也不使用未来日期。
pub fn aligned_spread20(a: &[IndexPoint], b: &[IndexPoint]) -> Option<f64> {
    let a = spread_closes(a);
    let b = spread_closes(b);
    let common: Vec<(&String, f64, f64)> = a
        .iter()
        .filter_map(|(date, a_close)| b.get(date).map(|b_close| (date, *a_close, *b_close)))
        .collect();
    if common.len() < 21 {
        return None;
    }
    let window = &common[common.len() - 21..];
    let (_, a_start, b_start) = window.first()?;
    let (_, a_end, b_end) = window.last()?;
    let a_ret = a_end / a_start - 1.0;
    let b_ret = b_end / b_start - 1.0;
    if a_ret.is_finite() && b_ret.is_finite() {
        Some(a_ret - b_ret)
    } else {
        None
    }
}
/// 记录一次 Cached 结果的回退信息；stale 结果的缓存日期会汇入 dates。
pub fn note_stale<T>(cached: &Cached<T>, dates: &mut Vec<String>) {
    if cached.stale {
        if let Some(d) = &cached.cache_date {
            if !dates.iter().any(|x| x == d) {
                dates.push(d.clone());
            }
        }
    }
}
/// 同一代码/同一缓存键的并发未命中合并：首个调用抓取，等待者复用同一结果。
pub fn quote_points_with<F>(key: &str, fetch: F) -> Result<Vec<IndexPoint>, String>
where
    F: FnOnce() -> Result<Vec<IndexPoint>, String>,
{
    let flights = QUOTE_FLIGHTS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    // 查找与登记必须在同一次加锁内完成；否则两个冷缓存调用会同时成为抓取方。
    let (flight, owner) = {
        let mut map = flights.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = map.get(key).cloned() {
            (existing, false)
        } else {
            let created = std::sync::Arc::new(QuoteFlight {
                done: std::sync::Mutex::new(false),
                cv: std::sync::Condvar::new(),
                slot: std::sync::Mutex::new(None),
            });
            map.insert(key.to_string(), created.clone());
            (created, true)
        }
    };
    if !owner {
        let mut done = flight.done.lock().unwrap_or_else(|e| e.into_inner());
        while !*done {
            done = flight.cv.wait(done).unwrap_or_else(|e| e.into_inner());
        }
        return flight
            .slot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| Err("报价并发等待者没有结果".into()));
    }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(fetch))
        .unwrap_or_else(|_| Err("报价抓取线程异常退出".into()));
    {
        let mut slot = flight.slot.lock().unwrap_or_else(|e| e.into_inner());
        *slot = Some(result.clone());
    }
    {
        let mut done = flight.done.lock().unwrap_or_else(|e| e.into_inner());
        *done = true;
        flight.cv.notify_all();
    }
    // 发布后再退出票据；只删除自己登记的记录，避免过期抓取方清掉新请求。
    {
        let mut map = flights.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(current) = map.get(key) {
            if std::sync::Arc::ptr_eq(current, &flight) {
                map.remove(key);
            }
        }
    }
    result
}
pub fn holding_quotes(codes: &[String], force: bool) -> Vec<QuotePoint> {
    holding_quotes_with_cache_dir(&crate::core::data::cache_dir(), codes, force)
}
/// 与 `holding_quotes` 共用同一套报价读取/归一化逻辑，但缓存目录显式传入（离线回放）。
pub fn holding_quotes_with_cache_dir(
    cache_dir: &std::path::Path,
    codes: &[String],
    force: bool,
) -> Vec<QuotePoint> {
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for code in codes {
        let code = code.trim();
        if code.is_empty() || !seen.insert(code.to_string()) {
            continue;
        }
        let Some(symbol) = crate::core::store::sina_symbol(code) else {
            out.push(QuotePoint {
                code: code.to_string(),
                price: None,
                date: String::new(),
                source: "新浪K线".into(),
                error: Some("代码格式无效（需 6 位数字）".into()),
            });
            continue;
        };
        let key = format!("{symbol}|1|{force}");
        match quote_points_with(&key, || {
            sina_kline_with_cache_dir(cache_dir, &symbol, 1, force)
                .map(|c| c.value)
                .map_err(|e| format!("{e:#}"))
        }) {
            Ok(points) => {
                let last = points.last();
                let price = last.map(|p| p.close).filter(|p| p.is_finite() && *p > 0.0);
                out.push(QuotePoint {
                    code: code.to_string(),
                    price,
                    date: last.map(|p| normalize_date(&p.date)).unwrap_or_default(),
                    source: "新浪K线（1 日）".into(),
                    error: if price.is_none() { Some("报价无有效收盘价".into()) } else { None },
                });
            }
            Err(e) => out.push(QuotePoint {
                code: code.to_string(),
                price: None,
                date: String::new(),
                source: "新浪K线（1 日）".into(),
                error: Some(e),
            }),
        }
    }
    out
}
/// B2：构造逐数据源状态（数据日期、缓存日期、是否回退、来源）。
pub fn source_status<T>(
    key: &str,
    label: &str,
    data_date: String,
    cached: &Cached<T>,
    source: &str,
) -> SourceStatus {
    let no_date = data_date.is_empty();
    let is_pack = cached.origin == DataOrigin::Pack;
    let is_sqlite = cached.origin == DataOrigin::Sqlite;
    SourceStatus {
        key: key.to_string(),
        label: label.to_string(),
        data_date,
        cache_date: cached.cache_date.as_ref().map(|d| format_cache_date(d)),
        stale: cached.stale || is_pack || is_sqlite,
        source: if is_pack {
            "本地 Pack".to_string()
        } else if is_sqlite {
            match cached.active_source.as_deref() {
                Some("sqlite_local") | None => "本地 SQLite".to_string(),
                Some(other) => format!("本地 SQLite（{other}）"),
            }
        } else {
            source.to_string()
        },
        reason: if is_pack {
            "PACK_FALLBACK".into()
        } else if is_sqlite {
            "SQLITE_FALLBACK".into()
        } else if cached.stale {
            "CACHE_FALLBACK".into()
        } else if no_date {
            "NO_VALID_DATE".into()
        } else {
            "OK".into()
        },
        status: if cached.stale || is_pack || is_sqlite {
            "stale"
        } else if no_date {
            "missing"
        } else {
            "available"
        }
        .into(),
        origin: cached.origin.as_str().into(),
    }
}
pub fn failed_source(key: &str, label: &str, source: &str, reason: &str) -> SourceStatus {
    SourceStatus {
        key: key.to_string(),
        label: label.to_string(),
        data_date: String::new(),
        cache_date: None,
        stale: false,
        source: source.to_string(),
        reason: reason.to_string(),
        status: "missing".into(),
        origin: DataOrigin::Online.as_str().into(),
    }
}
pub fn format_cache_date(yyyymmdd: &str) -> String {
    if yyyymmdd.len() == 8 && yyyymmdd.bytes().all(|b| b.is_ascii_digit()) {
        format!("{}-{}-{}", &yyyymmdd[0..4], &yyyymmdd[4..6], &yyyymmdd[6..8])
    } else {
        yyyymmdd.to_string()
    }
}
/// 涨跌家数日期与核心行情日的证据语义：
/// 早于核心日 = stale；晚于核心日/缺日期/核心日缺失 = missing；一致 = 可用。
pub fn breadth_evidence_status(breadth_date: &str, core_date: &str) -> (bool, bool, &'static str) {
    if breadth_date.is_empty() {
        return (true, false, "BREADTH_DATE_MISSING");
    }
    if core_date.is_empty() {
        return (true, false, "BREADTH_CORE_DATE_MISSING");
    }
    if breadth_date < core_date {
        return (false, true, "BREADTH_STALE");
    }
    if breadth_date > core_date {
        return (true, false, "BREADTH_DATE_MISMATCH");
    }
    (false, false, "")
}
/// force=true 时绕过当日缓存重新抓取（强制刷新 / 报告生成）。
/// B2：不再预删当日缓存——今日旧快照保留到新内容原子覆盖成功为止；
/// 抓取失败时当日好数据仍是回退候选（标记 stale 如实呈现），显式
/// 「清空行情缓存」才是删除入口。历史日期缓存始终保留。
pub fn pack_number(row: &crate::core::pack::PackRow, key: &str) -> Option<f64> {
    row.data.get(key).and_then(|v| {
        v.as_f64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
    })
}
pub fn pack_file_rows<'a>(
    pack: &'a crate::core::pack::LoadedPack,
    dataset: &str,
    symbol: Option<&str>,
) -> Option<&'a Vec<crate::core::pack::PackRow>> {
    let meta = pack
        .manifest
        .files
        .iter()
        .find(|f| f.dataset == dataset && symbol.map(|s| f.symbol == s).unwrap_or(true))?;
    pack.files.get(&meta.path)
}
pub fn pack_kline_cached(
    pack: &crate::core::pack::LoadedPack,
    symbol: &str,
) -> Option<Cached<Vec<IndexPoint>>> {
    let rows = pack_file_rows(pack, "IndexDaily", Some(symbol))?;
    let mut points = Vec::new();
    for row in rows {
        let close = pack_number(row, "close").filter(|v| v.is_finite() && *v > 0.0)?;
        let volume = pack_number(row, "volume").filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0);
        points.push(IndexPoint {
            date: row.date.clone(),
            close,
            volume,
            ..Default::default()
        });
    }
    if points.is_empty() {
        return None;
    }
    Some(Cached {
        value: points,
        stale: true,
        cache_date: None,
        origin: DataOrigin::Pack,
        active_source: None,
    })
}
pub fn pack_etf_cached(
    pack: &crate::core::pack::LoadedPack,
    symbol: &str,
) -> Option<Cached<Vec<IndexPoint>>> {
    let rows = pack_file_rows(pack, "EtfDaily", Some(symbol))?;
    let mut points = Vec::new();
    for row in rows {
        let close = pack_number(row, "close").filter(|v| v.is_finite() && *v > 0.0)?;
        let volume = pack_number(row, "volume").filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0);
        points.push(IndexPoint {
            date: row.date.clone(),
            close,
            volume,
            ..Default::default()
        });
    }
    if points.is_empty() {
        None
    } else {
        Some(Cached {
            value: points,
            stale: true,
            cache_date: None,
            origin: DataOrigin::Pack,
            active_source: None,
        })
    }
}
pub fn pack_breadth(pack: &crate::core::pack::LoadedPack) -> Option<Breadth> {
    let rows = pack_file_rows(pack, "Breadth", None)?;
    let row = rows.last()?;
    let adv = pack_number(row, "adv").filter(|v| *v >= 0.0)? as u32;
    let dec = pack_number(row, "dec").filter(|v| *v >= 0.0)? as u32;
    let flat = pack_number(row, "flat").filter(|v| *v >= 0.0)? as u32;
    let breadth = Breadth {
        adv,
        dec,
        flat,
        date: row.date.clone(),
    };
    breadth_counts_ok(&breadth).then_some(breadth)
}
pub fn pack_bond(pack: &crate::core::pack::LoadedPack) -> Option<Cached<Vec<(String, f64)>>> {
    let meta = pack
        .manifest
        .files
        .iter()
        .find(|f| f.dataset == "Bond10")?;
    // P1-06：构建时未执行同日冲突检测的 Pack（旧包）会把冲突折叠成单值，
    // 读出来也看不出冲突，因此整段不得当作有效国债序列。
    if meta.conflict_checked != Some(true) {
        return None;
    }
    let rows = pack.files.get(&meta.path)?;
    let mut by_date: BTreeMap<String, f64> = BTreeMap::new();
    for row in rows {
        let value = pack_number(row, "yield").or_else(|| pack_number(row, "value"))?;
        if !value.is_finite() {
            continue;
        }
        match by_date.get(&row.date) {
            Some(previous) if (*previous - value).abs() < 1e-9 => {}
            // Pack 中若仍残留同日不同值（旧包/外部导入），整段不可用，不能后行覆盖前行。
            Some(_) => return None,
            None => {
                by_date.insert(row.date.clone(), value);
            }
        }
    }
    if by_date.is_empty() {
        None
    } else {
        Some(Cached {
            value: by_date.into_iter().collect(),
            stale: true,
            cache_date: None,
            origin: DataOrigin::Pack,
            active_source: None,
        })
    }
}
#[cfg(test)]
pub fn pack_bond_for_test(
    pack: &crate::core::pack::LoadedPack,
) -> Option<Cached<Vec<(String, f64)>>> {
    pack_bond(pack)
}
pub fn pack_margin(pack: &crate::core::pack::LoadedPack) -> Option<Cached<MarginInfo>> {
    let rows = pack_file_rows(pack, "Margin", None)?;
    let row = rows.last()?;
    let mut info: MarginInfo =
        serde_json::from_value(Value::Object(row.data.clone())).ok()?;
    if info.as_of.is_empty() {
        info.as_of = row.date.clone();
    }
    Some(Cached {
        value: info,
        stale: true,
        cache_date: None,
        origin: DataOrigin::Pack,
        active_source: None,
    })
}
pub fn required_data_error(
    online: &anyhow::Error,
    pack_attempt: &std::result::Result<crate::core::pack::LoadedPack, String>,
) -> anyhow::Error {
    let online_text = format!("{online:#}");
    match pack_attempt {
        Ok(_) => anyhow!(
            "REQUIRED_DATA_UNAVAILABLE：沪深300核心日线在线失败（{online_text}）；本地 Pack 不含沪深300核心日线"
        ),
        Err(e) if e.starts_with("PACK_CURRENT_MISSING") => anyhow!(
            "REQUIRED_DATA_UNAVAILABLE：沪深300核心日线在线失败（{online_text}）；PACK_NOT_INITIALIZED：本地 Pack 未初始化（{e}）"
        ),
        Err(e) => anyhow!(
            "REQUIRED_DATA_UNAVAILABLE：沪深300核心日线在线失败（{online_text}）；PACK_INVALID：本地 Pack 校验失败（{e}）"
        ),
    }
}
pub fn data_mode_from(sources: &[SourceStatus]) -> String {
    let mut online = false;
    let mut local = false;
    for source in sources.iter().filter(|s| s.status != "missing") {
        match source.origin.as_str() {
            "online" => online = true,
            "cache" | "pack" | "sqlite" => local = true,
            _ => {}
        }
    }
    match (online, local) {
        (true, false) => "online",
        (true, true) => "mixed",
        (false, true) => "offline",
        (false, false) => "unavailable",
    }
    .to_string()
}
pub fn panic_payload_message(err: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = err.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = err.downcast_ref::<String>() {
        s.clone()
    } else {
        "未知 panic".to_string()
    }
}
pub fn join_fetch_result<T>(
    handle: std::thread::ScopedJoinHandle<'_, Result<T>>,
    label: &str,
) -> Result<T> {
    match handle.join() {
        Ok(res) => res,
        Err(payload) => Err(anyhow!(
            "{label} 抓取线程异常：{}",
            panic_payload_message(payload)
        )),
    }
}
pub fn join_breadth_result(
    handle: std::thread::ScopedJoinHandle<'_, BreadthOutcome>,
) -> BreadthOutcome {
    match handle.join() {
        Ok(outcome) => outcome,
        Err(payload) => BreadthOutcome {
            breadth: None,
            source: "东方财富/乐咕".into(),
            stale: false,
            cache_date: None,
            error: format!("涨跌家数抓取线程异常：{}", panic_payload_message(payload)),
            origin: DataOrigin::Online,
        },
    }
}
pub fn fetch_online_market(force: bool) -> OnlineMarketData {
    let (hs300_result, quotes_result, breadth_result, sh_index_result) =
        std::thread::scope(|s| {
            let hs300 =
                s.spawn(move || sina_kline_with("sh000300", 2500, force).context("沪深300 历史拉取失败"));
            let quotes = s.spawn(move || {
                sina_quotes_with(&[
                    "s_sh000001", "s_sz399001", "s_sh000300",
                    "s_sh000016", "s_sh000905", "s_sz399673",
                ], force)
                .context("新浪快照拉取失败")
            });
            let breadth = s.spawn(breadth_with_cache);
            let sh_index =
                s.spawn(move || sina_kline_with("sh000001", 130, force).context("上证指数历史拉取失败"));
            (
                join_fetch_result(hs300, "沪深300"),
                join_fetch_result(quotes, "新浪快照"),
                join_breadth_result(breadth),
                join_fetch_result(sh_index, "上证指数"),
            )
        });

    let (
        valuation_fetches,
        pe_results,
        bond_result,
        margin_result,
        ah_premium_result,
        dividend_result,
        etf_result,
        spread_a_result,
        spread_b_result,
    ) = std::thread::scope(|s| {
        let mut valuation_handles = Vec::with_capacity(VALUATION_SYMBOLS.len() - 1);
        for (symbol, _) in &VALUATION_SYMBOLS[1..] {
            let symbol = *symbol;
            valuation_handles.push((symbol, s.spawn(move || sina_kline_with(symbol, 2500, force))));
        }
        let pe_handles: Vec<(&'static str, _)> = [
            ("000300", "沪深300"),
            ("000905", "中证500"),
            ("000016", "上证50"),
        ]
        .iter()
        .map(|(code, _)| {
            let code = *code;
            (code, s.spawn(move || csindex_pe_series_with(code, force)))
        })
        .collect();
        let bond_handle = s.spawn(move || bond10_series_with(force));
        let margin_handle = s.spawn(move || margin_info_with(force));
        let ah_handle = s.spawn(move || ah_premium_info_with(force));
        let dividend_handle = s.spawn(move || csindex_indicator_with("000300", force));
        let etf_handle = s.spawn(move || sina_kline_with("sh510300", 60, force));
        let spread_a = s.spawn(move || sina_kline_with("sh000016", 30, force));
        let spread_b = s.spawn(move || sina_kline_with("sz399673", 30, force));
        (
            valuation_handles
                .into_iter()
                .map(|(symbol, h)| join_fetch_result(h, symbol))
                .collect::<Vec<_>>(),
            pe_handles
                .into_iter()
                .map(|(code, h)| (code, join_fetch_result(h, code)))
                .collect::<Vec<_>>(),
            join_fetch_result(bond_handle, "国债收益率"),
            join_fetch_result(margin_handle, "两融余额"),
            join_fetch_result(ah_handle, "AH股溢价"),
            join_fetch_result(dividend_handle, "沪深300股息"),
            join_fetch_result(etf_handle, "510300日线"),
            join_fetch_result(spread_a, "上证50日线"),
            join_fetch_result(spread_b, "创业板50日线"),
        )
    });

    OnlineMarketData {
        hs300_result,
        quotes_result,
        breadth_result,
        sh_index_result,
        valuation_fetches,
        pe_results,
        bond_result,
        margin_result,
        ah_premium_result,
        dividend_result,
        etf_result,
        spread_a_result,
        spread_b_result,
    }
}
/// 在线抓取 + 本地 Pack/缓存降级后的快照入口。
pub fn fetch_market(force: bool) -> Result<MarketSnapshot> {
    assemble_market(fetch_online_market(force), &crate::core::store::data_dir())
}
pub fn assemble_market(online: OnlineMarketData, data_dir: &std::path::Path) -> Result<MarketSnapshot> {
    // B2：force 只作为本次请求的缓存策略向下传递，不设置进程级全局状态。
    let mut notes: Vec<String> = Vec::new();
    let mut stale_dates: Vec<String> = Vec::new();
    let mut sources: Vec<SourceStatus> = Vec::new();

    let OnlineMarketData {
        hs300_result,
        quotes_result,
        breadth_result,
        sh_index_result,
        valuation_fetches,
        pe_results,
        bond_result,
        margin_result,
        ah_premium_result,
        dividend_result,
        etf_result,
        spread_a_result,
        spread_b_result,
    } = online;

    // P1.6 必需/可选矩阵：必需=沪深300日线 close/core date；下列其余均为可选。
    // 只有在线缺失且存在可兜底字段时才读取并校验本地 Pack，避免在线正常时全量扫包。
    let needs_pack = hs300_result.is_err()
        || sh_index_result.is_err()
        || breadth_result.breadth.is_none()
        || valuation_fetches.iter().any(|r| r.is_err())
        || bond_result.is_err()
        || margin_result.is_err()
        || etf_result.is_err()
        || spread_a_result.is_err()
        || spread_b_result.is_err();
    let pack_attempt = if needs_pack {
        crate::core::pack::load_current(data_dir)
    } else {
        Err("PACK_NOT_NEEDED：在线数据完整，未读取本地 Pack".to_string())
    };
    let pack = pack_attempt.as_ref().ok();
    let mut pack_used = false;

    let hs300_c = match hs300_result {
        Ok(cached) => cached,
        Err(error) => match pack.and_then(|p| pack_kline_cached(p, "sh000300")) {
            Some(cached) => {
                pack_used = true;
                notes.push("沪深300 使用本地 Pack".to_string());
                cached
            }
            None => return Err(required_data_error(&error, &pack_attempt)),
        },
    };
    note_stale(&hs300_c, &mut stale_dates);
    let price_stale = hs300_c.stale;
    sources.push(kline_source_status(
        "kline_sh000300_2500",
        "沪深300日线",
        &hs300_c.value,
        &hs300_c,
    ));
    let hs300 = hs300_c.value;
    let core_date = hs300
        .last()
        .map(|p| normalize_date(&p.date))
        .unwrap_or_default();
    notes.push(kline_provider_label(&hs300).to_string());
    let (quotes_c, quotes_error) = match quotes_result {
        Ok(cached) => (Some(cached), None),
        Err(error) => (None, Some(error)),
    };
    let core_quote_stale = quotes_c.as_ref().map(|c| c.stale).unwrap_or(true);
    if let Some(cached) = &quotes_c {
        note_stale(cached, &mut stale_dates);
        let usable = cached
            .value
            .iter()
            .any(|q| q.price.is_some() && q.pct.is_some());
        if usable {
            sources.push(source_status(
                "quotes",
                "宽基快照",
                core_date.clone(),
                cached,
                "新浪快照",
            ));
        } else {
            sources.push(failed_source(
                "quotes",
                "宽基快照",
                "新浪快照",
                "QUOTES_FIELDS_MISSING：价格/涨跌幅等必填字段全缺失",
            ));
        }
    } else if let Some(error) = &quotes_error {
        sources.push(failed_source(
            "quotes",
            "宽基快照",
            "新浪快照",
            &format!("QUOTES_UNAVAILABLE: {error:#}"),
        ));
    }
    let quotes = quotes_c.map(|c| c.value).unwrap_or_default();
    let mut breadth_outcome = breadth_result;
    if breadth_outcome.breadth.is_none() {
        if let Some(breadth) = pack.and_then(pack_breadth) {
            pack_used = true;
            breadth_outcome = BreadthOutcome {
                breadth: Some(breadth),
                source: "本地 Pack".to_string(),
                stale: true,
                cache_date: None,
                error: String::new(),
                origin: DataOrigin::Pack,
            };
        }
    }
    let breadth = breadth_outcome.breadth.clone().filter(breadth_counts_ok);
    if breadth.is_none() && breadth_outcome.breadth.is_some() {
        breadth_outcome.error = "BREADTH_ALL_ZERO：涨跌平全零".to_string();
    }
    let breadth_source = breadth_outcome.source.clone();
    let breadth_failure = breadth_outcome.error.clone();
    let (breadth_adv, breadth_dec, breadth_flat, breadth_date) = match &breadth {
        Some(b) => (b.adv, b.dec, b.flat, normalize_date(&b.date)),
        None => (0, 0, 0, String::new()),
    };
    let (breadth_date_missing, breadth_date_stale, breadth_date_reason) =
        breadth_evidence_status(&breadth_date, &core_date);
    let mut breadth_missing = breadth.is_none() || breadth_date_missing;
    let breadth_stale = !breadth_missing && (breadth_date_stale || breadth_outcome.stale);
    let mut breadth_reason = if breadth.is_none() {
        if breadth_failure.contains("BREADTH_ALL_ZERO") {
            "BREADTH_ALL_ZERO".to_string()
        } else {
            "BREADTH_UNAVAILABLE".to_string()
        }
    } else {
        String::new()
    };
    if !breadth.is_none() && breadth_date_missing {
        breadth_missing = true;
        breadth_reason = breadth_date_reason.to_string();
    } else if breadth_stale {
        breadth_reason = "BREADTH_STALE".to_string();
    }
    if breadth_missing {
        let detail = if breadth_failure.is_empty() {
            breadth_date_reason.to_string()
        } else {
            breadth_failure
        };
        notes.push(format!("涨跌家数缺失（{detail}）"));
        sources.push(failed_source(
            "breadth",
            "涨跌家数",
            "东方财富/乐咕",
            &format!("{}: {detail}", breadth_reason),
        ));
    } else {
        let (status_source, status_reason) = if breadth_stale {
            let reason = match breadth_outcome.origin {
                DataOrigin::Pack => "PACK_FALLBACK",
                DataOrigin::Cache => "BREADTH_CACHE_FALLBACK",
                DataOrigin::Online => "BREADTH_STALE",
                DataOrigin::Sqlite => "SQLITE_FALLBACK",
            };
            let source = if breadth_outcome.origin == DataOrigin::Pack {
                "本地 Pack"
            } else {
                breadth_source.as_str()
            };
            notes.push(if breadth_outcome.origin == DataOrigin::Pack {
                "涨跌家数使用本地 Pack".to_string()
            } else {
                format!("涨跌家数为旧数据（{breadth_date}）")
            });
            (source.to_string(), reason.to_string())
        } else {
            notes.push(breadth_source.clone());
            (breadth_source.clone(), "OK".to_string())
        };
        sources.push(SourceStatus {
            key: "breadth".into(),
            label: "涨跌家数".into(),
            data_date: breadth_date.clone(),
            cache_date: breadth_outcome.cache_date.as_ref().map(|d| format_cache_date(d)),
            stale: breadth_stale,
            source: status_source,
            reason: status_reason,
            status: if breadth_stale { "stale" } else { "available" }.into(),
            origin: breadth_outcome.origin.as_str().into(),
        });
    }
    let sh_index_c = match sh_index_result {
        Ok(cached) => Some(cached),
        Err(error) => {
            let cached = pack
                .and_then(|p| pack_kline_cached(p, "sh000001"))
                .filter(|c| c.value.iter().any(|p| p.volume > 0.0));
            if cached.is_some() {
                pack_used = true;
                notes.push("上证量能使用本地 Pack".to_string());
            } else {
                sources.push(failed_source(
                    "kline_sh000001_130",
                    "上证指数日线",
                    "中证/新浪/腾讯 K线",
                    &format!("INDEX_VOLUME_FETCH_FAILED: {error:#}"),
                ));
            }
            cached
        }
    };
    let sh_index_stale = sh_index_c.as_ref().map(|c| c.stale).unwrap_or(false);
    if let Some(cached) = &sh_index_c {
        note_stale(cached, &mut stale_dates);
        sources.push(kline_source_status(
            "kline_sh000001_130",
            "上证指数日线",
            &cached.value,
            cached,
        ));
    }
    let sh_index = sh_index_c.map(|c| c.value).unwrap_or_default();

    let mut resolved_valuations = Vec::with_capacity(valuation_fetches.len());
    for (index, result) in valuation_fetches.into_iter().enumerate() {
        match result {
            Ok(cached) => resolved_valuations.push(Ok(cached)),
            Err(error) => match pack.and_then(|p| pack_kline_cached(p, VALUATION_SYMBOLS[index + 1].0)) {
                Some(cached) => {
                    pack_used = true;
                    notes.push(format!("{}日线使用本地 Pack", VALUATION_SYMBOLS[index + 1].1));
                    resolved_valuations.push(Ok(cached));
                }
                None => resolved_valuations.push(Err(error)),
            },
        }
    }
    let valuation_fetches = resolved_valuations;
    let bond_result = match bond_result {
        Ok(cached) => Ok(cached),
        Err(error) => match pack.and_then(pack_bond) {
            Some(cached) => {
                pack_used = true;
                notes.push("10年期国债使用本地 Pack".to_string());
                Ok(cached)
            }
            None => Err(error),
        },
    };
    let margin_result = match margin_result {
        Ok(cached) => Ok(cached),
        Err(error) => match pack.and_then(pack_margin) {
            Some(cached) => {
                pack_used = true;
                notes.push("两融余额使用本地 Pack".to_string());
                Ok(cached)
            }
            None => Err(error),
        },
    };
    let etf_result = match etf_result {
        Ok(cached) => Ok(cached),
        Err(error) => match pack.and_then(|p| pack_etf_cached(p, "510300")) {
            Some(cached) => {
                pack_used = true;
                notes.push("510300 日线使用本地 Pack".to_string());
                Ok(cached)
            }
            None => Err(error),
        },
    };
    let spread_a_result = match spread_a_result {
        Ok(cached) => Ok(cached),
        Err(error) => match pack.and_then(|p| pack_kline_cached(p, "sh000016")) {
            Some(cached) => {
                pack_used = true;
                Ok(cached)
            }
            None => Err(error),
        },
    };
    let spread_b_result = match spread_b_result {
        Ok(cached) => Ok(cached),
        Err(error) => match pack.and_then(|p| pack_kline_cached(p, "sz399673")) {
            Some(cached) => {
                pack_used = true;
                Ok(cached)
            }
            None => Err(error),
        },
    };

    let amount_yi = turnover_yi(&quotes);
    // A7：缺报价/缺成交额时 sum() 会落到 0；用标记把「真 0」与「缺失」分开。
    let amount_missing = ["上证指数", "深证成指"].iter().any(|name| {
        quotes
            .iter()
            .find(|q| q.name.trim() == *name)
            .and_then(|q| q.amount_wan)
            .is_none()
    });
    let mut last_pct = 0.0f64;
    let mut pct_missing = true;
    for q in &quotes {
        if q.name.contains("沪深300") {
            if let Some(pct) = q.pct {
                // 新浪返回的涨跌幅为百分数（如 -0.59），统一换算为小数
                last_pct = pct / 100.0;
                pct_missing = false;
            }
        }
    }
    let last_price = hs300.last().map(|p| p.close).unwrap_or(0.0);
    let price_missing = hs300
        .last()
        .map(|p| !(p.close.is_finite() && p.close > 0.0))
        .unwrap_or(true);

    // 宽基指数快照（结构分化展示）；价格或涨跌幅缺失时不伪造 0。
    let mut indices = Vec::new();
    for wanted in ["上证指数", "上证50", "沪深300", "中证500", "创业板50"] {
        if let Some(q) = quotes.iter().find(|q| q.name == wanted) {
            if let (Some(price), Some(pct)) = (q.price, q.pct) {
                indices.push(IndexQuote {
                    name: q.name.clone(),
                    price,
                    pct: pct / 100.0,
                });
            }
        }
    }

    // 20 日结构分化：上证50 相对 创业板50 的收益差（同一共同交易日窗口）
    // B2：结构分化的两条日线分别登记；一侧失败/回退不影响另一侧来源记录。
    let mut spread_a_points: Option<Vec<IndexPoint>> = None;
    let mut spread_b_points: Option<Vec<IndexPoint>> = None;
    match &spread_a_result {
        Ok(a) => {
            note_stale(a, &mut stale_dates);
            sources.push(kline_source_status(
                "kline_sh000016_30",
                "上证50日线",
                &a.value,
                a,
            ));
            spread_a_points = Some(a.value.clone());
        }
        Err(e) => sources.push(failed_source("kline_sh000016_30", "上证50日线", "中证/新浪/腾讯 K线", &format!("SPREAD_A_FETCH_FAILED: {e:#}"))),
    }
    match &spread_b_result {
        Ok(b) => {
            note_stale(b, &mut stale_dates);
            sources.push(kline_source_status(
                "kline_sz399673_30",
                "创业板50日线",
                &b.value,
                b,
            ));
            spread_b_points = Some(b.value.clone());
        }
        Err(e) => sources.push(failed_source("kline_sz399673_30", "创业板50日线", "新浪/腾讯 K线", &format!("SPREAD_B_FETCH_FAILED: {e:#}"))),
    }
    let spread20 = match (spread_a_points.as_deref(), spread_b_points.as_deref()) {
        (Some(a), Some(b)) => aligned_spread20(a, b),
        _ => None,
    };

    // 量能分位：上证指数成交量 120 日分位；短历史/缺量/落后目标日均不得冒充。
    let vols: Vec<f64> = sh_index.iter().map(|p| p.volume).collect();
    // 只校验真正进入 120 日分位的窗口；更早的休市占位行不应污染当前证据。
    let volume_invalid = sh_index
        .iter()
        .rev()
        .take(120)
        .any(|p| !p.volume.is_finite() || p.volume <= 0.0);
    let sh_last_date = sh_index
        .last()
        .map(|p| normalize_date(&p.date))
        .unwrap_or_default();
    let volume_lagging = !sh_last_date.is_empty()
        && !core_date.is_empty()
        && sh_last_date < core_date;
    let vol_window = if volume_invalid || volume_lagging {
        None
    } else {
        percentile_last_window(&vols, 120)
    };
    let vol_missing = vol_window.is_none();
    let vol_stale = sh_index_stale || volume_lagging;
    let vol_pct = vol_window.unwrap_or(0.0);
    let vol_reason = if vols.is_empty() {
        "VOLUME_SERIES_EMPTY".to_string()
    } else if volume_invalid {
        "VOLUME_INVALID".to_string()
    } else if volume_lagging {
        "VOLUME_LAGGING".to_string()
    } else if vol_window.is_none() {
        "VOLUME_INSUFFICIENT_SAMPLE".to_string()
    } else if sh_index_stale {
        "VOLUME_STALE".to_string()
    } else {
        String::new()
    };

    // 5) 估值（10 年点位分位）
    let mut valuations = Vec::new();
    for (index, (_symbol, name)) in VALUATION_SYMBOLS.iter().enumerate() {
        let points_ref = if index == 0 {
            Some(&hs300)
        } else {
            let symbol = VALUATION_SYMBOLS[index].0;
            let chain_label = if csindex_index_code(symbol).is_some() {
                "中证/新浪/腾讯 K线"
            } else {
                "新浪/腾讯 K线"
            };
            match valuation_fetches[index - 1].as_ref() {
                Ok(c) => {
                    note_stale(c, &mut stale_dates);
                    sources.push(kline_source_status(
                        &format!("kline_{}_2500", symbol),
                        &format!("{name}日线"),
                        &c.value,
                        c,
                    ));
                    Some(&c.value)
                }
                Err(e) => {
                    sources.push(failed_source(
                        &format!("kline_{}_2500", symbol),
                        &format!("{name}日线"),
                        chain_label,
                        &format!("LONG_HISTORY_FETCH_FAILED: {e:#}"),
                    ));
                    None
                }
            }
        };
        let Some(points) = points_ref else { continue };
        let closes: Vec<f64> = points.iter().map(|p| p.close).collect();
        let (hist, min, max) = histogram(&closes, 20);
        let as_of = points
            .last()
            .map(|p| normalize_date(&p.date))
            .unwrap_or_default();
        valuations.push(ValuationRow {
            name: name.to_string(),
            value: *closes.last().unwrap_or(&0.0),
            pct: percentile_last_window(&closes, 2500),
            as_of,
            hist,
            min,
            max,
        });
    }

    // 6.5) 估值锚增强：PE 序列交给价值研判模块统一评估（不再在数据层各算各的）。
    // 供应商单项失败 → series=None：估值行仍保留为「缺失」，不能省略指数。
    let mut pe_inputs: Vec<PeInputRef> = Vec::new();
    for (code, result) in &pe_results {
        let name = match *code {
            "000300" => "沪深300",
            "000905" => "中证500",
            "000016" => "上证50",
            _ => "未知指数",
        };
        let series = match result {
            Ok(c) => {
                note_stale(c, &mut stale_dates);
                sources.push(source_status(
                    &format!("pe_{code}"),
                    &format!("{name} PE"),
                    c.value.last().map(|(d, _)| normalize_date(d)).unwrap_or_default(),
                    c,
                    "中证指数",
                ));
                Some(&c.value)
            }
            Err(e) => {
                sources.push(failed_source(
                    &format!("pe_{code}"),
                    &format!("{name} PE"),
                    "中证指数",
                    &format!("PE_FETCH_FAILED: {e:#}"),
                ));
                None
            }
        };
        pe_inputs.push((*code, name, series));
    }

    let bond_err = bond_result.as_ref().err().map(|e| format!("{e:#}"));
    let bond_c = bond_result.ok();
    if let Some(c) = &bond_c {
        note_stale(c, &mut stale_dates);
        sources.push(source_status(
            "bond10",
            "10年期国债",
            c.value.last().map(|(d, _)| normalize_date(d)).unwrap_or_default(),
            c,
            "东方财富",
        ));
    }
    if bond_c.is_none() {
        if let Some(e) = &bond_err {
            sources.push(failed_source("bond10", "10年期国债", "东方财富", &format!("BOND_FETCH_FAILED: {e}")));
        }
    }
    let bond_series = bond_c.map(|c| c.value);
    // 原始展示也只取“最新日唯一且有效”的值；最新日冲突/缺失时显示未知，
    // 不能把较早值或冲突中的最后一条当作当前收益率。
    let eval_now = now_cst().date_naive().format("%Y-%m-%d").to_string();
    let bond_latest = bond_series.as_ref().and_then(|s| bond_display(s, &eval_now));
    let bond10 = bond_latest.as_ref().map(|(_, v)| *v);
    let bond_as_of = bond_latest.as_ref().map(|(d, _)| d.clone());
    let margin_err = margin_result.as_ref().err().map(|e| format!("{e:#}"));
    let margin_c = margin_result.ok();
    if let Some(c) = &margin_c {
        note_stale(c, &mut stale_dates);
        sources.push(source_status("margin", "两融余额", normalize_date(&c.value.as_of), c, "东方财富"));
    }
    if margin_c.is_none() {
        if let Some(e) = &margin_err {
            sources.push(failed_source("margin", "两融余额", "东方财富", &format!("MARGIN_FETCH_FAILED: {e}")));
        }
    }
    let margin = margin_c.map(|c| c.value);
    let ah_err = ah_premium_result.as_ref().err().map(|e| format!("{e:#}"));
    let ah_c = ah_premium_result.ok();
    if let Some(c) = &ah_c {
        note_stale(c, &mut stale_dates);
        sources.push(source_status(
            "ah_premium",
            "AH股溢价指数",
            c.value.as_of.clone(),
            c,
            "东方财富",
        ));
    } else if let Some(e) = &ah_err {
        sources.push(failed_source(
            "ah_premium",
            "AH股溢价指数",
            "东方财富",
            &format!("AH_PREMIUM_FETCH_FAILED: {e}"),
        ));
    }
    let ah_premium = ah_c.map(|c| c.value);
    let dividend_err = dividend_result.as_ref().err().map(|e| format!("{e:#}"));
    let dividend_c = dividend_result.ok();
    let dividend_rows_all: Vec<(String, f64, f64)> = dividend_c
        .as_ref()
        .map(|c| c.value.clone())
        .unwrap_or_default();
    if let Some(c) = &dividend_c {
        note_stale(c, &mut stale_dates);
        sources.push(source_status(
            "div_000300",
            "沪深300股息率",
            c.value.last().map(|(d, _, _)| normalize_date(d)).unwrap_or_default(),
            c,
            "中证指数",
        ));
    }
    if dividend_c.is_none() {
        if let Some(e) = &dividend_err {
            sources.push(failed_source("div_000300", "沪深300股息率", "中证指数", &format!("DIVIDEND_FETCH_FAILED: {e}")));
        }
    }
    let dividend = dividend_c.and_then(|c| dividend_info_from_rows(&c.value));
    let etf_err = etf_result.as_ref().err().map(|e| format!("{e:#}"));
    let etf_c = etf_result.ok();
    if let Some(c) = &etf_c {
        note_stale(c, &mut stale_dates);
        sources.push(kline_source_status(
            "kline_sh510300_60",
            "510300 日线",
            &c.value,
            c,
        ));
    }
    if etf_c.is_none() {
        if let Some(e) = &etf_err {
            sources.push(failed_source("kline_sh510300_60", "510300 日线", "新浪/腾讯 K线", &format!("ETF_QUOTE_FETCH_FAILED: {e}")));
        }
    }
    let etf_vol_pct = etf_c.and_then(|c| {
        let last_date = c.value.last().map(|p| normalize_date(&p.date))?;
        if !core_date.is_empty() && last_date < core_date {
            return None;
        }
        let mut vols = Vec::with_capacity(c.value.len());
        for point in &c.value {
            if !point.volume.is_finite() || point.volume <= 0.0 {
                return None;
            }
            vols.push(point.volume);
        }
        percentile_last_window(&vols, 60)
    });

    // 6) 温度与风险
    let total = (breadth_adv as u64 + breadth_dec as u64) as f64;
    let breadth_available = !breadth_missing && !breadth_stale && total > 0.0;
    let adv_ratio = if breadth_available {
        breadth_adv as f64 / total
    } else {
        0.0
    };
    let closes: Vec<f64> = hs300.iter().map(|p| p.close).collect();
    let ma60 = sma_last(&closes, 60);
    let mut temperature_reasons: Vec<&str> = Vec::new();
    let mut temperature_stale_reasons: Vec<&str> = Vec::new();
    if price_missing {
        temperature_reasons.push("PRICE_MISSING");
    } else if price_stale {
        temperature_stale_reasons.push("PRICE_STALE");
    }
    if vol_missing {
        temperature_reasons.push("VOLUME_SERIES_EMPTY");
    } else if vol_stale {
        temperature_stale_reasons.push("VOLUME_STALE");
    }
    if breadth_missing {
        temperature_reasons.push("BREADTH_UNAVAILABLE");
    } else if breadth_stale {
        temperature_stale_reasons.push("BREADTH_STALE");
    }
    let temperature_missing = !temperature_reasons.is_empty();
    let temperature_stale = !temperature_missing && !temperature_stale_reasons.is_empty();
    let temperature = if temperature_missing || temperature_stale {
        0.0
    } else {
        compute_market_temperature(adv_ratio, vol_pct, last_price, ma60)
    };
    let temperature_reason = temperature_reasons
        .iter()
        .chain(temperature_stale_reasons.iter())
        .copied()
        .collect::<Vec<_>>()
        .join("+");
    let risks = build_risks(&closes);

    // 7) 价值研判模块（1.2.13）：同一份 MarketReview 供桌面 UI / --report / AI 摘要共用，
    //    前端不复算市场结论。评估日=北京时间今天；序列只用 ≤ 评估日的历史。
    let eval_date = now_cst().date_naive();
    let empty_rows: Vec<(String, f64)> = Vec::new();
    let dividend_review_rows: Vec<(String, f64)> = dividend_rows_all
        .iter()
        .map(|(d, _, dy)| (d.clone(), *dy))
        .collect();
    let hs300_price_pct = valuations
        .iter()
        .find(|v| v.name == "沪深300")
        .and_then(|v| v.pct);
    let pe_series_for = |target_code: &str| -> Option<&[(String, f64)]> {
        pe_inputs
            .iter()
            .find(|(code, _, _)| *code == target_code)
            .and_then(|(_, _, s)| s.map(|v| v.as_slice()))
    };
    let valuation_scissors = valuation::valuation_scissors_detail_from_series(
        pe_series_for("000300"),
        pe_series_for("000905"),
        eval_date,
    );
    let mut review = valuation::build_review(&valuation::ReviewInput {
        eval: eval_date,
        pe_series: pe_inputs
            .iter()
            .map(|(code, name, series)| (*code, *name, series.as_deref().map(|v| v.as_slice())))
            .collect(),
        dividend_rows: dividend_review_rows.as_slice(),
        bond: bond_series.as_deref().unwrap_or(empty_rows.as_slice()),
        temperature: if temperature_missing {
            None
        } else {
            Some(temperature)
        },
        temperature_stale,
        vol_pct: if vol_missing { None } else { Some(vol_pct) },
        vol_stale,
        adv: if breadth_available {
            Some(breadth_adv)
        } else {
            None
        },
        dec: if breadth_available {
            Some(breadth_dec)
        } else {
            None
        },
        breadth_stale,
        spread20,
        hs300_price_pct,
        margin_pct_float: margin
            .as_ref()
            .and_then(|m| m.pct_float.map(|v| (v, normalize_date(&m.as_of)))),
        ah_premium: ah_premium
            .as_ref()
            .map(|a| (a.value, a.as_of.clone())),
        valuation_scissors: valuation_scissors
            .as_ref()
            .map(|s| (s.spread, s.as_of.clone())),
    });
    review.apply_ah_premium_pct(ah_premium.as_ref().and_then(|a| a.ah_premium_pct));
    // 兼容展示列：PE 现值/截至日与分位均来自模块（单一口径，不再各自计算）。
    let pe_rows: Vec<PeRow> = review
        .pe
        .iter()
        .filter_map(|p| {
            let pe = p.pe?;
            Some(PeRow {
                name: p.name.clone(),
                pe,
                pct: p.pct.unwrap_or(0.0),
                as_of: p.as_of.clone().unwrap_or_default(),
            })
        })
        .collect();
    // 股债性价比沿用 ErpInfo 形状；数值与分位来自模块（历史不足时无分位则不给 erp 卡）。
    let erp = if review.earnings_spread.status == valuation::Status::Available {
        review.earnings_spread.pct.map(|pct| ErpInfo {
            erp: review.earnings_spread.value.unwrap_or(0.0),
            pct,
        })
    } else {
        None
    };

    let trade_date = if !core_date.is_empty() {
        core_date.clone()
    } else {
        breadth_date.clone()
    };
    // 本次抓取是否用到了旧日期缓存/Pack/SQLite 降级；回退日期在 source_note 里如实标注。
    let sqlite_used = sources.iter().any(|s| s.origin == "sqlite");
    let stale = !stale_dates.is_empty()
        || breadth_outcome.stale
        || pack_used
        || sources.iter().any(|s| s.stale);
    if stale {
        let shown: Vec<String> = stale_dates.iter().map(|d| format_cache_date(d)).collect();
        if !shown.is_empty() {
            notes.push(format!("部分数据为旧缓存（{}）", shown.join(", ")));
        }
        if sqlite_used {
            notes.push("部分数据降级自本地数据库".to_string());
        }
    }
    let degraded_note = sqlite_used.then(|| "部分行情/估值源已降级读取本地 SQLite 历史库".to_string());
    let (pack_id, pack_as_of, pack_hash) = if pack_used {
        match &pack_attempt {
            Ok(loaded) => {
                notes.push(format!(
                    "本地 Pack {}（as_of {}）",
                    loaded.manifest.pack_id, loaded.manifest.as_of
                ));
                (
                    Some(loaded.manifest.pack_id.clone()),
                    Some(loaded.manifest.as_of.clone()),
                    Some(loaded.current.manifest_sha256.clone()),
                )
            }
            Err(_) => (None, None, None),
        }
    } else {
        (None, None, None)
    };
    let data_mode = data_mode_from(&sources);

    let snap = MarketSnapshot {
        trade_date,
        data_mode,
        pack_id,
        pack_as_of,
        pack_hash,
        core_date,
        breadth_date,
        idx_points: hs300,
        last_price,
        last_pct,
        adv: breadth_adv,
        dec: breadth_dec,
        flat: breadth_flat,
        amount_yi,
        vol_pct,
        price_missing,
        pct_missing,
        amount_missing,
        vol_missing,
        vol_reason,
        vol_stale,
        temperature_missing,
        temperature_reason,
        temperature_stale,
        breadth_missing,
        breadth_reason,
        breadth_stale,
        price_stale,
        core_quote_stale,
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
        band: if temperature_missing {
            "数据缺失"
        } else if temperature_stale {
            "数据过期"
        } else {
            temp_band(temperature)
        },
        risks,
        source_note: notes.join(" · "),
        stale,
        sources,
        review,
        ah_premium,
        valuation_scissors: valuation_scissors.as_ref().and_then(|s| {
            compute_valuation_scissors("000300", s.core_pe, "000905", s.style_pe, &s.as_of)
        }),
        degraded_note,
    };

    // 供独立控制台 CLI/MCP（shisui-cli）只读读取最新市场快照；跳过 2500 点 idx_points 以控制体积。
    if data_dir.is_dir() && (!snap.core_date.is_empty() || !snap.trade_date.is_empty()) {
        let cache = cache_dir_from(data_dir);
        let compact = serde_json::json!({
            "schema": "shisui-market-snapshot/1",
            "indices_pct_scale": "decimal",
            "trade_date": &snap.trade_date,
            "core_date": &snap.core_date,
            "data_mode": &snap.data_mode,
            "stale": snap.stale,
            "indices": &snap.indices,
            "amount_yi": snap.amount_yi,
            "amount_missing": snap.amount_missing,
            "core_quote_stale": snap.core_quote_stale,
            "bond10": snap.bond10,
            "bond_as_of": &snap.bond_as_of,
            "margin": &snap.margin,
            "adv": snap.adv,
            "dec": snap.dec,
            "flat": snap.flat,
            "breadth_date": &snap.breadth_date,
            "breadth_missing": snap.breadth_missing,
            "breadth_stale": snap.breadth_stale,
            "temperature": snap.temperature,
            "temperature_missing": snap.temperature_missing,
            "temperature_stale": snap.temperature_stale,
            "temperature_reason": &snap.temperature_reason,
            "band": snap.band,
            "pe_rows": &snap.pe_rows,
            "review": &snap.review,
        });
        if let Ok(text) = serde_json::to_string(&compact) {
            let _ = write_cache_atomic(&cache.join("latest_market_snapshot.json"), &text);
        }
    }

    Ok(snap)
}
pub fn csindex_pe_series(code: &str) -> Result<Cached<Vec<(String, f64)>>> {
    csindex_pe_series_with(code, false)
}
pub fn csindex_pe_series_with(
    code: &str,
    force: bool,
) -> Result<Cached<Vec<(String, f64)>>> {
    cached_json_with(&format!("csindex_pe_{code}"), force, || {
        csindex_pe_series_with_start(code, "20050101")
    })
}
pub fn bond10_series() -> Result<Cached<Vec<(String, f64)>>> {
    bond10_series_with(false)
}
pub fn bond10_series_with(force: bool) -> Result<Cached<Vec<(String, f64)>>> {
    cached_json_route_with("bond10", force, || {
        use crate::core::source_registry::{DatasetId, SourceRouter};
        let router = SourceRouter::global();
        let outcome = router
            .route(
                DatasetId::Bond10,
                "10y",
                None,
                |src| match src {
                    "eastmoney" => bond10_series_uncached().map_err(|e| format!("{e:#}")),
                    other => Err(format!("{other} 备源暂需手动更新")),
                },
                || {
                    let db = crate::core::db::ShisuiDb::open()?;
                    let rows = db.query_macro_series("bond_10y", None)?;
                    let series: Vec<(String, f64)> = rows
                        .into_iter()
                        .filter_map(|r| r.value.map(|v| (r.trade_date, v)))
                        .collect();
                    if series.is_empty() {
                        return Ok(None);
                    }
                    let last = series.last().map(|r| r.0.clone()).unwrap_or_default();
                    Ok(Some((series, last)))
                },
            )
            .map_err(|e| anyhow!("{e}"))?;
        if !outcome.stale {
            if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
                let db_rows: Vec<(String, Option<f64>)> = outcome
                    .value
                    .iter()
                    .filter(|(_, v)| v.is_finite() && *v > 0.0 && *v <= crate::core::valuation::YIELD_MAX)
                    .map(|(d, v)| (normalize_date(d), Some(*v)))
                    .filter(|(d, _)| d.len() == 10)
                    .collect();
                let refs: Vec<crate::core::db::MacroPointInput<'_>> = db_rows
                    .iter()
                    .map(|(d, v)| (d.as_str(), *v, None, None))
                    .collect();
                let _ = db.upsert_macro_series("bond_10y", &refs, &outcome.active_source);
                let _ = db.record_sync_success(
                    DatasetId::Bond10.as_str(),
                    "10y",
                    db_rows.last().map(|r| r.0.as_str()),
                    &outcome.active_source,
                );
            }
        } else {
            record_stale_route(DatasetId::Bond10.as_str(), "10y", &outcome);
        }
        let stale = outcome.stale;
        let active_source = outcome.active_source.clone();
        Ok(Cached::from_route(outcome.value, stale, active_source))
    })
}
pub fn margin_info() -> Result<Cached<MarginInfo>> {
    margin_info_with(false)
}
pub fn margin_info_with(force: bool) -> Result<Cached<MarginInfo>> {
    cached_json_route_with("margin2", force, || {
        use crate::core::source_registry::{DatasetId, SourceRouter};
        let router = SourceRouter::global();
        let outcome = router
            .route(
                DatasetId::Margin,
                "cn",
                None,
                |src| match src {
                    "eastmoney" => margin_info_uncached().map_err(|e| format!("{e:#}")),
                    other => Err(format!("未知两融源：{other}")),
                },
                || {
                    let db = crate::core::db::ShisuiDb::open()?;
                    let rows = db.query_macro_series("margin_pct_float", None)?;
                    let Some(last) = rows.last() else {
                        return Ok(None);
                    };
                    if let Some(meta) = last.meta_json.as_deref() {
                        if let Ok(info) = serde_json::from_str::<MarginInfo>(meta) {
                            return Ok(Some((info, last.trade_date.clone())));
                        }
                    }
                    Ok(None)
                },
            )
            .map_err(|e| anyhow!("{e}"))?;
        if !outcome.stale {
            let info = &outcome.value;
            let date = normalize_date(&info.as_of);
            if date.len() == 10 {
                if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
                    let meta = serde_json::to_string(info).ok();
                    let _ = db.upsert_macro_series(
                        "margin_pct_float",
                        &[(date.as_str(), info.pct_float, Some(date.as_str()), meta.as_deref())],
                        &outcome.active_source,
                    );
                    let _ = db.record_sync_success(
                        DatasetId::Margin.as_str(),
                        "cn",
                        Some(&date),
                        &outcome.active_source,
                    );
                }
            }
        } else {
            record_stale_route(DatasetId::Margin.as_str(), "cn", &outcome);
        }
        let stale = outcome.stale;
        let active_source = outcome.active_source.clone();
        Ok(Cached::from_route(outcome.value, stale, active_source))
    })
}
pub fn ah_premium_info() -> Result<Cached<AhPremiumInfo>> {
    ah_premium_info_with(false)
}
pub fn ah_premium_info_with(force: bool) -> Result<Cached<AhPremiumInfo>> {
    cached_json_route_with("ah_premium", force, ah_premium_info_uncached)
}
pub fn csindex_indicator_with(
    code: &str,
    force: bool,
) -> Result<Cached<Vec<(String, f64, f64)>>> {
    // P0.3：schema 变更（保留缺失行并用 -1 哨兵）→ 新缓存键，避免旧过滤结果继续生效。
    cached_json_with(&format!("div2_{code}"), force, || {
        csindex_indicator_uncached(code)
    })
}
