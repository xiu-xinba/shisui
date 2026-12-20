//! Native equivalents of the former installer helper scripts.
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::winutil::{
    file_version, full_path, is_reparse, random_hex, rename_no_replace, set_hidden,
};
use crate::Opts;

pub fn is_file(path: &Path) -> bool {
    fs::metadata(path).map(|m| m.is_file()).unwrap_or(false)
}

pub fn is_dir(path: &Path) -> bool {
    fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false)
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| format!("打开文件失败 {}：{e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        use std::io::Read;
        let n = file.read(&mut buf).map_err(|e| format!("读取文件失败 {}：{e}", path.display()))?;
        if n == 0 { break; }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn opt_required(opts: &Opts, name: &str) -> Result<String, String> {
    opts.value(name).filter(|v| !v.is_empty()).ok_or_else(|| format!("缺少参数 -{}", capitalize(name)))
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn parse_kv(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in text.lines() {
        if let Some(i) = line.find('=') {
            if i > 0 {
                map.insert(line[..i].to_string(), line[i + 1..].to_string());
            }
        }
    }
    map
}

pub(crate) fn read_utf8(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("读取失败 {}：{e}", path.display()))?;
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    String::from_utf8(bytes.to_vec()).map_err(|e| format!("UTF-8 解码失败 {}：{e}", path.display()))
}

// ---------------------------------------------------------------- write-pending

pub fn write_pending(opts: &Opts) -> i32 {
    match write_pending_inner(opts) {
        Ok(stage) => {
            println!("PENDING_OK stage={stage}");
            0
        }
        Err(e) => {
            println!("PENDING_FAILED: {e}");
            1
        }
    }
}

fn write_pending_inner(opts: &Opts) -> Result<String, String> {
    let root = full_path(&opt_required(opts, "root")?)?;
    let version = opt_required(opts, "version")?;
    let stage = opts.value("stage").filter(|s| !s.is_empty()).unwrap_or_else(|| "pre_payload".to_string());
    let mut target = root.clone();
    let mut prev = match opts.value("previousdir") {
        Some(v) if !v.trim().is_empty() => full_path(&v)?,
        _ => target.clone(),
    };
    let pending = Path::new(&target).join(".shisui-pending");
    let mut prev_hash = String::new();
    let mut prev_ver = String::new();
    if is_file(&pending) {
        let old = parse_kv(&read_utf8(&pending)?);
        if let Some(t) = old.get("target") {
            if t != &target {
                return Err(format!("pending 目标目录不匹配：{t} != {target}"));
            }
        }
        prev_hash = old.get("previous_exe_sha256").cloned().unwrap_or_default();
        prev_ver = old.get("previous_version").cloned().unwrap_or_default();
        if let Some(d) = old.get("previous_dir") {
            if !d.is_empty() { prev = full_path(d)?; }
        }
    }
    let mut exe = Path::new(&prev).join("Shisui.exe");
    if !is_file(&exe) { exe = Path::new(&target).join("Shisui.exe"); }
    if stage == "pre_payload" && prev_hash.is_empty() && is_file(&exe) {
        prev_hash = sha256_file(&exe)?;
        prev_ver = file_version(&exe).unwrap_or_default();
    }
    let lines = [
        format!("version={version}"),
        format!("target={target}"),
        format!("previous_dir={prev}"),
        format!("previous_exe_sha256={prev_hash}"),
        format!("previous_version={prev_ver}"),
        format!("stage={stage}"),
    ];
    let temp = Path::new(&target).join(format!(".shisui-pending.{}", random_hex(12)));
    {
        let mut f = OpenOptions::new().write(true).create_new(true).open(&temp)
            .map_err(|e| format!("创建临时 pending 失败：{e}"))?;
        f.write_all(lines.join("\r\n").as_bytes()).map_err(|e| format!("写入临时 pending 失败：{e}"))?;
        f.flush().ok();
    }
    if let Err(e) = fs::rename(&temp, &pending) {
        let _ = fs::remove_file(&temp);
        return Err(format!("替换 pending 失败：{e}"));
    }
    if !set_hidden(&pending) {
        return Err(format!("设置 pending 隐藏属性失败：{}", pending.display()));
    }
    target.clear();
    Ok(stage)
}

// ---------------------------------------------------------------- retire-old-uninstaller

pub fn retire_old_uninstaller(opts: &Opts) -> i32 {
    let version = opts.value("version").unwrap_or_default();
    if version.trim().is_empty()
        || version.contains(['\\', '/', ':', '*'])
        || version.contains("..")
    {
        println!("RETIRE_FAIL=NO_VERSION");
        return 12;
    }
    let new_dir = match opts.value("newdir") {
        Some(v) if !v.trim().is_empty() => full_path(&v).unwrap_or_default(),
        _ => String::new(),
    };
    let mut prev = match opts.value("previousdir") {
        Some(v) if !v.trim().is_empty() => full_path(&v).unwrap_or_default(),
        _ => String::new(),
    };
    if opts.flag("undo") {
        if prev.is_empty() { println!("RETIRE_UNDO_SKIP=NO_PREVIOUS"); return 10; }
        let retired = Path::new(&prev).join(format!("Uninstall.exe.retired-{version}"));
        let original = Path::new(&prev).join("Uninstall.exe");
        if !is_file(&retired) { println!("RETIRE_UNDO_SKIP=NO_RETIRED"); return 13; }
        if original.exists() { println!("RETIRE_UNDO_SKIP=ORIGINAL_EXISTS"); return 14; }
        return match rename_no_replace(&retired, &original) {
            Ok(_) => { println!("RETIRE_UNDO_OK={}", original.display()); 0 }
            Err(e) => { println!("RETIRE_UNDO_FAIL={e}"); 2 }
        };
    }
    if prev.is_empty() {
        if let Some(reg) = opts.value("registryinstalldir").filter(|s| !s.trim().is_empty()) {
            if let Ok(candidate) = full_path(&reg) {
                if is_file(&Path::new(&candidate).join("Shisui.exe")) { prev = candidate; }
            }
        }
    }
    if prev.is_empty() { println!("RETIRE_SKIP=NO_PREVIOUS"); return 10; }
    if new_dir.is_empty() { println!("RETIRE_FAIL=NO_NEW_DIR"); return 12; }
    if prev.eq_ignore_ascii_case(&new_dir) { println!("RETIRE_SKIP=SAME_DIR"); return 11; }
    if !is_file(&Path::new(&new_dir).join("Shisui.exe")) { println!("RETIRE_FAIL=NEW_EXE_MISSING"); return 12; }
    let old_uninstall = Path::new(&prev).join("Uninstall.exe");
    if !is_file(&old_uninstall) { println!("RETIRE_SKIP=NO_OLD_UNINSTALLER"); return 13; }
    let retired = Path::new(&prev).join(format!("Uninstall.exe.retired-{version}"));
    if !opts.flag("apply") {
        println!("RETIRE_WOULD_RENAME={}", old_uninstall.display());
        return 0;
    }
    match rename_no_replace(&old_uninstall, &retired) {
        Ok(_) => { println!("RETIRE_OK={}", retired.display()); 0 }
        Err(e) => { println!("RETIRE_FAIL={e}"); 2 }
    }
}

// ---------------------------------------------------------------- uninstall-manifest

fn has_reparse_component(root: &str, full: &str) -> Result<bool, String> {
    let root_meta = fs::symlink_metadata(root).map_err(|e| format!("读取安装根失败：{e}"))?;
    if is_reparse(&root_meta) { return Ok(true); }
    let rel = if full.len() >= root.len() && full[..root.len()].eq_ignore_ascii_case(root) {
        full[root.len()..].trim_start_matches(['\\', '/'])
    } else {
        ""
    };
    let mut cur = PathBuf::from(root);
    for part in rel.split(['\\', '/']) {
        if part.is_empty() { continue; }
        cur.push(part);
        if let Ok(m) = fs::symlink_metadata(&cur) {
            if is_reparse(&m) { return Ok(true); }
        } else { break; }
    }
    Ok(false)
}

fn manifest_lines(text: &str) -> Vec<String> {
    text.split(['\r', '\n']).filter(|s| !s.is_empty()).map(|s| s.to_string()).collect()
}

pub fn uninstall_manifest(opts: &Opts) -> i32 {
    match uninstall_manifest_inner(opts) {
        Ok(code) => code,
        Err(e) => { println!("UNINSTALL_MANIFEST_ERROR={e}"); 1 }
    }
}

fn uninstall_manifest_inner(opts: &Opts) -> Result<i32, String> {
    let root = full_path(&opt_required(opts, "root")?)?;
    let files_manifest = opt_required(opts, "filesmanifest")?;
    let dirs_manifest = opt_required(opts, "dirsmanifest")?;
    if !is_dir(Path::new(&root)) { return Err(format!("安装根不存在：{root}")); }
    if !is_file(Path::new(&dirs_manifest)) { return Err(format!("目录清单缺失或不是普通文件，拒绝删除：{dirs_manifest}")); }
    let files_text = read_utf8(Path::new(&files_manifest))?;
    let dirs_text = read_utf8(Path::new(&dirs_manifest))?;
    let mut seen: HashSet<String> = HashSet::new();
    let mut file_targets: Vec<(String, String)> = Vec::new();
    let mut dir_targets: Vec<(String, String)> = Vec::new();
    let resolve = |rel: &str| -> Result<String, String> {
        if rel.trim().is_empty() { return Err("清单包含空路径".to_string()); }
        if rel.contains('*') || rel.contains('?') { return Err(format!("清单路径含通配符，拒绝：{rel}")); }
        if rel.contains(':') { return Err(format!("清单路径含冒号/绝对盘符，拒绝：{rel}")); }
        if rel.starts_with('\\') || rel.starts_with('/') { return Err(format!("清单路径是绝对路径，拒绝：{rel}")); }
        for part in rel.split(['\\', '/']) {
            if part.is_empty() || part == "." || part == ".." { return Err(format!("清单路径含空/./.. 组件，拒绝：{rel}")); }
        }
        let candidate = format!("{root}\\{rel}");
        let full = full_path(&candidate)?;
        let prefix = format!("{root}\\");
        if !full.to_lowercase().starts_with(&prefix.to_lowercase()) { return Err(format!("清单路径越界，拒绝：{rel}")); }
        if has_reparse_component(&root, &full).map_err(|e| format!("检查重解析点失败：{e}"))? {
            return Err(format!("清单路径包含重解析点，拒绝：{full}"));
        }
        Ok(full)
    };
    for rel in manifest_lines(&files_text) {
        let full = resolve(&rel)?;
        let key = full.to_lowercase();
        if !seen.insert(key) { return Err(format!("清单重复路径，拒绝：{rel}")); }
        if is_dir(Path::new(&full)) { return Err(format!("文件清单项实际是目录，拒绝且不删除任何内容：{rel}")); }
        file_targets.push((rel, full));
    }
    for rel in manifest_lines(&dirs_text) {
        let full = resolve(&rel)?;
        let key = full.to_lowercase();
        if !seen.insert(key) { return Err(format!("清单重复路径，拒绝：{rel}")); }
        if is_file(Path::new(&full)) { return Err(format!("目录清单项实际是文件，拒绝且不删除任何内容：{rel}")); }
        dir_targets.push((rel, full));
    }
    if !opts.flag("apply") {
        println!("UNINSTALL_MANIFEST_OK files={} dirs={} apply=False", file_targets.len(), dir_targets.len());
        return Ok(0);
    }
    let mut file_count = 0usize;
    let mut dir_count = 0usize;
    let mut errors: Vec<String> = Vec::new();
    for (_, full) in &file_targets {
        if is_file(Path::new(full)) {
            match fs::remove_file(full) {
                Ok(_) => file_count += 1,
                Err(e) => errors.push(format!("文件删除失败 {full}：{e}")),
            }
        }
    }
    dir_targets.sort_by_key(|(_, full)| std::cmp::Reverse(full.len()));
    for (_, full) in &dir_targets {
        if is_dir(Path::new(full)) {
            match fs::remove_dir(full) {
                Ok(_) => dir_count += 1,
                Err(e) => {
                    let code = e.raw_os_error().unwrap_or(0);
                    if code != 145 && code != 3 && code != 2 { errors.push(format!("目录清理失败 {full}：{e}")); }
                }
            }
        }
    }
    if !errors.is_empty() {
        for e in &errors { println!("UNINSTALL_MANIFEST_ERROR={e}"); }
        println!("UNINSTALL_MANIFEST_PARTIAL files={file_count} dirs={dir_count} errors={}", errors.len());
        return Ok(2);
    }
    println!("UNINSTALL_MANIFEST_OK files={file_count} dirs={dir_count} apply=True");
    Ok(0)
}

// ---------------------------------------------------------------- prune-obsolete

fn resolve_manifest_rel(root: &str, rel: &str) -> Result<String, String> {
    if rel.trim().is_empty() { return Err("清单包含空路径".to_string()); }
    if rel.contains('*') || rel.contains('?') { return Err(format!("清单路径含通配符，拒绝：{rel}")); }
    if rel.contains(':') { return Err(format!("清单路径含冒号/绝对盘符，拒绝：{rel}")); }
    if rel.starts_with('\\') || rel.starts_with('/') { return Err(format!("清单路径是绝对路径，拒绝：{rel}")); }
    for part in rel.split(['\\', '/']) {
        if part.is_empty() || part == "." || part == ".." { return Err(format!("清单路径含空/./.. 组件，拒绝：{rel}")); }
    }
    let candidate = format!("{root}\\{rel}");
    let full = full_path(&candidate)?;
    let prefix = format!("{root}\\");
    if !full.to_lowercase().starts_with(&prefix.to_lowercase()) { return Err(format!("清单路径越界，拒绝：{rel}")); }
    if has_reparse_component(root, &full).map_err(|e| format!("检查重解析点失败：{e}"))? {
        return Err(format!("清单路径包含重解析点，拒绝：{full}"));
    }
    Ok(full)
}

pub fn prune_obsolete(opts: &Opts) -> i32 {
    match prune_obsolete_inner(opts) {
        Ok(code) => code,
        Err(e) => { println!("PRUNE_OBSOLETE_ERROR={e}"); 1 }
    }
}

fn prune_obsolete_inner(opts: &Opts) -> Result<i32, String> {
    let root = full_path(&opt_required(opts, "root")?)?;
    let old_files_path = opt_required(opts, "oldfiles")?;
    let new_files_path = opt_required(opts, "newfiles")?;
    let old_dirs_path = opts.value("olddirs").unwrap_or_default();
    let new_dirs_path = opts.value("newdirs").unwrap_or_default();
    if !is_dir(Path::new(&root)) { return Err(format!("安装根不存在：{root}")); }
    let root_meta = fs::symlink_metadata(&root).map_err(|e| format!("读取安装根失败：{e}"))?;
    if is_reparse(&root_meta) { return Err("安装根是重解析点，拒绝清理".to_string()); }

    let old_files = manifest_lines(&read_utf8(Path::new(&old_files_path))?);
    let new_files = manifest_lines(&read_utf8(Path::new(&new_files_path))?);
    let new_file_keys: HashSet<String> = new_files
        .iter()
        .map(|rel| resolve_manifest_rel(&root, rel).map(|f| f.to_lowercase()))
        .collect::<Result<_, _>>()?;
    let mut obsolete_files: Vec<String> = Vec::new();
    let mut seen_files: HashSet<String> = HashSet::new();
    for rel in old_files {
        let full = resolve_manifest_rel(&root, &rel)?;
        let key = full.to_lowercase();
        if new_file_keys.contains(&key) || !seen_files.insert(key) { continue; }
        if is_dir(Path::new(&full)) { return Err(format!("旧文件清单项实际是目录，拒绝清理：{rel}")); }
        obsolete_files.push(full);
    }

    let mut obsolete_dirs: Vec<String> = Vec::new();
    if !old_dirs_path.trim().is_empty() && is_file(Path::new(&old_dirs_path)) {
        let old_dirs = manifest_lines(&read_utf8(Path::new(&old_dirs_path))?);
        let new_dir_keys: HashSet<String> = if !new_dirs_path.trim().is_empty() && is_file(Path::new(&new_dirs_path)) {
            manifest_lines(&read_utf8(Path::new(&new_dirs_path))?)
                .iter()
                .map(|rel| resolve_manifest_rel(&root, rel).map(|f| f.to_lowercase()))
                .collect::<Result<_, _>>()?
        } else {
            HashSet::new()
        };
        let mut seen_dirs: HashSet<String> = HashSet::new();
        for rel in old_dirs {
            let full = resolve_manifest_rel(&root, &rel)?;
            let key = full.to_lowercase();
            if new_dir_keys.contains(&key) || !seen_dirs.insert(key) { continue; }
            if is_file(Path::new(&full)) { return Err(format!("旧目录清单项实际是文件，拒绝清理：{rel}")); }
            obsolete_dirs.push(full);
        }
    }

    let mut removed_files = 0usize;
    let mut removed_dirs = 0usize;
    let mut errors: Vec<String> = Vec::new();
    for full in &obsolete_files {
        if is_file(Path::new(full)) {
            match fs::remove_file(full) {
                Ok(_) => removed_files += 1,
                Err(e) => errors.push(format!("删除旧文件失败 {full}：{e}")),
            }
        }
    }
    obsolete_dirs.sort_by_key(|full| std::cmp::Reverse(full.len()));
    for full in &obsolete_dirs {
        if is_dir(Path::new(full)) {
            match fs::remove_dir(full) {
                Ok(_) => removed_dirs += 1,
                Err(e) => {
                    let code = e.raw_os_error().unwrap_or(0);
                    if code != 145 && code != 3 && code != 2 {
                        errors.push(format!("清理旧目录失败 {full}：{e}"));
                    }
                }
            }
        }
    }
    if !errors.is_empty() {
        for e in &errors { println!("PRUNE_OBSOLETE_ERROR={e}"); }
        return Ok(2);
    }
    println!("PRUNE_OBSOLETE_OK files={removed_files} dirs={removed_dirs}");
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_dir(tag: &str) -> PathBuf {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-tmp")
            .join(format!("helper-ops-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn prune_obsolete_removes_old_files_and_empty_dirs_but_keeps_user_and_new_files() {
        let root = test_dir("prune");
        let meta = test_dir("prune-meta");
        fs::create_dir_all(root.join(r"licenses\crates\foo-1.0.0")).unwrap();
        fs::create_dir_all(root.join(r"licenses\crates\foo-1.0.1")).unwrap();
        fs::write(root.join(r"licenses\crates\foo-1.0.0\LICENSE"), b"old").unwrap();
        fs::write(root.join(r"licenses\crates\foo-1.0.1\LICENSE"), b"new").unwrap();
        fs::write(root.join("user-note.txt"), b"keep").unwrap();

        let old_f = meta.join("old-files.txt");
        let new_f = meta.join("new-files.txt");
        let old_d = meta.join("old-dirs.txt");
        let new_d = meta.join("new-dirs.txt");
        fs::write(&old_f, "licenses\\crates\\foo-1.0.0\\LICENSE\n").unwrap();
        fs::write(&new_f, "licenses\\crates\\foo-1.0.1\\LICENSE\n").unwrap();
        fs::write(&old_d, "licenses\\crates\\foo-1.0.0\nlicenses\\crates\n").unwrap();
        fs::write(&new_d, "licenses\\crates\\foo-1.0.1\nlicenses\\crates\n").unwrap();

        let args = [
            "-Root".to_string(), root.to_string_lossy().to_string(),
            "-OldFiles".to_string(), old_f.to_string_lossy().to_string(),
            "-NewFiles".to_string(), new_f.to_string_lossy().to_string(),
            "-OldDirs".to_string(), old_d.to_string_lossy().to_string(),
            "-NewDirs".to_string(), new_d.to_string_lossy().to_string(),
        ];
        let opts = crate::parse_opts(&args).unwrap();
        assert_eq!(prune_obsolete(&opts), 0);
        assert!(!root.join(r"licenses\crates\foo-1.0.0\LICENSE").exists());
        assert!(!root.join(r"licenses\crates\foo-1.0.0").exists());
        assert!(root.join(r"licenses\crates\foo-1.0.1\LICENSE").exists());
        assert!(root.join("user-note.txt").exists());
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&meta);
    }

    #[test]
    fn prune_obsolete_rejects_traversal_entries() {
        let root = test_dir("prune-trav");
        let meta = test_dir("prune-trav-meta");
        let old_f = meta.join("old.txt");
        let new_f = meta.join("new.txt");
        fs::write(&old_f, "..\\evil.txt\n").unwrap();
        fs::write(&new_f, "Shisui.exe\n").unwrap();
        let args = [
            "-Root".to_string(), root.to_string_lossy().to_string(),
            "-OldFiles".to_string(), old_f.to_string_lossy().to_string(),
            "-NewFiles".to_string(), new_f.to_string_lossy().to_string(),
        ];
        let opts = crate::parse_opts(&args).unwrap();
        assert_eq!(prune_obsolete(&opts), 1);
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&meta);
    }

    #[test]
    fn uninstall_manifest_removes_owned_and_keeps_foreign_files() {
        let root = test_dir("uninst-owned");
        fs::create_dir_all(root.join(r"assets\ocr")).unwrap();
        fs::write(root.join("Shisui.exe"), b"exe").unwrap();
        fs::write(root.join(r"assets\ocr\onnxruntime.dll"), b"dll").unwrap();
        fs::write(root.join("user-notes.txt"), b"keep").unwrap();
        fs::write(root.join(r"assets\ocr\my-model.onnx"), b"keep").unwrap();
        let files = root.join(".shisui-files");
        let dirs = root.join(".shisui-dirs");
        fs::write(&files, "Shisui.exe\r\nassets\\ocr\\onnxruntime.dll").unwrap();
        fs::write(&dirs, "assets\\ocr\r\nassets").unwrap();

        let args = [
            "-Root".to_string(), root.to_string_lossy().to_string(),
            "-FilesManifest".to_string(), files.to_string_lossy().to_string(),
            "-DirsManifest".to_string(), dirs.to_string_lossy().to_string(),
            "-Apply".to_string(),
        ];
        let opts = crate::parse_opts(&args).unwrap();
        assert_eq!(uninstall_manifest(&opts), 0);
        assert!(!root.join("Shisui.exe").exists());
        assert!(!root.join(r"assets\ocr\onnxruntime.dll").exists());
        assert!(root.join("user-notes.txt").exists());
        assert!(root.join(r"assets\ocr\my-model.onnx").exists());
        assert!(root.join(r"assets\ocr").is_dir());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn uninstall_manifest_rejects_traversal_and_type_mismatch_without_deleting() {
        let root = test_dir("uninst-trav");
        let parent = root.parent().unwrap();
        let outside = parent.join(format!("uninst-outside-{}.txt", std::process::id()));
        fs::write(&outside, b"keep").unwrap();
        fs::write(root.join("Shisui.exe"), b"keep").unwrap();
        let files = root.join(".shisui-files");
        let dirs = root.join(".shisui-dirs");
        fs::write(&files, format!("Shisui.exe\r\n..\\{}", outside.file_name().unwrap().to_string_lossy())).unwrap();
        fs::write(&dirs, "").unwrap();
        let args = [
            "-Root".to_string(), root.to_string_lossy().to_string(),
            "-FilesManifest".to_string(), files.to_string_lossy().to_string(),
            "-DirsManifest".to_string(), dirs.to_string_lossy().to_string(),
            "-Apply".to_string(),
        ];
        let opts = crate::parse_opts(&args).unwrap();
        assert_ne!(uninstall_manifest(&opts), 0);
        assert!(root.join("Shisui.exe").exists(), "预校验拒绝时不得删除首项");
        assert!(outside.exists(), "不得删除安装根外文件");
        let _ = fs::remove_file(&outside);

        fs::create_dir_all(root.join(r"assets\ocr")).unwrap();
        fs::write(&files, "Shisui.exe\r\nassets\\ocr").unwrap();
        let opts2 = crate::parse_opts(&args).unwrap();
        assert_ne!(uninstall_manifest(&opts2), 0);
        assert!(root.join("Shisui.exe").exists(), "类型不匹配拒绝时不得删除首项");
        let _ = fs::remove_dir_all(&root);
    }
}
