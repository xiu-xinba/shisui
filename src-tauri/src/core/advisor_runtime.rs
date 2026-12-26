//! CC Switch 式多 CLI 引擎管理器、官方校验安装器、Win32 Job Object 托管与投顾运行时适配器。

use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Cursor, Read as _};
use std::net::TcpListener;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::core::advisor_profile::{AdvisorConfig, EngineUserPref, PLUGIN_JS_SOURCE};
use crate::core::{ai_endpoint, ai_providers, store};

const MAX_ENGINE_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;
const GITHUB_API_UA: &str = "Shisui-Advisor/1.5";
const MANAGED_RUNTIMES_DIR: &str = "runtimes";

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdvisorEngineId {
    OpenCode,
    Omp,
    CustomCli,
}

impl AdvisorEngineId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenCode => "opencode",
            Self::Omp => "omp",
            Self::CustomCli => "custom_cli",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "opencode" => Ok(Self::OpenCode),
            "omp" => Ok(Self::Omp),
            "custom_cli" => Ok(Self::CustomCli),
            "builtin_api" => Err(
                "已移除内置 AI 接口通道，请默认使用 OpenCode CLI（或独立外部 Agent 挂载 shisui-cli mcp）"
                    .to_string(),
            ),
            other => Err(format!("未知投顾引擎 ID：{other}")),
        }
    }

    fn display_name(self) -> &'static str {
        match self {
            Self::OpenCode => "OpenCode CLI（默认推荐）",
            Self::Omp => "OMP (oh-my-pi)",
            Self::CustomCli => "自定义 CLI（含 DSH 预设）",
        }
    }

    fn tier_label(self) -> &'static str {
        match self {
            Self::OpenCode => "tier1",
            Self::Omp | Self::CustomCli => "tier2",
        }
    }

    fn github_repo(self) -> Option<&'static str> {
        match self {
            Self::OpenCode => Some("anomalyco/opencode"),
            Self::Omp => Some("can1357/oh-my-pi"),
            Self::CustomCli => None,
        }
    }

    fn managed_exe_name(self) -> Option<&'static str> {
        match self {
            Self::OpenCode => Some("opencode.exe"),
            Self::Omp => Some("omp.exe"),
            Self::CustomCli => None,
        }
    }

    fn candidate_exe_names(self) -> &'static [&'static str] {
        match self {
            Self::OpenCode => &["opencode.exe", "opencode-cli.exe", "opencode-windows-x64.exe"],
            Self::Omp => &["omp.exe", "omp-windows-x64.exe"],
            Self::CustomCli => &[],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExternalMcpInfo {
    pub cli_path: String,
    pub cli_available: bool,
    pub agent_dir: String,
    pub data_dir: String,
    pub opencode_mcp_json: String,
    pub claude_mcp_json: String,
    pub generic_mcp_json: String,
    pub opencode_cli_cmd: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineInstallState {
    Ready,
    NotInstalled,
    SystemDetected,
    Error,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EngineStatusView {
    pub id: String,
    pub name: String,
    pub tier: String,
    pub recommended: bool,
    pub install_state: EngineInstallState,
    pub source_kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binary_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub active: bool,
    pub server_running: bool,
    pub supports_auto_install: bool,
    pub requires_risk_confirm: bool,
    pub risk_accepted: bool,
    pub credential_mode: String,
    pub notes: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EngineUpdateInfo {
    pub engine_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_version: Option<String>,
    pub has_update: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_name: Option<String>,
    pub checksum_available: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AdvisorStreamEvent {
    Stage {
        run_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
        stage: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        percent: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        downloaded_bytes: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total_bytes: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        speed_bps: Option<u64>,
    },
    Delta {
        run_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
        text: String,
    },
    ToolUse {
        run_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
        tool: String,
        summary: String,
    },
    Done {
        run_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
        text: String,
        degraded: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        degraded_reason: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        external_session_id: Option<String>,
    },
    Error {
        run_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
        message: String,
    },
}

impl AdvisorStreamEvent {
    pub fn stage(
        run_id: impl Into<String>,
        session_id: Option<String>,
        stage: impl Into<String>,
        label: impl Into<String>,
    ) -> Self {
        Self::Stage {
            run_id: run_id.into(),
            session_id,
            stage: stage.into(),
            label: label.into(),
            percent: None,
            downloaded_bytes: None,
            total_bytes: None,
            speed_bps: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdvisorRunMode {
    DailyReport,
    #[allow(dead_code)]
    Chat,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenCodeModelOption {
    pub id: String,
    pub provider_id: String,
    #[serde(default)]
    pub provider_name: String,
    pub model_id: String,
    pub name: String,
    #[serde(default)]
    pub variants: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_variant: Option<String>,
    #[serde(default)]
    pub is_free: bool,
    pub source: String,
}

#[derive(Clone, Debug)]
pub struct AdvisorRunRequest {
    pub run_id: String,
    pub session_id: Option<String>,
    pub engine_id: String,
    pub mode: AdvisorRunMode,
    pub user_prompt: String,
    pub system_instructions: String,
    pub context_path: PathBuf,
    pub session_dir: PathBuf,
    pub external_session_id: Option<String>,
    pub model_id: Option<String>,
    pub reasoning_effort: Option<String>,
    pub session_title: Option<String>,
    pub allow_web_search: bool,
    pub timeout_secs: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdvisorRunResult {
    pub text: String,
    pub engine_id: String,
    pub degraded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub degraded_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_model_id: Option<String>,
}

// ---------- Win32 Job Object 托管（保证主进程退出或丢弃守卫时彻底终止常驻/单次子进程树） ----------

#[cfg(windows)]
mod win_job {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::os::windows::io::AsRawHandle;

    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: u32 = 9;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;

    #[repr(C)]
    #[derive(Default)]
    struct JobObjectBasicLimitInformation {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct IoCounters {
        read_operation_count: u64,
        write_operation_count: u64,
        other_operation_count: u64,
        read_transfer_count: u64,
        write_transfer_count: u64,
        other_transfer_count: u64,
    }

    #[repr(C)]
    #[derive(Default)]
    struct JobObjectExtendedLimitInformation {
        basic_limit_information: JobObjectBasicLimitInformation,
        io_info: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    extern "system" {
        fn CreateJobObjectW(lp_job_attributes: *mut c_void, lp_name: *const u16) -> isize;
        fn SetInformationJobObject(
            h_job: isize,
            job_object_information_class: u32,
            lp_job_object_information: *const c_void,
            cb_job_object_information_length: u32,
        ) -> i32;
        fn AssignProcessToJobObject(h_job: isize, h_process: isize) -> i32;
        fn CloseHandle(h_object: isize) -> i32;
    }

    pub struct Guard {
        handle: isize,
    }

    unsafe impl Send for Guard {}
    unsafe impl Sync for Guard {}

    impl Guard {
        pub fn new() -> Result<Self, String> {
            let handle = unsafe { CreateJobObjectW(std::ptr::null_mut(), std::ptr::null()) };
            if handle == 0 {
                return Err(format!(
                    "创建 Win32 Job Object 失败：{}",
                    std::io::Error::last_os_error()
                ));
            }
            let mut info = JobObjectExtendedLimitInformation::default();
            info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = unsafe {
                SetInformationJobObject(
                    handle,
                    JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                    (&info as *const JobObjectExtendedLimitInformation).cast::<c_void>(),
                    size_of::<JobObjectExtendedLimitInformation>() as u32,
                )
            };
            if ok == 0 {
                let err = std::io::Error::last_os_error();
                unsafe {
                    CloseHandle(handle);
                }
                return Err(format!("配置 Win32 Job Object 失败：{err}"));
            }
            Ok(Self { handle })
        }

        pub fn assign_child(&self, child: &std::process::Child) -> Result<(), String> {
            let h_proc = child.as_raw_handle() as isize;
            let ok = unsafe { AssignProcessToJobObject(self.handle, h_proc) };
            if ok == 0 {
                return Err(format!(
                    "绑定子进程到 Job Object 失败：{}",
                    std::io::Error::last_os_error()
                ));
            }
            Ok(())
        }
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            if self.handle != 0 {
                unsafe {
                    CloseHandle(self.handle);
                }
                self.handle = 0;
            }
        }
    }
}

pub struct JobObjectGuard {
    #[cfg(windows)]
    inner: win_job::Guard,
}

impl JobObjectGuard {
    pub fn new() -> Result<Self, String> {
        #[cfg(windows)]
        {
            Ok(Self {
                inner: win_job::Guard::new()?,
            })
        }
        #[cfg(not(windows))]
        {
            Ok(Self {})
        }
    }

    pub fn assign_child(&self, child: &Child) -> Result<(), String> {
        #[cfg(windows)]
        {
            self.inner.assign_child(child)
        }
        #[cfg(not(windows))]
        {
            let _ = child;
            Ok(())
        }
    }
}

fn assign_child_or_kill(job: &JobObjectGuard, child: &mut Child) -> Result<(), String> {
    if let Err(e) = job.assign_child(child) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e);
    }
    Ok(())
}

// ---------- 常驻服务端注册表 ----------

struct ManagedServer {
    child: Child,
    _job: JobObjectGuard,
    base_url: String,
    server_password: String,
    binary_path: PathBuf,
    workspace_dir: PathBuf,
    allow_web_search: bool,
    config_fingerprint: String,
}

static MANAGED_SERVERS: OnceLock<Mutex<HashMap<String, ManagedServer>>> = OnceLock::new();
static DAEMON_TURN_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static OPENCODE_SERVER_START_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn daemon_turn_lock() -> &'static Mutex<()> {
    DAEMON_TURN_LOCK.get_or_init(|| Mutex::new(()))
}

fn opencode_server_start_lock() -> &'static Mutex<()> {
    OPENCODE_SERVER_START_LOCK.get_or_init(|| Mutex::new(()))
}

fn server_registry() -> &'static Mutex<HashMap<String, ManagedServer>> {
    MANAGED_SERVERS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn is_server_running(engine_id: &str) -> bool {
    let Ok(mut map) = server_registry().lock() else {
        return false;
    };
    if let Some(srv) = map.get_mut(engine_id) {
        match srv.child.try_wait() {
            Ok(None) => return true,
            _ => {
                map.remove(engine_id);
            }
        }
    }
    false
}

pub fn stop_managed_server(engine_id: &str) {
    if let Ok(mut map) = server_registry().lock() {
        if let Some(mut srv) = map.remove(engine_id) {
            let _ = srv.child.kill();
            let _ = srv.child.wait();
            // srv._job 在作用域结束时 drop，确保整个子进程树退出。
        }
    }
}

// ---------- 安全辅助：OpenCode 只读沙箱、SHA-256 + Zip Slip 校验、凭据脱敏 ----------

fn percent_encode_file_uri_path(path_norm: &str) -> String {
    let mut out = String::with_capacity(path_norm.len() + 16);
    for (idx, b) in path_norm.bytes().enumerate() {
        let keep = b.is_ascii_alphanumeric()
            || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~')
            || (b == b':' && idx == 1);
        if keep {
            out.push(b as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}

fn strip_windows_verbatim_prefix(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

pub fn build_opencode_sandbox_config(plugin_dir: &Path, allow_web_search: bool) -> serde_json::Value {
    let plugin_file = strip_windows_verbatim_prefix(&plugin_dir.join("plugin.js"));
    let plugin_norm = plugin_file.to_string_lossy().replace('\\', "/");
    let encoded = percent_encode_file_uri_path(&plugin_norm);
    let plugin_uri = if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    };
    let web_perm = if allow_web_search { "allow" } else { "deny" };
    serde_json::json!({
        "$schema": "https://opencode.ai/config.json",
        "permission": {
            "bash": "deny",
            "edit": "deny",
            "write": "deny",
            "question": "deny",
            "subagent": "deny",
            "glob": "deny",
            "grep": "deny",
            "websearch": web_perm,
            "webfetch": web_perm
        },
        "plugin": [plugin_uri]
    })
}

/// 查找随拾穗同目录安装的独立控制台 CLI/MCP 二进制 `shisui-cli.exe`。
pub fn resolve_shisui_cli_binary() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("shisui-cli.exe");
            if sibling.is_file() {
                return Some(sibling);
            }
            // 开发态：单元测试 exe 位于 target/debug/deps/ 或 target/debug/build/...
            for anc in dir.ancestors().take(4) {
                let candidate = anc.join("shisui-cli.exe");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    find_in_system_path(&["shisui-cli.exe"])
}

/// 查找独立 `shisui-agent` 技能资产目录（用户热覆盖目录优先，其次安装目录 `agent/`，最后开发态 `shisui-agent/`）。
pub fn resolve_agent_assets_dir(data_dir: &Path) -> PathBuf {
    let user_agent = data_dir.join("agent");
    if user_agent.is_dir() {
        return user_agent;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let bundled = dir.join("agent");
            if bundled.is_dir() {
                return bundled;
            }
            for anc in dir.ancestors().take(5) {
                let dev = anc.join("shisui-agent");
                if dev.is_dir() {
                    return dev;
                }
            }
        }
    }
    user_agent
}

pub fn get_external_mcp_info(data_dir: &Path) -> ExternalMcpInfo {
    let resolved_cli = resolve_shisui_cli_binary();
    let cli_available = resolved_cli.is_some();
    let cli_path_buf = resolved_cli.unwrap_or_else(|| {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("shisui-cli.exe")))
            .unwrap_or_else(|| PathBuf::from("shisui-cli.exe"))
    });
    let cli_path = strip_windows_verbatim_prefix(&cli_path_buf)
        .to_string_lossy()
        .into_owned();
    let agent_dir = strip_windows_verbatim_prefix(&resolve_agent_assets_dir(data_dir))
        .to_string_lossy()
        .into_owned();
    let data_dir_str = strip_windows_verbatim_prefix(data_dir)
        .to_string_lossy()
        .into_owned();

    let opencode_mcp = serde_json::json!({
        "$schema": "https://opencode.ai/config.json",
        "mcp": {
            "shisui": {
                "type": "local",
                "command": [&cli_path, "mcp"],
                "enabled": true,
                "environment": {
                    "SHISUI_DATA_DIR": &data_dir_str
                }
            }
        }
    });
    let claude_mcp = serde_json::json!({
        "mcpServers": {
            "shisui": {
                "command": &cli_path,
                "args": ["mcp"],
                "env": {
                    "SHISUI_DATA_DIR": &data_dir_str
                }
            }
        }
    });
    let generic_mcp = serde_json::json!({
        "mcpServers": {
            "shisui": {
                "type": "stdio",
                "command": &cli_path,
                "args": ["mcp"],
                "env": {
                    "SHISUI_DATA_DIR": &data_dir_str
                }
            }
        }
    });

    ExternalMcpInfo {
        opencode_cli_cmd: format!("\"{}\" mcp-config --host opencode", cli_path),
        cli_path,
        cli_available,
        agent_dir,
        data_dir: data_dir_str,
        opencode_mcp_json: serde_json::to_string_pretty(&opencode_mcp).unwrap_or_default(),
        claude_mcp_json: serde_json::to_string_pretty(&claude_mcp).unwrap_or_default(),
        generic_mcp_json: serde_json::to_string_pretty(&generic_mcp).unwrap_or_default(),
    }
}

/// 拾穗在 OpenCode 桌面端与 CLI 中统一归拢的固定工作区目录（`%APPDATA%\ashare-quant\shisui-advisor`）。
pub fn opencode_workspace_dir(data_dir: &Path) -> PathBuf {
    strip_windows_verbatim_prefix(data_dir).join("shisui-advisor")
}

/// 将 `provider/model` 与可选的思考强度档位（OpenCode variant）组装为 `-m provider/model#variant`。
pub fn format_opencode_model_spec(
    model_id: Option<&str>,
    reasoning_effort: Option<&str>,
) -> Option<String> {
    let raw_model = model_id
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.chars().any(|c| c.is_control()))?;
    let base = raw_model.split('#').next().unwrap_or(raw_model).trim();
    if base.is_empty() {
        return None;
    }
    let effort = reasoning_effort
        .map(str::trim)
        .filter(|s| {
            !s.is_empty()
                && !s.eq_ignore_ascii_case("default")
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        });
    match effort {
        Some(v) => Some(format!("{base}#{v}")),
        None => Some(base.to_string()),
    }
}

fn default_provider_display_name(provider_id: &str) -> String {
    match provider_id {
        "opencode-go" => "OpenCode Go".to_string(),
        "opencode" => "OpenCode API".to_string(),
        "shisui" => "拾穗接口档案".to_string(),
        other => other.to_string(),
    }
}

fn model_sort_rank(provider_id: &str, is_free: bool) -> u8 {
    if is_free {
        return 5;
    }
    match provider_id {
        "opencode-go" => 0,
        "opencode" => 1,
        "shisui" => 3,
        _ => 2,
    }
}

/// 严格对齐 OpenCode 官方 `isFreeModel`（`packages/tui/src/component/model-options.tsx` 与
/// `packages/desktop/crates/opencode-kit/src/model/catalog.rs`）：
/// 支持 `/api/model` 返回的 `cost` 对象或数组形式。
fn detect_model_is_free(item: &serde_json::Value, provider_id: &str, model_id: &str) -> bool {
    let mut entries = Vec::new();
    match item.get("cost") {
        Some(serde_json::Value::Array(arr)) => {
            for entry in arr {
                if entry.is_object() {
                    entries.push(entry);
                }
            }
        }
        Some(obj @ serde_json::Value::Object(_)) => {
            entries.push(obj);
        }
        _ => {}
    }
    if !entries.is_empty() {
        let mut saw_numeric = false;
        let mut any_paid = false;
        for entry in entries {
            for field in ["input", "output"] {
                if let Some(v) = entry.get(field).and_then(|n| n.as_f64()) {
                    if v.is_finite() {
                        saw_numeric = true;
                        if v > 0.0 {
                            any_paid = true;
                        }
                    }
                }
            }
        }
        if saw_numeric {
            return !any_paid;
        }
    }
    let lower_id = model_id.to_ascii_lowercase();
    provider_id == "opencode" && (lower_id.ends_with("-free") || lower_id == "big-pickle")
}

/// 解析 OpenCode v2 `GET /api/provider` 返回的提供方名称映射（如 `opencode-go` → `OpenCode Go`，`opencode` → `OpenCode API`）。
pub fn parse_opencode_providers_json(body: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(val) = serde_json::from_str::<serde_json::Value>(body) else {
        return map;
    };
    let Some(items) = val
        .get("data")
        .and_then(|v| v.as_array())
        .or_else(|| val.as_array())
    else {
        return map;
    };
    for item in items {
        let Some(id) = item
            .get("id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| default_provider_display_name(id));
        map.insert(id.to_string(), name);
    }
    map
}

/// 解析 OpenCode v2 `GET /api/provider` + `GET /api/model` 返回的目录，
/// 按官方规则区分 `OpenCode Go`、`OpenCode API`（付费）、第三方已连接提供方与免费模型，
/// 同时过滤非对话模型（image/video/speech/embedding 等）与 `deprecated` 模型。
pub fn parse_opencode_api_catalog(
    models_body: &str,
    providers_body: Option<&str>,
) -> Result<Vec<OpenCodeModelOption>, String> {
    let provider_names = providers_body
        .map(parse_opencode_providers_json)
        .unwrap_or_default();
    let val: serde_json::Value = serde_json::from_str(models_body)
        .map_err(|e| format!("解析 OpenCode 模型列表 JSON 失败：{e}"))?;
    let items = val
        .get("data")
        .and_then(|v| v.as_array())
        .or_else(|| val.as_array())
        .ok_or_else(|| "OpenCode /api/model 响应缺少 data 数组".to_string())?;
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for item in items {
        if item.get("enabled").and_then(|v| v.as_bool()) == Some(false) {
            continue;
        }
        if item
            .get("status")
            .and_then(|v| v.as_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("deprecated"))
        {
            continue;
        }
        if let Some(ty) = item
            .get("type")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if !ty.eq_ignore_ascii_case("chat") {
                continue;
            }
        }
        let provider_id = item
            .get("providerID")
            .or_else(|| item.get("provider_id"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let model_id = item
            .get("modelID")
            .or_else(|| item.get("id"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let (Some(pid), Some(mid)) = (provider_id, model_id) else {
            continue;
        };
        let full_id = format!("{pid}/{mid}");
        if !seen.insert(full_id.clone()) {
            continue;
        }
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(mid)
            .to_string();
        let mut variants = Vec::new();
        if let Some(arr) = item.get("variants").and_then(|v| v.as_array()) {
            for v in arr {
                if let Some(vid) = v
                    .get("id")
                    .and_then(|s| s.as_str())
                    .or_else(|| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if !variants.iter().any(|existing| existing == vid) {
                        variants.push(vid.to_string());
                    }
                }
            }
        } else if let Some(map) = item.get("variants").and_then(|v| v.as_object()) {
            for vid in map.keys() {
                let clean = vid.trim();
                if !clean.is_empty() && !variants.iter().any(|existing| existing == clean) {
                    variants.push(clean.to_string());
                }
            }
        }
        let default_variant = item
            .pointer("/experimental/defaultVariant")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
            .filter(|s| variants.is_empty() || variants.iter().any(|v| v == s))
            .map(str::to_string);
        let is_free = detect_model_is_free(item, pid, mid);
        let provider_name = provider_names
            .get(pid)
            .cloned()
            .unwrap_or_else(|| default_provider_display_name(pid));
        let source = if pid == "shisui" {
            "shisui_profile".to_string()
        } else {
            "opencode".to_string()
        };
        out.push(OpenCodeModelOption {
            id: full_id,
            provider_id: pid.to_string(),
            provider_name,
            model_id: mid.to_string(),
            name,
            variants,
            default_variant,
            is_free,
            source,
        });
    }
    out.sort_by(|a, b| {
        model_sort_rank(&a.provider_id, a.is_free)
            .cmp(&model_sort_rank(&b.provider_id, b.is_free))
            .then_with(|| a.provider_id.cmp(&b.provider_id))
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    Ok(out)
}

#[cfg(test)]
pub fn parse_opencode_api_models_json(body: &str) -> Result<Vec<OpenCodeModelOption>, String> {
    parse_opencode_api_catalog(body, None)
}

/// 回退解析 `opencode models` 的纯文本 `provider/model` 行列表。
pub fn parse_opencode_models_lines(stdout: &str) -> Vec<OpenCodeModelOption> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.contains(' ') {
            continue;
        }
        let Some((pid, mid)) = trimmed.split_once('/') else {
            continue;
        };
        let pid = pid.trim();
        let mid = mid.trim();
        if pid.is_empty() || mid.is_empty() {
            continue;
        }
        let full_id = format!("{pid}/{mid}");
        if !seen.insert(full_id.clone()) {
            continue;
        }
        let lower_mid = mid.to_ascii_lowercase();
        let is_free =
            pid == "opencode" && (lower_mid.ends_with("-free") || lower_mid == "big-pickle");
        out.push(OpenCodeModelOption {
            id: full_id,
            provider_id: pid.to_string(),
            provider_name: default_provider_display_name(pid),
            model_id: mid.to_string(),
            name: mid.to_string(),
            variants: Vec::new(),
            default_variant: None,
            is_free,
            source: if pid == "shisui" {
                "shisui_profile".to_string()
            } else {
                "opencode".to_string()
            },
        });
    }
    out.sort_by(|a, b| {
        model_sort_rank(&a.provider_id, a.is_free)
            .cmp(&model_sort_rank(&b.provider_id, b.is_free))
            .then_with(|| a.provider_id.cmp(&b.provider_id))
            .then_with(|| a.model_id.cmp(&b.model_id))
    });
    out
}

/// 构造 OpenCode 运行时配置（沙箱权限 + MCP 只读工具桥 + 插件 + 可选的拾穗 AI 接口档案映射）。
///
/// 当 `credential_mode != "engine_native"`（默认 `"shisui_profile"`）且未显式指定 OpenCode 原生模型时，
/// 把当前激活的拾穗 AI 接口档案注入为 OpenCode 自定义 OpenAI 兼容 provider `shisui`（开启 `tool_call: true`），
/// API Key 仅通过 `{env:SHISUI_PROVIDER_API_KEY}` 引用，绝不将明文密钥写入配置文件或 JSON 字符串。
#[cfg(test)]
pub fn build_opencode_runtime_config(
    plugin_dir: &Path,
    allow_web_search: bool,
    pref: &EngineUserPref,
    provider: &ai_providers::Provider,
) -> Result<(serde_json::Value, Option<String>), String> {
    build_opencode_runtime_config_with_mcp(
        plugin_dir,
        allow_web_search,
        pref,
        provider,
        None,
        None,
        true,
    )
}

fn attach_optional_shisui_provider(
    cfg: &mut serde_json::Value,
    provider: &ai_providers::Provider,
    set_default_model: bool,
) -> Result<Option<String>, String> {
    let raw_base = provider.base_url.trim();
    let model_id = provider.model.trim();
    if raw_base.is_empty() || model_id.is_empty() {
        return Ok(None);
    }
    let has_key = !provider.api_key.trim().is_empty();
    let validated_base = ai_endpoint::validate_ai_target(raw_base, has_key)?;
    let model_spec = format!("shisui/{model_id}");
    let display_name = if provider.name.trim().is_empty() {
        "Shisui Profile"
    } else {
        provider.name.trim()
    };
    let mut options = serde_json::Map::new();
    options.insert(
        "baseURL".to_string(),
        serde_json::Value::String(validated_base),
    );
    if has_key {
        options.insert(
            "apiKey".to_string(),
            serde_json::Value::String("{env:SHISUI_PROVIDER_API_KEY}".to_string()),
        );
    }
    let mut models = serde_json::Map::new();
    models.insert(
        model_id.to_string(),
        serde_json::json!({ "name": model_id, "tool_call": true }),
    );
    if let Some(obj) = cfg.as_object_mut() {
        if set_default_model {
            obj.insert(
                "model".to_string(),
                serde_json::Value::String(model_spec.clone()),
            );
        }
        obj.insert(
            "provider".to_string(),
            serde_json::json!({
                "shisui": {
                    "name": display_name,
                    "npm": "@ai-sdk/openai-compatible",
                    "options": options,
                    "models": models
                }
            }),
        );
    }
    Ok(Some(model_spec))
}

fn build_opencode_runtime_config_with_mcp(
    plugin_dir: &Path,
    allow_web_search: bool,
    pref: &EngineUserPref,
    provider: &ai_providers::Provider,
    mcp_ctx: Option<(&Path, &Path, &Path)>,
    explicit_model: Option<&str>,
    require_shisui_profile: bool,
) -> Result<(serde_json::Value, Option<String>), String> {
    let mut cfg = build_opencode_sandbox_config(plugin_dir, allow_web_search);
    if let Some((cli_exe, data_dir, context_path)) = mcp_ctx {
        let cli_clean = strip_windows_verbatim_prefix(cli_exe);
        let data_clean = strip_windows_verbatim_prefix(data_dir);
        let ctx_clean = strip_windows_verbatim_prefix(context_path);
        if let Some(obj) = cfg.as_object_mut() {
            obj.insert(
                "mcp".to_string(),
                serde_json::json!({
                    "shisui": {
                        "type": "local",
                        "command": [
                            cli_clean.to_string_lossy(),
                            "mcp",
                            "--readonly",
                            "--data-dir",
                            data_clean.to_string_lossy()
                        ],
                        "enabled": true,
                        "environment": {
                            "SHISUI_ADVISOR_CONTEXT_FILE": ctx_clean.to_string_lossy()
                        }
                    }
                }),
            );
        }
    }
    // OpenCode v2.6.x 内置 websearch 在无头模式下可能触发交互确认并导致运行以 exit 1 中止；
    // 无头研报运行时统一禁用内置 websearch（保留 webfetch 与 shisui MCP 工具），彻底避免误中止。
    if let Some(perm) = cfg.get_mut("permission").and_then(|v| v.as_object_mut()) {
        perm.insert(
            "websearch".to_string(),
            serde_json::Value::String("deny".to_string()),
        );
    }

    let explicit_clean = explicit_model
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.chars().any(|c| c.is_control()))
        .map(|s| s.split('#').next().unwrap_or(s).trim())
        .filter(|s| !s.is_empty());

    // 情形 A：用户在研报工具条显式选择了 OpenCode 已登录模型（非 shisui/*）
    if let Some(chosen) = explicit_clean {
        if !chosen.starts_with("shisui/") {
            let _ = attach_optional_shisui_provider(&mut cfg, provider, false);
            return Ok((cfg, Some(chosen.to_string())));
        }
    }

    let mode = pref.credential_mode.trim();
    let wants_shisui = explicit_clean.is_some_and(|m| m.starts_with("shisui/"))
        || (mode != "engine_native" && mode != "cli_own");

    if !wants_shisui {
        let _ = attach_optional_shisui_provider(&mut cfg, provider, false);
        return Ok((cfg, None));
    }

    if !require_shisui_profile {
        // 非强制模式（常驻服务预热/拉取模型目录）下，即便拾穗档案未配或地址无效也不得阻断 OpenCode 原生模型。
        let _ = attach_optional_shisui_provider(&mut cfg, provider, false);
        return Ok((cfg, None));
    }

    let attached = attach_optional_shisui_provider(&mut cfg, provider, true)?;
    if let Some(spec) = attached {
        return Ok((cfg, Some(spec)));
    }
    Err(
        "OpenCode 当前使用「同步拾穗档案」凭据，但尚未配置可用的 AI 接口或模型。请直接在「每日研判」上方下拉框选择已登录的 OpenCode 模型，或前往「设置 → AI 模型与额度」配置拾穗接口档案。"
            .to_string(),
    )
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn validate_zip_entry_name(name: &str) -> Result<PathBuf, String> {
    if name.is_empty() || name.chars().any(|c| c.is_control()) {
        return Err("压缩包内含非法控制字符文件名，已拒绝解压".to_string());
    }
    if name.starts_with('/') || name.starts_with('\\') || name.contains(':') {
        return Err(format!("压缩包路径越界（禁止绝对路径或盘符）：{name}"));
    }
    let normalized = name.replace('\\', "/");
    let path = Path::new(&normalized);
    let mut clean = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("压缩包路径越界（检测到 Zip Slip）：{name}"));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err("压缩包条目路径为空".to_string());
    }
    Ok(clean)
}

pub fn extract_verified_zip_binary(
    zip_bytes: &[u8],
    expected_sha256: Option<&str>,
    target_exe_names: &[&str],
    stage_dir: &Path,
) -> Result<PathBuf, String> {
    if let Some(expected) = expected_sha256 {
        let expected_norm = expected.trim().to_ascii_lowercase();
        let actual = sha256_hex(zip_bytes);
        if expected_norm.len() != 64 || actual != expected_norm {
            return Err(format!(
                "安装包 SHA-256 校验失败（期望 {expected_norm}，实际 {actual}），已拒绝安装"
            ));
        }
    }

    let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes))
        .map_err(|e| format!("解析 ZIP 安装包失败：{e}"))?;

    // 第一遍：全量检查所有条目，拦截任何 Zip Slip 或异常大文件后再落盘。
    let mut matched_idx: Option<(usize, String)> = None;
    for idx in 0..archive.len() {
        let entry = archive
            .by_index(idx)
            .map_err(|e| format!("读取 ZIP 条目失败：{e}"))?;
        let raw_name = entry
            .name()
            .map_err(|e| format!("读取 ZIP 条目文件名失败：{e}"))?
            .into_owned();
        if raw_name.ends_with('/') || raw_name.ends_with('\\') {
            validate_zip_entry_name(raw_name.trim_end_matches(['/', '\\']))?;
            continue;
        }
        let clean = validate_zip_entry_name(&raw_name)?;
        if entry.size() > MAX_ENGINE_DOWNLOAD_BYTES {
            return Err(format!("压缩包条目超过 512MB 安全上限：{raw_name}"));
        }
        if matched_idx.is_none() {
            if let Some(fname) = clean.file_name().and_then(|s| s.to_str()) {
                let lower = fname.to_ascii_lowercase();
                if target_exe_names.iter().any(|t| t.eq_ignore_ascii_case(&lower))
                    || (target_exe_names.is_empty() && lower.ends_with(".exe"))
                {
                    matched_idx = Some((idx, fname.to_string()));
                }
            }
        }
    }

    let (idx, matched_name) = matched_idx.ok_or_else(|| {
        format!(
            "压缩包中未找到预期的可执行文件（期望：{}）",
            target_exe_names.join(" / ")
        )
    })?;

    std::fs::create_dir_all(stage_dir).map_err(|e| format!("创建暂存目录失败：{e}"))?;
    let mut entry = archive
        .by_index(idx)
        .map_err(|e| format!("打开目标可执行文件条目失败：{e}"))?;
    let mut out_bytes = Vec::new();
    entry
        .by_ref()
        .take(MAX_ENGINE_DOWNLOAD_BYTES + 1)
        .read_to_end(&mut out_bytes)
        .map_err(|e| format!("解压可执行文件失败：{e}"))?;
    if out_bytes.len() as u64 > MAX_ENGINE_DOWNLOAD_BYTES {
        return Err("解压后的可执行文件超过 512MB 安全上限".to_string());
    }
    let staged_path = stage_dir.join(format!("{matched_name}.staging.exe"));
    store::write_atomic(&staged_path, &out_bytes)
        .map_err(|e| format!("写入暂存可执行文件失败：{e:#}"))?;
    Ok(staged_path)
}

fn redact_auth_scheme(text: &mut String, scheme: &str) {
    let needle = format!("{scheme} ");
    let mut search_from = 0usize;
    while search_from < text.len() {
        let lower_tail = text[search_from..].to_ascii_lowercase();
        let Some(rel) = lower_tail.find(&needle) else {
            break;
        };
        let start = search_from + rel + needle.len();
        if start >= text.len() {
            break;
        }
        let end = text[start..]
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';'))
            .map(|r| start + r)
            .unwrap_or(text.len());
        if end > start && &text[start..end] != "[REDACTED]" {
            text.replace_range(start..end, "[REDACTED]");
            search_from = start + "[REDACTED]".len();
        } else {
            search_from = end.max(start + 1);
        }
    }
}

pub fn redact_secrets(msg: &str, secrets: &[&str]) -> String {
    let mut out = msg.to_string();
    for secret in secrets {
        let s = secret.trim();
        if s.len() >= 4 {
            out = out.replace(s, "[REDACTED]");
        }
    }
    // 防御性全量脱敏形如 "Bearer xxx" 与 "Basic xxx" 的所有认证头片段。
    redact_auth_scheme(&mut out, "bearer");
    redact_auth_scheme(&mut out, "basic");
    out
}

// ---------- 引擎目录、探测与版本检查 ----------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct ManagedRuntimeMeta {
    version: Option<String>,
    source: String,
    installed_at: String,
    sha256: String,
}

fn managed_engine_dir(data_dir: &Path, id: AdvisorEngineId) -> PathBuf {
    data_dir.join(MANAGED_RUNTIMES_DIR).join(id.as_str())
}

fn managed_binary_path(data_dir: &Path, id: AdvisorEngineId) -> Option<PathBuf> {
    let exe = id.managed_exe_name()?;
    Some(managed_engine_dir(data_dir, id).join(exe))
}

fn find_in_system_path(candidates: &[&str]) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for name in candidates {
            let p = dir.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn spawn_bounded_pipe_reader<R: std::io::Read + Send + 'static>(
    reader: Option<R>,
    max_bytes: u64,
) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = reader {
            let mut chunk = [0u8; 8192];
            loop {
                match r.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let remain = (max_bytes as usize).saturating_sub(buf.len());
                        if remain > 0 {
                            buf.extend_from_slice(&chunk[..n.min(remain)]);
                        }
                        // 超出上限后继续排空管道，避免子进程阻塞在 WriteFile。
                    }
                }
            }
        }
        buf
    })
}

fn probe_binary_version(exe: &Path) -> Result<String, String> {
    if !exe.is_file() {
        return Err("可执行文件不存在".to_string());
    }
    let mut cmd = Command::new(exe);
    cmd.arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut job = JobObjectGuard::new().ok();
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("启动 {} --version 失败：{e}", exe.display()))?;
    if let Some(ref j) = job {
        let _ = j.assign_child(&child);
    }
    let out_handle = spawn_bounded_pipe_reader(child.stdout.take(), 256 * 1024);
    let err_handle = spawn_bounded_pipe_reader(child.stderr.take(), 256 * 1024);
    let deadline = Instant::now() + Duration::from_secs(8);
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    drop(job.take());
                    let _ = child.wait();
                    let _ = out_handle.join();
                    let _ = err_handle.join();
                    return Err("检测 CLI 版本超时（>8s）".to_string());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                let _ = child.kill();
                drop(job.take());
                let _ = child.wait();
                let _ = out_handle.join();
                let _ = err_handle.join();
                return Err(format!("等待版本检测失败：{e}"));
            }
        }
    };
    let stdout_bytes = out_handle.join().unwrap_or_default();
    let stderr_bytes = err_handle.join().unwrap_or_default();
    let stdout = String::from_utf8_lossy(&stdout_bytes).trim().to_string();
    let stderr = String::from_utf8_lossy(&stderr_bytes).trim().to_string();
    let combined = if !stdout.is_empty() { stdout } else { stderr };
    if !status.success() && combined.is_empty() {
        return Err(format!("CLI --version 退出码异常：{:?}", status.code()));
    }
    let first_line = combined
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("unknown")
        .trim()
        .chars()
        .take(80)
        .collect::<String>();
    Ok(first_line)
}

fn parse_version_sort_key(dir_name: &str) -> Vec<u64> {
    dir_name
        .trim()
        .trim_start_matches('v')
        .split(['.', '-', '_'])
        .filter_map(|seg| seg.parse::<u64>().ok())
        .collect()
}

fn find_opencode_desktop_bundled_cli() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let appdata = std::env::var_os("APPDATA")?;
        let cli_root = PathBuf::from(appdata).join("rune-opencode.stable").join("cli");
        let entries = std::fs::read_dir(&cli_root).ok()?;
        let mut candidates: Vec<(Vec<u64>, String, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let dir_name = e.file_name().to_string_lossy().into_owned();
                let exe = e.path().join("opencode-cli.exe");
                exe.is_file()
                    .then(|| (parse_version_sort_key(&dir_name), dir_name, exe))
            })
            .collect();
        candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        candidates.pop().map(|(_, _, p)| p)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

fn resolve_engine_binary(
    data_dir: &Path,
    cfg: &AdvisorConfig,
    id: AdvisorEngineId,
) -> Option<(PathBuf, &'static str)> {
    let pref = cfg.engines.get(id.as_str());
    if let Some(custom) = pref
        .and_then(|p| p.custom_path.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return Some((p, "custom"));
        }
    }
    if let Some(managed) = managed_binary_path(data_dir, id) {
        if managed.is_file() {
            return Some((managed, "managed"));
        }
    }
    if let Some(sys) = find_in_system_path(id.candidate_exe_names()) {
        return Some((sys, "system"));
    }
    if id == AdvisorEngineId::OpenCode {
        if let Some(desktop_cli) = find_opencode_desktop_bundled_cli() {
            return Some((desktop_cli, "system"));
        }
    }
    None
}

fn read_managed_meta(data_dir: &Path, id: AdvisorEngineId) -> Option<ManagedRuntimeMeta> {
    let text = std::fs::read_to_string(managed_engine_dir(data_dir, id).join("meta.json")).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn probe_all_engines(data_dir: &Path, cfg: &AdvisorConfig) -> Vec<EngineStatusView> {
    let active_id = cfg.default_engine_id.trim();
    let all = [
        AdvisorEngineId::OpenCode,
        AdvisorEngineId::Omp,
        AdvisorEngineId::CustomCli,
    ];
    let mut out = Vec::with_capacity(all.len());
    for id in all {
        let pref = cfg.engines.get(id.as_str()).cloned().unwrap_or_default();
        let active = active_id.eq_ignore_ascii_case(id.as_str());

        let resolved = resolve_engine_binary(data_dir, cfg, id);
        let meta = read_managed_meta(data_dir, id);
        let desktop_service_up =
            id == AdvisorEngineId::OpenCode && discover_running_local_opencode_service().is_some();
        let (install_state, source_kind, binary_path, version, notes) = match resolved {
            Some((path, kind)) => {
                let probe_res = if kind == "managed" {
                    if let Some(v) = meta.as_ref().and_then(|m| m.version.clone()) {
                        Ok(v)
                    } else {
                        probe_binary_version(&path)
                    }
                } else {
                    probe_binary_version(&path)
                };
                match probe_res {
                    Ok(ver) => {
                        let state = if kind == "system" {
                            EngineInstallState::SystemDetected
                        } else {
                            EngineInstallState::Ready
                        };
                        let note = match id {
                            AdvisorEngineId::OpenCode => {
                                "Tier-1 强制只读沙箱（bash/edit/write=deny），自动挂载 shisui-cli MCP 工具桥。".to_string()
                            }
                            AdvisorEngineId::Omp => {
                                "Tier-2 外部 CLI：启用前需勾选外部 CLI 风险确认，在隔离会话目录运行。".to_string()
                            }
                            AdvisorEngineId::CustomCli => {
                                "支持自定义本地 Agent CLI（可一键填入 DSH 无头参数预设）。".to_string()
                            }
                        };
                        (
                            state,
                            kind.to_string(),
                            Some(path.display().to_string()),
                            Some(ver),
                            note,
                        )
                    }
                    Err(probe_err) => (
                        EngineInstallState::Error,
                        kind.to_string(),
                        Some(path.display().to_string()),
                        None,
                        format!("检测到可执行文件，但版本自检失败：{probe_err}"),
                    ),
                }
            }
            None if desktop_service_up => (
                EngineInstallState::SystemDetected,
                "desktop_service".to_string(),
                None,
                None,
                "检测到本机 OpenCode 桌面端后台服务正在运行，可直接读取已登录模型列表；如需软件内触发无头研报，请确保 OpenCode CLI 可用或一键安装。".to_string(),
            ),
            None => (
                EngineInstallState::NotInstalled,
                "none".to_string(),
                None,
                None,
                match id {
                    AdvisorEngineId::OpenCode => {
                        "未安装：可一键从官方 GitHub Releases 校验安装，或离线导入本地压缩包/可执行文件。".to_string()
                    }
                    AdvisorEngineId::Omp => {
                        "未安装：可一键下载官方校验包或导入本地 omp.exe。".to_string()
                    }
                    AdvisorEngineId::CustomCli => {
                        "请先通过桌面版选择本地 CLI 可执行路径，并配置参数模板。".to_string()
                    }
                },
            ),
        };

        out.push(EngineStatusView {
            id: id.as_str().to_string(),
            name: id.display_name().to_string(),
            tier: id.tier_label().to_string(),
            recommended: id == AdvisorEngineId::OpenCode,
            install_state,
            source_kind,
            binary_path,
            version,
            active,
            server_running: is_server_running(id.as_str()) || desktop_service_up,
            supports_auto_install: id.github_repo().is_some(),
            requires_risk_confirm: matches!(id, AdvisorEngineId::Omp | AdvisorEngineId::CustomCli),
            risk_accepted: pref.external_cli_risk_accepted,
            credential_mode: pref.credential_mode,
            notes,
        });
    }
    out
}

// ---------- GitHub Release 查询、在线校验安装与本地离线导入 ----------

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    assets: Vec<GhAsset>,
}

const ALLOWED_GITHUB_RELEASE_HOSTS: &[&str] = &[
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
];

pub fn validate_github_release_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        return Err("官方发布下载地址为空或包含控制字符".to_string());
    }
    let rest = trimmed
        .strip_prefix("https://")
        .ok_or_else(|| "官方发布下载仅允许 HTTPS 地址".to_string())?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err("官方发布下载地址主机段无效".to_string());
    }
    let host = authority
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if !ALLOWED_GITHUB_RELEASE_HOSTS.contains(&host.as_str()) {
        return Err(format!("拒绝从非官方 GitHub 发布域名下载：{host}"));
    }
    Ok(trimmed.to_string())
}

/// 解析 Windows Internet Settings `ProxyServer` 字符串为标准代理 URL（如 `http://127.0.0.1:7897`）。
pub fn parse_windows_proxy_server(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        return None;
    }
    let normalize = |scheme_default: &str, host_port: &str| -> Option<String> {
        let v = host_port.trim();
        if v.is_empty() || v.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return None;
        }
        if v.contains("://") {
            Some(v.to_string())
        } else {
            Some(format!("{scheme_default}://{v}"))
        }
    };
    if !trimmed.contains('=') {
        return normalize("http", trimmed);
    }
    let mut https_val = None;
    let mut http_val = None;
    let mut socks_val = None;
    for part in trimmed.split(';') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        match k.trim().to_ascii_lowercase().as_str() {
            "https" => https_val = normalize("http", v),
            "http" => http_val = normalize("http", v),
            "socks" | "socks5" => socks_val = normalize("socks5", v),
            _ => {}
        }
    }
    https_val.or(http_val).or(socks_val)
}

#[cfg(windows)]
fn detect_windows_system_proxy() -> Option<String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    const HKEY_CURRENT_USER: isize = -2147483647; // 0x80000001u32 as isize
    const KEY_READ: u32 = 0x20019;
    const REG_DWORD: u32 = 4;
    const REG_SZ: u32 = 1;
    const REG_EXPAND_SZ: u32 = 2;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(
            hkey: isize,
            subkey: *const u16,
            options: u32,
            sam_desired: u32,
            result: *mut isize,
        ) -> u32;
        fn RegQueryValueExW(
            hkey: isize,
            value_name: *const u16,
            reserved: *mut u32,
            value_type: *mut u32,
            data: *mut u8,
            data_len: *mut u32,
        ) -> u32;
        fn RegCloseKey(hkey: isize) -> u32;
    }

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    let subkey = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings");
    let mut hkey: isize = 0;
    let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
    if rc != 0 || hkey == 0 {
        return None;
    }

    let result = (|| {
        // 1. ProxyEnable 必须为 1
        let enable_name = wide("ProxyEnable");
        let mut ty: u32 = 0;
        let mut dword: u32 = 0;
        let mut len: u32 = std::mem::size_of::<u32>() as u32;
        let rc_en = unsafe {
            RegQueryValueExW(
                hkey,
                enable_name.as_ptr(),
                std::ptr::null_mut(),
                &mut ty,
                (&mut dword as *mut u32).cast::<u8>(),
                &mut len,
            )
        };
        if rc_en != 0 || ty != REG_DWORD || dword == 0 {
            return None;
        }

        // 2. 读取 ProxyServer 字符串
        let srv_name = wide("ProxyServer");
        let mut srv_ty: u32 = 0;
        let mut srv_len: u32 = 0;
        let rc_sz = unsafe {
            RegQueryValueExW(
                hkey,
                srv_name.as_ptr(),
                std::ptr::null_mut(),
                &mut srv_ty,
                std::ptr::null_mut(),
                &mut srv_len,
            )
        };
        if rc_sz != 0
            || (srv_ty != REG_SZ && srv_ty != REG_EXPAND_SZ)
            || srv_len == 0
            || srv_len > 4096
        {
            return None;
        }
        let mut buf = vec![0u8; srv_len as usize];
        let rc_val = unsafe {
            RegQueryValueExW(
                hkey,
                srv_name.as_ptr(),
                std::ptr::null_mut(),
                &mut srv_ty,
                buf.as_mut_ptr(),
                &mut srv_len,
            )
        };
        if rc_val != 0 {
            return None;
        }
        let u16s: Vec<u16> = buf[..(srv_len as usize)]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&w| w != 0)
            .collect();
        let raw = String::from_utf16_lossy(&u16s);
        parse_windows_proxy_server(&raw)
    })();

    unsafe {
        let _ = RegCloseKey(hkey);
    }
    result
}

#[cfg(not(windows))]
fn detect_windows_system_proxy() -> Option<String> {
    None
}

fn resolve_effective_proxy() -> Option<String> {
    let env_proxy = [
        "HTTPS_PROXY",
        "https_proxy",
        "ALL_PROXY",
        "all_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ]
    .iter()
    .find_map(|k| std::env::var(k).ok())
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty());
    env_proxy.or_else(detect_windows_system_proxy)
}

fn apply_system_proxy_env(cmd: &mut Command) {
    let no_proxy = no_proxy_with_loopback();
    cmd.env("NO_PROXY", &no_proxy).env("no_proxy", &no_proxy);
    let has_env_proxy = ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"]
        .iter()
        .any(|k| std::env::var(k).map(|v| !v.trim().is_empty()).unwrap_or(false));
    if !has_env_proxy {
        if let Some(proxy_url) = detect_windows_system_proxy() {
            cmd.env("HTTP_PROXY", &proxy_url)
                .env("HTTPS_PROXY", &proxy_url)
                .env("http_proxy", &proxy_url)
                .env("https_proxy", &proxy_url);
        }
    }
}

fn github_release_agent() -> ureq::Agent {
    // 域名已由 ALLOWED_GITHUB_RELEASE_HOSTS 严格锁定；关闭自动重定向由代码逐跳校验，
    // 采用连接/单次读超时而非整请求硬超时，避免 131MB–388MB 官方安装包下载中途误判超时。
    let mut builder = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(20))
        .timeout_write(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(60));
    if let Some(raw) = resolve_effective_proxy() {
        if let Ok(proxy) = ureq::Proxy::new(&raw) {
            builder = builder.proxy(proxy);
        }
    }
    builder.build()
}

fn github_host_of(url: &str) -> String {
    url.strip_prefix("https://")
        .unwrap_or(url)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("github.com")
        .to_ascii_lowercase()
}

fn resolve_redirect_url(current: &str, location: &str) -> Result<String, String> {
    let loc = location.trim();
    let candidate = if loc.starts_with('/') {
        let host = github_host_of(current);
        format!("https://{host}{loc}")
    } else {
        loc.to_string()
    };
    validate_github_release_url(&candidate)
}

fn parse_github_release_tag_from_location(repo: &str, location: &str) -> Option<String> {
    let loc = location.trim();
    let expected_prefix = format!("/{repo}/releases/tag/");
    let path_part = if let Some(rest) = loc.strip_prefix("https://github.com") {
        rest
    } else if loc.starts_with('/') {
        loc
    } else {
        return None;
    };
    let tail = path_part.strip_prefix(&expected_prefix)?;
    let tag = tail.split(['/', '?', '#']).next()?.trim();
    if tag.is_empty()
        || tag.contains("..")
        || tag.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    Some(tag.to_string())
}

fn parse_expanded_assets_html(repo: &str, tag: &str, html: &str) -> Vec<GhAsset> {
    let prefix = format!("/{repo}/releases/download/{tag}/");
    let mut seen = std::collections::HashSet::new();
    let mut assets = Vec::new();
    let mut rest = html;
    while let Some(pos) = rest.find(&prefix) {
        rest = &rest[pos + prefix.len()..];
        let end = rest
            .find(['"', '\'', '?', '#', '<', '>', ' ', '\r', '\n'])
            .unwrap_or(rest.len());
        let name = rest[..end].trim();
        rest = &rest[end..];
        if name.is_empty() || name.contains('/') || name.contains("..") {
            continue;
        }
        if seen.insert(name.to_string()) {
            assets.push(GhAsset {
                name: name.to_string(),
                browser_download_url: format!("https://github.com{prefix}{name}"),
                size: 0,
            });
        }
    }
    assets
}

fn fetch_latest_github_release_via_web(repo: &str) -> Result<GhRelease, String> {
    let latest_url = validate_github_release_url(&format!(
        "https://github.com/{repo}/releases/latest"
    ))?;
    let agent = github_release_agent();
    let resp = match agent
        .get(&latest_url)
        .set("User-Agent", GITHUB_API_UA)
        .set("Accept", "text/html")
        .timeout(Duration::from_secs(20))
        .call()
    {
        Ok(r) => r,
        Err(ureq::Error::Status(code, r)) if (300..400).contains(&code) => r,
        Err(ureq::Error::Status(code, _)) => {
            return Err(format!("github.com 发布重定向返回 HTTP {code}"));
        }
        Err(e) => return Err(format!("访问 github.com 官方发布失败：{e}")),
    };
    let location = resp
        .header("Location")
        .ok_or_else(|| "github.com/releases/latest 响应缺少 Location 重定向".to_string())?;
    let tag = parse_github_release_tag_from_location(repo, location)
        .ok_or_else(|| format!("无法从官方发布重定向解析版本号：{location}"))?;

    let expanded_url = format!("https://github.com/{repo}/releases/expanded_assets/{tag}");
    let html_bytes = download_github_release_bytes(&expanded_url, 4 * 1024 * 1024, false)?;
    let html = String::from_utf8_lossy(&html_bytes);
    let assets = parse_expanded_assets_html(repo, &tag, &html);
    if assets.is_empty() {
        return Err(format!("未能从 {tag} 官方发布页解析出附件列表"));
    }
    Ok(GhRelease {
        html_url: format!("https://github.com/{repo}/releases/tag/{tag}"),
        tag_name: tag,
        assets,
    })
}

fn fetch_latest_github_release_via_api(repo: &str) -> Result<GhRelease, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let bytes = download_github_release_bytes(&url, 4 * 1024 * 1024, true)?;
    let body = String::from_utf8(bytes)
        .map_err(|_| "GitHub 发布信息不是有效的 UTF-8 响应".to_string())?;
    serde_json::from_str::<GhRelease>(&body)
        .map_err(|e| format!("解析 GitHub 发布 JSON 失败：{e}"))
}

fn fetch_latest_github_release(id: AdvisorEngineId) -> Result<GhRelease, String> {
    let repo = id
        .github_repo()
        .ok_or_else(|| format!("引擎 {} 不支持在线自动安装", id.as_str()))?;
    // 优先走 github.com 官方发布页 302 + expanded_assets，完全绕过 api.github.com 60次/小时匿名 IP 限流（HTTP 403）。
    match fetch_latest_github_release_via_web(repo) {
        Ok(rel) => Ok(rel),
        Err(web_err) => fetch_latest_github_release_via_api(repo).map_err(|api_err| {
            format!("获取官方发布失败（Web：{web_err}；API：{api_err}）")
        }),
    }
}

fn pick_windows_asset(assets: &[GhAsset]) -> Option<&GhAsset> {
    assets
        .iter()
        .find(|a| {
            let l = a.name.to_ascii_lowercase();
            (l.contains("windows") || l.contains("win32") || l.contains("win64"))
                && (l.contains("x64") || l.contains("amd64") || l.contains("x86_64"))
                && (l.ends_with(".zip") || l.ends_with(".exe"))
                && !l.contains("baseline")
                && !l.contains("musl")
        })
        .or_else(|| {
            assets.iter().find(|a| {
                let l = a.name.to_ascii_lowercase();
                (l.contains("windows") || l.contains("win"))
                    && (l.ends_with(".zip") || l.ends_with(".exe"))
                    && !l.contains("arm64")
            })
        })
}

fn pick_checksum_asset<'a>(assets: &'a [GhAsset], target_name: &str) -> Option<&'a GhAsset> {
    let specific = format!("{}.sha256", target_name.to_ascii_lowercase());
    assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase() == specific)
        .or_else(|| {
            assets.iter().find(|a| {
                let l = a.name.to_ascii_lowercase();
                l.contains("checksum") || l.contains("sha256sum") || l == "sha256.txt"
            })
        })
}

fn parse_expected_sha256(
    checksum_text: &str,
    asset_name: &str,
    is_single_file_sha: bool,
) -> Option<String> {
    let target = asset_name.trim().to_ascii_lowercase();
    for line in checksum_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(first) = parts.next() else {
            continue;
        };
        let clean_first = first.trim().to_ascii_lowercase();
        if clean_first.len() != 64 || !clean_first.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let rest_tokens: Vec<&str> = parts.collect();
        if rest_tokens.is_empty() {
            if is_single_file_sha {
                return Some(clean_first);
            }
            continue;
        }
        let file_token = rest_tokens
            .join(" ")
            .trim()
            .trim_start_matches('*')
            .trim_start_matches("./")
            .to_ascii_lowercase();
        if file_token == target {
            return Some(clean_first);
        }
    }
    None
}

fn read_bounded_with_progress<R: std::io::Read>(
    mut reader: R,
    total_bytes: Option<u64>,
    max_bytes: u64,
    mut on_progress: impl FnMut(u64, Option<u64>, Option<u8>, Option<u64>),
) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut buf = [0u8; 65_536];
    let started = Instant::now();
    let mut last_emit: Option<Instant> = None;
    let mut last_pct: Option<u8> = None;
    let mut downloaded: u64 = 0;

    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("读取下载流失败：{e}"))?;
        if n == 0 {
            break;
        }
        downloaded = downloaded.saturating_add(n as u64);
        if downloaded > max_bytes {
            return Err("下载文件超过安全体积上限，已中止".to_string());
        }
        out.extend_from_slice(&buf[..n]);

        let pct = total_bytes
            .and_then(|tot| downloaded.saturating_mul(100).checked_div(tot))
            .map(|p| p.min(100) as u8);
        let elapsed_ms = started.elapsed().as_millis() as u64;
        let speed_bps = if elapsed_ms >= 200 {
            Some(downloaded.saturating_mul(1000) / elapsed_ms.max(1))
        } else {
            None
        };
        let due = match last_emit {
            None => true,
            Some(prev) => {
                prev.elapsed() >= Duration::from_millis(220)
                    || (pct.is_some()
                        && pct != last_pct
                        && prev.elapsed() >= Duration::from_millis(80))
            }
        };
        if due {
            on_progress(downloaded, total_bytes, pct, speed_bps);
            last_emit = Some(Instant::now());
            last_pct = pct;
        }
    }

    let elapsed_ms = started.elapsed().as_millis() as u64;
    let speed_bps = if elapsed_ms > 0 {
        Some(downloaded.saturating_mul(1000) / elapsed_ms.max(1))
    } else {
        None
    };
    let final_pct = total_bytes.filter(|t| *t > 0).map(|_| 100u8);
    on_progress(downloaded, total_bytes.or(Some(downloaded)), final_pct, speed_bps);
    Ok(out)
}

fn download_github_release_bytes(
    url: &str,
    max_bytes: u64,
    is_api_json: bool,
) -> Result<Vec<u8>, String> {
    download_github_release_bytes_with_progress(url, max_bytes, is_api_json, |_, _, _, _| {})
}

fn download_github_release_bytes_with_progress(
    url: &str,
    max_bytes: u64,
    is_api_json: bool,
    on_progress: impl FnMut(u64, Option<u64>, Option<u8>, Option<u64>),
) -> Result<Vec<u8>, String> {
    let mut current = validate_github_release_url(url)?;
    let agent = github_release_agent();
    for hop in 0..=5 {
        let mut req = agent.get(&current).set("User-Agent", GITHUB_API_UA);
        if is_api_json {
            req = req
                .set("Accept", "application/vnd.github+json")
                .timeout(Duration::from_secs(20));
        }
        let resp = match req.call() {
            Ok(r) => r,
            Err(ureq::Error::Status(code, r)) if (300..400).contains(&code) => r,
            Err(ureq::Error::Status(code, r)) => {
                let host = github_host_of(&current);
                let rate_hint = if code == 403 && r.header("x-ratelimit-remaining") == Some("0") {
                    "（GitHub API 匿名 IP 频率受限）"
                } else {
                    ""
                };
                return Err(format!("GitHub ({host}) 下载返回 HTTP {code}{rate_hint}"));
            }
            Err(e) => return Err(format!("访问 GitHub 官方发布失败（请检查网络或代理）：{e}")),
        };
        let status = resp.status();
        if (300..400).contains(&status) {
            if hop == 5 {
                return Err("GitHub 发布下载重定向次数过多".to_string());
            }
            let location = resp
                .header("Location")
                .ok_or_else(|| "GitHub 下载重定向缺少 Location".to_string())?;
            current = resolve_redirect_url(&current, location)?;
            continue;
        }
        if !(200..300).contains(&status) {
            return Err(format!("GitHub 下载返回非 2xx 状态码：HTTP {status}"));
        }
        let total_bytes = resp
            .header("Content-Length")
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|n| *n > 0);
        if let Some(tot) = total_bytes {
            if tot > max_bytes {
                return Err("下载文件超过安全体积上限，已中止".to_string());
            }
        }
        return read_bounded_with_progress(resp.into_reader(), total_bytes, max_bytes, on_progress);
    }
    Err("GitHub 发布下载重定向次数过多".to_string())
}

pub fn check_engine_release(
    engine_id: &str,
    current_version: Option<&str>,
) -> Result<EngineUpdateInfo, String> {
    let id = AdvisorEngineId::parse(engine_id)?;
    let rel = fetch_latest_github_release(id)?;
    let asset = pick_windows_asset(&rel.assets);
    let checksum = asset.and_then(|a| pick_checksum_asset(&rel.assets, &a.name));
    let latest = rel.tag_name.trim().to_string();
    let has_update = match current_version.map(str::trim).filter(|s| !s.is_empty()) {
        Some(cur) => !cur.contains(latest.trim_start_matches('v')),
        None => true,
    };
    Ok(EngineUpdateInfo {
        engine_id: id.as_str().to_string(),
        current_version: current_version.map(str::to_string),
        latest_version: Some(latest),
        has_update,
        release_url: Some(rel.html_url),
        asset_name: asset.map(|a| a.name.clone()),
        checksum_available: checksum.is_some(),
    })
}

fn finalize_staged_binary(
    data_dir: &Path,
    id: AdvisorEngineId,
    staged: &Path,
    source_label: &str,
) -> Result<EngineStatusView, String> {
    let version = probe_binary_version(staged).map_err(|e| {
        let _ = std::fs::remove_file(staged);
        format!("新安装的可执行文件自检失败（已保留旧版本）：{e}")
    })?;
    let final_exe = managed_binary_path(data_dir, id)
        .ok_or_else(|| format!("引擎 {} 不支持托管安装目录", id.as_str()))?;
    let engine_dir = managed_engine_dir(data_dir, id);
    std::fs::create_dir_all(&engine_dir).map_err(|e| format!("创建引擎目录失败：{e}"))?;

    stop_managed_server(id.as_str());
    let bytes = std::fs::read(staged).map_err(|e| format!("读取暂存可执行文件失败：{e}"))?;
    let hash = sha256_hex(&bytes);
    store::write_atomic(&final_exe, &bytes)
        .map_err(|e| format!("原子安装可执行文件失败：{e:#}"))?;
    let _ = std::fs::remove_file(staged);

    let meta = ManagedRuntimeMeta {
        version: Some(version),
        source: source_label.to_string(),
        installed_at: chrono::Utc::now().to_rfc3339(),
        sha256: hash,
    };
    let meta_bytes =
        serde_json::to_vec_pretty(&meta).map_err(|e| format!("序列化引擎元数据失败：{e}"))?;
    let _ = store::write_atomic(&engine_dir.join("meta.json"), &meta_bytes);

    let cfg = crate::core::advisor_profile::load_advisor_config_at(data_dir).unwrap_or_default();
    probe_all_engines(data_dir, &cfg)
        .into_iter()
        .find(|e| e.id == id.as_str())
        .ok_or_else(|| "安装后刷新引擎状态失败".to_string())
}

struct StageDirGuard(PathBuf);
impl Drop for StageDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn install_engine_online(
    data_dir: &Path,
    engine_id: &str,
    emit: impl Fn(AdvisorStreamEvent),
) -> Result<EngineStatusView, String> {
    let id = AdvisorEngineId::parse(engine_id)?;
    let run_id = format!("install-{}", id.as_str());
    let run_result = (|| -> Result<EngineStatusView, String> {
        emit(AdvisorStreamEvent::stage(
            run_id.clone(),
            None,
            "fetch_release",
            format!("正在查询 {} 官方 GitHub Release…", id.display_name()),
        ));

        let rel = fetch_latest_github_release(id)?;
        let asset = pick_windows_asset(&rel.assets).ok_or_else(|| {
            format!(
                "官方最新 Release ({}) 未找到 Windows x64 安装包",
                rel.tag_name
            )
        })?;
        if asset.size > MAX_ENGINE_DOWNLOAD_BYTES {
            return Err("官方安装包体积超过 512MB 安全上限".to_string());
        }
        let checksum_asset = pick_checksum_asset(&rel.assets, &asset.name).ok_or_else(|| {
            format!(
                "官方 Release ({}) 缺少 SHA-256 校验清单，出于安全策略已拒绝自动安装；请改用「离线导入本地包」",
                rel.tag_name
            )
        })?;

        emit(AdvisorStreamEvent::stage(
            run_id.clone(),
            None,
            "verify_checksum",
            format!("正在获取官方校验清单 {}…", checksum_asset.name),
        ));
        let cs_bytes = download_github_release_bytes(
            &checksum_asset.browser_download_url,
            2 * 1024 * 1024,
            false,
        )?;
        let cs_text = String::from_utf8_lossy(&cs_bytes);
        let is_single_sha = checksum_asset
            .name
            .to_ascii_lowercase()
            .ends_with(".sha256");
        let expected_sha = parse_expected_sha256(&cs_text, &asset.name, is_single_sha).ok_or_else(
            || {
                format!(
                    "官方校验清单 {} 中未精确匹配到 {} 的 SHA-256，已拒绝安装",
                    checksum_asset.name, asset.name
                )
            },
        )?;

        let dl_label = format!("正在下载 {} ({})…", asset.name, rel.tag_name);
        emit(AdvisorStreamEvent::Stage {
            run_id: run_id.clone(),
            session_id: None,
            stage: "download".to_string(),
            label: dl_label.clone(),
            percent: Some(0),
            downloaded_bytes: Some(0),
            total_bytes: if asset.size > 0 { Some(asset.size) } else { None },
            speed_bps: None,
        });
        let pkg_bytes = download_github_release_bytes_with_progress(
            &asset.browser_download_url,
            MAX_ENGINE_DOWNLOAD_BYTES,
            false,
            |downloaded, total, percent, speed_bps| {
                emit(AdvisorStreamEvent::Stage {
                    run_id: run_id.clone(),
                    session_id: None,
                    stage: "download".to_string(),
                    label: dl_label.clone(),
                    percent,
                    downloaded_bytes: Some(downloaded),
                    total_bytes: total,
                    speed_bps,
                });
            },
        )?;

        emit(AdvisorStreamEvent::Stage {
            run_id: run_id.clone(),
            session_id: None,
            stage: "extract".to_string(),
            label: "正在校验 SHA-256 并解压安装可执行文件…".to_string(),
            percent: Some(100),
            downloaded_bytes: Some(pkg_bytes.len() as u64),
            total_bytes: Some(pkg_bytes.len() as u64),
            speed_bps: None,
        });
        let stage_dir = managed_engine_dir(data_dir, id).join("staging");
        let _stage_guard = StageDirGuard(stage_dir.clone());
        let staged = if asset.name.to_ascii_lowercase().ends_with(".zip") {
            extract_verified_zip_binary(
                &pkg_bytes,
                Some(&expected_sha),
                id.candidate_exe_names(),
                &stage_dir,
            )?
        } else {
            let actual = sha256_hex(&pkg_bytes);
            if actual != expected_sha {
                return Err(format!(
                    "安装包 SHA-256 校验失败（期望 {expected_sha}，实际 {actual}）"
                ));
            }
            std::fs::create_dir_all(&stage_dir)
                .map_err(|e| format!("创建暂存目录失败：{e}"))?;
            let target = stage_dir.join(format!("{}.staging.exe", id.as_str()));
            store::write_atomic(&target, &pkg_bytes)
                .map_err(|e| format!("写入暂存可执行文件失败：{e:#}"))?;
            target
        };

        emit(AdvisorStreamEvent::Stage {
            run_id: run_id.clone(),
            session_id: None,
            stage: "verify".to_string(),
            label: "正在执行版本自检并写入托管目录…".to_string(),
            percent: Some(100),
            downloaded_bytes: None,
            total_bytes: None,
            speed_bps: None,
        });
        let status =
            finalize_staged_binary(data_dir, id, &staged, &format!("github:{}", rel.tag_name))?;
        let _ = std::fs::remove_dir_all(&stage_dir);
        Ok(status)
    })();

    match run_result {
        Ok(status) => {
            emit(AdvisorStreamEvent::Done {
                run_id,
                session_id: None,
                text: format!("{} 安装完成", id.display_name()),
                degraded: false,
                degraded_reason: None,
                external_session_id: None,
            });
            Ok(status)
        }
        Err(err) => {
            emit(AdvisorStreamEvent::Error {
                run_id,
                session_id: None,
                message: err.clone(),
            });
            Err(err)
        }
    }
}

pub fn import_engine_local(
    data_dir: &Path,
    engine_id: &str,
    source_path: &Path,
    user_confirmed: bool,
) -> Result<EngineStatusView, String> {
    if !user_confirmed {
        return Err("离线导入需要您明确确认该安装包来源可信后才能继续".to_string());
    }
    let id = AdvisorEngineId::parse(engine_id)?;
    if id.managed_exe_name().is_none() {
        return Err(format!("引擎 {} 不支持离线导入托管，请直接配置自定义路径", id.as_str()));
    }
    if store::is_disallowed_local_path(source_path, source_path.to_str()) {
        return Err("拒绝从网络共享或设备路径（UNC）导入可执行文件".to_string());
    }
    let meta = std::fs::symlink_metadata(source_path)
        .map_err(|e| format!("无法访问所选文件：{e}"))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("所选导入目标不是常规文件或为符号链接，已拒绝".to_string());
    }
    if meta.len() > MAX_ENGINE_DOWNLOAD_BYTES {
        return Err("所选文件超过 512MB 安全上限".to_string());
    }

    let bytes = std::fs::read(source_path).map_err(|e| format!("读取本地安装包失败：{e}"))?;
    let ext = source_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let stage_dir = managed_engine_dir(data_dir, id).join("staging");
    let _stage_guard = StageDirGuard(stage_dir.clone());
    let staged = match ext.as_str() {
        "zip" => extract_verified_zip_binary(&bytes, None, id.candidate_exe_names(), &stage_dir)?,
        "exe" => {
            std::fs::create_dir_all(&stage_dir).map_err(|e| format!("创建暂存目录失败：{e}"))?;
            let p = stage_dir.join(format!("{}.staging.exe", id.as_str()));
            store::write_atomic(&p, &bytes).map_err(|e| format!("写入暂存可执行文件失败：{e:#}"))?;
            p
        }
        other => {
            return Err(format!("仅支持导入 .zip 或 .exe 文件（当前：.{other}）"));
        }
    };

    let status = finalize_staged_binary(data_dir, id, &staged, "local_import")?;
    let _ = std::fs::remove_dir_all(&stage_dir);
    Ok(status)
}

pub fn uninstall_managed_engine(data_dir: &Path, engine_id: &str) -> Result<(), String> {
    let id = AdvisorEngineId::parse(engine_id)?;
    if id.managed_exe_name().is_none() {
        return Err(format!("引擎 {} 无受管安装目录可卸载", id.as_str()));
    }
    stop_managed_server(id.as_str());
    let dir = managed_engine_dir(data_dir, id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| format!("清理受管引擎目录失败：{e}"))?;
    }
    Ok(())
}

pub fn restart_managed_server(
    data_dir: &Path,
    cfg: &AdvisorConfig,
    engine_id: &str,
) -> Result<EngineStatusView, String> {
    let id = AdvisorEngineId::parse(engine_id)?;
    stop_managed_server(id.as_str());
    if id == AdvisorEngineId::OpenCode {
        let workspace = opencode_workspace_dir(data_dir);
        let provider = ai_providers::active_or_default();
        let _ = ensure_opencode_server(
            data_dir,
            cfg,
            &workspace,
            cfg.allow_web_search,
            &provider,
            false,
        );
    }
    probe_all_engines(data_dir, cfg)
        .into_iter()
        .find(|e| e.id == id.as_str())
        .ok_or_else(|| "无法刷新引擎状态".to_string())
}

/// 校验本机 OpenCode 后台服务注册地址（严格仅限 `http://127.0.0.1:<port>`、`http://localhost:<port>` 或 `http://[::1]:<port>`），
/// 防止将本机 `service.json` 中的认证密码发往任何非环回主机。
pub fn validate_loopback_opencode_service_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let rest = trimmed.strip_prefix("http://")?;
    if rest.contains('/') || rest.contains('?') || rest.contains('#') || rest.contains('@') {
        return None;
    }
    let (host, port_str) = if let Some(after_v6) = rest.strip_prefix("[::1]:") {
        ("[::1]", after_v6)
    } else {
        rest.split_once(':')?
    };
    if !host.eq_ignore_ascii_case("127.0.0.1")
        && !host.eq_ignore_ascii_case("localhost")
        && host != "[::1]"
    {
        return None;
    }
    let port: u16 = port_str.parse().ok()?;
    if port == 0 {
        return None;
    }
    Some(format!("http://{host}:{port}"))
}

#[derive(Deserialize)]
struct OpenCodeServiceRegistration {
    url: String,
    #[serde(default)]
    password: Option<String>,
}

/// 按 OpenCode 官方 `packages/client/src/service-probe.ts` (`fallback()`) 契约定位本机后台服务注册文件：
/// `join(XDG_STATE_HOME || join(HOME/USERPROFILE, ".local", "state"), "opencode", "service.json")`。
fn resolve_opencode_service_registration_path() -> Option<PathBuf> {
    let state_root = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .filter(|v| !v.is_empty())
                .map(|home| PathBuf::from(home).join(".local").join("state"))
        })?;
    Some(state_root.join("opencode").join("service.json"))
}

fn discover_running_local_opencode_service() -> Option<(String, Option<String>)> {
    let reg_path = resolve_opencode_service_registration_path()?;
    let text = std::fs::read_to_string(&reg_path).ok()?;
    let reg: OpenCodeServiceRegistration = serde_json::from_str(&text).ok()?;
    let base_url = validate_loopback_opencode_service_url(&reg.url)?;
    let password = reg
        .password
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty());
    let agent = loopback_agent();
    let mut req = agent
        .get(&format!("{base_url}/api/info"))
        .timeout(Duration::from_millis(1200));
    if let Some(ref pw) = password {
        let auth_val = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(format!("opencode:{pw}"))
        );
        req = req.set("Authorization", &auth_val);
    }
    match req.call() {
        Ok(resp) if (200..300).contains(&resp.status()) => Some((base_url, password)),
        _ => None,
    }
}

fn opencode_directory_header_value(workspace: &Path) -> String {
    let clean = strip_windows_verbatim_prefix(workspace);
    let raw = clean.to_string_lossy();
    let mut out = String::with_capacity(raw.len() + 16);
    for b in raw.as_bytes() {
        let keep = b.is_ascii_alphanumeric()
            || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/' | b'\\' | b':');
        if keep {
            out.push(*b as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}

fn parse_plugins_data_len(body: &str) -> Option<usize> {
    let val: serde_json::Value = serde_json::from_str(body).ok()?;
    val.get("data")
        .and_then(|v| v.as_array())
        .or_else(|| val.as_array())
        .map(Vec::len)
}

/// 对齐 OpenCode 官方 `waitForPlugins`（`packages/cli/src/services/plugin-startup.ts`）：
/// 必须等待 `GET /api/plugin` 返回非空插件列表后再读取 `/api/provider` 与 `/api/model`，
/// 避免在冷启动前 1–2 秒读到插件未就绪时的 96 条未过滤原始缓存（导致缺失 `opencode-go` 且混入未授权模型）。
fn fetch_opencode_catalog_from_endpoint(
    base_url: &str,
    password: Option<&str>,
    workspace: &Path,
) -> Option<Vec<OpenCodeModelOption>> {
    let agent = loopback_agent();
    let auth_val = password.map(|pw| {
        format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(format!("opencode:{pw}"))
        )
    });
    let dir_hdr = opencode_directory_header_value(workspace);
    let make_get = |path: &str, timeout: Duration| {
        let mut req = agent
            .get(&format!("{base_url}{path}"))
            .set("x-opencode-directory", &dir_hdr)
            .timeout(timeout);
        if let Some(ref auth) = auth_val {
            req = req.set("Authorization", auth);
        }
        req
    };

    // 1. 等待插件与 Console/集成目录就绪（与 OpenCode CLI `waitForPlugins` 一致，热服务首轮即返回）。
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut plugins_ready = false;
    while Instant::now() < deadline {
        match make_get("/api/plugin", Duration::from_secs(3)).call() {
            Ok(resp) => {
                if let Ok(body) = resp.into_string() {
                    if parse_plugins_data_len(&body).is_some_and(|n| n > 0) {
                        plugins_ready = true;
                        break;
                    }
                }
            }
            Err(ureq::Error::Status(404, _)) => {
                // 旧版或未暴露 /api/plugin：稍候后直接读目录
                std::thread::sleep(Duration::from_millis(1500));
                plugins_ready = true;
                break;
            }
            Err(_) => return None,
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    if !plugins_ready {
        return None;
    }

    // 2. 插件就绪后再拉取 /api/provider（获取真实分组名 OpenCode Go / OpenCode API 等）与 /api/model。
    let providers_body = make_get("/api/provider", Duration::from_secs(4))
        .call()
        .ok()
        .and_then(|r| r.into_string().ok());
    for attempt in 0..8 {
        if let Ok(resp) = make_get("/api/model", Duration::from_secs(4)).call() {
            if let Ok(body) = resp.into_string() {
                if let Ok(models) =
                    parse_opencode_api_catalog(&body, providers_body.as_deref())
                {
                    if !models.is_empty() {
                        return Some(models);
                    }
                }
            }
        }
        if attempt < 7 {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    None
}

fn append_configured_shisui_profile_model(
    models: &mut Vec<OpenCodeModelOption>,
    provider: &ai_providers::Provider,
) {
    let raw_base = provider.base_url.trim();
    let model_id = provider.model.trim();
    if raw_base.is_empty() || model_id.is_empty() {
        return;
    }
    let has_key = !provider.api_key.trim().is_empty();
    if ai_endpoint::validate_ai_target(raw_base, has_key).is_err() {
        return;
    }
    let full_id = format!("shisui/{model_id}");
    if models.iter().any(|m| m.id == full_id) {
        return;
    }
    let display_provider = if provider.name.trim().is_empty() {
        "拾穗接口档案".to_string()
    } else {
        format!("拾穗接口档案（{}）", provider.name.trim())
    };
    models.push(OpenCodeModelOption {
        id: full_id,
        provider_id: "shisui".to_string(),
        provider_name: display_provider,
        model_id: model_id.to_string(),
        name: model_id.to_string(),
        variants: Vec::new(),
        default_variant: None,
        is_free: false,
        source: "shisui_profile".to_string(),
    });
    models.sort_by(|a, b| {
        model_sort_rank(&a.provider_id, a.is_free)
            .cmp(&model_sort_rank(&b.provider_id, b.is_free))
            .then_with(|| a.provider_id.cmp(&b.provider_id))
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
}

/// 从本机 OpenCode 读取全部真实可用模型、提供方名称、免费/付费标记与思考强度档位（`variants`）。
///
/// 优先级严格对齐 OpenCode 官方架构：
/// 1. 优先复用本机已运行的 OpenCode 后台服务（`~/.local/state/opencode/service.json`），零冷启动且与 OpenCode 桌面端 100% 一致；
/// 2. 否则启动/复用拾穗托管的 `opencode serve` 并严格等待 `GET /api/plugin` 就绪（`waitForPlugins`）后再读取 `/api/provider` + `/api/model`；
/// 3. 最后兜底调用 `opencode models`。
pub fn list_opencode_models(
    data_dir: &Path,
    cfg: &AdvisorConfig,
) -> Result<Vec<OpenCodeModelOption>, String> {
    let workspace = opencode_workspace_dir(data_dir);
    std::fs::create_dir_all(&workspace)
        .map_err(|e| format!("创建 OpenCode 工作区目录失败：{e}"))?;
    let provider = ai_providers::active_or_default();

    // 通道 1：优先读取本机已在运行的 OpenCode Desktop / CLI 后台服务（service.json）
    if let Some((base_url, password)) = discover_running_local_opencode_service() {
        if let Some(mut models) =
            fetch_opencode_catalog_from_endpoint(&base_url, password.as_deref(), &workspace)
        {
            append_configured_shisui_profile_model(&mut models, &provider);
            return Ok(models);
        }
    }

    let (exe, _) = resolve_engine_binary(data_dir, cfg, AdvisorEngineId::OpenCode).ok_or_else(
        || {
            "尚未安装 OpenCode CLI，也未检测到正在运行的 OpenCode 桌面端后台服务；请前往「设置 → Agent 引擎与画像」安装 OpenCode"
                .to_string()
        },
    )?;

    // 通道 2：若拾穗已存在活跃的托管 opencode serve 直接复用（绝不重启正在使用的守护进程），否则按需启动。
    let active_managed = server_registry().lock().ok().and_then(|mut reg| {
        if let Some(existing) = reg.get_mut("opencode") {
            if matches!(existing.child.try_wait(), Ok(None)) {
                return Some((existing.base_url.clone(), existing.server_password.clone()));
            }
            reg.remove("opencode");
        }
        None
    });
    let managed_conn = active_managed.or_else(|| {
        ensure_opencode_server(
            data_dir,
            cfg,
            &workspace,
            cfg.allow_web_search,
            &provider,
            false,
        )
        .ok()
    });
    if let Some((base_url, server_pw)) = managed_conn {
        if let Some(mut models) =
            fetch_opencode_catalog_from_endpoint(&base_url, Some(&server_pw), &workspace)
        {
            append_configured_shisui_profile_model(&mut models, &provider);
            return Ok(models);
        }
    }

    // 通道 3：兜底调用 `opencode models --standalone`（CLI 内部自带 waitForPlugins）
    let mut cmd = Command::new(&exe);
    cmd.args(["models", "--standalone"])
        .current_dir(&workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    apply_system_proxy_env(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let job = JobObjectGuard::new()?;
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("调用 OpenCode 模型列表失败：{e}"))?;
    assign_child_or_kill(&job, &mut child)?;
    let cancel = AtomicBool::new(false);
    let (ok, stdout, stderr) =
        wait_child_with_cancel(child, Some(job), &cancel, Duration::from_secs(15), &[])?;
    let mut parsed = parse_opencode_models_lines(&stdout);
    append_configured_shisui_profile_model(&mut parsed, &provider);
    if !parsed.is_empty() {
        return Ok(parsed);
    }
    if !ok {
        let detail = extract_error_from_cli_output(&stdout, &stderr)
            .unwrap_or_else(|| "子进程返回非零退出码".to_string());
        return Err(format!("读取 OpenCode 模型列表失败：{detail}"));
    }
    Err("OpenCode 未返回可用模型，请确认已在 OpenCode 中登录账号或配置模型提供方".to_string())
}

// ---------- OpenCode 插件同步与常驻/单次调用 ----------

fn sync_shisui_plugin(workspace_dir: &Path) -> Result<PathBuf, String> {
    // 放入 .shisui-plugin 而非 .opencode/plugins，避免被 OpenCode 目录自动发现与配置数组重复加载。
    let plugin_dir = workspace_dir.join(".shisui-plugin");
    std::fs::create_dir_all(&plugin_dir).map_err(|e| format!("创建 OpenCode 插件目录失败：{e}"))?;
    let plugin_js = plugin_dir.join("plugin.js");
    store::write_atomic(&plugin_js, PLUGIN_JS_SOURCE.as_bytes())
        .map_err(|e| format!("同步 shisui-advisor 插件失败：{e:#}"))?;
    Ok(plugin_dir)
}

fn loopback_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .try_proxy_from_env(false)
        .redirects(0)
        .build()
}

fn random_hex_token(bytes_len: usize) -> String {
    let mut buf = vec![0u8; bytes_len.max(16)];
    let _ = getrandom::getrandom(&mut buf);
    let mut out = String::with_capacity(buf.len() * 2);
    for b in buf {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn no_proxy_with_loopback() -> String {
    let existing = std::env::var("NO_PROXY")
        .or_else(|_| std::env::var("no_proxy"))
        .unwrap_or_default();
    let mut parts: Vec<String> = existing
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    for host in ["127.0.0.1", "localhost", "::1"] {
        if !parts.iter().any(|p| p.eq_ignore_ascii_case(host)) {
            parts.push(host.to_string());
        }
    }
    parts.join(",")
}

fn opencode_config_fingerprint(
    runtime_json: &str,
    pref: &EngineUserPref,
    provider: &ai_providers::Provider,
) -> String {
    let proxy_sig = resolve_effective_proxy().unwrap_or_default();
    let raw = format!(
        "{}|{}|{}|{}|{}|{}",
        runtime_json,
        pref.credential_mode,
        provider.base_url.trim(),
        provider.model.trim(),
        sha256_hex(provider.api_key.trim().as_bytes()),
        proxy_sig
    );
    sha256_hex(raw.as_bytes())
}

fn pick_ephemeral_port() -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("分配本地环回端口失败：{e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("读取本地端口失败：{e}"))?
        .port();
    drop(listener);
    Ok(port)
}

/// 专用于 OpenCode：绝不污染 `OPENAI_API_KEY` / `OPENAI_BASE_URL`（避免串扰 OpenCode 原生 `openai` 提供方）；
/// 仅当 `runtime_cfg` 已挂载自定义 `provider.shisui`（且已通过 `validate_ai_target` 校验）时注入 `SHISUI_PROVIDER_API_KEY`。
fn apply_opencode_credential_env(
    cmd: &mut Command,
    runtime_cfg: &serde_json::Value,
    provider: &ai_providers::Provider,
) -> Vec<String> {
    let mut secrets = Vec::new();
    if runtime_cfg.pointer("/provider/shisui").is_some() {
        let key = provider.api_key.trim();
        if !key.is_empty() {
            cmd.env("SHISUI_PROVIDER_API_KEY", key);
            secrets.push(key.to_string());
        }
        if !provider.model.trim().is_empty() {
            cmd.env("SHISUI_ADVISOR_MODEL", provider.model.trim());
        }
    }
    secrets
}

fn apply_credential_env_for(
    cmd: &mut Command,
    pref: &EngineUserPref,
    provider: &ai_providers::Provider,
) -> Result<Vec<String>, String> {
    let mut secrets = Vec::new();
    let mode = pref.credential_mode.trim();
    if mode != "engine_native" && mode != "cli_own" {
        let key = provider.api_key.trim();
        let raw_base = provider.base_url.trim();
        if !raw_base.is_empty() {
            let validated = ai_endpoint::validate_ai_target(raw_base, !key.is_empty())?;
            cmd.env("OPENAI_BASE_URL", validated);
        } else if !key.is_empty() {
            return Err("已配置 API Key 但缺少有效的 AI 接口地址（base_url）".to_string());
        }
        if !key.is_empty() {
            cmd.env("SHISUI_PROVIDER_API_KEY", key);
            cmd.env("OPENAI_API_KEY", key);
            secrets.push(key.to_string());
        }
        if !provider.model.trim().is_empty() {
            cmd.env("SHISUI_ADVISOR_MODEL", provider.model.trim());
        }
    }
    Ok(secrets)
}

fn apply_credential_env(cmd: &mut Command, pref: &EngineUserPref) -> Result<Vec<String>, String> {
    let provider = ai_providers::active_or_default();
    apply_credential_env_for(cmd, pref, &provider)
}

fn ensure_opencode_server(
    data_dir: &Path,
    cfg: &AdvisorConfig,
    workspace_dir: &Path,
    allow_web_search: bool,
    provider: &ai_providers::Provider,
    require_shisui_profile: bool,
) -> Result<(String, String), String> {
    // 串行化冷启动检查与拉起，防止并发调用 TOCTOU 重复 spawn 并误杀正常服务。
    let _start_guard = opencode_server_start_lock()
        .lock()
        .map_err(|_| "OpenCode 启动互斥锁已损坏".to_string())?;
    let (exe, _) = resolve_engine_binary(data_dir, cfg, AdvisorEngineId::OpenCode)
        .ok_or_else(|| "尚未安装 OpenCode CLI，请前往「设置 → Agent 引擎与画像」一键校验安装或配置本机 PATH".to_string())?;
    std::fs::create_dir_all(workspace_dir)
        .map_err(|e| format!("创建 OpenCode 工作区目录失败：{e}"))?;
    let plugin_dir = sync_shisui_plugin(workspace_dir)?;
    let pref = cfg.engines.get("opencode").cloned().unwrap_or_default();
    let daemon_context_file = workspace_dir.join("current_context.json");
    let cli_exe = resolve_shisui_cli_binary();
    let mcp_ctx = cli_exe
        .as_deref()
        .map(|cli| (cli, data_dir, daemon_context_file.as_path()));
    let (runtime_cfg, _) = build_opencode_runtime_config_with_mcp(
        &plugin_dir,
        allow_web_search,
        &pref,
        provider,
        mcp_ctx,
        None,
        require_shisui_profile,
    )?;
    let runtime_json = serde_json::to_string(&runtime_cfg)
        .map_err(|e| format!("序列化 OpenCode 沙箱配置失败：{e}"))?;
    let fingerprint = opencode_config_fingerprint(&runtime_json, &pref, provider);

    {
        let mut reg = server_registry()
            .lock()
            .map_err(|_| "引擎服务锁已损坏".to_string())?;
        if let Some(existing) = reg.get_mut("opencode") {
            let alive = matches!(existing.child.try_wait(), Ok(None));
            if alive
                && existing.binary_path == exe
                && existing.allow_web_search == allow_web_search
                && existing.workspace_dir == workspace_dir
                && existing.config_fingerprint == fingerprint
            {
                return Ok((existing.base_url.clone(), existing.server_password.clone()));
            }
            let _ = existing.child.kill();
            let _ = existing.child.wait();
            reg.remove("opencode");
        }
    }

    let port = pick_ephemeral_port()?;
    let base_url = format!("http://127.0.0.1:{port}");
    let server_password = random_hex_token(16);
    let mut cmd = Command::new(&exe);
    cmd.args(["serve", "--hostname", "127.0.0.1", "--port", &port.to_string()])
        .current_dir(workspace_dir)
        .env("OPENCODE_CONFIG_CONTENT", &runtime_json)
        .env("OPENCODE_PASSWORD", &server_password)
        .env("OPENCODE_SERVER_PASSWORD", &server_password)
        .env("SHISUI_ADVISOR_CONTEXT_FILE", &daemon_context_file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let _secrets = apply_opencode_credential_env(&mut cmd, &runtime_cfg, provider);
    apply_system_proxy_env(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let job = JobObjectGuard::new()?;
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("启动 OpenCode 常驻服务失败：{e}"))?;
    assign_child_or_kill(&job, &mut child)?;

    // 等待本地端口就绪（最多 6 秒，绕过系统代理）
    let deadline = Instant::now() + Duration::from_secs(6);
    let health_url = format!("{base_url}/global/health");
    let agent = loopback_agent();
    let mut healthy = false;
    while Instant::now() < deadline {
        if let Ok(Some(_)) = child.try_wait() {
            break;
        }
        if let Ok(resp) = agent
            .get(&health_url)
            .timeout(Duration::from_millis(500))
            .call()
        {
            if (200..400).contains(&resp.status()) {
                healthy = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    if !healthy {
        let _ = child.kill();
        drop(job);
        let _ = child.wait();
        return Err("OpenCode serve 健康检查未就绪，将回退独立执行模式".to_string());
    }

    // 对齐官方 waitForPlugins：冷启动后短轮询 /api/plugin 确认集成与插件加载完成，避免首轮调用读到未初始化目录。
    let auth_val = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("opencode:{server_password}"))
    );
    let dir_hdr = opencode_directory_header_value(workspace_dir);
    let plugin_deadline = Instant::now() + Duration::from_secs(5);
    let plugin_url = format!("{base_url}/api/plugin");
    while Instant::now() < plugin_deadline {
        if let Ok(Some(_)) = child.try_wait() {
            break;
        }
        match agent
            .get(&plugin_url)
            .set("Authorization", &auth_val)
            .set("x-opencode-directory", &dir_hdr)
            .timeout(Duration::from_millis(800))
            .call()
        {
            Ok(resp) => {
                if let Ok(body) = resp.into_string() {
                    if parse_plugins_data_len(&body).is_some_and(|n| n > 0) {
                        break;
                    }
                }
            }
            Err(ureq::Error::Status(404, _)) => break,
            Err(_) => {}
        }
        std::thread::sleep(Duration::from_millis(150));
    }

    let mut reg = server_registry()
        .lock()
        .map_err(|_| "引擎服务锁已损坏".to_string())?;
    reg.insert(
        "opencode".to_string(),
        ManagedServer {
            child,
            _job: job,
            base_url: base_url.clone(),
            server_password: server_password.clone(),
            binary_path: exe,
            workspace_dir: workspace_dir.to_path_buf(),
            allow_web_search,
            config_fingerprint: fingerprint,
        },
    );
    Ok((base_url, server_password))
}

fn wait_child_with_streaming(
    mut child: Child,
    mut job: Option<JobObjectGuard>,
    cancel: &AtomicBool,
    timeout: Duration,
    secrets: &[String],
    on_stdout_line: &(impl Fn(&str) + Send + Sync),
) -> Result<(bool, String, String), String> {
    // 立即并发流式读取 stdout 与 stderr，既避免 Windows 64KB 匿名管道死锁，也能实时推送阶段/工具/正文进展。
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let secret_refs: Vec<&str> = secrets.iter().map(String::as_str).collect();
    let secret_slice: &[&str] = &secret_refs;
    let deadline = Instant::now() + timeout;

    std::thread::scope(|s| {
        let out_handle = s.spawn(move || {
            let mut acc = Vec::new();
            let Some(pipe) = stdout_pipe else {
                return acc;
            };
            let mut reader = BufReader::new(pipe);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if acc.len() < 8 * 1024 * 1024 {
                            let remain = (8 * 1024 * 1024) - acc.len();
                            let bytes = line.as_bytes();
                            acc.extend_from_slice(&bytes[..bytes.len().min(remain)]);
                        }
                        let clean = redact_secrets(line.trim(), secret_slice);
                        if !clean.is_empty() {
                            on_stdout_line(&clean);
                        }
                    }
                }
            }
            acc
        });
        let err_handle = spawn_bounded_pipe_reader(stderr_pipe, 2 * 1024 * 1024);

        let status = loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                // 必须在 join 管道线程前释放 Job Object，确保持有 stdout/stderr 句柄的孙进程树一并终止，杜绝死锁。
                drop(job.take());
                let _ = child.wait();
                let _ = out_handle.join();
                let _ = err_handle.join();
                return Err("已取消本次投顾生成".to_string());
            }
            match child.try_wait() {
                Ok(Some(st)) => break st,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        drop(job.take());
                        let _ = child.wait();
                        let partial_out = redact_secrets(
                            &String::from_utf8_lossy(&out_handle.join().unwrap_or_default()),
                            &secret_refs,
                        );
                        let partial_err = redact_secrets(
                            &String::from_utf8_lossy(&err_handle.join().unwrap_or_default()),
                            &secret_refs,
                        );
                        let hint = extract_error_from_cli_output(&partial_out, &partial_err)
                            .map(|h| format!("（最后输出：{h}）"))
                            .unwrap_or_else(|| {
                                if partial_out.trim().is_empty() && partial_err.trim().is_empty() {
                                    "（未收到任何模型响应，请检查 AI 接口连通性或本机代理设置）"
                                        .to_string()
                                } else {
                                    String::new()
                                }
                            });
                        return Err(format!(
                            "投顾 CLI 执行超时（超过 {} 秒）{hint}",
                            timeout.as_secs()
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(80));
                }
                Err(e) => {
                    let _ = child.kill();
                    drop(job.take());
                    let _ = child.wait();
                    let _ = out_handle.join();
                    let _ = err_handle.join();
                    return Err(redact_secrets(
                        &format!("等待 CLI 进程失败：{e}"),
                        &secret_refs,
                    ));
                }
            }
        };
        // 正常退出后同样先释放 Job Object，防止残留后台孙进程拖住管道 EOF。
        drop(job.take());
        let stdout_bytes = out_handle.join().unwrap_or_default();
        let stderr_bytes = err_handle.join().unwrap_or_default();
        let stdout = redact_secrets(&String::from_utf8_lossy(&stdout_bytes), &secret_refs);
        let stderr = redact_secrets(&String::from_utf8_lossy(&stderr_bytes), &secret_refs);
        Ok((status.success(), stdout, stderr))
    })
}

fn wait_child_with_cancel(
    child: Child,
    job: Option<JobObjectGuard>,
    cancel: &AtomicBool,
    timeout: Duration,
    secrets: &[String],
) -> Result<(bool, String, String), String> {
    wait_child_with_streaming(child, job, cancel, timeout, secrets, &|_| {})
}

fn extract_text_from_cli_output(raw: &str) -> (String, Option<String>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (String::new(), None);
    }
    let mut parts = Vec::new();
    let mut ext_sid: Option<String> = None;
    let mut saw_json_event = false;
    for line in trimmed.lines() {
        let l = line.trim();
        if !l.starts_with('{') {
            continue;
        }
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(l) {
            let ev_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
            if !ev_type.is_empty() {
                saw_json_event = true;
            }
            if ext_sid.is_none() {
                ext_sid = val
                    .get("sessionID")
                    .or_else(|| val.get("session_id"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_string);
            }
            // 严格过滤思考链（reasoning）与工具/生命周期事件，绝不把内部推理过程写入正式研报正文。
            if matches!(
                ev_type,
                "reasoning" | "tool_use" | "tool_result" | "step_start" | "step_finish" | "error"
            ) {
                continue;
            }
            let part_type = val.pointer("/part/type").and_then(|v| v.as_str());
            if let Some(pt) = part_type {
                if !pt.eq_ignore_ascii_case("text") {
                    continue;
                }
            }
            if let Some(txt) = val
                .pointer("/part/text")
                .or_else(|| val.pointer("/delta/text"))
                .or_else(|| val.get("text"))
                .or_else(|| val.get("content"))
                .and_then(|v| v.as_str())
            {
                if !txt.is_empty() {
                    parts.push(txt.to_string());
                }
            }
        }
    }
    if !parts.is_empty() {
        return (parts.join(""), ext_sid);
    }
    if saw_json_event {
        return (String::new(), ext_sid);
    }
    (trimmed.to_string(), ext_sid)
}

/// 从 CLI JSONL（stdout）或 stderr 中提取完整、可读的错误摘要，避免在 `step_start` 后被硬截断。
pub fn extract_error_from_cli_output(stdout: &str, stderr: &str) -> Option<String> {
    let mut extracted: Option<String> = None;
    for line in stdout.lines().chain(stderr.lines()) {
        let l = line.trim();
        if !l.starts_with('{') {
            continue;
        }
        let Ok(val) = serde_json::from_str::<serde_json::Value>(l) else {
            continue;
        };
        let is_err = val.get("type").and_then(|v| v.as_str()) == Some("error")
            || val.get("error").is_some();
        if !is_err {
            continue;
        }
        let err_type = val
            .pointer("/error/type")
            .or_else(|| val.pointer("/error/name"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let status = val
            .pointer("/error/status")
            .or_else(|| val.pointer("/error/data/statusCode"))
            .and_then(|v| v.as_u64());
        let mut msg = val
            .pointer("/error/message")
            .or_else(|| val.pointer("/error/data/message"))
            .or_else(|| val.get("error").and_then(|e| e.as_str().map(|_| e)))
            .or_else(|| val.get("message"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if msg.is_none() {
            if let Some(body) = val
                .pointer("/error/response/body")
                .and_then(|v| v.as_str())
            {
                if let Ok(inner) = serde_json::from_str::<serde_json::Value>(body) {
                    msg = inner
                        .pointer("/error/message")
                        .or_else(|| inner.get("message"))
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                }
            }
        }
        if let Some(m) = msg {
            let mut formatted = String::new();
            if let Some(st) = status {
                formatted.push_str(&format!("[HTTP {st}] "));
            }
            if let Some(ty) = err_type {
                if ty != "unknown" && !m.contains(ty) {
                    formatted.push_str(&format!("{ty}: "));
                }
            }
            formatted.push_str(&m);
            if err_type == Some("provider.free-limit")
                || m.contains("Free usage limit reached")
            {
                formatted.push_str(
                    "（OpenCode 免费模型额度已耗尽：请确认已使用「同步拾穗档案」并配置可用的 AI 模型，或在 CLI 中登录自有模型接口）",
                );
            }
            extracted = Some(formatted);
        }
    }
    if extracted.is_some() {
        return extracted;
    }
    let err_trim = stderr.trim();
    if !err_trim.is_empty() {
        return Some(err_trim.chars().take(500).collect());
    }
    let fallback_line = stdout
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty() && !l.contains("\"type\":\"step_start\""));
    fallback_line.map(|l| l.chars().take(500).collect())
}

fn is_opencode_daemon_connect_error(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("econnrefused")
        || lower.contains("connection refused")
        || lower.contains("failed to connect")
        || lower.contains("requires a password")
        || lower.contains("unable to connect")
        || lower.contains("unexpected eof")
}

fn is_recoverable_headless_input_cancel(detail: &str) -> bool {
    let lower = detail.to_ascii_lowercase();
    lower.contains("cancelled a request for input")
        || lower.contains("web search cancelled")
}

fn build_combined_prompt(req: &AdvisorRunRequest) -> Result<String, String> {
    let ctx_snippet = std::fs::read_to_string(&req.context_path).unwrap_or_default();
    let ctx_capped: String = ctx_snippet.chars().take(28_000).collect();
    Ok(format!(
        "{}\n\n## 当前隔离上下文摘要（完整 JSON 位于 {}）\n```json\n{}\n```\n\n## 用户请求\n{}",
        req.system_instructions.trim(),
        req.context_path.display(),
        ctx_capped,
        req.user_prompt.trim()
    ))
}

fn build_cli_arg_prompt(req: &AdvisorRunRequest) -> Result<String, String> {
    // 完整提示词写入隔离 prompt.md；命令行参数控制在 ~18,000 字符内（远低于 Windows CreateProcessW 32KB 上限），
    // 尽量一次性内嵌完整脱敏上下文，避免推理模型花多轮串行工具调用重复读取本地数据导致超时。
    let full = build_combined_prompt(req)?;
    let _ = store::write_atomic(&req.session_dir.join("prompt.md"), full.as_bytes());
    let ctx_snippet = std::fs::read_to_string(&req.context_path).unwrap_or_default();
    let ctx_truncated = ctx_snippet.chars().count() > 14_000;
    let ctx_short: String = ctx_snippet.chars().take(14_000).collect();
    let sys_short: String = req.system_instructions.trim().chars().take(4_200).collect();
    let user_short: String = req.user_prompt.trim().chars().take(1_200).collect();
    let ctx_heading = if ctx_truncated {
        format!(
            "## 当前隔离上下文摘录（已截断，完整内容可单次调用 shisui_get_full_context 或读取 {}）",
            req.context_path.display()
        )
    } else if req.allow_web_search {
        "## 当前隔离上下文（已完整内嵌，无需再调用 shisui_get_* 工具重复读取；无头模式已禁用交互式 websearch，如需联网补充增量信息可使用 webfetch 后立刻输出研报正文）".to_string()
    } else {
        "## 当前隔离上下文（已完整内嵌，无需再调用 shisui_get_* 工具重复读取；当前未开启联网，请直接基于本地客观证据输出研报正文）".to_string()
    };
    let combined = format!(
        "{sys_short}\n\n{ctx_heading}\n```json\n{ctx_short}\n```\n\n## 用户请求\n{user_short}"
    );
    // 绝不让传给外部 CLI 的位置参数以 `-` 开头，防止任何 CLI 解析器将其误判为 flag（如 YAML frontmatter `---`）。
    if combined.trim_start().starts_with('-') {
        Ok(format!("请按以下投顾规范执行：\n\n{}", combined.trim_start()))
    } else {
        Ok(combined)
    }
}

struct OpenCodeExecParams<'a> {
    exe: &'a Path,
    working_dir: &'a Path,
    context_path: &'a Path,
    runtime_cfg: &'a serde_json::Value,
    runtime_json: &'a str,
    provider: &'a ai_providers::Provider,
    model_spec: Option<&'a str>,
    session_title: Option<&'a str>,
    server_conn: Option<(&'a str, &'a str)>,
    ext_session_id: Option<&'a str>,
    prompt: &'a str,
    timeout: Duration,
    cancel: &'a AtomicBool,
}

fn emit_opencode_live_line(
    line: &str,
    run_id: &str,
    session_id: Option<&str>,
    emit: &(impl Fn(AdvisorStreamEvent) + Send + Sync),
    streamed_text: &AtomicBool,
    step_count: &std::sync::atomic::AtomicU32,
) {
    if !line.starts_with('{') {
        return;
    }
    let Ok(val) = serde_json::from_str::<serde_json::Value>(line) else {
        return;
    };
    let ev_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
    let sid = session_id.map(str::to_string);
    match ev_type {
        "step_start" => {
            let n = step_count.fetch_add(1, Ordering::Relaxed) + 1;
            emit(AdvisorStreamEvent::stage(
                run_id.to_string(),
                sid,
                "thinking",
                format!("OpenCode 正在执行第 {n} 轮深度推理与分析…"),
            ));
        }
        "step_finish" => {
            let reason = val
                .pointer("/part/reason")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let reasoning_tok = val
                .pointer("/part/tokens/reasoning")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let n = step_count.load(Ordering::Relaxed).max(1);
            if reason == "tool-calls" {
                let extra = if reasoning_tok > 0 {
                    format!("（思考 {reasoning_tok} tokens）")
                } else {
                    String::new()
                };
                emit(AdvisorStreamEvent::stage(
                    run_id.to_string(),
                    sid,
                    "tool_use",
                    format!("第 {n} 轮推理完成{extra}，正在处理工具结果并继续生成…"),
                ));
            }
        }
        "tool_use" => {
            let tool = val
                .pointer("/part/tool")
                .or_else(|| val.get("tool"))
                .or_else(|| val.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("tool");
            emit(AdvisorStreamEvent::stage(
                run_id.to_string(),
                sid.clone(),
                "tool_use",
                format!("OpenCode 正在调用工具：{tool}…"),
            ));
            emit(AdvisorStreamEvent::ToolUse {
                run_id: run_id.to_string(),
                session_id: sid,
                tool: tool.to_string(),
                summary: "执行中".to_string(),
            });
        }
        "text" => {
            if let Some(txt) = val
                .pointer("/part/text")
                .or_else(|| val.pointer("/delta/text"))
                .or_else(|| val.get("text"))
                .and_then(|v| v.as_str())
            {
                if !txt.is_empty() {
                    streamed_text.store(true, Ordering::Relaxed);
                    emit(AdvisorStreamEvent::Delta {
                        run_id: run_id.to_string(),
                        session_id: sid,
                        text: txt.to_string(),
                    });
                }
            }
        }
        _ => {}
    }
}

fn exec_opencode_cli_once(
    p: &OpenCodeExecParams<'_>,
    on_stdout_line: &(impl Fn(&str) + Send + Sync),
) -> Result<(bool, String, String), String> {
    let mut cmd = Command::new(p.exe);
    cmd.arg("run");
    let mut secrets = apply_opencode_credential_env(&mut cmd, p.runtime_cfg, p.provider);
    apply_system_proxy_env(&mut cmd);
    if let Some((base_url, password)) = p.server_conn {
        cmd.args(["--server", base_url]);
        cmd.env("OPENCODE_PASSWORD", password)
            .env("OPENCODE_SERVER_PASSWORD", password);
        secrets.push(password.to_string());
        secrets.push(
            base64::engine::general_purpose::STANDARD.encode(format!("opencode:{password}")),
        );
    } else {
        cmd.arg("--standalone");
    }
    cmd.args(["--auto", "--format", "json"]);
    if let Some(m) = p.model_spec {
        cmd.args(["-m", m]);
    }
    if let Some(ext) = p.ext_session_id.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.args(["--session", ext]);
    } else if let Some(title) = p.session_title.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.args(["--title", title]);
    }
    cmd.arg(p.prompt)
        .current_dir(p.working_dir)
        .env("OPENCODE_CONFIG_CONTENT", p.runtime_json)
        .env("SHISUI_ADVISOR_CONTEXT_FILE", p.context_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let job = JobObjectGuard::new()?;
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("启动 OpenCode CLI 失败：{e}"))?;
    assign_child_or_kill(&job, &mut child)?;
    wait_child_with_streaming(child, Some(job), p.cancel, p.timeout, &secrets, on_stdout_line)
}

fn acquire_daemon_turn_lock_cancellable(
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<Option<std::sync::MutexGuard<'static, ()>>, String> {
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消本次投顾生成".to_string());
        }
        match daemon_turn_lock().try_lock() {
            Ok(guard) => return Ok(Some(guard)),
            Err(std::sync::TryLockError::WouldBlock) => {
                if Instant::now() >= deadline {
                    return Ok(None);
                }
                std::thread::sleep(Duration::from_millis(80));
            }
            Err(std::sync::TryLockError::Poisoned(e)) => return Ok(Some(e.into_inner())),
        }
    }
}

fn run_opencode_turn(
    data_dir: &Path,
    cfg: &AdvisorConfig,
    req: &AdvisorRunRequest,
    cancel: &AtomicBool,
    emit: &(impl Fn(AdvisorStreamEvent) + Send + Sync),
) -> Result<AdvisorRunResult, String> {
    let (exe, _) = resolve_engine_binary(data_dir, cfg, AdvisorEngineId::OpenCode)
        .ok_or_else(|| "未检测到 OpenCode CLI，请先在「设置 → Agent 引擎与画像」一键安装".to_string())?;
    std::fs::create_dir_all(&req.session_dir).map_err(|e| format!("创建会话目录失败：{e}"))?;
    let opencode_ws = opencode_workspace_dir(data_dir);
    std::fs::create_dir_all(&opencode_ws)
        .map_err(|e| format!("创建 OpenCode 工作区目录失败：{e}"))?;
    let plugin_dir = sync_shisui_plugin(&opencode_ws)?;
    let pref = cfg.engines.get("opencode").cloned().unwrap_or_default();
    let provider = ai_providers::active_or_default();
    let cli_exe = resolve_shisui_cli_binary();
    let mcp_ctx = cli_exe
        .as_deref()
        .map(|cli| (cli, data_dir, req.context_path.as_path()));
    let requested_model = req
        .model_id
        .as_deref()
        .or(pref.selected_model.as_deref());
    // 仅当调用方未显式传入 reasoning_effort（含 "default"）且模型未切换时，才沿用保存的 reasoning_effort。
    let requested_effort = match req.reasoning_effort.as_deref() {
        Some(raw) => Some(raw),
        None => {
            let same_model = req.model_id.is_none() || req.model_id == pref.selected_model;
            if same_model {
                pref.reasoning_effort.as_deref()
            } else {
                None
            }
        }
    };
    let (runtime_cfg, base_model_spec) = build_opencode_runtime_config_with_mcp(
        &plugin_dir,
        req.allow_web_search,
        &pref,
        &provider,
        mcp_ctx,
        requested_model,
        true,
    )?;
    let model_spec = format_opencode_model_spec(base_model_spec.as_deref(), requested_effort);
    let runtime_json = serde_json::to_string(&runtime_cfg)
        .map_err(|e| format!("序列化 OpenCode 沙箱配置失败：{e}"))?;

    let mode_label = match req.mode {
        AdvisorRunMode::DailyReport => "每日深度研报",
        AdvisorRunMode::Chat => "私人投顾追问",
    };
    let model_hint = model_spec
        .as_deref()
        .map(|m| format!("（模型：{m}）"))
        .unwrap_or_default();
    emit(AdvisorStreamEvent::stage(
        req.run_id.clone(),
        req.session_id.clone(),
        "thinking",
        format!("OpenCode 只读沙箱正在生成{mode_label}{model_hint}…"),
    ));

    let prompt = build_cli_arg_prompt(req)?;
    let total_timeout = Duration::from_secs(req.timeout_secs.max(30));
    let overall_deadline = Instant::now() + total_timeout;

    // 统一在固定工作区 `shisui-advisor` 下运行（常驻 serve 与 standalone 回退同目录），
    // 保证 OpenCode 桌面端里所有拾穗研报会话都整齐归拢在同一工作区下且按时间精确命名。
    let streamed_text = AtomicBool::new(false);
    let step_count = std::sync::atomic::AtomicU32::new(0);
    let live_cb = |line: &str| {
        emit_opencode_live_line(
            line,
            &req.run_id,
            req.session_id.as_deref(),
            emit,
            &streamed_text,
            &step_count,
        );
    };
    let mut run_output: Option<(bool, String, String)> = None;
    if !cancel.load(Ordering::Relaxed) {
        if let Some(_turn_guard) = acquire_daemon_turn_lock_cancellable(cancel, overall_deadline)? {
            if let Ok(ctx_bytes) = std::fs::read(&req.context_path) {
                let _ = store::write_atomic(&opencode_ws.join("current_context.json"), &ctx_bytes);
            }
            if let Ok((base_url, server_pw)) = ensure_opencode_server(
                data_dir,
                cfg,
                &opencode_ws,
                req.allow_web_search,
                &provider,
                false,
            ) {
                let remaining = overall_deadline.saturating_duration_since(Instant::now());
                if remaining >= Duration::from_secs(5) {
                    let daemon_ctx = opencode_ws.join("current_context.json");
                    match exec_opencode_cli_once(
                        &OpenCodeExecParams {
                            exe: &exe,
                            working_dir: &opencode_ws,
                            context_path: &daemon_ctx,
                            runtime_cfg: &runtime_cfg,
                            runtime_json: &runtime_json,
                            provider: &provider,
                            model_spec: model_spec.as_deref(),
                            session_title: req.session_title.as_deref(),
                            server_conn: Some((&base_url, &server_pw)),
                            ext_session_id: req.external_session_id.as_deref(),
                            prompt: &prompt,
                            timeout: remaining,
                            cancel,
                        },
                        &live_cb,
                    ) {
                        Ok((true, stdout, stderr)) => {
                            run_output = Some((true, stdout, stderr));
                        }
                        Ok((false, stdout, stderr)) => {
                            let parsed = extract_error_from_cli_output(&stdout, &stderr)
                                .unwrap_or_default();
                            if is_opencode_daemon_connect_error(&parsed) {
                                stop_managed_server("opencode");
                            } else {
                                run_output = Some((false, stdout, stderr));
                            }
                        }
                        Err(e) => {
                            stop_managed_server("opencode");
                            if cancel.load(Ordering::Relaxed) || e.contains("超时") {
                                return Err(e);
                            }
                        }
                    }
                }
            }
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("已取消本次投顾生成".to_string());
    }

    let (ok, stdout, stderr) = match run_output {
        Some(res) => res,
        None => {
            let remaining = overall_deadline.saturating_duration_since(Instant::now());
            if remaining < Duration::from_secs(5) {
                return Err(format!(
                    "投顾 CLI 执行超时（超过 {} 秒）",
                    total_timeout.as_secs()
                ));
            }
            exec_opencode_cli_once(
                &OpenCodeExecParams {
                    exe: &exe,
                    working_dir: &opencode_ws,
                    context_path: &req.context_path,
                    runtime_cfg: &runtime_cfg,
                    runtime_json: &runtime_json,
                    provider: &provider,
                    model_spec: model_spec.as_deref(),
                    session_title: req.session_title.as_deref(),
                    server_conn: None,
                    ext_session_id: req.external_session_id.as_deref(),
                    prompt: &prompt,
                    timeout: remaining,
                    cancel,
                },
                &live_cb,
            )?
        }
    };

    let (text, ext_sid) = extract_text_from_cli_output(&stdout);
    let mut degraded = false;
    let mut degraded_reason: Option<String> = None;
    if !ok {
        let detail = extract_error_from_cli_output(&stdout, &stderr)
            .unwrap_or_else(|| "子进程返回非零退出码".to_string());
        if is_recoverable_headless_input_cancel(&detail) && text.trim().chars().count() >= 40 {
            degraded = true;
            degraded_reason = Some("无头模式下已跳过需人工交互确认的工具".to_string());
        } else {
            return Err(format!("OpenCode 执行失败：{detail}"));
        }
    }
    if text.trim().is_empty() {
        if let Some(detail) = extract_error_from_cli_output(&stdout, &stderr) {
            return Err(format!("OpenCode 执行失败：{detail}"));
        }
        return Err("OpenCode 返回内容为空，请检查模型凭据配置".to_string());
    }
    if !streamed_text.load(Ordering::Relaxed) {
        emit(AdvisorStreamEvent::Delta {
            run_id: req.run_id.clone(),
            session_id: req.session_id.clone(),
            text: text.clone(),
        });
    }
    Ok(AdvisorRunResult {
        text,
        engine_id: "opencode".to_string(),
        degraded,
        degraded_reason,
        external_session_id: ext_sid.or_else(|| req.external_session_id.clone()),
        resolved_model_id: base_model_spec,
    })
}

fn run_omp_turn(
    data_dir: &Path,
    cfg: &AdvisorConfig,
    req: &AdvisorRunRequest,
    cancel: &AtomicBool,
    emit: &(impl Fn(AdvisorStreamEvent) + Send + Sync),
) -> Result<AdvisorRunResult, String> {
    let (exe, _) = resolve_engine_binary(data_dir, cfg, AdvisorEngineId::Omp)
        .ok_or_else(|| "未检测到 OMP CLI，请先在设置页安装或导入本地包".to_string())?;
    std::fs::create_dir_all(&req.session_dir).map_err(|e| format!("创建会话目录失败：{e}"))?;
    emit(AdvisorStreamEvent::stage(
        req.run_id.clone(),
        req.session_id.clone(),
        "thinking",
        "OMP 正在隔离会话目录内执行深度研判…",
    ));
    let prompt = build_cli_arg_prompt(req)?;
    let pref = cfg.engines.get("omp").cloned().unwrap_or_default();
    let mut cmd = Command::new(&exe);
    cmd.args(["--print", "--mode", "json", &prompt])
        .current_dir(&req.session_dir)
        .env("SHISUI_ADVISOR_CONTEXT_FILE", &req.context_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let secrets = apply_credential_env(&mut cmd, &pref)?;
    apply_system_proxy_env(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let job = JobObjectGuard::new()?;
    let mut child = cmd.spawn().map_err(|e| format!("启动 OMP 失败：{e}"))?;
    assign_child_or_kill(&job, &mut child)?;
    let (ok, stdout, stderr) = wait_child_with_cancel(
        child,
        Some(job),
        cancel,
        Duration::from_secs(req.timeout_secs.max(30)),
        &secrets,
    )?;
    if !ok {
        let detail = extract_error_from_cli_output(&stdout, &stderr)
            .unwrap_or_else(|| "子进程返回非零退出码".to_string());
        return Err(format!("OMP 执行失败：{detail}"));
    }
    let (text, ext_sid) = extract_text_from_cli_output(&stdout);
    if text.trim().is_empty() {
        if let Some(detail) = extract_error_from_cli_output(&stdout, &stderr) {
            return Err(format!("OMP 执行失败：{detail}"));
        }
        return Err("OMP 返回内容为空".to_string());
    }
    emit(AdvisorStreamEvent::Delta {
        run_id: req.run_id.clone(),
        session_id: req.session_id.clone(),
        text: text.clone(),
    });
    Ok(AdvisorRunResult {
        text,
        engine_id: "omp".to_string(),
        degraded: false,
        degraded_reason: None,
        external_session_id: ext_sid,
        resolved_model_id: None,
    })
}

fn run_custom_cli_turn(
    data_dir: &Path,
    cfg: &AdvisorConfig,
    req: &AdvisorRunRequest,
    cancel: &AtomicBool,
    emit: &(impl Fn(AdvisorStreamEvent) + Send + Sync),
) -> Result<AdvisorRunResult, String> {
    let (exe, _) = resolve_engine_binary(data_dir, cfg, AdvisorEngineId::CustomCli)
        .ok_or_else(|| "尚未配置自定义 CLI 可执行路径".to_string())?;
    std::fs::create_dir_all(&req.session_dir).map_err(|e| format!("创建会话目录失败：{e}"))?;
    let prompt = build_combined_prompt(req)?;
    let prompt_file = req.session_dir.join("prompt.md");
    store::write_atomic(&prompt_file, prompt.as_bytes())
        .map_err(|e| format!("写入提示词临时文件失败：{e:#}"))?;

    emit(AdvisorStreamEvent::stage(
        req.run_id.clone(),
        req.session_id.clone(),
        "thinking",
        "自定义 CLI 正在隔离会话目录内生成分析…",
    ));

    let pref = cfg.engines.get("custom_cli").cloned().unwrap_or_default();
    let template = pref
        .custom_args_template
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("--profile headless {prompt_file}");
    let args: Vec<String> = template
        .split_whitespace()
        .map(|tok| {
            tok.replace("{context_file}", &req.context_path.display().to_string())
                .replace("{prompt_file}", &prompt_file.display().to_string())
        })
        .collect();

    let mut cmd = Command::new(&exe);
    cmd.args(&args)
        .current_dir(&req.session_dir)
        .env("SHISUI_ADVISOR_CONTEXT_FILE", &req.context_path)
        .env("SHISUI_ADVISOR_PROMPT_FILE", &prompt_file)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let secrets = apply_credential_env(&mut cmd, &pref)?;
    apply_system_proxy_env(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let job = JobObjectGuard::new()?;
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("启动自定义 CLI 失败：{e}"))?;
    assign_child_or_kill(&job, &mut child)?;
    let (ok, stdout, stderr) = wait_child_with_cancel(
        child,
        Some(job),
        cancel,
        Duration::from_secs(req.timeout_secs.max(30)),
        &secrets,
    )?;
    if !ok {
        return Err(format!(
            "自定义 CLI 执行失败：{}",
            if stderr.trim().is_empty() {
                stdout.chars().take(300).collect::<String>()
            } else {
                stderr.chars().take(300).collect::<String>()
            }
        ));
    }
    let (text, ext_sid) = extract_text_from_cli_output(&stdout);
    if text.trim().is_empty() {
        return Err("自定义 CLI 返回内容为空".to_string());
    }
    emit(AdvisorStreamEvent::Delta {
        run_id: req.run_id.clone(),
        session_id: req.session_id.clone(),
        text: text.clone(),
    });
    Ok(AdvisorRunResult {
        text,
        engine_id: "custom_cli".to_string(),
        degraded: false,
        degraded_reason: None,
        external_session_id: ext_sid,
        resolved_model_id: None,
    })
}

pub fn run_advisor_turn(
    data_dir: &Path,
    cfg: &AdvisorConfig,
    req: AdvisorRunRequest,
    cancel: Arc<AtomicBool>,
    emit: impl Fn(AdvisorStreamEvent) + Send + Sync,
) -> Result<AdvisorRunResult, String> {
    let id = AdvisorEngineId::parse(&req.engine_id)?;
    if matches!(id, AdvisorEngineId::Omp | AdvisorEngineId::CustomCli) {
        let accepted = cfg
            .engines
            .get(id.as_str())
            .map(|p| p.external_cli_risk_accepted)
            .unwrap_or(false);
        if !accepted {
            return Err(format!(
                "ADVISOR_RISK_CONFIRM_REQUIRED: 引擎 {} 为外部 CLI，请在「设置 → Agent 引擎与画像」确认外部 CLI 风险提示后再启用",
                id.as_str()
            ));
        }
    }

    let result = match id {
        AdvisorEngineId::OpenCode => run_opencode_turn(data_dir, cfg, &req, &cancel, &emit),
        AdvisorEngineId::Omp => run_omp_turn(data_dir, cfg, &req, &cancel, &emit),
        AdvisorEngineId::CustomCli => run_custom_cli_turn(data_dir, cfg, &req, &cancel, &emit),
    };

    match &result {
        Ok(res) => {
            emit(AdvisorStreamEvent::Done {
                run_id: req.run_id.clone(),
                session_id: req.session_id.clone(),
                text: res.text.clone(),
                degraded: res.degraded,
                degraded_reason: res.degraded_reason.clone(),
                external_session_id: res.external_session_id.clone(),
            });
        }
        Err(msg) => {
            emit(AdvisorStreamEvent::Error {
                run_id: req.run_id.clone(),
                session_id: req.session_id.clone(),
                message: msg.clone(),
            });
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    struct Scratch(PathBuf);
    impl Scratch {
        fn new(tag: &str) -> Self {
            let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("target/test-tmp")
                .join(format!("advisor-rt-{tag}-{}", std::process::id()));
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

    fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut cursor);
            let opts = zip::write::SimpleFileOptions::default();
            for (name, data) in entries {
                zw.start_file(*name, opts).unwrap();
                zw.write_all(data).unwrap();
            }
            zw.finish().unwrap();
        }
        cursor.into_inner()
    }

    #[test]
    fn opencode_sandbox_config_hard_denies_bash_edit_write_and_mounts_plugin() {
        let plugin_dir = Path::new("C:\\sandbox\\.opencode\\plugins");
        let cfg_web = build_opencode_sandbox_config(plugin_dir, true);
        assert_eq!(cfg_web["permission"]["bash"], "deny");
        assert_eq!(cfg_web["permission"]["edit"], "deny");
        assert_eq!(cfg_web["permission"]["write"], "deny");
        assert_eq!(cfg_web["permission"]["websearch"], "allow");

        let cfg_offline = build_opencode_sandbox_config(plugin_dir, false);
        assert_eq!(cfg_offline["permission"]["bash"], "deny");
        assert_eq!(cfg_offline["permission"]["websearch"], "deny");
        assert_eq!(cfg_offline["permission"]["webfetch"], "deny");
        let plugin_list = cfg_offline["plugin"].as_array().expect("plugin array");
        assert!(plugin_list
            .iter()
            .any(|v| v.as_str().unwrap_or("").contains("plugin.js")));
    }

    #[test]
    fn checksum_mismatch_and_zip_slip_reject_without_clobbering_existing_binary() {
        let tmp = Scratch::new("zip-guard");
        let existing = tmp.0.join("opencode.exe");
        std::fs::write(&existing, b"EXISTING_GOOD_BINARY").unwrap();

        let good_zip = make_zip(&[("opencode.exe", b"NEW_BINARY")]);
        let bad_hash = "0000000000000000000000000000000000000000000000000000000000000000";
        let err = extract_verified_zip_binary(&good_zip, Some(bad_hash), &["opencode.exe"], &tmp.0)
            .unwrap_err();
        assert!(err.contains("SHA-256"), "应报校验失败：{err}");
        assert_eq!(std::fs::read(&existing).unwrap(), b"EXISTING_GOOD_BINARY");

        let slip_zip = make_zip(&[("../escape.exe", b"EVIL"), ("opencode.exe", b"NEW")]);
        let slip_err =
            extract_verified_zip_binary(&slip_zip, None, &["opencode.exe"], &tmp.0).unwrap_err();
        assert!(
            slip_err.contains("越界") || slip_err.contains("路径"),
            "应拦截 Zip Slip：{slip_err}"
        );
        assert_eq!(std::fs::read(&existing).unwrap(), b"EXISTING_GOOD_BINARY");
    }

    #[test]
    fn secondary_cli_requires_explicit_risk_acceptance() {
        let tmp = Scratch::new("risk-gate");
        let cfg = AdvisorConfig {
            default_engine_id: "omp".to_string(),
            ..Default::default()
        };
        let req = AdvisorRunRequest {
            run_id: "r1".to_string(),
            session_id: None,
            engine_id: "omp".to_string(),
            mode: AdvisorRunMode::Chat,
            user_prompt: "hello".to_string(),
            system_instructions: "sys".to_string(),
            context_path: tmp.0.join("context.json"),
            session_dir: tmp.0.clone(),
            external_session_id: None,
            model_id: None,
            reasoning_effort: None,
            session_title: None,
            allow_web_search: false,
            timeout_secs: 10,
        };
        let err = run_advisor_turn(&tmp.0, &cfg, req.clone(), Arc::new(AtomicBool::new(false)), |_| {})
            .unwrap_err();
        assert!(err.contains("ADVISOR_RISK_CONFIRM_REQUIRED"), "未确认风险应阻断：{err}");

        let custom_req = AdvisorRunRequest {
            engine_id: "custom_cli".to_string(),
            ..req
        };
        let err2 = run_advisor_turn(&tmp.0, &cfg, custom_req, Arc::new(AtomicBool::new(false)), |_| {})
            .unwrap_err();
        assert!(err2.contains("ADVISOR_RISK_CONFIRM_REQUIRED"), "custom_cli 未确认风险应阻断：{err2}");
    }

    #[test]
    fn job_object_and_cancel_terminate_stub_child_process() {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let job = JobObjectGuard::new().expect("create job object");
            let mut child = Command::new("ping")
                .args(["-n", "30", "127.0.0.1"])
                .creation_flags(CREATE_NO_WINDOW)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn ping stub");
            job.assign_child(&child).expect("assign child to job");
            assert!(child.try_wait().unwrap().is_none(), "child should still be running");
            drop(job);
            std::thread::sleep(Duration::from_millis(250));
            assert!(
                child.try_wait().unwrap().is_some(),
                "dropping JobObjectGuard must terminate assigned child process"
            );

            // 同样验证 cancel 原子开关能迅速终止运行中的子进程。
            let child2 = Command::new("ping")
                .args(["-n", "30", "127.0.0.1"])
                .creation_flags(CREATE_NO_WINDOW)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn ping stub 2");
            let cancel = Arc::new(AtomicBool::new(false));
            let cancel_bg = cancel.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(150));
                cancel_bg.store(true, Ordering::Relaxed);
            });
            let err = wait_child_with_cancel(child2, None, &cancel, Duration::from_secs(10), &[])
                .unwrap_err();
            assert!(err.contains("已取消"), "应返回取消错误：{err}");
        }
    }

    #[test]
    fn error_messages_redact_api_key_and_tokens() {
        let secret = "sk-test-super-secret-99887766";
        let raw = format!("HTTP 401 Authorization: Bearer {secret} failed for key={secret}");
        let clean = redact_secrets(&raw, &[secret]);
        assert!(!clean.contains(secret), "错误文案不得泄露 Key 原文：{clean}");
        assert!(clean.contains("[REDACTED]"));
    }

    #[test]
    fn github_release_url_validator_allows_signed_query_and_blocks_untrusted_hosts() {
        assert!(validate_github_release_url(
            "https://objects.githubusercontent.com/github-production-release-asset-2e65be/123?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Signature=abc"
        )
        .is_ok());
        assert!(validate_github_release_url("https://api.github.com/repos/anomalyco/opencode/releases/latest").is_ok());
        assert!(validate_github_release_url("http://github.com/a/b").is_err());
        assert!(validate_github_release_url("https://evil.example/opencode.zip").is_err());
        assert!(validate_github_release_url("https://127.0.0.1/opencode.zip").is_err());
    }

    #[test]
    fn parse_expected_sha256_requires_exact_asset_name_in_multi_entry_manifest() {
        let h1 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let h2 = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let manifest = format!("{h1}  opencode-windows-x64.zip.sha256\n{h2} *opencode-windows-x64.zip\n");
        assert_eq!(
            parse_expected_sha256(&manifest, "opencode-windows-x64.zip", false).as_deref(),
            Some(h2)
        );
        // 单文件 .sha256 才允许无文件名裸哈希
        assert_eq!(
            parse_expected_sha256(h1, "opencode-windows-x64.zip", true).as_deref(),
            Some(h1)
        );
        assert_eq!(
            parse_expected_sha256(h1, "opencode-windows-x64.zip", false),
            None
        );
    }

    #[test]
    fn opencode_sandbox_config_percent_encodes_spaces_and_unicode_plugin_paths() {
        let plugin_dir = Path::new("C:\\Users\\Alice Smith\\拾穗\\.shisui-plugin");
        let cfg = build_opencode_sandbox_config(plugin_dir, false);
        let uri = cfg["plugin"][0].as_str().expect("plugin uri");
        assert!(uri.starts_with("file:///C:/Users/Alice%20Smith/"), "空格必须 percent-encode：{uri}");
        assert!(!uri.contains(' '), "URI 不得包含裸空格：{uri}");
        assert!(!uri.contains("拾穗"), "非 ASCII 路径必须 percent-encode：{uri}");
    }

    #[test]
    fn wait_child_with_cancel_drains_large_stdout_without_deadlocking() {
        if std::env::var_os("SHISUI_TEST_EMIT_LARGE_STDOUT").is_some() {
            let chunk = "A".repeat(150_000);
            println!("{chunk}");
            return;
        }
        let exe = std::env::current_exe().expect("current test exe");
        let mut cmd = Command::new(exe);
        cmd.args([
            "--exact",
            "core::advisor_runtime::tests::wait_child_with_cancel_drains_large_stdout_without_deadlocking",
            "--nocapture",
        ])
        .env("SHISUI_TEST_EMIT_LARGE_STDOUT", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let child = cmd.spawn().expect("spawn self helper");
        let cancel = AtomicBool::new(false);
        let (ok, stdout, _stderr) =
            wait_child_with_cancel(child, None, &cancel, Duration::from_secs(10), &[])
                .expect("large stdout must drain cleanly without pipe deadlock");
        assert!(ok, "helper should exit 0");
        assert!(stdout.len() >= 150_000, "应完整读回 150KB 输出，实际 {}", stdout.len());
    }

    #[test]
    fn web_release_tag_and_expanded_assets_parser_works_without_api_quota() {
        assert_eq!(
            parse_github_release_tag_from_location(
                "anomalyco/opencode",
                "https://github.com/anomalyco/opencode/releases/tag/v2.6.7"
            )
            .as_deref(),
            Some("v2.6.7")
        );
        assert_eq!(
            parse_github_release_tag_from_location(
                "anomalyco/opencode",
                "/anomalyco/opencode/releases/tag/v2.6.7"
            )
            .as_deref(),
            Some("v2.6.7")
        );
        assert_eq!(
            parse_github_release_tag_from_location(
                "anomalyco/opencode",
                "https://github.com/other/repo/releases/tag/v1.0.0"
            ),
            None
        );

        let html = r#"
            <a href="/anomalyco/opencode/releases/download/v2.6.7/opencode-desktop-win-x64.exe">desktop</a>
            <a href="/anomalyco/opencode/releases/download/v2.6.7/opencode-windows-x64-baseline.zip">baseline</a>
            <a href="/anomalyco/opencode/releases/download/v2.6.7/opencode-windows-x64.zip">win</a>
            <a href="/anomalyco/opencode/releases/download/v2.6.7/SHA256SUMS">sums</a>
            <a href="/anomalyco/opencode/releases/download/v2.6.7/opencode-windows-x64.zip">dup</a>
        "#;
        let assets = parse_expanded_assets_html("anomalyco/opencode", "v2.6.7", html);
        assert_eq!(assets.len(), 4);
        let picked = pick_windows_asset(&assets).expect("must pick non-baseline windows x64 zip");
        assert_eq!(picked.name, "opencode-windows-x64.zip");
        assert_eq!(
            picked.browser_download_url,
            "https://github.com/anomalyco/opencode/releases/download/v2.6.7/opencode-windows-x64.zip"
        );
        let cs = pick_checksum_asset(&assets, &picked.name).expect("must pick SHA256SUMS");
        assert_eq!(cs.name, "SHA256SUMS");
    }

    #[test]
    #[ignore = "live network check against github.com releases"]
    fn live_github_web_release_and_checksum_download() {
        let rel = fetch_latest_github_release(AdvisorEngineId::OpenCode).expect("fetch opencode release");
        let asset = pick_windows_asset(&rel.assets).expect("windows x64 asset");
        let cs = pick_checksum_asset(&rel.assets, &asset.name).expect("checksum asset");
        let cs_bytes = download_github_release_bytes(&cs.browser_download_url, 2 * 1024 * 1024, false)
            .expect("download SHA256SUMS via ureq");
        let cs_text = String::from_utf8_lossy(&cs_bytes);
        let expected = parse_expected_sha256(&cs_text, &asset.name, false).expect("exact sha256 match");
        assert_eq!(expected.len(), 64);
        eprintln!("LIVE_OPENCODE_OK tag={} asset={} sha256={}", rel.tag_name, asset.name, expected);
    }

    #[test]
    fn streaming_reader_reports_monotonic_progress_and_enforces_limit() {
        let data = vec![b'x'; 200_000];
        let mut events = Vec::new();
        let out = read_bounded_with_progress(
            Cursor::new(&data),
            Some(data.len() as u64),
            250_000,
            |dl, tot, pct, _spd| events.push((dl, tot, pct)),
        )
        .expect("should read full buffer");
        assert_eq!(out.len(), 200_000);
        let last = events.last().copied().expect("must emit completion progress");
        assert_eq!(last.0, 200_000);
        assert_eq!(last.1, Some(200_000));
        assert_eq!(last.2, Some(100));

        let err = read_bounded_with_progress(
            Cursor::new(&data),
            Some(data.len() as u64),
            100_000,
            |_, _, _, _| {},
        )
        .unwrap_err();
        assert!(err.contains("安全体积上限"), "{err}");
    }

    #[test]
    fn canonical_credential_mode_injects_env_and_roundtrips() {
        let tmp = Scratch::new("cred-mode");
        let cfg = crate::core::advisor_profile::load_advisor_config_at(&tmp.0).unwrap();
        let pref = cfg.engines.get("opencode").expect("opencode pref");
        assert_eq!(pref.credential_mode, "shisui_profile");
        let mut updated = cfg.clone();
        updated.engines.get_mut("opencode").unwrap().credential_mode = "engine_native".to_string();
        let saved = crate::core::advisor_profile::save_advisor_config_at(&tmp.0, &updated).unwrap();
        assert_eq!(saved.engines.get("opencode").unwrap().credential_mode, "engine_native");
    }

    #[test]
    fn opencode_runtime_config_maps_shisui_profile_and_never_embeds_raw_api_key() {
        let plugin_dir = Path::new("C:\\sandbox\\.shisui-plugin");
        let pref = EngineUserPref {
            credential_mode: "shisui_profile".to_string(),
            ..Default::default()
        };
        let secret = "sk-never-put-in-json-config-987654";
        let provider = ai_providers::Provider {
            id: "p1".to_string(),
            name: "DeepSeek".to_string(),
            base_url: "https://api.deepseek.com/v1".to_string(),
            api_key: secret.to_string(),
            model: "deepseek-chat".to_string(),
            updated_at: String::new(),
        };
        let (cfg, model_spec) =
            build_opencode_runtime_config(plugin_dir, true, &pref, &provider).expect("valid profile");
        assert_eq!(model_spec.as_deref(), Some("shisui/deepseek-chat"));
        assert_eq!(cfg["model"], "shisui/deepseek-chat");
        assert_eq!(cfg["provider"]["shisui"]["npm"], "@ai-sdk/openai-compatible");
        assert_eq!(
            cfg["provider"]["shisui"]["options"]["baseURL"],
            "https://api.deepseek.com/v1"
        );
        assert_eq!(
            cfg["provider"]["shisui"]["options"]["apiKey"],
            "{env:SHISUI_PROVIDER_API_KEY}"
        );
        assert_eq!(
            cfg["provider"]["shisui"]["models"]["deepseek-chat"]["name"],
            "deepseek-chat"
        );
        assert_eq!(
            cfg["provider"]["shisui"]["models"]["deepseek-chat"]["tool_call"],
            true
        );

        // 验证挂载 shisui-cli.exe MCP 工具桥
        let (cfg_mcp, _) = build_opencode_runtime_config_with_mcp(
            plugin_dir,
            true,
            &pref,
            &provider,
            Some((
                Path::new("E:\\Shisui\\shisui-cli.exe"),
                Path::new("C:\\data"),
                Path::new("C:\\data\\ctx.json"),
            )),
            None,
            true,
        )
        .expect("mcp config");
        assert_eq!(cfg_mcp["mcp"]["shisui"]["type"], "local");
        assert_eq!(cfg_mcp["mcp"]["shisui"]["enabled"], true);
        assert_eq!(cfg_mcp["mcp"]["shisui"]["command"][1], "mcp");
        assert_eq!(cfg_mcp["mcp"]["shisui"]["command"][2], "--readonly");

        // builtin_api 通道已移除
        assert!(AdvisorEngineId::parse("builtin_api").is_err());

        // 外部 MCP 接入信息完整
        let mcp_info = get_external_mcp_info(Path::new("C:\\data"));
        assert!(mcp_info.opencode_mcp_json.contains("\"shisui\""));
        assert!(mcp_info.claude_mcp_json.contains("\"mcpServers\""));
        assert_eq!(cfg["permission"]["bash"], "deny");
        assert_eq!(cfg["permission"]["edit"], "deny");
        assert_eq!(cfg["permission"]["write"], "deny");
        assert_eq!(cfg["permission"]["websearch"], "deny");
        assert_eq!(cfg["permission"]["webfetch"], "allow");
        assert!(is_recoverable_headless_input_cancel(
            "Cancelled a request for input this run cannot answer: Web Search"
        ));
        let serialized = serde_json::to_string(&cfg).unwrap();
        assert!(
            !serialized.contains(secret),
            "OPENCODE_CONFIG_CONTENT 不得包含明文 API Key"
        );

        // 缺少配置时必须给出明确的中文引导
        let empty_provider = ai_providers::Provider::default();
        let err = build_opencode_runtime_config(plugin_dir, true, &pref, &empty_provider)
            .unwrap_err();
        assert!(err.contains("设置 → AI 模型与额度"), "应引导配置模型：{err}");

        // SSRF / 非 HTTPS 带 Key 地址必须被拦截
        let bad_provider = ai_providers::Provider {
            base_url: "http://127.0.0.1:8080/v1".to_string(),
            api_key: secret.to_string(),
            model: "test".to_string(),
            ..Default::default()
        };
        assert!(build_opencode_runtime_config(plugin_dir, false, &pref, &bad_provider).is_err());

        // engine_native 模式不覆盖 provider/model
        let native_pref = EngineUserPref {
            credential_mode: "engine_native".to_string(),
            ..Default::default()
        };
        let (native_cfg, native_model) =
            build_opencode_runtime_config(plugin_dir, false, &native_pref, &empty_provider)
                .expect("native mode should not require shisui profile");
        assert_eq!(native_model, None);
        assert!(native_cfg.get("provider").is_none());
        assert!(native_cfg.get("model").is_none());
    }

    #[test]
    fn extract_error_and_text_handle_opencode_jsonl_errors_without_truncation() {
        let jsonl = concat!(
            r#"{"type":"step_start","timestamp":1798217835622,"sessionID":"ses_abc","part":{"id":"prt_1","type":"step-start"}}"#,
            "\n",
            r#"{"type":"error","timestamp":1798217835636,"sessionID":"ses_abc","error":{"type":"provider.free-limit","message":"Free usage limit reached. Connect a provider or subscribe to OpenCode Go to keep going, or switch models.","status":429}}"#
        );
        let err = extract_error_from_cli_output(jsonl, "").expect("must parse error event");
        assert!(err.contains("[HTTP 429]"), "应包含状态码：{err}");
        assert!(err.contains("Free usage limit reached"), "应保留完整错误：{err}");
        assert!(err.contains("同步拾穗档案"), "免费额度报错应给出排查提示：{err}");
        assert!(!err.contains("step_start"), "不应把 step_start 原文拼进错误：{err}");

        // 若纯 JSONL 事件里没有任何 text part，不能把原始 JSONL 当作正文返回
        let (text, sid) = extract_text_from_cli_output(jsonl);
        assert!(text.is_empty(), "仅有 step_start+error 时不应返回原始 JSONL：{text}");
        assert_eq!(sid.as_deref(), Some("ses_abc"));

        // 正常文本事件应提取正文
        let ok_jsonl = concat!(
            r#"{"type":"step_start","sessionID":"ses_ok","part":{"type":"step-start"}}"#,
            "\n",
            r#"{"type":"text","sessionID":"ses_ok","part":{"type":"text","text":"今日估值处于中低位。"}}"#,
            "\n",
            r#"{"type":"step_finish","sessionID":"ses_ok","part":{"type":"step-finish","reason":"stop"}}"#
        );
        let (ok_text, ok_sid) = extract_text_from_cli_output(ok_jsonl);
        assert_eq!(ok_text, "今日估值处于中低位。");
        assert_eq!(ok_sid.as_deref(), Some("ses_ok"));

        // CLI 位置参数绝对不能以 `-` 开头
        let tmp = Scratch::new("dash-prompt");
        let ctx_p = tmp.0.join("ctx.json");
        std::fs::write(&ctx_p, "{}").unwrap();
        let req = AdvisorRunRequest {
            run_id: "r-dash".to_string(),
            session_id: None,
            engine_id: "opencode".to_string(),
            mode: AdvisorRunMode::DailyReport,
            user_prompt: "生成研报".to_string(),
            system_instructions: "---\nname: test\n---\n# 标题".to_string(),
            context_path: ctx_p,
            session_dir: tmp.0.clone(),
            external_session_id: None,
            model_id: None,
            reasoning_effort: None,
            session_title: None,
            allow_web_search: false,
            timeout_secs: 30,
        };
        let arg = build_cli_arg_prompt(&req).unwrap();
        assert!(!arg.trim_start().starts_with('-'), "位置参数不得以 - 开头：{arg}");
    }

    #[test]
    fn windows_proxy_server_parser_handles_bare_host_and_protocol_map() {
        assert_eq!(
            parse_windows_proxy_server("127.0.0.1:7897").as_deref(),
            Some("http://127.0.0.1:7897")
        );
        assert_eq!(
            parse_windows_proxy_server("http://127.0.0.1:7890").as_deref(),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(
            parse_windows_proxy_server("http=127.0.0.1:8080;https=127.0.0.1:8443").as_deref(),
            Some("http://127.0.0.1:8443")
        );
        assert_eq!(
            parse_windows_proxy_server("socks=127.0.0.1:1080").as_deref(),
            Some("socks5://127.0.0.1:1080")
        );
        assert_eq!(parse_windows_proxy_server("   "), None);
        assert_eq!(parse_windows_proxy_server("127.0.0.1:7897\r\nEvil"), None);
    }

    #[test]
    fn opencode_models_api_parser_and_variant_spec_work() {
        let providers = r#"{
            "data": [
                {"id":"opencode-go","name":"OpenCode Go"},
                {"id":"opencode","name":"OpenCode API"},
                {"id":"anthropic","name":"Anthropic"}
            ]
        }"#;
        let sample = r#"{
            "data": [
                {"providerID":"opencode","modelID":"big-pickle","name":"Big Pickle","type":"chat","status":"active","enabled":true,"cost":{"input":0,"output":0},"variants":[]},
                {"providerID":"opencode","modelID":"claude-sonnet-4-6","name":"Claude Sonnet 4.6","type":"chat","status":"active","enabled":true,"cost":[{"input":3.0,"output":15.0}],"variants":[{"id":"low"},{"id":"high"}],"experimental":{"defaultVariant":"high"}},
                {"providerID":"opencode","modelID":"veo-3.1","name":"Veo 3.1","type":"video","status":"active","enabled":true,"cost":{"input":1.0,"output":1.0},"variants":[]},
                {"providerID":"opencode","modelID":"old-model","name":"Old Model","type":"chat","status":"deprecated","enabled":true,"cost":{"input":1.0,"output":1.0},"variants":[]},
                {"providerID":"opencode-go","modelID":"subq-savant-1.5","name":"SubQ Savant 1.5","type":"chat","status":"beta","enabled":true,"cost":{"input":0.1,"output":0.5},"variants":[{"id":"low"},{"id":"high"},{"id":"max"}],"experimental":{"defaultVariant":"high"}},
                {"providerID":"opencode-go","modelID":"disabled-m","name":"Disabled","enabled":false,"variants":[]},
                {"providerID":"anthropic","modelID":"claude-opus-4-6","name":"Claude Opus 4.6","type":"chat","status":"active","enabled":true,"cost":{"input":5.0,"output":25.0},"variants":[{"id":"high"}]},
                {"providerID":"shisui","modelID":"deepseek-chat","name":"deepseek-chat","enabled":true,"variants":[]}
            ]
        }"#;
        let models = parse_opencode_api_catalog(sample, Some(providers)).expect("parse catalog");
        // video + deprecated + disabled 必须全部过滤，剩下 5 个对话模型
        assert_eq!(models.len(), 5);
        assert_eq!(models[0].id, "opencode-go/subq-savant-1.5");
        assert_eq!(models[0].provider_name, "OpenCode Go");
        assert!(!models[0].is_free);
        assert_eq!(models[0].default_variant.as_deref(), Some("high"));
        assert_eq!(models[0].variants, vec!["low", "high", "max"]);

        // OpenCode API 付费模型必须标记 is_free=false 且独立排在免费模型之前
        assert_eq!(models[1].id, "opencode/claude-sonnet-4-6");
        assert_eq!(models[1].provider_name, "OpenCode API");
        assert!(!models[1].is_free);
        assert_eq!(models[1].default_variant.as_deref(), Some("high"));

        assert_eq!(models[2].id, "anthropic/claude-opus-4-6");
        assert_eq!(models[2].provider_name, "Anthropic");
        assert!(!models[2].is_free);

        assert_eq!(models[3].id, "shisui/deepseek-chat");
        assert_eq!(models[3].source, "shisui_profile");
        assert!(!models[3].is_free);

        // 真正免费的 OpenCode API 模型（cost.input == 0 && cost.output == 0）排在末尾且 is_free=true
        assert_eq!(models[4].id, "opencode/big-pickle");
        assert_eq!(models[4].provider_name, "OpenCode API");
        assert!(models[4].is_free);
        assert!(models[4].variants.is_empty());

        // 兼容旧单参数测试辅助
        let simple = parse_opencode_api_models_json(sample).expect("parse simple");
        assert_eq!(simple.len(), 5);

        let fallback = parse_opencode_models_lines("opencode/big-pickle\nopencode-go/glm-5.3-flash\n");
        assert_eq!(fallback.len(), 2);
        assert_eq!(fallback[0].id, "opencode-go/glm-5.3-flash");
        assert!(!fallback[0].is_free);
        assert!(fallback[1].is_free);

        // waitForPlugins 数据长度解析
        assert_eq!(parse_plugins_data_len(r#"{"data":[]}"#), Some(0));
        assert_eq!(parse_plugins_data_len(r#"{"data":[{},{}]}"#), Some(2));

        // service.json 环回地址安全校验：只允许 http://127.0.0.1:<port> 或 http://localhost:<port>
        assert_eq!(
            validate_loopback_opencode_service_url("http://127.0.0.1:28894/").as_deref(),
            Some("http://127.0.0.1:28894")
        );
        assert_eq!(
            validate_loopback_opencode_service_url("http://localhost:4096").as_deref(),
            Some("http://localhost:4096")
        );
        assert_eq!(validate_loopback_opencode_service_url("https://127.0.0.1:28894"), None);
        assert_eq!(validate_loopback_opencode_service_url("http://192.168.1.10:28894"), None);
        assert_eq!(validate_loopback_opencode_service_url("http://evil.example:80"), None);
        assert_eq!(validate_loopback_opencode_service_url("http://127.0.0.1:28894/evil"), None);
        assert_eq!(validate_loopback_opencode_service_url("http://user@127.0.0.1:28894"), None);
        assert_eq!(validate_loopback_opencode_service_url("http://127.0.0.1:0"), None);

        assert_eq!(
            format_opencode_model_spec(Some("opencode-go/subq-savant-1.5"), Some("high")).as_deref(),
            Some("opencode-go/subq-savant-1.5#high")
        );
        assert_eq!(
            format_opencode_model_spec(Some("opencode-go/subq-savant-1.5#low"), Some("max")).as_deref(),
            Some("opencode-go/subq-savant-1.5#max")
        );
        assert_eq!(
            format_opencode_model_spec(Some("opencode/big-pickle"), Some("default")).as_deref(),
            Some("opencode/big-pickle")
        );
        assert_eq!(format_opencode_model_spec(None, Some("high")), None);

        // 显式选择 OpenCode 原生模型时，即使 shisui_profile 未配置也不应阻断
        let plugin_dir = Path::new("C:\\sandbox\\.shisui-plugin");
        let pref = EngineUserPref {
            credential_mode: "shisui_profile".to_string(),
            ..Default::default()
        };
        let empty_provider = ai_providers::Provider::default();
        let (cfg_native, spec) = build_opencode_runtime_config_with_mcp(
            plugin_dir,
            true,
            &pref,
            &empty_provider,
            None,
            Some("opencode-go/subq-savant-1.5"),
            true,
        )
        .expect("explicit opencode model must work without shisui profile");
        assert_eq!(spec.as_deref(), Some("opencode-go/subq-savant-1.5"));
        assert_eq!(cfg_native["permission"]["websearch"], "deny");
        assert!(cfg_native.get("model").is_none());

        assert_eq!(
            opencode_workspace_dir(Path::new("C:\\data")),
            PathBuf::from("C:\\data\\shisui-advisor")
        );
    }

    #[test]
    fn extract_text_filters_reasoning_events_and_redact_masks_multiple_auth_tokens() {
        let jsonl = concat!(
            r#"{"type":"step_start","sessionID":"ses_r1","part":{"type":"step-start"}}"#,
            "\n",
            r#"{"type":"reasoning","sessionID":"ses_r1","part":{"type":"reasoning","text":"INTERNAL THOUGHT SECRET"}}"#,
            "\n",
            r#"{"type":"text","sessionID":"ses_r1","part":{"type":"reasoning","text":"ALSO INTERNAL"}}"#,
            "\n",
            r#"{"type":"tool_use","sessionID":"ses_r1","part":{"type":"tool","text":"TOOL OUTPUT"}}"#,
            "\n",
            r#"{"type":"text","sessionID":"ses_r1","part":{"type":"text","text":"正式研报结论。"}}"#,
            "\n",
            r#"{"type":"step_finish","sessionID":"ses_r1","part":{"type":"step-finish","reason":"stop"}}"#
        );
        let (txt, sid) = extract_text_from_cli_output(jsonl);
        assert_eq!(txt, "正式研报结论。");
        assert_eq!(sid.as_deref(), Some("ses_r1"));
        assert!(!txt.contains("INTERNAL"));
        assert!(!txt.contains("TOOL OUTPUT"));

        let raw = "Header1: Bearer tok_first_12345; Header2: bearer tok_second_67890; Auth3: Basic b3BlbmNvZGU6c2VjcmV0";
        let redacted = redact_secrets(raw, &[]);
        assert!(!redacted.contains("tok_first_12345"), "{redacted}");
        assert!(!redacted.contains("tok_second_67890"), "{redacted}");
        assert!(!redacted.contains("b3BlbmNvZGU6c2VjcmV0"), "{redacted}");
        assert_eq!(redacted.matches("[REDACTED]").count(), 3, "{redacted}");
    }

    #[test]
    fn verbatim_prefix_ipv6_loopback_semver_sort_and_credential_isolation() {
        // Windows \\?\ 前缀在 plugin URI、x-opencode-directory 和工作区路径中均应剥离
        let verbatim_plugin = Path::new(r"\\?\C:\Users\demo\shisui-advisor\.shisui-plugin");
        let cfg = build_opencode_sandbox_config(verbatim_plugin, false);
        let uri = cfg["plugin"][0].as_str().unwrap();
        assert!(
            uri.starts_with("file:///C:/Users/demo/"),
            "不得残留 verbatim 前缀：{uri}"
        );
        assert!(!uri.contains("%3F"), "{uri}");

        let dir_hdr = opencode_directory_header_value(Path::new(r"\\?\D:\data\shisui-advisor"));
        assert_eq!(dir_hdr, r"D:\data\shisui-advisor");

        // IPv6 环回允许
        assert_eq!(
            validate_loopback_opencode_service_url("http://[::1]:28894/").as_deref(),
            Some("http://[::1]:28894")
        );

        // 版本号排序：2.10.0 必须大于 2.9.0
        assert!(parse_version_sort_key("2.10.0") > parse_version_sort_key("2.9.0"));
        assert!(parse_version_sort_key("v2.10.0") > parse_version_sort_key("v2.9.5"));

        // OMP/CustomCLI 的 apply_credential_env_for 必须校验 base_url 拦截 SSRF/非 HTTPS 带 Key
        let pref = EngineUserPref {
            credential_mode: "shisui_profile".to_string(),
            ..Default::default()
        };
        let bad_provider = ai_providers::Provider {
            base_url: "http://127.0.0.1:8080/v1".to_string(),
            api_key: "sk-secret-value".to_string(),
            model: "m".to_string(),
            ..Default::default()
        };
        let mut cmd = Command::new("echo");
        assert!(
            apply_credential_env_for(&mut cmd, &pref, &bad_provider).is_err(),
            "带 Key 的非 HTTPS 环回地址必须被拦截"
        );

        // 非强制模式（require_shisui_profile=false）在拾穗档案非法时不得阻断 OpenCode 服务初始化
        let (cfg_ok, _) = build_opencode_runtime_config_with_mcp(
            Path::new(r"C:\sandbox\.shisui-plugin"),
            false,
            &pref,
            &bad_provider,
            None,
            None,
            false,
        )
        .expect("require_shisui_profile=false 不应被无效拾穗档案阻断");
        assert!(cfg_ok.get("provider").is_none());
    }
}
