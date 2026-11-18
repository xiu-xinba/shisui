//! 窗口几何持久化（%APPDATA%\ashare-quant\window_state.json）。
//!
//! 只记录“窗口化”状态：全屏时直接跳过保存，最大化时用最近一次窗口化几何
//! （NORMAL_STATE）配 `maximized=true` 落盘，避免系统改写后的屏幕尺寸覆盖正常尺寸。
//! 写盘走 store::write_atomic（临时文件 + rename）；失败只返回错误，由调用方记录。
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

/// 交集尺寸（宽, 高）；任一边 ≤ 0（含边界相触）都视为无交集 (0, 0)。
fn intersection_size(a: Rect, b: Rect) -> (i64, i64) {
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
    let x0 = ax.max(bx);
    let y0 = ay.max(by);
    let x1 = (ax + aw).min(bx + bw);
    let y1 = (ay + ah).min(by + bh);
    let iw = (x1 - x0).max(0);
    let ih = (y1 - y0).max(0);
    if iw == 0 || ih == 0 {
        (0, 0)
    } else {
        (iw, ih)
    }
}

/// 「可见」的最低标准：标题栏和常用操作区必须可达——可见宽度 ≥ 220px、
/// 可见高度 ≥ 90px，或交集面积 ≥ 窗口面积的 1/4。
/// 只比 1 像素交集更接近真实可操作性；窗口落在屏幕边缘只剩一条缝时按不可见处理。
const MIN_VISIBLE_W: i64 = 220;
const MIN_VISIBLE_H: i64 = 90;

fn visible_enough(monitor: Rect, target: Rect) -> bool {
    let (iw, ih) = intersection_size(monitor, target);
    if iw <= 0 || ih <= 0 {
        return false;
    }
    (iw >= MIN_VISIBLE_W && ih >= MIN_VISIBLE_H)
        || iw * ih * 4 >= i64::from(target.width) * i64::from(target.height)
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

/// 保存的几何是否与任一显示器工作区有「可操作」的可见区域；
/// 不满足时改为居中，避免窗口落在屏幕外或只剩边缘一条缝无法拖回。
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
    monitors.iter().any(|m| visible_enough(monitor_rect(m), target))
}

fn load_from(path: &Path) -> Option<WindowState> {
    let text = std::fs::read_to_string(path).ok()?;
    let state: WindowState = serde_json::from_str(&text).ok()?;
    Some(normalize(state))
}

fn save_to(path: &Path, state: &WindowState) -> std::io::Result<()> {
    let data = serde_json::to_vec_pretty(state)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    super::store::write_atomic(path, &data)
        .map_err(|e| std::io::Error::other(format!("{e:#}")))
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

    /// 两个矩形是否有正面积交集（纯函数，仅供这些单测使用）。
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
        // 仅左上重叠 1px：有交集，但不足以视为可操作（见 visible_enough）。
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

    /// B6：可见性标准是「可操作」而不只是「有交集」。
    #[test]
    fn visible_enough_requires_reachable_title_bar() {
        let screen = Rect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        };
        let win = |x: i32, y: i32, w: u32, h: u32| Rect { x, y, width: w, height: h };

        // 正常窗口
        assert!(visible_enough(screen, win(100, 100, 1280, 820)));
        // 仅左上 1px 相交：有交集但不可操作 → 应改居中
        assert!(!visible_enough(screen, win(-1279, -819, 1280, 820)));
        // 副屏断开：窗口整体落在主屏右侧外
        assert!(!visible_enough(screen, win(3000, 100, 1280, 820)));
        // 负坐标但主体可见（窗口左上在屏外一点）
        assert!(visible_enough(screen, win(-200, -50, 1280, 820)));
        // 只露出标题栏窄条（高 40px < 90px）且水平足够 → 高度不足，不可操作
        assert!(!visible_enough(screen, win(100, 1000, 1280, 820)));
        // 大部分可见（交集约占 60%）
        assert!(visible_enough(screen, win(-400, -100, 1280, 820)));
        // 工作区被任务栏占用（底部 40px 不算）：窗口压在任务栏上只露 1px
        let with_taskbar = Rect { x: 0, y: 0, width: 1920, height: 1040 };
        assert!(!visible_enough(
            with_taskbar,
            win(100, 1039, 1280, 820)
        ));
    }

    /// 交集尺寸函数本身。
    #[test]
    fn intersection_size_matches_expected() {
        let a = Rect { x: 0, y: 0, width: 100, height: 100 };
        assert_eq!(intersection_size(a, Rect { x: 50, y: 50, width: 100, height: 100 }), (50, 50));
        assert_eq!(intersection_size(a, Rect { x: 100, y: 0, width: 10, height: 10 }), (0, 0));
        assert_eq!(intersection_size(a, Rect { x: -10, y: -10, width: 20, height: 20 }), (10, 10));
    }
}
