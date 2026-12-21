//! AI 接口档案（Provider）存储：ai_config.json v2。
//!
//! v2 结构：`{version:2, active_id, providers:[{id,name,base_url,api_key,model,updated_at}]}`。
//! 旧版单档案 `{base_url,model,api_key}` 读取时自动迁移（id="default"、名称取主机名），
//! 下次保存写回 v2。Key 只在后端读写：对外视图只暴露 `has_key`。
//!
//! 所有出站请求仍由 `core::ai_endpoint` 做公网 http/https 校验；本模块在保存时也校验
//! Base URL，避免把本机/内网地址写进档案。若显式覆盖了 Base URL 而 Key 留空，
//! 不会复用旧档案的 Key，防止凭据被发往另一个主机。

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use super::{ai_endpoint, store};

pub const FILE_VERSION: u32 = 2;
static FILE_LOCK: Mutex<()> = Mutex::new(());
static ID_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Provider {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FileV2 {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub active_id: String,
    #[serde(default)]
    pub providers: Vec<Provider>,
}

fn default_version() -> u32 {
    FILE_VERSION
}

impl Default for FileV2 {
    fn default() -> Self {
        FileV2 {
            version: FILE_VERSION,
            active_id: String::new(),
            providers: Vec::new(),
        }
    }
}

impl FileV2 {
    pub fn active(&self) -> Option<&Provider> {
        if self.active_id.is_empty() {
            return self.providers.first();
        }
        self.providers
            .iter()
            .find(|p| p.id == self.active_id)
            .or_else(|| self.providers.first())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProviderInput {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub model: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProviderView {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub model: String,
    pub has_key: bool,
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProvidersView {
    pub active_id: String,
    pub providers: Vec<ProviderView>,
}

pub fn config_path() -> PathBuf {
    store::data_dir().join("ai_config.json")
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn new_id() -> String {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = ID_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("p-{n:x}-{seq:x}")
}

/// 从 Base URL 取主机名，作为迁移档案的默认名称。
fn host_label(base_url: &str) -> String {
    let trimmed = base_url.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("").trim();
    if host.is_empty() {
        "默认配置".to_string()
    } else {
        host.to_string()
    }
}

fn normalize_provider(mut p: Provider) -> Provider {
    p.id = p.id.trim().to_string();
    p.name = p.name.trim().to_string();
    p.base_url = p.base_url.trim().trim_end_matches('/').to_string();
    p.model = p.model.trim().to_string();
    p.updated_at = p.updated_at.trim().to_string();
    p
}

fn normalize_file(mut file: FileV2) -> FileV2 {
    file.version = FILE_VERSION;
    file.providers = file.providers.into_iter().map(normalize_provider).collect();
    file.providers.retain(|p| !p.id.is_empty());
    let active = file.active_id.trim().to_string();
    let valid = file.providers.iter().any(|p| p.id == active);
    file.active_id = if valid {
        active
    } else {
        file.providers.first().map(|p| p.id.clone()).unwrap_or_default()
    };
    file
}

fn migrate_v1(value: &Value) -> Result<FileV2, String> {
    let base_url = value
        .get("base_url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let model = value
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let api_key = value
        .get("api_key")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if base_url.is_empty() && model.is_empty() && api_key.trim().is_empty() {
        return Ok(FileV2::default());
    }
    let provider = Provider {
        id: "default".to_string(),
        name: host_label(&base_url),
        base_url,
        model,
        api_key,
        updated_at: now_rfc3339(),
    };
    Ok(normalize_file(FileV2 {
        version: FILE_VERSION,
        active_id: provider.id.clone(),
        providers: vec![provider],
    }))
}

fn parse_text(text: &str) -> Result<FileV2, String> {
    if text.trim().is_empty() {
        return Ok(FileV2::default());
    }
    let value: Value = serde_json::from_str(text).map_err(|e| {
        format!("ai_config.json 已损坏（{e}）；请修复或删除该文件后重新配置（不会自动清空）")
    })?;
    if !value.is_object() {
        return Err(
            "ai_config.json 结构无法识别（顶层不是对象）；请修复或删除后重新配置".to_string(),
        );
    }
    if value.get("providers").is_some() {
        let file: FileV2 = serde_json::from_value(value.clone()).map_err(|e| {
            format!("ai_config.json 档案结构无效（{e}）；请修复或删除后重新配置")
        })?;
        return Ok(normalize_file(file));
    }
    if value.get("base_url").is_some()
        || value.get("model").is_some()
        || value.get("api_key").is_some()
        || value.get("version").is_some()
    {
        return migrate_v1(&value);
    }
    Err(
        "ai_config.json 结构无法识别（缺少 providers/base_url 字段）；请修复或删除后重新配置"
            .to_string(),
    )
}

/// 读取档案文件；文件不存在视为空档案。
pub fn load_from(path: &Path) -> Result<FileV2, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse_text(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(FileV2::default()),
        Err(e) => Err(format!("读取 ai_config.json 失败：{e}")),
    }
}

pub fn load() -> Result<FileV2, String> {
    load_from(&config_path())
}

pub fn save_to(path: &Path, file: &FileV2) -> Result<(), String> {
    let normalized = normalize_file(file.clone());
    let text = serde_json::to_string_pretty(&normalized).map_err(|e| e.to_string())?;
    store::write_atomic(path, text.as_bytes())
        .map_err(|e| format!("写入 ai_config.json 失败：{e:#}"))
}

/// 当前档案；读取失败或不存在时返回空档案（调用方按未配置处理）。
pub fn active_or_default() -> Provider {
    load().ok().and_then(|f| f.active().cloned()).unwrap_or_default()
}

fn find_provider(file: &FileV2, id: &str) -> Result<Provider, String> {
    file.providers
        .iter()
        .find(|p| p.id == id)
        .cloned()
        .ok_or_else(|| "所选接口档案不存在，请刷新后重试".to_string())
}

pub fn to_view(file: &FileV2) -> ProvidersView {
    ProvidersView {
        active_id: file.active_id.clone(),
        providers: file
            .providers
            .iter()
            .map(|p| ProviderView {
                id: p.id.clone(),
                name: p.name.clone(),
                base_url: p.base_url.clone(),
                model: p.model.clone(),
                has_key: !p.api_key.trim().is_empty(),
                updated_at: p.updated_at.clone(),
            })
            .collect(),
    }
}

pub fn view() -> Result<ProvidersView, String> {
    Ok(to_view(&load()?))
}

fn next_unique_id(file: &FileV2) -> String {
    let mut id = new_id();
    while file.providers.iter().any(|p| p.id == id) {
        id = new_id();
    }
    id
}

/// 新建/更新档案（可注入路径，测试用）。
pub fn save_provider_to(path: &Path, input: ProviderInput) -> Result<ProvidersView, String> {
    let name = input.name.trim().to_string();
    let base_url = input.base_url.trim().trim_end_matches('/').to_string();
    let model = input.model.trim().to_string();
    if name.is_empty() {
        return Err("请填写档案名称".to_string());
    }
    if base_url.is_empty() {
        return Err("请填写 API Base URL".to_string());
    }
    let api_key = input.api_key.trim().to_string();
    let validated = ai_endpoint::validate_ai_target(&base_url, !api_key.is_empty())?;
    let input_id = input.id.trim().to_string();

    let _guard = FILE_LOCK.lock().map_err(|_| "档案写入锁异常".to_string())?;
    let mut file = load_from(path)?;
    let id = if input_id.is_empty() {
        next_unique_id(&file)
    } else {
        input_id
    };
    let existing = file.providers.iter().position(|p| p.id == id);
    let provider = match existing {
        Some(idx) => {
            let old = file.providers[idx].clone();
            // 换 Base URL 且 Key 留空：拒绝复用旧 Key，避免把凭据发往新主机。
            if api_key.is_empty()
                && !old.base_url.is_empty()
                && old.base_url != validated
                && !old.api_key.trim().is_empty()
            {
                return Err(
                    "Base URL 已修改：请重新填写该地址对应的 API Key（不会复用原档案的 Key）"
                        .to_string(),
                );
            }
            let final_key = if api_key.is_empty() { old.api_key } else { api_key };
            // 复用旧 Key 时也必须按最终有 Key 状态重跑目标地址校验（拦截遗留 http:// + 已存 Key）。
            let validated = ai_endpoint::validate_ai_target(&base_url, !final_key.trim().is_empty())?;
            Provider {
                id: id.clone(),
                name,
                base_url: validated,
                model,
                api_key: final_key,
                updated_at: now_rfc3339(),
            }
        }
        None => Provider {
            id: id.clone(),
            name,
            base_url: validated,
            model,
            api_key,
            updated_at: now_rfc3339(),
        },
    };
    match existing {
        Some(idx) => file.providers[idx] = provider,
        None => file.providers.push(provider),
    }
    if file.active_id.trim().is_empty() || !file.providers.iter().any(|p| p.id == file.active_id) {
        file.active_id = id;
    }
    save_to(path, &file)?;
    Ok(to_view(&file))
}

pub fn save_provider(input: ProviderInput) -> Result<ProvidersView, String> {
    save_provider_to(&config_path(), input)
}

/// 删除档案；删除当前档案时回退到剩余第一个（没有则空）。
pub fn delete_provider_to(path: &Path, id: &str) -> Result<ProvidersView, String> {
    let id = id.trim();
    if id.is_empty() {
        return Err("缺少档案 id".to_string());
    }
    let _guard = FILE_LOCK.lock().map_err(|_| "档案写入锁异常".to_string())?;
    let mut file = load_from(path)?;
    if !file.providers.iter().any(|p| p.id == id) {
        return Err("所选接口档案不存在，请刷新后重试".to_string());
    }
    file.providers.retain(|p| p.id != id);
    if file.active_id == id {
        file.active_id = file.providers.first().map(|p| p.id.clone()).unwrap_or_default();
    }
    save_to(path, &file)?;
    Ok(to_view(&file))
}

pub fn delete_provider(id: &str) -> Result<ProvidersView, String> {
    delete_provider_to(&config_path(), id)
}

pub fn set_active_to(path: &Path, id: &str) -> Result<ProvidersView, String> {
    let id = id.trim();
    let _guard = FILE_LOCK.lock().map_err(|_| "档案写入锁异常".to_string())?;
    let mut file = load_from(path)?;
    if !file.providers.iter().any(|p| p.id == id) {
        return Err("所选接口档案不存在，请刷新后重试".to_string());
    }
    file.active_id = id.to_string();
    save_to(path, &file)?;
    Ok(to_view(&file))
}

pub fn set_active(id: &str) -> Result<ProvidersView, String> {
    set_active_to(&config_path(), id)
}

/// 纯解析：给定档案文件，决定一次请求的 (base_url, api_key, model)。
fn resolve_with(
    file: &FileV2,
    provider_id: Option<&str>,
    base_url: &str,
    api_key: &str,
    model: &str,
) -> Result<(String, String, String), String> {
    let explicit_base = base_url.trim().trim_end_matches('/').to_string();
    let provider = match provider_id.map(str::trim).filter(|id| !id.is_empty()) {
        Some(id) => find_provider(file, id)?,
        None => file.active().cloned().unwrap_or_default(),
    };
    let base_changed = !explicit_base.is_empty() && explicit_base != provider.base_url;
    let final_base = if explicit_base.is_empty() {
        provider.base_url
    } else {
        explicit_base
    };
    let explicit_key = api_key.trim().to_string();
    let final_key = if explicit_key.is_empty() {
        if base_changed && !provider.api_key.trim().is_empty() {
            return Err(
                "Base URL 已修改：请重新填写该地址对应的 API Key（不会复用原档案的 Key）"
                    .to_string(),
            );
        }
        provider.api_key
    } else {
        explicit_key
    };
    let final_model = if model.trim().is_empty() {
        provider.model
    } else {
        model.trim().to_string()
    };
    Ok((final_base, final_key, final_model))
}

pub fn resolve_request(
    provider_id: Option<&str>,
    base_url: &str,
    api_key: &str,
    model: &str,
) -> Result<(String, String, String), String> {
    let file = load()?;
    resolve_with(&file, provider_id, base_url, api_key, model)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scratch(tag: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("ai-providers-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建测试目录");
        dir
    }

    fn fixture_key(tag: &str) -> String {
        format!("{}{}", "fixture", tag)
    }

    fn sample_file() -> FileV2 {
        FileV2 {
            version: 2,
            active_id: "a".into(),
            providers: vec![
                Provider {
                    id: "a".into(),
                    name: "A".into(),
                    base_url: "https://a.example.com".into(),
                    api_key: fixture_key("a"),
                    model: "m-a".into(),
                    updated_at: String::new(),
                },
                Provider {
                    id: "b".into(),
                    name: "B".into(),
                    base_url: "https://b.example.com".into(),
                    api_key: String::new(),
                    model: String::new(),
                    updated_at: String::new(),
                },
            ],
        }
    }

    #[test]
    fn migrates_v1_single_config_and_keeps_key() {
        let dir = scratch("migrate");
        let path = dir.join("ai_config.json");
        std::fs::write(
            &path,
            serde_json::to_string(&json!({
                "base_url":"https://opencode.ai/zen/go/v1/",
                "model":"deepseek-v4.1-flash",
                "api_key": fixture_key("old")
            }))
            .unwrap(),
        )
        .unwrap();
        let file = load_from(&path).unwrap();
        assert_eq!(file.version, FILE_VERSION);
        assert_eq!(file.providers.len(), 1);
        let p = &file.providers[0];
        assert_eq!(p.id, "default");
        assert_eq!(p.name, "opencode.ai");
        assert_eq!(p.base_url, "https://opencode.ai/zen/go/v1");
        assert_eq!(p.model, "deepseek-v4.1-flash");
        assert_eq!(p.api_key, fixture_key("old"));
        assert_eq!(file.active_id, "default");
    }

    #[test]
    fn missing_file_is_empty_and_v2_roundtrips() {
        let dir = scratch("roundtrip");
        let path = dir.join("ai_config.json");
        assert!(load_from(&path).unwrap().providers.is_empty());
        save_to(&path, &sample_file()).unwrap();
        let back = load_from(&path).unwrap();
        assert_eq!(back.active_id, "a");
        assert_eq!(back.providers[0].api_key, fixture_key("a"));
    }

    #[test]
    fn corrupted_file_reports_error_instead_of_clearing() {
        let dir = scratch("corrupt");
        let path = dir.join("ai_config.json");
        std::fs::write(&path, "{not json").unwrap();
        let err = load_from(&path).unwrap_err();
        assert!(err.contains("已损坏"), "错误应说明损坏：{err}");
        std::fs::write(&path, json!({"foo": 1}).to_string()).unwrap();
        assert!(load_from(&path).is_err());
    }

    #[test]
    fn view_hides_key_and_reports_has_key() {
        let view = to_view(&sample_file());
        let text = serde_json::to_string(&view).unwrap();
        assert!(!text.contains(&fixture_key("a")), "视图不得包含 Key：{text}");
        assert!(view.providers[0].has_key);
        assert!(!view.providers[1].has_key);
    }

    #[test]
    fn save_new_provider_sets_first_active_and_generates_unique_id() {
        let dir = scratch("save-new");
        let path = dir.join("ai_config.json");
        let view = save_provider_to(
            &path,
            ProviderInput {
                id: String::new(),
                name: " 我的接口 ".into(),
                base_url: "https://api.example.com/v1/".into(),
                api_key: fixture_key("new"),
                model: "m1".into(),
            },
        )
        .unwrap();
        assert_eq!(view.providers.len(), 1);
        assert!(view.providers[0].id.starts_with("p-"));
        assert_eq!(view.providers[0].name, "我的接口");
        assert_eq!(view.providers[0].base_url, "https://api.example.com/v1");
        assert!(view.providers[0].has_key);
        assert_eq!(view.active_id, view.providers[0].id);
        let view2 = save_provider_to(
            &path,
            ProviderInput {
                id: String::new(),
                name: "第二条".into(),
                base_url: "https://api2.example.com".into(),
                api_key: String::new(),
                model: String::new(),
            },
        )
        .unwrap();
        assert_ne!(view2.providers[0].id, view2.providers[1].id);
        assert_eq!(view2.active_id, view.providers[0].id, "新增非当前档案不应改当前");
    }

    #[test]
    fn save_existing_with_blank_key_keeps_key_and_base_change_blocks_reuse() {
        let dir = scratch("save-existing");
        let path = dir.join("ai_config.json");
        save_to(&path, &sample_file()).unwrap();
        let view = save_provider_to(
            &path,
            ProviderInput {
                id: "a".into(),
                name: "A2".into(),
                base_url: "https://a.example.com".into(),
                api_key: String::new(),
                model: "m2".into(),
            },
        )
        .unwrap();
        assert!(view.providers[0].has_key);
        let err = save_provider_to(
            &path,
            ProviderInput {
                id: "a".into(),
                name: "A3".into(),
                base_url: "https://other.example.com".into(),
                api_key: String::new(),
                model: String::new(),
            },
        )
        .unwrap_err();
        assert!(err.contains("不会复用原档案的 Key"), "{err}");
    }

    #[test]
    fn delete_active_falls_back_to_first_remaining_and_last_leaves_empty() {
        let dir = scratch("delete");
        let path = dir.join("ai_config.json");
        save_to(&path, &sample_file()).unwrap();
        let view = delete_provider_to(&path, "a").unwrap();
        assert_eq!(view.active_id, "b");
        let view = delete_provider_to(&path, "b").unwrap();
        assert!(view.active_id.is_empty());
        assert!(view.providers.is_empty());
    }

    #[test]
    fn set_active_requires_existing_provider() {
        let dir = scratch("active");
        let path = dir.join("ai_config.json");
        save_to(&path, &sample_file()).unwrap();
        let view = set_active_to(&path, "b").unwrap();
        assert_eq!(view.active_id, "b");
        assert!(set_active_to(&path, "nope").is_err());
    }

    #[test]
    fn resolve_prefers_explicit_and_blocks_credential_reuse_across_hosts() {
        let file = sample_file();
        // 当前档案 + 默认参数
        let (b, k, m) = resolve_with(&file, None, "", "", "").unwrap();
        assert_eq!((b.as_str(), k.as_str(), m.as_str()), ("https://a.example.com", fixture_key("a").as_str(), "m-a"));
        // 显式档案
        let (b, k, _m) = resolve_with(&file, Some("b"), "", "", "").unwrap();
        assert_eq!((b.as_str(), k.as_str()), ("https://b.example.com", ""));
        // 同一 base + 空 key → 复用档案 key
        let (_b, k, _m) = resolve_with(&file, Some("a"), "https://a.example.com/", "", "").unwrap();
        assert_eq!(k, fixture_key("a"));
        // 换 base + 空 key → 拒绝复用
        let err = resolve_with(&file, Some("a"), "https://other.example.com", "", "").unwrap_err();
        assert!(err.contains("不会复用原档案的 Key"), "{err}");
        // 换 base + 显式 key → 允许
        let (b, k, _m) =
            resolve_with(&file, Some("a"), "https://other.example.com", &fixture_key("new"), "").unwrap();
        assert_eq!((b.as_str(), k.as_str()), ("https://other.example.com", fixture_key("new").as_str()));
    }

    #[test]
    fn save_rejects_private_host() {
        let dir = scratch("ssrf");
        let path = dir.join("ai_config.json");
        let err = save_provider_to(
            &path,
            ProviderInput {
                id: String::new(),
                name: "本地".into(),
                base_url: "http://127.0.0.1:11434/v1".into(),
                api_key: fixture_key("x"),
                model: String::new(),
            },
        )
        .unwrap_err();
        assert!(err.contains("SSRF") || err.contains("本机或内网"), "{err}");
    }

    #[test]
    fn save_rejects_legacy_http_provider_when_reusing_stored_key() {
        let dir = scratch("legacy-http-key");
        let path = dir.join("ai_config.json");
        let legacy = FileV2 {
            version: FILE_VERSION,
            active_id: "legacy".into(),
            providers: vec![Provider {
                id: "legacy".into(),
                name: "旧档案".into(),
                base_url: "http://legacy.example.com/v1".into(),
                api_key: fixture_key("stored"),
                model: "m1".into(),
                updated_at: "2026-01-01T00:00:00Z".into(),
            }],
        };
        save_to(&path, &legacy).unwrap();
        let err = save_provider_to(
            &path,
            ProviderInput {
                id: "legacy".into(),
                name: "改名后".into(),
                base_url: "http://legacy.example.com/v1".into(),
                api_key: String::new(),
                model: "m2".into(),
            },
        )
        .unwrap_err();
        assert!(err.contains("HTTPS"), "复用已存 Key 的 http:// 档案必须在保存期被拦截：{err}");
    }
}
