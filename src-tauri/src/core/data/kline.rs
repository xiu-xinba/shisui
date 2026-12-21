//! 指数/行情 K 线与 quote 抓取（T5 纯移动自 core/data.rs；外部路径由 core::data 重导出保持兼容）。
#![allow(unused_imports)]
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Read;
use std::time::Duration;
use super::valuation;
use super::*;

pub fn kline_latest_date(points: &[IndexPoint]) -> Option<chrono::NaiveDate> {
    points
        .iter()
        .filter_map(|p| chrono::NaiveDate::parse_from_str(normalize_date(&p.date).as_str(), "%Y-%m-%d").ok())
        .max()
}
/// 历史序列才套目标日与截断；1 根日线的报价快照要的是最新价（含盘中），不适用。
pub fn kline_target_for(datalen: u32) -> Option<chrono::NaiveDate> {
    (datalen > 1).then(current_kline_target)
}
/// 丢弃目标日之后的行（盘中未完成的当日 K 线），使序列末行恒为完整收盘价。
pub fn truncate_to_target(points: &mut Vec<IndexPoint>, target: chrono::NaiveDate) {
    let target_text = target.format("%Y-%m-%d").to_string();
    points.retain(|p| normalize_date(&p.date) <= target_text);
}
/// 只统计目标日及之前的行：比目标日更新的盘中行既不算最新日，也不算不完整。
pub fn kline_latest_date_upto(
    points: &[IndexPoint],
    target_text: &str,
) -> Option<chrono::NaiveDate> {
    points
        .iter()
        .filter(|p| normalize_date(&p.date).as_str() <= target_text)
        .filter_map(|p| {
            chrono::NaiveDate::parse_from_str(normalize_date(&p.date).as_str(), "%Y-%m-%d").ok()
        })
        .max()
}
/// 目标日及之前的最新行必须覆盖目标日且 close/volume 为正；否则说明该源不完整。
pub fn kline_incomplete_reason(points: &[IndexPoint], target: chrono::NaiveDate) -> Option<String> {
    let target_text = target.format("%Y-%m-%d").to_string();
    let latest = kline_latest_date_upto(points, &target_text);
    let latest_text = latest
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "none".into());
    let Some(target_point) = points
        .iter()
        .rev()
        .find(|p| normalize_date(&p.date) == target_text)
    else {
        return Some(format!(
            "KLINE_INCOMPLETE: target={target_text} latest={latest_text} missing_target_row"
        ));
    };
    if latest != Some(target) {
        return Some(format!(
            "KLINE_INCOMPLETE: target={target_text} latest={latest_text} lagging"
        ));
    }
    if !target_point.close.is_finite() || target_point.close <= 0.0 {
        return Some(format!(
            "KLINE_INCOMPLETE: target={target_text} latest={latest_text} close_invalid"
        ));
    }
    if !target_point.volume.is_finite() || target_point.volume <= 0.0 {
        return Some(format!(
            "KLINE_INCOMPLETE: target={target_text} latest={latest_text} volume_invalid"
        ));
    }
    None
}
pub fn mark_kline_last(points: &mut [IndexPoint], provider: &str, fallback_reason: Option<String>) {
    if let Some(last) = points.last_mut() {
        last.provider = Some(provider.to_string());
        last.fallback_reason = fallback_reason;
    }
}
/// 按顺序尝试 K 线源；成功时把真实 provider 与之前失败原因写到点上。
#[cfg(test)]
pub fn run_kline_chain(attempts: Vec<KlineAttempt<'_>>) -> Result<Vec<IndexPoint>> {
    run_kline_chain_at(attempts, None, 1)
}
/// P1-05：有目标交易日时，只有“目标日及之前的最新行完整且覆盖目标日”才采用；
/// 目标日之后的盘中行先截断，不算不完整。
/// 完整但短于 `want_len` 的源不会立刻返回：主源短序列不得挡住更长历史的备源。
/// 全部不完整时采用最接近目标的可用序列，并把缺口写到 last.fallback_reason。
#[cfg(test)]
pub fn run_kline_chain_at(
    attempts: Vec<KlineAttempt<'_>>,
    target: Option<chrono::NaiveDate>,
    want_len: usize,
) -> Result<Vec<IndexPoint>> {
    let mut errors: Vec<String> = Vec::new();
    let mut incomplete: Vec<(usize, &'static str, Vec<IndexPoint>, String, chrono::NaiveDate)> =
        Vec::new();
    let mut short_complete: Option<(usize, usize, &'static str, Vec<IndexPoint>)> = None;
    for (order, (provider, fetch)) in attempts.into_iter().enumerate() {
        match fetch() {
            Ok(mut points) if !points.is_empty() => {
                if let Some(target) = target {
                    truncate_to_target(&mut points, target);
                }
                if points.is_empty() {
                    errors.push(format!("{provider}: 截断到目标日后无数据"));
                    continue;
                }
                if let Some(target) = target {
                    if let Some(reason) = kline_incomplete_reason(&points, target) {
                        errors.push(format!("{provider}: {reason}"));
                        if let Some(latest) = kline_latest_date(&points) {
                            incomplete.push((order, provider, points, reason, latest));
                        }
                        continue;
                    }
                }
                if points.len() >= want_len {
                    let fallback = if errors.is_empty() {
                        None
                    } else {
                        Some(errors.join("；"))
                    };
                    mark_kline_last(&mut points, provider, fallback);
                    return Ok(points);
                }
                let longer = short_complete
                    .as_ref()
                    .is_none_or(|(_, len, _, _)| points.len() > *len);
                if longer {
                    short_complete = Some((order, points.len(), provider, points));
                }
            }
            Ok(_) => errors.push(format!("{provider}: 空数据")),
            Err(e) => errors.push(format!("{provider}: {e:#}")),
        }
    }
    if let Some((order, _, provider, mut points)) = short_complete {
        // 首个源就完整时不算回退；否则保留前面源的失败原因。
        let fallback = if order == 0 || errors.is_empty() {
            None
        } else {
            Some(errors.join("；"))
        };
        mark_kline_last(&mut points, provider, fallback);
        return Ok(points);
    }
    if let Some(target) = target {
        let mut best: Option<IncompleteKline> = None;
        for (order, provider, points, reason, latest) in incomplete {
            let distance = (latest - target).num_days().abs();
            let future = latest > target;
            let replace = match &best {
                None => true,
                Some((best_distance, best_future, best_order, _, _, _, _)) => {
                    (distance, future, order) < (*best_distance, *best_future, *best_order)
                }
            };
            if replace {
                best = Some((distance, future, order, provider, points, reason, latest));
            }
        }
        if let Some((_, _, _, provider, mut points, reason, _)) = best {
            let fallback = if errors.is_empty() {
                Some(reason)
            } else {
                Some(format!("{reason}；其他源：{}", errors.join("；")))
            };
            mark_kline_last(&mut points, provider, fallback);
            return Ok(points);
        }
    }
    Err(anyhow!("全部 K 线源失败：{}", errors.join("；")))
}
/// 指数/ETF 映射到东财 `secid`（`1.<code >` 沪市，`0.<code>` 深/京市）。
pub fn eastmoney_secid(symbol: &str) -> Option<String> {
    let s = symbol.trim().to_ascii_lowercase();
    if let Some(code) = s.strip_prefix("sh") {
        if code.len() == 6 && code.chars().all(|c| c.is_ascii_digit()) {
            return Some(format!("1.{code}"));
        }
    } else if let Some(code) = s.strip_prefix("sz").or_else(|| s.strip_prefix("bj")) {
        if code.len() == 6 && code.chars().all(|c| c.is_ascii_digit()) {
            return Some(format!("0.{code}"));
        }
    } else if s.len() == 6 && s.chars().all(|c| c.is_ascii_digit()) {
        if matches!(s.as_str(), "000001" | "000016" | "000300" | "000688" | "000905" | "000922")
            || s.starts_with("51")
            || s.starts_with("56")
            || s.starts_with("58")
            || s.starts_with("60")
            || s.starts_with("68")
        {
            return Some(format!("1.{s}"));
        }
        return Some(format!("0.{s}"));
    }
    None
}
/// 指数代码映射到蛋卷估值代码。
pub fn danjuan_symbol(code: &str) -> Option<&'static str> {
    match code.trim().to_ascii_uppercase().as_str() {
        "000300" => Some("SH000300"),
        "000016" => Some("SH000016"),
        "000905" => Some("SH000905"),
        "399006" => Some("SZ399006"),
        "000688" => Some("SH000688"),
        "H30269" => Some("CSIH30269"),
        "000922" => Some("SH000922"),
        _ => None,
    }
}
/// 解析东方财富 push2his 日 K 线（`f51,f52,f53,f54,f55,f56,f57`），含真实成交额（`amount_yi = f57 / 1e8`）。
pub fn parse_eastmoney_kline_points(text: &str, datalen: u32) -> Result<Vec<IndexPoint>> {
    let v: Value = serde_json::from_str(text)?;
    let klines = v
        .pointer("/data/klines")
        .and_then(|x| x.as_array())
        .ok_or_else(|| anyhow!("eastmoney kline 无 data.klines 数组"))?;
    let mut by_date: BTreeMap<String, IndexPoint> = BTreeMap::new();
    for row in klines {
        let Some(line) = row.as_str() else { continue };
        let parts: Vec<&str> = line.split(',').collect();
        if parts.len() < 6 {
            continue;
        }
        let date = normalize_date(parts[0]);
        if date.len() != 10 {
            continue;
        }
        let parse_pos = |i: usize| -> Option<f64> {
            parts.get(i)?.trim().parse::<f64>().ok().filter(|x| x.is_finite() && *x > 0.0)
        };
        let Some(close) = parse_pos(2) else { continue };
        let volume_lots = parts.get(5).and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
        let volume = if volume_lots.is_finite() && volume_lots >= 0.0 {
            volume_lots * 100.0
        } else {
            0.0
        };
        let amount_yi = parts
            .get(6)
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|a| a.is_finite() && *a >= 0.0)
            .map(|yuan| yuan / 1e8);
        by_date.insert(
            date.clone(),
            IndexPoint {
                date,
                close,
                volume,
                open: parse_pos(1),
                high: parse_pos(3),
                low: parse_pos(4),
                change_pct: None,
                amount_yi,
                provider: Some("eastmoney".to_string()),
                fallback_reason: None,
            },
        );
    }
    if by_date.is_empty() {
        return Err(anyhow!("eastmoney kline 返回空数据"));
    }
    let mut out: Vec<IndexPoint> = by_date.into_values().collect();
    if datalen > 0 && out.len() > datalen as usize {
        out = out.split_off(out.len() - datalen as usize);
    }
    Ok(out)
}
pub fn eastmoney_kline_uncached(symbol: &str, datalen: u32) -> Result<Vec<IndexPoint>> {
    let secid = eastmoney_secid(symbol).ok_or_else(|| anyhow!("无法映射东财 secid：{symbol}"))?;
    let lmt = datalen.max(1);
    let url = format!(
        "https://push2his.eastmoney.com/api/qt/stock/kline/get?secid={secid}&fields1=f1,f2,f3,f4,f5,f6&fields2=f51,f52,f53,f54,f55,f56,f57&klt=101&fqt=0&end=20500101&lmt={lmt}"
    );
    let text = http_text(
        &url,
        Some("https://quote.eastmoney.com/"),
        "eastmoney",
        kline_dataset(symbol),
    )?;
    parse_eastmoney_kline_points(&text, datalen)
}
/// 国证指数日线解析（`hq.cnindex.com.cn/market/market/getIndexDailyData`）。
pub fn parse_cnindex_kline_payload(text: &str, datalen: u32) -> Result<Vec<IndexPoint>> {
    let v: Value = serde_json::from_str(text)?;
    let rows = v
        .pointer("/data/data")
        .and_then(|x| x.as_array())
        .ok_or_else(|| anyhow!("cnindex kline 无 data.data 数组"))?;
    let mut by_date: BTreeMap<String, IndexPoint> = BTreeMap::new();
    for row in rows {
        let Some(arr) = row.as_array() else { continue };
        let date = match arr.first() {
            Some(Value::String(s)) => normalize_date(s),
            Some(Value::Number(n)) => n
                .as_i64()
                .and_then(chrono::DateTime::from_timestamp_millis)
                .map(|dt| dt.with_timezone(&cst_offset()).format("%Y-%m-%d").to_string())
                .unwrap_or_default(),
            _ => String::new(),
        };
        if date.len() != 10 {
            continue;
        }
        let f = |idx: usize| -> Option<f64> {
            arr.get(idx).and_then(|x| x.as_f64()).filter(|v| v.is_finite())
        };
        let Some(close) = f(5).or_else(|| f(1)).filter(|v| *v > 0.0) else {
            continue;
        };
        let volume = f(9).filter(|v| *v >= 0.0).unwrap_or(0.0);
        let amount_yi = f(8).filter(|v| *v >= 0.0).map(|yuan| yuan / 1e8);
        by_date.insert(
            date.clone(),
            IndexPoint {
                date,
                close,
                volume,
                open: f(3).filter(|v| *v > 0.0),
                high: f(2).filter(|v| *v > 0.0),
                low: f(4).filter(|v| *v > 0.0),
                change_pct: f(7).map(|p| p * 100.0),
                amount_yi,
                provider: Some("cnindex".to_string()),
                fallback_reason: None,
            },
        );
    }
    if by_date.is_empty() {
        return Err(anyhow!("cnindex kline 返回空数据"));
    }
    let mut out: Vec<IndexPoint> = by_date.into_values().collect();
    if datalen > 0 && out.len() > datalen as usize {
        out = out.split_off(out.len() - datalen as usize);
    }
    Ok(out)
}
pub fn cnindex_kline_uncached(code: &str, datalen: u32) -> Result<Vec<IndexPoint>> {
    let end = now_cst().format("%Y-%m-%d").to_string();
    let url = format!(
        "https://hq.cnindex.com.cn/market/market/getIndexDailyData?indexCode={code}&startDate=2015-01-01&endDate={end}"
    );
    let text = http_text(
        &url,
        Some("https://www.cnindex.com.cn/"),
        "cnindex",
        crate::core::source_registry::DatasetId::IndexDaily,
    )?;
    parse_cnindex_kline_payload(&text, datalen)
}
/// 指数日线路由：与 `run_kline_chain_at` 共用 `want_len`、最优不完整候选排序；
/// 上游尚未发布目标日（`incomplete`）属于业务滞后，不计入网络故障熔断计数，
/// 且返回 `stale=true` 避免覆写当日已存在的完整好缓存。
pub fn routed_kline_uncached(
    symbol: &str,
    datalen: u32,
    target: Option<chrono::NaiveDate>,
) -> Result<Cached<Vec<IndexPoint>>> {
    let cs_code = csindex_index_code(symbol);
    let pure_code = symbol.trim().trim_start_matches(|c: char| !c.is_ascii_digit());
    let router = crate::core::source_registry::SourceRouter::global();
    let preferred: &[&str] = if cs_code.is_some() {
        &["csindex", "sina", "tencent"]
    } else if pure_code == "399006" {
        &["sina", "tencent", "cnindex"]
    } else {
        &["sina", "tencent"]
    };
    let dataset = kline_dataset(symbol);
    let want_len = datalen.max(1) as usize;
    // 盘中（收盘前）上游会带当日未完成 bar；请求少量余量后再按目标日截断，
    // 避免 60/2500 等恰好等于窗口长度的序列截断后变 59/2499 导致分位缺失。
    let fetch_len = if target.is_some() && datalen > 0 {
        datalen.saturating_add(5)
    } else {
        datalen
    };
    let candidates = router.ordered_sources(dataset, Some(preferred));

    let mut errors: Vec<String> = Vec::new();
    let mut incomplete: Vec<(usize, &'static str, Vec<IndexPoint>, String, chrono::NaiveDate)> =
        Vec::new();
    let mut short_complete: Option<(usize, usize, &'static str, Vec<IndexPoint>)> = None;
    let mut selected: Option<(&'static str, Vec<IndexPoint>, Option<String>)> = None;

    for (order, src) in candidates.into_iter().enumerate() {
        if router.is_source_open(dataset, src) {
            errors.push(format!("{src}: 熔断冷却中"));
            continue;
        }
        let fetched = match src {
            "csindex" => {
                let Some(c) = cs_code else {
                    continue;
                };
                csindex_kline_uncached(c, fetch_len).map_err(|e| format!("{e:#}"))
            }
            "sina" => sina_kline_primary(symbol, fetch_len).map_err(|e| format!("{e:#}")),
            "tencent" => tencent_kline_uncached(symbol, fetch_len).map_err(|e| format!("{e:#}")),
            "eastmoney" => eastmoney_kline_uncached(symbol, fetch_len).map_err(|e| format!("{e:#}")),
            "cnindex" => cnindex_kline_uncached(pure_code, fetch_len).map_err(|e| format!("{e:#}")),
            other => {
                errors.push(format!("未知 K 线源：{other}"));
                continue;
            }
        };
        match fetched {
            Ok(mut points) if !points.is_empty() => {
                router.record_source_success(dataset, src);
                if let Some(tgt) = target {
                    truncate_to_target(&mut points, tgt);
                    if points.is_empty() {
                        errors.push(format!("{src}: 截断到目标日后无数据"));
                        continue;
                    }
                    if let Some(reason) = kline_incomplete_reason(&points, tgt) {
                        errors.push(format!("{src}: {reason}"));
                        if let Some(latest) = kline_latest_date(&points) {
                            incomplete.push((order, src, points, reason, latest));
                        }
                        continue;
                    }
                }
                if points.len() >= want_len {
                    let fb = (!errors.is_empty()).then(|| errors.join("；"));
                    mark_kline_last(&mut points, src, fb.clone());
                    selected = Some((src, points, fb));
                    break;
                }
                let longer = short_complete
                    .as_ref()
                    .is_none_or(|(_, len, _, _)| points.len() > *len);
                if longer {
                    short_complete = Some((order, points.len(), src, points));
                }
            }
            Ok(_) => {
                router.record_source_failure(dataset, src);
                errors.push(format!("{src}: 空数据"));
            }
            Err(e) => {
                router.record_source_failure(dataset, src);
                errors.push(format!("{src}: {e}"));
            }
        }
    }

    if selected.is_none() {
        if let Some((order, _, src, mut points)) = short_complete {
            let fb = if order == 0 || errors.is_empty() {
                None
            } else {
                Some(errors.join("；"))
            };
            mark_kline_last(&mut points, src, fb.clone());
            selected = Some((src, points, fb));
        }
    }

    if let Some((active_source, points, _)) = selected {
        if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
            let _ = db.upsert_index_daily(
                symbol,
                &points,
                Some("unadjusted_price_only_no_dividends"),
                active_source,
            );
            let last_date = points.last().map(|p| p.date.as_str());
            let _ = db.record_sync_success(dataset.as_str(), symbol, last_date, active_source);
        }
        return Ok(Cached::from_route(points, false, active_source.to_string()));
    }

    // 全部在线源均未返回目标日完整序列时，优先尝试 SQLite，其次返回最接近目标日的不完整序列（标 stale=true 不覆写好缓存）。
    if let Some(tgt) = target {
        let mut best: Option<IncompleteKline> = None;
        for (order, provider, points, reason, latest) in incomplete {
            let distance = (latest - tgt).num_days().abs();
            let future = latest > tgt;
            let replace = match &best {
                None => true,
                Some((best_distance, best_future, best_order, _, _, _, _)) => {
                    (distance, future, order) < (*best_distance, *best_future, *best_order)
                }
            };
            if replace {
                best = Some((distance, future, order, provider, points, reason, latest));
            }
        }
        if let Some((_, _, _, provider, mut points, reason, latest)) = best {
            let fb = if errors.is_empty() {
                Some(reason)
            } else {
                Some(format!("{reason}；其他源：{}", errors.join("；")))
            };
            mark_kline_last(&mut points, provider, fb);
            return Ok(Cached {
                value: points,
                stale: true,
                cache_date: Some(latest.format("%Y%m%d").to_string()),
                origin: DataOrigin::Online,
                active_source: Some(provider.to_string()),
            });
        }
    }

    if let Ok(db) = crate::core::db::ShisuiDb::open() {
        if let Ok(mut rows) = db.query_index_daily(symbol, Some(want_len)) {
            if !rows.is_empty() {
                let last_date = rows.last().map(|r| r.date.clone()).unwrap_or_default();
                let reason = if errors.is_empty() {
                    "ALL_ONLINE_SOURCES_FAILED".to_string()
                } else {
                    errors.join("；")
                };
                mark_kline_last(&mut rows, "sqlite_local", Some(reason.clone()));
                let outcome = crate::core::source_registry::RouteOutcome {
                    value: rows,
                    active_source: "sqlite_local".to_string(),
                    stale: true,
                    fallback_reason: Some(reason),
                    degraded_note: Some(format!("SQLITE_FALLBACK:{last_date}")),
                    attempts: Vec::new(),
                };
                record_stale_route(dataset.as_str(), symbol, &outcome);
                return Ok(Cached::from_route(
                    outcome.value,
                    true,
                    outcome.active_source,
                ));
            }
        }
    }

    Err(anyhow!("全部 K 线源失败：{}", errors.join("；")))
}
// ---------- 新浪：K线 ----------
/// K 线请求 URL 的生产构造（测试断言 symbol→URL 的生产路径映射，如
/// 指数 000300 必须走 sh000300 而不是 sz000300）。
pub fn kline_url(symbol: &str, datalen: u32) -> String {
    format!(
        "https://money.finance.sina.com.cn/quotes_service/api/json_v2.php/CN_MarketData.getKLineData?symbol={symbol}&scale=240&ma=no&datalen={datalen}"
    )
}
/// 腾讯行情备源：不复权日线（与新浪同口径）。仅在主源失败/坏正文时调用。
pub fn tencent_kline_uncached(symbol: &str, datalen: u32) -> Result<Vec<IndexPoint>> {
    let url = format!("https://web.ifzq.gtimg.cn/appstock/app/kline/kline?param={symbol},day,,,{datalen}");
    let text = http_text(&url, None, "tencent", kline_dataset(symbol))?;
    parse_tencent_kline(&text, symbol)
}
pub fn parse_tencent_kline(text: &str, symbol: &str) -> Result<Vec<IndexPoint>> {
    let v: Value = serde_json::from_str(text.trim())
        .with_context(|| format!("tencent kline 解析失败: {}", text.chars().take(80).collect::<String>()))?;
    if v.get("code").and_then(|x| x.as_i64()) != Some(0) {
        return Err(anyhow!("tencent kline code={:?}", v.get("code")));
    }
    let rows = v.pointer(&format!("/data/{symbol}/day"))
        .and_then(|x| x.as_array())
        .ok_or_else(|| anyhow!("tencent kline 无 day 数组"))?;
    let mut out = Vec::new();
    for row in rows {
        let Some(a) = row.as_array() else { continue };
        let day = a.first().and_then(|x| x.as_str()).unwrap_or_default().to_string();
        let close = a.get(2).and_then(|x| x.as_str()).unwrap_or("0").parse::<f64>().unwrap_or(0.0);
        let raw_volume = a.get(5).and_then(|x| x.as_str()).unwrap_or("0").parse::<f64>().unwrap_or(0.0);
        let volume = if raw_volume.is_finite() && raw_volume >= 0.0 { raw_volume } else { 0.0 };
        if !day.is_empty() && close.is_finite() && close > 0.0 {
            out.push(IndexPoint { date: day, close, volume, ..Default::default() });
        }
    }
    if out.is_empty() { return Err(anyhow!("tencent kline 返回空数据")); }
    Ok(out)
}
pub fn sina_kline_primary(symbol: &str, datalen: u32) -> Result<Vec<IndexPoint>> {
    let url = kline_url(symbol, datalen);
    let text = http_text(&url, Some("https://finance.sina.com.cn/"), "sina", kline_dataset(symbol))?;
    let arr: Value = serde_json::from_str(text.trim())
        .with_context(|| format!("sina kline 解析失败: {}", text.chars().take(80).collect::<String>()))?;
    let mut out = Vec::new();
    for row in arr.as_array().ok_or_else(|| anyhow!("sina kline 非数组"))? {
        let day = row["day"].as_str().unwrap_or_default().to_string();
        let close = row["close"].as_str().unwrap_or("0").parse::<f64>().unwrap_or(0.0);
        let raw_volume = row["volume"].as_str().unwrap_or("0").parse::<f64>().unwrap_or(0.0);
        let volume = if raw_volume.is_finite() && raw_volume >= 0.0 { raw_volume } else { 0.0 };
        if !day.is_empty() && close.is_finite() && close > 0.0 {
            out.push(IndexPoint { date: day, close, volume, ..Default::default() });
        }
    }
    if out.is_empty() {
        return Err(anyhow!("sina kline 返回空数据"));
    }
    Ok(out)
}
pub fn quote_number(raw: &str) -> Option<f64> {
    raw.trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}
/// symbols 形如 s_sh000001（简称行情：名称,现价,涨跌,涨跌幅,成交量(手),成交额(万元)）
pub fn sina_quotes_uncached(symbols: &[&str]) -> Result<Vec<SinaQuote>> {
    let url = format!("https://hq.sinajs.cn/list={}", symbols.join(","));
    let text = http_text_gbk(
        &url,
        Some("https://finance.sina.com.cn/"),
        "sina",
        crate::core::source_registry::DatasetId::Quotes,
    )?;
    let out = parse_sina_quotes_text(&text);
    if out.is_empty() {
        return Err(anyhow!("sina quotes 返回空"));
    }
    Ok(out)
}
pub fn parse_sina_quotes_text(text: &str) -> Vec<SinaQuote> {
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
            price: quote_number(fields[1]).filter(|value| *value > 0.0),
            pct: quote_number(fields[3]),
            amount_wan: quote_number(fields[5]).filter(|value| *value >= 0.0),
        });
    }
    out
}
#[allow(dead_code)]
pub fn sina_quotes(symbols: &[&str]) -> Result<Cached<Vec<SinaQuote>>> {
    sina_quotes_with(symbols, false)
}
pub fn sina_quotes_with(symbols: &[&str], force: bool) -> Result<Cached<Vec<SinaQuote>>> {
    let key = format!("quotes_{}", symbols.join("_"));
    cached_json_with(&key, force, || sina_quotes_uncached(symbols))
}
/// 中证指数日线解析（生产入口与 fixture 共用）。
/// tradeDate 规范化 YYYY-MM-DD；close 必填且 >0；tradingVol 必填（股，与新浪 volume 同口径）；
/// OHLC/changePct/tradingValue 可缺失；tradingValue 原单位亿元。
/// 重复日期以后出现的行覆盖先前行；输出升序并只保留最近 datalen 条。
pub fn parse_csindex_kline_payload(
    text: &str,
    datalen: u32,
) -> Result<Vec<IndexPoint>> {
    let v: Value = serde_json::from_str(text)?;
    let rows = v["data"]
        .as_array()
        .ok_or_else(|| anyhow!("csindex index-perf 无 data 数组"))?;
    let number = |row: &Value, key: &str| -> Option<f64> {
        row.get(key).and_then(|v| {
            v.as_f64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        })
    };
    let mut by_date: BTreeMap<String, IndexPoint> = BTreeMap::new();
    for row in rows {
        let Some(date) = row["tradeDate"]
            .as_str()
            .map(normalize_date)
            .filter(|d| !d.is_empty())
        else {
            continue;
        };
        let Some(close) = number(row, "close").filter(|v| v.is_finite() && *v > 0.0) else {
            continue;
        };
        let Some(volume) = number(row, "tradingVol").filter(|v| v.is_finite() && *v >= 0.0) else {
            continue;
        };
        let positive = |key: &str| number(row, key).filter(|v| v.is_finite() && *v > 0.0);
        let change_pct = number(row, "changePct").filter(|v| v.is_finite());
        let amount_yi = number(row, "tradingValue").filter(|v| v.is_finite());
        let point = IndexPoint {
            date: date.clone(),
            close,
            volume,
            open: positive("open"),
            high: positive("high"),
            low: positive("low"),
            change_pct,
            amount_yi,
            provider: None,
            fallback_reason: None,
        };
        // 确定契约：同一 tradeDate 后出现的行覆盖先前行。
        by_date.insert(date, point);
    }
    if by_date.is_empty() {
        return Err(anyhow!("csindex index-perf 返回空数据"));
    }
    let mut out: Vec<IndexPoint> = by_date.into_values().collect();
    if datalen > 0 && out.len() > datalen as usize {
        out = out.split_off(out.len() - datalen as usize);
    }
    Ok(out)
}
/// 将 CSIndex `index-perf` 中已解析的 PE 序列过滤为单日无冲突、在有效域 `(0, PE_MAX]` 内的 SQLite 行。
pub(crate) fn valid_pe_db_rows(
    pe_rows: &[(String, f64)],
) -> Vec<crate::core::db::IndexValuationPoint> {
    let mut by_date: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for (raw_d, pe) in pe_rows {
        let d = normalize_date(raw_d);
        if d.len() == 10 {
            by_date.entry(d).or_default().push(*pe);
        }
    }
    by_date
        .into_iter()
        .filter_map(|(d, vals)| {
            if vals.is_empty()
                || !vals
                    .iter()
                    .all(|v| v.is_finite() && *v > 0.0 && *v <= crate::core::valuation::PE_MAX)
            {
                return None;
            }
            if vals.iter().all(|v| (*v - vals[0]).abs() < 1e-9) {
                Some((d, Some(vals[0]), None, None))
            } else {
                None
            }
        })
        .collect()
}
/// 中证指数日线（index-perf）；归档 dataset=IndexDaily，provider=csindex。
/// 同一次响应已含完整 `peg`（PE）列，成功解析后顺带预热 SQLite `index_valuation`，
/// 避免紧随其后的 `index_pe_series_for` 重复拉取约 1.8MB 全量历史触发上游限流超时。
pub fn csindex_kline_uncached(code: &str, datalen: u32) -> Result<Vec<IndexPoint>> {
    let end = today_yyyymmdd();
    let url = format!(
        "https://www.csindex.com.cn/csindex-home/perf/index-perf?indexCode={code}&startDate=20050101&endDate={end}"
    );
    let text = http_text_with_timeout(
        &url,
        Some("https://www.csindex.com.cn/"),
        "csindex",
        crate::core::source_registry::DatasetId::IndexDaily,
        25,
    )?;
    let points = parse_csindex_kline_payload(&text, datalen)?;
    if let Ok(pe_rows) = parse_csindex_pe_payload(&text) {
        let db_rows = valid_pe_db_rows(&pe_rows);
        if !db_rows.is_empty() {
            if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
                let _ = db.upsert_index_valuation(code, &db_rows, "csindex");
                let _ = db.record_sync_success(
                    crate::core::source_registry::DatasetId::IndexPe.as_str(),
                    code,
                    db_rows.last().map(|r| r.0.as_str()),
                    "csindex",
                );
            }
        }
    }
    Ok(points)
}
/// 纯解析 Eastmoney push2his 日K最后一条有效 `(YYYY-MM-DD, close)`（HSAHP 等指数使用）。
#[cfg(test)]
pub fn parse_eastmoney_kline_close(body: &str) -> Option<(String, f64)> {
    let v: Value = serde_json::from_str(body).ok()?;
    let klines = v.pointer("/data/klines").and_then(|x| x.as_array())?;
    for row in klines.iter().rev() {
        let Some(line) = row.as_str() else { continue };
        let parts: Vec<&str> = line.split(',').collect();
        if parts.len() < 3 {
            continue;
        }
        let date = normalize_date(parts[0]);
        if date.len() != 10 {
            continue;
        }
        if let Ok(close) = parts[2].trim().parse::<f64>() {
            if close.is_finite() && close > 0.0 {
                return Some((date, close));
            }
        }
    }
    None
}
/// 纯解析 Eastmoney push2his 日 K 序列为升序 `(YYYY-MM-DD, close)`（HSAHP 5 年历史使用）。
pub fn parse_eastmoney_kline_series(body: &str) -> Result<Vec<(String, f64)>> {
    let v: Value = serde_json::from_str(body)?;
    let klines = v
        .pointer("/data/klines")
        .and_then(|x| x.as_array())
        .ok_or_else(|| anyhow!("EASTMONEY_KLINE_EMPTY"))?;
    let mut by_date: BTreeMap<String, f64> = BTreeMap::new();
    for row in klines {
        let Some(line) = row.as_str() else { continue };
        let parts: Vec<&str> = line.split(',').collect();
        if parts.len() < 3 {
            continue;
        }
        let date = normalize_date(parts[0]);
        if date.len() != 10 {
            continue;
        }
        if let Ok(close) = parts[2].trim().parse::<f64>() {
            if close.is_finite() && close > 0.0 {
                by_date.insert(date, close);
            }
        }
    }
    if by_date.is_empty() {
        return Err(anyhow!("AH_PREMIUM_PARSE_FAILED"));
    }
    Ok(by_date.into_iter().collect())
}
pub fn kline_provider_label(points: &[IndexPoint]) -> &'static str {
    match points.last().and_then(|p| p.provider.as_deref()) {
        Some("csindex") => "中证/CSIndex",
        Some("cnindex") => "国证指数",
        Some("eastmoney") => "东财K线",
        Some("sina") => "新浪K线",
        Some("tencent") => "腾讯K线",
        Some("incomplete") => "在线（当日未更新）",
        Some("sqlite_local") => "本地 SQLite（降级）",
        _ => "缓存（来源未记录）",
    }
}
/// K 线来源状态：来源标签来自数据点记录的真实 provider；
/// 回退原因写入 reason，stale 缓存仍标 CACHE_FALLBACK 并保留缓存日期。
pub fn kline_source_status(
    key: &str,
    label: &str,
    points: &[IndexPoint],
    cached: &Cached<Vec<IndexPoint>>,
) -> SourceStatus {
    let data_date = points
        .last()
        .map(|p| normalize_date(&p.date))
        .unwrap_or_default();
    let provider = points.last().and_then(|p| p.provider.as_deref());
    let fallback = points.last().and_then(|p| p.fallback_reason.clone());
    let incomplete = fallback
        .as_deref()
        .filter(|f| f.starts_with("KLINE_INCOMPLETE:"))
        .map(str::to_string);
    let no_date = data_date.is_empty();
    let is_pack = cached.origin == DataOrigin::Pack;
    let is_sqlite = cached.origin == DataOrigin::Sqlite;
    let source = if is_pack {
        "本地 Pack"
    } else {
        kline_provider_label(points)
    };
    let reason = if is_pack {
        "PACK_FALLBACK".to_string()
    } else if let Some(reason) = incomplete.clone() {
        reason
    } else if is_sqlite {
        "SQLITE_FALLBACK".to_string()
    } else if cached.stale {
        match &fallback {
            Some(f) => format!("CACHE_FALLBACK：{f}"),
            None => "CACHE_FALLBACK".to_string(),
        }
    } else if no_date {
        "NO_VALID_DATE".to_string()
    } else if provider.is_none() {
        "PROVIDER_UNKNOWN".to_string()
    } else if let Some(f) = fallback {
        f
    } else {
        "OK".to_string()
    };
    let incomplete_flag = incomplete.is_some();
    SourceStatus {
        key: key.to_string(),
        label: label.to_string(),
        data_date,
        cache_date: cached.cache_date.as_ref().map(|d| format_cache_date(d)),
        stale: cached.stale || is_pack || is_sqlite || incomplete_flag,
        source: source.to_string(),
        reason,
        status: if cached.stale || is_pack || is_sqlite || incomplete_flag {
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
// ---------- 带当日缓存的公开接口 ----------
/// 只提升 stale，不把已有的 SQLite 降级 stale 重置为 false；并把不完整原因挂到最后一条。
pub fn mark_kline_target_stale(
    cached: &mut Cached<Vec<IndexPoint>>,
    target: Option<chrono::NaiveDate>,
) {
    let Some(target) = target else { return };
    truncate_to_target(&mut cached.value, target);
    if let Some(reason) = kline_incomplete_reason(&cached.value, target) {
        cached.stale = true;
        if let Some(last) = cached.value.last_mut() {
            if last
                .fallback_reason
                .as_deref()
                .map(|f| !f.starts_with("KLINE_INCOMPLETE:"))
                .unwrap_or(true)
            {
                last.fallback_reason = Some(reason);
            }
        }
    }
}
pub fn sina_kline(symbol: &str, datalen: u32) -> Result<Cached<Vec<IndexPoint>>> {
    sina_kline_with(symbol, datalen, false)
}
pub fn sina_kline_with(
    symbol: &str,
    datalen: u32,
    force: bool,
) -> Result<Cached<Vec<IndexPoint>>> {
    sina_kline_with_cache_dir(&crate::core::data::cache_dir(), symbol, datalen, force)
}
/// 与 `sina_kline_with` 相同，但缓存目录显式传入（离线夹具回放不触碰真实 APPDATA）。
pub fn sina_kline_with_cache_dir(
    cache_dir: &std::path::Path,
    symbol: &str,
    datalen: u32,
    force: bool,
) -> Result<Cached<Vec<IndexPoint>>> {
    // 历史序列（指数与 ETF）都套目标日；1 根日线的报价快照保留最新价。
    let target = kline_target_for(datalen);
    let mut cached = cached_json_route_with_validated_in_dir(
        cache_dir,
        &format!("kline_{symbol}_{datalen}"),
        force,
        &|points: &Vec<IndexPoint>| match target {
            Some(target) => kline_incomplete_reason(points, target).is_none(),
            None => true,
        },
        Some(KLINE_REFETCH_TTL),
        || routed_kline_uncached(symbol, datalen, target),
    )?;
    mark_kline_target_stale(&mut cached, target);
    Ok(cached)
}
/// CSIndex 日线（直接代码；支持 H30269 等字母数字代码）。
/// H30269 不能套 `sina_symbol` 的 6 位数字规则；这里用独立缓存键与直连路径。
pub fn csindex_kline(code: &str, datalen: u32) -> Result<Cached<Vec<IndexPoint>>> {
    csindex_kline_with(code, datalen, false)
}
pub fn csindex_kline_with(
    code: &str,
    datalen: u32,
    force: bool,
) -> Result<Cached<Vec<IndexPoint>>> {
    if !valid_csindex_code(code) {
        return Err(anyhow!("CSIndex 代码不合法：{code}"));
    }
    let target = kline_target_for(datalen);
    let fetch_len = if target.is_some() && datalen > 0 {
        datalen.saturating_add(5)
    } else {
        datalen
    };
    let mut cached = cached_json_with_validated(
        &format!("kline_csindex_{code}_{datalen}"),
        force,
        &|points: &Vec<IndexPoint>| match target {
            Some(target) => kline_incomplete_reason(points, target).is_none(),
            None => true,
        },
        Some(KLINE_REFETCH_TTL),
        || csindex_kline_uncached(code, fetch_len),
    )?;
    mark_kline_target_stale(&mut cached, target);
    Ok(cached)
}

#[cfg(test)]
mod intraday_headroom_tests {
    use super::*;

    #[test]
    fn truncate_to_target_with_headroom_preserves_full_60_bar_window() {
        let target = chrono::NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        let mut pts = Vec::new();
        let mut d = target - chrono::Duration::days(100);
        while d <= target + chrono::Duration::days(1) {
            pts.push(IndexPoint {
                date: d.format("%Y-%m-%d").to_string(),
                open: Some(4.0),
                high: Some(4.1),
                low: Some(3.9),
                close: 4.0,
                volume: 1000.0,
                amount_yi: Some(1.0),
                change_pct: None,
                provider: Some("sina".to_string()),
                fallback_reason: None,
            });
            d += chrono::Duration::days(1);
        }
        // 取末尾 65 根（模拟 datalen=60 + headroom=5，含 1 根盘中未来日）
        let mut fetched = pts.split_off(pts.len() - 65);
        assert_eq!(fetched.len(), 65);
        truncate_to_target(&mut fetched, target);
        assert!(fetched.len() >= 60, "截断当日行后仍应保留 >= 60 根完整 bar，实际 {}", fetched.len());
        assert_eq!(fetched.last().unwrap().date, "2026-12-16");
    }

    #[test]
    fn valid_pe_db_rows_keeps_clean_days_and_rejects_conflicts_or_sentinels() {
        let rows = vec![
            ("20261215".to_string(), 11.5),
            ("20261215".to_string(), 11.5),
            ("20261216".to_string(), 11.8),
            ("20261216".to_string(), -1.0),
            ("20261217".to_string(), 12.0),
            ("20261217".to_string(), 12.5),
            ("20261218".to_string(), -1.0),
            ("20261219".to_string(), 11.85),
        ];
        let clean = valid_pe_db_rows(&rows);
        assert_eq!(clean.len(), 2);
        assert_eq!(clean[0].0, "2026-12-15");
        assert_eq!(clean[0].1, Some(11.5));
        assert_eq!(clean[1].0, "2026-12-19");
        assert_eq!(clean[1].1, Some(11.85));
    }
}
