//! 拾穗私人投顾配置、投资者画像、风格包与多轮会话持久化（SQLite v4）。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::core::db::ShisuiDb;
use crate::core::store;

pub const DEFAULT_ENGINE_ID: &str = "opencode";
pub const DEFAULT_STYLE_ID: &str = "lidaxiao-value";

pub const BUILTIN_STYLE_IDS: &[&str] = &[
    "lidaxiao-value",
    "beginner-mentor",
    "balanced-defense",
    "macro-cycle",
];

static ID_SEQ: AtomicU64 = AtomicU64::new(1);

fn now_iso() -> String {
    Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

fn next_id(prefix: &str) -> String {
    let mut rnd = [0u8; 6];
    let _ = getrandom::getrandom(&mut rnd);
    let hex: String = rnd.iter().map(|b| format!("{b:02x}")).collect();
    let seq = ID_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}_{}_{seq}_{hex}", Utc::now().timestamp_millis())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvestorProfile {
    #[serde(default = "default_experience")]
    pub experience: String,
    #[serde(default = "default_risk")]
    pub risk_tolerance: String,
    #[serde(default = "default_horizon")]
    pub horizon: String,
    #[serde(default)]
    pub notes: String,
}

fn default_experience() -> String {
    "beginner".to_string()
}
fn default_risk() -> String {
    "steady".to_string()
}
fn default_horizon() -> String {
    "long".to_string()
}

impl Default for InvestorProfile {
    fn default() -> Self {
        Self {
            experience: default_experience(),
            risk_tolerance: default_risk(),
            horizon: default_horizon(),
            notes: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineUserPref {
    #[serde(default)]
    pub custom_path: Option<String>,
    #[serde(default)]
    pub credential_mode: String,
    #[serde(default)]
    pub external_cli_risk_accepted: bool,
    #[serde(default)]
    pub custom_args_template: Option<String>,
    #[serde(default)]
    pub selected_model: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdvisorConfig {
    #[serde(default = "default_engine_id")]
    pub default_engine_id: String,
    #[serde(default = "default_style_id")]
    pub default_style_id: String,
    #[serde(default)]
    pub share_absolute_amounts: bool,
    #[serde(default = "default_true")]
    pub allow_web_search: bool,
    #[serde(default)]
    pub scheduled_task_use_advisor: bool,
    #[serde(default)]
    pub profile: InvestorProfile,
    #[serde(default)]
    pub engines: BTreeMap<String, EngineUserPref>,
}

fn default_engine_id() -> String {
    DEFAULT_ENGINE_ID.to_string()
}
fn default_style_id() -> String {
    DEFAULT_STYLE_ID.to_string()
}
fn default_true() -> bool {
    true
}

impl Default for AdvisorConfig {
    fn default() -> Self {
        let mut engines = BTreeMap::new();
        engines.insert(
            "opencode".to_string(),
            EngineUserPref {
                credential_mode: "shisui_profile".to_string(),
                ..Default::default()
            },
        );
        Self {
            default_engine_id: DEFAULT_ENGINE_ID.to_string(),
            default_style_id: DEFAULT_STYLE_ID.to_string(),
            share_absolute_amounts: false,
            allow_web_search: true,
            scheduled_task_use_advisor: false,
            profile: InvestorProfile::default(),
            engines,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdvisorStyleInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub builtin: bool,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdvisorSessionRow {
    pub id: String,
    pub report_date: Option<String>,
    pub engine_id: String,
    pub external_session_id: Option<String>,
    pub style_id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdvisorMessageRow {
    pub id: String,
    pub session_id: String,
    pub role: String,
    pub content: String,
    pub meta_json: Option<String>,
    pub created_at: String,
}

#[derive(Serialize, Deserialize)]
struct CustomStyleFile {
    id: String,
    name: String,
    description: String,
    body: String,
}

fn sanitize_config(cfg: &AdvisorConfig) -> AdvisorConfig {
    let mut out = cfg.clone();
    let engine_norm = out.default_engine_id.trim().to_ascii_lowercase();
    if engine_norm.is_empty() || engine_norm == "builtin_api" {
        out.default_engine_id = DEFAULT_ENGINE_ID.to_string();
    } else {
        out.default_engine_id = engine_norm;
    }
    if out.default_style_id.trim().is_empty() {
        out.default_style_id = DEFAULT_STYLE_ID.to_string();
    } else {
        out.default_style_id = out.default_style_id.trim().to_ascii_lowercase();
    }
    if !matches!(
        out.profile.experience.as_str(),
        "beginner" | "intermediate" | "experienced"
    ) {
        out.profile.experience = "beginner".to_string();
    }
    if !matches!(
        out.profile.risk_tolerance.as_str(),
        "conservative" | "steady" | "balanced" | "aggressive"
    ) {
        out.profile.risk_tolerance = "steady".to_string();
    }
    if !matches!(out.profile.horizon.as_str(), "short" | "medium" | "long") {
        out.profile.horizon = "long".to_string();
    }
    out.profile.notes = out.profile.notes.chars().take(1200).collect();
    out.engines.entry("opencode".to_string()).or_default();
    for pref in out.engines.values_mut() {
        pref.credential_mode = match pref.credential_mode.trim() {
            "shisui_profile" | "sync_shisui" => "shisui_profile".to_string(),
            "engine_native" | "cli_own" => "engine_native".to_string(),
            _ => "shisui_profile".to_string(),
        };
        if let Some(ref p) = pref.custom_path {
            let trimmed = p.trim();
            pref.custom_path = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            };
        }
        if let Some(ref tpl) = pref.custom_args_template {
            let trimmed = tpl.trim();
            pref.custom_args_template = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            };
        }
        pref.selected_model = pref
            .selected_model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.chars().any(|c| c.is_control()))
            .map(|s| s.chars().take(160).collect());
        pref.reasoning_effort = pref
            .reasoning_effort
            .as_deref()
            .map(str::trim)
            .filter(|s| {
                !s.is_empty()
                    && !s.eq_ignore_ascii_case("default")
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            })
            .map(|s| s.chars().take(32).collect());
    }
    out
}

/// 检查新配置是否修改了桌面专有安全敏感字段（自定义可执行路径、参数模板或外部 CLI 风险确认）。
pub fn has_privileged_engine_mutation(
    existing: &AdvisorConfig,
    incoming: &AdvisorConfig,
) -> bool {
    let clean_existing = sanitize_config(existing);
    let clean_incoming = sanitize_config(incoming);
    let mut all_keys = std::collections::BTreeSet::new();
    for k in clean_existing.engines.keys() {
        all_keys.insert(k.clone());
    }
    for k in clean_incoming.engines.keys() {
        all_keys.insert(k.clone());
    }
    for key in all_keys {
        let old = clean_existing.engines.get(&key).cloned().unwrap_or_default();
        let new = clean_incoming.engines.get(&key).cloned().unwrap_or_default();
        if old.custom_path != new.custom_path
            || old.custom_args_template != new.custom_args_template
            || old.external_cli_risk_accepted != new.external_cli_risk_accepted
        {
            return true;
        }
    }
    false
}

pub fn load_advisor_config_at(dir: &Path) -> Result<AdvisorConfig, String> {
    let db = ShisuiDb::open_at(dir)?;
    let raw: Option<String> = db
        .conn()
        .query_row(
            "SELECT config_json FROM advisor_config WHERE id = 1;",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| format!("读取投顾配置失败：{e}"))?;
    match raw {
        Some(json) => {
            let parsed: AdvisorConfig =
                serde_json::from_str(&json).map_err(|e| format!("解析投顾配置 JSON 失败：{e}"))?;
            Ok(sanitize_config(&parsed))
        }
        None => Ok(AdvisorConfig::default()),
    }
}

pub fn save_advisor_config_at(dir: &Path, cfg: &AdvisorConfig) -> Result<AdvisorConfig, String> {
    let clean = sanitize_config(cfg);
    let json =
        serde_json::to_string(&clean).map_err(|e| format!("序列化投顾配置失败：{e}"))?;
    let db = ShisuiDb::open_at(dir)?;
    db.conn()
        .execute(
            "INSERT INTO advisor_config(id, config_json, updated_at) VALUES(1, ?1, ?2)
             ON CONFLICT(id) DO UPDATE SET config_json = excluded.config_json, updated_at = excluded.updated_at;",
            params![json, now_iso()],
        )
        .map_err(|e| format!("保存投顾配置失败：{e}"))?;
    Ok(clean)
}

pub fn validate_custom_style_id(raw: &str) -> Result<String, String> {
    let id = raw.trim();
    if id.len() < 2 || id.len() > 40 {
        return Err("风格 ID 长度须为 2–40 个字符（小写字母、数字、连字符）".to_string());
    }
    let bytes = id.as_bytes();
    if !bytes[0].is_ascii_lowercase() && !bytes[0].is_ascii_digit() {
        return Err("风格 ID 必须以小写字母或数字开头".to_string());
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
    {
        return Err("风格 ID 仅允许小写字母、数字与连字符".to_string());
    }
    if BUILTIN_STYLE_IDS.contains(&id) {
        return Err(format!("内置风格 {id} 不允许覆盖或删除"));
    }
    Ok(id.to_string())
}

pub const PLUGIN_JS_SOURCE: &str = include_str!("../../../plugins/shisui-advisor/plugin.js");
pub const DAILY_REPORT_PROMPT: &str =
    include_str!("../../../shisui-agent/skills/daily-report/SKILL.md");
pub const BLINDSPOT_AUDIT_PROMPT: &str =
    include_str!("../../../shisui-agent/skills/blindspot-audit/SKILL.md");

pub fn strip_markdown_frontmatter(raw: &str) -> &str {
    let trimmed = raw.trim_start_matches('\u{feff}').trim_start();
    let Some(rest) = trimmed
        .strip_prefix("---\r\n")
        .or_else(|| trimmed.strip_prefix("---\n"))
    else {
        return trimmed;
    };
    let mut offset = 0usize;
    for line in rest.split_inclusive('\n') {
        offset += line.len();
        if line.trim() == "---" {
            return rest[offset..].trim_start();
        }
    }
    trimmed
}

fn read_hot_asset_text(path: &Path) -> Option<String> {
    if path.as_os_str().is_empty() {
        return None;
    }
    let meta = std::fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > 512 * 1024 {
        return None;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x0400 != 0 {
            return None;
        }
    }
    let text = std::fs::read_to_string(path).ok()?;
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

pub fn load_hot_skill(dir: &Path, skill_name: &str, fallback: &str) -> String {
    let candidates = [
        dir.join("agent").join("skills").join(skill_name).join("SKILL.md"),
        std::env::current_exe()
            .ok()
            .and_then(|p| {
                p.parent()
                    .map(|d| d.join("agent").join("skills").join(skill_name).join("SKILL.md"))
            })
            .unwrap_or_default(),
    ];
    for c in candidates {
        if let Some(text) = read_hot_asset_text(&c) {
            return strip_markdown_frontmatter(&text).trim().to_string();
        }
    }
    strip_markdown_frontmatter(fallback).trim().to_string()
}

fn load_hot_style(dir: &Path, id: &str, fallback: &str) -> String {
    let candidates = [
        dir.join("agent").join("styles").join(format!("{id}.md")),
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("agent").join("styles").join(format!("{id}.md"))))
            .unwrap_or_default(),
    ];
    for c in candidates {
        if let Some(text) = read_hot_asset_text(&c) {
            return text;
        }
    }
    fallback.to_string()
}

fn builtin_styles(dir: &Path) -> Vec<AdvisorStyleInfo> {
    vec![
        AdvisorStyleInfo {
            id: "lidaxiao-value".to_string(),
            name: "李大霄书籍稳健价值风".to_string(),
            description: "估值锚、股债性价比、大众情绪逆向、核心宽基与稳健心态纪律".to_string(),
            builtin: true,
            body: load_hot_style(
                dir,
                "lidaxiao-value",
                include_str!("../../../shisui-agent/styles/lidaxiao-value.md"),
            ),
        },
        AdvisorStyleInfo {
            id: "beginner-mentor".to_string(),
            name: "新手白话启蒙风".to_string(),
            description: "大白话翻译当日市场变化、自动解释专业术语、提前点出新手情绪坑".to_string(),
            builtin: true,
            body: load_hot_style(
                dir,
                "beginner-mentor",
                include_str!("../../../shisui-agent/styles/beginner-mentor.md"),
            ),
        },
        AdvisorStyleInfo {
            id: "balanced-defense".to_string(),
            name: "均衡防守与配置风".to_string(),
            description: "聚焦组合回撤控制、资产相关性分散、股债再平衡与纪律边界".to_string(),
            builtin: true,
            body: load_hot_style(
                dir,
                "balanced-defense",
                include_str!("../../../shisui-agent/styles/balanced-defense.md"),
            ),
        },
        AdvisorStyleInfo {
            id: "macro-cycle".to_string(),
            name: "宏观政策与景气追踪风".to_string(),
            description: "结合联网检索的宏观数据、政策表态、海外利率与板块景气周期".to_string(),
            builtin: true,
            body: load_hot_style(
                dir,
                "macro-cycle",
                include_str!("../../../shisui-agent/styles/macro-cycle.md"),
            ),
        },
    ]
}

fn custom_styles_dir(dir: &Path) -> PathBuf {
    dir.join("advisor_styles")
}

pub fn list_styles_at(dir: &Path) -> Result<Vec<AdvisorStyleInfo>, String> {
    let mut styles = builtin_styles(dir);
    let custom_dir = custom_styles_dir(dir);
    if custom_dir.is_dir() {
        let mut custom = Vec::new();
        let entries = std::fs::read_dir(&custom_dir)
            .map_err(|e| format!("读取自定义风格目录失败：{e}"))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(parsed) = serde_json::from_str::<CustomStyleFile>(&text) else {
                continue;
            };
            if validate_custom_style_id(&parsed.id).is_err() {
                continue;
            }
            custom.push(AdvisorStyleInfo {
                id: parsed.id,
                name: parsed.name,
                description: parsed.description,
                builtin: false,
                body: parsed.body,
            });
        }
        custom.sort_by(|a, b| a.id.cmp(&b.id));
        styles.extend(custom);
    }
    Ok(styles)
}

pub fn resolve_style_at(dir: &Path, style_id: &str) -> Result<AdvisorStyleInfo, String> {
    let styles = list_styles_at(dir)?;
    if let Some(found) = styles.iter().find(|s| s.id == style_id) {
        return Ok(found.clone());
    }
    styles
        .into_iter()
        .find(|s| s.id == DEFAULT_STYLE_ID)
        .ok_or_else(|| "缺少默认顾问风格".to_string())
}

pub fn save_custom_style_at(
    dir: &Path,
    id: &str,
    name: &str,
    description: &str,
    body: &str,
) -> Result<AdvisorStyleInfo, String> {
    let clean_id = validate_custom_style_id(id)?;
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err("风格名称不能为空".to_string());
    }
    let clean_body = body.trim();
    if clean_body.is_empty() {
        return Err("风格说明正文不能为空".to_string());
    }
    let style_dir = custom_styles_dir(dir);
    std::fs::create_dir_all(&style_dir).map_err(|e| format!("创建风格目录失败：{e}"))?;
    let payload = CustomStyleFile {
        id: clean_id.clone(),
        name: clean_name.chars().take(60).collect(),
        description: description.trim().chars().take(200).collect(),
        body: clean_body.chars().take(16000).collect(),
    };
    let bytes = serde_json::to_vec_pretty(&payload)
        .map_err(|e| format!("序列化自定义风格失败：{e}"))?;
    store::write_atomic(&style_dir.join(format!("{clean_id}.json")), &bytes)
        .map_err(|e| format!("保存自定义风格失败：{e:#}"))?;
    Ok(AdvisorStyleInfo {
        id: payload.id,
        name: payload.name,
        description: payload.description,
        builtin: false,
        body: payload.body,
    })
}

pub fn delete_custom_style_at(dir: &Path, id: &str) -> Result<(), String> {
    let clean_id = validate_custom_style_id(id)?;
    let path = custom_styles_dir(dir).join(format!("{clean_id}.json"));
    if path.is_file() {
        std::fs::remove_file(&path).map_err(|e| format!("删除自定义风格失败：{e}"))?;
    }
    Ok(())
}

pub fn create_session_at(
    dir: &Path,
    report_date: Option<&str>,
    engine_id: &str,
    style_id: &str,
    title: &str,
) -> Result<AdvisorSessionRow, String> {
    let db = ShisuiDb::open_at(dir)?;
    let id = next_id("advs");
    let now = now_iso();
    let report_date_clean = report_date
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let title_clean: String = title.trim().chars().take(120).collect();
    let title_final = if title_clean.is_empty() {
        match &report_date_clean {
            Some(d) => format!("{d} 每日研判追问"),
            None => "私人投顾自由咨询".to_string(),
        }
    } else {
        title_clean
    };
    db.conn()
        .execute(
            "INSERT INTO advisor_sessions
                (id, report_date, engine_id, external_session_id, style_id, title, created_at, updated_at)
             VALUES (?1, ?2, ?3, NULL, ?4, ?5, ?6, ?7);",
            params![
                id,
                report_date_clean,
                engine_id.trim(),
                style_id.trim(),
                title_final,
                now,
                now
            ],
        )
        .map_err(|e| format!("创建投顾会话失败：{e}"))?;
    Ok(AdvisorSessionRow {
        id,
        report_date: report_date_clean,
        engine_id: engine_id.trim().to_string(),
        external_session_id: None,
        style_id: style_id.trim().to_string(),
        title: title_final,
        created_at: now.clone(),
        updated_at: now,
    })
}

#[allow(dead_code)]
pub fn get_session_at(dir: &Path, session_id: &str) -> Result<Option<AdvisorSessionRow>, String> {
    let db = ShisuiDb::open_at(dir)?;
    db.conn()
        .query_row(
            "SELECT id, report_date, engine_id, external_session_id, style_id, title, created_at, updated_at
             FROM advisor_sessions WHERE id = ?1;",
            params![session_id.trim()],
            |r| {
                Ok(AdvisorSessionRow {
                    id: r.get(0)?,
                    report_date: r.get(1)?,
                    engine_id: r.get(2)?,
                    external_session_id: r.get(3)?,
                    style_id: r.get(4)?,
                    title: r.get(5)?,
                    created_at: r.get(6)?,
                    updated_at: r.get(7)?,
                })
            },
        )
        .optional()
        .map_err(|e| format!("读取投顾会话失败：{e}"))
}

#[allow(dead_code)]
pub fn list_sessions_at(
    dir: &Path,
    report_date: Option<&str>,
) -> Result<Vec<AdvisorSessionRow>, String> {
    let db = ShisuiDb::open_at(dir)?;
    let filter = report_date.map(str::trim).filter(|s| !s.is_empty());
    let mut rows = Vec::new();
    if let Some(day) = filter {
        let mut stmt = db
            .conn()
            .prepare(
                "SELECT id, report_date, engine_id, external_session_id, style_id, title, created_at, updated_at
                 FROM advisor_sessions WHERE report_date = ?1 ORDER BY updated_at DESC, id DESC LIMIT 50;",
            )
            .map_err(|e| format!("查询投顾会话失败：{e}"))?;
        let iter = stmt
            .query_map(params![day], |r| {
                Ok(AdvisorSessionRow {
                    id: r.get(0)?,
                    report_date: r.get(1)?,
                    engine_id: r.get(2)?,
                    external_session_id: r.get(3)?,
                    style_id: r.get(4)?,
                    title: r.get(5)?,
                    created_at: r.get(6)?,
                    updated_at: r.get(7)?,
                })
            })
            .map_err(|e| format!("读取投顾会话列表失败：{e}"))?;
        for item in iter {
            rows.push(item.map_err(|e| format!("解析会话行失败：{e}"))?);
        }
    } else {
        let mut stmt = db
            .conn()
            .prepare(
                "SELECT id, report_date, engine_id, external_session_id, style_id, title, created_at, updated_at
                 FROM advisor_sessions ORDER BY updated_at DESC, id DESC LIMIT 50;",
            )
            .map_err(|e| format!("查询投顾会话失败：{e}"))?;
        let iter = stmt
            .query_map([], |r| {
                Ok(AdvisorSessionRow {
                    id: r.get(0)?,
                    report_date: r.get(1)?,
                    engine_id: r.get(2)?,
                    external_session_id: r.get(3)?,
                    style_id: r.get(4)?,
                    title: r.get(5)?,
                    created_at: r.get(6)?,
                    updated_at: r.get(7)?,
                })
            })
            .map_err(|e| format!("读取投顾会话列表失败：{e}"))?;
        for item in iter {
            rows.push(item.map_err(|e| format!("解析会话行失败：{e}"))?);
        }
    }
    Ok(rows)
}

pub fn update_session_external_id_at(
    dir: &Path,
    session_id: &str,
    external_session_id: Option<&str>,
) -> Result<(), String> {
    let db = ShisuiDb::open_at(dir)?;
    db.conn()
        .execute(
            "UPDATE advisor_sessions SET external_session_id = ?1, updated_at = ?2 WHERE id = ?3;",
            params![external_session_id, now_iso(), session_id.trim()],
        )
        .map_err(|e| format!("更新外部会话 ID 失败：{e}"))?;
    Ok(())
}

pub fn append_message_at(
    dir: &Path,
    session_id: &str,
    role: &str,
    content: &str,
    meta_json: Option<&str>,
) -> Result<AdvisorMessageRow, String> {
    if !matches!(role, "user" | "assistant" | "system_note") {
        return Err(format!("非法消息角色：{role}"));
    }
    let db = ShisuiDb::open_at(dir)?;
    let id = next_id("advm");
    let now = now_iso();
    db.conn()
        .execute(
            "INSERT INTO advisor_messages (id, session_id, role, content, meta_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6);",
            params![id, session_id.trim(), role, content, meta_json, now],
        )
        .map_err(|e| format!("写入投顾消息失败：{e}"))?;
    let _ = db.conn().execute(
        "UPDATE advisor_sessions SET updated_at = ?1 WHERE id = ?2;",
        params![now, session_id.trim()],
    );
    Ok(AdvisorMessageRow {
        id,
        session_id: session_id.trim().to_string(),
        role: role.to_string(),
        content: content.to_string(),
        meta_json: meta_json.map(str::to_string),
        created_at: now,
    })
}

#[allow(dead_code)]
pub fn list_messages_at(dir: &Path, session_id: &str) -> Result<Vec<AdvisorMessageRow>, String> {
    let db = ShisuiDb::open_at(dir)?;
    let mut stmt = db
        .conn()
        .prepare(
            "SELECT id, session_id, role, content, meta_json, created_at
             FROM advisor_messages WHERE session_id = ?1 ORDER BY created_at ASC, id ASC;",
        )
        .map_err(|e| format!("查询投顾消息失败：{e}"))?;
    let iter = stmt
        .query_map(params![session_id.trim()], |r| {
            Ok(AdvisorMessageRow {
                id: r.get(0)?,
                session_id: r.get(1)?,
                role: r.get(2)?,
                content: r.get(3)?,
                meta_json: r.get(4)?,
                created_at: r.get(5)?,
            })
        })
        .map_err(|e| format!("读取投顾消息失败：{e}"))?;
    let mut rows = Vec::new();
    for item in iter {
        rows.push(item.map_err(|e| format!("解析消息行失败：{e}"))?);
    }
    Ok(rows)
}

pub fn delete_session_at(dir: &Path, session_id: &str) -> Result<(), String> {
    let trimmed = session_id.trim();
    let db = ShisuiDb::open_at(dir)?;
    db.conn()
        .execute(
            "DELETE FROM advisor_sessions WHERE id = ?1;",
            params![trimmed],
        )
        .map_err(|e| format!("删除投顾会话失败：{e}"))?;
    // 清理该会话隔离目录（严格校验单段安全标识，防路径穿越）。
    if !trimmed.is_empty()
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        let sess_dir = dir.join("advisor_sessions").join(trimmed);
        if sess_dir.is_dir() {
            let _ = std::fs::remove_dir_all(&sess_dir);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);
    impl Scratch {
        fn new(tag: &str) -> Self {
            let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("target/test-tmp")
                .join(format!("advisor-profile-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn schema_v4_migration_is_idempotent_and_preserves_defaults() {
        let dir = Scratch::new("v4-defaults");
        let cfg = load_advisor_config_at(&dir.0).expect("load default config");
        assert_eq!(cfg.default_engine_id, "opencode");
        assert_eq!(cfg.default_style_id, "lidaxiao-value");
        assert!(!cfg.share_absolute_amounts);
        assert!(cfg.allow_web_search);
        assert!(!cfg.scheduled_task_use_advisor);
        let mut updated = cfg.clone();
        updated.share_absolute_amounts = true;
        updated.profile.notes = "仅接受15%回撤".to_string();
        let saved = save_advisor_config_at(&dir.0, &updated).expect("save config");
        assert!(saved.share_absolute_amounts);
        let reloaded = load_advisor_config_at(&dir.0).expect("reload config");
        assert_eq!(reloaded, saved);
    }

    #[test]
    fn custom_style_id_rejects_traversal_and_builtin_overwrite() {
        let dir = Scratch::new("custom-style");
        for bad in ["../evil", "a/b", "lidaxiao-value", "UPPER", "", "x"] {
            assert!(
                save_custom_style_at(&dir.0, bad, "测试", "简介", "正文").is_err(),
                "非法风格 ID {bad} 必须拒绝"
            );
        }
        assert!(save_custom_style_at(&dir.0, "my-dividend", "红利", "简介", "   ").is_err());
        assert!(delete_custom_style_at(&dir.0, "lidaxiao-value").is_err());

        let created = save_custom_style_at(
            &dir.0,
            "my-dividend-style",
            "红利定投风",
            "关注股息率与分批定投",
            "# 红利定投风\n关注股息率与回撤控制。",
        )
        .expect("create custom style");
        assert!(!created.builtin);
        let styles = list_styles_at(&dir.0).expect("list styles");
        assert!(styles.iter().any(|s| s.id == "lidaxiao-value" && s.builtin));
        assert!(styles.iter().any(|s| s.id == "my-dividend-style" && !s.builtin));

        delete_custom_style_at(&dir.0, "my-dividend-style").expect("delete custom style");
        let after = list_styles_at(&dir.0).expect("list after delete");
        assert!(!after.iter().any(|s| s.id == "my-dividend-style"));
    }

    #[test]
    fn advisor_session_and_message_lifecycle_supports_null_report_date() {
        let dir = Scratch::new("sessions");
        let s_free = create_session_at(&dir.0, None, "opencode", "lidaxiao-value", "周末自由咨询")
            .expect("create free session");
        assert_eq!(s_free.report_date, None);
        let s_day = create_session_at(
            &dir.0,
            Some("2026-12-25"),
            "opencode",
            "beginner-mentor",
            "2026-12-25 研报追问",
        )
        .expect("create daily session");
        assert_eq!(s_day.report_date.as_deref(), Some("2026-12-25"));

        update_session_external_id_at(&dir.0, &s_day.id, Some("oc-sess-42")).unwrap();
        let all = list_sessions_at(&dir.0, None).unwrap();
        assert_eq!(all.len(), 2);
        let by_day = list_sessions_at(&dir.0, Some("2026-12-25")).unwrap();
        assert_eq!(by_day.len(), 1);
        assert_eq!(by_day[0].external_session_id.as_deref(), Some("oc-sess-42"));

        append_message_at(&dir.0, &s_free.id, "user", "我刚买沪深300ETF怎么看", None).unwrap();
        append_message_at(
            &dir.0,
            &s_free.id,
            "assistant",
            "先看估值与仓位纪律。",
            Some(r#"{"engine":"opencode"}"#),
        )
        .unwrap();
        let msgs = list_messages_at(&dir.0, &s_free.id).unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].role, "user");
        assert_eq!(msgs[1].role, "assistant");

        delete_session_at(&dir.0, &s_free.id).unwrap();
        assert!(list_messages_at(&dir.0, &s_free.id).unwrap().is_empty());
        assert_eq!(list_sessions_at(&dir.0, None).unwrap().len(), 1);
    }
}
