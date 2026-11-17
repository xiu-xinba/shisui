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
    pub source: String,
    pub error: Option<String>,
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

fn base_info(current: &str, source: String) -> UpdateInfo {
    UpdateInfo {
        available: false,
        current: current.to_string(),
        latest: None,
        notes: None,
        file: None,
        source,
        error: None,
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

/// 校验并启动静默安装；先起一个等待脚本，安装完成后自动重新打开软件。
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

    let helper = std::env::temp_dir().join(format!("shisui_update_{}.cmd", std::process::id()));
    let script = format!(
        "@echo off\r\ntimeout /t 1 /nobreak >nul\r\nstart \"\" /wait \"{}\" /S\r\nstart \"\" \"{}\"\r\n",
        canonical.display(),
        exe.display()
    );
    std::fs::write(&helper, script).map_err(|e| format!("写入更新脚本失败：{e}"))?;

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("cmd")
            .arg("/C")
            .arg(&helper)
            .creation_flags(0x08000000)
            .spawn()
            .map_err(|e| format!("启动更新程序失败：{e}"))?;
        Ok("更新程序已启动，软件将自动重启".to_string())
    }
    #[cfg(not(windows))]
    {
        Err("仅支持 Windows".to_string())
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
