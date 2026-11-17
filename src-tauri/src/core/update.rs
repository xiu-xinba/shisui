//! 本机一键更新：读取 `%APPDATA%\ashare-quant\updates\latest.json`，
//! 验签并校验安装包 SHA-256 后静默调用 NSIS 安装器并自动重启。
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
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
    let dir = updates_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建更新目录失败：{e}"))?;
    let data = serde_json::to_vec_pretty(result)
        .map_err(|e| format!("序列化更新状态失败：{e}"))?;
    let path = result_path();
    let tmp = dir.join("update_result.json.tmp");
    let written = (|| {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(&data)?;
        file.sync_all()
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("写入更新状态失败：{e}"));
    }
    if let Err(e) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("写入更新状态失败：{e}"));
    }
    Ok(())
}

fn base_info(current: &str, source: String) -> UpdateInfo {
    UpdateInfo {
        available: false,
        current: current.to_string(),
        latest: None,
        notes: None,
        file: None,
        source,
        error: None,
        last_result: read_result(),
    }
}

fn version_parts(v: &str) -> Vec<u64> {
    v.trim()
        .trim_start_matches('v')
        .split('.')
        .map(|p| {
            p.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse()
                .unwrap_or(0)
        })
        .collect()
}

fn version_gt(a: &str, b: &str) -> bool {
    let pa = version_parts(a);
    let pb = version_parts(b);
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

fn valid_version(v: &str) -> bool {
    !v.is_empty()
        && v.split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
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
    let current = env!("CARGO_PKG_VERSION").to_string();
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

fn helper_script(
    installer: &str,
    exe: &str,
    app_pid: u32,
    version: &str,
    result: &str,
    log: &str,
) -> String {
    let template = r#"# 拾穗更新助手：等待主程序退出，静默安装，校验版本，然后重启。
$ErrorActionPreference = "Stop"
$installer = __INSTALLER__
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

    Write-Log "launching installer"
    $p = Start-Process -FilePath $installer -ArgumentList "/S" -Wait -PassThru
    Write-Log "installer exit=$($p.ExitCode)"
    if ($p.ExitCode -ne 0) {
        throw "安装程序退出码 $($p.ExitCode)"
    }

    $installed = (Get-Item -LiteralPath $exe -ErrorAction Stop).VersionInfo.FileVersion
    Write-Log "installed version=$installed"
    if ($installed -notlike "$targetVersion*") {
        throw "安装后版本为 $installed，未达到 $targetVersion"
    }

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
        .replace("__EXE__", &ps_quote(exe))
        .replace("__APP_PID__", &app_pid.to_string())
        .replace("__VERSION__", &ps_quote(version))
        .replace("__RESULT__", &ps_quote(result))
        .replace("__LOG__", &ps_quote(log))
}

/// 校验并启动独立更新助手。助手由 PowerShell 运行，不随主程序进程树被 taskkill /T 结束；
/// 主程序在命令返回后主动退出，助手等待退出、静默安装、校验版本并重启。
pub fn install() -> Result<String, String> {
    let current = env!("CARGO_PKG_VERSION");
    let text = std::fs::read_to_string(manifest_path())
        .map_err(|_| "未发现更新清单，请先放置 latest.json".to_string())?;
    let m: Manifest =
        serde_json::from_str(&text).map_err(|e| format!("更新清单解析失败：{e}"))?;
    verify_manifest(&m)?;
    if !version_gt(&m.version, current) {
        return Err("当前已是最新版本".to_string());
    }
    if m.file.is_empty()
        || m.file.contains('/')
        || m.file.contains('\\')
        || m.file.contains("..")
    {
        return Err("更新文件名无效".to_string());
    }
    let dir = updates_dir();
    let path = dir.join(&m.file);
    let canonical = path
        .canonicalize()
        .map_err(|e| format!("更新包不存在：{e}"))?;
    let dir_canonical = dir
        .canonicalize()
        .map_err(|e| format!("更新目录不可用：{e}"))?;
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
    let exe = std::env::current_exe().map_err(|e| format!("获取当前程序路径失败：{e}"))?;

    #[cfg(not(windows))]
    {
        return Err("仅支持 Windows".to_string());
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        let helper = dir.join(format!("update_{}.ps1", std::process::id()));
        let script = helper_script(
            &display_path(&path),
            &display_path(&exe),
            std::process::id(),
            &m.version,
            &display_path(&result_path()),
            &display_path(&log_path()),
        );
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(script.as_bytes());
        if let Err(e) = std::fs::write(&helper, bytes) {
            let _ = write_result(&UpdateResult {
                status: "failed".into(),
                version: m.version.clone(),
                message: format!("写入更新脚本失败：{e}"),
            });
            return Err(format!("写入更新脚本失败：{e}"));
        }

        let _ = write_result(&UpdateResult {
            status: "running".into(),
            version: m.version.clone(),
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
                    version: m.version.clone(),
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
        assert!(valid_version("1"));
        assert!(!valid_version(""));
        assert!(!valid_version("1..2"));
        assert!(!valid_version("1.2.3-beta"));
        assert!(!valid_version(" 1.2.3"));
        assert!(!valid_version("1.2.3 "));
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
            r"C:\updates\update_result.json",
            r"C:\updates\update.log",
        );
        assert!(script.contains(r"$installer = 'C:\updates\Shisui-Setup-1.2.4.exe'"));
        assert!(script.contains(r"$exe = 'E:\Shisui\Shisui.exe'"));
        assert!(script.contains("$appPid = 4321"));
        assert!(script.contains(r"$targetVersion = '1.2.4'"));
        assert!(script.contains(r#"Start-Process -FilePath $installer -ArgumentList "/S" -Wait -PassThru"#));
        assert!(script.contains(r#"if ($installed -notlike "$targetVersion*")"#));
        assert!(!script.contains("\\\\?\\"));
        assert!(!script.contains("taskkill"));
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
