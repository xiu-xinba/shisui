//! A-20：统一 PIT（Point-in-Time / `published_at`）契约登记与可观测守卫。
//!
//! 原则：
//! - 逐数据集诚实登记当前是否具备上游真实发布时间（`published_at` / `disclosed_at` / `available_at`），
//!   **绝不把 `trade_date` 或本机抓取时间 `fetched_at` 冒充为历史发布时间**。
//! - 严格回测模式（`strict = true`）下，缺少 `published_at` 直接阻断（`PUBLISHED_AT_MISSING`）；
//!   实盘展示模式（`strict = false`）允许展示但显式保留 `HISTORICAL_AVAILABILITY_UNVERIFIED` 提示。
//! - 与 `db.rs` schema v3 的 `financial_coverage_start` / `index_constituent_coverage_start` 联动，
//!   在数据健康页输出完整的 PIT 审计摘要。

use std::path::Path;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::core::source_registry::DatasetId;

pub const R_PIT_OK: &str = "PIT_OK";
#[allow(dead_code)] // A-20 统一 PIT 守卫原因码：供后续多域 PIT 查询与测试共用。
pub const R_PUBLISHED_AFTER_CUTOFF: &str = "PUBLISHED_AFTER_CUTOFF";
#[allow(dead_code)]
pub const R_PUBLISHED_AT_MISSING: &str = "PUBLISHED_AT_MISSING";
pub const R_HISTORICAL_AVAILABILITY_UNVERIFIED: &str = "HISTORICAL_AVAILABILITY_UNVERIFIED";
#[allow(dead_code)]
pub const R_PIT_DATE_INVALID: &str = "PIT_DATE_INVALID";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PitCoverage {
    /// 具备上游显式发布/披露/可得时间戳，并已在查询层强制 `<= knowledge_cutoff`。
    Verified,
    /// 仅部分历史具备 PIT 覆盖（如 v3 起点之后、或当前快照含 `observed_as_of`）。
    Partial,
    /// 当前仅存 `trade_date` / `fetched_at`，历史发布时间未核验。
    Unverified,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatasetPitStatus {
    pub dataset: String,
    pub label: String,
    pub coverage: PitCoverage,
    pub published_field: Option<String>,
    pub coverage_start: Option<String>,
    pub reason_code: String,
    pub note: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PitAuditSummary {
    pub verified_count: usize,
    pub partial_count: usize,
    pub unverified_count: usize,
    pub entries: Vec<DatasetPitStatus>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PitVisibility {
    /// `published_at <= knowledge_cutoff`，可安全进入回测与实盘。
    Visible,
    /// 实盘允许展示，但缺少上游 `published_at`，明确标注 `HISTORICAL_AVAILABILITY_UNVERIFIED`。
    VisibleUnverified { reason: &'static str },
    /// 发布时间晚于知识截止日，未来信息严格隐藏。
    FutureHidden { reason: &'static str },
    /// 严格 PIT 模式下缺少 `published_at`，拒绝进入回测。
    RejectedMissingPit { reason: &'static str },
    /// 日期格式非法，拒绝静默放行。
    InvalidDate { reason: &'static str },
}

#[allow(dead_code)]
fn parse_iso_date(raw: &str) -> Option<NaiveDate> {
    let head = raw.trim().get(..10)?;
    NaiveDate::parse_from_str(head, "%Y-%m-%d").ok()
}

/// 统一 PIT 可观测性守卫：判断某条记录在 `knowledge_cutoff` 时点是否可见。
#[allow(dead_code)]
pub fn check_pit_visibility(
    published_at: Option<&str>,
    trade_date: &str,
    knowledge_cutoff: &str,
    strict: bool,
) -> PitVisibility {
    let Some(cutoff_d) = parse_iso_date(knowledge_cutoff) else {
        return PitVisibility::InvalidDate {
            reason: R_PIT_DATE_INVALID,
        };
    };
    let Some(trade_d) = parse_iso_date(trade_date) else {
        return PitVisibility::InvalidDate {
            reason: R_PIT_DATE_INVALID,
        };
    };
    if trade_d > cutoff_d {
        return PitVisibility::FutureHidden {
            reason: R_PUBLISHED_AFTER_CUTOFF,
        };
    }
    match published_at.map(str::trim).filter(|s| !s.is_empty()) {
        Some(pub_raw) => {
            let Some(pub_d) = parse_iso_date(pub_raw) else {
                return PitVisibility::InvalidDate {
                    reason: R_PIT_DATE_INVALID,
                };
            };
            if pub_d > cutoff_d {
                PitVisibility::FutureHidden {
                    reason: R_PUBLISHED_AFTER_CUTOFF,
                }
            } else {
                PitVisibility::Visible
            }
        }
        None => {
            if strict {
                PitVisibility::RejectedMissingPit {
                    reason: R_PUBLISHED_AT_MISSING,
                }
            } else {
                PitVisibility::VisibleUnverified {
                    reason: R_HISTORICAL_AVAILABILITY_UNVERIFIED,
                }
            }
        }
    }
}

/// 逐数据集静态 PIT 契约，并结合本地 SQLite 的 v3 覆盖起点生成审计摘要。
pub fn pit_audit_summary_at(data_dir: &Path) -> PitAuditSummary {
    let db_opt = crate::core::db::ShisuiDb::open_at(data_dir).ok();
    let fin_start = db_opt
        .as_ref()
        .and_then(|db| db.financial_coverage_start().ok())
        .filter(|s| !s.is_empty());
    let cons_start = db_opt
        .as_ref()
        .and_then(|db| db.index_constituent_coverage_start("000300").ok())
        .flatten()
        .filter(|s| !s.is_empty());

    let mut entries = Vec::new();
    let mut verified_count = 0usize;
    let mut partial_count = 0usize;
    let mut unverified_count = 0usize;

    for &ds in DatasetId::all() {
        let (coverage, published_field, coverage_start, reason_code, note) = match ds {
            DatasetId::StockFinancials => (
                PitCoverage::Partial,
                Some("disclosed_at".to_string()),
                fin_start.clone(),
                "PIT_PARTIAL_RESTATEMENTS_BEFORE_V3".to_string(),
                "schema v3 强制 disclosed_at <= cutoff；v3 起点前被 v2 覆盖的更正版本无法恢复".to_string(),
            ),
            DatasetId::Announcements => (
                PitCoverage::Verified,
                Some("announcement_at".to_string()),
                None,
                R_PIT_OK.to_string(),
                "巨潮公告元数据含 announcement_at（CST），查询严格过滤 <= knowledge_cutoff".to_string(),
            ),
            DatasetId::EtfShares => (
                PitCoverage::Verified,
                Some("available_at".to_string()),
                None,
                R_PIT_OK.to_string(),
                "SSE 官方份额记录 available_at（清算可得日）并区分 provisional".to_string(),
            ),
            DatasetId::IndexConstituents => (
                if cons_start.is_some() {
                    PitCoverage::Partial
                } else {
                    PitCoverage::Unverified
                },
                Some("announced_at / observed_as_of".to_string()),
                cons_start.clone(),
                if cons_start.is_some() {
                    "PIT_FROM_COVERAGE_START".to_string()
                } else {
                    "NO_CONSTITUENT_SNAPSHOT_OR_ADJUSTMENT_EVENTS".to_string()
                },
                "支持按 announced_at/effective_from/effective_to 过滤；历史全量官方成分源尚未接入".to_string(),
            ),
            DatasetId::IndexWeights => (
                PitCoverage::Partial,
                Some("weight_as_of / observed_as_of".to_string()),
                None,
                "SNAPSHOT_OBSERVED_AS_OF_ONLY".to_string(),
                "仅保存当前/已观测权重快照，不含历史月度完整重平衡归档".to_string(),
            ),
            DatasetId::BreadthMa200 => (
                PitCoverage::Partial,
                Some("universe_as_of + trade_date".to_string()),
                cons_start.clone(),
                "DEPENDS_ON_PIT_CONSTITUENTS".to_string(),
                "广度计算绑定当日 PIT 成分宇宙，受成分覆盖起点约束".to_string(),
            ),
            DatasetId::UsTreasury => (
                PitCoverage::Partial,
                Some("curve_date (America/New_York)".to_string()),
                None,
                "PIT_OFFICIAL_CURVE_DATE_ONLY".to_string(),
                "美国财政部每日盘后发布 par/real yield CSV，按美东曲线日期标识，无盘中精确发布时间戳".to_string(),
            ),
            DatasetId::FxUsdCny => (
                PitCoverage::Verified,
                Some("lastDate (Asia/Shanghai 09:15)".to_string()),
                None,
                R_PIT_OK.to_string(),
                "CFETS 人民币汇率中间价携带官方发布时间（09:15 CST）；降级到离岸 USDCNH 时显式标 offshore_spot_fallback".to_string(),
            ),
            DatasetId::OverseasIndex => (
                PitCoverage::Unverified,
                None,
                None,
                R_HISTORICAL_AVAILABILITY_UNVERIFIED.to_string(),
                "海外指数日线（SPX/NDX100）仅存美东 trade_date 与本地抓取时间；官方估值未获许可保持 missing".to_string(),
            ),
            _ => (
                PitCoverage::Unverified,
                None,
                None,
                R_HISTORICAL_AVAILABILITY_UNVERIFIED.to_string(),
                "当前仅记录 trade_date 与本地 fetched_at，缺少上游历史发布时间戳".to_string(),
            ),
        };

        match coverage {
            PitCoverage::Verified => verified_count += 1,
            PitCoverage::Partial => partial_count += 1,
            PitCoverage::Unverified => unverified_count += 1,
        }

        entries.push(DatasetPitStatus {
            dataset: ds.as_str().to_string(),
            label: ds.label().to_string(),
            coverage,
            published_field,
            coverage_start,
            reason_code,
            note,
        });
    }

    PitAuditSummary {
        verified_count,
        partial_count,
        unverified_count,
        entries,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("target/test-tmp")
                .join(format!("pit-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn pit_visibility_enforces_cutoff_and_strict_missing_rejection() {
        assert_eq!(
            check_pit_visibility(Some("2026-04-20"), "2025-12-31", "2026-04-20", true),
            PitVisibility::Visible
        );
        assert_eq!(
            check_pit_visibility(Some("2026-04-21"), "2025-12-31", "2026-04-20", true),
            PitVisibility::FutureHidden {
                reason: R_PUBLISHED_AFTER_CUTOFF
            }
        );
        assert_eq!(
            check_pit_visibility(None, "2026-04-10", "2026-04-20", true),
            PitVisibility::RejectedMissingPit {
                reason: R_PUBLISHED_AT_MISSING
            }
        );
        assert_eq!(
            check_pit_visibility(None, "2026-04-10", "2026-04-20", false),
            PitVisibility::VisibleUnverified {
                reason: R_HISTORICAL_AVAILABILITY_UNVERIFIED
            }
        );
        assert_eq!(
            check_pit_visibility(Some("2026-04-20"), "2026-04-25", "2026-04-20", false),
            PitVisibility::FutureHidden {
                reason: R_PUBLISHED_AFTER_CUTOFF
            }
        );
        assert_eq!(
            check_pit_visibility(Some("bad-date"), "2026-04-10", "2026-04-20", true),
            PitVisibility::InvalidDate {
                reason: R_PIT_DATE_INVALID
            }
        );
    }

    #[test]
    fn pit_audit_summary_covers_all_datasets_honestly() {
        let dir = TempDir::new("audit");
        let sum = pit_audit_summary_at(&dir.0);
        assert_eq!(sum.entries.len(), DatasetId::all().len());
        assert_eq!(
            sum.verified_count + sum.partial_count + sum.unverified_count,
            DatasetId::all().len()
        );
        assert!(sum
            .entries
            .iter()
            .any(|e| e.dataset == "Announcements" && e.coverage == PitCoverage::Verified));
        assert!(sum
            .entries
            .iter()
            .any(|e| e.dataset == "StockFinancials" && e.coverage == PitCoverage::Partial));
        assert!(sum
            .entries
            .iter()
            .any(|e| e.dataset == "IndexPe"
                && e.coverage == PitCoverage::Unverified
                && e.reason_code == R_HISTORICAL_AVAILABILITY_UNVERIFIED));
    }
}
