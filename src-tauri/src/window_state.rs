//! 主窗口的尺寸与位置记忆。
//!
//! 写入放在 Rust 侧：关闭窗口前一定会落盘，不依赖前端 JS 的防抖计时器。

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

const STATE_FILE: &str = "window-state.json";
const MIN_WIDTH: u32 = 400;
const MIN_HEIGHT: u32 = 300;
const WRITE_INTERVAL: Duration = Duration::from_millis(800);
/// 小于这个值的坐标视为「最小化/隐藏」的哨兵值（系统用 -32000），不能当真实位置。
const MINIMUM_USABLE_COORDINATE: i32 = -10_000;

/// 保存的尺寸不能大于显示器，否则窗口会大到看不见边框。
fn clamp_to_monitor(window: &tauri::WebviewWindow, width: u32, height: u32) -> (u32, u32) {
    let mut limit = (width, height);
    if let Ok(monitors) = window.available_monitors() {
        if let Some(monitor) = monitors.iter().max_by_key(|monitor| {
            let size = monitor.size();
            u64::from(size.width) * u64::from(size.height)
        }) {
            let size = monitor.size();
            limit.0 = limit.0.min(size.width);
            limit.1 = limit.1.min(size.height);
        }
    }
    (limit.0.max(MIN_WIDTH), limit.1.max(MIN_HEIGHT))
}

/// 位置是否落在某块显示器上（至少露出标题栏一部分）。
fn position_is_visible(window: &tauri::WebviewWindow, x: i32, y: i32) -> bool {
    if x <= MINIMUM_USABLE_COORDINATE || y <= MINIMUM_USABLE_COORDINATE {
        return false;
    }
    let Ok(monitors) = window.available_monitors() else {
        return true;
    };
    monitors.iter().any(|monitor| {
        let position = monitor.position();
        let size = monitor.size();
        let left = position.x;
        let top = position.y;
        let right = left.saturating_add(size.width as i32);
        let bottom = top.saturating_add(size.height as i32);
        x + 240 > left && y + 120 > top && x < right - 40 && y < bottom - 40
    })
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WindowState {
    width: u32,
    height: u32,
    x: Option<i32>,
    y: Option<i32>,
    maximized: bool,
}

static RESTORE_MAXIMIZED: AtomicBool = AtomicBool::new(false);
static INSTALLED: OnceLock<Mutex<bool>> = OnceLock::new();

/// 统一放在 C:\ProgramData\meng_music（与资料库同一个目录）。
fn data_dir() -> Option<PathBuf> {
    let program_data = std::env::var("ProgramData").ok()?;
    let dir = PathBuf::from(program_data).join("meng_music");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

fn state_path(app: &AppHandle) -> Option<PathBuf> {
    let dir = data_dir().or_else(|| app.path().app_data_dir().ok())?;
    let path = dir.join(STATE_FILE);
    // 首次迁移：新位置没有、旧位置（应用数据目录）有时复制过来，旧文件保留。
    if !path.is_file() {
        if let Ok(old_dir) = app.path().app_data_dir() {
            let old = old_dir.join(STATE_FILE);
            if old.is_file() {
                let _ = std::fs::copy(&old, &path);
            }
        }
    }
    Some(path)
}

fn read_state(app: &AppHandle) -> Option<WindowState> {
    let path = state_path(app)?;
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn write_state(app: &AppHandle, state: &WindowState) {
    let Some(path) = state_path(app) else {
        return;
    };
    let Ok(bytes) = serde_json::to_vec(state) else {
        return;
    };
    let temp = path.with_extension("json.tmp");
    if std::fs::write(&temp, bytes).is_ok() {
        let _ = std::fs::rename(&temp, &path);
    }
}

fn install_once() -> bool {
    let slot = INSTALLED.get_or_init(|| Mutex::new(false));
    let Ok(mut installed) = slot.lock() else {
        return true;
    };
    if *installed {
        return false;
    }
    *installed = true;
    true
}

/// 启动时恢复上次的尺寸/位置，并开始跟踪变化。
pub(crate) fn install(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if !install_once() {
        return;
    }
    let saved =
        read_state(app).filter(|state| state.width >= MIN_WIDTH && state.height >= MIN_HEIGHT);
    if let Some(state) = &saved {
        // 尺寸不能超过所在显示器，否则窗口会大到看不见边框。
        let (width, height) = clamp_to_monitor(&window, state.width, state.height);
        let _ = window.set_size(tauri::PhysicalSize::new(width, height));
        if let (Some(x), Some(y)) = (state.x, state.y) {
            // 只有在某块显示器上确实看得见时才恢复位置：
            // 最小化/隐藏时系统会把窗口挪到 (-32000, -32000)，这类坐标不能记也不能用。
            if position_is_visible(&window, x, y) {
                let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
            }
        }
    }
    RESTORE_MAXIMIZED.store(
        saved.as_ref().is_some_and(|state| state.maximized),
        Ordering::Relaxed,
    );

    let current = Arc::new(Mutex::new(saved.unwrap_or_default()));
    // 启动瞬间会先收到「配置默认尺寸」的事件，先静默 800ms，避免把恢复前的尺寸写回去。
    let last_write = Arc::new(Mutex::new(Instant::now()));
    let window_for_event = window.clone();
    window.on_window_event(move |event| {
        let mut persist_now = false;
        {
            let Ok(mut state) = current.lock() else {
                return;
            };
            match event {
                tauri::WindowEvent::Resized(size) => {
                    if size.width >= MIN_WIDTH && size.height >= MIN_HEIGHT {
                        // 最大化/还原时的尺寸不是用户想要的大小，只在非最大化时记录。
                        let maximized = window_for_event.is_maximized().unwrap_or(false);
                        if !maximized {
                            state.width = size.width;
                            state.height = size.height;
                        }
                    }
                }
                tauri::WindowEvent::Moved(position) => {
                    // 最小化/隐藏时系统会上报 (-32000, -32000)，记录下去下次窗口就跑到屏幕外了。
                    let minimized = window_for_event.is_minimized().unwrap_or(false);
                    if !minimized
                        && position.x > MINIMUM_USABLE_COORDINATE
                        && position.y > MINIMUM_USABLE_COORDINATE
                    {
                        let maximized = window_for_event.is_maximized().unwrap_or(false);
                        if !maximized {
                            state.x = Some(position.x);
                            state.y = Some(position.y);
                        }
                    }
                }
                tauri::WindowEvent::CloseRequested { .. } => {
                    state.maximized = window_for_event.is_maximized().unwrap_or(false);
                    persist_now = true;
                }
                _ => {}
            }
        }
        let due = last_write
            .lock()
            .map(|value| value.elapsed() >= WRITE_INTERVAL)
            .unwrap_or(false);
        if persist_now || due {
            if let Ok(state) = current.lock() {
                write_state(&window_for_event.app_handle().clone(), &state);
            }
            if let Ok(mut value) = last_write.lock() {
                *value = Instant::now();
            }
        }
    });
}

/// 窗口显示之后再最大化；隐藏状态下调用会被系统忽略。
pub(crate) fn apply_restored_maximized(app: &AppHandle) {
    if !RESTORE_MAXIMIZED.load(Ordering::Relaxed) {
        return;
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.maximize();
    }
}
