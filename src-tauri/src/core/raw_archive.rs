//! P1.2 原始响应归档（Bronze）：旁路保存市场数据原始 bytes 与 meta。
//!
//! 路径：`<data_dir>/raw/<source>/<dataset>/<YYYY-MM-DD>/<sha256>.bin`
//! 同目录写 `<sha256>.meta.json`（只含来源/URL/类型/时间/大小/哈希）。
//! 只归档市场数据；不保存任何请求头、Authorization、Cookie、API Key 或 AI prompt。
//! 归档失败只忽略，不影响抓取与解析。

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::{DateTime, NaiveDate, TimeZone};
use sha2::{Digest, Sha256};

pub const KEEP_DAYS: i64 = 30;
pub const MAX_BYTES: u64 = 200 * 1024 * 1024;

#[derive(serde::Serialize, serde::Deserialize)]
struct ArchiveMeta {
    source: String,
    dataset: String,
    url: String,
    content_type: String,
    fetched_at: String,
    bytes: u64,
    sha256: String,
}

pub fn raw_root() -> PathBuf {
    crate::core::store::data_dir().join("raw")
}

fn safe_seg(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "unknown".to_string()
    } else {
        cleaned
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// 同目录唯一临时文件名；进程号 + 原子序号 + 纳秒时间避免并发冲突。
fn temp_path_for(final_path: &Path) -> PathBuf {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let name = final_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "raw".to_string());
    final_path.with_file_name(format!(
        ".{name}.{}.{seq}.{nanos}.tmp",
        std::process::id()
    ))
}

/// 写入临时文件并 sync；成功返回临时路径，失败自行清理。
fn write_temp(final_path: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    let tmp = temp_path_for(final_path);
    let result = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    match result {
        Ok(()) => Ok(tmp),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(format!("写 raw 临时文件失败：{e}"))
        }
    }
}

/// bin 与 meta 都先落到唯一临时文件，再依次 rename；任一失败都不留半套。
fn write_pair_atomic(
    bin: &Path,
    meta: &Path,
    bin_bytes: &[u8],
    meta_bytes: &[u8],
    sha: &str,
    len: u64,
) -> Result<(), String> {
    let bin_tmp = write_temp(bin, bin_bytes)?;
    let meta_tmp = match write_temp(meta, meta_bytes) {
        Ok(path) => path,
        Err(e) => {
            let _ = std::fs::remove_file(&bin_tmp);
            return Err(e);
        }
    };
    if let Err(e) = std::fs::rename(&bin_tmp, bin) {
        let _ = std::fs::remove_file(&bin_tmp);
        let _ = std::fs::remove_file(&meta_tmp);
        return Err(format!("落盘 raw 文件失败：{e}"));
    }
    if let Err(e) = std::fs::rename(&meta_tmp, meta) {
        let _ = std::fs::remove_file(&bin_tmp);
        let _ = std::fs::remove_file(&meta_tmp);
        // 仅当目标 meta 仍不存在或校验失败时清理半套，避免并发共享冲突误删另一线程已写好的完整对。
        if !archive_is_current(bin, meta, sha, len) {
            let _ = std::fs::remove_file(bin);
        }
        return Err(format!("落盘 raw meta 失败：{e}"));
    }
    Ok(())
}

/// 只有 bin+meta 都存在、meta 的 bytes/sha 与当前内容一致、且 bin 内容校验通过才算已归档。
fn archive_is_current(bin: &Path, meta: &Path, sha: &str, len: u64) -> bool {
    let Ok(meta_text) = std::fs::read_to_string(meta) else {
        return false;
    };
    let Ok(existing_meta) = serde_json::from_str::<ArchiveMeta>(&meta_text) else {
        return false;
    };
    if existing_meta.sha256 != sha || existing_meta.bytes != len {
        return false;
    }
    let Ok(existing) = std::fs::read(bin) else {
        return false;
    };
    existing.len() as u64 == len && sha256_hex(&existing) == sha
}

/// 生产入口：任何失败都静默忽略。
pub fn archive_bytes_best_effort(
    source: &str,
    dataset: &str,
    url: &str,
    content_type: &str,
    bytes: &[u8],
) {
    let _ = archive_bytes_at(
        &raw_root(),
        crate::core::data::now_cst(),
        source,
        dataset,
        url,
        content_type,
        bytes,
    );
}

/// 可注入 now/root 的归档入口（测试用）。
/// 返回新建/修复后的 .bin 路径；bin+meta 已完整且内容一致时返回 None。
/// 归档写入使用同目录临时文件 + sync + rename：bin 存在但 meta 缺失或不匹配时会重写修复。
pub fn archive_bytes_at<Tz: TimeZone>(
    root: &Path,
    now: DateTime<Tz>,
    source: &str,
    dataset: &str,
    url: &str,
    content_type: &str,
    bytes: &[u8],
) -> Result<Option<PathBuf>, String>
where
    Tz::Offset: std::fmt::Display,
{
    let sha = sha256_hex(bytes);
    let date = now.format("%Y-%m-%d").to_string();
    let dir = root
        .join(safe_seg(source))
        .join(safe_seg(dataset))
        .join(&date);
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建 raw 目录失败：{e}"))?;
    let bin = dir.join(format!("{sha}.bin"));
    let meta = dir.join(format!("{sha}.meta.json"));
    if archive_is_current(&bin, &meta, &sha, bytes.len() as u64) {
        return Ok(None);
    }
    let meta_value = ArchiveMeta {
        source: source.to_string(),
        dataset: dataset.to_string(),
        url: url.to_string(),
        content_type: content_type.to_string(),
        fetched_at: now.to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
        bytes: bytes.len() as u64,
        sha256: sha.clone(),
    };
    let text = serde_json::to_string_pretty(&meta_value)
        .map_err(|e| format!("raw meta 序列化失败：{e}"))?;
    write_pair_atomic(&bin, &meta, bytes, text.as_bytes(), &sha, bytes.len() as u64)?;
    let _ = cleanup_with(root, now.date_naive(), KEEP_DAYS, MAX_BYTES);
    Ok(Some(bin))
}

fn collect_date_dirs(root: &Path) -> Vec<(NaiveDate, PathBuf)> {
    let mut out = Vec::new();
    let Ok(sources) = std::fs::read_dir(root) else {
        return out;
    };
    for source in sources.flatten() {
        let Ok(datasets) = std::fs::read_dir(source.path()) else {
            continue;
        };
        for dataset in datasets.flatten() {
            let Ok(days) = std::fs::read_dir(dataset.path()) else {
                continue;
            };
            for day in days.flatten() {
                let name = day.file_name().to_string_lossy().to_string();
                if let Ok(date) = NaiveDate::parse_from_str(&name, "%Y-%m-%d") {
                    out.push((date, day.path()));
                }
            }
        }
    }
    out.sort_by_key(|(d, _)| *d);
    out
}

fn dir_total_bytes(dir: &Path) -> u64 {
    let mut total = 0;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    for e in entries.flatten() {
        if let Ok(meta) = e.metadata() {
            if meta.is_file() {
                total += meta.len();
            } else if meta.is_dir() {
                total += dir_total_bytes(&e.path());
            }
        }
    }
    total
}

/// 30 天滚动 + 总量上限；绝不删除当天数据；失败不影响主流程。
fn cleanup_with(root: &Path, today: NaiveDate, keep_days: i64, max_bytes: u64) -> Result<(), String> {
    let cutoff = today - chrono::Duration::days(keep_days);
    let mut kept: Vec<(NaiveDate, PathBuf)> = Vec::new();
    for (date, dir) in collect_date_dirs(root) {
        if date < cutoff && date != today {
            let _ = std::fs::remove_dir_all(&dir);
        } else {
            kept.push((date, dir));
        }
    }
    let mut total: u64 = kept.iter().map(|(_, d)| dir_total_bytes(d)).sum();
    for (date, dir) in &kept {
        if total <= max_bytes {
            break;
        }
        if *date == today {
            continue;
        }
        let bytes = dir_total_bytes(dir);
        if std::fs::remove_dir_all(dir).is_ok() {
            total = total.saturating_sub(bytes);
        }
    }
    Ok(())
}

/// 只读 Bronze 原始归档统计摘要（供数据健康页展示，不暴露 URL/请求头/凭据）。
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct RawArchiveSummary {
    pub exists: bool,
    pub file_pairs: usize,
    pub orphan_bins: usize,
    pub orphan_metas: usize,
    pub total_bytes: u64,
    pub sources_count: usize,
    pub datasets_count: usize,
    pub earliest_date: Option<String>,
    pub latest_date: Option<String>,
}

/// 只读扫描 `<data_dir>/raw` 目录，统计完整 bin+meta 对、孤儿半套文件、字节占用与日期范围。
pub fn summarize_at(root: &Path) -> RawArchiveSummary {
    if !root.is_dir() {
        return RawArchiveSummary::default();
    }
    let mut sources = std::collections::BTreeSet::new();
    let mut datasets = std::collections::BTreeSet::new();
    let mut file_pairs = 0usize;
    let mut orphan_bins = 0usize;
    let mut orphan_metas = 0usize;
    let mut total_bytes = 0u64;
    let mut earliest: Option<NaiveDate> = None;
    let mut latest: Option<NaiveDate> = None;

    let Ok(src_entries) = std::fs::read_dir(root) else {
        return RawArchiveSummary::default();
    };
    for src in src_entries.flatten() {
        if !src.path().is_dir() {
            continue;
        }
        let src_name = src.file_name().to_string_lossy().to_string();
        let Ok(ds_entries) = std::fs::read_dir(src.path()) else {
            continue;
        };
        for ds in ds_entries.flatten() {
            if !ds.path().is_dir() {
                continue;
            }
            let ds_name = ds.file_name().to_string_lossy().to_string();
            let Ok(day_entries) = std::fs::read_dir(ds.path()) else {
                continue;
            };
            for day in day_entries.flatten() {
                if !day.path().is_dir() {
                    continue;
                }
                let day_name = day.file_name().to_string_lossy().to_string();
                let Ok(date) = NaiveDate::parse_from_str(&day_name, "%Y-%m-%d") else {
                    continue;
                };
                let Ok(files) = std::fs::read_dir(day.path()) else {
                    continue;
                };
                let mut bins = std::collections::BTreeSet::new();
                let mut metas = std::collections::BTreeSet::new();
                let mut day_has_files = false;
                for f in files.flatten() {
                    let Ok(md) = f.metadata() else { continue };
                    if !md.is_file() {
                        continue;
                    }
                    let fname = f.file_name().to_string_lossy().to_string();
                    if let Some(stem) = fname.strip_suffix(".bin") {
                        total_bytes = total_bytes.saturating_add(md.len());
                        bins.insert(stem.to_string());
                        day_has_files = true;
                    } else if let Some(stem) = fname.strip_suffix(".meta.json") {
                        total_bytes = total_bytes.saturating_add(md.len());
                        metas.insert(stem.to_string());
                        day_has_files = true;
                    }
                }
                if day_has_files {
                    sources.insert(src_name.clone());
                    datasets.insert(ds_name.clone());
                    earliest = Some(earliest.map_or(date, |d| d.min(date)));
                    latest = Some(latest.map_or(date, |d| d.max(date)));
                }
                for b in &bins {
                    if metas.contains(b) {
                        file_pairs += 1;
                    } else {
                        orphan_bins += 1;
                    }
                }
                for m in &metas {
                    if !bins.contains(m) {
                        orphan_metas += 1;
                    }
                }
            }
        }
    }

    RawArchiveSummary {
        exists: true,
        file_pairs,
        orphan_bins,
        orphan_metas,
        total_bytes,
        sources_count: sources.len(),
        datasets_count: datasets.len(),
        earliest_date: earliest.map(|d| d.format("%Y-%m-%d").to_string()),
        latest_date: latest.map(|d| d.format("%Y-%m-%d").to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Local;

    fn scratch(tag: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("raw-archive-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建 raw 测试目录");
        dir
    }

    fn at(y: i32, m: u32, d: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(y, m, d, 12, 0, 0).single().unwrap()
    }

    fn assert_no_tmp_and_count(dir: &Path, expected: usize) {
        let names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            names.iter().all(|n| !n.ends_with(".tmp")),
            "目录不得残留临时文件：{names:?}"
        );
        assert_eq!(names.len(), expected, "目录文件数不符：{names:?}");
    }

    fn read_meta(path: &Path) -> ArchiveMeta {
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn archives_bytes_with_sha_and_safe_meta() {
        let root = scratch("write");
        let now = at(2026, 11, 25);
        let body = b"hello-bronze";
        let path = archive_bytes_at(
            &root,
            now,
            "sina",
            "IndexDaily",
            "https://example.com/kline?symbol=sh000300",
            "application/json",
            body,
        )
        .unwrap()
        .expect("首次写入应创建文件");
        let sha = sha256_hex(body);
        assert_eq!(path.file_name().unwrap(), format!("{sha}.bin").as_str());
        assert!(path.is_file());
        let meta_path = path.with_file_name(format!("{sha}.meta.json"));
        let meta_text = std::fs::read_to_string(&meta_path).unwrap();
        let meta: ArchiveMeta = serde_json::from_str(&meta_text).unwrap();
        assert_eq!(meta.source, "sina");
        assert_eq!(meta.dataset, "IndexDaily");
        assert_eq!(meta.sha256, sha);
        assert_eq!(meta.bytes, body.len() as u64);
        assert_eq!(meta.content_type, "application/json");
        assert!(
            !meta_text.contains("authorization") && !meta_text.contains("cookie"),
            "meta 不得含敏感头"
        );

        let again = archive_bytes_at(
            &root,
            now,
            "sina",
            "IndexDaily",
            "https://example.com/kline?symbol=sh000300",
            "application/json",
            body,
        )
        .unwrap();
        assert!(again.is_none(), "相同内容不得重复写");
        assert_no_tmp_and_count(path.parent().unwrap(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn repairs_bin_only_and_writes_meta() {
        let root = scratch("repair-bin-only");
        let now = at(2026, 11, 25);
        let body = b"bin-without-meta";
        let sha = sha256_hex(body);
        let dir = root.join("sina").join("IndexDaily").join("2026-11-25");
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join(format!("{sha}.bin"));
        std::fs::write(&bin, body).unwrap();
        assert_no_tmp_and_count(&dir, 1);
        assert!(!dir.join(format!("{sha}.meta.json")).exists(), "预置条件：只有 bin");

        let repaired = archive_bytes_at(
            &root,
            now,
            "sina",
            "IndexDaily",
            "https://example.com/kline",
            "application/json",
            body,
        )
        .unwrap();
        assert!(repaired.is_some(), "bin 存在而 meta 缺失时必须修复并返回 Some");
        let meta_path = dir.join(format!("{sha}.meta.json"));
        assert!(meta_path.is_file(), "必须补写 meta");
        let meta = read_meta(&meta_path);
        assert_eq!(meta.sha256, sha);
        assert_eq!(meta.bytes, body.len() as u64);
        assert_eq!(std::fs::read(&bin).unwrap(), body);
        assert_no_tmp_and_count(&dir, 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn repairs_corrupt_bin_without_leaving_temps() {
        let root = scratch("repair-bad-bin");
        let now = at(2026, 11, 25);
        let body = b"good-body";
        let sha = sha256_hex(body);
        let bin = archive_bytes_at(&root, now, "sina", "Quotes", "u", "t", body)
            .unwrap()
            .expect("首次写入");
        let dir = bin.parent().unwrap().to_path_buf();
        std::fs::write(&bin, b"corrupted!!").unwrap();
        assert_ne!(
            sha256_hex(&std::fs::read(&bin).unwrap()),
            sha,
            "预置条件：bin 内容与 meta 不一致"
        );

        let repaired = archive_bytes_at(&root, now, "sina", "Quotes", "u", "t", body).unwrap();
        assert!(repaired.is_some(), "坏 bin 必须重写修复");
        assert_eq!(std::fs::read(&bin).unwrap(), body, "bin 应恢复为原始 bytes");
        let meta = read_meta(&dir.join(format!("{sha}.meta.json")));
        assert_eq!(meta.sha256, sha);
        assert_eq!(meta.bytes, body.len() as u64);
        assert_no_tmp_and_count(&dir, 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn repairs_mismatched_meta() {
        let root = scratch("repair-meta");
        let now = at(2026, 11, 25);
        let body = b"meta-mismatch";
        let sha = sha256_hex(body);
        let bin = archive_bytes_at(&root, now, "sina", "Quotes", "u", "t", body)
            .unwrap()
            .expect("首次写入");
        let dir = bin.parent().unwrap().to_path_buf();
        let meta_path = dir.join(format!("{sha}.meta.json"));
        let mut value: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&meta_path).unwrap()).unwrap();
        value["bytes"] = serde_json::json!(999);
        value["sha256"] = serde_json::json!("deadbeef");
        std::fs::write(&meta_path, serde_json::to_string_pretty(&value).unwrap()).unwrap();

        let repaired = archive_bytes_at(&root, now, "sina", "Quotes", "u", "t", body).unwrap();
        assert!(repaired.is_some(), "meta 与当前 bytes 不匹配时必须修复");
        let meta = read_meta(&meta_path);
        assert_eq!(meta.sha256, sha);
        assert_eq!(meta.bytes, body.len() as u64);
        assert_no_tmp_and_count(&dir, 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn concurrent_same_content_leaves_single_complete_pair() {
        let root = scratch("concurrent");
        let now = at(2026, 11, 25);
        let body = b"concurrent-body";
        let sha = sha256_hex(body);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    archive_bytes_at(&root, now, "sina", "Quotes", "u", "t", body)
                        .expect("并发归档不得失败");
                });
            }
        });
        let dir = root.join("sina").join("Quotes").join("2026-11-25");
        assert_no_tmp_and_count(&dir, 2);
        assert_eq!(std::fs::read(dir.join(format!("{sha}.bin"))).unwrap(), body);
        assert_eq!(read_meta(&dir.join(format!("{sha}.meta.json"))).sha256, sha);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cleanup_keeps_today_and_removes_expired() {
        let root = scratch("cleanup");
        let old = at(2026, 1, 1);
        let today = at(2026, 11, 25);
        archive_bytes_at(&root, old, "sina", "Quotes", "u1", "t", b"old").unwrap();
        archive_bytes_at(&root, today, "sina", "Quotes", "u2", "t", b"new").unwrap();
        cleanup_with(&root, today.date_naive(), 30, MAX_BYTES).unwrap();
        let dirs = collect_date_dirs(&root);
        assert_eq!(dirs.len(), 1, "过期目录应删除");
        assert_eq!(dirs[0].0, today.date_naive(), "当天必须保留");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cleanup_size_limit_drops_oldest_but_never_today() {
        let root = scratch("size");
        let d1 = at(2026, 11, 20);
        let d2 = at(2026, 11, 24);
        let today = at(2026, 11, 25);
        archive_bytes_at(&root, d1, "sina", "Quotes", "u1", "t", b"aaaaaaaaaa").unwrap();
        archive_bytes_at(&root, d2, "sina", "Quotes", "u2", "t", b"bbbbbbbbbb").unwrap();
        archive_bytes_at(&root, today, "sina", "Quotes", "u3", "t", b"cccccccccc").unwrap();
        // 上限只够当天 + 少量：最旧目录先删，当天保留。
        cleanup_with(&root, today.date_naive(), 30, 12).unwrap();
        let dirs: Vec<_> = collect_date_dirs(&root).into_iter().map(|(d, _)| d).collect();
        assert!(!dirs.contains(&d1.date_naive()), "最旧目录应删除");
        assert!(dirs.contains(&today.date_naive()), "当天绝不删除");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cleanup_failure_does_not_panic() {
        let root = scratch("fail");
        let bogus = root.join("not-a-dir");
        std::fs::write(&bogus, b"x").unwrap();
        // 根路径是文件：遍历失败应直接返回，不 panic。
        let _ = cleanup_with(&bogus, NaiveDate::from_ymd_opt(2026, 11, 25).unwrap(), 30, 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn summarize_at_counts_pairs_orphans_bytes_and_date_span() {
        let root = scratch("summary");
        let d1 = at(2026, 11, 20);
        let d2 = at(2026, 11, 25);
        archive_bytes_at(&root, d1, "csindex", "IndexPe", "u1", "application/json", b"payload-1").unwrap();
        archive_bytes_at(&root, d2, "eastmoney", "Bond10", "u2", "application/json", b"payload-22").unwrap();
        // 构造一个孤儿 .bin（缺 .meta.json）
        let orphan_dir = root.join("sina").join("IndexDaily").join("2026-11-25");
        std::fs::create_dir_all(&orphan_dir).unwrap();
        std::fs::write(orphan_dir.join("deadbeef.bin"), b"orphan").unwrap();

        let sum = summarize_at(&root);
        assert!(sum.exists);
        assert_eq!(sum.file_pairs, 2);
        assert_eq!(sum.orphan_bins, 1);
        assert_eq!(sum.orphan_metas, 0);
        assert_eq!(sum.sources_count, 3);
        assert_eq!(sum.datasets_count, 3);
        assert_eq!(sum.earliest_date.as_deref(), Some("2026-11-20"));
        assert_eq!(sum.latest_date.as_deref(), Some("2026-11-25"));
        assert!(sum.total_bytes > 0);
        let _ = std::fs::remove_dir_all(&root);
    }
}
