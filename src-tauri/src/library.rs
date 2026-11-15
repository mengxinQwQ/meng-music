pub(crate) mod backup;
pub(crate) mod collections;
pub(crate) mod disabled_pages;
pub(crate) mod entries;
pub(crate) mod favorites;
pub(crate) mod history;
pub(crate) mod loudness_store;
pub(crate) mod playback_state;
pub(crate) mod playlists;
pub(crate) mod shortcut_config;
pub(crate) mod unavailable;

pub(crate) use favorites::list_favorites;
pub(crate) use playlists::list_playlists;
pub(crate) use shortcut_config::get_shortcuts;

pub(crate) use history::{get_play_history, get_search_history};
pub(crate) use loudness_store::{
    get_track_loudness, get_track_loudness_profile, save_track_loudness,
};

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const VERSION: u32 = 1;
const FAVORITES_FILE: &str = "favorites.json";
const PLAYLISTS_FILE: &str = "playlists.json";
const SEARCH_HISTORY_FILE: &str = "search-history.json";
const PLAY_HISTORY_FILE: &str = "play-history.json";
const PLAYBACK_STATE_FILE: &str = "playback-state.json";
const UNAVAILABLE_TRACKS_FILE: &str = "unavailable-tracks.json";
const DISABLED_PAGES_FILE: &str = "disabled-pages.json";
const SHORTCUTS_FILE: &str = "shortcuts.json";
const LOUDNESS_FILE: &str = "loudness.json";
#[cfg(not(debug_assertions))]
const DATA_SUBDIR: &str = "data";
#[cfg(not(debug_assertions))]
// 规范数据目录名：与启动器、字体、窗口状态保持一致，避免再多出 bili-music 目录。
const APP_DATA_DIR: &str = "meng_music";
#[cfg(debug_assertions)]
const DEV_LIBRARY_DIR: &str = ".local-data";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackSnapshot {
    pub bvid: String,
    pub title: String,
    pub uploader: String,
    pub thumbnail_url: String,
    pub duration_seconds: u64,
    pub added_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackSnapshotInput {
    pub bvid: String,
    pub title: String,
    pub uploader: String,
    pub thumbnail_url: String,
    #[serde(deserialize_with = "deserialize_input_duration_seconds")]
    pub duration_seconds: u64,
}

fn deserialize_input_duration_seconds<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct DurationVisitor;

    impl<'de> serde::de::Visitor<'de> for DurationVisitor {
        type Value = u64;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a finite nonnegative duration representable as u64")
        }

        fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<u64, E> {
            Ok(value)
        }

        fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<u64, E> {
            u64::try_from(value)
                .map_err(|_| E::invalid_value(serde::de::Unexpected::Signed(value), &self))
        }

        fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<u64, E> {
            if !value.is_finite() || value < 0.0 {
                return Err(E::invalid_value(serde::de::Unexpected::Float(value), &self));
            }
            let rounded = value.round();
            // u64::MAX rounds up to 2^64 as f64. Compare against the exclusive
            // upper bound; integers never go through this floating-point path.
            if rounded >= 18446744073709551616.0 {
                return Err(E::invalid_value(serde::de::Unexpected::Float(value), &self));
            }
            Ok(rounded as u64)
        }
    }

    deserializer.deserialize_any(DurationVisitor)
}

pub(crate) fn read_json_or_default<T>(
    guard: &crate::storage::StorageGuard,
    path: &Path,
) -> Result<T, String>
where
    T: for<'de> Deserialize<'de> + Default + Versioned,
{
    crate::storage::read_json_or_default(guard, path)
}

pub(crate) fn validate_json_bytes<T>(file_name: &str, bytes: &[u8]) -> Result<(), String>
where
    T: for<'de> Deserialize<'de> + Versioned,
{
    let parsed: T = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    parsed.ensure_supported_version(Path::new(file_name))
}

pub(crate) trait Versioned {
    fn version(&self) -> u32;

    fn ensure_supported_version(&self, path: &Path) -> Result<(), String> {
        if self.version() == VERSION {
            Ok(())
        } else {
            Err(format!(
                "{} 的数据版本 {} 暂不支持。",
                path.display(),
                self.version()
            ))
        }
    }
}

pub(super) fn atomic_temp_path(target: &Path) -> PathBuf {
    target.with_extension(format!("json.tmp-{}-{}", std::process::id(), now_millis()))
}

pub(super) fn atomic_backup_path(target: &Path) -> PathBuf {
    target.with_extension(format!("json.bak-{}-{}", std::process::id(), now_millis()))
}

pub(crate) fn write_json_atomic<T: Serialize>(
    guard: &crate::storage::StorageGuard,
    target: &Path,
    value: &T,
) -> Result<(), String> {
    crate::storage::write_json_atomic(guard, target, value)
}

pub(crate) fn snapshot_from_input(input: TrackSnapshotInput) -> Result<TrackSnapshot, String> {
    Ok(TrackSnapshot {
        bvid: normalize_bvid(&input.bvid)?,
        title: clean_text(&input.title, "未命名视频"),
        uploader: clean_text(&input.uploader, "未知 UP 主"),
        thumbnail_url: input.thumbnail_url.trim().to_owned(),
        duration_seconds: input.duration_seconds,
        added_at: now_string(),
    })
}

pub(crate) fn external_matches_path(
    guard: &crate::storage::StorageGuard,
) -> Result<PathBuf, String> {
    library_file_path(guard, "external-matches.json")
}

/// 单曲播放区间（跳过片头/片尾）。
pub(crate) fn track_offsets_path(guard: &crate::storage::StorageGuard) -> Result<PathBuf, String> {
    library_file_path(guard, "track-offsets.json")
}
fn normalize_bvid(value: &str) -> Result<String, String> {
    let value = value.trim();
    // 外部音源使用合成 ID（netease:<songId> / qq:<songId>），与 B站条目共用资料库结构。
    if let Some((prefix, rest)) = value.split_once(':') {
        if matches!(prefix, "netease" | "qq")
            && !rest.is_empty()
            && rest.len() <= 32
            && rest.bytes().all(|byte| byte.is_ascii_alphanumeric())
        {
            return Ok(value.to_owned());
        }
    }
    if value.len() == 12
        && value.starts_with("BV")
        && value[2..].bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        Ok(value.to_owned())
    } else {
        Err(format!("无效的 BV 号：{value}"))
    }
}

fn normalize_playlist_name(value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("歌单名不能为空。".to_owned());
    }
    if value.chars().count() > 40 {
        return Err("歌单名不能超过 40 个字符。".to_owned());
    }
    Ok(value.to_owned())
}

fn clean_text(value: &str, fallback: &str) -> String {
    let value = value.trim();
    if value.is_empty() {
        fallback.to_owned()
    } else {
        value.to_owned()
    }
}

fn library_file_path(
    guard: &crate::storage::StorageGuard,
    file_name: &str,
) -> Result<PathBuf, String> {
    let root = library_root()?;
    let target = root.join(file_name);
    migrate_legacy_file(guard, file_name, &target)?;
    Ok(target)
}

pub(crate) fn library_root() -> Result<PathBuf, String> {
    #[cfg(test)]
    if let Some(root) = crate::storage::test_root() {
        return Ok(root);
    }
    // 单文件启动器把数据目录固定在启动器所在文件夹，保证便携。
    if let Some(root) = std::env::var_os("MENG_MUSIC_DATA_DIR") {
        if !root.is_empty() {
            return Ok(PathBuf::from(root));
        }
    }
    #[cfg(debug_assertions)]
    {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let project_root = manifest_dir
            .parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| "无法从 CARGO_MANIFEST_DIR 定位项目根目录。".to_owned())?;
        return Ok(project_root.join(DEV_LIBRARY_DIR));
    }

    #[cfg(not(debug_assertions))]
    {
        // 数据目录固定在 ProgramData/meng_music：换文件夹、换启动方式（任务栏固定等）都读同一份。
        if let Some(program_data) = std::env::var_os("PROGRAMDATA") {
            let base = PathBuf::from(&program_data);
            let canonical = base.join(APP_DATA_DIR);
            if std::fs::create_dir_all(&canonical).is_ok() {
                // 历史数据可能在 bili-music 目录、%APPDATA%，或被备份成 .bak：
                // 按「歌单数量 → 条目数量 → 修改时间」挑数据最全的一份合并进规范目录，
                // 绝不能用一份空文件覆盖掉更全的数据。
                let mut candidates = vec![
                    canonical.join("playlists.json"),
                    canonical.join("playlists.json.bak"),
                    base.join("bili-music").join("playlists.json"),
                ];
                if let Ok(appdata) = bilibili_music_core::user_data_base() {
                    candidates.push(appdata.join(APP_DATA_DIR).join("playlists.json"));
                    candidates.push(appdata.join("bili-music").join("playlists.json"));
                }
                let score = |path: &Path| -> Option<(u64, u64, std::time::SystemTime)> {
                    let bytes = std::fs::read(path).ok()?;
                    let parsed: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
                    let playlists = parsed.get("playlists")?.as_array()?;
                    let items: u64 = playlists
                        .iter()
                        .map(|playlist| {
                            playlist
                                .get("items")
                                .and_then(serde_json::Value::as_array)
                                .map(|items| items.len() as u64)
                                .unwrap_or(0)
                        })
                        .sum();
                    let time = std::fs::metadata(path)
                        .and_then(|meta| meta.modified())
                        .unwrap_or(std::time::UNIX_EPOCH);
                    Some((playlists.len() as u64, items, time))
                };
                let best = candidates
                    .iter()
                    .filter_map(|path| score(path).map(|value| (value, path.clone())))
                    .max_by_key(|(value, _)| *value);
                if let Some((source_score, source)) = best {
                    let canonical_path = canonical.join("playlists.json");
                    let current = score(&canonical_path);
                    let better = current.map(|value| source_score > value).unwrap_or(true);
                    if better && source != canonical_path {
                        // 源本身就是备份时不能再拿当前文件覆盖它，否则会抹掉唯一的好数据。
                        if canonical_path.is_file()
                            && source != canonical.join("playlists.json.bak")
                        {
                            let _ = std::fs::copy(
                                &canonical_path,
                                canonical.join("playlists.json.bak"),
                            );
                        }
                        let _ = std::fs::copy(&source, &canonical_path);
                        if let Some(parent) = source.parent() {
                            if let Ok(entries) = std::fs::read_dir(parent) {
                                for entry in entries.flatten() {
                                    let path = entry.path();
                                    if path.is_dir() {
                                        let _ = std::fs::create_dir_all(
                                            canonical.join(entry.file_name()),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
                // 收藏同样可能被空文件覆盖：按 items 条数挑最全的一份恢复。
                let mut favorite_candidates = vec![
                    canonical.join("favorites.json"),
                    canonical.join("favorites.json.bak"),
                    base.join("bili-music").join("favorites.json"),
                ];
                if let Ok(appdata) = bilibili_music_core::user_data_base() {
                    favorite_candidates.push(appdata.join(APP_DATA_DIR).join("favorites.json"));
                    favorite_candidates.push(appdata.join("bili-music").join("favorites.json"));
                }
                let count_items = |path: &Path| -> Option<(u64, std::time::SystemTime)> {
                    let bytes = std::fs::read(path).ok()?;
                    let parsed: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
                    let items = parsed
                        .get("items")
                        .and_then(serde_json::Value::as_array)
                        .map(|items| items.len() as u64)
                        .unwrap_or(0);
                    let time = std::fs::metadata(path)
                        .and_then(|meta| meta.modified())
                        .unwrap_or(std::time::UNIX_EPOCH);
                    Some((items, time))
                };
                let best_favorites = favorite_candidates
                    .iter()
                    .filter_map(|path| count_items(path).map(|value| (value, path.clone())))
                    .max_by_key(|(value, _)| *value);
                if let Some((source_score, source)) = best_favorites {
                    let canonical_favorites = canonical.join("favorites.json");
                    let current = count_items(&canonical_favorites);
                    if current.map(|value| source_score > value).unwrap_or(true)
                        && source != canonical_favorites
                        && source != canonical.join("favorites.json.bak")
                    {
                        if canonical_favorites.is_file() {
                            let _ = std::fs::copy(
                                &canonical_favorites,
                                canonical.join("favorites.json.bak"),
                            );
                        }
                        let _ = std::fs::copy(&source, &canonical_favorites);
                    }
                }
                return Ok(canonical);
            }
        }
        Ok(bilibili_music_core::user_data_base()?.join(APP_DATA_DIR))
    }
}

fn migrate_legacy_file(
    guard: &crate::storage::StorageGuard,
    file_name: &str,
    target: &Path,
) -> Result<(), String> {
    #[cfg(debug_assertions)]
    {
        if target.exists() {
            return Ok(());
        }
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let project_root = manifest_dir
            .parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| "无法从 CARGO_MANIFEST_DIR 定位项目根目录。".to_owned())?;
        let legacy = project_root.join(file_name);
        if !legacy.exists() {
            return Ok(());
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("无法创建资料库目录 {}：{error}", parent.display()))?;
        }
        crate::storage::rename(guard, &legacy, target).map_err(|error| {
            format!(
                "无法迁移旧资料库 {} 到 {}：{error}",
                legacy.display(),
                target.display()
            )
        })?;
    }
    #[cfg(not(debug_assertions))]
    {
        if target.exists() {
            return Ok(());
        }
        let exe =
            std::env::current_exe().map_err(|error| format!("无法定位当前 exe 路径：{error}"))?;
        let exe_parent = exe
            .parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| "无法定位 exe 所在目录。".to_owned())?;
        migrate_legacy_file_at(guard, file_name, target, &exe_parent)?;
    }
    let _ = (file_name, target);
    Ok(())
}

#[cfg(not(debug_assertions))]
fn migrate_legacy_file_at(
    guard: &crate::storage::StorageGuard,
    file_name: &str,
    target: &Path,
    exe_parent: &Path,
) -> Result<(), String> {
    {
        let legacy_data_dir = exe_parent.join(DATA_SUBDIR);
        let legacy = [legacy_data_dir.join(file_name), exe_parent.join(file_name)]
            .into_iter()
            .find(|path| path.exists());
        let Some(legacy) = legacy else {
            return Ok(());
        };
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("无法创建资料库目录 {}：{error}", parent.display()))?;
        }
        crate::storage::rename(guard, &legacy, target).map_err(|error| {
            format!(
                "无法迁移旧资料库 {} 到 {}：{error}",
                legacy.display(),
                target.display()
            )
        })?;
        if legacy_data_dir.exists()
            && legacy_data_dir
                .read_dir()
                .map_err(|error| {
                    format!(
                        "无法读取旧资料库目录 {}：{error}",
                        legacy_data_dir.display()
                    )
                })?
                .next()
                .is_none()
        {
            fs::remove_dir(&legacy_data_dir).map_err(|error| {
                format!(
                    "无法删除空旧资料库目录 {}：{error}",
                    legacy_data_dir.display()
                )
            })?;
        }
    }
    Ok(())
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

pub(crate) fn now_string() -> String {
    now_millis().to_string()
}

#[cfg(test)]
mod tests {
    use super::{normalize_bvid, normalize_playlist_name};

    #[test]
    fn library_root_matches_expected_path_without_creating_it() {
        #[cfg(debug_assertions)]
        let expected = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join(".local-data");
        #[cfg(not(debug_assertions))]
        let expected = bilibili_music_core::user_data_base()
            .unwrap()
            .join("bili-music");
        let existed = expected.exists();
        assert_eq!(super::library_root().unwrap(), expected);
        assert_eq!(expected.exists(), existed);
    }

    #[test]
    fn existing_migration_target_short_circuits_without_exe_or_project_access() {
        let target = super::test_support::test_path();
        std::fs::write(&target, b"existing").unwrap();
        assert!(target.exists());
        super::migrate_legacy_file(
            &crate::storage::lock_storage().unwrap(),
            super::FAVORITES_FILE,
            &target,
        )
        .unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"existing");
        std::fs::remove_file(target).unwrap();
    }

    #[cfg(not(debug_assertions))]
    #[test]
    fn release_migration_prefers_data_and_removes_empty_directory() {
        let root = super::test_support::test_path();
        let exe = root.join("exe");
        let data = exe.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join(super::FAVORITES_FILE), b"data").unwrap();
        std::fs::write(exe.join(super::FAVORITES_FILE), b"exe").unwrap();
        let target = root.join("destination").join(super::FAVORITES_FILE);
        super::migrate_legacy_file_at(
            &crate::storage::lock_storage().unwrap(),
            super::FAVORITES_FILE,
            &target,
            &exe,
        )
        .unwrap();
        assert_eq!(std::fs::read(target).unwrap(), b"data");
        assert_eq!(
            std::fs::read(exe.join(super::FAVORITES_FILE)).unwrap(),
            b"exe"
        );
        assert!(!data.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(not(debug_assertions))]
    #[test]
    fn release_migration_keeps_nonempty_directory() {
        let root = super::test_support::test_path();
        let exe = root.join("exe");
        let data = exe.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join(super::FAVORITES_FILE), b"data").unwrap();
        std::fs::write(data.join("unrelated.json"), b"keep").unwrap();
        let target = root.join("destination").join(super::FAVORITES_FILE);
        super::migrate_legacy_file_at(
            &crate::storage::lock_storage().unwrap(),
            super::FAVORITES_FILE,
            &target,
            &exe,
        )
        .unwrap();
        assert_eq!(std::fs::read(target).unwrap(), b"data");
        assert_eq!(std::fs::read(data.join("unrelated.json")).unwrap(), b"keep");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(not(debug_assertions))]
    #[test]
    fn release_migration_falls_back_to_exe_directory() {
        let root = super::test_support::test_path();
        let exe = root.join("exe");
        std::fs::create_dir_all(&exe).unwrap();
        std::fs::write(exe.join(super::FAVORITES_FILE), b"exe").unwrap();
        let target = root.join("destination").join(super::FAVORITES_FILE);
        super::migrate_legacy_file_at(
            &crate::storage::lock_storage().unwrap(),
            super::FAVORITES_FILE,
            &target,
            &exe,
        )
        .unwrap();
        assert_eq!(std::fs::read(target).unwrap(), b"exe");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn validates_bvid_shape() {
        assert!(normalize_bvid("BV1rW4y1Q7o7").is_ok());
        assert!(normalize_bvid("av123").is_err());
    }

    #[test]
    fn validates_playlist_name() {
        assert_eq!(normalize_playlist_name("  晚风  ").unwrap(), "晚风");
        assert!(normalize_playlist_name(" ").is_err());
    }
}

#[cfg(test)]
pub(super) mod test_support {
    use super::TrackSnapshot;
    use std::path::PathBuf;
    use uuid::Uuid;

    pub(super) fn test_path() -> PathBuf {
        std::env::temp_dir().join(format!("bili-music-playback-{}.json", Uuid::new_v4()))
    }

    pub(super) fn track(title: &str) -> TrackSnapshot {
        TrackSnapshot {
            bvid: "BV1rW4y1Q7o7".to_owned(),
            title: title.to_owned(),
            uploader: "UP".to_owned(),
            thumbnail_url: "https://example.com/cover.jpg".to_owned(),
            duration_seconds: 120,
            added_at: "1".to_owned(),
        }
    }
}

#[cfg(test)]
mod normalize_bvid_tests {
    use super::normalize_bvid;

    #[test]
    fn accepts_bilibili_and_external_ids() {
        assert_eq!(normalize_bvid("BV1rW4y1Q7o7").unwrap(), "BV1rW4y1Q7o7");
        for id in ["netease:3441338337", "qq:003OUlho2HcRHC", "netease:1"] {
            assert_eq!(normalize_bvid(id).unwrap(), id);
        }
    }

    #[test]
    fn rejects_malformed_ids() {
        for id in [
            "",
            "av123",
            "netease:",
            "spotify:123",
            "netease:12 3",
            "BV123",
        ] {
            assert!(normalize_bvid(id).is_err(), "{id}");
        }
    }
}
