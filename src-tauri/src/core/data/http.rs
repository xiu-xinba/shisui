//! HTTP/时间/状态辅助（T5 纯移动自 core/data.rs；外部路径由 core::data 重导出保持兼容）。
#![allow(unused_imports)]
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Read;
use std::time::Duration;
use super::valuation;
use super::*;

/// 受限读取并转 UTF-8 字符串（基金档案 JS 接口用）。
pub fn read_body_limited_str<R: Read>(reader: R, limit: u64) -> Result<String> {
    let raw = read_body_limited(reader, limit)?;
    Ok(String::from_utf8_lossy(&raw).into_owned())
}
/// 限制响应体大小：超限返回明确错误，不得静默截断。
pub fn read_body_limited<R: Read>(reader: R, limit: u64) -> Result<Vec<u8>> {
    let mut raw = Vec::new();
    reader
        .take(limit + 1)
        .read_to_end(&mut raw)
        .map_err(|e| anyhow!("读取响应失败：{e}"))?;
    if raw.len() as u64 > limit {
        return Err(anyhow!("响应过大，已中止"));
    }
    Ok(raw)
}
// ---------- HTTP ----------
pub fn archive_http(source: &str, dataset: crate::core::source_registry::DatasetId, url: &str, content_type: &str, raw: &[u8]) {
    crate::core::raw_archive::archive_bytes_best_effort(source, dataset.as_str(), url, content_type, raw);
}
/// 在线源全失败、回退 SQLite 时持久化失败水位（连续失败计数 + last_error），
/// 供数据健康面板在熔断尚未触发时也能展示"已降级"。
pub fn record_stale_route<T>(
    dataset: &str,
    symbol: &str,
    outcome: &crate::core::source_registry::RouteOutcome<T>,
) {
    if let Ok(mut db) = crate::core::db::ShisuiDb::open() {
        let err = outcome
            .degraded_note
            .as_deref()
            .or(outcome.fallback_reason.as_deref())
            .unwrap_or("ALL_ONLINE_SOURCES_FAILED");
        let _ = db.record_sync_failure(dataset, symbol, &outcome.active_source, err);
    }
}
/// 数据抓取出站请求统一走 DataResolver：连接层拒绝本机/环回/私有/保留地址（SSRF 防护），
/// 放行代理 fake-ip 段；全进程复用同一个 Agent 以保留连接池。
pub fn guarded_agent() -> ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT
        .get_or_init(|| {
            ureq::AgentBuilder::new()
                .resolver(crate::core::ai_endpoint::DataResolver)
                .redirects(0)
                .build()
        })
        .clone()
}
/// `guarded_agent()` 关闭了自动重定向（`.redirects(0)`），ureq 会将 3xx 当成 `Ok(resp)` 返回；
/// 这里显式拒绝非 2xx（包括 3xx 重定向页 HTML），避免把跳转页当作正常数据源正文归档或解析。
fn ensure_ok_status(url: &str, status: u16) -> Result<()> {
    if !(200..300).contains(&status) {
        return Err(anyhow!("{url}: HTTP 状态异常 ({status})"));
    }
    Ok(())
}

pub fn http_text_with_timeout(
    url: &str,
    referer: Option<&str>,
    source: &str,
    dataset: crate::core::source_registry::DatasetId,
    timeout_secs: u64,
) -> Result<String> {
    crate::core::ai_endpoint::validate_outbound_url(url).map_err(|e| anyhow!("{e}"))?;
    let mut req = guarded_agent()
        .get(url)
        .set("User-Agent", UA)
        .timeout(Duration::from_secs(timeout_secs));
    if let Some(r) = referer {
        req = req.set("Referer", r);
    }
    let resp = req.call().map_err(|e| anyhow!("{url}: {e}"))?;
    ensure_ok_status(url, resp.status())?;
    let content_type = resp.header("content-type").unwrap_or("").to_string();
    let raw = read_body_limited(resp.into_reader(), MAX_TEXT_RESPONSE_BYTES)
        .map_err(|e| anyhow!("{url}: {e}"))?;
    archive_http(source, dataset, url, &content_type, &raw);
    Ok(String::from_utf8_lossy(&raw).into_owned())
}
pub fn http_text(
    url: &str,
    referer: Option<&str>,
    source: &str,
    dataset: crate::core::source_registry::DatasetId,
) -> Result<String> {
    http_text_with_timeout(url, referer, source, dataset, 15)
}
pub fn http_text_gbk(
    url: &str,
    referer: Option<&str>,
    source: &str,
    dataset: crate::core::source_registry::DatasetId,
) -> Result<String> {
    crate::core::ai_endpoint::validate_outbound_url(url).map_err(|e| anyhow!("{e}"))?;
    let mut req = guarded_agent()
        .get(url)
        .set("User-Agent", UA)
        .timeout(Duration::from_secs(15));
    if let Some(r) = referer {
        req = req.set("Referer", r);
    }
    let resp = req.call().map_err(|e| anyhow!("{url}: {e}"))?;
    ensure_ok_status(url, resp.status())?;
    let content_type = resp.header("content-type").unwrap_or("").to_string();
    let raw = read_body_limited(resp.into_reader(), MAX_TEXT_RESPONSE_BYTES)
        .map_err(|e| anyhow!("{url}: {e}"))?;
    archive_http(source, dataset, url, &content_type, &raw);
    let (text, _, _) = encoding_rs::GBK.decode(&raw);
    Ok(text.into_owned())
}
/// 二进制响应（如 CSIndex .xls）：同样走出站 SSRF 守卫/体积上限/原始归档；不转文本。
pub fn http_bytes(
    url: &str,
    referer: Option<&str>,
    source: &str,
    dataset: crate::core::source_registry::DatasetId,
) -> Result<Vec<u8>> {
    crate::core::ai_endpoint::validate_outbound_url(url).map_err(|e| anyhow!("{e}"))?;
    let mut req = guarded_agent()
        .get(url)
        .set("User-Agent", UA)
        .timeout(Duration::from_secs(20));
    if let Some(r) = referer {
        req = req.set("Referer", r);
    }
    let resp = req.call().map_err(|e| anyhow!("{url}: {e}"))?;
    ensure_ok_status(url, resp.status())?;
    let content_type = resp.header("content-type").unwrap_or("").to_string();
    let raw = read_body_limited(resp.into_reader(), MAX_TEXT_RESPONSE_BYTES)
        .map_err(|e| anyhow!("{url}: {e}"))?;
    archive_http(source, dataset, url, &content_type, &raw);
    Ok(raw)
}

fn form_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(*b, b'-' | b'_' | b'.' | b'~') {
            out.push(*b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

/// 定向 POST 表单（CNINFO 公告查询 opt-in）：只允许显式 URL + 调用方传入字段，不跟随重定向到内网。
pub fn http_post_form(
    url: &str,
    referer: Option<&str>,
    form: &[(&str, &str)],
    source: &str,
    dataset: crate::core::source_registry::DatasetId,
) -> Result<String> {
    crate::core::ai_endpoint::validate_outbound_url(url).map_err(|e| anyhow!("{e}"))?;
    let body = form
        .iter()
        .map(|(k, v)| format!("{}={}", form_encode(k), form_encode(v)))
        .collect::<Vec<_>>()
        .join("&");
    let mut req = guarded_agent()
        .post(url)
        .set("User-Agent", UA)
        .set("Content-Type", "application/x-www-form-urlencoded; charset=UTF-8")
        .set("X-Requested-With", "XMLHttpRequest")
        .timeout(Duration::from_secs(20));
    if let Some(r) = referer {
        req = req.set("Referer", r);
    }
    let resp = req.send_string(&body).map_err(|e| anyhow!("{url}: {e}"))?;
    ensure_ok_status(url, resp.status())?;
    let content_type = resp.header("content-type").unwrap_or("").to_string();
    let raw = read_body_limited(resp.into_reader(), MAX_TEXT_RESPONSE_BYTES)
        .map_err(|e| anyhow!("{url}: {e}"))?;
    archive_http(source, dataset, url, &content_type, &raw);
    Ok(String::from_utf8_lossy(&raw).into_owned())
}

/// ETF 与指数共用 K 线通道：按代码前缀判断归档数据集（只影响 raw 标签）。
pub fn kline_dataset(symbol: &str) -> crate::core::source_registry::DatasetId {
    use crate::core::source_registry::DatasetId;
    let code = symbol.trim_start_matches(|c: char| !c.is_ascii_digit());
    if code.starts_with("51") || code.starts_with("15") || code.starts_with("56") || code.starts_with("58") {
        DatasetId::EtfDaily
    } else {
        DatasetId::IndexDaily
    }
}
/// CSIndex 代码白名单：只允许字母数字，挡住路径/查询注入；H30269 合法。
pub fn valid_csindex_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 16
        && code.chars().all(|c| c.is_ascii_alphanumeric())
}
/// CSIndex index-perf 覆盖的指数；399673/399006 与 ETF 明确不在覆盖内。
pub fn csindex_index_code(symbol: &str) -> Option<&'static str> {
    match symbol.trim() {
        "sh000001" => Some("000001"),
        "sh000016" => Some("000016"),
        "sh000300" => Some("000300"),
        "sh000905" => Some("000905"),
        _ => None,
    }
}
/// 目标交易日：交易日历已收盘的最近交易日；日历未知时回退请求日。
pub fn target_trading_day(
    calendar: &crate::core::trading_calendar::TradingCalendar,
    as_of: chrono::NaiveDate,
    after_close: bool,
) -> chrono::NaiveDate {
    use crate::core::trading_calendar::DayStatus;
    match calendar.is_trading_day(as_of) {
        DayStatus::Trading if after_close => as_of,
        DayStatus::Trading | DayStatus::Closed => {
            calendar.previous_trading_day(as_of).unwrap_or_else(|| {
                let mut day = as_of.pred_opt().unwrap_or(as_of);
                while crate::core::trading_calendar::is_weekend(day)
                    || matches!(calendar.is_trading_day(day), DayStatus::Closed)
                {
                    match day.pred_opt() {
                        Some(prev) => day = prev,
                        None => break,
                    }
                }
                day
            })
        }
        DayStatus::Unknown => {
            // 日历未覆盖该年份（如 2027+）：排除周末；盘前还需回退到上一工作日。
            let mut day = if after_close {
                as_of
            } else {
                as_of.pred_opt().unwrap_or(as_of)
            };
            while crate::core::trading_calendar::is_weekend(day) {
                match day.pred_opt() {
                    Some(prev) => day = prev,
                    None => break,
                }
            }
            day
        }
    }
}
/// A 股交易日语义统一按北京时间（UTC+8），与本机时区无关。
/// 非 UTC+8 机器上，本机日期会让当日缓存键、收盘切分与评估日整体错位。
pub fn cst_offset() -> chrono::FixedOffset {
    chrono::FixedOffset::east_opt(8 * 3600).expect("UTC+8 固定偏移")
}
/// 北京时间当前时刻。
pub fn now_cst() -> chrono::DateTime<chrono::FixedOffset> {
    chrono::Utc::now().with_timezone(&cst_offset())
}
/// 指定日历目录与时刻的“最新完整交易日”目标日（合并上年与当年日历，正确处理跨年）。
pub(crate) fn kline_target_in(
    cal_dir: &std::path::Path,
    now: chrono::DateTime<chrono::FixedOffset>,
) -> chrono::NaiveDate {
    use chrono::Timelike;
    let year = chrono::Datelike::year(&now);
    let calendar = crate::core::trading_calendar::TradingCalendar::load_years(cal_dir, [year - 1, year]);
    let as_of = now.date_naive();
    let after_close = now.hour() >= 15;
    target_trading_day(&calendar, as_of, after_close)
}
/// 当前应作为“最新完整交易日”的目标日（收盘前为上一交易日；跨年初同时合并上年日历）。
pub fn current_kline_target() -> chrono::NaiveDate {
    let now = now_cst();
    let cal_dir = crate::core::trading_calendar::calendar_dir();
    kline_target_in(&cal_dir, now)
}

#[cfg(test)]
mod kline_target_tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn kline_target_handles_cross_year_without_returning_closed_holiday() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-tmp")
            .join(format!("http-cal-cross-year-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cal_2025 = r#"{"year":2025,"market":"cn","source":"exchange_notice","source_urls":["https://www.sse.com.cn/"],"published_at":"2024-12-20","generated_at":"2024-12-20T00:00:00Z","inferred":false,"open_days":["2025-12-31"]}"#;
        let cal_2026 = r#"{"year":2026,"market":"cn","source":"exchange_notice","source_urls":["https://www.sse.com.cn/"],"published_at":"2025-12-20","generated_at":"2025-12-20T00:00:00Z","inferred":false,"open_days":["2026-01-05"]}"#;
        std::fs::write(dir.join("2025.json"), cal_2025).unwrap();
        std::fs::write(dir.join("2026.json"), cal_2026).unwrap();

        let jan5_preclose = cst_offset().with_ymd_and_hms(2026, 1, 5, 10, 0, 0).unwrap();
        let jan2_holiday = cst_offset().with_ymd_and_hms(2026, 1, 2, 10, 0, 0).unwrap();
        let expected = chrono::NaiveDate::from_ymd_opt(2025, 12, 31).unwrap();
        assert_eq!(kline_target_in(&dir, jan5_preclose), expected);
        assert_eq!(kline_target_in(&dir, jan2_holiday), expected);

        // 即使缺少 2025.json，也不得把 2026-01-02（已知休市日）当作目标日。
        std::fs::remove_file(dir.join("2025.json")).unwrap();
        let no_prev = kline_target_in(&dir, jan5_preclose);
        assert_ne!(no_prev, chrono::NaiveDate::from_ymd_opt(2026, 1, 2).unwrap());
        assert_eq!(no_prev, expected);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ensure_ok_status_rejects_redirects_and_errors() {
        assert!(ensure_ok_status("https://example.com", 200).is_ok());
        assert!(ensure_ok_status("https://example.com", 206).is_ok());
        assert!(ensure_ok_status("https://example.com", 301).is_err());
        assert!(ensure_ok_status("https://example.com", 302).is_err());
        assert!(ensure_ok_status("https://example.com", 404).is_err());
    }
}
