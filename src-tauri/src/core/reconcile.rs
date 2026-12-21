//! A-13：多源 Reconcile 统一契约与冲突台账。
//!
//! 设计原则（对应 `docs/PLAN.md` §2.5 / §9.3）：
//! - **永不平均冲突值**：同日同字段多源超出容差时，绝不做算术平均；
//!   按策略显式拒绝（`Reject`，默认用于估值/国债/净值）或保留最高优先级主源并记入冲突台账
//!   （`PreferPrimaryWithAlert`）。
//! - **优先级确定性**：在容差范围内或采用主源告警策略时，严格按 `(priority ASC, source_id ASC)`
//!   选取主源，与输入顺序无关。
//! - **稳定原因码**：`OK_SINGLE_SOURCE` / `OK_RECONCILED` / `MULTI_SOURCE_CONFLICT` /
//!   `MULTI_SOURCE_CONFLICT_PRIMARY_USED` / `NO_VALID_OBSERVATION`。
//! - **持久化冲突台账**：`<data_dir>/reconcile_conflicts.json`（原子写盘、按 `(dataset, symbol, date, field)`
//!   去重更新、上限 200 条），供数据健康页只读展示；损坏台账返回显式 `ledger_error` 而不 panic。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::core::source_registry::DatasetId;
use crate::core::store;

pub const CONFLICT_LEDGER_FILE: &str = "reconcile_conflicts.json";
#[allow(dead_code)] // A-13 契约常量：供台账追加与测试使用。
pub const MAX_CONFLICT_RECORDS: usize = 200;

#[allow(dead_code)]
pub const R_OK_SINGLE: &str = "OK_SINGLE_SOURCE";
#[allow(dead_code)]
pub const R_OK_RECONCILED: &str = "OK_RECONCILED";
#[allow(dead_code)]
pub const R_MULTI_SOURCE_CONFLICT: &str = "MULTI_SOURCE_CONFLICT";
#[allow(dead_code)]
pub const R_MULTI_SOURCE_CONFLICT_PRIMARY_USED: &str = "MULTI_SOURCE_CONFLICT_PRIMARY_USED";
#[allow(dead_code)]
pub const R_NO_VALID_OBSERVATION: &str = "NO_VALID_OBSERVATION";

/// 容差配置：允许按绝对差或相对差判定一致（满足其一即认为一致）。
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToleranceSpec {
    pub abs_tol: f64,
    pub rel_tol: f64,
}

#[allow(dead_code)]
impl ToleranceSpec {
    pub const fn new(abs_tol: f64, rel_tol: f64) -> Self {
        Self { abs_tol, rel_tol }
    }

    /// 按数据集返回默认容差契约。
    pub fn default_for(dataset: DatasetId) -> Self {
        match dataset {
            // 指数/ETF 收盘价：0.1% 相对容差
            DatasetId::IndexDaily | DatasetId::EtfDaily | DatasetId::StockDaily | DatasetId::Quotes => {
                Self::new(0.0, 0.001)
            }
            // PE / PB：1% 相对容差（不同源四舍五入/权重时点差异）
            DatasetId::IndexPe | DatasetId::IndexPb => Self::new(0.0, 0.01),
            // 股息率 / 10Y 国债：2bp（0.02 百分点）绝对容差
            DatasetId::IndexDividend | DatasetId::Bond10 => Self::new(0.02, 0.0),
            // ETF 单位净值：0.0001 元绝对容差（同源多行仍由 etf_metrics 维持 1e-9 严格校验）
            DatasetId::EtfNav => Self::new(1e-4, 0.0),
            // 其余宏观/份额/广度：默认 0.5% 相对容差
            _ => Self::new(0.0, 0.005),
        }
    }

    pub fn within(&self, a: f64, b: f64) -> bool {
        if !(a.is_finite() && b.is_finite()) {
            return false;
        }
        let diff = (a - b).abs();
        if self.abs_tol > 0.0 && diff <= self.abs_tol + 1e-12 {
            return true;
        }
        if self.rel_tol > 0.0 {
            let denom = a.abs().max(b.abs());
            if denom == 0.0 {
                return diff == 0.0;
            }
            return diff / denom <= self.rel_tol + 1e-12;
        }
        diff <= 1e-12
    }
}

/// 超出容差时的处理策略（两种策略都禁止平均）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    /// 拒绝产出值（返回 `None` + `MULTI_SOURCE_CONFLICT`），适合估值/国债/净值。
    Reject,
    /// 按优先级保留最高优先级主源并记录冲突告警（`MULTI_SOURCE_CONFLICT_PRIMARY_USED`），绝不平均。
    PreferPrimaryWithAlert,
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SourceObservation {
    pub source_id: String,
    pub priority: u8,
    pub value: f64,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub struct ReconcileKey<'a> {
    pub dataset: DatasetId,
    pub symbol: &'a str,
    pub date: &'a str,
    pub field: &'a str,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConflictCandidate {
    pub source_id: String,
    pub priority: u8,
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConflictRecord {
    pub recorded_at: String,
    pub dataset: String,
    pub symbol: String,
    pub date: String,
    pub field: String,
    pub reason_code: String,
    pub policy: ConflictPolicy,
    pub max_diff: f64,
    pub abs_tol: f64,
    pub rel_tol: f64,
    pub chosen_source: Option<String>,
    pub candidates: Vec<ConflictCandidate>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq)]
pub struct ReconcileOutcome {
    pub value: Option<f64>,
    pub chosen_source: Option<String>,
    pub conflicted: bool,
    pub reason_code: &'static str,
    pub max_diff: f64,
    pub conflict_record: Option<ConflictRecord>,
}

/// 对同日同字段的多源观测执行确定性 reconcile（绝不平均）。
#[allow(dead_code)]
pub fn reconcile_observations(
    key: ReconcileKey<'_>,
    observations: &[SourceObservation],
    tolerance: ToleranceSpec,
    policy: ConflictPolicy,
    recorded_at: &str,
) -> ReconcileOutcome {
    let mut valid: Vec<&SourceObservation> = observations
        .iter()
        .filter(|o| o.value.is_finite() && !o.source_id.trim().is_empty())
        .collect();
    if valid.is_empty() {
        return ReconcileOutcome {
            value: None,
            chosen_source: None,
            conflicted: false,
            reason_code: R_NO_VALID_OBSERVATION,
            max_diff: 0.0,
            conflict_record: None,
        };
    }
    // 确定性排序：优先级数字越小越高，同优先级按 source_id 字典序。
    valid.sort_by(|a, b| a.priority.cmp(&b.priority).then_with(|| a.source_id.cmp(&b.source_id)));
    let primary = valid[0];
    if valid.len() == 1 {
        return ReconcileOutcome {
            value: Some(primary.value),
            chosen_source: Some(primary.source_id.clone()),
            conflicted: false,
            reason_code: R_OK_SINGLE,
            max_diff: 0.0,
            conflict_record: None,
        };
    }

    let mut max_diff = 0.0_f64;
    let mut has_conflict = false;
    for i in 0..valid.len() {
        for j in (i + 1)..valid.len() {
            let diff = (valid[i].value - valid[j].value).abs();
            if diff > max_diff {
                max_diff = diff;
            }
            if !tolerance.within(valid[i].value, valid[j].value) {
                has_conflict = true;
            }
        }
    }

    if !has_conflict {
        return ReconcileOutcome {
            value: Some(primary.value),
            chosen_source: Some(primary.source_id.clone()),
            conflicted: false,
            reason_code: R_OK_RECONCILED,
            max_diff,
            conflict_record: None,
        };
    }

    let candidates: Vec<ConflictCandidate> = valid
        .iter()
        .map(|o| ConflictCandidate {
            source_id: o.source_id.clone(),
            priority: o.priority,
            value: o.value,
        })
        .collect();

    let (value, chosen_source, reason_code) = match policy {
        ConflictPolicy::Reject => (None, None, R_MULTI_SOURCE_CONFLICT),
        ConflictPolicy::PreferPrimaryWithAlert => (
            Some(primary.value),
            Some(primary.source_id.clone()),
            R_MULTI_SOURCE_CONFLICT_PRIMARY_USED,
        ),
    };

    let record = ConflictRecord {
        recorded_at: recorded_at.to_string(),
        dataset: key.dataset.as_str().to_string(),
        symbol: key.symbol.to_string(),
        date: key.date.to_string(),
        field: key.field.to_string(),
        reason_code: reason_code.to_string(),
        policy,
        max_diff,
        abs_tol: tolerance.abs_tol,
        rel_tol: tolerance.rel_tol,
        chosen_source: chosen_source.clone(),
        candidates,
    };

    ReconcileOutcome {
        value,
        chosen_source,
        conflicted: true,
        reason_code,
        max_diff,
        conflict_record: Some(record),
    }
}

pub fn ledger_path_at(data_dir: &Path) -> PathBuf {
    data_dir.join(CONFLICT_LEDGER_FILE)
}

/// 原子追加（按 dataset+symbol+date+field 去重更新）一条冲突记录到冲突台账。
#[allow(dead_code)]
pub fn append_conflict_at(data_dir: &Path, record: ConflictRecord) -> Result<(), String> {
    let path = ledger_path_at(data_dir);
    let mut list: Vec<ConflictRecord> = if path.is_file() {
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("读取冲突台账失败：{e}"))?;
        serde_json::from_str(&text)
            .map_err(|e| format!("解析冲突台账失败：{e}"))?
    } else {
        Vec::new()
    };
    list.retain(|r| {
        !(r.dataset == record.dataset
            && r.symbol == record.symbol
            && r.date == record.date
            && r.field == record.field)
    });
    list.push(record);
    if list.len() > MAX_CONFLICT_RECORDS {
        let drain_n = list.len() - MAX_CONFLICT_RECORDS;
        list.drain(0..drain_n);
    }
    let json = serde_json::to_string_pretty(&list)
        .map_err(|e| format!("序列化冲突台账失败：{e}"))?;
    store::write_atomic(&path, json.as_bytes())
        .map_err(|e| format!("写入冲突台账失败：{e:#}"))
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ConflictSummary {
    pub count: usize,
    pub recent: Vec<ConflictRecord>,
    pub ledger_error: Option<String>,
}

/// 只读汇总冲突台账（供数据健康页展示，最多返回最近 `recent_limit` 条）。
pub fn summarize_conflicts_at(data_dir: &Path, recent_limit: usize) -> ConflictSummary {
    let path = ledger_path_at(data_dir);
    if !path.is_file() {
        return ConflictSummary::default();
    }
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            return ConflictSummary {
                count: 0,
                recent: Vec::new(),
                ledger_error: Some(format!("CONFLICT_LEDGER_READ_ERROR：{e}")),
            };
        }
    };
    let mut list: Vec<ConflictRecord> = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            return ConflictSummary {
                count: 0,
                recent: Vec::new(),
                ledger_error: Some(format!("CONFLICT_LEDGER_CORRUPT：{e}")),
            };
        }
    };
    let count = list.len();
    list.reverse();
    list.truncate(recent_limit);
    ConflictSummary {
        count,
        recent: list,
        ledger_error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("target/test-tmp")
                .join(format!("reconcile-{}-{tag}", std::process::id()));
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
    fn within_tolerance_picks_highest_priority_and_never_averages() {
        // 故意打乱顺序：priority=1 在前，priority=0 在后。
        let obs = vec![
            SourceObservation {
                source_id: "sina".into(),
                priority: 1,
                value: 4002.0,
            },
            SourceObservation {
                source_id: "csindex".into(),
                priority: 0,
                value: 4000.0,
            },
        ];
        let out = reconcile_observations(
            ReconcileKey {
                dataset: DatasetId::IndexDaily,
                symbol: "000300",
                date: "2026-12-21",
                field: "close",
            },
            &obs,
            ToleranceSpec::default_for(DatasetId::IndexDaily),
            ConflictPolicy::Reject,
            "2026-12-21T15:30:00+08:00",
        );
        assert!(!out.conflicted);
        assert_eq!(out.reason_code, R_OK_RECONCILED);
        assert_eq!(out.chosen_source.as_deref(), Some("csindex"));
        assert_eq!(out.value, Some(4000.0), "必须采用最高优先级主源，不得平均成 4001.0");
        assert!(out.conflict_record.is_none());
    }

    #[test]
    fn beyond_tolerance_reject_policy_refuses_value_and_records_conflict() {
        let obs = vec![
            SourceObservation {
                source_id: "eastmoney".into(),
                priority: 0,
                value: 1.85,
            },
            SourceObservation {
                source_id: "backup_bond".into(),
                priority: 1,
                value: 2.10,
            },
        ];
        let out = reconcile_observations(
            ReconcileKey {
                dataset: DatasetId::Bond10,
                symbol: "cn10y",
                date: "2026-12-21",
                field: "yield_pct",
            },
            &obs,
            ToleranceSpec::default_for(DatasetId::Bond10),
            ConflictPolicy::Reject,
            "2026-12-21T15:30:00+08:00",
        );
        assert!(out.conflicted);
        assert_eq!(out.reason_code, R_MULTI_SOURCE_CONFLICT);
        assert_eq!(out.value, None, "Reject 策略下冲突不得输出数值或平均值");
        assert_eq!(out.chosen_source, None);
        let rec = out.conflict_record.expect("必须生成冲突记录");
        assert_eq!(rec.candidates.len(), 2);
        assert!((rec.max_diff - 0.25).abs() < 1e-9);
    }

    #[test]
    fn prefer_primary_policy_keeps_primary_without_averaging_and_alerts() {
        let obs = vec![
            SourceObservation {
                source_id: "danjuan".into(),
                priority: 2,
                value: 14.5,
            },
            SourceObservation {
                source_id: "csindex".into(),
                priority: 0,
                value: 12.0,
            },
        ];
        let out = reconcile_observations(
            ReconcileKey {
                dataset: DatasetId::IndexPe,
                symbol: "000300",
                date: "2026-12-21",
                field: "pe",
            },
            &obs,
            ToleranceSpec::default_for(DatasetId::IndexPe),
            ConflictPolicy::PreferPrimaryWithAlert,
            "2026-12-21T15:30:00+08:00",
        );
        assert!(out.conflicted);
        assert_eq!(out.reason_code, R_MULTI_SOURCE_CONFLICT_PRIMARY_USED);
        assert_eq!(out.chosen_source.as_deref(), Some("csindex"));
        assert_eq!(out.value, Some(12.0), "绝不平均为 13.25");
        assert!(out.conflict_record.is_some());
    }

    #[test]
    fn conflict_ledger_persists_deduplicates_and_reports_corrupt_file() {
        let dir = TempDir::new("ledger");
        assert_eq!(summarize_conflicts_at(&dir.0, 10).count, 0);

        let rec1 = ConflictRecord {
            recorded_at: "2026-12-21T15:30:00+08:00".into(),
            dataset: "IndexPe".into(),
            symbol: "000300".into(),
            date: "2026-12-21".into(),
            field: "pe".into(),
            reason_code: R_MULTI_SOURCE_CONFLICT.into(),
            policy: ConflictPolicy::Reject,
            max_diff: 1.2,
            abs_tol: 0.0,
            rel_tol: 0.01,
            chosen_source: None,
            candidates: vec![],
        };
        let mut rec1_updated = rec1.clone();
        rec1_updated.max_diff = 1.5;

        append_conflict_at(&dir.0, rec1).unwrap();
        append_conflict_at(&dir.0, rec1_updated).unwrap();
        let sum = summarize_conflicts_at(&dir.0, 10);
        assert_eq!(sum.count, 1, "同日同字段冲突应去重更新而非无限膨胀");
        assert!((sum.recent[0].max_diff - 1.5).abs() < 1e-9);
        assert!(sum.ledger_error.is_none());

        std::fs::write(ledger_path_at(&dir.0), b"{bad json").unwrap();
        let corrupt = summarize_conflicts_at(&dir.0, 10);
        assert_eq!(corrupt.count, 0);
        assert!(corrupt
            .ledger_error
            .as_deref()
            .is_some_and(|e| e.starts_with("CONFLICT_LEDGER_CORRUPT")));
    }
}
