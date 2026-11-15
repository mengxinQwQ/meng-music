//! 桌面歌词：一个透明、无边框、置顶的小窗口，显示当前歌词行。
//!
//! 主窗口负责把「当前行 + 样式」推过来；锁定时设置 `ignore_cursor_events`，
//! 鼠标事件穿透到下层窗口，等于不能再拖动。窗口位置由歌词页自己用 localStorage 记住。

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::Mutex as AsyncMutex;

pub(crate) const LYRICS_WINDOW_LABEL: &str = "lyrics";
const WIDTH: f64 = 900.0;
const HEIGHT: f64 = 140.0;
const FONT_DIR: &str = "lyrics-fonts";

/// 字体放在应用数据目录：asset 协议只放开了这里，资料库目录不暴露。
fn font_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("无法定位应用数据目录：{error}"))?
        .join(FONT_DIR);
    std::fs::create_dir_all(&dir).map_err(|error| format!("无法创建字体目录：{error}"))?;
    Ok(dir)
}

#[derive(Clone)]
pub(crate) struct LyricsState {
    pub locked: Arc<AtomicBool>,
    pub style: Arc<AsyncMutex<LyricsStyle>>,
    pub last_line: Arc<AsyncMutex<LyricsPayload>>,
    pub proxy_base: String,
}

impl LyricsState {
    pub(crate) fn new(proxy_base: String) -> Self {
        Self {
            locked: Arc::new(AtomicBool::new(false)),
            style: Arc::new(AsyncMutex::new(LyricsStyle::default())),
            last_line: Arc::new(AsyncMutex::new(LyricsPayload::default())),
            proxy_base,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LyricsStyle {
    pub color: String,
    pub size: f64,
    pub font: String,
    #[serde(default)]
    pub font_url: Option<String>,
    /// 歌词对齐方式：center / left。
    #[serde(default = "default_align")]
    pub align: String,
    /// 翻译行字号（像素）。
    #[serde(default = "default_trans_size")]
    pub trans_size: f64,
}

fn default_align() -> String {
    "center".to_owned()
}

fn default_trans_size() -> f64 {
    18.0
}

impl Default for LyricsStyle {
    fn default() -> Self {
        Self {
            color: "#ffffff".to_owned(),
            size: 42.0,
            font: "Microsoft YaHei".to_owned(),
            font_url: None,
            align: default_align(),
            trans_size: default_trans_size(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LyricsPayload {
    pub line: String,
    pub trans: String,
}

/// 自定义字体文件与版本号（版本用于让歌词窗口重新拉取）。
static CUSTOM_FONT: OnceLock<Mutex<Option<std::path::PathBuf>>> = OnceLock::new();
static FONT_VERSION: AtomicU64 = AtomicU64::new(0);

fn font_slot() -> &'static Mutex<Option<std::path::PathBuf>> {
    CUSTOM_FONT.get_or_init(|| Mutex::new(None))
}

pub(crate) fn read_custom_font() -> Option<(Vec<u8>, &'static str)> {
    let path = font_slot().lock().ok()?.clone()?;
    let bytes = std::fs::read(&path).ok()?;
    let mime = match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some("otf") => "font/otf",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        _ => "font/ttf",
    };
    Some((bytes, mime))
}

/// 把自定义字体作为 data URL 交给歌词窗口。
/// 窗口是 tauri:// 源，直接取 http://127.0.0.1 的字体容易被当成混合内容拦掉。
#[tauri::command]
pub(crate) fn get_lyrics_font_data() -> Option<String> {
    use base64::Engine;
    let (bytes, mime) = read_custom_font()?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    Some(format!("data:{mime};base64,{encoded}"))
}

/// 字体文件的绝对路径：歌词窗口用 asset 协议加载它（同源，不受混合内容限制）。
#[tauri::command]
pub(crate) fn get_lyrics_font_path() -> Option<String> {
    let path = font_slot().lock().ok()?.clone()?;
    Some(path.to_string_lossy().to_string())
}

/// 以原始字节返回字体文件：窗口用 Blob 地址加载，避免 base64 与 asset 授权问题。
#[tauri::command]
pub(crate) fn get_lyrics_font_bytes() -> tauri::ipc::Response {
    match read_custom_font() {
        Some((bytes, _)) => tauri::ipc::Response::new(bytes),
        None => tauri::ipc::Response::new(Vec::new()),
    }
}

fn font_url(state: &LyricsState) -> Option<String> {
    font_slot().lock().ok()?.as_ref()?;
    let version = FONT_VERSION.load(Ordering::Relaxed);
    Some(format!("{}/lyrics-font?v={version}", state.proxy_base))
}

fn ensure_window(app: &AppHandle) -> Result<(), String> {
    if let Some(existing) = app.get_webview_window(LYRICS_WINDOW_LABEL) {
        existing.show().map_err(|error| error.to_string())?;
        return Ok(());
    }
    let builder = WebviewWindowBuilder::new(
        app,
        LYRICS_WINDOW_LABEL,
        WebviewUrl::App("lyrics.html".into()),
    )
    .title("桌面歌词")
    .inner_size(WIDTH, HEIGHT)
    .resizable(false)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(false)
    .visible(false);
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    let builder = builder.transparent(true);
    builder
        .build()
        .map_err(|error| format!("无法创建桌面歌词窗口：{error}"))?;
    Ok(())
}

async fn push_style(app: &AppHandle, state: &LyricsState) {
    let mut style = state.style.lock().await.clone();
    // 只有选中「自定义字体」时才补字体文件地址：否则预设字体也会被强制成自定义字体。
    if style.font_url.is_none() && style.font == "lyrics-custom" {
        style.font_url = font_url(state);
    }
    if let Some(window) = app.get_webview_window(LYRICS_WINDOW_LABEL) {
        let _ = window.emit("desktop-lyrics-style", style);
    }
}

/// 歌词窗口加载完成后主动拉一次当前状态（样式、锁定、最后一行），
/// 否则窗口刚创建时的推送会早于监听注册而丢失。
#[tauri::command]
pub(crate) async fn desktop_lyrics_ready(
    app: AppHandle,
    state: tauri::State<'_, LyricsState>,
) -> Result<(), String> {
    push_style(&app, &state).await;
    if let Some(window) = app.get_webview_window(LYRICS_WINDOW_LABEL) {
        let _ = window.emit("desktop-lyrics-lock", state.locked.load(Ordering::Relaxed));
        let line = state.last_line.lock().await.clone();
        let _ = window.emit("desktop-lyrics-line", line);
    }
    Ok(())
}

/// 启动时恢复上次选择的字体文件（路径只存在数据目录里）。
pub(crate) fn restore_font(app: &AppHandle) {
    let Ok(dir) = font_dir(app) else {
        return;
    };
    for extension in ["ttf", "otf", "woff", "woff2"] {
        let path = dir.join(format!("custom.{extension}"));
        if path.is_file() {
            if let Ok(mut slot) = font_slot().lock() {
                *slot = Some(path);
            }
            FONT_VERSION.fetch_add(1, Ordering::Relaxed);
            return;
        }
    }
}

/// 本地代理的字体路由：歌词窗口用 @font-face 拉取用户选择的字体文件。
pub(crate) async fn proxy_lyrics_font() -> axum::response::Response {
    use axum::http::{header, StatusCode};
    use axum::response::IntoResponse;
    match read_custom_font() {
        Some((bytes, mime)) => (
            [
                (header::CONTENT_TYPE, mime.to_owned()),
                (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*".to_owned()),
                (header::CACHE_CONTROL, "no-store".to_owned()),
            ],
            bytes,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// 重建歌词窗口：切换字体后强制加载最新脚本，避免旧窗口一直用旧逻辑。
#[tauri::command]
pub(crate) async fn restart_desktop_lyrics(
    app: AppHandle,
    state: tauri::State<'_, LyricsState>,
) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(LYRICS_WINDOW_LABEL) {
        let _ = window.close();
    }
    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
    ensure_window(&app)?;
    if let Some(window) = app.get_webview_window(LYRICS_WINDOW_LABEL) {
        let locked = state.locked.load(Ordering::Relaxed);
        let _ = window.set_ignore_cursor_events(locked);
        window.show().map_err(|error| error.to_string())?;
        push_style(&app, &state).await;
        let _ = window.emit("desktop-lyrics-lock", locked);
        let line = state.last_line.lock().await.clone();
        let _ = window.emit("desktop-lyrics-line", line);
    }
    Ok(())
}

/// 显示/隐藏桌面歌词。隐藏时保留窗口，下次直接显示。
#[tauri::command]
pub(crate) async fn set_desktop_lyrics_visible(
    app: AppHandle,
    state: tauri::State<'_, LyricsState>,
    visible: bool,
) -> Result<(), String> {
    ensure_window(&app)?;
    let Some(window) = app.get_webview_window(LYRICS_WINDOW_LABEL) else {
        return Ok(());
    };
    if visible {
        let locked = state.locked.load(Ordering::Relaxed);
        let _ = window.set_ignore_cursor_events(locked);
        window.show().map_err(|error| error.to_string())?;
        push_style(&app, &state).await;
        let line = state.last_line.lock().await.clone();
        let _ = window.emit("desktop-lyrics-line", line);
    } else {
        window.hide().map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn set_desktop_lyrics_locked(
    app: AppHandle,
    state: tauri::State<'_, LyricsState>,
    locked: bool,
) -> Result<(), String> {
    state.locked.store(locked, Ordering::Relaxed);
    if let Some(window) = app.get_webview_window(LYRICS_WINDOW_LABEL) {
        let _ = window.set_ignore_cursor_events(locked);
        let _ = window.emit("desktop-lyrics-lock", locked);
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn update_desktop_lyrics(
    app: AppHandle,
    state: tauri::State<'_, LyricsState>,
    line: String,
    trans: String,
) -> Result<(), String> {
    let payload = LyricsPayload { line, trans };
    *state.last_line.lock().await = payload.clone();
    if let Some(window) = app.get_webview_window(LYRICS_WINDOW_LABEL) {
        let _ = window.emit("desktop-lyrics-line", payload);
    }
    Ok(())
}

#[tauri::command(rename_all = "camelCase")]
pub(crate) async fn set_desktop_lyrics_style(
    app: AppHandle,
    state: tauri::State<'_, LyricsState>,
    color: String,
    size: f64,
    font: String,
    font_url: Option<String>,
    align: Option<String>,
    trans_size: Option<f64>,
) -> Result<(), String> {
    let style = LyricsStyle {
        color,
        size: size.clamp(14.0, 96.0),
        font,
        font_url,
        align: match align.as_deref() {
            Some("left") => "left".to_owned(),
            _ => default_align(),
        },
        trans_size: trans_size
            .unwrap_or_else(default_trans_size)
            .clamp(10.0, 48.0),
    };
    *state.style.lock().await = style;
    push_style(&app, &state).await;
    Ok(())
}

/// 选择一个本地字体文件作为桌面歌词字体；复制到应用数据目录后由 asset 协议提供给歌词窗口。
#[tauri::command]
pub(crate) async fn choose_lyrics_font(
    app: AppHandle,
    state: tauri::State<'_, LyricsState>,
) -> Result<Option<String>, String> {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("字体文件", &["ttf", "otf", "woff", "woff2"])
        .pick_file()
    else {
        return Ok(None);
    };
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .ok_or_else(|| "无法识别字体文件类型。".to_owned())?;
    if !matches!(extension.as_str(), "ttf" | "otf" | "woff" | "woff2") {
        return Err("只支持 ttf / otf / woff / woff2 字体文件。".to_owned());
    }
    let dir = font_dir(&app)?;
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("无法创建字体目录 {}：{error}", dir.display()))?;
    let target = dir.join(format!("custom.{extension}"));
    std::fs::copy(&path, &target).map_err(|error| format!("无法复制字体文件：{error}"))?;
    *font_slot()
        .lock()
        .map_err(|_| "字体状态不可用。".to_owned())? = Some(target);
    FONT_VERSION.fetch_add(1, Ordering::Relaxed);
    Ok(font_url(&state))
}
