//! P1.5 本地数据包 Pack v1：目录、manifest、JSONL、增量、校验与回滚。
//!
//! 布局：`<data_dir>/pack/{current.json,packs/<pack_id>,staging/<build_id>}`。
//! 所有进入路径的 ID 只允许 ASCII 字母/数字/`-`/`_`；读写前 canonicalize 并限制在 pack 根内。
//! Pack 只保存市场数据与来源/许可元数据，不保存请求头、凭据或 AI prompt。
//! v1 只做内容 sha256 校验；`signature` 预留为文件哈希摘要，不引入数据签名。
#![allow(dead_code)] // P1.5 核心后端；P1.7 才接 API/UI。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(test)]
use std::cell::Cell;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const PACK_SCHEMA: &str = "shisui-pack/1";
pub const CURRENT_SCHEMA: &str = "shisui-pack-current/1";
pub const PACK_VERSION: u32 = 1;
const MANIFEST_NAME: &str = "manifest.json";
const CURRENT_NAME: &str = "current.json";
const MAX_ID_LEN: usize = 128;
const KEEP_PACKS: usize = 3;

#[cfg(test)]
thread_local! {
    static INJECT_CURRENT_SWITCH_FAILURE: Cell<bool> = const { Cell::new(false) };
}

static BUILD_SEQ: AtomicU64 = AtomicU64::new(0);

/// JSONL 中的一行。`data` 保留具体指标；缺失不是 0，调用方必须通过 `stale/reason` 标注。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PackRow {
    pub dataset: String,
    pub symbol: String,
    pub date: String,
    pub source: String,
    pub as_of: String,
    #[serde(default)]
    pub stale: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default)]
    pub data: serde_json::Map<String, Value>,
}

/// 构建输入：一个 dataset/symbol 文件的增量行与来源信息。
#[derive(Clone, Debug)]
pub struct PackFileInput {
    pub dataset: String,
    pub symbol: String,
    pub source: String,
    pub provider: Option<String>,
    pub fallback_reason: Option<String>,
    /// 构建时是否对该文件执行过同日冲突检测（如 Bond10）。
    pub conflict_checked: bool,
    pub rows: Vec<PackRow>,
}

#[derive(Clone, Debug, Default)]
pub struct PackBuildSpec {
    pub as_of: String,
    pub scope: String,
    /// 增量构建的 parent pack_id；None=全量。
    pub parent: Option<String>,
    pub files: Vec<PackFileInput>,
    pub gaps: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PackFileMeta {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
    pub rows: u64,
    pub min_date: Option<String>,
    pub max_date: Option<String>,
    pub dataset: String,
    pub symbol: String,
    pub source: String,
    /// 许可 URL（若已核实）或许可说明；不伪造未核实 URL。
    pub license: String,
    pub license_url: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub fallback_reason: Option<String>,
    /// 构建时是否执行过同日冲突检测；旧 Pack 缺省为 None=未执行，读取端不得当作有效值。
    #[serde(default)]
    pub conflict_checked: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PackSource {
    pub id: String,
    pub datasets: Vec<String>,
    pub license_url: Option<String>,
    pub license_note: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PackQuality {
    pub rows: u64,
    pub stale_rows: u64,
    pub datasets: Vec<String>,
    pub gaps: Vec<String>,
    pub build_mode: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PackSignature {
    pub algorithm: String,
    pub value: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PackManifest {
    pub schema: String,
    pub version: u32,
    pub pack_id: String,
    pub as_of: String,
    pub created_at: String,
    pub scope: String,
    pub parent: Option<String>,
    pub files: Vec<PackFileMeta>,
    pub sources: Vec<PackSource>,
    pub quality: PackQuality,
    pub signature: PackSignature,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CurrentPointer {
    pub schema: String,
    pub pack_id: String,
    pub manifest_path: String,
    pub manifest_sha256: String,
    pub switched_at: String,
}

#[derive(Clone, Debug)]
pub struct LoadedPack {
    pub current: CurrentPointer,
    pub manifest: PackManifest,
    /// manifest file path -> 已校验的行（按日期升序）。
    pub files: BTreeMap<String, Vec<PackRow>>,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn ensure_id(id: &str, label: &str) -> Result<(), String> {
    if valid_id(id) {
        Ok(())
    } else {
        Err(format!(
            "{label} 非法：只允许 ASCII 字母/数字/-/_，长度 1..={MAX_ID_LEN}"
        ))
    }
}

fn pack_root(data_dir: &Path) -> PathBuf {
    data_dir.join("pack")
}

fn canonical_dir(path: &Path, label: &str) -> Result<PathBuf, String> {
    let canonical = path
        .canonicalize()
        .map_err(|e| format!("{label}不可用：{}（{e}）", path.display()))?;
    if !canonical.is_dir() {
        return Err(format!("{label}不是目录：{}", canonical.display()));
    }
    Ok(canonical)
}

fn ensure_inside(base: &Path, path: &Path, label: &str) -> Result<(), String> {
    let base = canonical_dir(base, "pack 根目录")?;
    let candidate = path
        .canonicalize()
        .map_err(|e| format!("{label}路径不可用：{}（{e}）", path.display()))?;
    if !candidate.starts_with(&base) {
        return Err(format!("{label}路径越界：{}", candidate.display()));
    }
    Ok(())
}

fn safe_relative_file(dataset: &str, symbol: &str) -> Result<String, String> {
    ensure_id(dataset, "dataset")?;
    ensure_id(symbol, "symbol")?;
    Ok(format!("datasets/{dataset}/{symbol}.jsonl"))
}

fn validate_manifest_relative(path: &str) -> Result<(), String> {
    if path.contains('\\') || path.starts_with('/') || Path::new(path).is_absolute() {
        return Err(format!("manifest 文件路径非法：{path}"));
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 3 || parts[0] != "datasets" {
        return Err(format!("manifest 文件路径不符合契约：{path}"));
    }
    ensure_id(parts[1], "dataset")?;
    let file = parts[2];
    let Some(symbol) = file.strip_suffix(".jsonl") else {
        return Err(format!("manifest 文件路径必须以 .jsonl 结尾：{path}"));
    };
    ensure_id(symbol, "symbol")?;
    Ok(())
}

fn source_record(source: &str) -> PackSource {
    match crate::core::source_registry::find_source(source) {
        Some(spec) => PackSource {
            id: source.to_string(),
            datasets: Vec::new(),
            license_url: spec.license_url.map(str::to_string),
            license_note: spec.license_note.to_string(),
        },
        None => PackSource {
            id: source.to_string(),
            datasets: Vec::new(),
            license_url: None,
            license_note: "未登记来源（许可未核实）".to_string(),
        },
    }
}

fn license_text(source: &PackSource) -> String {
    source
        .license_url
        .clone()
        .unwrap_or_else(|| source.license_note.clone())
}

fn signature_value(files: &[PackFileMeta]) -> String {
    let mut lines: Vec<String> = files
        .iter()
        .map(|f| format!("{}:{}", f.path, f.sha256))
        .collect();
    lines.sort();
    sha256_hex(lines.join("\n").as_bytes())
}

fn validate_date(value: &str, label: &str) -> Result<(), String> {
    if NaiveDate::parse_from_str(value, "%Y-%m-%d").is_err() {
        return Err(format!("{label} 不是合法 YYYY-MM-DD：{value:?}"));
    }
    Ok(())
}

/// Pack 不得携带请求头/凭据；市场数据字段名做保守拒绝。
fn validate_row_data(row: &PackRow) -> Result<(), String> {
    const FORBIDDEN: &[&str] = &[
        "authorization",
        "cookie",
        "api_key",
        "apikey",
        "token",
        "secret",
        "password",
        "headers",
        "request_headers",
    ];
    for key in row.data.keys() {
        let lower = key.to_ascii_lowercase();
        if FORBIDDEN.iter().any(|f| lower == *f || lower.contains(f)) {
            return Err(format!("pack 行包含禁止字段：{key}"));
        }
    }
    Ok(())
}

fn validate_manifest(manifest: &PackManifest, expected_id: &str) -> Result<(), String> {
    if manifest.schema != PACK_SCHEMA || manifest.version != PACK_VERSION {
        return Err(format!(
            "manifest schema/version 不支持：{}/{}",
            manifest.schema, manifest.version
        ));
    }
    ensure_id(&manifest.pack_id, "manifest.pack_id")?;
    if manifest.pack_id != expected_id {
        return Err(format!(
            "manifest pack_id 与目录不一致：{} != {expected_id}",
            manifest.pack_id
        ));
    }
    validate_date(&manifest.as_of, "manifest.as_of")?;
    if manifest.scope.trim().is_empty() {
        return Err("manifest.scope 为空".to_string());
    }
    if let Some(parent) = &manifest.parent {
        ensure_id(parent, "manifest.parent")?;
    }
    if manifest.files.is_empty() {
        return Err("manifest 没有文件".to_string());
    }
    let mut paths = BTreeSet::new();
    let mut keys = BTreeSet::new();
    for f in &manifest.files {
        validate_manifest_relative(&f.path)?;
        let expected_path = safe_relative_file(&f.dataset, &f.symbol)?;
        if f.path != expected_path {
            return Err(format!(
                "manifest 文件路径与 dataset/symbol 不一致：{} != {expected_path}",
                f.path
            ));
        }
        if !paths.insert(f.path.clone()) {
            return Err(format!("manifest 文件路径重复：{}", f.path));
        }
        if !keys.insert((f.dataset.clone(), f.symbol.clone())) {
            return Err(format!(
                "manifest dataset/symbol 重复：{}/{}",
                f.dataset, f.symbol
            ));
        }
        if f.sha256.len() != 64 || !f.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!("manifest sha256 非法：{}", f.path));
        }
        if f.license.trim().is_empty() {
            return Err(format!("manifest license 为空：{}", f.path));
        }
    }
    if manifest.files.windows(2).any(|w| w[0].path >= w[1].path) {
        return Err("manifest files 必须按 path 升序且不重复".to_string());
    }
    if manifest.signature.algorithm != "sha256-files"
        || manifest.signature.value != signature_value(&manifest.files)
    {
        return Err("manifest signature 校验失败".to_string());
    }
    Ok(())
}

struct BuildFile {
    dataset: String,
    symbol: String,
    source: String,
    provider: Option<String>,
    fallback_reason: Option<String>,
    conflict_checked: bool,
    rows: BTreeMap<String, PackRow>,
}

fn now_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn now_nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn build_id() -> String {
    let seq = BUILD_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("build-{}-{}-{seq}", now_millis(), std::process::id())
}

/// 构建并切换 current。增量构建显式采用全量重建：父包行与新增行合并后重写全部文件，
/// manifest 的 `quality.build_mode` 固定为 `full_rebuild`。
pub fn build_pack(data_dir: &Path, spec: &PackBuildSpec) -> Result<PackManifest, String> {
    validate_date(&spec.as_of, "pack.as_of")?;
    if spec.scope.trim().is_empty() {
        return Err("pack.scope 为空".to_string());
    }
    if let Some(parent) = &spec.parent {
        ensure_id(parent, "parent pack_id")?;
    }
    let root = pack_root(data_dir);
    std::fs::create_dir_all(root.join("staging"))
        .map_err(|e| format!("创建 pack/staging 失败：{e}"))?;
    std::fs::create_dir_all(root.join("packs"))
        .map_err(|e| format!("创建 pack/packs 失败：{e}"))?;
    let root = canonical_dir(&root, "pack 根目录")?;

    let staging = root.join("staging").join(build_id());
    std::fs::create_dir_all(&staging)
        .map_err(|e| format!("创建 staging 失败：{e}"))?;
    ensure_inside(&root, &staging, "staging")?;

    let manifest = match build_into(&root, &staging, spec) {
        Ok(m) => m,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(e);
        }
    };

    let target = root.join("packs").join(&manifest.pack_id);
    if target.exists() {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!("pack_id 已存在：{}", manifest.pack_id));
    }
    if let Err(e) = std::fs::rename(&staging, &target) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!("staging 切换为 pack 失败：{e}"));
    }
    ensure_inside(&root, &target, "pack")?;

    if let Err(e) = switch_current(&root, &manifest) {
        let _ = std::fs::remove_dir_all(&target);
        return Err(e);
    }
    let _ = cleanup_old_packs(&root, &manifest.pack_id, KEEP_PACKS);
    Ok(manifest)
}

fn build_into(root: &Path, staging: &Path, spec: &PackBuildSpec) -> Result<PackManifest, String> {
    let mut files: BTreeMap<(String, String), BuildFile> = BTreeMap::new();

    if let Some(parent_id) = &spec.parent {
        let parent = load_pack_by_id(root, parent_id)
            .map_err(|e| format!("parent pack 不可用，拒绝增量构建：{e}"))?;
        for meta in &parent.manifest.files {
            let rows = parent
                .files
                .get(&meta.path)
                .cloned()
                .ok_or_else(|| format!("parent 缺少文件：{}", meta.path))?;
            let mut by_date = BTreeMap::new();
            for row in rows {
                by_date.insert(row.date.clone(), row);
            }
            files.insert(
                (meta.dataset.clone(), meta.symbol.clone()),
                BuildFile {
                    dataset: meta.dataset.clone(),
                    symbol: meta.symbol.clone(),
                    source: meta.source.clone(),
                    provider: meta.provider.clone(),
                    fallback_reason: meta.fallback_reason.clone(),
                    // 父包未标记时继承为“未检测”，不能因为增量重建就变成已检测。
                    conflict_checked: meta.conflict_checked.unwrap_or(false),
                    rows: by_date,
                },
            );
        }
    }

    for input in &spec.files {
        let dataset = input.dataset.trim().to_string();
        let symbol = input.symbol.trim().to_string();
        ensure_id(&dataset, "dataset")?;
        ensure_id(&symbol, "symbol")?;
        if input.source.trim().is_empty() {
            return Err(format!("{dataset}/{symbol} 缺 source"));
        }
        let entry = match files.entry((dataset.clone(), symbol.clone())) {
            std::collections::btree_map::Entry::Vacant(v) => v.insert(BuildFile {
                dataset: dataset.clone(),
                symbol: symbol.clone(),
                source: input.source.clone(),
                provider: input.provider.clone(),
                fallback_reason: input.fallback_reason.clone(),
                conflict_checked: input.conflict_checked,
                rows: BTreeMap::new(),
            }),
            std::collections::btree_map::Entry::Occupied(o) => {
                let e = o.into_mut();
                e.source = input.source.clone();
                e.provider = input.provider.clone();
                e.fallback_reason = input.fallback_reason.clone();
                // 增量合并不得将父包或前序输入“未检测”洗白为“已检测”。
                e.conflict_checked = e.conflict_checked && input.conflict_checked;
                e
            }
        };

        for row in &input.rows {
            validate_date(&row.date, "pack row.date")?;
            let mut row = row.clone();
            row.dataset = dataset.clone();
            row.symbol = symbol.clone();
            if row.source.trim().is_empty() {
                row.source = input.source.clone();
            }
            if row.as_of.trim().is_empty() {
                row.as_of = spec.as_of.clone();
            }
            if row.date.trim().is_empty() {
                return Err(format!("{dataset}/{symbol} 存在空日期行"));
            }
            validate_row_data(&row)?;
            if let Some(prev) = entry.rows.get(&row.date) {
                let differs = prev.data != row.data || prev.stale != row.stale || prev.reason != row.reason;
                if differs {
                    entry.conflict_checked = false;
                }
            }
            entry.rows.insert(row.date.clone(), row);
        }
    }

    files.retain(|_, f| !f.rows.is_empty());
    if files.is_empty() {
        return Err("pack 没有可写入的数据文件".to_string());
    }

    let mut file_metas: Vec<PackFileMeta> = Vec::new();
    let mut source_datasets: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut stale_rows = 0u64;
    let mut total_rows = 0u64;
    let mut datasets = BTreeSet::new();

    for file in files.values() {
        let rel = safe_relative_file(&file.dataset, &file.symbol)?;
        let mut text = String::new();
        for row in file.rows.values() {
            text.push_str(
                &serde_json::to_string(row)
                    .map_err(|e| format!("序列化 pack 行失败：{e}"))?,
            );
            text.push('\n');
            if row.stale {
                stale_rows += 1;
            }
        }
        let path = staging.join(&rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("创建 staging 数据目录失败：{e}"))?;
        }
        crate::core::store::write_atomic(&path, text.as_bytes())
            .map_err(|e| format!("写入 pack 文件失败：{e:#}"))?;
        let bytes = text.as_bytes().to_vec();
        let sha = sha256_hex(&bytes);
        let rows = file.rows.len() as u64;
        total_rows += rows;
        let min_date = file.rows.keys().next().cloned();
        let max_date = file.rows.keys().next_back().cloned();
        let source = source_record(&file.source);
        source_datasets
            .entry(file.source.clone())
            .or_default()
            .insert(file.dataset.clone());
        datasets.insert(file.dataset.clone());
        file_metas.push(PackFileMeta {
            path: rel,
            sha256: sha,
            bytes: bytes.len() as u64,
            rows,
            min_date,
            max_date,
            dataset: file.dataset.clone(),
            symbol: file.symbol.clone(),
            source: file.source.clone(),
            license: license_text(&source),
            license_url: source.license_url,
            provider: file.provider.clone(),
            fallback_reason: file.fallback_reason.clone(),
            conflict_checked: Some(file.conflict_checked),
        });
    }
    file_metas.sort_by(|a, b| a.path.cmp(&b.path));

    let mut sources: Vec<PackSource> = source_datasets
        .iter()
        .map(|(id, datasets)| {
            let mut source = source_record(id);
            source.datasets = datasets.iter().cloned().collect();
            source
        })
        .collect();
    sources.sort_by(|a, b| a.id.cmp(&b.id));

    let signature = PackSignature {
        algorithm: "sha256-files".to_string(),
        value: signature_value(&file_metas),
    };
    let quality = PackQuality {
        rows: total_rows,
        stale_rows,
        datasets: datasets.into_iter().collect(),
        gaps: spec.gaps.clone(),
        build_mode: "full_rebuild".to_string(),
    };
    let mut seed = format!(
        "{}\n{}\n{}\n",
        spec.as_of,
        spec.scope,
        spec.parent.as_deref().unwrap_or("")
    );
    for f in &file_metas {
        seed.push_str(&format!("{}:{}:{}\n", f.path, f.sha256, f.rows));
    }
    seed.push_str(&spec.gaps.join("\n"));
    let content_hash = sha256_hex(seed.as_bytes());
    let pack_id = format!("pack-{}-{}", now_nanos(), &content_hash[..16]);
    ensure_id(&pack_id, "pack_id")?;
    let manifest = PackManifest {
        schema: PACK_SCHEMA.to_string(),
        version: PACK_VERSION,
        pack_id,
        as_of: spec.as_of.clone(),
        created_at: crate::core::data::now_cst().format("%Y-%m-%dT%H:%M:%S%:z").to_string(),
        scope: spec.scope.clone(),
        parent: spec.parent.clone(),
        files: file_metas,
        sources,
        quality,
        signature,
    };
    validate_manifest(&manifest, &manifest.pack_id)?;
    let bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| format!("manifest 序列化失败：{e}"))?;
    crate::core::store::write_atomic(&staging.join(MANIFEST_NAME), &bytes)
        .map_err(|e| format!("写入 staging manifest 失败：{e:#}"))?;
    Ok(manifest)
}

fn current_manifest_path(pack_id: &str) -> String {
    format!("packs/{pack_id}/{MANIFEST_NAME}")
}

fn switch_current(root: &Path, manifest: &PackManifest) -> Result<(), String> {
    let manifest_path = root.join(current_manifest_path(&manifest.pack_id));
    ensure_inside(root, &manifest_path, "manifest")?;
    let manifest_bytes = std::fs::read(&manifest_path)
        .map_err(|e| format!("读取 manifest 失败：{e}"))?;
    #[cfg(test)]
    if INJECT_CURRENT_SWITCH_FAILURE.with(|v| v.get()) {
        return Err("注入的 current 切换失败".to_string());
    }
    let pointer = CurrentPointer {
        schema: CURRENT_SCHEMA.to_string(),
        pack_id: manifest.pack_id.clone(),
        manifest_path: current_manifest_path(&manifest.pack_id),
        manifest_sha256: sha256_hex(&manifest_bytes),
        switched_at: crate::core::data::now_cst().format("%Y-%m-%dT%H:%M:%S%:z").to_string(),
    };
    let bytes = serde_json::to_vec_pretty(&pointer)
        .map_err(|e| format!("current 序列化失败：{e}"))?;
    crate::core::store::write_atomic(&root.join(CURRENT_NAME), &bytes)
        .map_err(|e| format!("切换 current 失败：{e:#}"))
}

fn verify_pack_dir(
    pack_dir: &Path,
    expected_id: &str,
) -> Result<(PackManifest, BTreeMap<String, Vec<PackRow>>), String> {
    let manifest_path = pack_dir.join(MANIFEST_NAME);
    let manifest_bytes = std::fs::read(&manifest_path)
        .map_err(|e| format!("manifest 不可读：{e}"))?;
    let manifest: PackManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| format!("manifest 损坏：{e}"))?;
    validate_manifest(&manifest, expected_id)?;
    let mut loaded = BTreeMap::new();
    for f in &manifest.files {
        validate_manifest_relative(&f.path)?;
        let path = pack_dir.join(&f.path);
        if !path.is_file() {
            return Err(format!("pack 文件不可读 {}：文件不存在", f.path));
        }
        ensure_inside(pack_dir, &path, &format!("pack 文件 {}", f.path))?;
        let bytes = std::fs::read(&path)
            .map_err(|e| format!("pack 文件不可读 {}：{e}", f.path))?;
        if bytes.len() as u64 != f.bytes {
            return Err(format!("pack 文件大小不符：{}", f.path));
        }
        if sha256_hex(&bytes) != f.sha256 {
            return Err(format!("pack 文件哈希不符：{}", f.path));
        }
        let text = String::from_utf8(bytes)
            .map_err(|_| format!("pack 文件不是 UTF-8：{}", f.path))?;
        let mut rows = Vec::new();
        let mut previous: Option<String> = None;
        for (idx, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                return Err(format!("pack 文件含空行：{}:{}", f.path, idx + 1));
            }
            let row: PackRow = serde_json::from_str(line)
                .map_err(|e| format!("pack 行解析失败 {}:{}：{e}", f.path, idx + 1))?;
            if row.dataset != f.dataset || row.symbol != f.symbol {
                return Err(format!("pack 行 dataset/symbol 不符：{}", f.path));
            }
            validate_date(&row.date, "pack row.date")?;
            if row.as_of.trim().is_empty() || row.source.trim().is_empty() {
                return Err(format!("pack 行缺 source/as_of：{}", f.path));
            }
            validate_row_data(&row)?;
            if let Some(prev) = &previous {
                if prev >= &row.date {
                    return Err(format!("pack 行日期未严格升序或重复：{}", f.path));
                }
            }
            previous = Some(row.date.clone());
            rows.push(row);
        }
        if rows.len() as u64 != f.rows {
            return Err(format!("pack 文件行数不符：{}", f.path));
        }
        let min_date = rows.first().map(|r| r.date.clone());
        let max_date = rows.last().map(|r| r.date.clone());
        if min_date != f.min_date || max_date != f.max_date {
            return Err(format!("pack 文件日期范围不符：{}", f.path));
        }
        loaded.insert(f.path.clone(), rows);
    }
    Ok((manifest, loaded))
}

struct VerifiedPack {
    manifest: PackManifest,
    files: BTreeMap<String, Vec<PackRow>>,
}

fn packs_dir(root: &Path) -> Result<PathBuf, String> {
    canonical_dir(&root.join("packs"), "packs 目录")
}

fn load_pack_by_id(root: &Path, pack_id: &str) -> Result<VerifiedPack, String> {
    ensure_id(pack_id, "pack_id")?;
    let packs = packs_dir(root)?;
    let pack_dir = packs.join(pack_id);
    ensure_inside(&packs, &pack_dir, "pack")?;
    let (manifest, files) = verify_pack_dir(&pack_dir, pack_id)?;
    Ok(VerifiedPack { manifest, files })
}

fn read_current_pointer(root: &Path) -> Result<CurrentPointer, String> {
    let path = root.join(CURRENT_NAME);
    if !path.is_file() {
        return Err("PACK_CURRENT_MISSING：缺少 current.json".to_string());
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("current.json 不可读：{e}"))?;
    let pointer: CurrentPointer = serde_json::from_str(&text)
        .map_err(|e| format!("PACK_CURRENT_CORRUPT：current.json 损坏：{e}"))?;
    if pointer.schema != CURRENT_SCHEMA {
        return Err(format!("current schema 不支持：{}", pointer.schema));
    }
    ensure_id(&pointer.pack_id, "current.pack_id")?;
    if pointer.manifest_path != current_manifest_path(&pointer.pack_id) {
        return Err("current.manifest_path 与 pack_id 不一致".to_string());
    }
    if pointer.manifest_sha256.len() != 64
        || !pointer.manifest_sha256.chars().all(|c| c.is_ascii_hexdigit())
    {
        return Err("current.manifest_sha256 非法".to_string());
    }
    Ok(pointer)
}

/// 从 current.json 离线读取并校验当前 pack；任何缺失/损坏/哈希不符都显式报错。
pub fn load_current(data_dir: &Path) -> Result<LoadedPack, String> {
    let root_path = pack_root(data_dir);
    if !root_path.is_dir() {
        return Err("PACK_CURRENT_MISSING：缺少 current.json".to_string());
    }
    load_from_pack_root(&root_path)
}

fn load_from_pack_root(root_path: &Path) -> Result<LoadedPack, String> {
    let root = canonical_dir(root_path, "pack 根目录")?;
    let current = read_current_pointer(&root)?;
    let packs = packs_dir(&root)?;
    let pack_dir = packs.join(&current.pack_id);
    ensure_inside(&packs, &pack_dir, "current pack")?;
    let manifest_path = root.join(&current.manifest_path);
    ensure_inside(&pack_dir, &manifest_path, "current manifest")?;
    let manifest_bytes = std::fs::read(&manifest_path)
        .map_err(|e| format!("current manifest 不可读：{e}"))?;
    if sha256_hex(&manifest_bytes) != current.manifest_sha256 {
        return Err("current.manifest_sha256 与 manifest 不符".to_string());
    }
    let manifest: PackManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| format!("current manifest 损坏：{e}"))?;
    validate_manifest(&manifest, &current.pack_id)?;
    let (manifest, files) = verify_pack_dir(&pack_dir, &current.pack_id)?;
    Ok(LoadedPack {
        current,
        manifest,
        files,
    })
}

/// 从任意 pack 目录读取并完整校验（支持单个 `packs/<pack_id>`、`pack` 根目录或含 `pack/` 的 `data_dir`）。
pub fn load_pack_from_dir(dir: &Path) -> Result<(PackManifest, BTreeMap<String, Vec<PackRow>>), String> {
    if crate::core::store::is_disallowed_local_path(dir, None) {
        return Err("PACK_DIR_DISALLOWED：拒绝访问网络共享或设备路径（UNC）".to_string());
    }
    if !dir.is_dir() {
        return Err(format!("PACK_DIR_MISSING：目录不存在：{}", dir.display()));
    }
    if dir.join(MANIFEST_NAME).is_file() {
        let canonical = canonical_dir(dir, "pack 目录")?;
        let manifest_bytes = std::fs::read(canonical.join(MANIFEST_NAME))
            .map_err(|e| format!("manifest 不可读：{e}"))?;
        let manifest: PackManifest = serde_json::from_slice(&manifest_bytes)
            .map_err(|e| format!("manifest 损坏：{e}"))?;
        return verify_pack_dir(&canonical, &manifest.pack_id);
    }
    if dir.join(CURRENT_NAME).is_file() {
        let loaded = load_from_pack_root(dir)?;
        return Ok((loaded.manifest, loaded.files));
    }
    if pack_root(dir).join(CURRENT_NAME).is_file() {
        let loaded = load_current(dir)?;
        return Ok((loaded.manifest, loaded.files));
    }
    Err("PACK_NOT_FOUND：指定目录未找到 manifest.json 或 current.json".to_string())
}

/// 回滚到最近一个可用且不同于当前的历史 pack。失败时不写 current。
/// 当前指针/当前 JSONL 损坏时不得阻断回滚：从历史包中选最新且完整校验通过者。
pub fn rollback(data_dir: &Path) -> Result<PackManifest, String> {
    let root = canonical_dir(&pack_root(data_dir), "pack 根目录")?;
    let current = load_current(data_dir).ok();
    let current_id = current.as_ref().map(|c| c.current.pack_id.as_str());
    let current_key = current
        .as_ref()
        .map(|c| (c.manifest.created_at.as_str(), c.manifest.pack_id.as_str()));
    let packs = packs_dir(&root)?;
    let mut candidates: Vec<(String, String, PackManifest)> = Vec::new();
    let entries = std::fs::read_dir(&packs)
        .map_err(|e| format!("读取 packs 目录失败：{e}"))?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !valid_id(&name)
            || !name.starts_with("pack-")
            || current_id == Some(name.as_str())
        {
            continue;
        }
        let path = entry.path();
        if ensure_inside(&packs, &path, "候选 pack").is_err() {
            continue;
        }
        if let Ok((manifest, _)) = verify_pack_dir(&path, &name) {
            if let Some(cur_key) = current_key {
                let cand_key = (manifest.created_at.as_str(), manifest.pack_id.as_str());
                if cand_key >= cur_key {
                    continue;
                }
            }
            candidates.push((manifest.created_at.clone(), manifest.pack_id.clone(), manifest));
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let (_, _, manifest) = candidates
        .into_iter()
        .next()
        .ok_or_else(|| "没有可回滚的历史 pack".to_string())?;
    switch_current(&root, &manifest)?;
    Ok(manifest)
}

fn cleanup_old_packs(root: &Path, current_id: &str, keep: usize) -> Result<(), String> {
    let packs = packs_dir(root)?;
    let mut entries: Vec<(String, String, PathBuf)> = Vec::new();
    let rd = std::fs::read_dir(&packs).map_err(|e| format!("读取 packs 目录失败：{e}"))?;
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !valid_id(&name) || !name.starts_with("pack-") {
            continue;
        }
        let path = entry.path();
        if ensure_inside(&packs, &path, "旧 pack").is_err() {
            continue;
        }
        let manifest_path = path.join(MANIFEST_NAME);
        let Ok(bytes) = std::fs::read(&manifest_path) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_slice::<PackManifest>(&bytes) else {
            continue;
        };
        if manifest.pack_id != name {
            continue;
        }
        entries.push((manifest.created_at, name, path));
    }
    entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let mut keep_ids = BTreeSet::new();
    keep_ids.insert(current_id.to_string());
    for (_, id, _) in &entries {
        if keep_ids.len() >= keep {
            break;
        }
        keep_ids.insert(id.clone());
    }
    for (_, id, path) in entries {
        if keep_ids.contains(&id) {
            continue;
        }
        if ensure_inside(&packs, &path, "待清理 pack").is_ok() {
            let _ = std::fs::remove_dir_all(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;

    fn scratch(tag: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("pack-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建 pack 测试目录");
        dir
    }

    fn pack_row(
        dataset: &str,
        symbol: &str,
        date: &str,
        source: &str,
        as_of: &str,
        data: Value,
        stale: bool,
    ) -> PackRow {
        PackRow {
            dataset: dataset.into(),
            symbol: symbol.into(),
            date: date.into(),
            source: source.into(),
            as_of: as_of.into(),
            stale,
            reason: if stale {
                Some("CACHE_FALLBACK".into())
            } else {
                None
            },
            data: data.as_object().cloned().unwrap_or_default(),
        }
    }

    fn file(
        dataset: &str,
        symbol: &str,
        source: &str,
        provider: Option<&str>,
        fallback_reason: Option<&str>,
        rows: Vec<PackRow>,
    ) -> PackFileInput {
        PackFileInput {
            dataset: dataset.into(),
            symbol: symbol.into(),
            source: source.into(),
            provider: provider.map(str::to_string),
            fallback_reason: fallback_reason.map(str::to_string),
            conflict_checked: dataset == "Bond10",
            rows,
        }
    }

    fn full_spec(as_of: &str) -> PackBuildSpec {
        let mut files = Vec::new();
        for (symbol, close) in [
            ("sh000001", 3606.49),
            ("sh000016", 2834.68),
            ("sh000300", 4063.06),
            ("sh000905", 6313.63),
        ] {
            let source = if symbol == "sh000300" { "sina" } else { "csindex" };
            let provider = if symbol == "sh000300" { "sina" } else { "csindex" };
            let fallback = if symbol == "sh000300" {
                Some("csindex: down")
            } else {
                None
            };
            files.push(file(
                "IndexDaily",
                symbol,
                source,
                Some(provider),
                fallback,
                vec![
                    pack_row(
                        "IndexDaily",
                        symbol,
                        "2026-11-26",
                        source,
                        as_of,
                        json!({"close": close - 1.0, "volume": 100.0}),
                        false,
                    ),
                    pack_row(
                        "IndexDaily",
                        symbol,
                        "2026-11-27",
                        source,
                        as_of,
                        json!({"close": close, "volume": 120.0}),
                        false,
                    ),
                ],
            ));
        }
        files.push(file(
            "EtfDaily",
            "510300",
            "sina",
            Some("sina"),
            None,
            vec![
                pack_row(
                    "EtfDaily",
                    "510300",
                    "2026-11-26",
                    "sina",
                    as_of,
                    json!({"close": 4.0, "volume": 1000.0}),
                    false,
                ),
                pack_row(
                    "EtfDaily",
                    "510300",
                    "2026-11-27",
                    "sina",
                    as_of,
                    json!({"close": 4.1, "volume": 1100.0}),
                    false,
                ),
            ],
        ));
        files.push(file(
            "Bond10",
            "10y",
            "eastmoney",
            Some("eastmoney"),
            None,
            vec![pack_row("Bond10", "10y", "2026-11-27", "eastmoney", as_of, json!({"yield": 1.5972}), false)],
        ));
        files.push(file(
            "Breadth",
            "cn",
            "eastmoney",
            Some("eastmoney"),
            None,
            vec![pack_row("Breadth", "cn", "2026-11-27", "eastmoney", as_of, json!({"adv": 5025, "dec": 1200}), false)],
        ));
        files.push(file(
            "Margin",
            "cn",
            "eastmoney",
            Some("eastmoney"),
            None,
            vec![pack_row("Margin", "cn", "2026-11-27", "eastmoney", as_of, json!({"rzye_yi": 20000.0}), true)],
        ));
        PackBuildSpec {
            as_of: as_of.into(),
            scope: "market".into(),
            parent: None,
            files,
            gaps: vec!["EtfDaily：仅当前持仓".into()],
        }
    }

    fn pack_ids(data_dir: &Path) -> Vec<String> {
        let mut ids = Vec::new();
        if let Ok(rd) = std::fs::read_dir(data_dir.join("pack/packs")) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with("pack-") {
                    ids.push(name);
                }
            }
        }
        ids.sort();
        ids
    }

    fn rewrite_manifest_and_current(data_dir: &Path, manifest: &PackManifest) {
        let root = data_dir.join("pack");
        let manifest_path = root
            .join("packs")
            .join(&manifest.pack_id)
            .join(MANIFEST_NAME);
        let bytes = serde_json::to_vec_pretty(manifest).unwrap();
        crate::core::store::write_atomic(&manifest_path, &bytes).unwrap();
        let current_path = root.join(CURRENT_NAME);
        let mut pointer: CurrentPointer =
            serde_json::from_slice(&std::fs::read(&current_path).unwrap()).unwrap();
        pointer.manifest_sha256 = sha256_hex(&bytes);
        crate::core::store::write_atomic(
            &current_path,
            &serde_json::to_vec_pretty(&pointer).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn builds_pack_files_manifest_and_current() {
        let data = scratch("build");
        let manifest = build_pack(&data, &full_spec("2026-11-27")).expect("构建 pack");
        assert!(manifest.pack_id.starts_with("pack-"));
        assert_eq!(manifest.files.len(), 8);
        assert_eq!(manifest.quality.rows, 13);
        assert_eq!(manifest.quality.stale_rows, 1);
        assert_eq!(manifest.quality.build_mode, "full_rebuild");
        assert!(manifest.files.windows(2).all(|w| w[0].path < w[1].path));
        assert_eq!(
            manifest.sources.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            vec!["csindex", "eastmoney", "sina"]
        );
        let eastmoney = manifest.sources.iter().find(|s| s.id == "eastmoney").unwrap();
        assert!(eastmoney.license_url.is_none());
        assert!(!eastmoney.license_note.is_empty());
        let index300 = manifest
            .files
            .iter()
            .find(|f| f.symbol == "sh000300")
            .unwrap();
        assert_eq!(index300.provider.as_deref(), Some("sina"));
        assert!(index300.fallback_reason.as_deref().unwrap().contains("csindex"));

        assert!(data.join("pack/current.json").is_file());
        for f in &manifest.files {
            let path = data.join("pack/packs").join(&manifest.pack_id).join(&f.path);
            let bytes = std::fs::read(&path).unwrap();
            assert_eq!(bytes.len() as u64, f.bytes);
            assert_eq!(sha256_hex(&bytes), f.sha256);
            let text = String::from_utf8(bytes).unwrap();
            assert_eq!(text.lines().count() as u64, f.rows);
        }
        let loaded = load_current(&data).expect("离线读取当前 pack");
        assert_eq!(loaded.current.pack_id, manifest.pack_id);
        assert_eq!(loaded.manifest.quality.rows, 13);
        assert_eq!(
            loaded.files["datasets/IndexDaily/sh000300.jsonl"]
                .iter()
                .map(|r| r.date.as_str())
                .collect::<Vec<_>>(),
            vec!["2026-11-26", "2026-11-27"]
        );
        let current: CurrentPointer =
            serde_json::from_slice(&std::fs::read(data.join("pack/current.json")).unwrap()).unwrap();
        let manifest_bytes = std::fs::read(
            data.join("pack/packs")
                .join(&manifest.pack_id)
                .join(MANIFEST_NAME),
        )
        .unwrap();
        assert_eq!(current.manifest_sha256, sha256_hex(&manifest_bytes));
    }

    #[test]
    fn pack_rows_reject_credentials_and_headers() {
        let data = scratch("secrets");
        let mut spec = full_spec("2026-11-27");
        let row = &mut spec.files[0].rows[0];
        row.data.insert(
            "Authorization".into(),
            Value::String("Bearer secret".into()),
        );
        let err = build_pack(&data, &spec).unwrap_err();
        assert!(err.contains("禁止字段"), "{err}");
        assert!(!data.join("pack/current.json").is_file());
    }

    #[test]
    fn load_rejects_forbidden_credentials_in_existing_pack() {
        let data = scratch("load-secret");
        build_pack(&data, &full_spec("2026-11-27")).unwrap();
        let mut manifest = load_current(&data).unwrap().manifest;
        let file_path = data
            .join("pack/packs")
            .join(&manifest.pack_id)
            .join(&manifest.files[0].path);
        let text = std::fs::read_to_string(&file_path).unwrap();
        let mut lines = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let mut row: Value = serde_json::from_str(line).unwrap();
            if index == 0 {
                row["data"]["Authorization"] = json!("Bearer not-allowed");
            }
            lines.push(serde_json::to_string(&row).unwrap());
        }
        let bytes = format!("{}\n", lines.join("\n")).into_bytes();
        std::fs::write(&file_path, &bytes).unwrap();
        manifest.files[0].bytes = bytes.len() as u64;
        manifest.files[0].sha256 = sha256_hex(&bytes);
        manifest.signature.value = signature_value(&manifest.files);
        rewrite_manifest_and_current(&data, &manifest);
        let err = load_current(&data).unwrap_err();
        assert!(err.contains("禁止字段"), "{err}");
    }

    #[test]
    fn no_holdings_etf_is_absent_without_fake_rows() {
        let data = scratch("no-etf");
        let mut spec = full_spec("2026-11-27");
        spec.files.retain(|f| f.dataset != "EtfDaily");
        let manifest = build_pack(&data, &spec).unwrap();
        assert!(manifest.files.iter().all(|f| f.dataset != "EtfDaily"));
        assert!(!manifest.quality.datasets.iter().any(|d| d == "EtfDaily"));
        assert_eq!(manifest.quality.rows, 11);
        assert!(manifest.quality.gaps.iter().any(|g| g.contains("EtfDaily")));
    }

    #[test]
    fn incremental_pack_merges_parent_and_new_rows() {
        let data = scratch("incremental");
        let parent = build_pack(&data, &full_spec("2026-11-27")).unwrap();
        let mut child_spec = PackBuildSpec {
            as_of: "2026-11-28".into(),
            scope: "market".into(),
            parent: Some(parent.pack_id.clone()),
            files: vec![file(
                "IndexDaily",
                "sh000300",
                "csindex",
                Some("csindex"),
                None,
                vec![
                    pack_row(
                        "IndexDaily",
                        "sh000300",
                        "2026-11-27",
                        "csindex",
                        "2026-11-28",
                        json!({"close": 999.0, "volume": 999.0}),
                        false,
                    ),
                    pack_row(
                        "IndexDaily",
                        "sh000300",
                        "2026-11-28",
                        "csindex",
                        "2026-11-28",
                        json!({"close": 1000.0, "volume": 1000.0}),
                        false,
                    ),
                ],
            )],
            gaps: vec![],
        };
        // 同一新日期重复出现时，后行覆盖前行。
        child_spec.files[0].rows.push(pack_row(
            "IndexDaily",
            "sh000300",
            "2026-11-28",
            "csindex",
            "2026-11-28",
            json!({"close": 1001.0, "volume": 1001.0}),
            false,
        ));
        let child = build_pack(&data, &child_spec).expect("增量构建");
        assert_eq!(child.parent.as_deref(), Some(parent.pack_id.as_str()));
        assert_eq!(child.quality.rows, 14);
        assert_eq!(child.quality.build_mode, "full_rebuild");
        let loaded = load_current(&data).unwrap();
        let rows = &loaded.files["datasets/IndexDaily/sh000300.jsonl"];
        assert_eq!(
            rows.iter().map(|r| r.date.as_str()).collect::<Vec<_>>(),
            vec!["2026-11-26", "2026-11-27", "2026-11-28"]
        );
        assert_eq!(rows[1].data["close"], 999.0);
        assert_eq!(rows[2].data["close"], 1001.0);
        assert_eq!(rows[1].data["volume"], 999.0);
    }

    #[test]
    fn missing_or_corrupt_parent_rejects_incremental_without_switching() {
        let data = scratch("parent");
        let parent = build_pack(&data, &full_spec("2026-11-27")).unwrap();
        let current_before = std::fs::read(data.join("pack/current.json")).unwrap();
        let mut child = full_spec("2026-11-28");
        child.parent = Some("pack-does-not-exist".into());
        let err = build_pack(&data, &child).unwrap_err();
        assert!(err.contains("parent pack 不可用"), "{err}");
        assert_eq!(std::fs::read(data.join("pack/current.json")).unwrap(), current_before);

        let manifest_path = data
            .join("pack/packs")
            .join(&parent.pack_id)
            .join(MANIFEST_NAME);
        std::fs::write(&manifest_path, b"{broken").unwrap();
        let mut child = full_spec("2026-11-28");
        child.parent = Some(parent.pack_id.clone());
        let err = build_pack(&data, &child).unwrap_err();
        assert!(err.contains("parent pack 不可用"), "{err}");
        assert_eq!(std::fs::read(data.join("pack/current.json")).unwrap(), current_before);
    }

    #[test]
    fn tampered_file_or_manifest_is_rejected_without_current_change() {
        let data = scratch("verify");
        build_pack(&data, &full_spec("2026-11-27")).unwrap();
        let current_before = std::fs::read(data.join("pack/current.json")).unwrap();
        let loaded = load_current(&data).unwrap();
        let file_path = data
            .join("pack/packs")
            .join(&loaded.current.pack_id)
            .join("datasets/IndexDaily/sh000300.jsonl");
        let mut bytes = std::fs::read(&file_path).unwrap();
        bytes.push(b'x');
        std::fs::write(&file_path, bytes).unwrap();
        let err = load_current(&data).unwrap_err();
        assert!(err.contains("大小不符") || err.contains("哈希不符"), "{err}");
        assert_eq!(std::fs::read(data.join("pack/current.json")).unwrap(), current_before);
        std::fs::remove_file(&file_path).unwrap();
        let err = load_current(&data).unwrap_err();
        assert!(err.contains("不可读"), "{err}");
        assert_eq!(std::fs::read(data.join("pack/current.json")).unwrap(), current_before);
    }

    #[test]
    fn manifest_row_or_date_mismatch_is_rejected() {
        let data = scratch("manifest-mismatch");
        let manifest = build_pack(&data, &full_spec("2026-11-27")).unwrap();
        let mut changed = manifest.clone();
        changed.files[0].rows += 1;
        rewrite_manifest_and_current(&data, &changed);
        let err = load_current(&data).unwrap_err();
        assert!(err.contains("行数不符"), "{err}");

        let manifest = build_pack(&data, &full_spec("2026-11-27")).unwrap();
        let mut changed = manifest.clone();
        changed.files[0].max_date = Some("2099-01-01".into());
        rewrite_manifest_and_current(&data, &changed);
        let err = load_current(&data).unwrap_err();
        assert!(err.contains("日期范围不符"), "{err}");
    }

    #[test]
    fn current_switch_failure_keeps_old_current() {
        let data = scratch("switch-fail");
        build_pack(&data, &full_spec("2026-11-27")).unwrap();
        let before = std::fs::read(data.join("pack/current.json")).unwrap();
        let before_ids = pack_ids(&data);
        INJECT_CURRENT_SWITCH_FAILURE.with(|v| v.set(true));
        let result = build_pack(&data, &full_spec("2026-11-28"));
        INJECT_CURRENT_SWITCH_FAILURE.with(|v| v.set(false));
        let err = result.unwrap_err();
        assert!(err.contains("注入的 current 切换失败"), "{err}");
        assert_eq!(std::fs::read(data.join("pack/current.json")).unwrap(), before);
        assert_eq!(pack_ids(&data), before_ids, "切换失败的新 pack 应清理");
        load_current(&data).expect("旧 current 仍可读");
    }

    #[test]
    fn rollback_switches_to_previous_valid_pack_and_failure_is_safe() {
        let data = scratch("rollback");
        let first = build_pack(&data, &full_spec("2026-11-26")).unwrap();
        std::thread::sleep(Duration::from_millis(2));
        let second = build_pack(&data, &full_spec("2026-11-27")).unwrap();
        assert_eq!(load_current(&data).unwrap().current.pack_id, second.pack_id);
        let restored = rollback(&data).unwrap();
        assert_eq!(restored.pack_id, first.pack_id);
        assert_eq!(load_current(&data).unwrap().current.pack_id, first.pack_id);

        let before = std::fs::read(data.join("pack/current.json")).unwrap();
        let second_manifest = data
            .join("pack/packs")
            .join(&second.pack_id)
            .join(MANIFEST_NAME);
        std::fs::write(&second_manifest, b"{broken").unwrap();
        assert!(rollback(&data).is_err(), "没有有效历史包时回滚应失败");
        assert_eq!(std::fs::read(data.join("pack/current.json")).unwrap(), before);
        load_current(&data).expect("当前 pack 仍可用");
    }

    #[test]
    fn rollback_does_not_depend_on_current_pointer_or_current_rows() {
        let data = scratch("rollback-broken-current");
        let first = build_pack(&data, &full_spec("2026-11-25")).unwrap();
        std::thread::sleep(Duration::from_millis(2));
        let second = build_pack(&data, &full_spec("2026-11-26")).unwrap();
        std::thread::sleep(Duration::from_millis(2));
        let third = build_pack(&data, &full_spec("2026-11-27")).unwrap();

        // 当前指针损坏：不能因此拒绝回滚；选最新完整包（third）。
        std::fs::write(data.join("pack/current.json"), b"{broken").unwrap();
        let restored = rollback(&data).unwrap();
        assert_eq!(restored.pack_id, third.pack_id);
        load_current(&data).expect("回滚后 current 必须可读");

        // 当前 JSONL 损坏：跳过 third，选 second。
        let current = load_current(&data).unwrap();
        let file_path = current.manifest.files[0].path.clone();
        std::fs::write(
            data.join("pack/packs").join(&third.pack_id).join(file_path),
            b"broken\n",
        )
        .unwrap();
        let restored = rollback(&data).unwrap();
        assert_eq!(restored.pack_id, second.pack_id);
        load_current(&data).expect("回滚到 second 后 current 必须可读");
        assert_ne!(restored.pack_id, first.pack_id);
    }

    #[test]
    fn retention_keeps_three_packs_and_preserves_foreign_dirs() {
        let data = scratch("retention");
        std::fs::create_dir_all(data.join("pack/packs/notes")).unwrap();
        let mut ids = Vec::new();
        for as_of in ["2026-11-24", "2026-11-25", "2026-11-26", "2026-11-27"] {
            let m = build_pack(&data, &full_spec(as_of)).unwrap();
            ids.push(m.pack_id);
            std::thread::sleep(Duration::from_millis(2));
        }
        let remaining = pack_ids(&data);
        assert_eq!(remaining.len(), 3);
        assert!(!remaining.contains(&ids[0]), "最旧 pack 应清理");
        assert!(data.join("pack/packs/notes").is_dir(), "非自建目录不得删除");
        assert_eq!(load_current(&data).unwrap().current.pack_id, ids[3]);
    }

    #[test]
    fn missing_and_corrupt_current_are_explicit_errors() {
        let data = scratch("current");
        let err = load_current(&data).unwrap_err();
        assert!(err.contains("PACK_CURRENT_MISSING"), "{err}");

        build_pack(&data, &full_spec("2026-11-27")).unwrap();
        std::fs::write(data.join("pack/current.json"), b"{bad").unwrap();
        let err = load_current(&data).unwrap_err();
        assert!(err.contains("PACK_CURRENT_CORRUPT"), "{err}");

        let data = scratch("manifest-corrupt");
        let manifest = build_pack(&data, &full_spec("2026-11-27")).unwrap();
        let manifest_path = data
            .join("pack/packs")
            .join(&manifest.pack_id)
            .join(MANIFEST_NAME);
        let mut bytes = std::fs::read(&manifest_path).unwrap();
        bytes.extend_from_slice(b" ");
        std::fs::write(&manifest_path, bytes).unwrap();
        let err = load_current(&data).unwrap_err();
        assert!(err.contains("manifest_sha256"), "{err}");
    }

    #[test]
    fn unsafe_ids_and_current_manifest_paths_are_rejected() {
        for bad in ["../x", "..\\x", "C:\\x", "a/b", "a\\b"] {
            assert!(safe_relative_file(bad, "sym").is_err(), "{bad}");
            assert!(safe_relative_file("IndexDaily", bad).is_err(), "{bad}");
        }
        let data = scratch("unsafe");
        let manifest = build_pack(&data, &full_spec("2026-11-27")).unwrap();
        let current_path = data.join("pack/current.json");
        let mut pointer: CurrentPointer =
            serde_json::from_slice(&std::fs::read(&current_path).unwrap()).unwrap();
        pointer.manifest_path = "packs/../evil/manifest.json".into();
        crate::core::store::write_atomic(
            &current_path,
            &serde_json::to_vec_pretty(&pointer).unwrap(),
        )
        .unwrap();
        let err = load_current(&data).unwrap_err();
        assert!(err.contains("manifest_path"), "{err}");
        assert!(manifest.pack_id.starts_with("pack-"));
    }

    #[test]
    fn incremental_pack_preserves_false_conflict_checked_from_legacy_parent() {
        let data = scratch("incr-conflict-checked");
        let parent_spec = PackBuildSpec {
            as_of: "2026-11-26".into(),
            parent: None,
            scope: "test".into(),
            files: vec![PackFileInput {
                dataset: "Bond10".into(),
                symbol: "cn".into(),
                source: "eastmoney".into(),
                provider: None,
                fallback_reason: None,
                conflict_checked: false,
                rows: vec![PackRow {
                    dataset: "Bond10".into(),
                    symbol: "cn".into(),
                    date: "2026-11-26".into(),
                    source: "eastmoney".into(),
                    as_of: "2026-11-26".into(),
                    stale: false,
                    reason: None,
                    data: serde_json::json!({ "yield": 1.85 }).as_object().unwrap().clone(),
                }],
            }],
            gaps: vec![],
        };
        let parent = build_pack(&data, &parent_spec).unwrap();
        let child_spec = PackBuildSpec {
            as_of: "2026-11-27".into(),
            parent: Some(parent.pack_id.clone()),
            scope: "test".into(),
            files: vec![PackFileInput {
                dataset: "Bond10".into(),
                symbol: "cn".into(),
                source: "eastmoney".into(),
                provider: None,
                fallback_reason: None,
                conflict_checked: true,
                rows: vec![PackRow {
                    dataset: "Bond10".into(),
                    symbol: "cn".into(),
                    date: "2026-11-27".into(),
                    source: "eastmoney".into(),
                    as_of: "2026-11-27".into(),
                    stale: false,
                    reason: None,
                    data: serde_json::json!({ "yield": 1.86 }).as_object().unwrap().clone(),
                }],
            }],
            gaps: vec![],
        };
        let child = build_pack(&data, &child_spec).unwrap();
        let bond_meta = child.files.iter().find(|f| f.dataset == "Bond10").unwrap();
        assert_eq!(bond_meta.conflict_checked, Some(false), "增量构建不得把父包未检测洗白为已检测");
    }

    #[test]
    fn rollback_walks_back_monotonically_across_three_packs() {
        let data = scratch("rollback-monotonic");
        let first = build_pack(&data, &full_spec("2026-11-25")).unwrap();
        std::thread::sleep(Duration::from_millis(2));
        let second = build_pack(&data, &full_spec("2026-11-26")).unwrap();
        std::thread::sleep(Duration::from_millis(2));
        let third = build_pack(&data, &full_spec("2026-11-27")).unwrap();
        assert_eq!(load_current(&data).unwrap().current.pack_id, third.pack_id);

        let r1 = rollback(&data).expect("首次回滚应到 second");
        assert_eq!(r1.pack_id, second.pack_id);
        let r2 = rollback(&data).expect("再次回滚应单调退到 first，不得乒乓回 third");
        assert_eq!(r2.pack_id, first.pack_id);
        assert!(rollback(&data).is_err(), "已到最旧包时不得跳回较新包");
        assert_eq!(load_current(&data).unwrap().current.pack_id, first.pack_id);
    }
}

