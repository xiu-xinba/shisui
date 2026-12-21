//! P1.7a Pack 实际装配与命令契约。
//!
//! 只从当前行情快照/缓存校验后的数据装配 Pack；不把 Pack 自身当作刷新来源。
//! 必需数据缺失时 update_pack 失败且不切换 current；可选缺失写入 gaps。
//! 所有输出只含状态/来源/日期/原因，不含凭据、请求头或原始响应。

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::{Map, Value};

use crate::core::data::{
    self, Cached, DataOrigin, IndexPoint, MarketSnapshot, SourceStatus,
};
use crate::core::pack::{self, PackManifest};
use crate::core::store;

const CORE_INDICES: [(&str, &str); 4] = [
    ("sh000001", "000001"),
    ("sh000016", "000016"),
    ("sh000300", "000300"),
    ("sh000905", "000905"),
];

#[derive(Clone, Debug, Serialize)]
pub struct PackStatus {
    pub initialized: bool,
    pub current_valid: bool,
    pub pack_id: Option<String>,
    pub as_of: Option<String>,
    pub created_at: Option<String>,
    pub rows: u64,
    pub datasets: Vec<String>,
    pub files: usize,
    pub gaps: Vec<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PackHealthSource {
    pub key: String,
    pub label: String,
    pub status: String,
    pub origin: String,
    pub data_date: String,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct DbDatasetHealth {
    pub dataset: String,
    pub label: String,
    pub active_source: String,
    pub latest_date: Option<String>,
    pub degraded: bool,
    pub consecutive_failures: i64,
    pub last_error: Option<String>,
    pub circuit_open: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct QualityFailureItem {
    pub scope: String,
    pub target: String,
    pub reason_code: String,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct DataHealth {
    pub data_mode: String,
    pub pack_id: Option<String>,
    pub pack_as_of: Option<String>,
    pub sources: Vec<PackHealthSource>,
    pub gaps: Vec<String>,
    #[serde(default)]
    pub db_datasets: Vec<DbDatasetHealth>,
    #[serde(default)]
    pub raw_archive: crate::core::raw_archive::RawArchiveSummary,
    #[serde(default)]
    pub conflicts: crate::core::reconcile::ConflictSummary,
    #[serde(default)]
    pub quality_failures: Vec<QualityFailureItem>,
    #[serde(default)]
    pub pit_summary: crate::core::pit::PitAuditSummary,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etl_status: Option<crate::core::etl::EtlLastRunSummary>,
}

#[derive(Clone, Debug, Serialize)]
pub struct UpdatePackResult {
    pub ok: bool,
    pub pack_id: String,
    pub as_of: String,
    pub rows: u64,
    pub build_mode: String,
    pub gaps: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RollbackPackResult {
    pub ok: bool,
    pub pack_id: String,
    pub as_of: String,
}

/// 可注入的装配输入：生产入口填充真实行情，测试用 fixture。
pub struct PackAssemblyInput {
    pub snapshot: MarketSnapshot,
    pub index_series: Vec<(String, Cached<Vec<IndexPoint>>)>,
    pub etf_series: Vec<(String, Cached<Vec<IndexPoint>>)>,
    pub bond_series: Option<Cached<Vec<(String, f64)>>>,
    pub extra_gaps: Vec<String>,
}

fn source_status<'a>(snapshot: &'a MarketSnapshot, key: &str) -> Option<&'a SourceStatus> {
    snapshot.sources.iter().find(|s| s.key == key)
}

fn source_origin(snapshot: &MarketSnapshot, key: &str) -> Option<DataOrigin> {
    source_status(snapshot, key).and_then(|s| match s.origin.as_str() {
        "online" => Some(DataOrigin::Online),
        "cache" => Some(DataOrigin::Cache),
        "pack" => Some(DataOrigin::Pack),
        "sqlite" => Some(DataOrigin::Sqlite),
        _ => None,
    })
}

fn provider_id(points: &[IndexPoint]) -> String {
    points
        .last()
        .and_then(|p| p.provider.clone())
        .unwrap_or_else(|| "unknown".to_string())
}

fn fallback_reason(points: &[IndexPoint]) -> Option<String> {
    points.last().and_then(|p| p.fallback_reason.clone())
}

fn point_data(point: &IndexPoint) -> Map<String, Value> {
    let mut data = Map::new();
    data.insert("close".into(), Value::from(point.close));
    data.insert("volume".into(), Value::from(point.volume));
    if let Some(v) = point.open {
        data.insert("open".into(), Value::from(v));
    }
    if let Some(v) = point.high {
        data.insert("high".into(), Value::from(v));
    }
    if let Some(v) = point.low {
        data.insert("low".into(), Value::from(v));
    }
    if let Some(v) = point.change_pct {
        data.insert("change_pct".into(), Value::from(v));
    }
    if let Some(v) = point.amount_yi {
        data.insert("amount_yi".into(), Value::from(v));
    }
    data
}

fn index_rows(
    dataset: &str,
    symbol: &str,
    cached: &Cached<Vec<IndexPoint>>,
    as_of: &str,
) -> Vec<pack::PackRow> {
    let source = provider_id(&cached.value);
    cached
        .value
        .iter()
        .map(|point| pack::PackRow {
            dataset: dataset.to_string(),
            symbol: symbol.to_string(),
            date: point.date.clone(),
            source: source.clone(),
            as_of: as_of.to_string(),
            stale: cached.stale,
            reason: if cached.stale {
                Some("CACHE_FALLBACK".to_string())
            } else {
                None
            },
            data: point_data(point),
        })
        .collect()
}

fn index_file(
    dataset: &str,
    symbol: &str,
    cached: &Cached<Vec<IndexPoint>>,
    as_of: &str,
) -> pack::PackFileInput {
    let source = provider_id(&cached.value);
    pack::PackFileInput {
        dataset: dataset.to_string(),
        symbol: symbol.to_string(),
        source,
        provider: cached.value.last().and_then(|p| p.provider.clone()),
        fallback_reason: fallback_reason(&cached.value),
        conflict_checked: false,
        rows: index_rows(dataset, symbol, cached, as_of),
    }
}

fn breadth_source_id(source: &str) -> &'static str {
    if source.contains("乐咕") {
        "legu"
    } else {
        "eastmoney"
    }
}

fn index_missing(code: &str, detail: &str) -> String {
    format!("PACK_REQUIRED_INDEX_MISSING：{code}（{detail}）")
}

fn normalize_row_date(raw: &str) -> Result<String, String> {
    let value = raw.trim();
    let date = chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .or_else(|_| chrono::NaiveDate::parse_from_str(value, "%Y%m%d"))
        .map_err(|_| format!("PACK_INVALID_DATE：{value:?}"))?;
    Ok(date.format("%Y-%m-%d").to_string())
}

/// Bond10 按日期归并；同日不同值视为冲突，整段不可用（与在线 bond_display 一致）。
fn bond_series_by_date(
    series: &[(String, f64)],
) -> Result<(BTreeMap<String, f64>, Vec<String>), String> {
    let mut by_date: BTreeMap<String, f64> = BTreeMap::new();
    let mut conflicts = BTreeSet::new();
    for (date, value) in series {
        let date = normalize_row_date(date)?;
        if !value.is_finite() || *value <= 0.0 || *value > crate::core::valuation::YIELD_MAX {
            conflicts.insert(date);
            continue;
        }
        match by_date.get(&date) {
            Some(previous) if (*previous - *value).abs() < 1e-9 => {}
            Some(_) => {
                conflicts.insert(date);
            }
            None => {
                by_date.insert(date, *value);
            }
        }
    }
    for bad_date in &conflicts {
        by_date.remove(bad_date);
    }
    Ok((by_date, conflicts.into_iter().collect()))
}

/// 纯装配：必需四项核心指数 + 现有 ETF/Bond/Breadth/Margin；缺失只写 gaps。
pub fn assemble_pack_spec(input: PackAssemblyInput) -> Result<pack::PackBuildSpec, String> {
    let as_of = input.snapshot.core_date.clone();
    if as_of.is_empty() {
        return Err("REQUIRED_DATA_UNAVAILABLE：核心行情日为空，拒绝生成 Pack".to_string());
    }
    let mut series: BTreeMap<&str, &Cached<Vec<IndexPoint>>> = BTreeMap::new();
    for (symbol, cached) in &input.index_series {
        series.insert(symbol.as_str(), cached);
    }
    let mut files = Vec::new();
    let mut gaps = input.extra_gaps;
    for (symbol, code) in CORE_INDICES {
        let Some(cached) = series.get(symbol) else {
            return Err(index_missing(code, "缺少日线"));
        };
        if cached.origin == DataOrigin::Pack {
            return Err(index_missing(code, "本地 Pack 不能作为刷新来源"));
        }
        if cached.value.is_empty() {
            return Err(index_missing(code, "日线为空"));
        }
        files.push(index_file("IndexDaily", symbol, cached, &as_of));
    }

    let mut etf_codes = BTreeSet::new();
    for (code, cached) in &input.etf_series {
        if !etf_codes.insert(code.clone()) {
            continue;
        }
        if cached.origin == DataOrigin::Pack {
            gaps.push(format!("EtfDaily：{code} 本地 Pack 不可作为刷新来源"));
            continue;
        }
        if cached.value.is_empty() {
            gaps.push(format!("EtfDaily：{code} 日线为空"));
            continue;
        }
        files.push(index_file("EtfDaily", code, cached, &as_of));
    }
    if etf_codes.is_empty() {
        gaps.push("EtfDaily：当前无持仓 ETF".to_string());
    }

    match input.bond_series {
        Some(cached) if cached.origin != DataOrigin::Pack && !cached.value.is_empty() => {
            let (by_date, conflicts) = bond_series_by_date(&cached.value)?;
            if !conflicts.is_empty() {
                gaps.push(format!(
                    "Bond10：同日冲突值（{}），整段不写入 Pack",
                    conflicts.join("、")
                ));
            } else {
                let rows = by_date
                    .into_iter()
                    .map(|(date, value)| {
                        let mut data = Map::new();
                        data.insert("yield".into(), Value::from(value));
                        Ok(pack::PackRow {
                            dataset: "Bond10".into(),
                            symbol: "10y".into(),
                            date,
                            source: "eastmoney".into(),
                            as_of: as_of.clone(),
                            stale: cached.stale,
                            reason: if cached.stale {
                                Some("CACHE_FALLBACK".into())
                            } else {
                                None
                            },
                            data,
                        })
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                files.push(pack::PackFileInput {
                    dataset: "Bond10".into(),
                    symbol: "10y".into(),
                    source: "eastmoney".into(),
                    provider: Some("eastmoney".into()),
                    fallback_reason: None,
                    // 进入此分支的前提是 bond_series_by_date 无同日冲突。
                    conflict_checked: true,
                    rows,
                });
            }
        }
        _ => gaps.push("Bond10：数据缺失".to_string()),
    }

    let breadth_status = source_status(&input.snapshot, "breadth");
    if input.snapshot.breadth_missing {
        gaps.push(format!(
            "Breadth：{}",
            input
                .snapshot
                .breadth_reason
                .as_str()
                .if_empty("BREADTH_UNAVAILABLE")
        ));
    } else if breadth_status.map(|s| s.origin.as_str()) == Some("pack") {
        gaps.push("Breadth：本地 Pack 不可作为刷新来源".to_string());
    } else {
        let source = breadth_status.map(|s| s.source.as_str()).unwrap_or("");
        let stale = input.snapshot.breadth_stale
            || breadth_status.map(|s| s.origin.as_str()) == Some("cache");
        let mut data = Map::new();
        data.insert("adv".into(), Value::from(input.snapshot.adv));
        data.insert("dec".into(), Value::from(input.snapshot.dec));
        data.insert("flat".into(), Value::from(input.snapshot.flat));
        files.push(pack::PackFileInput {
            dataset: "Breadth".into(),
            symbol: "cn".into(),
            source: breadth_source_id(source).into(),
            provider: Some(breadth_source_id(source).into()),
            fallback_reason: None,
            conflict_checked: false,
            rows: vec![pack::PackRow {
                dataset: "Breadth".into(),
                symbol: "cn".into(),
                date: input.snapshot.breadth_date.clone(),
                source: breadth_source_id(source).into(),
                as_of: as_of.clone(),
                stale,
                reason: if stale {
                    Some(if input.snapshot.breadth_stale {
                        "BREADTH_STALE".into()
                    } else {
                        "CACHE_FALLBACK".into()
                    })
                } else {
                    None
                },
                data,
            }],
        });
    }

    let margin_status = source_status(&input.snapshot, "margin");
    match &input.snapshot.margin {
        Some(margin) if margin_status.map(|s| s.origin.as_str()) != Some("pack") => {
            if margin.as_of.trim().is_empty() {
                gaps.push("Margin：缺少有效日期，不写入 Pack".to_string());
            } else {
                let norm_margin_date = normalize_row_date(&margin.as_of)?;
                let mut data = serde_json::to_value(margin)
                    .ok()
                    .and_then(|v| v.as_object().cloned())
                    .unwrap_or_default();
                data.insert("as_of".into(), Value::from(norm_margin_date.clone()));
                let stale = margin_status.map(|s| s.stale).unwrap_or(false);
                files.push(pack::PackFileInput {
                    dataset: "Margin".into(),
                    symbol: "cn".into(),
                    source: "eastmoney".into(),
                    provider: Some("eastmoney".into()),
                    fallback_reason: None,
                    conflict_checked: false,
                    rows: vec![pack::PackRow {
                        dataset: "Margin".into(),
                        symbol: "cn".into(),
                        date: norm_margin_date,
                        source: "eastmoney".into(),
                        as_of: as_of.clone(),
                        stale,
                        reason: if stale {
                            Some("CACHE_FALLBACK".into())
                        } else {
                            None
                        },
                        data,
                    }],
                });
            }
        }
        Some(_) => gaps.push("Margin：本地 Pack 不可作为刷新来源".to_string()),
        None => gaps.push("Margin：数据缺失".to_string()),
    }

    Ok(pack::PackBuildSpec {
        as_of,
        scope: "market".into(),
        parent: None,
        files,
        gaps,
    })
}

trait IfEmpty {
    fn if_empty<'a>(&'a self, fallback: &'a str) -> &'a str;
}

impl IfEmpty for str {
    fn if_empty<'a>(&'a self, fallback: &'a str) -> &'a str {
        if self.is_empty() {
            fallback
        } else {
            self
        }
    }
}

/// 注入式更新：纯装配 + P1.5 build/校验/切换/保留。
pub fn update_pack_with_input(
    data_dir: &std::path::Path,
    input: PackAssemblyInput,
) -> Result<UpdatePackResult, String> {
    let spec = assemble_pack_spec(input)?;
    let manifest = pack::build_pack(data_dir, &spec)
        .map_err(|e| format!("PACK_BUILD_FAILED：{e}"))?;
    Ok(UpdatePackResult {
        ok: true,
        pack_id: manifest.pack_id.clone(),
        as_of: manifest.as_of.clone(),
        rows: manifest.quality.rows,
        build_mode: manifest.quality.build_mode.clone(),
        gaps: manifest.quality.gaps.clone(),
    })
}

pub fn get_pack_status_at(data_dir: &std::path::Path) -> PackStatus {
    let initialized = data_dir.join("pack").join("current.json").is_file();
    match pack::load_current(data_dir) {
        Ok(loaded) => PackStatus {
            initialized: true,
            current_valid: true,
            pack_id: Some(loaded.manifest.pack_id),
            as_of: Some(loaded.manifest.as_of),
            created_at: Some(loaded.manifest.created_at),
            rows: loaded.manifest.quality.rows,
            datasets: loaded.manifest.quality.datasets,
            files: loaded.manifest.files.len(),
            gaps: loaded.manifest.quality.gaps,
            error: None,
        },
        Err(e) => PackStatus {
            initialized,
            current_valid: false,
            pack_id: None,
            as_of: None,
            created_at: None,
            rows: 0,
            datasets: Vec::new(),
            files: 0,
            gaps: Vec::new(),
            error: Some(if initialized {
                format!("PACK_INVALID：{e}")
            } else {
                "PACK_NOT_INITIALIZED".to_string()
            }),
        },
    }
}

pub fn get_pack_status() -> Result<PackStatus, String> {
    Ok(get_pack_status_at(&store::data_dir()))
}

pub fn health_from_snapshot(
    snapshot: &MarketSnapshot,
    manifest: Option<&PackManifest>,
) -> DataHealth {
    let mut gaps: BTreeSet<String> = snapshot
        .sources
        .iter()
        .filter(|s| s.status == "missing" && !s.reason.is_empty())
        .map(|s| format!("{}：{}", s.label, s.reason))
        .collect();
    if let Some(m) = manifest {
        gaps.extend(m.quality.gaps.iter().cloned());
    }
    DataHealth {
        data_mode: snapshot.data_mode.clone(),
        pack_id: snapshot.pack_id.clone(),
        pack_as_of: snapshot.pack_as_of.clone(),
        sources: snapshot
            .sources
            .iter()
            .map(|s| PackHealthSource {
                key: s.key.clone(),
                label: s.label.clone(),
                status: s.status.clone(),
                origin: s.origin.clone(),
                data_date: s.data_date.clone(),
                reason: s.reason.clone(),
            })
            .collect(),
        gaps: gaps.into_iter().collect(),
        db_datasets: Vec::new(),
        raw_archive: crate::core::raw_archive::RawArchiveSummary::default(),
        conflicts: crate::core::reconcile::ConflictSummary::default(),
        quality_failures: Vec::new(),
        pit_summary: crate::core::pit::PitAuditSummary::default(),
        etl_status: None,
    }
}

fn db_datasets_health_at(data_dir: &std::path::Path) -> Vec<DbDatasetHealth> {
    use crate::core::source_registry::{sources_for, DatasetId, SourceRouter};
    let watermarks = crate::core::db::ShisuiDb::open_at(data_dir)
        .and_then(|db| db.list_watermarks())
        .unwrap_or_default();
    let router = SourceRouter::global();
    DatasetId::all()
        .iter()
        .filter(|d| **d != DatasetId::Quotes)
        .map(|&ds| {
            let key = ds.as_str();
            let matching: Vec<_> = watermarks.iter().filter(|w| w.dataset == key).collect();
            let latest_date = matching
                .iter()
                .filter_map(|w| w.last_trade_date.as_ref())
                .max()
                .cloned();
            let latest_sync = matching.iter().max_by_key(|w| w.last_sync_at.as_deref());
            let default_src = sources_for(ds)
                .first()
                .map(|s| s.id.to_string())
                .unwrap_or_else(|| "—".to_string());
            let active_source = latest_sync
                .and_then(|w| w.active_source.clone())
                .unwrap_or(default_src);
            let consecutive_failures = matching
                .iter()
                .map(|w| w.consecutive_failures)
                .max()
                .unwrap_or(0);
            let last_error = matching
                .iter()
                .filter_map(|w| w.last_error.clone())
                .next();
            let circuit_open = sources_for(ds)
                .first()
                .is_some_and(|s| router.is_source_open(ds, s.id));
            let degraded = active_source == "sqlite_local"
                || active_source.starts_with("pack:")
                || circuit_open
                || consecutive_failures > 0;
            DbDatasetHealth {
                dataset: key.to_string(),
                label: ds.label().to_string(),
                active_source,
                latest_date,
                degraded,
                consecutive_failures,
                last_error,
                circuit_open,
            }
        })
        .collect()
}

/// A-14：按指定数据目录补齐数据健康全矩阵（本地库水位、raw 归档、冲突台账、质量失败、PIT 审计与增量 ETL 状态）。
pub fn enrich_data_health_at(
    health: &mut DataHealth,
    data_dir: &std::path::Path,
    pack_status: Option<&PackStatus>,
) {
    health.db_datasets = db_datasets_health_at(data_dir);
    health.raw_archive = crate::core::raw_archive::summarize_at(&data_dir.join("raw"));
    health.conflicts = crate::core::reconcile::summarize_conflicts_at(data_dir, 10);
    health.pit_summary = crate::core::pit::pit_audit_summary_at(data_dir);
    health.etl_status = crate::core::etl::load_last_run_at(data_dir);

    let mut failures = Vec::new();
    if let Some(ps) = pack_status {
        if ps.initialized && !ps.current_valid {
            failures.push(QualityFailureItem {
                scope: "pack".to_string(),
                target: "current.json".to_string(),
                reason_code: "PACK_INVALID".to_string(),
                detail: ps.error.clone().unwrap_or_else(|| "Pack 校验失败".to_string()),
            });
        }
    }
    for src in &health.sources {
        if src.status == "missing" || src.status == "stale" {
            failures.push(QualityFailureItem {
                scope: "source".to_string(),
                target: src.label.clone(),
                reason_code: if src.status == "missing" {
                    "SOURCE_MISSING".to_string()
                } else {
                    "SOURCE_STALE".to_string()
                },
                detail: if src.reason.is_empty() {
                    format!("status={}", src.status)
                } else {
                    src.reason.clone()
                },
            });
        }
    }
    for ds in &health.db_datasets {
        if ds.circuit_open || ds.consecutive_failures > 0 || ds.degraded {
            failures.push(QualityFailureItem {
                scope: "db_dataset".to_string(),
                target: ds.label.clone(),
                reason_code: if ds.circuit_open {
                    "CIRCUIT_OPEN".to_string()
                } else {
                    "SOURCE_DEGRADED".to_string()
                },
                detail: ds.last_error.clone().unwrap_or_else(|| {
                    format!(
                        "active={} failures={}",
                        ds.active_source, ds.consecutive_failures
                    )
                }),
            });
        }
    }
    if health.raw_archive.orphan_bins > 0 || health.raw_archive.orphan_metas > 0 {
        failures.push(QualityFailureItem {
            scope: "raw_archive".to_string(),
            target: "raw".to_string(),
            reason_code: "RAW_ARCHIVE_ORPHAN_PAIR".to_string(),
            detail: format!(
                "孤儿文件：bin {} / meta {}",
                health.raw_archive.orphan_bins, health.raw_archive.orphan_metas
            ),
        });
    }
    if let Some(err) = &health.conflicts.ledger_error {
        failures.push(QualityFailureItem {
            scope: "reconcile".to_string(),
            target: crate::core::reconcile::CONFLICT_LEDGER_FILE.to_string(),
            reason_code: "CONFLICT_LEDGER_ERROR".to_string(),
            detail: err.clone(),
        });
    } else if health.conflicts.count > 0 {
        failures.push(QualityFailureItem {
            scope: "reconcile".to_string(),
            target: "conflict_ledger".to_string(),
            reason_code: "MULTI_SOURCE_CONFLICT".to_string(),
            detail: format!("记录 {} 条多源超容差冲突（绝不平均）", health.conflicts.count),
        });
    }
    health.quality_failures = failures;
}

fn get_data_health_blocking() -> Result<DataHealth, String> {
    let data_dir = store::data_dir();
    let snapshot = data::fetch_market(false)
        .map_err(|e| format!("REQUIRED_DATA_UNAVAILABLE：{e:#}"))?;
    let manifest = pack::load_current(&data_dir).ok();
    let pack_status = get_pack_status_at(&data_dir);
    let mut health = health_from_snapshot(&snapshot, manifest.as_ref().map(|p| &p.manifest));
    enrich_data_health_at(&mut health, &data_dir, Some(&pack_status));
    Ok(health)
}

pub(crate) fn import_pack_to_db_at(
    data_dir: &std::path::Path,
    pack_dir: Option<String>,
) -> Result<crate::core::db::PackImportReport, String> {
    let target = match pack_dir.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let p = std::path::Path::new(raw);
            if store::is_disallowed_local_path(p, Some(raw)) {
                return Err("PACK_DIR_DISALLOWED：拒绝访问网络共享或设备路径（UNC）".to_string());
            }
            if !store::is_same_or_inside_dir(p, data_dir) {
                return Err("PACK_DIR_OUTSIDE_DATA_DIR：pack_dir 必须位于当前数据目录内".to_string());
            }
            let buf = p.to_path_buf();
            if buf.exists() {
                let canon_target = std::fs::canonicalize(&buf)
                    .map_err(|e| format!("PACK_DIR_MISSING：{e}"))?;
                if store::is_disallowed_local_path(&canon_target, None) {
                    return Err("PACK_DIR_DISALLOWED：拒绝访问网络共享或设备路径（UNC）".to_string());
                }
                let canon_data = std::fs::canonicalize(data_dir)
                    .map_err(|e| format!("数据目录不可访问：{e}"))?;
                if !canon_target.starts_with(&canon_data) {
                    return Err("PACK_DIR_OUTSIDE_DATA_DIR：pack_dir 解析后超出当前数据目录".to_string());
                }
                canon_target
            } else {
                buf
            }
        }
        None => data_dir.join("pack"),
    };
    let mut db = crate::core::db::ShisuiDb::open_at(data_dir)?;
    crate::core::db::import_pack_to_db(&target, &mut db)
}

pub fn import_pack_to_db(pack_dir: Option<String>) -> Result<crate::core::db::PackImportReport, String> {
    let data_dir = store::data_dir();
    import_pack_to_db_at(&data_dir, pack_dir)
}

pub async fn get_data_health() -> Result<DataHealth, String> {
    tokio::task::spawn_blocking(get_data_health_blocking)
        .await
        .map_err(|e| format!("DATA_HEALTH_THREAD_FAILED：{e}"))?
}

pub fn rollback_pack_at(data_dir: &std::path::Path) -> Result<RollbackPackResult, String> {
    let manifest = pack::rollback(data_dir).map_err(|e| {
        if e.contains("没有可回滚") {
            format!("NO_ROLLBACK_PACK：{e}")
        } else {
            format!("ROLLBACK_FAILED：{e}")
        }
    })?;
    Ok(RollbackPackResult {
        ok: true,
        pack_id: manifest.pack_id,
        as_of: manifest.as_of,
    })
}

pub fn rollback_pack() -> Result<RollbackPackResult, String> {
    rollback_pack_at(&store::data_dir())
}

fn is_etf_code(code: &str) -> bool {
    let digits: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
    digits.starts_with("51")
        || digits.starts_with("15")
        || digits.starts_with("56")
        || digits.starts_with("58")
}

fn update_pack_blocking() -> Result<UpdatePackResult, String> {
    let snapshot = data::fetch_market(true)
        .map_err(|e| format!("REQUIRED_DATA_UNAVAILABLE：{e:#}"))?;
    if snapshot.core_date.is_empty() {
        return Err("REQUIRED_DATA_UNAVAILABLE：核心行情日为空".to_string());
    }
    if source_origin(&snapshot, "kline_sh000300_2500") == Some(DataOrigin::Pack) {
        return Err("REQUIRED_DATA_UNAVAILABLE：沪深300 来自本地 Pack，不能作为刷新来源".to_string());
    }
    let mut index_series = Vec::new();
    for (symbol, code) in CORE_INDICES {
        let cached = data::sina_kline_with(symbol, 2500, false)
            .map_err(|e| index_missing(code, &format!("{e:#}")))?;
        if cached.origin == DataOrigin::Pack {
            return Err(index_missing(code, "本地 Pack 不能作为刷新来源"));
        }
        if cached.value.is_empty() {
            return Err(index_missing(code, "日线为空"));
        }
        index_series.push((symbol.to_string(), cached));
    }

    let bond_series = data::bond10_series_with(false)
        .ok()
        .filter(|c| c.origin != DataOrigin::Pack && !c.value.is_empty());

    let mut etf_series = Vec::new();
    let mut extra_gaps = Vec::new();
    let holdings = store::load_holdings()
        .map_err(|e| format!("PACK_HOLDINGS_UNAVAILABLE：{e:#}"))?;
    let mut seen = BTreeSet::new();
    for holding in holdings {
        let code = holding.code.trim();
        if !is_etf_code(code) || !seen.insert(code.to_string()) {
            continue;
        }
        let Some(symbol) = store::sina_symbol(code) else {
            extra_gaps.push(format!("EtfDaily：{code} 代码无效"));
            continue;
        };
        match data::sina_kline_with(&symbol, 250, false) {
            Ok(cached) if cached.origin != DataOrigin::Pack && !cached.value.is_empty() => {
                etf_series.push((code.to_string(), cached));
            }
            Ok(_) => extra_gaps.push(format!("EtfDaily：{code} 无可用日线")),
            Err(e) => extra_gaps.push(format!("EtfDaily：{code} 拉取失败：{e:#}")),
        }
    }

    update_pack_with_input(
        &store::data_dir(),
        PackAssemblyInput {
            snapshot,
            index_series,
            etf_series,
            bond_series,
            extra_gaps,
        },
    )
}

pub async fn update_pack() -> Result<UpdatePackResult, String> {
    tokio::task::spawn_blocking(update_pack_blocking)
        .await
        .map_err(|e| format!("PACK_BUILD_THREAD_FAILED：{e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::data::{IndexPoint, MarginInfo};

    fn scratch(tag: &str) -> std::path::PathBuf {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("pack-cmd-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn source(key: &str, label: &str, source: &str) -> SourceStatus {
        SourceStatus {
            key: key.into(),
            label: label.into(),
            data_date: "2026-11-27".into(),
            cache_date: None,
            stale: false,
            source: source.into(),
            reason: "OK".into(),
            status: "available".into(),
            origin: "online".into(),
        }
    }

    fn snapshot() -> MarketSnapshot {
        MarketSnapshot {
            core_date: "2026-11-27".into(),
            trade_date: "2026-11-27".into(),
            data_mode: "online".into(),
            breadth_date: "2026-11-27".into(),
            adv: 3000,
            dec: 1000,
            flat: 100,
            breadth_missing: false,
            breadth_stale: false,
            margin: Some(MarginInfo {
                rzye_yi: Some(20_000.0),
                pct_float: Some(2.5),
                chg20: Some(0.01),
                net_buy_10d_yi: Some(1.0),
                as_of: "2026-11-27".into(),
                missing_fields: vec![],
            }),
            sources: vec![
                source("kline_sh000300_2500", "沪深300日线", "中证/CSIndex"),
                source("breadth", "涨跌家数", "东财"),
                source("margin", "两融余额", "东方财富"),
            ],
            ..Default::default()
        }
    }

    fn cached_points(dates: &[&str], close: f64, provider: &str) -> Cached<Vec<IndexPoint>> {
        let mut points: Vec<IndexPoint> = dates
            .iter()
            .map(|date| IndexPoint {
                date: (*date).into(),
                close,
                volume: 100.0,
                ..Default::default()
            })
            .collect();
        if let Some(last) = points.last_mut() {
            last.provider = Some(provider.into());
        }
        Cached {
            value: points,
            stale: false,
            cache_date: None,
            origin: DataOrigin::Online,
            active_source: None,
        }
    }

    fn input() -> PackAssemblyInput {
        let index_series = CORE_INDICES
            .iter()
            .map(|(symbol, _)| {
                (
                    symbol.to_string(),
                    cached_points(&["2026-11-26", "2026-11-27"], 4000.0, "csindex"),
                )
            })
            .collect();
        let etf_series = vec![(
            "510300".to_string(),
            cached_points(&["2026-11-26", "2026-11-27"], 4.0, "sina"),
        )];
        let bond_series = Some(Cached {
            value: vec![
                ("20261126".into(), 1.59),
                ("20261127".into(), 1.60),
            ],
            stale: false,
            cache_date: None,
            origin: DataOrigin::Online,
            active_source: None,
        });
        PackAssemblyInput {
            snapshot: snapshot(),
            index_series,
            etf_series,
            bond_series,
            extra_gaps: vec![],
        }
    }

    #[test]
    fn update_builds_core_etf_bond_breadth_margin_pack_and_status() {
        let data = scratch("build");
        let result = update_pack_with_input(&data, input()).expect("update");
        assert!(result.ok);
        assert!(result.pack_id.starts_with("pack-"));
        assert_eq!(result.as_of, "2026-11-27");
        assert_eq!(result.build_mode, "full_rebuild");
        assert!(result.rows >= 13);

        let status = get_pack_status_at(&data);
        assert!(status.initialized && status.current_valid);
        assert_eq!(status.pack_id.as_deref(), Some(result.pack_id.as_str()));
        assert_eq!(status.as_of.as_deref(), Some("2026-11-27"));
        assert!(status.files >= 7);
        assert!(status.datasets.iter().any(|d| d == "IndexDaily"));
        assert!(status.datasets.iter().any(|d| d == "EtfDaily"));
        assert!(status.error.is_none());

        let loaded = pack::load_current(&data).unwrap();
        for code in ["sh000001", "sh000016", "sh000300", "sh000905"] {
            assert!(loaded
                .manifest
                .files
                .iter()
                .any(|f| f.dataset == "IndexDaily" && f.symbol == code));
        }
        assert!(loaded.manifest.sources.iter().any(|s| s.id == "csindex"));
        assert!(loaded.manifest.sources.iter().any(|s| s.id == "eastmoney"));
        let health = health_from_snapshot(&loaded_health_snapshot(&data), Some(&loaded.manifest));
        assert_eq!(health.data_mode, "online");
        assert!(health.sources.iter().any(|s| s.origin == "online"));
    }

    #[test]
    fn bond_same_day_conflict_is_order_independent_and_not_packed() {
        let conflict = |reverse: bool| {
            let mut values = vec![
                ("2026-11-27".to_string(), 1.60),
                ("2026-11-27".to_string(), 1.70),
            ];
            if reverse {
                values.reverse();
            }
            let mut input = input();
            input.bond_series = Some(Cached {
                value: values,
                stale: false,
                cache_date: None,
                origin: DataOrigin::Online,
                active_source: None,
            });
            input
        };
        let normal = assemble_pack_spec(conflict(false)).unwrap();
        let reversed = assemble_pack_spec(conflict(true)).unwrap();
        assert!(
            !normal.files.iter().any(|f| f.dataset == "Bond10"),
            "冲突时整段 Bond10 不得写入 Pack"
        );
        assert!(!reversed.files.iter().any(|f| f.dataset == "Bond10"));
        assert_eq!(normal.gaps, reversed.gaps, "正序/反序 gaps 必须一致");
        assert!(normal.gaps.iter().any(|g| g.contains("同日冲突")));

        let data = scratch("bond-conflict");
        let result = update_pack_with_input(&data, conflict(false)).unwrap();
        assert!(result.gaps.iter().any(|g| g.contains("同日冲突")));
        let loaded = pack::load_current(&data).unwrap();
        assert!(!loaded
            .manifest
            .files
            .iter()
            .any(|f| f.dataset == "Bond10"));
        assert!(crate::core::data::pack_bond_for_test(&loaded).is_none());
    }

    #[test]
    fn bond_same_day_equal_values_are_deduplicated_without_conflict() {
        let mut input = input();
        input.bond_series = Some(Cached {
            value: vec![
                ("2026-11-27".to_string(), 1.60),
                ("2026-11-27".to_string(), 1.60),
            ],
            stale: false,
            cache_date: None,
            origin: DataOrigin::Online,
            active_source: None,
        });
        let spec = assemble_pack_spec(input).unwrap();
        let bond = spec
            .files
            .iter()
            .find(|f| f.dataset == "Bond10")
            .expect("同值重复不应误报冲突");
        assert_eq!(bond.rows.len(), 1);
        assert!(!spec.gaps.iter().any(|g| g.contains("同日冲突")));
    }

    fn loaded_health_snapshot(_data: &std::path::Path) -> MarketSnapshot {
        snapshot()
    }

    #[test]
    fn no_holdings_etf_pack_keeps_gap_without_fake_file() {
        let data = scratch("no-etf");
        let mut input = input();
        input.etf_series.clear();
        let result = update_pack_with_input(&data, input).expect("无 ETF 也应生成 Pack");
        assert!(result.gaps.iter().any(|g| g.contains("当前无持仓 ETF")));
        let loaded = pack::load_current(&data).unwrap();
        assert!(!loaded.manifest.files.iter().any(|f| f.dataset == "EtfDaily"));
    }

    #[test]
    fn optional_missing_writes_gaps_and_does_not_fake_rows() {
        let data = scratch("optional-missing");
        let mut input = input();
        input.snapshot.breadth_missing = true;
        input.snapshot.breadth_reason = "BREADTH_UNAVAILABLE".into();
        input.snapshot.margin = None;
        input.bond_series = None;
        let result = update_pack_with_input(&data, input).expect("可选缺失不阻断");
        assert!(result.gaps.iter().any(|g| g.contains("Breadth")));
        assert!(result.gaps.iter().any(|g| g.contains("Bond10")));
        assert!(result.gaps.iter().any(|g| g.contains("Margin")));
        let loaded = pack::load_current(&data).unwrap();
        assert!(!loaded.manifest.files.iter().any(|f| f.dataset == "Breadth"));
        assert!(!loaded.manifest.files.iter().any(|f| f.dataset == "Margin"));
        assert!(!loaded.manifest.files.iter().any(|f| f.dataset == "Bond10"));
    }

    #[test]
    fn required_missing_fails_without_switching_current() {
        let data = scratch("required-missing");
        update_pack_with_input(&data, input()).expect("先建立有效 current");
        let before = std::fs::read(data.join("pack/current.json")).unwrap();
        let mut bad = input();
        bad.index_series.retain(|(symbol, _)| symbol != "sh000300");
        let before_status = get_pack_status_at(&data);
        let err = update_pack_with_input(&data, bad).unwrap_err();
        assert!(err.contains("PACK_REQUIRED_INDEX_MISSING"), "{err}");
        assert_eq!(std::fs::read(data.join("pack/current.json")).unwrap(), before);
        assert_eq!(get_pack_status_at(&data).pack_id, before_status.pack_id);
    }

    #[test]
    fn pack_origin_core_data_is_not_used_as_refresh_source() {
        let data = scratch("pack-origin");
        let mut bad = input();
        if let Some((_, cached)) = bad.index_series.iter_mut().find(|(s, _)| s == "sh000300") {
            cached.origin = DataOrigin::Pack;
        }
        let err = update_pack_with_input(&data, bad).unwrap_err();
        assert!(err.contains("PACK_REQUIRED_INDEX_MISSING"), "{err}");
        assert!(!data.join("pack/current.json").is_file());
    }

    #[test]
    fn rollback_and_status_contract_work() {
        let data = scratch("rollback");
        let first = update_pack_with_input(&data, input()).unwrap();
        let second = update_pack_with_input(&data, input()).unwrap();
        assert_ne!(first.pack_id, second.pack_id);
        assert_eq!(get_pack_status_at(&data).pack_id.as_deref(), Some(second.pack_id.as_str()));
        let rolled = rollback_pack_at(&data).expect("应回滚到上一个有效 Pack");
        assert!(rolled.ok);
        assert_eq!(rolled.pack_id, first.pack_id);
        assert_eq!(get_pack_status_at(&data).pack_id.as_deref(), Some(first.pack_id.as_str()));
    }

    #[test]
    fn missing_pack_status_is_explicit_and_initialized_false() {
        let data = scratch("empty");
        let status = get_pack_status_at(&data);
        assert!(!status.initialized);
        assert!(!status.current_valid);
        assert_eq!(status.error.as_deref(), Some("PACK_NOT_INITIALIZED"));
    }

    #[test]
    fn import_pack_to_db_rejects_unc_and_external_paths() {
        let data = scratch("pack-import-guard");
        let outside = scratch("pack-import-outside");
        let unc_err = import_pack_to_db_at(&data, Some(r"\\attacker.invalid\share\pack".to_string()))
            .expect_err("UNC path must be rejected before filesystem access");
        assert!(unc_err.contains("PACK_DIR_DISALLOWED"), "{unc_err}");

        let ext_err = import_pack_to_db_at(&data, Some(outside.to_string_lossy().to_string()))
            .expect_err("external pack_dir outside data_dir must be rejected");
        assert!(ext_err.contains("PACK_DIR_OUTSIDE_DATA_DIR"), "{ext_err}");

        // 默认 None 应指向 data_dir/pack 并安全报缺失而非越界错误
        let none_err = import_pack_to_db_at(&data, None).expect_err("missing default pack dir");
        assert!(!none_err.contains("PACK_DIR_OUTSIDE_DATA_DIR"), "{none_err}");
    }

    #[test]
    fn margin_with_empty_as_of_is_skipped_as_gap() {
        let mut inp = input();
        if let Some(m) = inp.snapshot.margin.as_mut() {
            m.as_of = "   ".into();
        }
        let spec = assemble_pack_spec(inp).expect("empty margin.as_of should not abort pack");
        assert!(
            !spec.files.iter().any(|f| f.dataset == "Margin"),
            "缺少有效日期的两融数据不得伪造日期写入 Pack"
        );
        assert!(
            spec.gaps.iter().any(|g| g.contains("Margin")),
            "应显式记录 Margin 缺口：{:?}",
            spec.gaps
        );
    }

    #[test]
    fn enrich_data_health_populates_raw_conflicts_quality_failures_pit_and_etl() {
        let data = scratch("health-matrix");
        let now = chrono::Local::now();
        crate::core::raw_archive::archive_bytes_at(
            &data.join("raw"),
            now,
            "csindex",
            "IndexPe",
            "https://example.invalid/pe",
            "application/json",
            b"{}",
        )
        .unwrap();
        let orphan_dir = data.join("raw").join("sina").join("IndexDaily").join("2026-12-21");
        std::fs::create_dir_all(&orphan_dir).unwrap();
        std::fs::write(orphan_dir.join("broken.bin"), b"x").unwrap();

        crate::core::reconcile::append_conflict_at(
            &data,
            crate::core::reconcile::ConflictRecord {
                recorded_at: "2026-12-21T15:30:00+08:00".into(),
                dataset: "IndexPe".into(),
                symbol: "000300".into(),
                date: "2026-12-21".into(),
                field: "pe".into(),
                reason_code: crate::core::reconcile::R_MULTI_SOURCE_CONFLICT.into(),
                policy: crate::core::reconcile::ConflictPolicy::Reject,
                max_diff: 0.8,
                abs_tol: 0.0,
                rel_tol: 0.01,
                chosen_source: None,
                candidates: vec![],
            },
        )
        .unwrap();

        crate::core::etl::run_incremental_etl_at(
            &data,
            &crate::core::etl::IncrementalEtlOptions {
                eval_date: Some("2026-12-21".into()),
                dry_run: true,
                force: false,
                after_close: Some(true),
            },
        )
        .unwrap();

        let snap = input().snapshot;
        let mut health = health_from_snapshot(&snap, None);
        let ps = get_pack_status_at(&data);
        enrich_data_health_at(&mut health, &data, Some(&ps));

        assert!(health.raw_archive.exists);
        assert_eq!(health.raw_archive.file_pairs, 1);
        assert_eq!(health.raw_archive.orphan_bins, 1);
        assert_eq!(health.conflicts.count, 1);
        assert_eq!(
            health.pit_summary.entries.len(),
            crate::core::source_registry::DatasetId::all().len()
        );
        assert!(health.etl_status.as_ref().is_some_and(|e| e.dry_run && e.eval_date == "2026-12-21"));
        assert!(
            health
                .quality_failures
                .iter()
                .any(|f| f.reason_code == "RAW_ARCHIVE_ORPHAN_PAIR"),
            "孤儿 raw 文件必须进入 quality_failures"
        );
        assert!(
            health
                .quality_failures
                .iter()
                .any(|f| f.reason_code == "MULTI_SOURCE_CONFLICT"),
            "冲突台账必须进入 quality_failures"
        );
    }
}
