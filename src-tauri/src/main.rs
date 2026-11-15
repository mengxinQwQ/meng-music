#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod appearance;
mod audio_cache;
mod commands;
mod desktop_lyrics;
mod fav_import;
mod guest_playurl;
mod library;
mod loudness;
mod lyrics;
mod main_window;
mod mini_player;
mod proxy;
mod ranking;
mod resolve;
mod search;
mod shortcuts;
#[allow(dead_code)] // P1 先落地解析/匹配与单测，P2 接入命令后移除。
mod sources;
mod state;
mod storage;
mod taskbar;
mod tray;
mod wbi;
mod window_state;
mod ytdlp_adapter;

use axum::routing::get;
use axum::Router;
use bilibili_music_core::{bilibili_cookie_path, yt_dlp_path};
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tauri::Manager;
use tokio::sync::RwLock;

use appearance::{choose_background_image, load_background_image};
use guest_playurl::GuestPlayurlClient;
use loudness::analyze_track_loudness;
use proxy::{bind_browser_safe_loopback, build_proxy_client, proxy_audio, ProxyState};
use ranking::{RankingClient, RankingTrack};
use resolve::ResolveCoordinator;
use search::SearchClient;
use state::{AppState, StreamSource};

#[cfg(windows)]
fn ensure_webview2_loader() {
    // 单文件分发：把 WebView2Loader.dll 嵌入 exe，启动时释放到本地数据目录并加入 DLL 搜索路径。
    const LOADER: &[u8] = include_bytes!("../resources/WebView2Loader.dll");
    let base = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("bili-music")
        .join("webview2");
    let _ = std::fs::create_dir_all(&base);
    let path = base.join("WebView2Loader.dll");
    let needs_write = match std::fs::read(&path) {
        Ok(bytes) => bytes != LOADER,
        Err(_) => true,
    };
    if needs_write {
        let _ = std::fs::write(&path, LOADER);
    }
    let mut wide: Vec<u16> = base.to_string_lossy().encode_utf16().collect();
    wide.push(0);
    unsafe {
        SetDllDirectoryW(wide.as_ptr());
    }
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetDllDirectoryW(path: *const u16) -> i32;
}

fn main() {
    #[cfg(windows)]
    ensure_webview2_loader();
    let listener = bind_browser_safe_loopback().expect("failed to bind the local audio proxy");
    listener
        .set_nonblocking(true)
        .expect("failed to configure the local audio proxy");
    let port = listener
        .local_addr()
        .expect("failed to read the local audio proxy address")
        .port();

    let proxy = ProxyState {
        client: build_proxy_client().expect("failed to create the audio proxy client"),
        streams: Arc::new(RwLock::new(HashMap::new())),
    };
    let server_proxy = proxy.clone();
    let cookie_path = bilibili_cookie_path();
    let yt_dlp = yt_dlp_path();
    eprintln!(
        "[runtime] cwd={} cookie={} yt-dlp={}",
        std::env::current_dir()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|error| format!("<unavailable: {error}>")),
        cookie_path.display(),
        yt_dlp.display()
    );
    let guest =
        Arc::new(GuestPlayurlClient::new().expect("failed to create the guest playurl client"));
    let search = SearchClient::new(cookie_path, Arc::clone(&guest))
        .expect("failed to create the search client");
    let ranking =
        RankingClient::new(Arc::clone(&guest)).expect("failed to create the ranking client");
    let favorite_import = fav_import::FavoriteImportClient::new(Arc::clone(&guest))
        .expect("failed to create the favorite import client");

    tauri::Builder::default()
        .manage(std::sync::Mutex::new(main_window::ReadyGate::default()))
        .manage(tray::CloseBehavior::default())
        .manage(desktop_lyrics::LyricsState::new(format!(
            "http://127.0.0.1:{port}"
        )))
        .on_window_event(|window, event| {
            if window.label() == mini_player::MINI_WINDOW_LABEL
                && matches!(event, tauri::WindowEvent::CloseRequested { .. })
            {
                if let Err(error) = mini_player::restore_main_window(window.app_handle()) {
                    eprintln!("[mini-player] close recovery failed: {error}");
                }
            }
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    let app = window.app_handle();
                    if app.state::<tray::CloseBehavior>().hides_on_close() {
                        // 关到托盘：只隐藏窗口，音频继续播放；托盘菜单的「退出」才结束进程。
                        api.prevent_close();
                        let _ = window.hide();
                    } else if let Some(lyrics) =
                        app.get_webview_window(desktop_lyrics::LYRICS_WINDOW_LABEL)
                    {
                        // 直接退出时歌词窗口也要关掉，否则它会留在后台让进程无法结束。
                        let _ = lyrics.close();
                    }
                }
            }
        })
        .manage(AppState {
            loudness_busy: Arc::new(AtomicBool::new(false)),
            cache_busy: Arc::new(AtomicBool::new(false)),
            proxy,
            proxy_base_url: format!("http://127.0.0.1:{port}"),
            search,
            ranking,
            favorite_import,
            ranking_cache: Arc::new(RwLock::new(None)),
            guest,
            collection_cache: Arc::new(RwLock::new(None)),
            resolver: Arc::new(ResolveCoordinator::default()),
            stream_source: Arc::new(RwLock::new(StreamSource::Guest)),
            match_queue: Arc::new(crate::sources::throttle::MatchQueue::new()),
        })
        .setup(move |app| {
            window_state::install(app.handle());
            main_window::install_watchdog(app.handle().clone());
            if let Err(error) = tray::install(app.handle()) {
                eprintln!("[tray] install failed: {error}");
            }
            desktop_lyrics::restore_font(app.handle());
            taskbar::install(app);
            shortcuts::install(app);
            tauri::async_runtime::spawn(async move {
                let listener = tokio::net::TcpListener::from_std(listener)
                    .expect("failed to start the local audio proxy listener");
                let router = Router::new()
                    .route("/audio/{token}", get(proxy_audio).head(proxy_audio))
                    .route("/lyrics-font", get(desktop_lyrics::proxy_lyrics_font))
                    .with_state(server_proxy);
                if let Err(error) = axum::serve(listener, router).await {
                    eprintln!("local audio proxy stopped: {error}");
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            main_window::main_window_ready,
            tray::set_close_to_tray,
            fav_import::read_public_favorite_page,
            library::playlists::create_imported_playlist,
            taskbar::set_taskbar_playback_state,
            mini_player::open_mini_player,
            mini_player::mini_player_ready,
            mini_player::exit_mini_player,
            resolve::prepare_audio,
            resolve::probe_track_playable,
            resolve::get_netease_cover,
            resolve::prepare_external_audio,
            resolve::probe_external_audio,
            analyze_track_loudness,
            audio_cache::cache_track_audio,
            audio_cache::get_audio_cache_settings,
            audio_cache::set_audio_cache_settings,
            audio_cache::get_audio_cache_usage,
            audio_cache::clear_audio_cache,
            audio_cache::open_audio_cache_folder,
            library::loudness_store::get_track_loudness,
            library::loudness_store::get_track_loudness_profile,
            library::loudness_store::clear_loudness_data,
            commands::media::get_video_pages,
            commands::media::get_video_meta,
            commands::media::get_collection_page,
            lyrics::get_cached_video_pages,
            lyrics::clear_video_pages_cache,
            resolve::cancel_prepare_audio,
            #[cfg(debug_assertions)]
            resolve::debug_register_local_stream,
            commands::discovery::search_videos,
            commands::discovery::search_netease_tracks,
            commands::discovery::fetch_netease_cover,
            commands::discovery::get_music_ranking,
            commands::external::fetch_external_playlist,
            commands::external::remember_external_matches,
            commands::external::list_external_matches,
            commands::track_offsets::list_track_offsets,
            commands::track_offsets::set_track_offset,
            commands::external::match_external_track,
            commands::runtime::get_stream_source,
            commands::runtime::get_yt_dlp_availability,
            commands::runtime::set_stream_source,
            commands::runtime::open_bilibili_video,
            commands::updates::check_for_update,
            commands::updates::open_update_download,
            choose_background_image,
            load_background_image,
            library::favorites::list_favorites,
            library::collections::toggle_collection_favorite,
            library::collections::add_collection_to_playlist,
            library::collections::add_collection_videos_to_playlist,
            library::collections::update_collection_entry,
            library::collections::remove_collection_entry,
            library::favorites::is_favorite,
            library::favorites::toggle_favorite,
            library::favorites::reorder_favorite,
            library::playlists::list_playlists,
            library::playlists::create_playlist,
            library::playlists::rename_playlist,
            library::playlists::delete_playlist,
            library::playlists::choose_playlist_cover,
            library::playlists::clear_playlist_cover,
            library::playlists::add_to_playlist,
            library::playlists::remove_from_playlist,
            library::playlists::reorder_playlist_item,
            library::playlists::replace_playlist_item,
            library::playlists::merge_playlists,
            library::playlists::merge_playlists_matched,
            library::playlists::reorder_playlist,
            library::history::record_search_history,
            library::history::get_search_history,
            library::history::clear_search_history,
            library::shortcut_config::get_shortcuts,
            library::shortcut_config::set_shortcuts,
            library::history::record_play,
            library::history::get_play_history,
            library::playback_state::get_playback_state,
            library::playback_state::save_playback_state,
            library::playback_state::clear_playback_state,
            library::unavailable::mark_track_unavailable,
            library::unavailable::clear_track_unavailable,
            library::unavailable::list_unavailable_tracks,
            library::disabled_pages::list_disabled_pages,
            library::disabled_pages::set_page_disabled,
            library::disabled_pages::clear_disabled_pages,
            library::unavailable::purge_unavailable_tracks,
            lyrics::get_lyrics_by_id,
            lyrics::search_lyrics_songs,
            lyrics::prefetch_lyrics,
            desktop_lyrics::set_desktop_lyrics_visible,
            desktop_lyrics::set_desktop_lyrics_locked,
            desktop_lyrics::update_desktop_lyrics,
            desktop_lyrics::set_desktop_lyrics_style,
            desktop_lyrics::desktop_lyrics_ready,
            desktop_lyrics::choose_lyrics_font,
            desktop_lyrics::get_lyrics_font_data,
            desktop_lyrics::get_lyrics_font_path,
            desktop_lyrics::get_lyrics_font_bytes,
            desktop_lyrics::restart_desktop_lyrics,
            lyrics::clear_lyrics_cache,
            lyrics::get_lyrics_offset,
            lyrics::set_lyrics_offset,
            commands::media::resolve_lyrics,
            lyrics::get_lyrics_binding,
            lyrics::set_lyrics_binding,
            lyrics::clear_lyrics_binding,
            library::backup::export_data,
            library::backup::import_data
        ])
        .run(tauri::generate_context!())
        .expect("failed to run Tauri application");
}

#[cfg(test)]
pub(crate) mod tests {
    // Test-only Rust lexical scan: blank comments without changing byte offsets or newlines.
    pub(crate) fn without_rust_comments(source: &str) -> String {
        let bytes = source.as_bytes();
        let mut output = bytes.to_vec();
        let mut i = 0;
        while i < bytes.len() {
            let start = i;
            if bytes[i..].starts_with(b"//") {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            } else if bytes[i..].starts_with(b"/*") {
                let mut depth = 1;
                i += 2;
                while i < bytes.len() && depth > 0 {
                    if bytes[i..].starts_with(b"/*") {
                        depth += 1;
                        i += 2;
                    } else if bytes[i..].starts_with(b"*/") {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
            } else {
                if bytes[i] == b'r' {
                    let mut quote = i + 1;
                    while bytes.get(quote) == Some(&b'#') {
                        quote += 1;
                    }
                    if bytes.get(quote) == Some(&b'"') {
                        let hashes = quote - i - 1;
                        i = quote + 1;
                        while i < bytes.len() {
                            if bytes[i] == b'"'
                                && bytes.get(i + 1..i + 1 + hashes)
                                    == Some(&bytes[start + 1..quote])
                            {
                                i += 1 + hashes;
                                break;
                            }
                            i += 1;
                        }
                        continue;
                    }
                }
                // An apostrophe starts a char only if followed by an escape or one
                // Unicode scalar and a closing quote; otherwise it is a lifetime.
                let is_char = bytes[i] == b'\''
                    && (bytes.get(i + 1) == Some(&b'\\')
                        || source
                            .get(i + 1..)
                            .and_then(|tail| tail.chars().next())
                            .is_some_and(|c| bytes.get(i + 1 + c.len_utf8()) == Some(&b'\'')));
                if bytes[i] == b'"' || is_char {
                    let quote = bytes[i];
                    i += 1;
                    while i < bytes.len() {
                        if bytes[i] == b'\\' {
                            i = (i + 2).min(bytes.len());
                        } else if bytes[i] == quote {
                            i += 1;
                            break;
                        } else {
                            i += 1;
                        }
                    }
                } else {
                    i += 1;
                }
                continue;
            }
            for byte in &mut output[start..i] {
                if *byte != b'\n' && *byte != b'\r' {
                    *byte = b' ';
                }
            }
        }
        String::from_utf8(output).unwrap()
    }

    #[test]
    fn comment_scan_preserves_literals_lifetimes_and_newlines() {
        let source = r###"// real comment "keyword"
let a = "https://example.com";
let b = "/* not comment */";
let c = r#"// not comment"#;
let e = r"/* raw */";
let f = r##"// raw with " and #"##;
/* outer /* inner */ outer */
fn f<'a>(x: &'a str) -> char { '"' }
let d = '\'';
let escaped = "\"// still a string";
let unicode = '中'; // 中文 comment
"###;
        let clean = without_rust_comments(source);
        assert_eq!(source.len(), clean.len());
        assert_eq!(
            source
                .match_indices('\n')
                .map(|(i, _)| i)
                .collect::<Vec<_>>(),
            clean
                .match_indices('\n')
                .map(|(i, _)| i)
                .collect::<Vec<_>>()
        );
        for comment in ["keyword", "outer", "inner", "中文 comment"] {
            assert!(!clean.contains(comment), "{comment}");
        }
        for line in source
            .lines()
            .filter(|line| line.starts_with("let ") || line.starts_with("fn "))
        {
            let code = line.split("; // 中文 comment").next().unwrap();
            assert!(clean.contains(code), "{code}");
        }
        assert_eq!(
            without_rust_comments("a/* x\r\ny */b//z\r\n"),
            "a    \r\n    b   \r\n"
        );
    }

    #[test]
    fn playback_error_keywords_remain_in_rust_sources() {
        let entries: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../../tests/playback-error-contract.json")).unwrap();
        for entry in entries {
            let Some(path) = entry["rustSource"].as_str() else {
                continue;
            };
            let source = match path {
                "src/lib.rs" => include_str!("../../src/lib.rs"),
                "src-tauri/src/guest_playurl.rs" => include_str!("guest_playurl.rs"),
                other => panic!("unexpected Rust source: {other}"),
            };
            let source = without_rust_comments(source);
            let keyword = entry["keyword"].as_str().unwrap();
            if let Some(template) = entry["rustTemplate"].as_str() {
                assert!(
                    source.contains(template),
                    "{path} no longer contains {template:?}"
                );
                let sample = entry["sampleError"].as_str().unwrap();
                let mut segments = template.split("{}");
                let first = segments.next().unwrap();
                let mut rest = sample
                    .strip_prefix(first)
                    .expect("sample must start with template prefix");
                for segment in segments {
                    let position = rest
                        .find(segment)
                        .expect("sample must contain template segments in order");
                    rest = &rest[position + segment.len()..];
                }
                assert!(
                    sample.contains(keyword),
                    "{sample:?} does not contain {keyword:?}"
                );
            } else {
                assert!(
                    source.contains(keyword),
                    "{path} no longer contains {keyword:?}"
                );
            }
        }
    }
}

#[cfg(test)]
mod contract_tests;
