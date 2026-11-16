//! 本机一键更新：读取 `%APPDATA%\ashare-quant\updates\latest.json`，
//! 校验安装包 SHA-256 后静默调用 NSIS 安装器并自动重启。
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::core::store;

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
    let file_path = updates_dir().join(&m.file);
    let newer = version_gt(&m.version, &current);
    let exists = file_path.is_file();
    let mut info = UpdateInfo {
        available: newer && exists,
        current: current.clone(),
        latest: Some(m.version.clone()),
        notes: if m.notes.is_empty() { None } else { Some(m.notes.clone()) },
        file: Some(m.file.clone()),
        source,
        error: None,
    };
    if newer && !exists {
        info.error = Some("更新清单指向的安装包不存在".into());
    } else if !newer {
        info.notes = Some(format!("已是最新版本 v{current}"));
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
