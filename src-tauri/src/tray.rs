//! 托盘与「关闭后继续后台播放」。
//!
//! 关闭窗口时如果打开了「关闭后继续在后台播放」，只隐藏主窗口（音频继续放），
//! 托盘图标左键恢复窗口，右键菜单里的「退出」才真正退出进程。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::Manager;

/// 关闭按钮的行为：true 表示隐藏到托盘，false 表示直接退出。
#[derive(Clone, Default)]
pub(crate) struct CloseBehavior(pub Arc<AtomicBool>);

/// 托盘是否真的创建成功；失败时不能「关到托盘」，否则窗口藏起来就再也叫不回来。
static TRAY_READY: AtomicBool = AtomicBool::new(false);

impl CloseBehavior {
    pub(crate) fn hides_on_close(&self) -> bool {
        TRAY_READY.load(Ordering::Relaxed) && self.0.load(Ordering::Relaxed)
    }
}

#[tauri::command]
pub(crate) fn set_close_to_tray(state: tauri::State<'_, CloseBehavior>, enabled: bool) {
    state.0.store(enabled, Ordering::Relaxed);
}

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

pub(crate) fn install(app: &tauri::AppHandle) -> tauri::Result<()> {
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&quit])?;
    let builder = TrayIconBuilder::with_id("main-tray")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip("萌音乐")
        .on_menu_event(|app, event| {
            if event.id().as_ref() == "quit" {
                app.exit(0);
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });
    let builder = match app.default_window_icon().cloned() {
        Some(icon) => builder.icon(icon),
        None => builder,
    };
    builder.build(app)?;
    TRAY_READY.store(true, Ordering::Relaxed);
    Ok(())
}
