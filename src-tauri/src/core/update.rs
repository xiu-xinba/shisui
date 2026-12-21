//! 本机一键更新：读取 `%APPDATA%\ashare-quant\updates\latest.json`，
//! 验签并校验安装包 SHA-256 后静默调用 NSIS 安装器并自动重启。
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::core::store;

const UPDATE_PUBLIC_KEY_HEX: &str = include_str!("../../update_signing_pub.hex");

#[derive(Serialize)]
pub struct UpdateInfo {
    pub available: bool,
    pub current: String,
    pub latest: Option<String>,
    pub notes: Option<String>,
    pub file: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    pub source: String,
    pub error: Option<String>,
    /// 上一次安装尝试的落盘结果；用于安装器失败后重新打开时提示，不参与版本判断。
    pub last_result: Option<UpdateResult>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct UpdateResult {
    pub status: String,
    pub version: String,
    #[serde(default)]
    pub message: String,
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    file: String,
    #[serde(default)]
    sha256: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    signature: String,
}

pub fn updates_dir() -> PathBuf {
    store::data_dir().join("updates")
}

fn manifest_path() -> PathBuf {
    updates_dir().join("latest.json")
}

fn result_path() -> PathBuf {
    updates_dir().join("update_result.json")
}

fn log_path() -> PathBuf {
    updates_dir().join("update.log")
}

fn read_result() -> Option<UpdateResult> {
    let text = std::fs::read_to_string(result_path()).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_result(result: &UpdateResult) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(result)
        .map_err(|e| format!("序列化更新状态失败：{e}"))?;
    store::write_atomic(&result_path(), &data)
        .map_err(|e| format!("写入更新状态失败：{e:#}"))
}

fn base_info(current: &str, source: String) -> UpdateInfo {
    UpdateInfo {
        available: false,
        current: current.to_string(),
        latest: None,
        notes: None,
        file: None,
        size: None,
        source,
        error: None,
        last_result: read_result(),
    }
}

fn version_parts(v: &str) -> Option<Vec<u32>> {
    v.trim()
        .trim_start_matches('v')
        .split('.')
        .map(|p| {
            if p.is_empty() || p.len() > 10 || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            p.parse::<u32>().ok()
        })
        .collect()
}

fn version_gt(a: &str, b: &str) -> bool {
    let (Some(pa), Some(pb)) = (version_parts(a), version_parts(b)) else {
        return false;
    };
    let n = pa.len().max(pb.len());
    for i in 0..n {
        let x = *pa.get(i).unwrap_or(&0);
        let y = *pb.get(i).unwrap_or(&0);
        if x != y {
            return x > y;
        }
    }
    false
}

/// 运行期真实版本：Cargo 三段 + 第四段修订（installer/version.4th，build.rs 嵌入）。
/// 第四段为 0 时返回三段（保持既有的 1.3.N 形态）；.N 安装后必须返回 1.3.N.N，
/// 否则应用会永远把 1.3.N.N 当作可用更新（回环提示）。
pub fn current_version() -> String {
    let fourth = env!("SHISUI_VERSION_4TH");
    if fourth == "0" {
        env!("CARGO_PKG_VERSION").to_string()
    } else {
        format!("{}.{}", env!("CARGO_PKG_VERSION"), fourth)
    }
}

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    if !s.is_ascii() || !s.len().is_multiple_of(2) {
        return None;
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i < bytes.len() {
        let hi = (bytes[i] as char).to_digit(16)?;
        let lo = (bytes[i + 1] as char).to_digit(16)?;
        out.push((hi * 16 + lo) as u8);
        i += 2;
    }
    Some(out)
}

/// 更新清单版本接受三段 `1.3.N` 或四段 `1.3.N.K`（K = 同 patch 内的小步
/// 更新序号，无前导零；0 省略为三段；2026-11-23 用户决策：微内容更新不递增三段位）。
/// 仍拒绝：五段以上、预发布后缀、空段、非数字、带前导零的第四段。
fn valid_version(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    let digits = |p: &str| {
        !p.is_empty()
            && p.len() <= 10
            && p.bytes().all(|b| b.is_ascii_digit())
            && p.parse::<u32>().is_ok()
    };
    let canonical_fourth = |p: &str| p == "0" || (!p.starts_with('0') && digits(p));
    match parts.len() {
        3 => parts.iter().all(|p| digits(p)),
        4 => parts[..3].iter().all(|p| digits(p)) && canonical_fourth(parts[3]),
        _ => false,
    }
}

fn valid_update_file(version: &str, file: &str) -> bool {
    if file != format!("Shisui-Setup-{version}.exe") {
        return false;
    }
    file.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

fn signing_payload(version: &str, file: &str, sha256: &str, notes: &str) -> String {
    format!("shisui-update-v1\n{version}\n{file}\n{sha256}\n{notes}")
}

fn verify_signature_with_key(
    public_key: &[u8],
    payload: &[u8],
    signature: &[u8],
) -> Result<(), String> {
    UnparsedPublicKey::new(&ED25519, public_key)
        .verify(payload, signature)
        .map_err(|_| "更新清单签名无效".to_string())
}

fn verify_manifest_with_key(m: &Manifest, public_key_hex: &str) -> Result<(), String> {
    if m.version.trim() != m.version || !valid_version(&m.version) {
        return Err("更新清单版本号无效".to_string());
    }
    if m.file.trim() != m.file || !valid_update_file(&m.version, &m.file) {
        return Err("更新清单文件名无效".to_string());
    }
    if m.sha256.trim() != m.sha256
        || m.sha256.len() != 64
        || !m
            .sha256
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err("更新清单 sha256 无效".to_string());
    }
    if m.signature.len() != 128 || m.signature.trim() != m.signature {
        return Err("更新清单签名格式无效".to_string());
    }
    let signature = decode_hex(&m.signature)
        .ok_or_else(|| "更新清单签名格式无效".to_string())?;
    if signature.len() != 64 {
        return Err("更新清单签名格式无效".to_string());
    }

    let key_hex = public_key_hex.trim();
    if key_hex.len() != 64 {
        return Err("内置更新公钥无效".to_string());
    }
    let public_key =
        decode_hex(key_hex).ok_or_else(|| "内置更新公钥无效".to_string())?;
    if public_key.len() != 32 {
        return Err("内置更新公钥无效".to_string());
    }

    let payload = signing_payload(&m.version, &m.file, &m.sha256, &m.notes);
    verify_signature_with_key(&public_key, payload.as_bytes(), &signature)
}

fn verify_manifest(m: &Manifest) -> Result<(), String> {
    verify_manifest_with_key(m, UPDATE_PUBLIC_KEY_HEX.trim())
}

fn is_stale_staging_exe_name(name: &str) -> bool {
    let rest = name
        .strip_prefix("ShisuiUpdateAgent-")
        .or_else(|| name.strip_prefix("Shisui-Setup-"));
    let Some(rest) = rest else { return false };
    let Some(hex) = rest.strip_suffix(".exe") else { return false };
    hex.len() == 32 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// 尽力清理更新目录中残留的历史暂存可执行文件（`ShisuiUpdateAgent-<32hex>.exe` / `Shisui-Setup-<32hex>.exe`）。
/// 正在运行或被锁定的文件会因权限/共享冲突自然跳过，不影响正常安装包与清单。
pub fn cleanup_stale_staging_in(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else { continue };
        if !is_stale_staging_exe_name(name_str) {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if !meta.file_type().is_file() {
            continue;
        }
        let _ = std::fs::remove_file(&path);
    }
}

pub fn check() -> UpdateInfo {
    cleanup_stale_staging_in(&updates_dir());
    let current = current_version();
    let source = manifest_path().display().to_string();
    let text = match std::fs::read_to_string(manifest_path()) {
        Ok(t) => t,
        Err(_) => {
            let mut info = base_info(&current, source);
            info.notes = Some(
                "未发现更新包。把新安装包和 latest.json 放到更新目录后，再点「检查更新」。".into(),
            );
            return info;
        }
    };
    let m: Manifest = match serde_json::from_str(&text) {
        Ok(m) => m,
        Err(e) => {
            let mut info = base_info(&current, source);
            info.error = Some(format!("更新清单解析失败：{e}"));
            return info;
        }
    };
    if let Err(err) = verify_manifest(&m) {
        let mut info = base_info(&current, source);
        info.error = Some(err);
        return info;
    }
    let newer = version_gt(&m.version, &current);
    let mut info = UpdateInfo {
        available: false,
        current: current.clone(),
        latest: Some(m.version.clone()),
        notes: if m.notes.is_empty() { None } else { Some(m.notes.clone()) },
        file: Some(m.file.clone()),
        size: None,
        source,
        error: None,
        last_result: read_result(),
    };
    if !newer {
        info.notes = Some(format!("已是最新版本 v{current}"));
        return info;
    }
    let dir = updates_dir();
    let file_path = dir.join(&m.file);
    let inside = dir
        .canonicalize()
        .ok()
        .zip(file_path.canonicalize().ok())
        .is_some_and(|(d, f)| f.starts_with(&d));
    if !inside || !file_path.is_file() {
        info.error = Some("更新清单指向的安装包不存在或越界".into());
        return info;
    }
    info.size = file_path.metadata().ok().map(|x| x.len());
    match sha256_file(&file_path) {
        Ok(actual) if actual == m.sha256 => info.available = true,
        Ok(_) => info.error = Some("更新包 SHA-256 校验失败".into()),
        Err(_) => info.error = Some("更新包 SHA-256 校验失败".into()),
    }
    info
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path).map_err(|e| format!("打开安装包失败：{e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("读取安装包失败：{e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// 去掉 Windows canonicalize 产生的 verbatim 前缀，交给原生更新助手与安装器使用普通路径。
fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy().to_string();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        text
    }
}

/// 原生更新助手与主程序一起安装：必须来自当前 exe 所在目录，缺失时明确拒绝，不回退到隐藏脚本。
fn setup_helper_path() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("获取当前程序路径失败：{e}"))?;
    let dir = exe.parent().ok_or_else(|| "无法定位当前程序目录".to_string())?;
    let helper = dir.join("shisui-setup-helper.exe");
    if !helper.is_file() {
        return Err("缺少原生更新助手 shisui-setup-helper.exe，拒绝启动更新".to_string());
    }
    Ok(helper)
}

fn helper_nonce() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::getrandom(&mut bytes).is_err() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        bytes[..8].copy_from_slice(&nanos.to_le_bytes());
        bytes[8..12].copy_from_slice(&std::process::id().to_le_bytes());
        bytes[12..].fill(0x5a);
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 将已随程序安装的原生 helper 独占复制为临时副本后执行；create_new 不跟随符号链接，
/// 已存在的同名文件/目录/重解析点一律拒绝（随机名碰撞则换名重试，不删除既有目标）。
fn copy_helper_exclusive(bytes: &[u8], staging_dir: &Path) -> std::io::Result<PathBuf> {
    for _ in 0..8 {
        let dst = staging_dir.join(format!("ShisuiUpdateAgent-{}.exe", helper_nonce()));
        match write_new_file_exclusive(&dst, bytes) {
            Ok(()) => return Ok(dst),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "无法为原生更新助手分配唯一临时路径"))
}


#[cfg(windows)]
fn write_new_file_exclusive(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(path)?;
    if let Err(e) = file.write_all(bytes).and_then(|_| file.flush()) {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(e);
    }
    Ok(())
}


/// 更新安装进行中标记：防止重复启动更新助手（成功后进程随即退出，无需复位）。
static UPDATE_IN_PROGRESS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 校验并启动独立原生更新助手（shisui-setup-helper.exe update-agent）。助手独立于
/// 主程序进程树，不会被 taskkill /T 波及；主程序在命令返回后主动退出，助手等待退出、
/// 以可视安装模式（/UPDATEVIEW，显示进度与文件展开日志）安装、校验版本并重启。
#[derive(Clone, Debug, Serialize)]
pub struct PreparedUpdate {
    pub version: String,
    pub file: String,
    pub size: u64,
    pub sha256: String,
    pub notes: String,
}

/// prepare 时冻结的安装目标：安装阶段只使用这份快照，不再读取可变 latest.json。
#[derive(Clone, Debug)]
struct PreparedSnapshot {
    info: PreparedUpdate,
    path: PathBuf,
}

fn prepared_slot() -> &'static std::sync::Mutex<Option<PreparedSnapshot>> {
    static SLOT: std::sync::OnceLock<std::sync::Mutex<Option<PreparedSnapshot>>> =
        std::sync::OnceLock::new();
    SLOT.get_or_init(|| std::sync::Mutex::new(None))
}

/// 安装助手回读运行版本用的 CLI 输出；与 `get_app_status.version` 同源。
pub fn write_version_info(path: &Path) -> Result<(), String> {
    std::fs::write(path, format!("{}\n", current_version()))
        .map_err(|e| format!("写入运行版本失败：{e}"))
}

/// 只做本地包校验与元数据读取，不启动安装助手；供更新界面展示“已验签/可安装”。
/// 校验通过后把版本/SHA/实际路径冻结在进程内，后续 install 不再读取 latest.json。
pub fn prepare() -> Result<PreparedUpdate, String> {
    let snapshot = prepare_snapshot()?;
    let info = snapshot.info.clone();
    let mut guard = prepared_slot()
        .lock()
        .map_err(|_| "更新准备状态锁失败".to_string())?;
    *guard = Some(snapshot);
    Ok(info)
}

fn prepare_snapshot() -> Result<PreparedSnapshot, String> {
    let current = current_version();
    let text = std::fs::read_to_string(manifest_path())
        .map_err(|_| "未发现更新清单，请先放置 latest.json".to_string())?;
    let m: Manifest = serde_json::from_str(&text).map_err(|e| format!("更新清单解析失败：{e}"))?;
    verify_manifest(&m)?;
    if !version_gt(&m.version, &current) {
        return Err("当前已是最新版本".to_string());
    }
    if m.file.is_empty() || m.file.contains('/') || m.file.contains('\\') || m.file.contains("..") {
        return Err("更新文件名无效".to_string());
    }
    let dir = updates_dir();
    let path = dir.join(&m.file);
    let canonical = path.canonicalize().map_err(|e| format!("更新包不存在：{e}"))?;
    let dir_canonical = dir.canonicalize().map_err(|e| format!("更新目录不可用：{e}"))?;
    if !canonical.starts_with(&dir_canonical) {
        return Err("更新包路径越界".to_string());
    }
    if m.sha256.trim().is_empty() {
        return Err("更新清单缺少 sha256，拒绝安装".to_string());
    }
    let actual = sha256_file(&canonical)?;
    if !actual.eq_ignore_ascii_case(m.sha256.trim()) {
        return Err("更新包 SHA-256 校验失败".to_string());
    }
    let size = canonical.metadata().map(|x| x.len()).map_err(|e| format!("读取更新包大小失败：{e}"))?;
    Ok(PreparedSnapshot {
        info: PreparedUpdate { version: m.version, file: m.file, size, sha256: actual, notes: m.notes },
        path: canonical,
    })
}

pub fn install() -> Result<String, String> {
    use std::sync::atomic::Ordering;
    if UPDATE_IN_PROGRESS.swap(true, Ordering::SeqCst) {
        return Err("已有更新正在进行，请勿重复启动".to_string());
    }
    let prepared = match prepared_slot().lock() {
        Ok(guard) => guard.clone(),
        Err(_) => {
            UPDATE_IN_PROGRESS.store(false, Ordering::SeqCst);
            return Err("更新准备状态锁失败".to_string());
        }
    };
    let Some(snapshot) = prepared else {
        UPDATE_IN_PROGRESS.store(false, Ordering::SeqCst);
        return Err("尚未校验更新包，请先执行 prepare_update".to_string());
    };
    let result = install_prepared(&snapshot);
    if result.is_err() {
        UPDATE_IN_PROGRESS.store(false, Ordering::SeqCst);
    }
    result
}

#[derive(Debug)]
struct InstallPlan {
    installer: PathBuf,
    version: String,
    sha256: String,
}

/// 安装计划只接受 prepare 冻结的版本/SHA/路径；不读取 latest.json。
fn install_plan(snapshot: &PreparedSnapshot, current: &str) -> Result<InstallPlan, String> {
    if !version_gt(&snapshot.info.version, current) {
        return Err("当前已是最新版本".to_string());
    }
    if snapshot.info.sha256.trim().is_empty() {
        return Err("更新快照缺少 sha256，拒绝安装".to_string());
    }
    let actual = sha256_file(&snapshot.path)?;
    if !actual.eq_ignore_ascii_case(snapshot.info.sha256.trim()) {
        return Err("更新包 SHA-256 校验失败（prepare 后文件已变化）".to_string());
    }
    Ok(InstallPlan {
        installer: snapshot.path.clone(),
        version: snapshot.info.version.clone(),
        sha256: actual,
    })
}

fn install_prepared(snapshot: &PreparedSnapshot) -> Result<String, String> {
    let current = current_version();
    let plan = install_plan(snapshot, &current)?;
    let exe = std::env::current_exe().map_err(|e| format!("获取当前程序路径失败：{e}"))?;

    #[cfg(not(windows))]
    {
        let _ = plan;
        return Err("仅支持 Windows".to_string());
    }

    #[cfg(windows)]
    {
        let helper = match setup_helper_path() {
            Ok(path) => path,
            Err(e) => {
                let _ = write_result(&UpdateResult { status: "failed".into(), version: plan.version.clone(), message: e.clone() });
                return Err(e);
            }
        };
        let bytes = match std::fs::read(&helper) {
            Ok(bytes) => bytes,
            Err(e) => {
                let message = format!("读取原生更新助手失败：{e}");
                let _ = write_result(&UpdateResult { status: "failed".into(), version: plan.version.clone(), message: message.clone() });
                return Err(message);
            }
        };
        let staging_dir = updates_dir();
        if let Err(e) = std::fs::create_dir_all(&staging_dir) {
            let message = format!("创建更新状态目录失败：{e}");
            return Err(message);
        }
        let agent = match copy_helper_exclusive(&bytes, &staging_dir) {
            Ok(path) => path,
            Err(e) => {
                let message = format!("准备原生更新助手失败：{e}");
                let _ = write_result(&UpdateResult { status: "failed".into(), version: plan.version.clone(), message: message.clone() });
                return Err(message);
            }
        };
        let _ = write_result(&UpdateResult {
            status: "running".into(),
            version: plan.version.clone(),
            message: "正在启动更新助手".into(),
        });
        let spawned = std::process::Command::new(&agent)
            .arg("update-agent")
            .arg("-AppPid").arg(std::process::id().to_string())
            .arg("-Installer").arg(display_path(&plan.installer))
            .arg("-Exe").arg(display_path(&exe))
            .arg("-Version").arg(&plan.version)
            .arg("-Sha256").arg(&plan.sha256)
            .arg("-Result").arg(display_path(&result_path()))
            .arg("-Log").arg(display_path(&log_path()))
            .arg("-StagingDir").arg(display_path(&staging_dir))
            .spawn();
        match spawned {
            Ok(_) => Ok("更新助手已启动，软件将自动关闭并重启".to_string()),
            Err(e) => {
                let _ = std::fs::remove_file(&agent);
                let message = format!("启动更新助手失败：{e}");
                let _ = write_result(&UpdateResult { status: "failed".into(), version: plan.version.clone(), message: message.clone() });
                Err(message)
            }
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    const TEST_PUBLIC_KEY_HEX: &str =
        "d59724252264aeb74310cae0cc0d2c796098af094d34b4347f5671dbde0ffaa8";
    const TEST_SIGNATURE_HEX: &str = "42fd1cd12d61b901af395eb8a1e069bd808d9f55cc620c94c43adee8e11d7b87cdd85c4d41ee4f84ebaa2d14ab02e9130992a8a483d7893767b347e97657a504";

    fn fixture_manifest() -> Manifest {
        Manifest {
            version: "1.2.3".to_string(),
            file: "Shisui-Setup-1.2.3.exe".to_string(),
            sha256: "ab".repeat(32),
            notes: "测试".to_string(),
            signature: TEST_SIGNATURE_HEX.to_string(),
        }
    }

    fn test_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-tmp")
            .join(format!("update-{tag}-{}-{nanos}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create update test dir");
        dir
    }

    #[test]
    fn helper_copy_is_exclusive_and_never_clobbers_existing_targets() {
        let dir = test_dir("helper-exclusive");
        let path = dir.join("agent-copy.bin");
        write_new_file_exclusive(&path, b"first").expect("首次独占创建应成功");
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        assert!(write_new_file_exclusive(&path, b"second").is_err(), "必须拒绝已存在的目标");
        assert_eq!(std::fs::read(&path).unwrap(), b"first", "拒绝时不得截断既有文件");
        let blocked = dir.join("agent-dir");
        std::fs::create_dir_all(&blocked).unwrap();
        assert!(write_new_file_exclusive(&blocked, b"x").is_err(), "目录目标必须拒绝");
        assert!(blocked.is_dir(), "拒绝时不得删除目标");
        let staging = dir.join("agent-staging");
        std::fs::create_dir_all(&staging).unwrap();
        let copied = copy_helper_exclusive(b"copied-agent-bytes", &staging).expect("复制 helper 应成功");
        assert_eq!(std::fs::read(&copied).unwrap(), b"copied-agent-bytes");
        let _ = std::fs::remove_file(&copied);
        let _ = std::fs::remove_dir_all(&dir);
    }


    #[test]
    fn decode_hex_accepts_valid_even_length() {
        assert_eq!(decode_hex("00ff10"), Some(vec![0x00, 0xff, 0x10]));
        assert_eq!(decode_hex(""), Some(Vec::new()));
    }

    #[test]
    fn decode_hex_rejects_invalid_input() {
        assert_eq!(decode_hex("0"), None);
        assert_eq!(decode_hex("0g"), None);
        assert_eq!(decode_hex("éé"), None);
    }

    #[test]
    fn version_format_is_strict() {
        assert!(valid_version("1.2.3"));
        assert!(valid_version("1.2.16"));
        // 2026-11-23 用户决策：四段 x.y.z.K（K 无前导零）= 同 patch 内的小步更新。
        assert!(valid_version("1.2.3.0"));
        assert!(valid_version("1.3.10.1"));
        assert!(valid_version("1.3.10.12"));
        assert!(!valid_version("1.3.10.01"), "第四段不允许前导零");
        assert!(!valid_version("1"));
        assert!(!valid_version(""));
        assert!(!valid_version("1..2"));
        assert!(!valid_version("1.2.3-beta"));
        assert!(!valid_version(" 1.2.3"));
        assert!(!valid_version("1.2.3 "));
        // 超过四段与预发布后缀仍然拒绝。
        assert!(!valid_version("1.2.3.0.1"));
        assert!(!valid_version("1.2.3.0.0"));
        assert!(!valid_version("1.2.3-rc"));
        assert!(!valid_version("1.2.3.invalid"));
    }

    #[test]
    fn valid_version_rejects_u32_overflow() {
        assert!(valid_version("4294967295.4294967295.4294967295.4294967295"));
        assert!(!valid_version("4294967296.0.0"));
        assert!(!valid_version("1.4294967296.0"));
        assert!(!valid_version("1.2.4294967296"));
        assert!(!valid_version("1.2.3.4294967296"));
        assert!(!valid_version("1.2.3.99999999999"));
        assert!(!version_gt("4294967296.0.0", "1.0.0"));
        assert!(!version_gt("1.2.3.4294967296", "1.2.3"));
    }

    #[test]
    fn version_gt_handles_fourth_segment() {
        assert!(version_gt("1.3.10.1", "1.3.10"));
        assert!(version_gt("1.3.10.2", "1.3.10.1"));
        assert!(!version_gt("1.3.10", "1.3.10.1"));
        assert!(!version_gt("1.3.10.1", "1.3.10.1"));
        // 三段与 .0 等价。
        assert!(!version_gt("1.3.10", "1.3.10.0"));
        assert!(version_gt("1.3.11", "1.3.10.9"));
    }

    #[test]
    fn version_info_writes_current_four_part_or_three_part_version() {
        let dir = test_dir("version-info");
        let path = dir.join("version.txt");
        write_version_info(&path).expect("write version info");
        let text = std::fs::read_to_string(&path).expect("read version info");
        assert_eq!(text.trim(), current_version());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_plan_uses_prepared_version_and_sha_not_mutable_manifest() {
        let dir = test_dir("prepared-binding");
        let installer = dir.join("Shisui-Setup-1.4.0.6.exe");
        std::fs::write(&installer, b"prepared package bytes").unwrap();
        let sha = sha256_file(&installer).unwrap();
        let snapshot = PreparedSnapshot {
            info: PreparedUpdate {
                version: "1.4.0.6".into(),
                file: "Shisui-Setup-1.4.0.6.exe".into(),
                size: 22,
                sha256: sha.clone(),
                notes: "测试".into(),
            },
            path: installer.canonicalize().unwrap(),
        };
        // prepare 之后切换清单：install_plan 不读取它，仍使用冻结的 1.4.0.6/SHA。
        std::fs::write(
            dir.join("latest.json"),
            r#"{"version":"1.4.0.7","file":"Shisui-Setup-1.4.0.7.exe","sha256":"ffff"}"#,
        )
        .unwrap();
        let plan = install_plan(&snapshot, "1.4.0.5").expect("plan");
        assert_eq!(plan.version, "1.4.0.6");
        assert_eq!(plan.sha256, sha);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_without_prepare_is_rejected() {
        *prepared_slot().lock().expect("prepared slot") = None;
        let err = install().unwrap_err();
        assert!(err.contains("prepare_update"), "{err}");
    }

    #[test]
    fn install_plan_rejects_package_changed_after_prepare() {
        let dir = test_dir("prepared-tamper");
        let installer = dir.join("Shisui-Setup-1.4.0.6.exe");
        std::fs::write(&installer, b"original bytes").unwrap();
        let sha = sha256_file(&installer).unwrap();
        let snapshot = PreparedSnapshot {
            info: PreparedUpdate {
                version: "1.4.0.6".into(),
                file: "Shisui-Setup-1.4.0.6.exe".into(),
                size: 14,
                sha256: sha,
                notes: String::new(),
            },
            path: installer.canonicalize().unwrap(),
        };
        std::fs::write(&installer, b"replaced bytes").unwrap();
        let err = install_plan(&snapshot, "1.4.0.5").unwrap_err();
        assert!(err.contains("SHA-256"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }


    #[test]
    fn version_comparison_is_numeric() {
        assert!(version_gt("1.2.10", "1.2.9"));
        assert!(version_gt("v1.3.0", "1.2.99"));
        assert!(!version_gt("1.2.3", "1.2.3"));
        assert!(!version_gt("1.2.3", "1.2.3.0"));
        assert!(!version_gt("1.2.3", "1.2.4"));
    }

    #[test]
    fn display_path_strips_windows_verbatim_prefix() {
        assert_eq!(display_path(Path::new(r"\\?\C:\Shisui\Shisui.exe")), r"C:\Shisui\Shisui.exe");
        assert_eq!(
            display_path(Path::new(r"\\?\UNC\server\share\Shisui.exe")),
            r"\\server\share\Shisui.exe"
        );
        assert_eq!(display_path(Path::new(r"C:\Shisui\Shisui.exe")), r"C:\Shisui\Shisui.exe");
    }




    #[test]
    fn update_result_serializes_roundtrip() {        let result = UpdateResult {
            status: "failed".into(),
            version: "1.2.4".into(),
            message: "安装程序退出码 1".into(),
        };
        let text = serde_json::to_string(&result).expect("serialize");
        let back: UpdateResult = serde_json::from_str(&text).expect("deserialize");
        assert_eq!(back.status, "failed");
        assert_eq!(back.version, "1.2.4");
        assert_eq!(back.message, "安装程序退出码 1");
    }

    #[test]
    fn update_file_must_match_version_and_charset() {
        assert!(valid_update_file("1.2.3", "Shisui-Setup-1.2.3.exe"));
        assert!(!valid_update_file("1.2.3", "Shisui-Setup-1.2.4.exe"));
        assert!(!valid_update_file("1.2.3", "../Shisui-Setup-1.2.3.exe"));
        assert!(!valid_update_file("1.2.3", "Shisui-Setup-1.2.3.exe\\x"));
        assert!(!valid_update_file("1.2.3", "Other-Setup-1.2.3.exe"));
        assert!(!valid_update_file("1.2.3", "Shisui-Setup-1.2.3.exe "));
    }

    #[test]
    fn signing_payload_has_exact_field_order_and_no_trailing_newline_after_notes() {
        let payload = signing_payload("1.2.3", "Shisui-Setup-1.2.3.exe", "ab", "测试");
        assert_eq!(
            payload,
            "shisui-update-v1\n1.2.3\nShisui-Setup-1.2.3.exe\nab\n测试"
        );
        let empty_notes = signing_payload("1.2.3", "Shisui-Setup-1.2.3.exe", "ab", "");
        assert!(empty_notes.ends_with('\n'));
    }

    #[test]
    fn rfc8032_vector_one_verifies_empty_message() {
        let public_key = decode_hex(
            "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
        )
        .expect("public key");
        let signature = decode_hex(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
        )
        .expect("signature");
        assert!(verify_signature_with_key(&public_key, b"", &signature).is_ok());
        assert!(verify_signature_with_key(&public_key, b"x", &signature).is_err());
    }

    #[test]
    fn accepts_test_fixture_signature() {
        assert!(verify_manifest_with_key(&fixture_manifest(), TEST_PUBLIC_KEY_HEX).is_ok());
    }

    #[test]
    fn rejects_tampered_manifest_fields() {
        let base = fixture_manifest();

        let mut m = fixture_manifest();
        m.version = "1.2.4".to_string();
        m.file = "Shisui-Setup-1.2.4.exe".to_string();
        assert!(verify_manifest_with_key(&m, TEST_PUBLIC_KEY_HEX).is_err());

        let mut m = fixture_manifest();
        m.file = "Shisui-Setup-1.2.4.exe".to_string();
        assert!(verify_manifest_with_key(&m, TEST_PUBLIC_KEY_HEX).is_err());

        let mut m = fixture_manifest();
        m.sha256 = "cd".repeat(32);
        assert!(verify_manifest_with_key(&m, TEST_PUBLIC_KEY_HEX).is_err());

        let mut m = fixture_manifest();
        m.notes = "测试2".to_string();
        assert!(verify_manifest_with_key(&m, TEST_PUBLIC_KEY_HEX).is_err());

        let mut m = fixture_manifest();
        m.signature.replace_range(0..1, "0");
        assert!(verify_manifest_with_key(&m, TEST_PUBLIC_KEY_HEX).is_err());

        let mut m = fixture_manifest();
        m.signature.clear();
        assert!(verify_manifest_with_key(&m, TEST_PUBLIC_KEY_HEX).is_err());

        assert!(verify_manifest_with_key(&base, "00").is_err());
    }

    #[test]
    fn cleanup_stale_staging_removes_only_random_32hex_staging_exes() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("update-cleanup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let stale_agent = dir.join(format!("ShisuiUpdateAgent-{}.exe", "a1".repeat(16)));
        let stale_setup = dir.join(format!("Shisui-Setup-{}.exe", "b2".repeat(16)));
        let real_setup = dir.join("Shisui-Setup-1.5.3.exe");
        let latest = dir.join("latest.json");
        for f in [&stale_agent, &stale_setup, &real_setup, &latest] {
            std::fs::write(f, b"x").unwrap();
        }
        cleanup_stale_staging_in(&dir);
        assert!(!stale_agent.exists(), "历史 ShisuiUpdateAgent-<32hex>.exe 应被清理");
        assert!(!stale_setup.exists(), "历史 Shisui-Setup-<32hex>.exe 应被清理");
        assert!(real_setup.exists(), "正式版本安装包不得被误删");
        assert!(latest.exists(), "latest.json 不得被误删");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore]
    fn verifies_generated_manifest_from_env() {
        let path = std::env::var("SHISUI_TEST_MANIFEST")
            .expect("SHISUI_TEST_MANIFEST must point to latest.json");
        let text = std::fs::read_to_string(&path).expect("read generated manifest");
        let manifest: Manifest = serde_json::from_str(&text).expect("parse generated manifest");
        verify_manifest(&manifest).expect("generated manifest signature must verify");
    }
}
