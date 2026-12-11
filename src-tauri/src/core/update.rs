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

pub fn check() -> UpdateInfo {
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
    let file_path = updates_dir().join(&m.file);
    if !file_path.is_file() {
        info.error = Some("更新清单指向的安装包不存在".into());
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

/// 去掉 Windows canonicalize 产生的 `\\?\` 前缀，交给 PowerShell 使用普通路径。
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

fn ps_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// 安装后版本比对片段（严格三段/四段数字比较，禁止字符串前缀匹配）。
/// 单独抽出为常量：助手脚本与行为测试共用同一份文本，避免“等价实现自证正确”。
/// C3：目标 1.2.16 与安装后的 1.2.16.0 等价；1.2.16-rc / 1.2.16.invalid /
/// 1.2.16.0.1 / 1.2.16.1 / 1.2.160.0 一律拒绝（旧实现按段截取前导数字，
/// 会把 -rc、.invalid、第五段等当成合法版本）。
const PS_VERSION_CHECK: &str = r#"
# 严格解析：三段数字，或四段数字（第四段 = 0 或无前导零的正整数，如 1.3.10.1）。
function ConvertTo-VersionParts([string]$v) {
    if ($null -eq $v) { return $null }
    $text = $v.Trim()
    if ($text -notmatch '^[0-9]+\.[0-9]+\.[0-9]+(\.(0|[1-9][0-9]*))?$') { return $null }
    $raw = $text.Split('.')
    $parts = @([int]$raw[0], [int]$raw[1], [int]$raw[2], 0)
    if ($raw.Count -eq 4) { $parts[3] = [int]$raw[3] }
    return ,$parts
}
$installedParts = ConvertTo-VersionParts $installed
$targetParts = ConvertTo-VersionParts $targetVersion
if ($null -eq $installedParts) {
    throw "安装后版本为 $installed，不是有效的三段/四段数字版本"
}
if ($null -eq $targetParts) {
    throw "目标版本 $targetVersion 不是有效的三段/四段数字版本"
}
# 1.3.10.1 式四段包的主程序恒为三段 Cargo 版本（tauri semver）：
# 安装后 exe 的 FileVersion 必须等于目标的前三段，且自身第四段为 0。
$versionOk = $true
for ($i = 0; $i -lt 3; $i++) {
    if ($installedParts[$i] -ne $targetParts[$i]) { $versionOk = $false; break }
}
if ($installedParts[3] -ne 0) { $versionOk = $false }
if (-not $versionOk) {
    throw "安装后版本为 $installed，与目标 $targetVersion 不一致"
}
"#;

/// 安装后从实际 exe 回读四段运行版本（`--version-info`，与 get_app_status.version 同源）。
/// 目标 1.4.0.6 与回读 1.4.0.7 同属三段 1.4.0，也必须拒绝。
const PS_RUNTIME_VERSION_CHECK: &str = r#"
$reportedParts = ConvertTo-VersionParts $reportedVersion
if ($null -eq $reportedParts) {
    throw "运行版本 $reportedVersion 不是有效的三段/四段数字版本"
}
for ($i = 0; $i -lt 4; $i++) {
    if ($reportedParts[$i] -ne $targetParts[$i]) {
        throw "运行版本 $reportedVersion 与目标 $targetVersion 不一致"
    }
}
"#;

/// 独占写入更新助手脚本。
///
/// `std::fs::write` 会跟随符号链接并截断已存在的文件：同用户攻击者只要预判 PID，
/// 先在 `update_<pid>.ps1` 放一个符号链接，就能让应用截断任意可写文件。
/// 这里用 create_new 独占创建；只有目标确实是普通文件（PID 复用留下的旧脚本）时才
/// 清掉重试，符号链接与目录一律拒绝。
fn write_helper_exclusive(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut retried = false;
    loop {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
        {
            Ok(mut file) => return file.write_all(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && !retried => {
                let meta = std::fs::symlink_metadata(path)?;
                if !meta.file_type().is_file() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::AlreadyExists,
                        "更新脚本路径已存在且不是普通文件",
                    ));
                }
                std::fs::remove_file(path)?;
                retried = true;
            }
            Err(e) => return Err(e),
        }
    }
}

fn helper_script(
    installer: &str,
    exe: &str,
    app_pid: u32,
    version: &str,
    sha256: &str,
    result: &str,
    log: &str,
) -> String {
    let template = r#"# 拾穗更新助手：等待主程序退出，校验安装包副本，静默安装，校验版本，然后重启。
$ErrorActionPreference = "Stop"
$installer = __INSTALLER__
$expectedSha = __SHA256__
$exe = __EXE__
$appPid = __APP_PID__
$targetVersion = __VERSION__
$resultPath = __RESULT__
$logPath = __LOG__

function Write-Result([string]$status, [string]$message) {
    $obj = [ordered]@{
        status = $status
        version = $targetVersion
        message = $message
    }
    $json = $obj | ConvertTo-Json -Compress
    [IO.File]::WriteAllText($resultPath, $json, (New-Object System.Text.UTF8Encoding($false)))
}

function Write-Log([string]$message) {
    try {
        Add-Content -LiteralPath $logPath -Value ("[{0}] {1}" -f (Get-Date -Format o), $message) -Encoding UTF8
    } catch {}
}

try {
    Write-Log "helper start appPid=$appPid target=$targetVersion"
    $deadline = (Get-Date).AddSeconds(30)
    while ($true) {
        $proc = Get-Process -Id $appPid -ErrorAction SilentlyContinue
        if (-not $proc) { break }
        if ($proc.ProcessName -ne "Shisui") { break }
        if ((Get-Date) -gt $deadline) {
            Write-Log "app still running; stopping only app pid"
            Stop-Process -Id $appPid -Force -ErrorAction SilentlyContinue
            Start-Sleep -Milliseconds 500
            break
        }
        Start-Sleep -Milliseconds 200
    }

    # ---- 受控暂存（C6）：主程序已对 $installer 做过 SHA-256 校验，但到执行之间
    # 存在可写窗口。这里把安装包复制成临时目录里的暂存副本，哈希直接从副本字节
    # 计算；不一致就拒绝执行（执行前文件被替换 → 拒绝替换物，而不是运行它）。
    # 局限（如实声明）：同一用户账户下的主动攻击者可以改写本脚本或终止本进程，
    # 该威胁模型不在本方案覆盖范围内；见 UPDATE_SIGNING.md。
    Write-Log "staging installer copy"
    $bytes = [IO.File]::ReadAllBytes($installer)
    $staging = Join-Path ([IO.Path]::GetTempPath()) ("Shisui-Setup-" + [guid]::NewGuid().ToString("N") + ".exe")
    $fs = [IO.File]::Open($staging, [IO.FileMode]::CreateNew, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
    try {
        $fs.Write($bytes, 0, $bytes.Length)
        $fs.Flush()
        $fs.Seek(0, [IO.SeekOrigin]::Begin) | Out-Null
        $hasher = [System.Security.Cryptography.SHA256]::Create()
        try {
            $hashBytes = $hasher.ComputeHash($fs)
        } finally {
            $hasher.Dispose()
        }
        $hashHex = ([BitConverter]::ToString($hashBytes)).Replace('-', '').ToLowerInvariant()
        if ($hashHex -ne $expectedSha) {
            throw "安装包校验失败（暂存副本 SHA-256 与更新清单不一致），已拒绝执行"
        }
    } finally {
        $fs.Dispose()
    }

    # 重新以只读共享方式打开暂存副本并保持到安装结束：禁止写入与删除/改名，
    # Windows 加载器仍可读取执行。
    $guard = [IO.File]::Open($staging, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
    try {
        # 1.3.9：/UPDATEVIEW = 可视安装——安装器跳过向导页直接显示进度条与
        # 文件展开日志（同 NSIS 安装窗），完成后自动退出；无需任何点击，
        # 中途取消按失败处理（恢复链路已有 pending 重试）。
        # 附带当前 exe 所在目录作为 NSIS /D=<dir> 兜底（末尾无引号、非盘符根去掉尾斜杠）。
        $installDir = Split-Path -Parent $exe
        $installArgs = @("/UPDATEVIEW")
        if ($installDir) {
            if ($installDir -match '^[A-Za-z]:\\+$') {
                $installDir = $installDir.Substring(0, 3)
            } else {
                $installDir = $installDir.TrimEnd('\')
            }
            if ($installDir) {
                $installArgs += "/D=$installDir"
            }
        }
        Write-Log "launching installer (staged, update view)"
        $p = Start-Process -FilePath $staging -ArgumentList $installArgs -Wait -PassThru
    } finally {
        $guard.Dispose()
    }
    Remove-Item -LiteralPath $staging -Force -ErrorAction SilentlyContinue
    Write-Log "installer exit=$($p.ExitCode)"
    if ($p.ExitCode -ne 0) {
        throw "安装程序退出码 $($p.ExitCode)"
    }

    $installed = (Get-Item -LiteralPath $exe -ErrorAction Stop).VersionInfo.FileVersion
    Write-Log "installed version=$installed"
__VERSION_CHECK__

    # S6-2：FileVersion 只有三段；再从实际 exe 回读四段运行版本（与 AppStatus 同源），
    # 防止 1.4.0.6 / 1.4.0.7 这类同三段不同修订被误判为已安装成功。
    $versionFile = Join-Path ([IO.Path]::GetTempPath()) ("Shisui-Version-" + [guid]::NewGuid().ToString("N") + ".txt")
    try {
        $vp = Start-Process -FilePath $exe -ArgumentList @("--version-info", "`"$versionFile`"") -Wait -PassThru -NoNewWindow
        if ($vp.ExitCode -ne 0) {
            throw "运行版本回读退出码 $($vp.ExitCode)"
        }
        $reportedVersion = (Get-Content -LiteralPath $versionFile -Raw -ErrorAction Stop).Trim()
    } finally {
        Remove-Item -LiteralPath $versionFile -Force -ErrorAction SilentlyContinue
    }
    Write-Log "runtime version=$reportedVersion"
__RUNTIME_VERSION_CHECK__

    Write-Result "success" "更新完成"
    Write-Log "restarting app"
    Start-Process -FilePath $exe
} catch {
    $message = $_.Exception.Message
    Write-Log "ERROR: $message"
    try { Write-Result "failed" $message } catch {}
    try {
        Start-Process -FilePath $exe
    } catch {
        Write-Log "restart failed: $($_.Exception.Message)"
    }
    exit 1
}
"#;

    template
        .replace("__INSTALLER__", &ps_quote(installer))
        .replace("__SHA256__", &ps_quote(sha256))
        .replace("__EXE__", &ps_quote(exe))
        .replace("__APP_PID__", &app_pid.to_string())
        .replace("__VERSION__", &ps_quote(version))
        .replace("__RESULT__", &ps_quote(result))
        .replace("__LOG__", &ps_quote(log))
        .replace("__VERSION_CHECK__", PS_VERSION_CHECK.trim())
        .replace("__RUNTIME_VERSION_CHECK__", PS_RUNTIME_VERSION_CHECK.trim())
}

/// 更新安装进行中标记：防止重复启动更新助手（成功后进程随即退出，无需复位）。
static UPDATE_IN_PROGRESS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 校验并启动独立更新助手。助手由 PowerShell 运行，不随主程序进程树被 taskkill /T 结束；
/// 主程序在命令返回后主动退出，助手等待退出、以可视安装模式（/UPDATEVIEW，显示
/// 进度与文件展开日志）安装、校验版本并重启。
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
        use std::os::windows::process::CommandExt;

        let helper = updates_dir().join(format!("update_{}.ps1", std::process::id()));
        let script = helper_script(
            &display_path(&plan.installer),
            &display_path(&exe),
            std::process::id(),
            &plan.version,
            &plan.sha256,
            &display_path(&result_path()),
            &display_path(&log_path()),
        );
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(script.as_bytes());
        if let Err(e) = write_helper_exclusive(&helper, &bytes) {
            let _ = write_result(&UpdateResult {
                status: "failed".into(),
                version: plan.version.clone(),
                message: format!("写入更新脚本失败：{e}"),
            });
            return Err(format!("写入更新脚本失败：{e}"));
        }

        let _ = write_result(&UpdateResult {
            status: "running".into(),
            version: plan.version.clone(),
            message: "正在启动更新助手".into(),
        });

        std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-File",
            ])
            .arg(&helper)
            .creation_flags(0x08000000)
            .spawn()
            .map_err(|e| {
                let _ = write_result(&UpdateResult {
                    status: "failed".into(),
                    version: plan.version.clone(),
                    message: format!("启动更新助手失败：{e}"),
                });
                format!("启动更新助手失败：{e}")
            })?;

        Ok("更新助手已启动，软件将自动关闭并重启".to_string())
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
    fn helper_write_is_exclusive_and_refuses_non_regular_targets() {
        let dir = test_dir("helper-exclusive");
        let path = dir.join("update_1234.ps1");

        write_helper_exclusive(&path, b"first").expect("首次创建应成功");
        assert_eq!(std::fs::read(&path).unwrap(), b"first");

        // PID 复用留下的旧脚本：只有确实是普通文件时才清掉重写。
        write_helper_exclusive(&path, b"second").expect("覆盖旧普通文件应成功");
        assert_eq!(std::fs::read(&path).unwrap(), b"second");

        // 目标不是普通文件（目录或符号链接）：必须拒绝，且不得删除它。
        let blocked = dir.join("update_5678.ps1");
        std::fs::create_dir_all(&blocked).unwrap();
        assert!(
            write_helper_exclusive(&blocked, b"x").is_err(),
            "非普通文件目标必须拒绝"
        );
        assert!(blocked.is_dir(), "被拒绝时不得删除目标");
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
        let script = helper_script(
            &display_path(&plan.installer),
            r"E:\Shisui\Shisui.exe",
            1,
            &plan.version,
            &plan.sha256,
            r"C:\updates\update_result.json",
            r"C:\updates\update.log",
        );
        assert!(script.contains("$targetVersion = '1.4.0.6'"), "{script}");
        assert!(script.contains(&format!("$expectedSha = '{sha}'")), "{script}");
        assert!(!script.contains("$targetVersion = '1.4.0.7'"), "不得使用切换后的清单版本");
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
    fn powershell_paths_are_single_quoted() {
        assert_eq!(ps_quote(r"C:\A B\Shisui.exe"), r"'C:\A B\Shisui.exe'");
        assert_eq!(ps_quote(r"C:\O'Brien\Shisui.exe"), r"'C:\O''Brien\Shisui.exe'");
    }

    #[test]
    fn helper_script_has_expected_install_and_version_check_commands() {
        let script = helper_script(
            r"C:\updates\Shisui-Setup-1.2.4.exe",
            r"E:\Shisui\Shisui.exe",
            4321,
            "1.2.4",
            "ab32hash",
            r"C:\updates\update_result.json",
            r"C:\updates\update.log",
        );
        assert!(script.contains(r"$installer = 'C:\updates\Shisui-Setup-1.2.4.exe'"));
        assert!(script.contains(r"$expectedSha = 'ab32hash'"));
        assert!(script.contains(r"$exe = 'E:\Shisui\Shisui.exe'"));
        assert!(script.contains("$appPid = 4321"));
        assert!(script.contains(r"$targetVersion = '1.2.4'"));
        // C6：暂存副本 + 副本哈希校验 + 独占读句柄。
        assert!(script.contains("Shisui-Setup-"));
        assert!(script.contains("[System.Security.Cryptography.SHA256]::Create()"));
        assert!(script.contains("暂存副本 SHA-256 与更新清单不一致"));
        assert!(script.contains("[IO.FileShare]::Read)"));
        assert!(!script.contains("[IO.FileShare]::Delete"));
        // 1.3.9：更新走可视安装模式（跳过向导页的进度/日志窗口），不再是 /S。
        assert!(script.contains(r#""/UPDATEVIEW""#));
        assert!(script.contains(r#""/D=$installDir""#));
        assert!(script.contains("Start-Process -FilePath $staging -ArgumentList $installArgs -Wait -PassThru"));
        assert!(!script.contains("ArgumentList \"/S\""));
        // C5：禁止字符串前缀比较。
        assert!(script.contains("function ConvertTo-VersionParts"));
        assert!(script.contains("安装后版本为 $installed，与目标 $targetVersion 不一致"));
        // S6-2：安装后必须从实际 exe 回读四段运行版本，不能只比三段 FileVersion。
        assert!(script.contains("--version-info"));
        assert!(script.contains("运行版本 $reportedVersion 与目标 $targetVersion 不一致"));
        let runtime_at = script
            .find("--version-info")
            .expect("缺少运行版本回读");
        assert!(!script.contains("-notlike"));
        assert!(!script.contains("\\\\?\\"));
        assert!(!script.contains("taskkill"));
        // H8：安装器非 0 / 版本不一致必须在写 success 前失败。
        let exit_check = script
            .find("if ($p.ExitCode -ne 0)")
            .expect("缺少安装器退出码检查");
        let version_fail = script
            .find("安装后版本为 $installed，与目标 $targetVersion 不一致")
            .expect("缺少版本一致校验");
        let success = script
            .find("Write-Result \"success\"")
            .expect("缺少 success 写入");
        assert!(exit_check < success, "安装器非 0 必须先于 success 判定");
        assert!(version_fail < success, "版本不一致必须先于 success 判定");
        assert!(exit_check < runtime_at, "运行版本回读必须在安装器成功后");
        assert!(runtime_at < success, "运行版本不一致必须先于 success 判定");
        assert!(script.contains("throw \"安装程序退出码"));
    }

    #[test]
    fn helper_script_uses_read_only_share_and_passes_install_dir() {
        let script = helper_script(
            r"C:\updates\Shisui-Setup-1.4.0.10.exe",
            r"E:\Program Files\Shisui\Shisui.exe",
            4321,
            "1.4.0.10",
            "ab32hash",
            r"C:\updates\update_result.json",
            r"C:\updates\update.log",
        );
        assert!(
            script.contains("[IO.FileShare]::Read)"),
            "锁定暂存副本应使用只读共享（不允许 Delete）"
        );
        assert!(
            !script.contains("[IO.FileShare]::Delete"),
            "锁定暂存副本不得允许 FileShare::Delete"
        );
        assert!(
            script.contains(r#""/UPDATEVIEW""#),
            "更新助手必须传入 /UPDATEVIEW"
        );
        assert!(
            script.contains(r#""/D=$installDir""#),
            "更新助手必须以无额外引号形式将 /D=$installDir 传给 NSIS"
        );
        let updateview_pos = script.find(r#""/UPDATEVIEW""#).unwrap();
        let dir_arg_pos = script.find(r#""/D=$installDir""#).unwrap();
        assert!(
            updateview_pos < dir_arg_pos,
            "/UPDATEVIEW 必须先于 /D=$installDir（NSIS 要求 /D= 为最后一个参数）"
        );
    }

    #[cfg(windows)]
    #[test]
    fn helper_script_parses_in_windows_powershell() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-tmp");
        std::fs::create_dir_all(&dir).expect("create test temp");
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = dir.join(format!("helper-{}-{nanos}.ps1", std::process::id()));
        let script = helper_script(
            r"C:\updates\Shisui-Setup-1.2.4.exe",
            r"E:\Shisui\Shisui.exe",
            4321,
            "1.2.4",
            "ab32hash",
            r"C:\updates\update_result.json",
            r"C:\updates\update.log",
        );
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(script.as_bytes());
        std::fs::write(&path, bytes).expect("write helper script");
        let ps = format!(
            "$null = [scriptblock]::Create((Get-Content -LiteralPath '{}' -Raw -Encoding UTF8))",
            path.to_string_lossy().replace('\'', "''")
        );
        let output = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
            .output()
            .expect("run powershell parser");
        let _ = std::fs::remove_file(&path);
        assert!(
            output.status.success(),
            "PowerShell 解析更新助手失败：{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    /// C3 版本反例矩阵：直接运行助手脚本里的比对片段（同一份 const）。
    /// 目标 1.2.16：1.2.16 / 1.2.16.0 通过；1.2.16-rc / 1.2.16.invalid /
    /// 1.2.16.0.1 / 1.2.16.1 / 1.2.160.0 拒绝（旧实现会误接受前三种）。
    #[cfg(windows)]
    #[test]
    fn installed_version_check_matches_normalized_semantics() {
        let cases: &[(&str, bool)] = &[
            ("1.2.16", true),
            ("1.2.16.0", true),
            (" 1.2.16.0 ", true),
            ("1.2.16-rc", false),
            ("1.2.16.invalid", false),
            ("1.2.16.0.1", false),
            ("1.2.16.1", false),
            ("1.2.160.0", false),
            ("1.2.16.00", false),
            ("1.2.16.0.0", false),
            ("v1.2.16", false),
            ("1.2.16 ", true),
            ("", false),
        ];
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-tmp");
        std::fs::create_dir_all(&dir).expect("create test temp");
        for (installed, should_pass) in cases {
            let script = format!(
                "$targetVersion = '1.2.16'\n$installed = '{}'\n{}\nexit 0\n",
                installed,
                PS_VERSION_CHECK.trim()
            );
            let path = dir.join(format!(
                "vercheck-{}-{}-{nanos}.ps1",
                installed.replace('.', "_"),
                std::process::id(),
                nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            ));
            let mut bytes = vec![0xEF, 0xBB, 0xBF];
            bytes.extend_from_slice(script.as_bytes());
            std::fs::write(&path, bytes).expect("write version check script");
            let output = std::process::Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-File",
                ])
                .arg(&path)
                .output()
                .expect("run powershell version check");
            let _ = std::fs::remove_file(&path);
            let passed = output.status.success();
            assert_eq!(
                passed, *should_pass,
                "installed={installed} 应{}：stderr={}",
                if *should_pass { "通过" } else { "拒绝" },
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn runtime_version_check_rejects_same_three_part_different_revision() {
        let cases: &[(&str, bool)] = &[
            ("1.4.0.6", true),
            ("1.4.0.6.0", false),
            ("1.4.0.7", false),
            ("1.4.0.0", false),
            ("1.4.0", false),
            ("1.4.0.60", false),
            ("1.4.0.invalid", false),
        ];
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-tmp");
        std::fs::create_dir_all(&dir).expect("create test temp");
        for (reported, should_pass) in cases {
            let script = format!(
                "$targetVersion = '1.4.0.6'\n$installed = '1.4.0.0'\n$reportedVersion = '{}'\n{}\n{}\nexit 0\n",
                reported,
                PS_VERSION_CHECK.trim(),
                PS_RUNTIME_VERSION_CHECK.trim()
            );
            let path = dir.join(format!(
                "runvercheck-{}-{}-{}.ps1",
                reported.replace('.', "_"),
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            ));
            let mut bytes = vec![0xEF, 0xBB, 0xBF];
            bytes.extend_from_slice(script.as_bytes());
            std::fs::write(&path, bytes).expect("write runtime version check script");
            let output = std::process::Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-File",
                ])
                .arg(&path)
                .output()
                .expect("run powershell runtime version check");
            let _ = std::fs::remove_file(&path);
            assert_eq!(
                output.status.success(),
                *should_pass,
                "reported={reported} 应{}：stderr={}",
                if *should_pass { "通过" } else { "拒绝" },
                String::from_utf8_lossy(&output.stderr)
            );
        }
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
    #[ignore]
    fn verifies_generated_manifest_from_env() {
        let path = std::env::var("SHISUI_TEST_MANIFEST")
            .expect("SHISUI_TEST_MANIFEST must point to latest.json");
        let text = std::fs::read_to_string(&path).expect("read generated manifest");
        let manifest: Manifest = serde_json::from_str(&text).expect("parse generated manifest");
        verify_manifest(&manifest).expect("generated manifest signature must verify");
    }
}
