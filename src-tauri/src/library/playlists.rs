use super::entries::{
    backup_before_v2, decode_entries, entries_json, entries_version, LibraryEntry,
};
use super::{
    library_file_path, normalize_bvid, normalize_playlist_name, now_millis, now_string,
    read_json_or_default, snapshot_from_input, TrackSnapshot, TrackSnapshotInput, Versioned,
    PLAYLISTS_FILE, VERSION,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub items: Vec<LibraryEntry>,
    /// 自定义封面（JPEG data URL）。旧数据没有该字段时为 None。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(try_from = "PlaylistsWire")]
pub(super) struct PlaylistsFile {
    pub(super) version: u32,
    pub(super) playlists: Vec<Playlist>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlaylistWire {
    id: String,
    name: String,
    created_at: String,
    #[serde(default)]
    cover: Option<String>,
    items: Vec<serde_json::Value>,
}
#[derive(Deserialize)]
struct PlaylistsWire {
    version: u32,
    playlists: Vec<PlaylistWire>,
}
impl TryFrom<PlaylistsWire> for PlaylistsFile {
    type Error = String;
    fn try_from(wire: PlaylistsWire) -> Result<Self, String> {
        let playlists = wire
            .playlists
            .into_iter()
            .map(|playlist| {
                Ok(Playlist {
                    id: playlist.id,
                    name: playlist.name,
                    created_at: playlist.created_at,
                    items: decode_entries(wire.version, playlist.items)?,
                    cover: playlist.cover,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Self {
            version: wire.version,
            playlists,
        })
    }
}
impl Serialize for PlaylistsFile {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let version = if self
            .playlists
            .iter()
            .any(|p| entries_version(&p.items) == 2)
        {
            2
        } else {
            1
        };
        let playlists = self.playlists.iter().map(|playlist| {
            let items = entries_json(&playlist.items, version)?;
            let mut value = serde_json::json!({"id":playlist.id,"name":playlist.name,"createdAt":playlist.created_at,"items":items});
            if let Some(cover) = &playlist.cover {
                value["cover"] = serde_json::json!(cover);
            }
            Ok(value)
        }).collect::<Result<Vec<serde_json::Value>, serde_json::Error>>().map_err(serde::ser::Error::custom)?;
        serde_json::json!({"version":version,"playlists":playlists}).serialize(serializer)
    }
}
pub(super) fn write_playlists(
    guard: &crate::storage::StorageGuard,
    path: &Path,
    file: &PlaylistsFile,
) -> Result<(), String> {
    let bytes = serde_json::to_vec(file).map_err(|_| "无法编码歌单资料库。")?;
    validate_import_json("playlists.json", &bytes)?;
    if file
        .playlists
        .iter()
        .any(|p| entries_version(&p.items) == 2)
    {
        backup_before_v2(guard, path)?;
    }
    super::write_json_atomic(guard, path, file)
}

impl Default for PlaylistsFile {
    fn default() -> Self {
        Self {
            version: VERSION,
            playlists: Vec::new(),
        }
    }
}

#[tauri::command]
pub fn reorder_playlist(from_index: usize, to_index: usize) -> Result<Vec<Playlist>, String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    reorder_playlist_at(guard, &playlists_path(guard)?, from_index, to_index)
}

fn reorder_playlist_at(
    guard: &crate::storage::StorageGuard,
    path: &Path,
    from_index: usize,
    to_index: usize,
) -> Result<Vec<Playlist>, String> {
    let mut file: PlaylistsFile = read_json_or_default(guard, path)?;
    if from_index >= file.playlists.len() || to_index >= file.playlists.len() {
        return Err("歌单下标越界。".to_owned());
    }
    if from_index == to_index {
        return Ok(file.playlists);
    }
    let playlist = file.playlists.remove(from_index);
    file.playlists.insert(to_index, playlist);
    write_playlists(guard, path, &file)?;
    Ok(file.playlists)
}

#[tauri::command]
pub fn list_playlists() -> Result<Vec<Playlist>, String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    Ok(read_playlists(guard)?.playlists)
}

#[tauri::command]
pub fn create_playlist(name: String) -> Result<Vec<Playlist>, String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    let mut file = read_playlists(guard)?;
    let name = normalize_playlist_name(&name)?;
    let now = now_string();
    file.playlists.push(Playlist {
        id: format!("{}-{}", now_millis(), Uuid::new_v4().simple()),
        name,
        created_at: now,
        items: Vec::new(),
        cover: None,
    });
    write_playlists(guard, &playlists_path(guard)?, &file)?;
    Ok(file.playlists)
}

#[tauri::command]
pub fn rename_playlist(id: String, name: String) -> Result<Vec<Playlist>, String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    let mut file = read_playlists(guard)?;
    let name = normalize_playlist_name(&name)?;
    let playlist = find_playlist_mut(&mut file, &id)?;
    playlist.name = name;
    write_playlists(guard, &playlists_path(guard)?, &file)?;
    Ok(file.playlists)
}

#[tauri::command]
pub fn delete_playlist(id: String) -> Result<Vec<Playlist>, String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    let mut file = read_playlists(guard)?;
    let original_len = file.playlists.len();
    file.playlists.retain(|playlist| playlist.id != id);
    if file.playlists.len() == original_len {
        return Err("歌单不存在。".to_owned());
    }
    write_playlists(guard, &playlists_path(guard)?, &file)?;
    Ok(file.playlists)
}

/// 打开系统文件选择器，把用户选中的图片压缩后存为该歌单的封面。
#[tauri::command]
pub async fn choose_playlist_cover(id: String) -> Result<Option<Vec<Playlist>>, String> {
    let path = tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .set_title("选择歌单封面")
            .add_filter("图片", &["jpg", "jpeg", "png", "webp", "bmp"])
            .pick_file()
    })
    .await
    .map_err(|error| format!("封面选择器启动失败：{error}"))?;
    let Some(path) = path else {
        return Ok(None);
    };
    let data_url = tauri::async_runtime::spawn_blocking(move || encode_playlist_cover(&path))
        .await
        .map_err(|error| format!("封面处理任务失败：{error}"))??;

    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    let mut file = read_playlists(guard)?;
    find_playlist_mut(&mut file, &id)?.cover = Some(data_url);
    write_playlists(guard, &playlists_path(guard)?, &file)?;
    Ok(Some(file.playlists))
}

/// 清除歌单的自定义封面，回到默认的曲目拼图。
#[tauri::command]
pub fn clear_playlist_cover(id: String) -> Result<Vec<Playlist>, String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    let mut file = read_playlists(guard)?;
    find_playlist_mut(&mut file, &id)?.cover = None;
    write_playlists(guard, &playlists_path(guard)?, &file)?;
    Ok(file.playlists)
}

fn encode_playlist_cover(path: &Path) -> Result<String, String> {
    const MAX_SOURCE_BYTES: u64 = 50 * 1024 * 1024;
    let size = std::fs::metadata(path)
        .map_err(|_| "无法读取所选图片的信息。".to_owned())?
        .len();
    if size > MAX_SOURCE_BYTES {
        return Err("图片文件过大（上限 50 MB）。".to_owned());
    }
    let bytes = std::fs::read(path).map_err(|_| "无法读取所选图片。".to_owned())?;
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| format!("无法识别图片格式：{error}"))?;
    let image = reader
        .decode()
        .map_err(|error| format!("封面图片解码失败：{error}"))?;
    let image = image.resize(640, 640, image::imageops::FilterType::Triangle);
    let rgb = image.to_rgb8();
    let (width, height) = rgb.dimensions();
    let mut encoded = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut encoded, 86)
        .encode(&rgb, width, height, image::ExtendedColorType::Rgb8)
        .map_err(|error| format!("封面图片压缩失败：{error}"))?;
    Ok(format!(
        "data:image/jpeg;base64,{}",
        base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &encoded)
    ))
}

#[tauri::command]
pub fn add_to_playlist(id: String, track: TrackSnapshotInput) -> Result<Vec<Playlist>, String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    add_to_playlist_at(guard, &playlists_path(guard)?, id, track)
}

fn add_to_playlist_at(
    guard: &crate::storage::StorageGuard,
    path: &Path,
    id: String,
    track: TrackSnapshotInput,
) -> Result<Vec<Playlist>, String> {
    let mut file = read_json_or_default(guard, path)?;
    let snapshot = snapshot_from_input(track)?;
    let playlist = find_playlist_mut(&mut file, &id)?;
    if playlist
        .items
        .iter()
        .any(|item| item.is_video(&snapshot.bvid))
    {
        return Err(format!("歌曲已在歌单“{}”中。", playlist.name));
    }
    // 新加入的歌曲放在歌单最前面，最近加入的排在第一位。
    playlist.items.insert(0, snapshot.into());
    write_playlists(guard, path, &file)?;
    Ok(file.playlists)
}

#[tauri::command]
pub fn remove_from_playlist(id: String, bvid: String) -> Result<Vec<Playlist>, String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    let mut file = read_playlists(guard)?;
    let bvid = normalize_bvid(&bvid)?;
    let playlist = find_playlist_mut(&mut file, &id)?;
    let original_len = playlist.items.len();
    playlist.items.retain(|item| !item.is_video(&bvid));
    if playlist.items.len() == original_len {
        return Err("歌曲不在这个歌单中。".to_owned());
    }
    write_playlists(guard, &playlists_path(guard)?, &file)?;
    Ok(file.playlists)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistMergeResult {
    pub playlists: Vec<Playlist>,
    pub added: usize,
    pub duplicates: usize,
}

/// 带匹配的合并结果：额外返回被插到最前面的条目，供「检查匹配结果」清单使用。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchedMergeResult {
    pub playlists: Vec<Playlist>,
    pub added: usize,
    pub duplicates: usize,
    pub added_items: Vec<LibraryEntry>,
}

fn split_external_id(bvid: &str) -> Option<(&str, &str)> {
    let (source, song_id) = bvid.split_once(':')?;
    matches!(source, "netease" | "qq").then_some((source, song_id))
}

fn merge_entry_key(entry: &LibraryEntry) -> String {
    match entry {
        LibraryEntry::Video { video, .. } => format!("v:{}", video.bvid.to_ascii_lowercase()),
        LibraryEntry::Collection { collection, .. } => format!("c:{}", collection.collection_id),
    }
}

/// 合并时判断「是不是同一首歌」用的打分：保守阈值，宁可留重复也不误删。
const MERGE_MATCH_THRESHOLD: f64 = 0.62;

/// 合并去重时，歌名必须真的对得上才算「同一首」（比打分自带的 0.25 门槛更严）。
const MERGE_TITLE_THRESHOLD: f64 = 0.45;

fn score_against_target(
    candidates: &[crate::sources::matching::Candidate],
    title: &str,
    artists: &[String],
    duration_seconds: u64,
) -> Option<String> {
    // 先按时长 + 歌名两道硬门槛过滤，避免大歌单做无谓计算，也避免不同歌被误判重复。
    let near: Vec<_> = candidates
        .iter()
        .filter(|candidate| {
            candidate.duration_seconds.abs_diff(duration_seconds)
                <= crate::sources::matching::DURATION_TOLERANCE_SECONDS
        })
        .filter(|candidate| {
            crate::sources::matching::title_similarity(&candidate.title, title)
                >= MERGE_TITLE_THRESHOLD
        })
        .cloned()
        .collect();
    if near.is_empty() {
        return None;
    }
    crate::sources::matching::pick_best(&near, title, artists, duration_seconds)
        .filter(|choice| choice.confidence >= MERGE_MATCH_THRESHOLD)
        .map(|choice| choice.bvid)
}

/// 网易云 / QQ 合成条目（bvid 形如 `netease:123`）。
fn is_netease_entry(entry: &LibraryEntry) -> bool {
    matches!(entry, LibraryEntry::Video { video, .. } if video.bvid.starts_with("netease:"))
}

fn merge_playlists_at(
    guard: &crate::storage::StorageGuard,
    path: &Path,
    source_id: &str,
    target_id: &str,
) -> Result<PlaylistMergeResult, String> {
    if source_id == target_id {
        return Err("不能把歌单合并到它自己。".to_owned());
    }
    let mut file: PlaylistsFile = read_json_or_default(guard, path)?;
    let source_items = file
        .playlists
        .iter()
        .find(|playlist| playlist.id == source_id)
        .ok_or_else(|| "源歌单不存在。".to_owned())?
        .items
        .clone();
    let target = file
        .playlists
        .iter_mut()
        .find(|playlist| playlist.id == target_id)
        .ok_or_else(|| "目标歌单不存在。".to_owned())?;
    // 目标歌单自身的重复项也一并去掉，只保留第一次出现的条目。
    let mut seen = std::collections::HashSet::new();
    let mut deduped = Vec::with_capacity(target.items.len());
    let mut duplicates = 0;
    for entry in target.items.drain(..) {
        if seen.insert(merge_entry_key(&entry)) {
            deduped.push(entry);
        } else {
            duplicates += 1;
        }
    }
    target.items = deduped;
    let mut added = 0;
    let mut added_items = Vec::new();
    for entry in source_items {
        if seen.insert(merge_entry_key(&entry)) {
            added_items.push(entry);
            added += 1;
        } else {
            duplicates += 1;
        }
    }
    // 合并进来的曲目放在最前面，原有曲目依次后移。
    added_items.append(&mut target.items);
    target.items = added_items;
    write_playlists(guard, path, &file)?;
    Ok(PlaylistMergeResult {
        playlists: file.playlists,
        added,
        duplicates,
    })
}

#[tauri::command]
pub fn merge_playlists(
    source_id: String,
    target_id: String,
) -> Result<PlaylistMergeResult, String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    merge_playlists_at(guard, &playlists_path(guard)?, &source_id, &target_id)
}

/// 合并前先判断「是不是同一首歌」：重复的丢弃（保留目标歌单里的 B站条目），
/// 其余按源歌单顺序插到目标歌单最前面，源歌单保持不动。
///
/// 开了音频匹配时，本地打分「拿不准」的条目会再比对一次音频（前 3 名候选），
/// 用同一段录音来确认是否重复；拿不到音频时退回原来的 0.62 规则。
#[tauri::command]
pub async fn merge_playlists_matched(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::state::AppState>,
    source_id: String,
    target_id: String,
    audio_match: Option<bool>,
) -> Result<MatchedMergeResult, String> {
    if audio_match.unwrap_or(false) {
        return merge_playlists_matched_with_audio(&app, &state, &source_id, &target_id).await;
    }
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    merge_playlists_matched_at(guard, &playlists_path(guard)?, &source_id, &target_id)
}

/// 本地打分认为「基本确定」的阈值：达到就判重复，不再联网。
const MERGE_CLEAR_DUPLICATE: f64 = 0.82;
/// 本地打分认为「基本不是」的阈值：低于它直接保留，也不再联网。
const MERGE_CLEAR_DISTINCT: f64 = 0.35;
/// 音频比对只取本地分最高的几个候选，控制请求量。
const MERGE_AUDIO_CANDIDATES: usize = 3;
/// 音频比对之间留一点间隔，避免连续请求把 B站打进风控。
const MERGE_AUDIO_DELAY_MS: u64 = 250;

async fn merge_playlists_matched_with_audio(
    app: &tauri::AppHandle,
    state: &crate::state::AppState,
    source_id: &str,
    target_id: &str,
) -> Result<MatchedMergeResult, String> {
    if source_id == target_id {
        return Err("不能把歌单合并到它自己。".to_owned());
    }
    let path = {
        let storage_guard = crate::storage::lock_storage()?;
        playlists_path(&storage_guard)?
    };
    let (source_items, target_items, cached) = {
        let storage_guard = crate::storage::lock_storage()?;
        let guard = &storage_guard;
        let file: PlaylistsFile = read_json_or_default(guard, &path)?;
        let source = file
            .playlists
            .iter()
            .find(|playlist| playlist.id == source_id)
            .ok_or_else(|| "源歌单不存在。".to_owned())?
            .items
            .clone();
        let target = file
            .playlists
            .iter()
            .find(|playlist| playlist.id == target_id)
            .ok_or_else(|| "目标歌单不存在。".to_owned())?
            .items
            .clone();
        let records =
            crate::sources::store::all(guard, &crate::library::external_matches_path(guard)?)
                .unwrap_or_default();
        (source, target, records)
    };

    let mut keys: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut candidates = Vec::new();
    for entry in &target_items {
        keys.insert(merge_entry_key(entry));
        if let LibraryEntry::Video { video, .. } = entry {
            if !video.bvid.contains(':') {
                candidates.push(crate::sources::matching::Candidate {
                    bvid: video.bvid.clone(),
                    title: video.title.clone(),
                    uploader: video.uploader.clone(),
                    duration_seconds: video.duration_seconds,
                    tid: 3,
                    page_count: 0,
                    play_count: None,
                });
            }
        }
    }

    let mut duplicates = 0;
    let mut added_items: Vec<LibraryEntry> = Vec::new();
    let total = source_items.len();
    // 重复的歌默认保留网易云的源：源是网易云、目标是 B站 时替换目标条目（位置不变）。
    let mut replace_with: std::collections::HashMap<String, LibraryEntry> =
        std::collections::HashMap::new();
    // 同一首候选可能被多个源条目比对，缓存包络避免重复下载。
    let mut envelope_cache: std::collections::HashMap<String, Option<Vec<f32>>> =
        std::collections::HashMap::new();
    for (index, entry) in source_items.into_iter().enumerate() {
        let key = merge_entry_key(&entry);
        let mut duplicate = keys.contains(&key);
        let mut matched_bvid: Option<String> = None;
        if !duplicate {
            if let LibraryEntry::Video { video, .. } = &entry {
                matched_bvid = decide_duplicate_with_audio(
                    state,
                    video,
                    &candidates,
                    &cached,
                    &mut envelope_cache,
                )
                .await;
                duplicate = matched_bvid.is_some();
            }
        }
        if duplicate {
            duplicates += 1;
            if let Some(bvid) = matched_bvid {
                if is_netease_entry(&entry) {
                    replace_with.insert(format!("v:{}", bvid.to_ascii_lowercase()), entry.clone());
                }
            }
        } else {
            keys.insert(key);
            added_items.push(entry);
        }
        if index % 10 == 0 {
            use tauri::Emitter;
            let _ = app.emit(
                "merge-progress",
                serde_json::json!({ "done": index + 1, "total": total, "duplicates": duplicates }),
            );
        }
    }

    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    let mut file: PlaylistsFile = read_json_or_default(guard, &path)?;
    let target = file
        .playlists
        .iter_mut()
        .find(|playlist| playlist.id == target_id)
        .ok_or_else(|| "目标歌单不存在。".to_owned())?;
    let mut seen = std::collections::HashSet::new();
    let mut deduped = Vec::with_capacity(target.items.len());
    for entry in target.items.drain(..) {
        let key = merge_entry_key(&entry);
        if seen.insert(key.clone()) {
            deduped.push(replace_with.remove(&key).unwrap_or(entry));
        } else {
            duplicates += 1;
        }
    }
    target.items = deduped;
    let added = added_items.len();
    let mut merged = added_items.clone();
    merged.append(&mut target.items);
    target.items = merged;
    write_playlists(guard, &path, &file)?;
    Ok(MatchedMergeResult {
        playlists: file.playlists,
        added,
        duplicates,
        added_items,
    })
}

/// 单条目判定：本地分数定「确定重复/确定不同」，中间地带用音频确认。
/// 返回命中的目标 B站 bvid（用于「重复时优先保留网易云源」的替换）。
async fn decide_duplicate_with_audio(
    state: &crate::state::AppState,
    video: &TrackSnapshot,
    candidates: &[crate::sources::matching::Candidate],
    records: &[crate::sources::store::ExternalMatchRecord],
    envelope_cache: &mut std::collections::HashMap<String, Option<Vec<f32>>>,
) -> Option<String> {
    let artists = artists_of(&video.uploader);
    let ranked = crate::sources::matching::rank_candidates(
        candidates,
        &video.title,
        &artists,
        video.duration_seconds,
    );
    let best_bvid = ranked.first().map(|(bvid, _)| bvid.clone());
    let best = ranked.first().map(|(_, score)| *score).unwrap_or(0.0);
    if best >= MERGE_CLEAR_DUPLICATE {
        return best_bvid;
    }
    if best < MERGE_CLEAR_DISTINCT {
        return None;
    }
    let Some(source_envelope) = source_envelope_for(state, video, records).await else {
        return (best >= MERGE_MATCH_THRESHOLD)
            .then_some(best_bvid)
            .flatten();
    };
    let mut best_similarity = 0.0f64;
    let mut compared = false;
    for (bvid, _score) in ranked.iter().take(MERGE_AUDIO_CANDIDATES) {
        let envelope = match envelope_cache.get(bvid) {
            Some(cached) => cached.clone(),
            None => {
                let fetched = crate::sources::audio_match::video_envelope(state, bvid).await;
                envelope_cache.insert(bvid.clone(), fetched.clone());
                fetched
            }
        };
        if let Some(envelope) = envelope {
            compared = true;
            let similarity = crate::sources::audio_match::similarity(&source_envelope, &envelope);
            best_similarity = best_similarity.max(similarity);
            if best_similarity >= crate::sources::audio_match::ACCEPT_SIMILARITY {
                return Some(bvid.clone());
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(MERGE_AUDIO_DELAY_MS)).await;
    }
    if !compared {
        // 候选音频全都取不到：退回原来的元数据阈值。
        return (best >= MERGE_MATCH_THRESHOLD)
            .then_some(best_bvid)
            .flatten();
    }
    None
}

/// 源音频：优先用网易云原始音频；取不到（VIP）时用这首歌之前匹配到的 B站视频。
async fn source_envelope_for(
    state: &crate::state::AppState,
    video: &TrackSnapshot,
    records: &[crate::sources::store::ExternalMatchRecord],
) -> Option<Vec<f32>> {
    if let Some((source, song_id)) = split_external_id(&video.bvid) {
        if source == "netease" {
            if let Some(envelope) =
                crate::sources::audio_match::netease_song_envelope(song_id).await
            {
                return Some(envelope);
            }
        }
        if let Some(record) = records
            .iter()
            .find(|record| record.source == source && record.song_id == song_id)
        {
            if let Some(envelope) =
                crate::sources::audio_match::video_envelope(state, &record.bvid).await
            {
                return Some(envelope);
            }
        }
        return None;
    }
    crate::sources::audio_match::video_envelope(state, &video.bvid).await
}

fn artists_of(uploader: &str) -> Vec<String> {
    uploader
        .split('/')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

fn merge_playlists_matched_at(
    guard: &crate::storage::StorageGuard,
    path: &Path,
    source_id: &str,
    target_id: &str,
) -> Result<MatchedMergeResult, String> {
    if source_id == target_id {
        return Err("不能把歌单合并到它自己。".to_owned());
    }
    let mut file: PlaylistsFile = read_json_or_default(guard, path)?;
    let source_items = file
        .playlists
        .iter()
        .find(|playlist| playlist.id == source_id)
        .ok_or_else(|| "源歌单不存在。".to_owned())?
        .items
        .clone();

    // 目标歌单索引：精确 key + 可用于打分的 B站条目（时长/标题/UP 主）。
    let mut keys = std::collections::HashSet::new();
    let mut candidates = Vec::new();
    {
        let target = file
            .playlists
            .iter()
            .find(|playlist| playlist.id == target_id)
            .ok_or_else(|| "目标歌单不存在。".to_owned())?;
        for entry in &target.items {
            keys.insert(merge_entry_key(entry));
            if let LibraryEntry::Video { video, .. } = entry {
                if !video.bvid.contains(':') {
                    candidates.push(crate::sources::matching::Candidate {
                        bvid: video.bvid.clone(),
                        title: video.title.clone(),
                        uploader: video.uploader.clone(),
                        duration_seconds: video.duration_seconds,
                        // 资料库里的条目没有分区信息，按音乐区处理，不加分区惩罚。
                        tid: 3,
                        page_count: 0,
                        play_count: None,
                    });
                }
            }
        }
    }
    let matches_path = crate::library::external_matches_path(guard)?;
    let cached = crate::sources::store::all(guard, &matches_path).unwrap_or_default();

    let mut duplicates = 0;
    let mut added_items: Vec<LibraryEntry> = Vec::new();
    // 重复的歌默认保留网易云的源：源条目是网易云、目标里是 B站 时，
    // 记下「要替换掉的目标条目」，写回时用网易云条目顶上（位置不变）。
    let mut replace_with: std::collections::HashMap<String, LibraryEntry> =
        std::collections::HashMap::new();
    for entry in source_items {
        let key = merge_entry_key(&entry);
        let mut duplicate = keys.contains(&key);
        let mut matched_bvid: Option<String> = None;
        if !duplicate {
            if let LibraryEntry::Video { video, .. } = &entry {
                let artists = artists_of(&video.uploader);
                if let Some((source, song_id)) = split_external_id(&video.bvid) {
                    if let Some(record) = cached
                        .iter()
                        .find(|record| record.source == source && record.song_id == song_id)
                    {
                        // 已有匹配：先看目标歌单里有没有这个 B站视频，再拿 B站标题对一次。
                        if keys.contains(&format!("v:{}", record.bvid.to_ascii_lowercase())) {
                            duplicate = true;
                            matched_bvid = Some(record.bvid.clone());
                        } else if !record.video_title.trim().is_empty() {
                            if let Some(bvid) = score_against_target(
                                &candidates,
                                &record.video_title,
                                &[],
                                record
                                    .video_duration_seconds
                                    .unwrap_or(record.duration_seconds),
                            ) {
                                duplicate = true;
                                matched_bvid = Some(bvid);
                            }
                        }
                    }
                }
                if !duplicate {
                    if let Some(bvid) = score_against_target(
                        &candidates,
                        &video.title,
                        &artists,
                        video.duration_seconds,
                    ) {
                        duplicate = true;
                        matched_bvid = Some(bvid);
                    }
                }
            }
        }
        if duplicate {
            duplicates += 1;
            if let Some(bvid) = matched_bvid {
                if is_netease_entry(&entry) {
                    replace_with.insert(format!("v:{}", bvid.to_ascii_lowercase()), entry.clone());
                }
            }
        } else {
            keys.insert(key);
            added_items.push(entry);
        }
    }

    let target = file
        .playlists
        .iter_mut()
        .find(|playlist| playlist.id == target_id)
        .ok_or_else(|| "目标歌单不存在。".to_owned())?;
    // 目标歌单自身的重复项也一并去掉，只保留第一次出现的条目。
    let mut seen = std::collections::HashSet::new();
    let mut deduped = Vec::with_capacity(target.items.len());
    for entry in target.items.drain(..) {
        let key = merge_entry_key(&entry);
        if seen.insert(key.clone()) {
            deduped.push(replace_with.remove(&key).unwrap_or(entry));
        } else {
            duplicates += 1;
        }
    }
    target.items = deduped;
    let added = added_items.len();
    let mut merged = added_items.clone();
    merged.append(&mut target.items);
    target.items = merged;
    write_playlists(guard, path, &file)?;
    Ok(MatchedMergeResult {
        playlists: file.playlists,
        added,
        duplicates,
        added_items,
    })
}

#[tauri::command]
pub fn replace_playlist_item(
    id: String,
    bvid: String,
    track: TrackSnapshotInput,
) -> Result<Vec<Playlist>, String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    let path = playlists_path(guard)?;
    let mut file = read_json_or_default(guard, &path)?;
    let old = normalize_bvid(&bvid)?;
    let snapshot = snapshot_from_input(track)?;
    let playlist = find_playlist_mut(&mut file, &id)?;
    let index = playlist
        .items
        .iter()
        .position(|item| item.is_video(&old))
        .ok_or_else(|| "要重匹配的条目已不在歌单中。".to_owned())?;
    if playlist
        .items
        .iter()
        .enumerate()
        .any(|(position, item)| position != index && item.is_video(&snapshot.bvid))
    {
        return Err(format!("歌曲已在歌单“{}”中。", playlist.name));
    }
    let entry_id = match &playlist.items[index] {
        LibraryEntry::Video { entry_id, .. } => entry_id.clone(),
        LibraryEntry::Collection { .. } => return Err("合集条目不能重匹配。".to_owned()),
    };
    playlist.items[index] = LibraryEntry::Video {
        entry_id,
        video: snapshot,
    };
    write_playlists(guard, &path, &file)?;
    Ok(file.playlists)
}

#[tauri::command]
pub fn reorder_playlist_item(
    id: String,
    from_index: usize,
    to_index: usize,
) -> Result<Vec<Playlist>, String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    reorder_playlist_item_at(guard, &playlists_path(guard)?, &id, from_index, to_index)
}

fn reorder_playlist_item_at(
    guard: &crate::storage::StorageGuard,
    path: &Path,
    id: &str,
    from_index: usize,
    to_index: usize,
) -> Result<Vec<Playlist>, String> {
    let mut file: PlaylistsFile = read_json_or_default(guard, path)?;
    let playlist = find_playlist_mut(&mut file, id)?;
    if from_index >= playlist.items.len() || to_index >= playlist.items.len() {
        return Err("歌单歌曲下标越界。".to_owned());
    }
    if from_index == to_index {
        return Ok(file.playlists);
    }
    let item = playlist.items.remove(from_index);
    playlist.items.insert(to_index, item);
    write_playlists(guard, path, &file)?;
    Ok(file.playlists)
}

pub(super) fn read_playlists(
    guard: &crate::storage::StorageGuard,
) -> Result<PlaylistsFile, String> {
    read_json_or_default(guard, &playlists_path(guard)?)
}

impl Versioned for PlaylistsFile {
    fn version(&self) -> u32 {
        self.version
    }
    fn ensure_supported_version(&self, path: &Path) -> Result<(), String> {
        if self.version == 1 || self.version == 2 {
            Ok(())
        } else {
            Err(format!(
                "{} 的数据版本 {} 暂不支持。",
                path.display(),
                self.version
            ))
        }
    }
}

// Import uses the same reader, normalization and atomic writer as add_to_playlist.
#[tauri::command]
pub fn create_imported_playlist(
    name: String,
    tracks: Vec<TrackSnapshotInput>,
) -> Result<Playlist, String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    create_imported_playlist_at(guard, &playlists_path(guard)?, name, tracks)
}

fn create_imported_playlist_at(
    guard: &crate::storage::StorageGuard,
    path: &Path,
    name: String,
    tracks: Vec<TrackSnapshotInput>,
) -> Result<Playlist, String> {
    let mut file: PlaylistsFile = read_json_or_default(guard, path)?;
    let base = normalize_playlist_name(&name)?;
    let mut name = base.clone();
    let mut suffix = 1;
    while file
        .playlists
        .iter()
        .any(|item| item.name.trim().to_lowercase() == name.to_lowercase())
    {
        name = format!("{base}（{suffix}）");
        suffix += 1;
    }
    if tracks.is_empty() {
        return Err("导入歌单至少需要 1 条视频。".to_owned());
    }
    let mut items: Vec<TrackSnapshot> = Vec::new();
    for track in tracks {
        let snapshot = snapshot_from_input(track)?;
        if !items
            .iter()
            .any(|item| item.bvid.eq_ignore_ascii_case(&snapshot.bvid))
        {
            items.push(snapshot);
        }
    }
    let playlist = Playlist {
        id: format!("{}-{}", now_millis(), Uuid::new_v4().simple()),
        name,
        created_at: now_string(),
        items: items.into_iter().map(LibraryEntry::from).collect(),
        cover: None,
    };
    file.playlists.push(playlist.clone());
    write_playlists(guard, path, &file)?;
    Ok(playlist)
}

fn find_playlist_mut<'a>(
    file: &'a mut PlaylistsFile,
    id: &str,
) -> Result<&'a mut Playlist, String> {
    file.playlists
        .iter_mut()
        .find(|playlist| playlist.id == id)
        .ok_or_else(|| "歌单不存在。".to_owned())
}

pub(super) fn playlists_path(guard: &crate::storage::StorageGuard) -> Result<PathBuf, String> {
    library_file_path(guard, PLAYLISTS_FILE)
}

pub(super) fn validate_import_json(file_name: &str, bytes: &[u8]) -> Result<(), String> {
    super::validate_json_bytes::<PlaylistsFile>(file_name, bytes)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::track;
    use super::*;
    use std::fs;

    fn reorder_fixture() -> (PathBuf, PlaylistsFile) {
        let file = PlaylistsFile {
            version: VERSION,
            playlists: vec![
                Playlist {
                    id: "test".to_owned(),
                    name: "排序测试".to_owned(),
                    created_at: "1".to_owned(),
                    items: [
                        "BV1rW4y1Q7o7",
                        "BV1gB7m6eEHm",
                        "BV1FEQuBXEn1",
                        "BV1FPjy6TEiE",
                    ]
                    .into_iter()
                    .map(|bvid| TrackSnapshot {
                        bvid: bvid.to_owned(),
                        ..track(bvid)
                    })
                    .map(super::LibraryEntry::from)
                    .collect(),
                    cover: None,
                },
                Playlist {
                    id: "empty".to_owned(),
                    name: "空歌单".to_owned(),
                    created_at: "2".to_owned(),
                    items: Vec::new(),
                    cover: None,
                },
            ],
        };
        let path =
            std::env::temp_dir().join(format!("bili-music-playlist-{}.json", Uuid::new_v4()));
        // Compact JSON makes an unnecessary write via the pretty-printing writer detectable.
        fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
        (path, file)
    }

    #[test]
    fn reorder_moves_item_forward() {
        let (path, original) = reorder_fixture();
        let result = reorder_playlist_item_at(
            &crate::storage::lock_storage().unwrap(),
            &path,
            "test",
            0,
            3,
        )
        .unwrap();
        let expected = [1, 2, 3, 0].map(|index| original.playlists[0].items[index].clone());
        assert_eq!(
            serde_json::to_value(&result[0].items).unwrap(),
            serde_json::to_value(expected).unwrap()
        );
        assert_eq!(
            serde_json::to_value(&result[1]).unwrap(),
            serde_json::to_value(&original.playlists[1]).unwrap()
        );
        let persisted: PlaylistsFile =
            read_json_or_default(&crate::storage::lock_storage().unwrap(), &path).unwrap();
        assert_eq!(persisted.version, 1);
        assert_eq!(
            serde_json::to_value(persisted.playlists).unwrap(),
            serde_json::to_value(result).unwrap()
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn reorder_moves_item_backward() {
        let (path, original) = reorder_fixture();
        let result = reorder_playlist_item_at(
            &crate::storage::lock_storage().unwrap(),
            &path,
            "test",
            3,
            1,
        )
        .unwrap();
        let expected = [0, 3, 1, 2].map(|index| original.playlists[0].items[index].clone());
        assert_eq!(
            serde_json::to_value(&result[0].items).unwrap(),
            serde_json::to_value(expected).unwrap()
        );
        let persisted: PlaylistsFile =
            read_json_or_default(&crate::storage::lock_storage().unwrap(), &path).unwrap();
        assert_eq!(
            serde_json::to_value(persisted.playlists).unwrap(),
            serde_json::to_value(result).unwrap()
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn reorder_same_index_does_not_write() {
        let (path, original) = reorder_fixture();
        let before = fs::read(&path).unwrap();
        let result = reorder_playlist_item_at(
            &crate::storage::lock_storage().unwrap(),
            &path,
            "test",
            2,
            2,
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(result).unwrap(),
            serde_json::to_value(original.playlists).unwrap()
        );
        assert_eq!(fs::read(&path).unwrap(), before);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn reorder_out_of_bounds_leaves_data_unchanged() {
        let (path, original) = reorder_fixture();
        let before = fs::read(&path).unwrap();
        let len = original.playlists[0].items.len();
        for (from, to) in [
            (len, 0),
            (0, len),
            (len, len),
            (usize::MAX, 0),
            (0, usize::MAX),
        ] {
            assert!(reorder_playlist_item_at(
                &crate::storage::lock_storage().unwrap(),
                &path,
                "test",
                from,
                to
            )
            .is_err());
            assert_eq!(fs::read(&path).unwrap(), before);
        }
        assert!(reorder_playlist_item_at(
            &crate::storage::lock_storage().unwrap(),
            &path,
            "empty",
            0,
            0
        )
        .is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn reorder_missing_playlist_returns_error() {
        let (path, _) = reorder_fixture();
        let before = fs::read(&path).unwrap();
        assert!(reorder_playlist_item_at(
            &crate::storage::lock_storage().unwrap(),
            &path,
            "missing",
            0,
            1
        )
        .is_err());
        assert!(reorder_playlist_item_at(
            &crate::storage::lock_storage().unwrap(),
            &path,
            "missing",
            0,
            0
        )
        .is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn reorder_preserves_length_and_bvids() {
        let (path, original) = reorder_fixture();
        let mut expected: Vec<_> = original.playlists[0]
            .items
            .iter()
            .map(|item| &item.video().unwrap().bvid)
            .collect();
        expected.sort();
        for from in 0..expected.len() {
            for to in 0..expected.len() {
                let result = reorder_playlist_item_at(
                    &crate::storage::lock_storage().unwrap(),
                    &path,
                    "test",
                    from,
                    to,
                )
                .unwrap();
                assert_eq!(result[0].items.len(), expected.len());
                let mut actual: Vec<_> = result[0]
                    .items
                    .iter()
                    .map(|item| &item.video().unwrap().bvid)
                    .collect();
                actual.sort();
                // Comparing sorted lists also verifies multiplicity, not just set membership.
                assert_eq!(actual, expected);
            }
        }
        fs::remove_file(path).unwrap();
    }

    fn playlist_order_fixture() -> (PathBuf, PlaylistsFile) {
        let file = PlaylistsFile {
            version: VERSION,
            playlists: ["alpha", "beta", "gamma", "empty"]
                .into_iter()
                .map(|id| Playlist {
                    id: id.to_owned(),
                    name: format!("歌单 {id}"),
                    created_at: "1".to_owned(),
                    items: if id == "empty" {
                        Vec::new()
                    } else {
                        vec![
                            track(&format!("{id} first")).into(),
                            TrackSnapshot {
                                bvid: "BV1gB7m6eEHm".to_owned(),
                                ..track(&format!("{id} second"))
                            }
                            .into(),
                        ]
                    },
                    cover: None,
                })
                .collect(),
        };
        let path =
            std::env::temp_dir().join(format!("bili-music-playlist-order-{}.json", Uuid::new_v4()));
        // Preserve compact bytes so a no-op rewrite through write_json_atomic is detectable.
        fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
        (path, file)
    }

    #[test]
    fn playlist_order_moves_forward() {
        let (path, original) = playlist_order_fixture();
        let result =
            reorder_playlist_at(&crate::storage::lock_storage().unwrap(), &path, 0, 3).unwrap();
        let expected = [1, 2, 3, 0].map(|index| &original.playlists[index]);
        assert_eq!(
            serde_json::to_value(&result).unwrap(),
            serde_json::to_value(expected).unwrap()
        );
        let persisted: PlaylistsFile =
            read_json_or_default(&crate::storage::lock_storage().unwrap(), &path).unwrap();
        assert_eq!(persisted.version, 1);
        assert_eq!(
            serde_json::to_value(persisted.playlists).unwrap(),
            serde_json::to_value(result).unwrap()
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn playlist_order_moves_backward() {
        let (path, original) = playlist_order_fixture();
        let result =
            reorder_playlist_at(&crate::storage::lock_storage().unwrap(), &path, 3, 1).unwrap();
        let expected = [0, 3, 1, 2].map(|index| &original.playlists[index]);
        assert_eq!(
            serde_json::to_value(&result).unwrap(),
            serde_json::to_value(expected).unwrap()
        );
        let persisted: PlaylistsFile =
            read_json_or_default(&crate::storage::lock_storage().unwrap(), &path).unwrap();
        assert_eq!(
            serde_json::to_value(persisted.playlists).unwrap(),
            serde_json::to_value(result).unwrap()
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn playlist_order_same_index_does_not_write() {
        let (path, original) = playlist_order_fixture();
        let before = fs::read(&path).unwrap();
        let result =
            reorder_playlist_at(&crate::storage::lock_storage().unwrap(), &path, 2, 2).unwrap();
        assert_eq!(
            serde_json::to_value(result).unwrap(),
            serde_json::to_value(original.playlists).unwrap()
        );
        assert_eq!(fs::read(&path).unwrap(), before);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn playlist_order_out_of_bounds_leaves_data_unchanged() {
        let (path, original) = playlist_order_fixture();
        let before = fs::read(&path).unwrap();
        let len = original.playlists.len();
        for (from, to) in [
            (len, 0),
            (0, len),
            (len, len),
            (usize::MAX, 0),
            (0, usize::MAX),
        ] {
            assert!(
                reorder_playlist_at(&crate::storage::lock_storage().unwrap(), &path, from, to)
                    .is_err()
            );
            assert_eq!(fs::read(&path).unwrap(), before);
        }
        let empty = serde_json::to_vec(&PlaylistsFile::default()).unwrap();
        fs::write(&path, &empty).unwrap();
        assert!(
            reorder_playlist_at(&crate::storage::lock_storage().unwrap(), &path, 0, 0).is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), empty);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn playlist_order_preserves_count_and_ids() {
        let (path, original) = playlist_order_fixture();
        let mut expected: Vec<_> = original
            .playlists
            .iter()
            .map(|playlist| &playlist.id)
            .collect();
        expected.sort();
        for from in 0..expected.len() {
            for to in 0..expected.len() {
                let result =
                    reorder_playlist_at(&crate::storage::lock_storage().unwrap(), &path, from, to)
                        .unwrap();
                assert_eq!(result.len(), expected.len());
                let mut actual: Vec<_> = result.iter().map(|playlist| &playlist.id).collect();
                actual.sort();
                assert_eq!(actual, expected);
            }
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn playlist_order_preserves_each_playlist_contents() {
        let (path, original) = playlist_order_fixture();
        for from in 0..original.playlists.len() {
            for to in 0..original.playlists.len() {
                reorder_playlist_at(&crate::storage::lock_storage().unwrap(), &path, from, to)
                    .unwrap();
                let persisted: PlaylistsFile =
                    read_json_or_default(&crate::storage::lock_storage().unwrap(), &path).unwrap();
                for expected in &original.playlists {
                    let actual = persisted
                        .playlists
                        .iter()
                        .find(|playlist| playlist.id == expected.id)
                        .unwrap();
                    // Compare the entire playlist, including every song field and its array position.
                    assert_eq!(
                        serde_json::to_value(actual).unwrap(),
                        serde_json::to_value(expected).unwrap()
                    );
                }
            }
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn add_to_playlist_rejects_duplicates_without_writing() {
        let path = std::env::temp_dir().join(format!("bili-add-{}.json", Uuid::new_v4()));
        let created = create_imported_playlist_at(
            &crate::storage::lock_storage().unwrap(),
            &path,
            "歌单".into(),
            vec![input("BV1rW4y1Q7o7")],
        )
        .unwrap();
        let before = fs::read(&path).unwrap();
        let error = add_to_playlist_at(
            &crate::storage::lock_storage().unwrap(),
            &path,
            "不存在".into(),
            input("BV1rW4y1Q7o7"),
        )
        .unwrap_err();
        assert!(error.contains("不存在"));
        let playlists = add_to_playlist_at(
            &crate::storage::lock_storage().unwrap(),
            &path,
            created.id.clone(),
            input("BV1rW4y1Q7o7"),
        )
        .unwrap_err();
        assert!(playlists.contains("歌曲已在歌单“歌单”中"));
        // 大小写不同的 BV 号也应视为重复。
        let error = add_to_playlist_at(
            &crate::storage::lock_storage().unwrap(),
            &path,
            created.id.clone(),
            input("BV1RW4Y1Q7O7"),
        )
        .unwrap_err();
        assert!(error.contains("歌曲已在歌单"));
        assert_eq!(fs::read(&path).unwrap(), before);
        add_to_playlist_at(
            &crate::storage::lock_storage().unwrap(),
            &path,
            created.id,
            input("BV1cs411f7ZC"),
        )
        .unwrap();
        let file: PlaylistsFile =
            read_json_or_default(&crate::storage::lock_storage().unwrap(), &path).unwrap();
        assert_eq!(file.playlists[0].items.len(), 2);
        // 新加入的歌曲排在最前面。
        assert!(file.playlists[0].items[0].is_video("BV1cs411f7ZC"));
        fs::remove_file(path).unwrap();
    }

    fn input(bvid: &str) -> TrackSnapshotInput {
        TrackSnapshotInput {
            bvid: bvid.into(),
            title: "  歌名  ".into(),
            uploader: "  ".into(),
            thumbnail_url: " https://example.com/cover.jpg ".into(),
            duration_seconds: 12,
        }
    }

    #[test]
    fn import_normalizes_deduplicates_and_preserves_existing_playlists() {
        let path = std::env::temp_dir().join(format!("bili-import-{}.json", Uuid::new_v4()));
        let first = create_imported_playlist_at(
            &crate::storage::lock_storage().unwrap(),
            &path,
            "原歌单".into(),
            vec![input("BV1rW4y1Q7o7")],
        )
        .unwrap();
        let created = create_imported_playlist_at(
            &crate::storage::lock_storage().unwrap(),
            &path,
            "  新歌单  ".into(),
            vec![input("BV1rW4y1Q7o7"), input("BV1RW4Y1Q7O7")],
        )
        .unwrap();
        assert_eq!(created.name, "新歌单");
        assert_eq!(created.items.len(), 1);
        assert_eq!(created.items[0].video().unwrap().title, "歌名");
        assert_eq!(created.items[0].video().unwrap().uploader, "未知 UP 主");
        assert_eq!(
            created.items[0].video().unwrap().thumbnail_url,
            "https://example.com/cover.jpg"
        );
        let file: PlaylistsFile =
            read_json_or_default(&crate::storage::lock_storage().unwrap(), &path).unwrap();
        assert_eq!(file.version, VERSION);
        assert_eq!(file.playlists.len(), 2);
        assert_eq!(file.playlists[0].id, first.id);
        let before = fs::read(&path).unwrap();
        assert!(create_imported_playlist_at(
            &crate::storage::lock_storage().unwrap(),
            &path,
            "新歌单".into(),
            vec![input("BV1rW4y1Q7o7")]
        )
        .is_err());
        assert!(create_imported_playlist_at(
            &crate::storage::lock_storage().unwrap(),
            &path,
            "坏输入".into(),
            vec![input("BV1rW4y1Q7o7"), input("bad")]
        )
        .is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn import_rejects_bad_files_and_invalid_sizes_without_writing() {
        let path = std::env::temp_dir().join(format!("bili-import-{}.json", Uuid::new_v4()));
        for contents in ["broken", r#"{"version":999,"playlists":[]}"#] {
            fs::write(&path, contents).unwrap();
            assert!(create_imported_playlist_at(
                &crate::storage::lock_storage().unwrap(),
                &path,
                "歌单".into(),
                vec![input("BV1rW4y1Q7o7")]
            )
            .is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), contents);
        }
        fs::remove_file(&path).unwrap();
        assert!(create_imported_playlist_at(
            &crate::storage::lock_storage().unwrap(),
            &path,
            "歌单".into(),
            vec![]
        )
        .is_err());
        // 不再限制导入条数：201 条应能正常写入。
        let imported = create_imported_playlist_at(
            &crate::storage::lock_storage().unwrap(),
            &path,
            "大歌单".into(),
            (0..201).map(|_| input("BV1rW4y1Q7o7")).collect(),
        )
        .unwrap();
        assert_eq!(imported.items.len(), 1);
        assert!(path.exists());
        fs::remove_file(&path).unwrap();
        assert!(create_imported_playlist_at(
            &crate::storage::lock_storage().unwrap(),
            &path,
            " ".into(),
            vec![input("BV1rW4y1Q7o7")]
        )
        .is_err());
        assert!(!path.exists());
    }

    #[test]
    fn cover_round_trips_and_legacy_files_stay_coverless() {
        let file = PlaylistsFile {
            version: VERSION,
            playlists: vec![
                Playlist {
                    id: "a".into(),
                    name: "封面".into(),
                    created_at: "1".into(),
                    items: vec![],
                    cover: Some("data:image/jpeg;base64,AAAA".into()),
                },
                Playlist {
                    id: "b".into(),
                    name: "无封面".into(),
                    created_at: "2".into(),
                    items: vec![],
                    cover: None,
                },
            ],
        };
        let bytes = serde_json::to_vec(&file).unwrap();
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.contains("data:image/jpeg;base64,AAAA"));
        let parsed: PlaylistsFile = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            parsed.playlists[0].cover.as_deref(),
            Some("data:image/jpeg;base64,AAAA")
        );
        assert!(parsed.playlists[1].cover.is_none());
        let legacy: PlaylistsFile = serde_json::from_str(
            r#"{"version":1,"playlists":[{"id":"c","name":"旧","createdAt":"1","items":[]}]}"#,
        )
        .unwrap();
        assert!(legacy.playlists[0].cover.is_none());
    }
}

#[cfg(test)]
mod merge_tests {
    use super::*;
    use crate::storage::lock_storage;

    fn entry(bvid: &str) -> LibraryEntry {
        LibraryEntry::from(TrackSnapshot {
            bvid: bvid.to_owned(),
            title: "t".to_owned(),
            uploader: "u".to_owned(),
            thumbnail_url: String::new(),
            duration_seconds: 60,
            added_at: "1".to_owned(),
        })
    }

    fn titled(bvid: &str, title: &str, uploader: &str, duration: u64) -> LibraryEntry {
        LibraryEntry::from(TrackSnapshot {
            bvid: bvid.to_owned(),
            title: title.to_owned(),
            uploader: uploader.to_owned(),
            thumbnail_url: String::new(),
            duration_seconds: duration,
            added_at: "1".to_owned(),
        })
    }

    #[test]
    fn matched_merge_dedupes_by_song_and_prepends_the_rest() {
        let dir = std::env::temp_dir().join(format!("bili-merge-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("playlists.json");
        let file = PlaylistsFile {
            version: VERSION,
            playlists: vec![
                Playlist {
                    id: "x".to_owned(),
                    name: "网易云".to_owned(),
                    created_at: "1".to_owned(),
                    items: vec![
                        // 与目标里的 B站条目是同一首：应去重。
                        titled("netease:1", "晴天", "周杰伦", 269),
                        // 目标里没有：应插到最前面。
                        titled("netease:2", "夜曲", "周杰伦", 226),
                    ],
                    cover: None,
                },
                Playlist {
                    id: "y".to_owned(),
                    name: "B站收藏".to_owned(),
                    created_at: "2".to_owned(),
                    items: vec![titled(
                        "BV1xx411c7mD",
                        "周杰伦《晴天》官方MV",
                        "周杰伦",
                        269,
                    )],
                    cover: None,
                },
            ],
        };
        let guard = lock_storage().unwrap();
        write_playlists(&guard, &path, &file).unwrap();
        let result = merge_playlists_matched_at(&guard, &path, "x", "y").unwrap();
        assert_eq!((result.added, result.duplicates), (1, 1));
        let target = result.playlists.iter().find(|p| p.id == "y").unwrap();
        assert_eq!(target.items.len(), 2);
        assert_eq!(target.items[0].video().unwrap().bvid, "netease:2");
        // 重复项默认保留网易云的源：目标里的 B站 条目被网易云条目替换，位置不变。
        assert_eq!(target.items[1].video().unwrap().bvid, "netease:1");
        // 源歌单原样保留。
        let source = result.playlists.iter().find(|p| p.id == "x").unwrap();
        assert_eq!(source.items.len(), 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn merges_source_into_target_and_dedupes() {
        let dir = std::env::temp_dir().join(format!("bili-merge-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("playlists.json");
        let file = PlaylistsFile {
            version: VERSION,
            playlists: vec![
                Playlist {
                    id: "a".to_owned(),
                    name: "A".to_owned(),
                    created_at: "1".to_owned(),
                    items: vec![entry("BV1a"), entry("BV1b"), entry("BV1a")],
                    cover: None,
                },
                Playlist {
                    id: "b".to_owned(),
                    name: "B".to_owned(),
                    created_at: "2".to_owned(),
                    items: vec![entry("BV1b"), entry("BV1c")],
                    cover: None,
                },
            ],
        };
        let guard = lock_storage().unwrap();
        write_playlists(&guard, &path, &file).unwrap();
        let result = merge_playlists_at(&guard, &path, "a", "b").unwrap();
        assert_eq!(result.added, 1);
        assert_eq!(result.duplicates, 2);
        let target = result.playlists.iter().find(|p| p.id == "b").unwrap();
        assert_eq!(target.items.len(), 3);
        assert!(target.items.iter().any(|item| item.is_video("BV1a")));
        assert!(target.items[0].is_video("BV1a"), "合并进来的曲目应在最前面");
        std::fs::remove_dir_all(&dir).ok();
    }
}
