//! Native port of the former `check_install_conflict.ps1` production helper.
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::install_ops::{is_file, read_utf8, sha256_file};
use crate::winutil::{file_version, full_path, version_matches_three};
use crate::Opts;

const LEGACY_1216: &str = include_str!("../../../../installer/legacy_1216_files.txt");
const LEGACY_1215: &str = include_str!("../../../../installer/legacy_1215_files.txt");
const DEFAULT_1216_HASH: &str = "3e1f0184bccad1ef45a11da237c91f8282b667b05c63336b548cda91c50d3e31";
const DEFAULT_1215_HASH: &str = "02c433d102f42f312bab6dee6f9e22579320ba9402f50cbdf48936f49ef3b3eb";

fn rel_key(rel: &str) -> String {
    rel.replace('/', "\\").trim_start_matches('\\').to_lowercase()
}

fn test_rel(rel: &str) -> bool {
    if rel.trim().is_empty() { return false; }
    if rel.contains(':') || rel.starts_with('\\') || rel.starts_with('/') { return false; }
    for part in rel.split(['\\', '/']) {
        if part.is_empty() || part == "." || part == ".." { return false; }
    }
    true
}

fn add_file_list(
    text: &str,
    allowed: &mut HashSet<String>,
    file_targets: &mut Vec<String>,
) -> Result<(), String> {
    for raw in text.lines() {
        let rel = raw.trim();
        if rel.is_empty() { continue; }
        if !test_rel(rel) { return Err(format!("清单含非法路径：{rel}")); }
        allowed.insert(rel_key(rel));
        file_targets.push(rel.to_string());
    }
    Ok(())
}

fn add_dir_list(
    text: &str,
    dir_targets: &mut Vec<String>,
) -> Result<(), String> {
    for raw in text.lines() {
        let rel = raw.trim();
        if rel.is_empty() { continue; }
        if !test_rel(rel) { return Err(format!("目录清单含非法路径：{rel}")); }
        dir_targets.push(rel.to_string());
    }
    Ok(())
}

pub fn check_install_conflict(opts: &Opts) -> i32 {
    let root = match full_path(&opts.value("root").unwrap_or_default()) {
        Ok(v) => v,
        Err(e) => { println!("CONFLICT={e}"); return 2; }
    };
    let root_path = Path::new(&root);
    let root_meta = match fs::symlink_metadata(root_path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            println!("OK");
            return 0;
        }
        Err(e) => {
            println!("CONFLICT=读取安装目录失败：{e}");
            return 2;
        }
    };
    if crate::winutil::is_reparse(&root_meta) {
        println!("CONFLICT=安装根目录是符号链接/重解析点");
        return 2;
    }
    if !root_meta.is_dir() {
        println!("CONFLICT=安装目标已存在同名非目录项");
        return 2;
    }
    let owned: i32 = opts.value("owned").and_then(|v| v.parse().ok()).unwrap_or(0);
    let legacy_owned: i32 = opts.value("legacyowned").and_then(|v| v.parse().ok()).unwrap_or(0);
    let pending_version = opts.value("pendingversion").unwrap_or_default();
    let payload_list = opts.value("payloadlist").unwrap_or_default();
    let self_test = opts.flag("selftest");
    let mut expected_1216 = DEFAULT_1216_HASH.to_string();
    let mut expected_1215 = DEFAULT_1215_HASH.to_string();
    if self_test {
        if let Some(v) = opts.value("selftest1216hash") {
            if v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()) { expected_1216 = v.to_lowercase(); }
        }
        if let Some(v) = opts.value("selftest1215hash") {
            if v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()) { expected_1215 = v.to_lowercase(); }
        }
    }
    let marker = is_file(&root_path.join(".shisui-owned"));
    let files_manifest = root_path.join(".shisui-files");
    let dirs_manifest = root_path.join(".shisui-dirs");
    let has_files = is_file(&files_manifest);
    let has_dirs = is_file(&dirs_manifest);
    let pending_path = root_path.join(".shisui-pending");
    let mut pending_fields: HashMap<String, String> = HashMap::new();
    let mut pending_ok = false;
    if is_file(&pending_path) && !pending_version.is_empty() {
        if let Ok(text) = read_utf8(&pending_path) {
            for line in text.lines() {
                if let Some(i) = line.find('=') {
                    if i > 0 { pending_fields.insert(line[..i].to_string(), line[i + 1..].to_string()); }
                }
            }
            if pending_fields.get("version").map(|v| v == &pending_version).unwrap_or(false)
                && pending_fields.get("target").map(|v| v == &root).unwrap_or(false)
            { pending_ok = true; }
        }
    }
    let mut trusted_legacy = false;
    let mut legacy_list: Option<&str> = None;
    let shisui_exe = root_path.join("Shisui.exe");
    if is_file(&shisui_exe) {
        let ver = file_version(&shisui_exe).unwrap_or_default();
        let hash = sha256_file(&shisui_exe).unwrap_or_default();
        if marker && version_matches_three(&ver, "1.2.16") && hash == expected_1216 {
            trusted_legacy = true;
            legacy_list = Some(LEGACY_1216);
        } else if !marker && owned == 1 && version_matches_three(&ver, "1.2.15") && hash == expected_1215 {
            trusted_legacy = true;
            legacy_list = Some(LEGACY_1215);
        }
    }
    if marker && (!has_files || !has_dirs) && !trusted_legacy && !pending_ok {
        println!("CONFLICT=.shisui-files/.shisui-dirs（现代安装清单缺失或损坏，且非可信旧版）");
        return 2;
    }
    if owned == 0 && !marker && !pending_ok {
        let mut entries = match fs::read_dir(root_path) {
            Ok(it) => it,
            Err(e) => {
                println!("CONFLICT=读取安装目录失败：{e}");
                return 2;
            }
        };
        if let Some(entry_res) = entries.next() {
            match entry_res {
                Ok(entry) => println!("CONFLICT={}", entry.file_name().to_string_lossy()),
                Err(e) => println!("CONFLICT=读取安装目录项失败：{e}"),
            }
            return 2;
        }
        println!("OK");
        return 0;
    }
    let mut allowed: HashSet<String> = [".shisui-owned", ".shisui-files", ".shisui-dirs", ".shisui-pending"]
        .iter().map(|s| rel_key(s)).collect();
    let mut file_targets: Vec<String> = Vec::new();
    let mut dir_targets: Vec<String> = Vec::new();
    if has_files {
        match read_utf8(&files_manifest).and_then(|t| add_file_list(&t, &mut allowed, &mut file_targets)) {
            Ok(_) => {}
            Err(e) => { println!("CONFLICT={e}"); return 2; }
        }
    }
    if has_files && marker {
        for text in [LEGACY_1215, LEGACY_1216] {
            if let Err(e) = add_file_list(text, &mut allowed, &mut file_targets) { println!("CONFLICT={e}"); return 2; }
        }
        allowed.insert(rel_key("使用说明.txt"));
        allowed.insert(rel_key("task_setup.log"));
    }
    if has_dirs {
        match read_utf8(&dirs_manifest).and_then(|t| add_dir_list(&t, &mut dir_targets)) {
            Ok(_) => {}
            Err(e) => { println!("CONFLICT={e}"); return 2; }
        }
    }
    if trusted_legacy {
        if let Some(text) = legacy_list {
            if let Err(e) = add_file_list(text, &mut allowed, &mut file_targets) { println!("CONFLICT={e}"); return 2; }
        }
        allowed.insert(rel_key("使用说明.txt"));
        allowed.insert(rel_key("task_setup.log"));
    }
    if pending_ok {
        if payload_list.is_empty() || !is_file(Path::new(&payload_list)) {
            println!("CONFLICT=pending 缺少当前载荷清单");
            return 2;
        }
        let payload_text = match read_utf8(Path::new(&payload_list)) { Ok(t) => t, Err(e) => { println!("CONFLICT={e}"); return 2; } };
        if let Err(e) = add_file_list(&payload_text, &mut allowed, &mut file_targets) { println!("CONFLICT={e}"); return 2; }
        let pending_prev = pending_fields.get("previous_exe_sha256").cloned().unwrap_or_default();
        if pending_prev == expected_1216 || pending_prev == expected_1215 {
            for text in [LEGACY_1215, LEGACY_1216] {
                if let Err(e) = add_file_list(text, &mut allowed, &mut file_targets) { println!("CONFLICT={e}"); return 2; }
            }
        }
    }
    let legacy_brand = legacy_owned == 1 && !marker && !has_files && !has_dirs && !trusted_legacy;
    if legacy_brand {
        for name in ["CangMou.exe", "使用说明.txt", "task_setup.log"] { allowed.insert(rel_key(name)); }
    }
    if has_files || trusted_legacy || pending_ok || legacy_brand { allowed.insert("uninstall.exe".to_string()); }
    let root_meta = match fs::symlink_metadata(root_path) {
        Ok(m) => m,
        Err(e) => { println!("CONFLICT=读取安装目录失败：{e}"); return 2; }
    };
    if crate::winutil::is_reparse(&root_meta) {
        println!("CONFLICT=安装根目录是符号链接/重解析点");
        return 2;
    }
    for rel in &file_targets {
        let p = root_path.join(rel);
        if let Ok(m) = fs::symlink_metadata(&p) {
            if crate::winutil::is_reparse(&m) { println!("CONFLICT=文件目标是符号链接/重解析点：{rel}"); return 2; }
            if m.is_dir() { println!("CONFLICT=文件目标实际是目录：{rel}"); return 2; }
        }
    }
    for rel in &dir_targets {
        let p = root_path.join(rel);
        if let Ok(m) = fs::symlink_metadata(&p) {
            if crate::winutil::is_reparse(&m) { println!("CONFLICT=目录目标是符号链接/重解析点：{rel}"); return 2; }
            if m.is_file() { println!("CONFLICT=目录目标实际是文件：{rel}"); return 2; }
        }
    }
    match first_unexpected_file(root_path, root_path, &allowed) {
        Ok(Some(rel)) => { println!("CONFLICT={rel}"); 2 }
        Ok(None) => { println!("OK"); 0 }
        Err(e) => { println!("CONFLICT={e}"); 2 }
    }
}

fn first_unexpected_file(root: &Path, dir: &Path, allowed: &HashSet<String>) -> Result<Option<String>, String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("遍历安装目录失败：{e}"))?;
    let mut dirs: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("遍历安装目录失败：{e}"))?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|e| format!("读取目录项失败 {}：{e}", path.display()))?;
        let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().to_string();
        if crate::winutil::is_reparse(&meta) {
            return Ok(Some(format!("reparse point: {rel}")));
        }
        if meta.is_dir() { dirs.push(path); continue; }
        if !allowed.contains(&rel_key(&rel)) { return Ok(Some(rel)); }
    }
    for sub in dirs {
        if let Some(found) = first_unexpected_file(root, &sub, allowed)? { return Ok(Some(found)); }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_opts(pairs: &[(&str, &str)]) -> Opts {
        let mut args = vec!["check-install-conflict".to_string()];
        for (k, v) in pairs {
            args.push(format!("-{k}"));
            args.push((*v).to_string());
        }
        crate::parse_opts(&args[1..]).expect("parse opts")
    }

    #[test]
    fn rejects_non_dir_target_and_accepts_missing_or_empty_dir() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-tmp")
            .join(format!("conflict-root-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let missing = base.join("does-not-exist");
        assert_eq!(check_install_conflict(&test_opts(&[("Root", missing.to_str().unwrap())])), 0);

        let empty = base.join("empty-dir");
        fs::create_dir_all(&empty).unwrap();
        assert_eq!(check_install_conflict(&test_opts(&[("Root", empty.to_str().unwrap())])), 0);

        let file_target = base.join("not-a-dir");
        fs::write(&file_target, b"occupied").unwrap();
        assert_eq!(check_install_conflict(&test_opts(&[("Root", file_target.to_str().unwrap())])), 2);

        let _ = fs::remove_dir_all(&base);
    }
}
