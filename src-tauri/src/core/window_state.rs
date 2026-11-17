//! 窗口几何持久化（%APPDATA%\ashare-quant\window_state.json）。
//!
//! 只记录“窗口化”状态：全屏时直接跳过保存，最大化时用最近一次窗口化几何
//! （NORMAL_STATE）配 `maximized=true` 落盘，避免系统改写后的屏幕尺寸覆盖正常尺寸。
//! 写盘用同目录临时文件 + rename 原子替换；失败只返回错误，由调用方记录。
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{Monitor, PhysicalPosition, PhysicalSize, WebviewWindow};

pub const MIN_WIDTH: u32 = 980;
pub const MIN_HEIGHT: u32 = 640;
pub const MAX_DIM: u32 = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowState {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

/// 最近一次窗口化几何；最大化关闭时用它恢复“还原后”的尺寸与位置。
static NORMAL_STATE: Mutex<Option<WindowState>> = Mutex::new(None);

fn state_path() -> PathBuf {
    super::store::data_dir().join("window_state.json")
}

fn normalize(mut state: WindowState) -> WindowState {
    state.width = state.width.clamp(MIN_WIDTH, MAX_DIM);
    state.height = state.height.clamp(MIN_HEIGHT, MAX_DIM);
    state
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rect {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

/// 两个矩形是否有正面积交集（纯函数，便于单测）。
fn rects_intersect(a: Rect, b: Rect) -> bool {
    let (ax, ay, aw, ah) = (
        i64::from(a.x),
        i64::from(a.y),
        i64::from(a.width),
        i64::from(a.height),
    );
    let (bx, by, bw, bh) = (
        i64::from(b.x),
        i64::from(b.y),
        i64::from(b.width),
        i64::from(b.height),
    );
    ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah
}

fn monitor_rect(monitor: &Monitor) -> Rect {
    let area = monitor.work_area();
    Rect {
        x: area.position.x,
        y: area.position.y,
        width: area.size.width,
        height: area.size.height,
    }
}

/// 保存的左上角与尺寸是否与任一显示器工作区相交；不相交时改为居中，避免窗口落在屏幕外。
fn position_visible(window: &WebviewWindow, state: &WindowState) -> bool {
    let Ok(monitors) = window.available_monitors() else {
        return false;
    };
    let target = Rect {
        x: state.x,
        y: state.y,
        width: state.width,
        height: state.height,
    };
    monitors.iter().any(|m| rects_intersect(monitor_rect(m), target))
}

fn load_from(path: &Path) -> Option<WindowState> {
    let text = std::fs::read_to_string(path).ok()?;
    let state: WindowState = serde_json::from_str(&text).ok()?;
    Some(normalize(state))
}

fn save_to(path: &Path, state: &WindowState) -> std::io::Result<()> {
    let dir = path.parent().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "窗口状态路径无效")
    })?;
    std::fs::create_dir_all(dir)?;
    let data = serde_json::to_vec_pretty(state)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let tmp = path.with_extension("json.tmp");
    let written = (|| {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(&data)?;
        file.sync_all()
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// 读取并应用保存的窗口几何。失败时保持配置文件里的默认几何（1280×820 居中）。
pub fn restore(window: &WebviewWindow) -> Result<(), String> {
    let Some(state) = load_from(&state_path()) else {
        return Ok(());
    };
    window
        .set_size(PhysicalSize::new(state.width, state.height))
        .map_err(|e| e.to_string())?;
    if position_visible(window, &state) {
        window
            .set_position(PhysicalPosition::new(state.x, state.y))
            .map_err(|e| e.to_string())?;
    } else {
        window.center().map_err(|e| e.to_string())?;
    }
    if state.maximized {
        window.maximize().map_err(|e| e.to_string())?;
    }
    if let Ok(mut slot) = NORMAL_STATE.lock() {
        *slot = Some(WindowState {
            maximized: false,
            ..state
        });
    }
    Ok(())
}

/// 保存窗口几何。全屏时直接返回，不覆盖已记录的窗口化状态。
pub fn save(window: &WebviewWindow) -> Result<(), String> {
    if window.is_fullscreen().map_err(|e| e.to_string())? {
        return Ok(());
    }
    let maximized = window.is_maximized().map_err(|e| e.to_string())?;
    let current = current_geometry(window)?;
    let state = if maximized {
        let normal = NORMAL_STATE.lock().ok().and_then(|slot| *slot);
        WindowState {
            maximized: true,
            ..normal.unwrap_or(current)
        }
    } else {
        if let Ok(mut slot) = NORMAL_STATE.lock() {
            *slot = Some(current);
        }
        current
    };
    save_to(&state_path(), &state).map_err(|e| format!("写入窗口状态失败：{e}"))
}

fn current_geometry(window: &WebviewWindow) -> Result<WindowState, String> {
    let position = window.outer_position().map_err(|e| e.to_string())?;
    let size = window.inner_size().map_err(|e| e.to_string())?;
    Ok(normalize(WindowState {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
        maximized: false,
    }))
}

/// 记录“还原尺寸”：窗口化状态下移动/缩放、以及启动恢复完成后调用。
/// 全屏与最大化时跳过，避免把系统改写的屏幕尺寸当成正常几何。
pub fn remember_normal(window: &WebviewWindow) {
    if window.is_fullscreen().unwrap_or(false) {
        return;
    }
    if window.is_maximized().unwrap_or(false) {
        return;
    }
    if let Ok(current) = current_geometry(window) {
        if let Ok(mut slot) = NORMAL_STATE.lock() {
            *slot = Some(current);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    /// 独立临时目录：放在 target/test-tmp 下，避免碰真实 APPDATA，也不依赖系统临时目录权限。
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("target")
                .join("test-tmp")
                .join(format!(
                    "window-state-{tag}-{}-{nanos}-{}",
                    std::process::id(),
                    SEQ.fetch_add(1, Ordering::Relaxed)
                ));
            std::fs::create_dir_all(&path).expect("创建测试临时目录失败");
            Self { path }
        }

        fn state_file(&self) -> PathBuf {
            self.path.join("window_state.json")
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn sample() -> WindowState {
        WindowState {
            x: 120,
            y: 80,
            width: 1280,
            height: 820,
            maximized: false,
        }
    }

    #[test]
    fn roundtrip_keeps_geometry() {
        let dir = TempDir::new("roundtrip");
        let path = dir.state_file();
        save_to(&path, &sample()).expect("写入");
        assert_eq!(load_from(&path), Some(sample()));
    }

    #[test]
    fn missing_file_returns_none() {
        let dir = TempDir::new("missing");
        assert_eq!(load_from(&dir.state_file()), None);
    }

    #[test]
    fn corrupted_file_returns_none() {
        let dir = TempDir::new("corrupt");
        let path = dir.state_file();
        std::fs::write(&path, b"{ not json").expect("写入坏文件");
        assert_eq!(load_from(&path), None);
    }

    #[test]
    fn dims_are_clamped() {
        let too_small = normalize(WindowState {
            width: 10,
            height: 10,
            ..sample()
        });
        assert_eq!((too_small.width, too_small.height), (MIN_WIDTH, MIN_HEIGHT));
        let too_big = normalize(WindowState {
            width: 99_999,
            height: 99_999,
            ..sample()
        });
        assert_eq!((too_big.width, too_big.height), (MAX_DIM, MAX_DIM));
    }

    #[test]
    fn clamp_applies_on_load() {
        let dir = TempDir::new("loadclamp");
        let path = dir.state_file();
        let raw = r#"{"x":0,"y":0,"width":100,"height":100,"maximized":true}"#;
        std::fs::write(&path, raw).expect("写入");
        let loaded = load_from(&path).expect("可解析");
        assert_eq!(
            (loaded.width, loaded.height, loaded.maximized),
            (MIN_WIDTH, MIN_HEIGHT, true)
        );
    }

    #[test]
    fn rect_intersection_is_strict() {
        let screen = Rect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        };
        assert!(rects_intersect(
            screen,
            Rect {
                x: 100,
                y: 100,
                width: 800,
                height: 600,
            }
        ));
        // 紧贴右边缘、无正面积交集
        assert!(!rects_intersect(
            screen,
            Rect {
                x: 1920,
                y: 0,
                width: 1280,
                height: 820,
            }
        ));
        // 完全在屏幕外
        assert!(!rects_intersect(
            screen,
            Rect {
                x: 4000,
                y: -3000,
                width: 1280,
                height: 820,
            }
        ));
        // 仅左上重叠 1px
        assert!(rects_intersect(
            screen,
            Rect {
                x: -1279,
                y: -819,
                width: 1280,
                height: 820,
            }
        ));
    }
}
