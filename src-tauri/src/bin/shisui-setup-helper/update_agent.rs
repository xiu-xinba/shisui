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

use crate::winutil::{
    display_path, file_version, open_process_for_wait, process_image_path, random_hex,
    terminate_handle, trim_dir, version_parts, wait_process_exit,
};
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
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|e| format!("创建更新状态目录失败：{e}"))?;
    let tmp = parent.join(format!(".update_result.tmp.{}", random_hex(12)));
    {
        let mut f = OpenOptions::new().write(true).create_new(true).open(&tmp)
            .map_err(|e| format!("创建临时更新状态失败：{e}"))?;
        let res = f.write_all(&body).and_then(|_| f.sync_all());
        drop(f);
        if let Err(e) = res {
            let _ = fs::remove_file(&tmp);
            return Err(format!("写入临时更新状态失败：{e}"));
        }
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("替换更新状态失败：{e}"));
    }
    Ok(())
}

fn process_path_matches_target(actual: &str, expected: &Path) -> bool {
    let actual_norm = display_path(Path::new(actual)).replace('/', "\\").to_ascii_lowercase();
    let expected_norm = display_path(expected).replace('/', "\\").to_ascii_lowercase();
    if expected_norm.trim().is_empty() {
        return Path::new(&actual_norm)
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("Shisui.exe"));
    }
    actual_norm == expected_norm
}

fn wait_for_app_exit(pid: u32, exe: &Path, log: &Path) {
    log_line(log, &format!("waiting for app pid={pid} to exit"));
    let Some(handle) = open_process_for_wait(pid) else {
        log_line(log, "app process handle unavailable (already exited)");
        return;
    };
    let actual = process_image_path(&handle).unwrap_or_default();
    if !process_path_matches_target(&actual, exe) {
        log_line(
            log,
            &format!("app pid={pid} image mismatch (actual={actual}), skipping wait/terminate"),
        );
        return;
    }
    if !wait_process_exit(&handle, 30_000) {
        log_line(log, &format!("app pid={pid} still running after 30s; terminating handle"));
        terminate_handle(&handle);
        let _ = wait_process_exit(&handle, 5_000);
    }
    log_line(log, "app process exited");
}

struct Staged {
    path: PathBuf,
    _guard: File,
}

const MAX_INSTALLER_BYTES: u64 = 512 * 1024 * 1024;

fn stage_installer(source: &Path, expected_sha: &str, log: &Path, staging_dir: &Path) -> Result<Staged, String> {
    use std::io::{Seek, SeekFrom};
    fs::create_dir_all(staging_dir).map_err(|e| format!("创建暂存目录失败：{e}"))?;
    let staging_meta = fs::symlink_metadata(staging_dir).map_err(|e| format!("读取暂存目录元信息失败：{e}"))?;
    if crate::winutil::is_reparse(&staging_meta) || !staging_meta.is_dir() {
        return Err("暂存目录为重解析点或不是目录，已拒绝执行".to_string());
    }
    let src_meta = fs::symlink_metadata(source).map_err(|e| format!("读取安装包元信息失败：{e}"))?;
    if crate::winutil::is_reparse(&src_meta) || !src_meta.is_file() {
        return Err("安装包源路径为重解析点或不是普通文件，已拒绝执行".to_string());
    }
    if src_meta.len() > MAX_INSTALLER_BYTES {
        return Err(format!("安装包超过 {} 字节上限，已拒绝执行", MAX_INSTALLER_BYTES));
    }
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
    // 先以 FILE_SHARE_READ 独占锁住目标文件，再从同一句柄重算 SHA-256（消除重哈希与加锁间的 TOCTOU）。
    let mut guard = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&path)
        .map_err(|e| { let _ = fs::remove_file(&path); format!("以只读共享方式锁定暂存副本失败：{e}") })?;
    let actual_hash = {
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 65536];
        loop {
            let n = match guard.read(&mut buf) {
                Ok(n) => n,
                Err(e) => {
                    drop(guard);
                    let _ = fs::remove_file(&path);
                    return Err(format!("重哈希暂存副本失败：{e}"));
                }
            };
            if n == 0 { break; }
            hasher.update(&buf[..n]);
        }
        let _ = guard.seek(SeekFrom::Start(0));
        hasher.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>()
    };
    if actual_hash != hash || actual_hash != expected_sha.trim().to_ascii_lowercase() {
        drop(guard);
        let _ = fs::remove_file(&path);
        return Err("暂存副本 SHA-256 与更新清单不一致，已拒绝执行".to_string());
    }
    log_line(log, &format!("staged installer {} sha256={actual_hash}", path.display()));
    Ok(Staged { path, _guard: guard })
}

fn installer_d_raw_arg(install_dir: &str) -> Option<String> {
    let trimmed = install_dir.trim();
    (!trimmed.is_empty()).then(|| format!("/D={trimmed}"))
}

fn launch_installer(staged: &Path, exe: &Path, log: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let exe_text = display_path(exe);
    let parent = Path::new(&exe_text).parent().map(display_path).unwrap_or_default();
    let install_dir = trim_dir(&parent);
    let mut cmd = Command::new(staged);
    cmd.arg("/UPDATEVIEW");
    let d_arg = installer_d_raw_arg(&install_dir);
    if let Some(ref raw) = d_arg {
        // NSIS 规范要求 /D= 作为最后一个参数且绝不加引号（即使路径含空格）。
        cmd.raw_arg(raw);
    }
    log_line(log, &format!("starting installer {} /UPDATEVIEW {:?}", staged.display(), d_arg));
    let mut child = cmd.spawn().map_err(|e| format!("启动安装器失败：{e}"))?;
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

fn wait_child_with_timeout(
    child: &mut std::process::Child,
    timeout: Duration,
) -> Result<std::process::ExitStatus, String> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("子进程超过 {} 秒未退出，已终止", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("等待子进程失败：{e}"));
            }
        }
    }
}

fn verify_installed(exe: &Path, target: &str, log: &Path, staging_dir: &Path) -> Result<(), String> {
    let installed = file_version(exe).map_err(|e| format!("读取安装后程序版本失败：{e}"))?;
    log_line(log, &format!("installed FileVersion={installed} target={target}"));
    validate_installed_version(&installed, target)?;
    let version_file = staging_dir.join(format!("shisui-version-{}.txt", random_hex(12)));
    let _ = fs::remove_file(&version_file);
    let mut child = Command::new(exe)
        .args(["--version-info", &version_file.to_string_lossy()])
        .spawn()
        .map_err(|e| format!("运行安装后程序 --version-info 失败：{e}"))?;
    let status = match wait_child_with_timeout(&mut child, Duration::from_secs(15)) {
        Ok(s) => s,
        Err(e) => {
            let _ = fs::remove_file(&version_file);
            return Err(format!("运行版本回读超时或失败：{e}"));
        }
    };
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
    wait_for_app_exit(app_pid, &exe, &log);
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

    #[test]
    fn nsis_d_arg_stays_unquoted_for_paths_with_spaces() {
        assert_eq!(
            installer_d_raw_arg(r"C:\Program Files\Shisui").as_deref(),
            Some(r"/D=C:\Program Files\Shisui")
        );
        assert_eq!(installer_d_raw_arg("  "), None);
    }

    #[test]
    fn process_path_matching_guards_against_pid_reuse() {
        assert!(process_path_matches_target(
            r"\\?\E:\Shisui\Shisui.exe",
            Path::new(r"e:\shisui\shisui.exe")
        ));
        assert!(!process_path_matches_target(
            r"C:\Windows\System32\notepad.exe",
            Path::new(r"E:\Shisui\Shisui.exe")
        ));
        assert!(process_path_matches_target(
            r"E:\Any\Shisui.exe",
            Path::new("")
        ));
        assert!(!process_path_matches_target(
            r"E:\Any\Other.exe",
            Path::new("")
        ));
    }

    #[test]
    fn wait_child_with_timeout_kills_hung_process() {
        let mut child = Command::new("ping")
            .args(["-n", "10", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("spawn ping");
        let err = wait_child_with_timeout(&mut child, Duration::from_millis(120))
            .expect_err("hung child must time out and be killed");
        assert!(err.contains("超过"), "{err}");
    }
}
