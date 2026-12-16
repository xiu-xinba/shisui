//! JSON 文件缓存/清理/回退（T5 纯移动自 core/data.rs；外部路径由 core::data 重导出保持兼容）。
#![allow(unused_imports)]
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Read;
use std::time::Duration;
use super::valuation;
use super::*;

// ---------- 指标计算 ----------
pub fn today_yyyymmdd() -> String {
    // 北京时间日期：当日缓存按北京时间零点翻新，与本机时区无关。
    now_cst().format("%Y%m%d").to_string()
}
/// 删除超过保留期的当日缓存文件；不匹配 `key_YYYYMMDD.json` 的文件一律不动。
pub fn prune_cache_in(dir: &std::path::Path, today: chrono::NaiveDate, keep_days: i64) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let cutoff = today - chrono::Duration::days(keep_days);
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(stem) = name.strip_suffix(".json") else {
            continue;
        };
        let Some(date_text) = stem.rsplit('_').next() else {
            continue;
        };
        if date_text.len() != 8 || !date_text.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(date) = chrono::NaiveDate::parse_from_str(date_text, "%Y%m%d") else {
            continue;
        };
        if date < cutoff && std::fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}
/// 每个进程每天只清一次，避免每次缓存读写都遍历目录。
pub fn maybe_prune_cache(dir: &std::path::Path) {
    static PRUNED_FOR: std::sync::OnceLock<std::sync::Mutex<String>> =
        std::sync::OnceLock::new();
    let today = now_cst().date_naive();
    let today_text = today.format("%Y%m%d").to_string();
    let state = PRUNED_FOR.get_or_init(|| std::sync::Mutex::new(String::new()));
    let mut last = state.lock().unwrap_or_else(|e| e.into_inner());
    if *last == today_text {
        return;
    }
    *last = today_text;
    drop(last);
    let _ = prune_cache_in(dir, today, CACHE_KEEP_DAYS);
}
pub fn cache_dir() -> std::path::PathBuf {
    let dir = cache_dir_from(&crate::core::store::data_dir());
    maybe_prune_cache(&dir);
    dir
}
/// P0.1：缓存根统一跟随 store 数据目录（含 --serve --data-dir 覆盖）。
pub fn cache_dir_from(data_dir: &std::path::Path) -> std::path::PathBuf {
    let dir = data_dir.join("cache");
    let _ = std::fs::create_dir_all(&dir);
    dir
}
pub fn sanitize_key(key: &str) -> String {
    key.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}
/// 原子写入缓存：写同目录临时文件后 rename；失败时清理临时文件，
/// 已有缓存文件保持原样，不会被半截数据破坏。
pub fn write_cache_atomic(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let dir = path.parent().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "缓存路径无效")
    })?;
    let pid = std::process::id();
    for attempt in 0..8u32 {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = dir.join(format!(
            ".cache.tmp.{}.{}.{}",
            pid, nanos, attempt
        ));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(mut file) => {
                let written = file.write_all(text.as_bytes()).and_then(|_| file.sync_all());
                drop(file);
                if let Err(e) = written {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
                if let Err(e) = std::fs::rename(&tmp, path) {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
                return Ok(());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "无法创建唯一缓存临时文件",
    ))
}

// B2：强刷策略随请求传递（`cached_json_with` 的 `bypass_today` 参数），
// 不再使用进程级全局开关——强刷 A 与普通请求重叠时，普通请求仍按正常
// 当日缓存策略读取；B 先结束也不会改变 A 的策略。
/// 当日 JSON 缓存核心逻辑（目录可注入，便于测试）：
/// 命中当日缓存直接返回；抓取失败时按日期从新到旧逐个尝试旧缓存，
/// 最新缓存损坏也能继续找更早的有效候选；全部失败才返回原始错误。
/// `bypass_today=true` 供强刷使用：跳过当日缓存的读取（不删文件），
/// 直接抓取新内容，成功后原子覆盖当日文件。
pub fn cached_json_in<T: Serialize + serde::de::DeserializeOwned>(
    dir: &std::path::Path,
    key: &str,
    fetch: impl FnOnce() -> Result<T>,
    bypass_today: bool,
) -> Result<Cached<T>> {
    cached_json_in_validated(dir, key, fetch, bypass_today, &|_| true, None)
}
/// P1-05：当日缓存命中还要通过 `accept`；不通过就重新抓取。
/// 盘前/盘中写下的不完整序列不能靠自然日缓存整天有效。
///
/// `retry_after` 限制重抓频率：缓存文件在窗口内刚抓过仍然不完整时，
/// 直接返回它并标 stale，避免长期不完整的标的在每次读取时都打一次网络。
pub fn cached_json_in_validated<T: Serialize + serde::de::DeserializeOwned>(
    dir: &std::path::Path,
    key: &str,
    fetch: impl FnOnce() -> Result<T>,
    bypass_today: bool,
    accept: &dyn Fn(&T) -> bool,
    retry_after: Option<std::time::Duration>,
) -> Result<Cached<T>> {
    cached_json_in_route_validated(
        dir,
        key,
        || fetch().map(Cached::plain_online),
        bypass_today,
        accept,
        retry_after,
    )
}
pub fn cached_json_in_route<T: Serialize + serde::de::DeserializeOwned>(
    dir: &std::path::Path,
    key: &str,
    fetch: impl FnOnce() -> Result<Cached<T>>,
    bypass_today: bool,
) -> Result<Cached<T>> {
    cached_json_in_route_validated(dir, key, fetch, bypass_today, &|_| true, None)
}
/// 与 cached_json_in_validated 相同，但 fetch 返回带来源元数据的 Cached：
/// 仅 Online 且非 stale 的结果写入当日缓存；SQLite 降级不落当日缓存，避免下一次命中时丢失 stale。
pub fn cached_json_in_route_validated<T: Serialize + serde::de::DeserializeOwned>(
    dir: &std::path::Path,
    key: &str,
    fetch: impl FnOnce() -> Result<Cached<T>>,
    bypass_today: bool,
    accept: &dyn Fn(&T) -> bool,
    retry_after: Option<std::time::Duration>,
) -> Result<Cached<T>> {
    let today = today_yyyymmdd();
    let file = dir.join(format!("{}_{}.json", sanitize_key(key), today));
    if !bypass_today {
        if let Ok(text) = std::fs::read_to_string(&file) {
            if let Ok(v) = serde_json::from_str::<T>(&text) {
                if accept(&v) {
                    return Ok(Cached::cache_hit(v, false, None));
                }
                if let Some(window) = retry_after {
                    let fresh = std::fs::metadata(&file)
                        .and_then(|meta| meta.modified())
                        .ok()
                        .and_then(|modified| modified.elapsed().ok())
                        .is_some_and(|age| age < window);
                    if fresh {
                        return Ok(Cached::cache_hit(v, true, Some(today)));
                    }
                }
            }
        }
    }
    // 当日缓存缺失/损坏/未通过校验（或强刷绕过）：重新抓取。写入失败不影响本次返回值，
    // 旧文件原样保留。
    let fetched = fetch()?;
    if fetched.origin == DataOrigin::Online && !fetched.stale {
        if let Ok(text) = serde_json::to_string(&fetched.value) {
            let _ = write_cache_atomic(&file, &text);
        }
    }
    Ok(fetched)
}
/// 抓取失败后的回退：同 key 的旧日期缓存，从新到旧逐个尝试解析。
/// 不会破坏任何已有文件；一个都不可用时返回原始抓取错误。
pub fn fallback_cache_in<T: serde::de::DeserializeOwned>(
    dir: &std::path::Path,
    key: &str,
    original: anyhow::Error,
) -> Result<Cached<T>> {
    let prefix = format!("{}_", sanitize_key(key));
    let mut candidates: Vec<(String, std::path::PathBuf)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if name.starts_with(&prefix) && name.ends_with(".json") {
                let stem = name.trim_end_matches(".json").to_string();
                let date = stem.rsplit('_').next().unwrap_or_default().to_string();
                if !date.is_empty() && date.chars().all(|c| c.is_ascii_digit()) {
                    candidates.push((date, ent.path()));
                }
            }
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    for (date, path) in candidates {
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(v) = serde_json::from_str::<T>(&text) {
                return Ok(Cached::cache_hit(v, true, Some(date)));
            }
        }
    }
    Err(original)
}
/// 当日 JSON 缓存：命中直接返回；抓取失败回退到最近一次有效旧缓存。
/// 普通请求（`cached_json`）始终按当日缓存策略；强刷通过 `cached_json_with`
/// 显式传入 `bypass_today=true`，策略只作用于本次调用及其嵌套抓取。
#[allow(dead_code)]
pub fn cached_json<T: Serialize + serde::de::DeserializeOwned>(
    key: &str,
    fetch: impl FnOnce() -> Result<T>,
) -> Result<Cached<T>> {
    cached_json_with(key, false, fetch)
}
/// B2：请求级缓存策略。`bypass_today=true` 只绕过当日缓存读取，不删除文件；
/// 新内容成功后原子覆盖，失败时当日/更旧的好缓存仍可回退。
pub fn cached_json_with<T: Serialize + serde::de::DeserializeOwned>(
    key: &str,
    bypass_today: bool,
    fetch: impl FnOnce() -> Result<T>,
) -> Result<Cached<T>> {
    let dir = cache_dir();
    match cached_json_in(&dir, key, fetch, bypass_today) {
        Ok(v) => Ok(v),
        Err(e) => fallback_cache_in(&dir, key, e),
    }
}
/// P1-05：当日缓存命中必须通过 `accept`，否则重新抓取；抓取失败仍按日期回退旧缓存。
pub fn cached_json_with_validated<T: Serialize + serde::de::DeserializeOwned>(
    key: &str,
    bypass_today: bool,
    accept: &dyn Fn(&T) -> bool,
    retry_after: Option<std::time::Duration>,
    fetch: impl FnOnce() -> Result<T>,
) -> Result<Cached<T>> {
    let dir = cache_dir();
    match cached_json_in_validated(&dir, key, fetch, bypass_today, accept, retry_after) {
        Ok(v) => Ok(v),
        Err(e) => fallback_cache_in(&dir, key, e),
    }
}
/// SourceRouter 路径的缓存入口：闭包返回带 stale/active_source/origin 的 Cached。
pub fn cached_json_route_with<T: Serialize + serde::de::DeserializeOwned>(
    key: &str,
    bypass_today: bool,
    fetch: impl FnOnce() -> Result<Cached<T>>,
) -> Result<Cached<T>> {
    let dir = cache_dir();
    match cached_json_in_route(&dir, key, fetch, bypass_today) {
        Ok(v) => Ok(v),
        Err(e) => fallback_cache_in(&dir, key, e),
    }
}
/// 带内容校验的 SourceRouter 路径入口（K 线使用）；缓存目录显式传入（离线回放/夹具测试不碰全局 APPDATA）。
pub fn cached_json_route_with_validated_in_dir<T: Serialize + serde::de::DeserializeOwned>(
    dir: &std::path::Path,
    key: &str,
    bypass_today: bool,
    accept: &dyn Fn(&T) -> bool,
    retry_after: Option<std::time::Duration>,
    fetch: impl FnOnce() -> Result<Cached<T>>,
) -> Result<Cached<T>> {
    match cached_json_in_route_validated(dir, key, fetch, bypass_today, accept, retry_after) {
        Ok(v) => Ok(v),
        Err(e) => fallback_cache_in(dir, key, e),
    }
}
/// 带内容校验的当日 JSON 缓存（B3）：缓存命中与新鲜抓取都必须通过 validate；
/// 校验失败的新内容不会写入缓存（HTTP 200 错误正文不能覆盖好缓存），
/// 随后按日期回退到最近一份通过校验的旧缓存。
pub fn cached_json_checked_in<T, V>(
    dir: &std::path::Path,
    key: &str,
    bypass_today: bool,
    validate: &V,
    fetch: impl FnOnce() -> Result<T>,
) -> Result<Cached<T>>
where
    T: Serialize + serde::de::DeserializeOwned,
    V: Fn(&T) -> Result<()>,
{
    let today = today_yyyymmdd();
    let file = dir.join(format!("{}_{}.json", sanitize_key(key), today));
    if !bypass_today {
        if let Ok(text) = std::fs::read_to_string(&file) {
            if let Ok(v) = serde_json::from_str::<T>(&text) {
                if validate(&v).is_ok() {
                    return Ok(Cached::cache_hit(v, false, None));
                }
            }
        }
    }
    let value = fetch()?;
    validate(&value)?;
    if let Ok(text) = serde_json::to_string(&value) {
        let _ = write_cache_atomic(&file, &text);
    }
    Ok(Cached::plain_online(value))
}
pub fn fallback_cache_checked_in<T, V>(
    dir: &std::path::Path,
    key: &str,
    original: anyhow::Error,
    validate: &V,
) -> Result<Cached<T>>
where
    T: serde::de::DeserializeOwned,
    V: Fn(&T) -> Result<()>,
{
    let prefix = format!("{}_", sanitize_key(key));
    let mut candidates: Vec<(String, std::path::PathBuf)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if name.starts_with(&prefix) && name.ends_with(".json") {
                let stem = name.trim_end_matches(".json").to_string();
                let date = stem.rsplit('_').next().unwrap_or_default().to_string();
                if !date.is_empty() && date.chars().all(|c| c.is_ascii_digit()) {
                    candidates.push((date, ent.path()));
                }
            }
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    for (date, path) in candidates {
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(v) = serde_json::from_str::<T>(&text) {
                if validate(&v).is_ok() {
                    return Ok(Cached::cache_hit(v, true, Some(date)));
                }
            }
        }
    }
    Err(original)
}
/// 带校验的缓存入口：命中/抓取/回退都校验，坏内容不得进入缓存或冒充好数据。
pub fn cached_json_checked<T, V>(
    key: &str,
    validate: V,
    fetch: impl FnOnce() -> Result<T>,
) -> Result<Cached<T>>
where
    T: Serialize + serde::de::DeserializeOwned,
    V: Fn(&T) -> Result<()>,
{
    let dir = cache_dir();
    match cached_json_checked_in(&dir, key, false, &validate, fetch) {
        Ok(v) => Ok(v),
        Err(e) => fallback_cache_checked_in(&dir, key, e, &validate),
    }
}
/// 清空全部行情缓存（设置页「清空行情缓存」显式操作；确认文案需说明含历史缓存）。
/// B2：这是唯一删除缓存文件的入口——强刷不再预删当日缓存。
pub fn clear_cache() {
    let dir = cache_dir();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for ent in rd.flatten() {
            if ent.path().extension().map(|e| e == "json").unwrap_or(false) {
                let _ = std::fs::remove_file(ent.path());
            }
        }
    }
}
