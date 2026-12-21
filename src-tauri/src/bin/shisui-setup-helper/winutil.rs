//! Small Win32 helpers for the native installer/update helper.
//! No console attached in release builds; all APIs are called in-process.
#![allow(dead_code)]

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, GetFullPathNameW, MoveFileW, SetFileAttributesW,
    VerQueryValueW, FILE_ATTRIBUTE_HIDDEN, VS_FIXEDFILEINFO,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};

pub fn wide_null(text: &str) -> Vec<u16> {
    std::ffi::OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Remove the `\\?\` / `\\?\UNC\` prefix that canonicalize adds on Windows.
pub fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy().to_string();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        text
    }
}

/// GetFullPathNameW + TrimEnd(separator), preserving a drive root `C:\`.
pub fn full_path(path: &str) -> Result<String, String> {
    let w = wide_null(path);
    let mut buf = vec![0u16; 32768];
    let n = unsafe { GetFullPathNameW(PCWSTR(w.as_ptr()), Some(&mut buf), None) };
    if n == 0 {
        return Err(format!("GetFullPathNameW failed for {path}"));
    }
    if n as usize >= buf.len() {
        let mut big = vec![0u16; n as usize + 1];
        let n2 = unsafe { GetFullPathNameW(PCWSTR(w.as_ptr()), Some(&mut big), None) };
        if n2 == 0 || n2 as usize >= big.len() {
            return Err(format!("GetFullPathNameW failed for {path}"));
        }
        return Ok(trim_dir(&String::from_utf16_lossy(&big[..n2 as usize])));
    }
    Ok(trim_dir(&String::from_utf16_lossy(&buf[..n as usize])))
}

pub fn trim_dir(text: &str) -> String {
    let mut s = text.to_string();
    while s.len() > 3 && (s.ends_with('\\') || s.ends_with('/')) {
        s.pop();
    }
    s
}

/// FileVersion from VS_FIXEDFILEINFO (4 numeric components). The app exe uses a
/// three-part string resource; callers compare numeric parts so `1.5.0.0` matches `1.5.0`.
pub fn file_version(path: &Path) -> Result<String, String> {
    let w = wide_null(&display_path(path));
    let size = unsafe { GetFileVersionInfoSizeW(PCWSTR(w.as_ptr()), None) };
    if size == 0 {
        return Err(format!("无法读取文件版本：{}", path.display()));
    }
    let mut data = vec![0u8; size as usize];
    if let Err(e) = unsafe {
        GetFileVersionInfoW(
            PCWSTR(w.as_ptr()),
            None,
            size,
            data.as_mut_ptr().cast::<c_void>(),
        )
    } {
        return Err(format!("读取文件版本失败：{e}"));
    }
    let root: Vec<u16> = "\\".encode_utf16().chain(std::iter::once(0)).collect();
    let mut ptr: *mut c_void = std::ptr::null_mut();
    let mut len: u32 = 0;
    let ok = unsafe {
        VerQueryValueW(
            data.as_ptr().cast::<c_void>(),
            PCWSTR(root.as_ptr()),
            &mut ptr,
            &mut len,
        )
    };
    if !ok.as_bool() || ptr.is_null() || (len as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>() {
        return Err(format!("无法定位文件版本资源：{}", path.display()));
    }
    let info = unsafe { std::ptr::read_unaligned(ptr as *const VS_FIXEDFILEINFO) };
    let ms = info.dwFileVersionMS;
    let ls = info.dwFileVersionLS;
    Ok(format!("{}.{}.{}.{}", ms >> 16, ms & 0xffff, ls >> 16, ls & 0xffff))
}

pub fn version_parts(text: &str) -> Option<[u32; 4]> {
    let t = text.trim().trim_start_matches('v');
    let parts: Vec<&str> = t.split('.').collect();
    if parts.len() != 3 && parts.len() != 4 {
        return None;
    }
    let mut out = [0u32; 4];
    for (i, p) in parts.iter().enumerate() {
        if p.is_empty() || p.len() > 10 || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        out[i] = p.parse::<u32>().ok()?;
    }
    if parts.len() == 4 && parts[3].starts_with('0') && parts[3] != "0" {
        return None;
    }
    Some(out)
}

/// Explicit three-part compatibility for legacy FileVersion strings (`1.2.16` == `1.2.16.0`).
pub fn version_matches_three(actual: &str, expected: &str) -> bool {
    let (Some(a), Some(b)) = (version_parts(actual), version_parts(expected)) else { return false };
    a[..3] == b[..3] && a[3] == 0 && b[3] == 0
}

pub fn process_exists(name: &str) -> bool {
    let trimmed = name.trim();
    let lower = trimmed.to_ascii_lowercase();
    let base = lower.strip_suffix(".exe").unwrap_or(&lower);
    list_processes()
        .map(|list| list.iter().any(|p| p.1.eq_ignore_ascii_case(&format!("{base}.exe"))))
        .unwrap_or(false)
}

pub fn find_process_name(pid: u32) -> Option<String> {
    list_processes()
        .ok()?
        .into_iter()
        .find(|(p, _)| *p == pid)
        .map(|(_, name)| name)
}

pub fn list_processes() -> Result<Vec<(u32, String)>, String> {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
            .map_err(|e| format!("CreateToolhelp32Snapshot: {e}"))?;
        if snap == INVALID_HANDLE_VALUE {
            return Err("CreateToolhelp32Snapshot: invalid handle".to_string());
        }
        let mut out = Vec::new();
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snap, &mut entry).is_ok();
        while ok {
            let end = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
            out.push((entry.th32ProcessID, name));
            ok = Process32NextW(snap, &mut entry).is_ok();
        }
        let _ = CloseHandle(snap);
        Ok(out)
    }
}

pub struct ProcessHandle(HANDLE);

impl Drop for ProcessHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub fn open_process_for_wait(pid: u32) -> Option<ProcessHandle> {
    if pid == 0 || pid == std::process::id() {
        return None;
    }
    let access = PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE;
    unsafe { OpenProcess(access, false, pid).ok().map(ProcessHandle) }
}

pub fn process_image_path(h: &ProcessHandle) -> Option<String> {
    let mut buf = vec![0u16; 32768];
    let mut size = buf.len() as u32;
    let pwstr = windows::core::PWSTR(buf.as_mut_ptr());
    unsafe { QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, pwstr, &mut size).ok()? };
    Some(String::from_utf16_lossy(&buf[..size as usize]))
}

pub fn wait_process_exit(h: &ProcessHandle, timeout_ms: u32) -> bool {
    unsafe { WaitForSingleObject(h.0, timeout_ms) == WAIT_OBJECT_0 }
}

pub fn terminate_handle(h: &ProcessHandle) {
    unsafe {
        let _ = TerminateProcess(h.0, 1);
    }
}

pub fn terminate_pid(pid: u32) {
    if pid == std::process::id() { return; }
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_TERMINATE, false, pid) {
            let _ = TerminateProcess(handle, 1);
            let _ = CloseHandle(handle);
        }
    }
}

/// Rename without MOVEFILE_REPLACE_EXISTING: unlike std::fs::rename on Windows, an existing
/// destination (file or directory) is never overwritten. Mirrors PowerShell Rename-Item.
pub fn rename_no_replace(source: &Path, destination: &Path) -> Result<(), String> {
    let from = wide_null(&display_path(source));
    let to = wide_null(&display_path(destination));
    unsafe { MoveFileW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr())) }
        .map_err(|e| format!("重命名失败：{e}"))
}

pub fn set_hidden(path: &Path) -> bool {
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, INVALID_FILE_ATTRIBUTES};
    let w = wide_null(&display_path(path));
    let cur = unsafe { GetFileAttributesW(PCWSTR(w.as_ptr())) };
    let attrs = if cur == INVALID_FILE_ATTRIBUTES {
        FILE_ATTRIBUTE_HIDDEN
    } else {
        windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(cur | FILE_ATTRIBUTE_HIDDEN.0)
    };
    unsafe { SetFileAttributesW(PCWSTR(w.as_ptr()), attrs) }.is_ok()
}

#[cfg(windows)]
pub fn is_reparse(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
pub fn is_reparse(_meta: &std::fs::Metadata) -> bool { false }

/// Hex random token (CSPRNG via getrandom).
pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    if getrandom::getrandom(&mut buf).is_err() {
        for (i, b) in buf.iter_mut().enumerate() {
            *b = (std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0)
                .wrapping_add(i as u64)
                & 0xff) as u8;
        }
    }
    buf.iter().map(|b| format!("{b:02x}")).collect()
}
