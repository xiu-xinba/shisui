//! Native update coordinator (`shisui-setup-helper.exe update-agent ...`).
//! It replaces the former hidden PowerShell update script with a GUI-subsystem native process:
//! wait for app exit -> stage + rehash installer -> launch /UPDATEVIEW installer -> verify
//! FileVersion and runtime --version-info -> write result JSON -> restart app -> append log.
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::winutil::{display_path, file_version, find_process_name, random_hex, terminate_pid, trim_dir, version_parts};
use crate::Opts;

const FILE_SHARE_READ: u32 = 0x0000_0001;

fn log_line(path: &Path, message: &str) {
    if let Some(parent) = path.parent() { let _ = fs::create_dir_all(parent); }
    let stamp = chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, false);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let line = format!("[{stamp}] {message}\n");
        let _ = f.write_all(line.as_bytes());
    }
}

fn write_result(path: &Path, status: &str, version: &str, message: &str) -> Result<(), String> {
    let body = serde_json::to_vec_pretty(&serde_json::json!({
        "status": status,
        "version": version,
        "message": message,
    })).map_err(|e| format!("序列化更新状态失败：{e}"))?;
    if let Some(parent) = path.parent() { fs::create_dir_all(parent).map_err(|e| format!("创建更新状态目录失败：{e}"))?; }
    fs::write(path, body).map_err(|e| format!("写入更新状态失败：{e}"))
}

fn wait_for_app_exit(pid: u32, log: &Path) {
    log_line(log, &format!("waiting for app pid={pid} to exit"));
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match find_process_name(pid) {
            Some(name) if name.eq_ignore_ascii_case("Shisui.exe") => {
                if Instant::now() >= deadline {
                    log_line(log, &format!("app pid={pid} still running after 30s; terminating"));
                    terminate_pid(pid);
                    std::thread::sleep(Duration::from_millis(500));
                    break;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            _ => break,
        }
    }
    log_line(log, "app process exited or is no longer Shisui.exe");
}

struct Staged {
    path: PathBuf,
    _guard: File,
}

fn stage_installer(source: &Path, expected_sha: &str, log: &Path, staging_dir: &Path) -> Result<Staged, String> {
    fs::create_dir_all(staging_dir).map_err(|e| format!("创建暂存目录失败：{e}"))?;
    let bytes = fs::read(source).map_err(|e| format!("读取已校验安装包失败：{e}"))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let hash: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    let mut last_err = String::new();
    let mut staged: Option<PathBuf> = None;
    for _ in 0..8 {
        let candidate = staging_dir.join(format!("Shisui-Setup-{}.exe", random_hex(16)));
        match OpenOptions::new().write(true).create_new(true).share_mode(0).open(&candidate) {
            Ok(mut file) => {
                if let Err(e) = file.write_all(&bytes).and_then(|_| file.flush()) {
                    last_err = format!("写入暂存副本失败：{e}");
                    drop(file);
                    let _ = fs::remove_file(&candidate);
                    break;
                }
                staged = Some(candidate);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => { last_err = format!("暂存副本路径已存在：{candidate:?}"); continue; }
            Err(e) => { last_err = format!("创建暂存副本失败：{e}"); break; }
        }
    }
    let path = staged.ok_or(last_err)?;
    let actual_hash = {
        let mut file = File::open(&path).map_err(|e| format!("重读暂存副本失败：{e}"))?;
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 65536];
        loop {
            let n = file.read(&mut buf).map_err(|e| format!("重哈希暂存副本失败：{e}"))?;
            if n == 0 { break; }
            hasher.update(&buf[..n]);
        }
        hasher.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>()
    };
    if actual_hash != hash || actual_hash != expected_sha.trim().to_ascii_lowercase() {
        let _ = fs::remove_file(&path);
        return Err("暂存副本 SHA-256 与更新清单不一致，已拒绝执行".to_string());
    }
    let guard = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&path)
        .map_err(|e| { let _ = fs::remove_file(&path); format!("以只读共享方式锁定暂存副本失败：{e}") })?;
    log_line(log, &format!("staged installer {} sha256={actual_hash}", path.display()));
    Ok(Staged { path, _guard: guard })
}

fn launch_installer(staged: &Path, exe: &Path, log: &Path) -> Result<(), String> {
    let exe_text = display_path(exe);
    let parent = Path::new(&exe_text).parent().map(display_path).unwrap_or_default();
    let install_dir = trim_dir(&parent);
    let mut args: Vec<String> = vec!["/UPDATEVIEW".to_string()];
    if !install_dir.is_empty() { args.push(format!("/D={install_dir}")); }
    log_line(log, &format!("starting installer {} {args:?}", staged.display()));
    let mut child = Command::new(staged).args(&args).spawn().map_err(|e| format!("启动安装器失败：{e}"))?;
    log_line(log, &format!("installer pid={}", child.id()));
    let status = child.wait().map_err(|e| format!("等待安装器结束失败：{e}"))?;
    log_line(log, &format!("installer exited code={:?}", status.code()));
    if status.code() != Some(0) {
        return Err(format!("安装器退出码非 0：{:?}", status.code()));
    }
    Ok(())
}

/// FileVersion is a VS_FIXEDFILEINFO four-part string (`x.y.z.0`); the target may have a fourth
/// revision segment. First three numeric segments must match and FileVersion fourth must be 0.
fn validate_installed_version(installed: &str, target: &str) -> Result<(), String> {
    let Some(installed_parts) = version_parts(installed) else {
        return Err(format!("安装后版本为 {installed}，不是有效的三段/四段数字版本"));
    };
    let Some(target_parts) = version_parts(target) else {
        return Err(format!("目标版本 {target} 不是有效的三段/四段数字版本"));
    };
    if installed_parts[..3] != target_parts[..3] || installed_parts[3] != 0 {
        return Err(format!("安装后版本为 {installed}，与目标 {target} 不一致"));
    }
    Ok(())
}

/// Runtime `--version-info` reports the actual four-part (or three-part) version; require exact
/// numeric equality (missing fourth segment = 0), preventing x.y.z.K revisions from being confused.
fn validate_runtime_version(reported: &str, target: &str) -> Result<(), String> {
    let Some(reported_parts) = version_parts(reported) else {
        return Err(format!("运行版本 {reported} 不是有效的三段/四段数字版本"));
    };
    let Some(target_parts) = version_parts(target) else {
        return Err(format!("目标版本 {target} 不是有效的三段/四段数字版本"));
    };
    if reported_parts != target_parts {
        return Err(format!("运行版本 {reported} 与目标 {target} 不一致"));
    }
    Ok(())
}

fn verify_installed(exe: &Path, target: &str, log: &Path, staging_dir: &Path) -> Result<(), String> {
    let installed = file_version(exe).map_err(|e| format!("读取安装后程序版本失败：{e}"))?;
    log_line(log, &format!("installed FileVersion={installed} target={target}"));
    validate_installed_version(&installed, target)?;
    let version_file = staging_dir.join(format!("shisui-version-{}.txt", random_hex(12)));
    let _ = fs::remove_file(&version_file);
    let status = Command::new(exe)
        .args(["--version-info", &version_file.to_string_lossy()])
        .status()
        .map_err(|e| format!("运行安装后程序 --version-info 失败：{e}"))?;
    if status.code() != Some(0) {
        let _ = fs::remove_file(&version_file);
        return Err(format!("运行版本回读退出码 {:?}", status.code()));
    }
    let reported = fs::read_to_string(&version_file).map_err(|e| format!("读取运行版本回读文件失败：{e}"))?.trim().to_string();
    let _ = fs::remove_file(&version_file);
    log_line(log, &format!("runtime reported version={reported} target={target}"));
    validate_runtime_version(&reported, target)?;
    Ok(())
}

fn restart_app(exe: &Path, log: &Path) -> Result<(), String> {
    log_line(log, "restarting app");
    Command::new(exe).spawn().map(|_| ()).map_err(|e| format!("重启应用失败：{e}"))
}

pub fn run(opts: &Opts) -> i32 {
    let Some(app_pid) = opts.value("apppid").and_then(|v| v.parse::<u32>().ok()) else { eprintln!("missing/invalid -AppPid"); return 2; };
    let Some(installer) = opts.value("installer").filter(|s| !s.is_empty()) else { eprintln!("missing -Installer"); return 2; };
    let exe_value = opts.value("exe").unwrap_or_default();
    let exe = PathBuf::from(&exe_value);
    let version = opts.value("version").unwrap_or_default();
    let expected_sha = opts.value("sha256").unwrap_or_default();
    let result = PathBuf::from(opts.value("result").unwrap_or_default());
    let log = PathBuf::from(opts.value("log").unwrap_or_default());
    let staging_dir = opts.value("stagingdir").filter(|s| !s.trim().is_empty()).map(PathBuf::from)
        .or_else(|| result.parent().filter(|p| !p.as_os_str().is_empty()).map(PathBuf::from))
        .unwrap_or_else(std::env::temp_dir);
    log_line(&log, &format!("update-agent started app_pid={app_pid} target={version} installer={installer}"));
    wait_for_app_exit(app_pid, &log);
    let outcome: Result<(), String> = (|| {
        let staged = stage_installer(Path::new(&installer), &expected_sha, &log, &staging_dir)?;
        let res = launch_installer(&staged.path, &exe, &log);
        drop(staged._guard);
        let _ = fs::remove_file(&staged.path);
        res?;
        verify_installed(&exe, &version, &log, &staging_dir)?;
        Ok(())
    })();
    match outcome {
        Ok(()) => {
            log_line(&log, "update verified; writing success result");
            if let Err(e) = write_result(&result, "success", &version, "更新完成，正在重启应用。") {
                log_line(&log, &format!("write success result failed: {e}"));
                let _ = write_result(&result, "failed", &version, &format!("写入更新成功状态失败：{e}"));
                let _ = restart_app(&exe, &log);
                return 1;
            }
            if let Err(e) = restart_app(&exe, &log) {
                log_line(&log, &format!("restart after success failed: {e}"));
                let _ = write_result(&result, "failed", &version, &format!("重启应用失败：{e}"));
                let _ = restart_app(&exe, &log);
                return 1;
            }
            0
        }
        Err(message) => {
            log_line(&log, &format!("update failed: {message}"));
            let _ = write_result(&result, "failed", &version, &message);
            let _ = restart_app(&exe, &log);
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_file_version_matches_same_three_segments_with_zero_fourth() {
        assert!(validate_installed_version("1.5.0.0", "1.5.0.2").is_ok());
        assert!(validate_installed_version("1.5.0.0", "1.5.0.3").is_ok());
        assert!(validate_installed_version("1.5.0.0", "1.5.0").is_ok());
        assert!(validate_installed_version("1.4.0.0", "1.4.0.1").is_ok());
    }

    #[test]
    fn installed_file_version_rejects_different_patch_or_nonzero_fourth() {
        assert!(validate_installed_version("1.4.0.0", "1.5.0.1").is_err());
        assert!(validate_installed_version("1.5.0.1", "1.5.0.2").is_err());
        assert!(validate_installed_version("1.5.0.2", "1.5.0.2").is_err(), "FileVersion fourth must stay 0");
        assert!(validate_installed_version("1.5", "1.5.0.2").is_err());
        assert!(validate_installed_version("1.5.0.0", "bad").is_err());
        assert!(validate_installed_version("bad", "1.5.0.2").is_err());
    }

    #[test]
    fn runtime_version_rejects_same_three_segment_different_revision() {
        assert!(validate_runtime_version("1.4.0.7", "1.4.0.7").is_ok());
        assert!(validate_runtime_version("1.4.0", "1.4.0.0").is_ok());
        assert!(validate_runtime_version("1.4.0.6", "1.4.0.7").is_err());
        assert!(validate_runtime_version("1.4.0.8", "1.4.0.7").is_err());
        assert!(validate_runtime_version("1.4.0", "1.4.0.1").is_err());
        assert!(validate_runtime_version("1.4.0.7", "1.4.1").is_err());
        assert!(validate_runtime_version("1.4.0.07", "1.4.0.7").is_err());
        assert!(validate_runtime_version("not-a-version", "1.4.0.7").is_err());
        assert!(validate_runtime_version("1.4.0.7", "bad").is_err());
    }

    fn agent_test_dir(tag: &str) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("test-tmp").join(format!("update-agent-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create test dir");
        dir
    }

    #[test]
    fn stage_installer_rejects_hash_mismatch_without_leaving_staged_copy() {
        let dir = agent_test_dir("stage-bad");
        let source = dir.join("installer.bin");
        fs::write(&source, b"installer-bytes").unwrap();
        let log = dir.join("update.log");
        let err = match stage_installer(&source, &"0".repeat(64), &log, &dir) { Ok(_) => panic!("hash mismatch must fail"), Err(e) => e };
        assert!(err.contains("SHA-256"), "unexpected error: {err}");
        assert!(!fs::read_dir(&dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with("Shisui-Setup-")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn stage_installer_rehashes_copy_and_keeps_read_only_lock_until_drop() {
        let dir = agent_test_dir("stage-ok");
        let source = dir.join("installer.bin");
        fs::write(&source, b"installer-bytes").unwrap();
        let log = dir.join("update.log");
        let sha = format!("{:x}", Sha256::digest(b"installer-bytes"));
        let staged = stage_installer(&source, &sha, &log, &dir).expect("valid hash should stage");
        assert!(staged.path.starts_with(&dir));
        assert_eq!(fs::read(&staged.path).unwrap(), b"installer-bytes");
        let Staged { path, _guard: guard } = staged;
        assert!(fs::remove_file(&path).is_err(), "read-only share guard must block deletion while held");
        drop(guard);
        fs::remove_file(&path).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_result_contains_status_version_and_message() {
        let dir = agent_test_dir("result");
        let path = dir.join("update_result.json");
        write_result(&path, "failed", "1.5.0.3", "失败原因").unwrap();
        let value: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(value["status"], "failed");
        assert_eq!(value["version"], "1.5.0.3");
        assert_eq!(value["message"], "失败原因");
        let _ = fs::remove_dir_all(&dir);
    }
}
