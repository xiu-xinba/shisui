//! P1.2 原始响应归档（Bronze）：旁路保存市场数据原始 bytes 与 meta。
//!
//! 路径：`<data_dir>/raw/<source>/<dataset>/<YYYY-MM-DD>/<sha256>.bin`
//! 同目录写 `<sha256>.meta.json`（只含来源/URL/类型/时间/大小/哈希）。
//! 只归档市场数据；不保存任何请求头、Authorization、Cookie、API Key 或 AI prompt。
//! 归档失败只忽略，不影响抓取与解析。

use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, NaiveDate};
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

/// 生产入口：任何失败都静默忽略。
pub fn archive_bytes_best_effort(
    source: &str,
    dataset: &str,
    url: &str,
    content_type: &str,
    bytes: &[u8],
) {
    let _ = archive_bytes_at(&raw_root(), Local::now(), source, dataset, url, content_type, bytes);
}

/// 可注入 now/root 的归档入口（测试用）。返回新建的 .bin 路径；重复内容返回 None。
pub fn archive_bytes_at(
    root: &Path,
    now: DateTime<Local>,
    source: &str,
    dataset: &str,
    url: &str,
    content_type: &str,
    bytes: &[u8],
) -> Result<Option<PathBuf>, String> {
    let sha = sha256_hex(bytes);
    let date = now.format("%Y-%m-%d").to_string();
    let dir = root
        .join(safe_seg(source))
        .join(safe_seg(dataset))
        .join(&date);
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建 raw 目录失败：{e}"))?;
    let bin = dir.join(format!("{sha}.bin"));
    let meta = dir.join(format!("{sha}.meta.json"));
    if bin.is_file() {
        return Ok(None);
    }
    std::fs::write(&bin, bytes).map_err(|e| format!("写 raw 文件失败：{e}"))?;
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
    if let Err(e) = std::fs::write(&meta, text) {
        // meta 写失败时不留半套文件。
        let _ = std::fs::remove_file(&bin);
        return Err(format!("写 raw meta 失败：{e}"));
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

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
        let count = std::fs::read_dir(path.parent().unwrap()).unwrap().count();
        assert_eq!(count, 2, "只应有 bin + meta 两个文件");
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
}
