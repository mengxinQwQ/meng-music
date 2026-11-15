mod matching;

use matching::{
    candidates_from_search_response, extract_keywords, judge_confidence, rank_candidates,
    should_skip_auto,
};
pub use matching::{Candidate, Confidence, MatchInput, ScoredCandidate};

use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
    time::Duration,
};

const LYRIC_API_BASE: &str = "https://api.vkeys.cn/v2";
const VIEW_DETAIL_URL: &str = "https://api.bilibili.com/x/web-interface/view/detail";
const REQUEST_TIMEOUT_SECS: u64 = 5;
const LYRICS_OFFSETS_FILE: &str = "lyrics-offsets.json";
const OFFSETS_VERSION: u32 = 1;
const LYRICS_BINDINGS_FILE: &str = "lyrics-bindings.json";
const BINDINGS_VERSION: u32 = 1;
const NEGATIVE_TTL_SECS: i64 = 7 * 24 * 3600;
const CACHE_VERSION: u32 = 1;
const LYRICS_CACHE_TTL_SECS: i64 = 30 * 24 * 3600;
const VIDEO_PAGES_CACHE_FILE: &str = "video-pages-cache.json";
const VIDEO_PAGES_CACHE_VERSION: u32 = 1;
const VIDEO_PAGES_TTL_SECS: i64 = 30 * 24 * 3600;
#[derive(Debug, Deserialize, Serialize)]
struct LyricsOffsetsFile {
    version: u32,
    offsets: HashMap<String, i64>,
}

impl Default for LyricsOffsetsFile {
    fn default() -> Self {
        Self {
            version: OFFSETS_VERSION,
            offsets: HashMap::new(),
        }
    }
}

impl crate::library::Versioned for LyricsOffsetsFile {
    fn version(&self) -> u32 {
        self.version
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lyrics {
    pub lrc: String,
    pub trans: String,
    pub has_lyric: bool,
}

#[derive(Debug, Deserialize, Serialize)]
struct CachedLyrics {
    version: u32,
    song_id: String,
    lrc: String,
    trans: String,
    cached_at: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PageMeta {
    pub cid: i64,
    pub page: i64,
    pub part: String,
    pub duration: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CachedVideoPages {
    pub videos: i64,
    pub pages: Vec<PageMeta>,
    pub cached_at: i64,
}

#[derive(Debug, Deserialize, Serialize)]
struct VideoPagesCacheFile {
    version: u32,
    entries: HashMap<String, CachedVideoPages>,
}

impl Default for VideoPagesCacheFile {
    fn default() -> Self {
        Self {
            version: VIDEO_PAGES_CACHE_VERSION,
            entries: HashMap::new(),
        }
    }
}

impl crate::library::Versioned for VideoPagesCacheFile {
    fn version(&self) -> u32 {
        self.version
    }
}

#[derive(Debug, Serialize)]
pub struct VideoMeta {
    pub title: String,
    pub desc: String,
    pub duration: i64,
    pub videos: i64,
    pub bgm_name: Option<String>,
    pub pages: Vec<PageMeta>,
    pub collection: Option<CollectionSummary>,
    // 供“粘贴 BV 后只展示结果行”的列表使用，避免额外再请求一次详情。
    pub uploader: String,
    pub thumbnail_url: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionSummary {
    pub id: i64,
    pub title: String,
    pub total: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionPage {
    pub items: Vec<crate::search::SearchVideo>,
    pub total: usize,
    pub has_more: bool,
    pub snapshot: Option<crate::library::entries::LibraryCollection>,
}

pub struct MatchOutcome {
    pub confidence: String,
    pub used_keyword: String,
    pub candidates: Vec<ScoredCandidate>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LyricsBinding {
    pub song_id: String,
    pub song_name: String,
    pub singer: String,
    pub source: String,
    pub confidence: f64,
    pub checked_at: i64,
}

#[derive(Debug, Deserialize, Serialize)]
struct LyricsBindingsFile {
    version: u32,
    bindings: HashMap<String, LyricsBinding>,
}

impl Default for LyricsBindingsFile {
    fn default() -> Self {
        Self {
            version: BINDINGS_VERSION,
            bindings: HashMap::new(),
        }
    }
}

impl crate::library::Versioned for LyricsBindingsFile {
    fn version(&self) -> u32 {
        self.version
    }
}

#[derive(Serialize)]
pub struct ResolveOutcome {
    pub status: String,
    pub song_id: String,
    pub song_name: String,
    pub singer: String,
    pub lyrics: Option<Lyrics>,
    pub offset_ms: i64,
    pub used_keyword: String,
    pub candidates: Vec<ScoredCandidate>,
}

#[derive(Deserialize)]
struct LyricApiResponse {
    code: i32,
    #[serde(default)]
    data: Option<LyricApiData>,
}

#[derive(Deserialize)]
struct LyricApiData {
    #[serde(default)]
    lrc: Option<String>,
    #[serde(default)]
    trans: Option<String>,
    #[serde(default)]
    yrc: Option<String>,
    #[serde(default)]
    roma: Option<String>,
}

#[derive(Deserialize)]
struct ViewDetailResponse {
    #[serde(default)]
    code: Option<i64>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    data: Option<ViewDetailData>,
}

#[derive(Deserialize)]
struct ViewDetailData {
    #[serde(default, rename = "View")]
    view: Option<ViewDetail>,
    #[serde(default, rename = "Tags")]
    tags: Option<Vec<ViewTag>>,
}

#[derive(Deserialize)]
struct ViewDetail {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    desc: Option<String>,
    #[serde(default)]
    duration: Option<i64>,
    #[serde(default)]
    videos: Option<i64>,
    #[serde(default)]
    pages: Option<Vec<ViewPage>>,
    #[serde(default)]
    ugc_season: Option<serde_json::Value>,
    #[serde(default)]
    owner: Option<serde_json::Value>,
    #[serde(default)]
    pic: Option<String>,
}

#[derive(Deserialize)]
struct ViewSeason {
    id: i64,
    title: String,
    ep_count: usize,
    #[serde(default)]
    sections: Vec<ViewSection>,
}

#[derive(Deserialize)]
struct ViewSection {
    episodes: Vec<ViewEpisode>,
}

#[derive(Deserialize)]
struct ViewEpisode {
    bvid: String,
    title: String,
    arc: ViewEpisodeArc,
}

#[derive(Deserialize)]
struct ViewEpisodeArc {
    pic: Option<String>,
    duration: Option<u64>,
    pubdate: Option<u64>,
    stat: Option<ViewEpisodeStat>,
}

#[derive(Deserialize)]
struct ViewEpisodeStat {
    view: Option<u64>,
}

#[derive(Deserialize)]
struct ViewPage {
    #[serde(default)]
    cid: Option<i64>,
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    part: Option<String>,
    #[serde(default)]
    duration: Option<i64>,
}

#[derive(Deserialize)]
struct ViewTag {
    #[serde(default)]
    tag_type: Option<String>,
    #[serde(default)]
    tag_name: Option<String>,
}

#[derive(Deserialize)]
struct SongSearchResponse {
    #[serde(default)]
    code: Option<i64>,
    #[serde(default)]
    data: Option<Vec<SongSearchItem>>,
}

#[derive(Deserialize)]
struct SongSearchItem {
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    song: Option<String>,
    #[serde(default)]
    singer: Option<String>,
    #[serde(default)]
    interval: Option<String>,
    #[serde(default)]
    grp: Option<Vec<SongSearchItem>>,
}

fn lyrics_cache_dir() -> Result<PathBuf, String> {
    let dir = crate::library::library_root()?.join("lyrics");
    fs::create_dir_all(&dir)
        .map_err(|error| format!("无法创建歌词缓存目录 {}：{error}", dir.display()))?;
    Ok(dir)
}

fn is_safe_song_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn read_lyrics_cache(song_id: &str) -> Option<Lyrics> {
    read_lyrics_cache_inner(song_id, false)
}

fn read_lyrics_cache_allow_expired(song_id: &str) -> Option<Lyrics> {
    read_lyrics_cache_inner(song_id, true)
}

fn read_lyrics_cache_inner(song_id: &str, allow_expired: bool) -> Option<Lyrics> {
    if !is_safe_song_id(song_id) {
        return None;
    }
    let path = lyrics_cache_dir().ok()?.join(format!("{song_id}.json"));
    let cached = serde_json::from_str::<CachedLyrics>(&fs::read_to_string(path).ok()?).ok()?;
    if cached.version != CACHE_VERSION
        || cached.song_id != song_id
        || cached.lrc.trim().is_empty()
        || (!allow_expired && unix_now().saturating_sub(cached.cached_at) >= LYRICS_CACHE_TTL_SECS)
    {
        return None;
    }
    Some(Lyrics {
        lrc: cached.lrc,
        trans: cached.trans,
        has_lyric: true,
    })
}

fn write_lyrics_cache(song_id: &str, lyrics: &Lyrics) {
    if !is_safe_song_id(song_id) || !lyrics.has_lyric || lyrics.lrc.trim().is_empty() {
        return;
    }

    let dir = match lyrics_cache_dir() {
        Ok(dir) => dir,
        Err(error) => {
            eprintln!("歌词缓存写入失败：{error}");
            return;
        }
    };
    let target = dir.join(format!("{song_id}.json"));
    let tmp = dir.join(format!("{song_id}.json.tmp"));
    let backup = dir.join(format!("{song_id}.old.json.tmp"));
    let cached = CachedLyrics {
        version: CACHE_VERSION,
        song_id: song_id.to_string(),
        lrc: lyrics.lrc.clone(),
        trans: lyrics.trans.clone(),
        cached_at: unix_now(),
    };
    let result = (|| -> Result<(), String> {
        let json = serde_json::to_vec_pretty(&cached)
            .map_err(|error| format!("歌词缓存序列化失败：{error}"))?;
        fs::write(&tmp, json).map_err(|error| format!("无法写入 {}：{error}", tmp.display()))?;
        if target.exists() {
            if backup.exists() {
                fs::remove_file(&backup)
                    .map_err(|error| format!("无法清理 {}：{error}", backup.display()))?;
            }
            fs::rename(&target, &backup)
                .map_err(|error| format!("无法备份 {}：{error}", target.display()))?;
        }
        if let Err(error) = fs::rename(&tmp, &target) {
            if backup.exists() {
                let _ = fs::rename(&backup, &target);
            }
            return Err(format!("无法保存歌词缓存 {}：{error}", target.display()));
        }
        if backup.exists() {
            let _ = fs::remove_file(backup);
        }
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&tmp);
        eprintln!("歌词缓存写入失败：{error}");
    }
}

/// 网易云兜底：按「歌名 [歌手]」搜索，挑名字最像且有歌词的一条。
/// 返回 (song_id, name, singer, lyrics)。
async fn netease_fallback(
    keyword: &str,
    expected_name: &str,
) -> Option<(String, String, String, Lyrics)> {
    let candidates = search_netease_songs(keyword).await;
    if candidates.is_empty() {
        return None;
    }
    let expected = expected_name.trim();
    // 按名字相似度排序，最多试 3 条，避免一次点选发起太多请求。
    let mut ranked: Vec<(f64, Candidate)> = candidates
        .into_iter()
        .map(|candidate| (similarity_ratio(expected, &candidate.name), candidate))
        .collect();
    ranked.sort_by(|left, right| right.0.total_cmp(&left.0));
    for (score, candidate) in ranked.into_iter().take(3) {
        if score < 0.5 {
            break;
        }
        let Some(real_id) = candidate.song_id.strip_prefix("ne-") else {
            continue;
        };
        if let Ok(lyrics) = fetch_netease_lyrics(real_id).await {
            if usable_lyrics(&lyrics) {
                return Some((candidate.song_id, candidate.name, candidate.singer, lyrics));
            }
        }
    }
    None
}

/// 粗略的名字相似度：去掉标点后按二元组重合度算（与匹配模块一致的口径）。
fn similarity_ratio(left: &str, right: &str) -> f64 {
    let normalize = |value: &str| -> Vec<char> {
        value
            .chars()
            .map(|character| {
                if ('\u{FF01}'..='\u{FF5E}').contains(&character) {
                    char::from_u32(character as u32 - 0xFEE0).unwrap_or(character)
                } else {
                    character
                }
            })
            .flat_map(char::to_lowercase)
            .filter(|character| character.is_alphanumeric())
            .collect()
    };
    let left = normalize(left);
    let right = normalize(right);
    if left.len() < 2 || right.len() < 2 {
        return if left == right { 1.0 } else { 0.0 };
    }
    let pairs = |value: &[char]| -> std::collections::HashSet<(char, char)> {
        value.windows(2).map(|pair| (pair[0], pair[1])).collect()
    };
    let left_pairs = pairs(&left);
    let right_pairs = pairs(&right);
    2.0 * left_pairs.intersection(&right_pairs).count() as f64
        / (left_pairs.len() + right_pairs.len()) as f64
}

pub async fn fetch_lyrics_by_id(song_id: String) -> Result<Lyrics, String> {
    // 网易云搜索出来的候选带 ne- 前缀，走网易云取词（缓存键仍是 netease-<id>）。
    if let Some(real_id) = song_id.strip_prefix("ne-") {
        return fetch_netease_lyrics(&real_id.to_owned()).await;
    }
    if let Some(lyrics) = read_lyrics_cache(&song_id) {
        return Ok(lyrics);
    }

    let result = async {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
            .build()
            .map_err(|error| format!("无法创建歌词请求客户端：{error}"))?;
        let url = format!(
            "{LYRIC_API_BASE}/music/tencent/lyric?id={}",
            utf8_percent_encode(&song_id, NON_ALPHANUMERIC)
        );

        let response = match client.get(&url).send().await {
            Ok(response) => response,
            Err(error) if error.is_timeout() || error.is_connect() || error.is_request() => client
                .get(&url)
                .send()
                .await
                .map_err(|error| format!("歌词请求失败：{error}"))?,
            Err(error) => return Err(format!("歌词请求失败：{error}")),
        };
        if !response.status().is_success() {
            return Ok(no_lyrics());
        }

        let response = response
            .json::<LyricApiResponse>()
            .await
            .map_err(|error| format!("歌词服务响应解析失败：{error}"))?;
        Ok(lyrics_from_response(response))
    }
    .await;

    match result {
        Ok(lyrics) => {
            write_lyrics_cache(&song_id, &lyrics);
            Ok(lyrics)
        }
        Err(error) => read_lyrics_cache_allow_expired(&song_id).ok_or(error),
    }
}

fn video_detail_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|error| format!("无法创建视频元数据请求客户端：{error}"))
}

fn video_detail_request(client: &reqwest::Client, url: &str) -> reqwest::RequestBuilder {
    client
        .get(url)
        .header(
            reqwest::header::USER_AGENT,
            bilibili_music_core::DESKTOP_USER_AGENT,
        )
        .header(
            reqwest::header::REFERER,
            bilibili_music_core::BILIBILI_REFERER,
        )
}

fn video_detail_url(endpoint: &str, bvid: &str) -> String {
    format!(
        "{endpoint}?bvid={}",
        utf8_percent_encode(bvid, NON_ALPHANUMERIC)
    )
}

pub async fn fetch_video_meta(bvid: &str) -> Result<VideoMeta, String> {
    let client = video_detail_client()?;
    fetch_video_meta_url(&client, &video_detail_url(VIEW_DETAIL_URL, bvid)).await
}

async fn fetch_video_meta_url(client: &reqwest::Client, url: &str) -> Result<VideoMeta, String> {
    // Preserve the metadata/lyrics request behavior from 26818b12; collections use the strict path below.
    let mut retried = false;
    let response = loop {
        match video_detail_request(client, url).send().await {
            Ok(response) if response.status().is_success() => {
                match response.json::<ViewDetailResponse>().await {
                    Ok(response) => break response,
                    Err(error)
                        if !retried
                            && (error.is_timeout() || error.is_connect() || error.is_body()) =>
                    {
                        retried = true;
                    }
                    Err(error) => return Err(format!("视频元数据响应解析失败：{error}")),
                }
            }
            Ok(response) => return Err(format!("视频元数据请求失败：HTTP {}", response.status())),
            Err(error)
                if !retried && (error.is_timeout() || error.is_connect() || error.is_request()) =>
            {
                retried = true;
            }
            Err(error) => return Err(format!("视频元数据请求失败：{error}")),
        }
    };
    video_meta_from_response(response)
}

pub async fn fetch_collection(
    bvid: &str,
    id: i64,
) -> Result<(CollectionSummary, Vec<crate::search::SearchVideo>, String), String> {
    let client = video_detail_client().map_err(|_| "无法创建视频详情请求客户端".to_owned())?;
    let response = fetch_view_detail(&client, bvid).await?;
    collection_from_response(response, id)
}

fn collection_from_response(
    response: ViewDetailResponse,
    id: i64,
) -> Result<(CollectionSummary, Vec<crate::search::SearchVideo>, String), String> {
    let view = response
        .data
        .and_then(|data| data.view)
        .ok_or("视频详情缺少 View")?;
    let raw_season = view.ugc_season.ok_or("该视频没有合集")?;
    let cover = raw_season
        .get("cover")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let season: ViewSeason =
        serde_json::from_value(raw_season).map_err(|_| "合集详情格式异常".to_owned())?;
    if season.id != id {
        return Err("合集已变化，请重新展开".to_owned());
    }
    let summary = season.summary();
    if !season.is_complete() {
        return Err("合集详情未返回完整列表，请稍后重试".to_owned());
    }
    let uploader = view
        .owner
        .as_ref()
        .and_then(|owner| owner.get("name"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let items: Result<Vec<_>, String> = season
        .sections
        .into_iter()
        .flat_map(|section| section.episodes)
        .map(|episode| {
            if !episode.bvid.starts_with("BV") || episode.bvid.len() != 12 {
                return Err("合集详情包含无效的 BV 号".to_owned());
            }
            Ok(crate::search::SearchVideo {
                bvid: episode.bvid,
                title: episode.title,
                uploader: uploader.to_owned(),
                thumbnail_url: episode.arc.pic.unwrap_or_default(),
                duration_seconds: episode.arc.duration.unwrap_or_default(),
                play_count: episode.arc.stat.and_then(|stat| stat.view),
                pubdate: episode.arc.pubdate,
            })
        })
        .collect();
    Ok((summary, items?, cover))
}

pub fn collection_page(
    items: &[crate::search::SearchVideo],
    page: u32,
) -> Result<CollectionPage, String> {
    if page == 0 {
        return Err("合集页码必须大于 0".to_owned());
    }
    let start = (page as usize - 1).saturating_mul(20);
    let end = start.saturating_add(20).min(items.len());
    Ok(CollectionPage {
        items: items.get(start..end).unwrap_or(&[]).to_vec(),
        total: items.len(),
        has_more: end < items.len(),
        snapshot: None,
    })
}

async fn fetch_view_detail(
    client: &reqwest::Client,
    bvid: &str,
) -> Result<ViewDetailResponse, String> {
    if bvid.len() != 12
        || !bvid.starts_with("BV")
        || !bvid[2..].bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        return Err("无效的 BV 号".to_owned());
    }
    fetch_view_detail_url(client, &video_detail_url(VIEW_DETAIL_URL, bvid)).await
}

async fn fetch_view_detail_url(
    client: &reqwest::Client,
    url: &str,
) -> Result<ViewDetailResponse, String> {
    let mut retried = false;
    let response = loop {
        match video_detail_request(client, url).send().await {
            Ok(response) => break response,
            Err(error)
                if !retried && (error.is_timeout() || error.is_connect() || error.is_request()) =>
            {
                retried = true
            }
            Err(_) => return Err("视频详情请求失败，请检查网络后重试".to_owned()),
        }
    };
    if response.status().as_u16() == 412 {
        return Err("B站拒绝了视频详情请求（HTTP 412），请稍后再试".to_owned());
    }
    if !response.status().is_success() {
        return Err(format!("视频详情请求失败：HTTP {}", response.status()));
    }
    let envelope = response
        .json::<ViewDetailResponse>()
        .await
        .map_err(|_| "视频详情响应无法解析".to_owned())?;
    if envelope.code == Some(-412) {
        return Err("B站拒绝了视频详情请求（code -412），请稍后再试".to_owned());
    }
    if envelope.code != Some(0) {
        return Err(format!(
            "B站视频详情接口返回错误（code {}）",
            envelope.code.unwrap_or(-1)
        ));
    }
    Ok(envelope)
}

#[tauri::command]
pub fn get_cached_video_pages(
    bvids: Vec<String>,
) -> Result<HashMap<String, CachedVideoPages>, String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    let Ok(path) = video_pages_cache_path() else {
        return Ok(HashMap::new());
    };
    let Ok(file) = crate::library::read_json_or_default::<VideoPagesCacheFile>(guard, &path) else {
        return Ok(HashMap::new());
    };
    Ok(fresh_video_pages_entries(file, bvids, unix_now()))
}

pub fn cache_video_pages(bvid: String, videos: i64, pages: Vec<PageMeta>) -> Result<(), String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    if bvid.trim().is_empty() || videos < 1 {
        return Ok(());
    }
    let path = video_pages_cache_path()?;
    let mut file = crate::library::read_json_or_default::<VideoPagesCacheFile>(guard, &path)
        .unwrap_or_default();
    file.entries.insert(
        bvid.trim().to_owned(),
        CachedVideoPages {
            videos,
            pages,
            cached_at: unix_now(),
        },
    );
    crate::library::write_json_atomic(guard, &path, &file)
}

#[tauri::command]
pub fn clear_video_pages_cache() -> Result<u32, String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    let path = video_pages_cache_path()?;
    let count = crate::library::read_json_or_default::<VideoPagesCacheFile>(guard, &path)
        .unwrap_or_default()
        .entries
        .len()
        .min(u32::MAX as usize) as u32;
    crate::library::write_json_atomic(guard, &path, &VideoPagesCacheFile::default())?;
    Ok(count)
}

fn video_pages_cache_path() -> Result<PathBuf, String> {
    Ok(crate::library::library_root()?.join(VIDEO_PAGES_CACHE_FILE))
}

fn fresh_video_pages_entries(
    file: VideoPagesCacheFile,
    bvids: Vec<String>,
    now: i64,
) -> HashMap<String, CachedVideoPages> {
    let requested = bvids
        .into_iter()
        .map(|bvid| bvid.trim().to_owned())
        .filter(|bvid| !bvid.is_empty())
        .collect::<HashSet<_>>();
    file.entries
        .into_iter()
        .filter(|(bvid, entry)| {
            requested.contains(bvid) && now.saturating_sub(entry.cached_at) < VIDEO_PAGES_TTL_SECS
        })
        .collect()
}

fn video_meta_from_response(response: ViewDetailResponse) -> Result<VideoMeta, String> {
    let code = response.code.unwrap_or(-1);
    if code != 0 {
        return Err(format!(
            "B站视频元数据接口返回错误（code {code}）：{}",
            response.message.unwrap_or_else(|| "未知错误".to_string())
        ));
    }

    let data = response
        .data
        .ok_or_else(|| "B站视频元数据响应缺少 data".to_string())?;
    let view = data
        .view
        .ok_or_else(|| "B站视频元数据响应缺少 View".to_string())?;
    let bgm_name = data
        .tags
        .unwrap_or_default()
        .into_iter()
        .find(|tag| tag.tag_type.as_deref() == Some("bgm"))
        .and_then(|tag| tag.tag_name)
        .and_then(|name| {
            let name = name.trim();
            name.strip_prefix("发现《")
                .and_then(|name| name.strip_suffix('》'))
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
        });
    let collection = view
        .ugc_season
        .and_then(|value| serde_json::from_value::<ViewSeason>(value).ok())
        .filter(ViewSeason::is_complete)
        .map(|season| season.summary())
        .filter(|season| season.total > 1);
    let pages = view
        .pages
        .unwrap_or_default()
        .into_iter()
        .map(|page| PageMeta {
            cid: page.cid.unwrap_or_default(),
            page: page.page.unwrap_or_default(),
            part: page.part.unwrap_or_default(),
            duration: page.duration.unwrap_or_default(),
        })
        .collect();

    Ok(VideoMeta {
        title: view.title.unwrap_or_default(),
        desc: view.desc.unwrap_or_default(),
        duration: view.duration.unwrap_or_default(),
        videos: view.videos.unwrap_or_default(),
        bgm_name,
        pages,
        collection,
        uploader: view
            .owner
            .as_ref()
            .and_then(|owner| owner.get("name"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        thumbnail_url: view.pic.unwrap_or_default(),
    })
}

impl ViewSeason {
    fn is_complete(&self) -> bool {
        self.id > 0
            && !self.title.trim().is_empty()
            && self.ep_count > 0
            && !self.sections.is_empty()
            && self
                .sections
                .iter()
                .all(|section| !section.episodes.is_empty())
            && self
                .sections
                .iter()
                .map(|section| section.episodes.len())
                .sum::<usize>()
                == self.ep_count
    }

    fn summary(&self) -> CollectionSummary {
        CollectionSummary {
            id: self.id,
            title: self.title.clone(),
            total: self.ep_count,
        }
    }
}

async fn search_songs(keyword: &str) -> Result<Vec<Candidate>, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
        .build()
        .map_err(|error| format!("无法创建歌曲搜索请求客户端：{error}"))?;
    let url = format!(
        "{LYRIC_API_BASE}/music/tencent/search/song?word={}",
        utf8_percent_encode(keyword, NON_ALPHANUMERIC)
    );

    let response = match client.get(&url).send().await {
        Ok(response) => response,
        Err(error) if error.is_timeout() || error.is_connect() || error.is_request() => client
            .get(&url)
            .send()
            .await
            .map_err(|error| format!("歌曲搜索请求失败：{error}"))?,
        Err(error) => return Err(format!("歌曲搜索请求失败：{error}")),
    };
    if !response.status().is_success() {
        return Err(format!("歌曲搜索请求失败：HTTP {}", response.status()));
    }

    let response = response
        .json::<SongSearchResponse>()
        .await
        .map_err(|error| format!("歌曲搜索响应解析失败：{error}"))?;
    Ok(candidates_from_search_response(response))
}

/// 网易云搜索：补 QQ 曲库覆盖不到的歌。返回的 song_id 带 `ne-` 前缀，取词时按前缀分流。
async fn search_netease_songs(keyword: &str) -> Vec<Candidate> {
    const NETEASE_SEARCH: &str = "https://music.163.com/api/search/get";
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
        .build()
    else {
        return Vec::new();
    };
    let url = format!(
        "{NETEASE_SEARCH}?s={}&type=1&limit=20&offset=0",
        utf8_percent_encode(keyword, NON_ALPHANUMERIC)
    );
    let response = client
        .get(&url)
        .header(reqwest::header::REFERER, "https://music.163.com/")
        .header(
            reqwest::header::USER_AGENT,
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36",
        )
        .send()
        .await;
    let Ok(response) = response else {
        return Vec::new();
    };
    if !response.status().is_success() {
        return Vec::new();
    }
    let Ok(body) = response.json::<serde_json::Value>().await else {
        return Vec::new();
    };
    let Some(songs) = body
        .get("result")
        .and_then(|result| result.get("songs"))
        .and_then(serde_json::Value::as_array)
    else {
        return Vec::new();
    };
    let mut candidates = Vec::new();
    for song in songs.iter().take(20) {
        let Some(id) = song.get("id").and_then(serde_json::Value::as_i64) else {
            continue;
        };
        let name = song
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        if name.is_empty() {
            continue;
        }
        let singer = song
            .get("artists")
            .and_then(serde_json::Value::as_array)
            .map(|artists| {
                artists
                    .iter()
                    .filter_map(|artist| artist.get("name").and_then(serde_json::Value::as_str))
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .unwrap_or_default();
        let duration = song
            .get("duration")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_default()
            / 1000;
        candidates.push(Candidate {
            song_id: format!("ne-{id}"),
            name,
            singer,
            duration,
        });
    }
    candidates
}

pub async fn match_song(input: MatchInput) -> Result<MatchOutcome, String> {
    if should_skip_auto(&input) {
        return Ok(MatchOutcome {
            confidence: "skip".to_string(),
            used_keyword: String::new(),
            candidates: Vec::new(),
        });
    }

    let mut attempted = 0;
    let mut successful_search = false;
    let mut last_error = None;
    let mut best: Option<(f64, String, Confidence, Vec<ScoredCandidate>)> = None;

    for keyword in extract_keywords(&input).into_iter().take(3) {
        attempted += 1;
        let mut candidates = match search_songs(&keyword).await {
            Ok(candidates) => {
                successful_search = true;
                candidates
            }
            Err(error) => {
                last_error = Some(format!("关键词“{keyword}”搜索失败：{error}"));
                continue;
            }
        };
        // QQ 曲库对 B站常见曲目覆盖不全，再补一份网易云搜索结果（id 加 ne- 前缀）。
        candidates.extend(search_netease_songs(&keyword).await);
        let mut ranked = rank_candidates(&input, &keyword, candidates);
        if ranked.is_empty() {
            continue;
        }

        let confidence = judge_confidence(&input, &ranked);
        if confidence == Confidence::High {
            ranked.truncate(8);
            return Ok(MatchOutcome {
                confidence: "high".to_string(),
                used_keyword: keyword,
                candidates: ranked,
            });
        }

        let top_score = ranked[0].score;
        if best
            .as_ref()
            .is_none_or(|(score, _, _, _)| top_score > *score)
        {
            ranked.truncate(8);
            best = Some((top_score, keyword, confidence, ranked));
        }
    }

    if attempted > 0 && !successful_search {
        return Err(last_error.unwrap_or_else(|| "所有关键词搜索均失败".to_string()));
    }
    if let Some((_, used_keyword, confidence, candidates)) = best {
        return Ok(MatchOutcome {
            confidence: match confidence {
                Confidence::High => "high",
                Confidence::Medium => "medium",
                Confidence::Low => "low",
                Confidence::Skip => "skip",
            }
            .to_string(),
            used_keyword,
            candidates,
        });
    }
    Ok(MatchOutcome {
        confidence: "low".to_string(),
        used_keyword: String::new(),
        candidates: Vec::new(),
    })
}

/// 歌词里是否真的有带时间轴的行。只有「作词 : xxx」这类版权行的返回视为没有歌词。
fn has_timed_lyrics(lrc: &str) -> bool {
    lrc.lines().any(|line| {
        let line = line.trim_start();
        let Some(rest) = line.strip_prefix('[') else {
            return false;
        };
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        (1..=2).contains(&digits) && rest[digits..].starts_with(':')
    })
}

/// 版权/制作信息行（作词 : xxx），对播放没用。
fn is_credit_line(line: &str) -> bool {
    const CREDITS: &[&str] = &[
        "作词",
        "作曲",
        "编曲",
        "制作人",
        "监制",
        "混音",
        "母带",
        "吉他",
        "贝斯",
        "鼓",
        "和声",
        "录音",
        "配唱",
        "封面",
        "发行",
        "出品",
        "策划",
        "词",
        "曲",
        "op",
        "sp",
        "出品人",
        "统筹",
        "人声",
        "调教",
    ];
    let line = line.trim();
    if line.is_empty() {
        return true;
    }
    let Some((left, _)) = line.split_once([':', '：']) else {
        return false;
    };
    let key = left.trim().to_lowercase();
    CREDITS.iter().any(|credit| key == *credit)
}

/// 有实际内容（非版权行）的行数。
fn text_line_count(lrc: &str) -> usize {
    lrc.lines().filter(|line| !is_credit_line(line)).count()
}

/// 拿到的歌词是否可用：有内容，且有带时间轴的行或至少两行正文（无时间轴可按全文显示）。
fn usable_lyrics(lyrics: &Lyrics) -> bool {
    lyrics.has_lyric
        && !lyrics.lrc.trim().is_empty()
        && (has_timed_lyrics(&lyrics.lrc) || text_line_count(&lyrics.lrc) >= 2)
}

/// 无时间轴的歌词（网易云常见）按行数均匀铺到整首时长上，至少能滚动着看。
/// 返回 None 表示本来就有时间轴或内容不足。
fn sync_unsynced_lyrics(lrc: &str, duration_seconds: i64) -> Option<String> {
    if has_timed_lyrics(lrc) {
        return None;
    }
    let lines: Vec<&str> = lrc
        .lines()
        .map(str::trim)
        .filter(|line| !is_credit_line(line))
        .collect();
    if lines.len() < 2 {
        return None;
    }
    let duration = if duration_seconds > 20 {
        duration_seconds as f64
    } else {
        lines.len() as f64 * 6.0
    };
    let step = ((duration - 2.0).max(1.0)) / lines.len() as f64;
    let mut synced = String::new();
    for (index, line) in lines.iter().enumerate() {
        let seconds = 2.0 + step * index as f64;
        let minutes = (seconds / 60.0).floor() as i64;
        let rest = seconds - minutes as f64 * 60.0;
        synced.push_str(&format!("[{minutes:02}:{rest:05.2}]"));
        synced.push_str(line);
        synced.push('\n');
    }
    Some(synced)
}

/// 视频时长（找不到就用 0，按行数估算）。
async fn video_duration_seconds(bvid: &str, cid: i64) -> i64 {
    let Ok(meta) = fetch_video_meta(bvid).await else {
        return 0;
    };
    meta.pages
        .iter()
        .find(|page| page.cid == cid)
        .map(|page| page.duration)
        .unwrap_or(meta.duration)
}

/// 没有时间轴时先用视频时长把行铺开。
async fn ensure_synced(lyrics: Lyrics, bvid: &str, cid: i64) -> Lyrics {
    if has_timed_lyrics(&lyrics.lrc) {
        return lyrics;
    }
    let duration = video_duration_seconds(bvid, cid).await;
    with_synced_lyrics(lyrics, duration)
}

/// 统一补时间轴：返回可直接显示的歌词。
fn with_synced_lyrics(mut lyrics: Lyrics, duration_seconds: i64) -> Lyrics {
    if let Some(synced) = sync_unsynced_lyrics(&lyrics.lrc, duration_seconds) {
        lyrics.lrc = synced;
    }
    lyrics
}

fn lyrics_from_response(response: LyricApiResponse) -> Lyrics {
    let Some(data) = response.data.filter(|_| response.code == 200) else {
        return no_lyrics();
    };
    let lrc = data.lrc.unwrap_or_default();
    if lrc.trim().is_empty() {
        return no_lyrics();
    }
    let _ = (data.yrc, data.roma);
    Lyrics {
        lrc,
        trans: data.trans.unwrap_or_default(),
        has_lyric: true,
    }
}

const NETEASE_LYRIC_URL: &str = "https://music.163.com/api/song/lyric";
const NETEASE_REFERER: &str = "https://music.163.com/";
const NETEASE_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36";

#[derive(Debug, Deserialize)]
struct NeteaseLyricBody {
    #[serde(default)]
    lyric: Option<String>,
}

#[derive(Debug, Deserialize)]
struct NeteaseLyricResponse {
    #[serde(default)]
    lrc: Option<NeteaseLyricBody>,
    #[serde(default)]
    tlyric: Option<NeteaseLyricBody>,
}

fn netease_cache_key(song_id: &str) -> String {
    format!("netease-{song_id}")
}

/// 网易云歌词：按歌曲 ID 直接取，带翻译；结果写进同一份歌词缓存。
pub(crate) async fn fetch_netease_lyrics(song_id: &str) -> Result<Lyrics, String> {
    let key = netease_cache_key(song_id);
    if let Some(lyrics) = read_lyrics_cache(&key) {
        return Ok(lyrics);
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
        .build()
        .map_err(|error| format!("无法创建歌词请求客户端：{error}"))?;
    let url = format!(
        "{NETEASE_LYRIC_URL}?id={}&lv=-1&kv=-1&tv=-1",
        utf8_percent_encode(song_id, NON_ALPHANUMERIC)
    );
    let response = client
        .get(&url)
        .header(reqwest::header::REFERER, NETEASE_REFERER)
        .header(reqwest::header::USER_AGENT, NETEASE_USER_AGENT)
        .send()
        .await
        .map_err(|error| format!("网易云歌词请求失败：{error}"))?;
    if !response.status().is_success() {
        return Ok(no_lyrics());
    }
    let parsed = response
        .json::<NeteaseLyricResponse>()
        .await
        .map_err(|error| format!("网易云歌词解析失败：{error}"))?;
    let lrc = parsed.lrc.and_then(|body| body.lyric).unwrap_or_default();
    let trans = parsed
        .tlyric
        .and_then(|body| body.lyric)
        .unwrap_or_default();
    if lrc.trim().is_empty() {
        return Ok(no_lyrics());
    }
    let lyrics = Lyrics {
        lrc,
        trans,
        has_lyric: true,
    };
    write_lyrics_cache(&key, &lyrics);
    Ok(lyrics)
}

fn no_lyrics() -> Lyrics {
    Lyrics {
        lrc: String::new(),
        trans: String::new(),
        has_lyric: false,
    }
}

#[tauri::command]
pub async fn get_lyrics_by_id(song_id: String) -> Result<Lyrics, String> {
    fetch_lyrics_by_id(song_id).await
}

#[tauri::command]
pub async fn search_lyrics_songs(keyword: String) -> Result<Vec<Candidate>, String> {
    if keyword.trim().is_empty() {
        return Ok(Vec::new());
    }
    // 手动搜索同时给两个曲库：QQ 有条目却拿不到歌词时，可以直接选网易云那条。
    let mut candidates = search_songs(&keyword).await.unwrap_or_default();
    candidates.extend(search_netease_songs(&keyword).await);
    // 去重（同名同歌手同时长视为同一条），网易云结果排前面，再按与关键词的相似度排序。
    let mut seen = std::collections::HashSet::new();
    candidates.retain(|candidate| {
        seen.insert((
            candidate.name.to_lowercase(),
            candidate.singer.to_lowercase(),
            candidate.duration,
        ))
    });
    candidates.sort_by(|left, right| {
        let left_ne = left.song_id.starts_with("ne-");
        let right_ne = right.song_id.starts_with("ne-");
        right_ne.cmp(&left_ne).then_with(|| {
            similarity_ratio(&keyword, &right.name)
                .total_cmp(&similarity_ratio(&keyword, &left.name))
        })
    });
    candidates.truncate(30);
    Ok(candidates)
}

/// 导入/匹配完成后批量取词：结果写进歌词缓存，之后播放就不用再等网络。
#[tauri::command]
pub async fn prefetch_lyrics(bvids: Vec<String>) -> Result<u32, String> {
    let mut fetched = 0u32;
    for bvid in bvids.iter().take(300) {
        let got = if let Some(song_id) = bvid.strip_prefix("netease:") {
            fetch_netease_lyrics(song_id)
                .await
                .map(|lyrics| lyrics.has_lyric)
                .unwrap_or(false)
        } else if bvid.starts_with("qq:") {
            false
        } else {
            match resolve_lyrics(bvid, 1, false).await {
                Ok(outcome) => outcome
                    .lyrics
                    .map(|lyrics| lyrics.has_lyric)
                    .unwrap_or(false),
                Err(_) => false,
            }
        };
        if got {
            fetched += 1;
        }
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    }
    Ok(fetched)
}

#[tauri::command]
pub async fn clear_lyrics_cache() -> Result<u32, String> {
    let dir = crate::library::library_root()?.join("lyrics");
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => {
            return Err(format!("无法读取歌词缓存目录 {}：{error}", dir.display()));
        }
    };
    let mut removed = 0u32;
    for entry in entries {
        let entry = entry.map_err(|error| format!("无法读取歌词缓存目录项：{error}"))?;
        if !entry
            .file_type()
            .map_err(|error| format!("无法读取歌词缓存文件类型：{error}"))?
            .is_file()
        {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.ends_with(".json") || name.ends_with(".json.tmp") {
            fs::remove_file(entry.path())
                .map_err(|error| format!("无法删除歌词缓存文件 {name}：{error}"))?;
            removed = removed.saturating_add(1);
        }
    }
    Ok(removed)
}

fn offsets_path() -> Result<PathBuf, String> {
    Ok(crate::library::library_root()?.join(LYRICS_OFFSETS_FILE))
}

fn offset_key(bvid: &str, cid: i64) -> String {
    format!("{}:{}", bvid.trim(), cid)
}

#[tauri::command]
pub async fn get_lyrics_offset(bvid: String, cid: i64) -> Result<i64, String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    let file = crate::library::read_json_or_default::<LyricsOffsetsFile>(guard, &offsets_path()?)?;
    Ok(file
        .offsets
        .get(&offset_key(&bvid, cid))
        .copied()
        .unwrap_or(0))
}

#[tauri::command]
pub async fn set_lyrics_offset(bvid: String, cid: i64, offset_ms: i64) -> Result<(), String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    if bvid.trim().is_empty() || cid <= 0 {
        return Ok(());
    }

    let path = offsets_path()?;
    let mut file = crate::library::read_json_or_default::<LyricsOffsetsFile>(guard, &path)?;
    let key = offset_key(&bvid, cid);
    if offset_ms == 0 {
        file.offsets.remove(&key);
    } else {
        file.offsets.insert(key, offset_ms);
    }
    crate::library::write_json_atomic(guard, &path, &file)
}

fn bindings_path() -> Result<PathBuf, String> {
    Ok(crate::library::library_root()?.join(LYRICS_BINDINGS_FILE))
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs().min(i64::MAX as u64) as i64)
}

fn write_binding(
    guard: &crate::storage::StorageGuard,
    bvid: &str,
    cid: i64,
    binding: LyricsBinding,
) -> Result<(), String> {
    if bvid.trim().is_empty() || cid <= 0 {
        return Ok(());
    }
    let path = bindings_path()?;
    let mut file = crate::library::read_json_or_default::<LyricsBindingsFile>(guard, &path)?;
    file.bindings.insert(offset_key(bvid, cid), binding);
    crate::library::write_json_atomic(guard, &path, &file)
}

#[tauri::command]
pub async fn get_lyrics_binding(bvid: String, cid: i64) -> Result<Option<LyricsBinding>, String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    if bvid.trim().is_empty() || cid <= 0 {
        return Ok(None);
    }
    let file =
        crate::library::read_json_or_default::<LyricsBindingsFile>(guard, &bindings_path()?)?;
    Ok(file.bindings.get(&offset_key(&bvid, cid)).cloned())
}

#[tauri::command]
pub async fn set_lyrics_binding(
    bvid: String,
    cid: i64,
    song_id: String,
    song_name: String,
    singer: String,
) -> Result<(), String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    write_binding(
        guard,
        &bvid,
        cid,
        LyricsBinding {
            song_id,
            song_name,
            singer,
            source: "manual".to_string(),
            confidence: 1.0,
            checked_at: unix_now(),
        },
    )
}

#[tauri::command]
pub async fn clear_lyrics_binding(bvid: String, cid: i64) -> Result<(), String> {
    let storage_guard = crate::storage::lock_storage()?;
    let guard = &storage_guard;
    if bvid.trim().is_empty() || cid <= 0 {
        return Ok(());
    }
    let path = bindings_path()?;
    let mut file = crate::library::read_json_or_default::<LyricsBindingsFile>(guard, &path)?;
    if file.bindings.remove(&offset_key(&bvid, cid)).is_none() {
        return Ok(());
    }
    crate::library::write_json_atomic(guard, &path, &file)
}

fn negative_binding_is_fresh(binding: &LyricsBinding, now: i64) -> bool {
    binding.song_id.is_empty()
        && binding.source == "none"
        && now.saturating_sub(binding.checked_at) < NEGATIVE_TTL_SECS
}

fn empty_resolve_outcome(status: &str, offset_ms: i64) -> ResolveOutcome {
    ResolveOutcome {
        status: status.to_string(),
        song_id: String::new(),
        song_name: String::new(),
        singer: String::new(),
        lyrics: None,
        offset_ms,
        used_keyword: String::new(),
        candidates: Vec::new(),
    }
}

fn lyric_match_input(meta: VideoMeta, cid: i64) -> MatchInput {
    let page = meta.pages.iter().find(|page| page.cid == cid);
    let page_part = page.map(|page| page.part.clone());
    let page_duration = page.map_or(meta.duration, |page| page.duration);
    MatchInput {
        title: meta.title,
        desc: meta.desc,
        bgm_name: meta.bgm_name,
        videos: meta.videos,
        page_part,
        page_duration,
    }
}

/// 导入时记录过「B站 视频 ↔ 网易云/QQ 歌曲」的映射：直接按记录里的歌曲 id 取词。
/// 同步读取「B站 视频 ↔ 外部歌曲」记录（存储锁不跨 await）。
fn lookup_external_record(bvid: &str) -> Option<(String, String, String, Vec<String>)> {
    let guard = crate::storage::lock_storage().ok()?;
    let path = crate::library::external_matches_path(&guard).ok()?;
    let records = crate::sources::store::all(&guard, &path).ok()?;
    let record = records
        .iter()
        .find(|record| record.bvid.eq_ignore_ascii_case(bvid))?;
    Some((
        record.source.clone(),
        record.song_id.clone(),
        record.title.clone(),
        record.artists.clone(),
    ))
}

async fn resolve_from_external_record(
    bvid: &str,
    cid: i64,
    offset_ms: i64,
) -> Option<ResolveOutcome> {
    let (source, record_song_id, title, artists) = lookup_external_record(bvid)?;
    let song_id = record_song_id.trim();
    if song_id.is_empty() {
        return None;
    }
    let (lyrics, binding_song_id) = if source == "netease" {
        (
            fetch_netease_lyrics(song_id).await.ok(),
            format!("ne-{song_id}"),
        )
    } else if source == "qq" {
        (
            fetch_lyrics_by_id(song_id.to_owned()).await.ok(),
            song_id.to_owned(),
        )
    } else {
        return None;
    };
    let lyrics = lyrics.filter(usable_lyrics)?;
    let lyrics = ensure_synced(lyrics, bvid, cid).await;
    if let Ok(guard) = crate::storage::lock_storage() {
        let _ = write_binding(
            &guard,
            bvid,
            cid,
            LyricsBinding {
                song_id: binding_song_id.clone(),
                song_name: title.clone(),
                singer: artists.join("/"),
                source: "external".to_string(),
                confidence: 0.98,
                checked_at: unix_now(),
            },
        );
    }
    Some(ResolveOutcome {
        status: "bound".to_string(),
        song_id: binding_song_id,
        song_name: title,
        singer: artists.join("/"),
        lyrics: Some(lyrics),
        offset_ms,
        used_keyword: String::new(),
        candidates: Vec::new(),
    })
}

pub async fn resolve_lyrics(bvid: &str, cid: i64, force: bool) -> Result<ResolveOutcome, String> {
    // 外部音源条目（netease:<id>）没有 B站信息，直接按网易云歌曲 ID 取词。
    if let Some(song_id) = bvid.strip_prefix("netease:") {
        let offset_ms = get_lyrics_offset(bvid.to_string(), cid).await.unwrap_or(0);
        // 手动换过歌词版本时以绑定为准（外部音源也能改）。
        if !force {
            if let Ok(Some(binding)) = get_lyrics_binding(bvid.to_string(), cid).await {
                if !binding.song_id.is_empty() {
                    if let Ok(lyrics) = fetch_lyrics_by_id(binding.song_id.clone()).await {
                        if usable_lyrics(&lyrics) {
                            let lyrics = with_synced_lyrics(lyrics, 0);
                            return Ok(ResolveOutcome {
                                status: "bound".to_string(),
                                song_id: binding.song_id.clone(),
                                song_name: binding.song_name,
                                singer: binding.singer,
                                lyrics: Some(lyrics),
                                offset_ms,
                                used_keyword: String::new(),
                                candidates: Vec::new(),
                            });
                        }
                    }
                }
            }
        }
        let lyrics = fetch_netease_lyrics(song_id)
            .await
            .ok()
            .map(|lyrics| with_synced_lyrics(lyrics, 0))
            .filter(usable_lyrics);
        if lyrics.is_some() {
            return Ok(ResolveOutcome {
                status: "netease".to_string(),
                song_id: song_id.to_string(),
                song_name: String::new(),
                singer: String::new(),
                lyrics,
                offset_ms,
                used_keyword: String::new(),
                candidates: Vec::new(),
            });
        }
        // 没有任何可用歌词：留给界面手动搜索，不要返回空结果把按钮也藏掉。
        return Ok(empty_resolve_outcome("none", offset_ms));
    }

    let binding = if force {
        None
    } else {
        get_lyrics_binding(bvid.to_string(), cid).await?
    };
    let offset_ms = get_lyrics_offset(bvid.to_string(), cid).await?;

    if let Some(binding) = binding {
        if !binding.song_id.is_empty() {
            let mut song_id = binding.song_id.clone();
            let mut song_name = binding.song_name.clone();
            let mut singer = binding.singer.clone();
            let mut lyrics = fetch_lyrics_by_id(song_id.clone()).await.ok();
            let empty = lyrics.as_ref().is_none_or(|lyrics| !usable_lyrics(lyrics));
            if empty && !song_name.trim().is_empty() {
                // 选中的候选没有可用歌词（只有版权行/空歌词）时，用同一组歌名/歌手去网易云再找一次。
                let keyword = if singer.trim().is_empty() {
                    song_name.clone()
                } else {
                    format!("{song_name} {singer}")
                };
                if let Some(found) = netease_fallback(&keyword, &song_name).await {
                    song_id = found.0;
                    song_name = found.1;
                    singer = found.2;
                    lyrics = Some(found.3);
                    if let Ok(guard) = crate::storage::lock_storage() {
                        let _ = write_binding(
                            &guard,
                            bvid,
                            cid,
                            LyricsBinding {
                                song_id: song_id.clone(),
                                song_name: song_name.clone(),
                                singer: singer.clone(),
                                source: "manual".to_string(),
                                confidence: 1.0,
                                checked_at: unix_now(),
                            },
                        );
                    }
                }
            }
            if let Some(value) = lyrics.take() {
                lyrics = Some(ensure_synced(value, bvid, cid).await);
            }
            // 还是没有可用歌词：继续往下走自动匹配，至少把候选列表交出去，
            // 不能直接返回空歌词把界面卡在「暂无歌词」。
            if lyrics.as_ref().is_some_and(usable_lyrics) {
                return Ok(ResolveOutcome {
                    status: "bound".to_string(),
                    song_id,
                    song_name,
                    singer,
                    lyrics,
                    offset_ms,
                    used_keyword: String::new(),
                    candidates: Vec::new(),
                });
            }
        }
        if negative_binding_is_fresh(&binding, unix_now()) {
            return Ok(empty_resolve_outcome("none", offset_ms));
        }
    }

    // 从外部歌单导入的 B站 条目：匹配记录里存着它对应的网易云/QQ 歌曲 id，
    // 直接用这个 id 取词，比按标题再猜一次准得多。
    if let Some(outcome) = resolve_from_external_record(bvid, cid, offset_ms).await {
        return Ok(outcome);
    }

    let meta = fetch_video_meta(bvid).await?;
    let matched = match_song(lyric_match_input(meta, cid)).await?;

    match matched.confidence.as_str() {
        "high" => {
            // 高置信的那条也可能只有版权行：挨个试候选，优先拿真正有歌词的。
            let mut candidates = matched.candidates;
            let mut chosen: Option<(String, String, String, f64, Lyrics)> = None;
            for scored in &candidates {
                let lyrics = fetch_lyrics_by_id(scored.candidate.song_id.clone())
                    .await
                    .ok();
                if let Some(lyrics) = lyrics.filter(usable_lyrics) {
                    chosen = Some((
                        scored.candidate.song_id.clone(),
                        scored.candidate.name.clone(),
                        scored.candidate.singer.clone(),
                        scored.score,
                        lyrics,
                    ));
                    break;
                }
            }
            let Some((song_id, song_name, singer, score, lyrics)) = chosen else {
                // 一条可用歌词都没有：把候选交给界面，让用户自己挑，而不是直接「暂无歌词」。
                candidates.truncate(8);
                return Ok(ResolveOutcome {
                    status: "candidates".to_string(),
                    song_id: String::new(),
                    song_name: String::new(),
                    singer: String::new(),
                    lyrics: None,
                    offset_ms,
                    used_keyword: matched.used_keyword,
                    candidates,
                });
            };
            write_binding(
                &crate::storage::lock_storage()?,
                bvid,
                cid,
                LyricsBinding {
                    song_id: song_id.clone(),
                    song_name: song_name.clone(),
                    singer: singer.clone(),
                    source: "auto".to_string(),
                    confidence: score,
                    checked_at: unix_now(),
                },
            )?;
            Ok(ResolveOutcome {
                status: "auto".to_string(),
                song_id,
                song_name,
                singer,
                lyrics: Some(lyrics),
                offset_ms,
                used_keyword: matched.used_keyword,
                candidates: Vec::new(),
            })
        }
        "medium" => Ok(ResolveOutcome {
            status: "candidates".to_string(),
            song_id: String::new(),
            song_name: String::new(),
            singer: String::new(),
            lyrics: None,
            offset_ms,
            used_keyword: matched.used_keyword,
            candidates: matched.candidates,
        }),
        "low" => {
            write_binding(
                &crate::storage::lock_storage()?,
                bvid,
                cid,
                LyricsBinding {
                    song_id: String::new(),
                    song_name: String::new(),
                    singer: String::new(),
                    source: "none".to_string(),
                    confidence: 0.0,
                    checked_at: unix_now(),
                },
            )?;
            Ok(empty_resolve_outcome("none", offset_ms))
        }
        "skip" => Ok(empty_resolve_outcome("skip", offset_ms)),
        confidence => Err(format!("未知歌词匹配置信度：{confidence}")),
    }
}

pub(crate) fn validate_import_json(file_name: &str, bytes: &[u8]) -> Result<(), String> {
    match file_name {
        LYRICS_OFFSETS_FILE => {
            crate::library::validate_json_bytes::<LyricsOffsetsFile>(file_name, bytes)
        }
        LYRICS_BINDINGS_FILE => {
            crate::library::validate_json_bytes::<LyricsBindingsFile>(file_name, bytes)
        }
        VIDEO_PAGES_CACHE_FILE => {
            crate::library::validate_json_bytes::<VideoPagesCacheFile>(file_name, bytes)
        }
        _ => unreachable!("lyrics backup dispatch must use a declared file"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn song_id_cache_keys_reject_unsafe_paths() {
        assert!(is_safe_song_id("107192078"));
        for song_id in ["../etc", "a/b", "", "a b"] {
            assert!(!is_safe_song_id(song_id), "{song_id}");
        }
    }

    #[test]
    fn cached_lyrics_json_round_trips() {
        let cached = CachedLyrics {
            version: CACHE_VERSION,
            song_id: "107192078".to_string(),
            lrc: "[00:00.00]歌词".to_string(),
            trans: "[00:00.00]translation".to_string(),
            cached_at: 123456789,
        };
        let json = serde_json::to_string(&cached).unwrap();
        let decoded = serde_json::from_str::<CachedLyrics>(&json).unwrap();
        assert_eq!(decoded.version, cached.version);
        assert_eq!(decoded.song_id, cached.song_id);
        assert_eq!(decoded.lrc, cached.lrc);
        assert_eq!(decoded.trans, cached.trans);
        assert_eq!(decoded.cached_at, cached.cached_at);
    }

    #[test]
    fn video_pages_cache_only_returns_requested_fresh_entries() {
        let page = PageMeta {
            cid: 1,
            page: 1,
            part: "P1".to_owned(),
            duration: 60,
        };
        let file = VideoPagesCacheFile {
            version: VIDEO_PAGES_CACHE_VERSION,
            entries: HashMap::from([
                (
                    "BVfresh".to_owned(),
                    CachedVideoPages {
                        videos: 1,
                        pages: vec![page.clone()],
                        cached_at: 100,
                    },
                ),
                (
                    "BVstale".to_owned(),
                    CachedVideoPages {
                        videos: 1,
                        pages: vec![page],
                        cached_at: 100 - VIDEO_PAGES_TTL_SECS,
                    },
                ),
            ]),
        };
        let entries =
            fresh_video_pages_entries(file, vec!["BVfresh".to_owned(), "BVstale".to_owned()], 100);
        assert_eq!(entries.len(), 1);
        assert!(entries.contains_key("BVfresh"));
    }

    #[test]
    fn missing_lyrics_is_a_successful_empty_result() {
        for json in [
            r#"{"code":404,"message":"not found"}"#,
            r#"{"code":200,"data":{"lrc":"","trans":null}}"#,
        ] {
            let lyrics =
                lyrics_from_response(serde_json::from_str::<LyricApiResponse>(json).unwrap());
            assert!(!lyrics.has_lyric);
            assert!(lyrics.lrc.is_empty());
            assert!(lyrics.trans.is_empty());
        }
    }

    #[test]
    fn lyric_offsets_default_cleanly_and_trim_the_bvid_key() {
        let file = LyricsOffsetsFile::default();
        assert_eq!(file.version, OFFSETS_VERSION);
        assert!(file.offsets.is_empty());
        assert_eq!(offset_key("  BV1xx411c7mD  ", 123), "BV1xx411c7mD:123");
    }

    #[test]
    fn video_meta_extracts_first_bgm_and_pages() {
        let response = serde_json::from_str::<ViewDetailResponse>(
            r#"{
                "code": 0,
                "data": {
                    "View": {
                        "title": "标题",
                        "desc": "简介",
                        "duration": 123,
                        "videos": 1,
                        "pages": [{"cid": 456, "page": 1, "part": "正片", "duration": 123}]
                    },
                    "Tags": [
                        {"tag_type": "bgm", "tag_name": "发现《告白气球》"},
                        {"tag_type": "bgm", "tag_name": "发现《第二首》"}
                    ]
                }
            }"#,
        )
        .unwrap();
        let meta = video_meta_from_response(response).unwrap();
        assert_eq!(meta.bgm_name.as_deref(), Some("告白气球"));
        assert_eq!(meta.pages.len(), 1);
        assert_eq!(meta.pages[0].cid, 456);

        let no_bgm = serde_json::from_str::<ViewDetailResponse>(
            r#"{"code":0,"data":{"View":{},"Tags":[]}}"#,
        )
        .unwrap();
        assert!(video_meta_from_response(no_bgm).unwrap().bgm_name.is_none());
    }

    #[test]
    fn collection_summary_and_in_memory_page_use_sanitized_detail() {
        let response: ViewDetailResponse = serde_json::from_value(serde_json::json!({
            "code": 0,
            "data": { "View": { "title": "普通视频", "videos": 1, "owner": { "name": "作者" },
                "ugc_season": { "id": 42, "title": "合集", "ep_count": 2, "sections": [
                    { "episodes": [
                        { "bvid": "BV0000000001", "title": "第一首", "arc": { "pic": "https://example.invalid/1", "duration": 60, "pubdate": 123, "stat": { "view": 7 } } },
                        { "bvid": "BV0000000002", "title": "第二首", "arc": { "pic": "https://example.invalid/2", "duration": 90 } }
                    ] }
                ] }
            } }
        })).unwrap();
        let meta_response = serde_json::from_value(serde_json::json!({
            "code": 0, "data": { "View": { "ugc_season": response.data.as_ref().unwrap().view.as_ref().unwrap().ugc_season } }
        })).unwrap();
        let summary = video_meta_from_response(meta_response)
            .unwrap()
            .collection
            .unwrap();
        assert_eq!(
            (summary.id, summary.title.as_str(), summary.total),
            (42, "合集", 2)
        );
        let (_, items, _) = collection_from_response(response, 42).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].uploader, "作者");
        assert_eq!(items[0].play_count, Some(7));
        assert_eq!(items[1].duration_seconds, 90);
        let page = collection_page(&items, 1).unwrap();
        assert_eq!(page.items.len(), 2);
        assert!(!page.has_more);
        assert!(collection_page(&items, 0).is_err());
        assert!(collection_page(&items, 2).unwrap().items.is_empty());
    }

    #[test]
    fn collection_cover_is_optional_and_does_not_affect_the_metadata_or_lyrics_path() {
        for cover in [
            serde_json::json!("https://example.invalid/collection.jpg"),
            serde_json::json!(42),
            serde_json::Value::Null,
        ] {
            let value = serde_json::json!({"code":0,"data":{"View":{"title":"原视频","desc":"原简介","ugc_season":{
                "id":42,"title":"合集","cover":cover,"ep_count":2,"sections":[{"episodes":[
                    {"bvid":"BV0000000001","title":"一","arc":{}},{"bvid":"BV0000000002","title":"二","arc":{}}
                ]}]
            }}}});
            let meta =
                video_meta_from_response(serde_json::from_value(value.clone()).unwrap()).unwrap();
            assert_eq!(meta.title, "原视频");
            assert_eq!(meta.desc, "原简介");
            assert_eq!(meta.collection.unwrap().total, 2);
            let (_, _, parsed_cover) =
                collection_from_response(serde_json::from_value(value).unwrap(), 42).unwrap();
            assert_eq!(parsed_cover, cover.as_str().unwrap_or_default());
        }
    }

    #[test]
    fn incomplete_collection_is_rejected_without_fetching_more() {
        let response: ViewDetailResponse = serde_json::from_value(serde_json::json!({
            "code": 0, "data": { "View": { "ugc_season": { "id": 42, "title": "合集", "ep_count": 2, "sections": [{ "episodes": [] }] } } }
        })).unwrap();
        assert!(collection_from_response(response, 42)
            .err()
            .unwrap()
            .contains("未返回完整列表"));
    }

    #[tokio::test]
    async fn detail_rate_limit_is_not_retried() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/detail", listener.local_addr().unwrap());
        let requests = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&requests);
        let server = tokio::spawn(async move {
            while let Ok(Ok((mut stream, _))) =
                tokio::time::timeout(Duration::from_millis(300), listener.accept()).await
            {
                counted.fetch_add(1, Ordering::SeqCst);
                let mut buffer = [0; 512];
                let _ = stream.read(&mut buffer).await;
                stream.write_all(b"HTTP/1.1 412 Precondition Failed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap();
            }
        });
        let client = reqwest::Client::new();
        assert!(fetch_view_detail_url(&client, &url)
            .await
            .err()
            .unwrap()
            .contains("HTTP 412"));
        server.await.unwrap();
        assert_eq!(requests.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn negative_binding_expires_at_the_ttl_boundary() {
        let file = LyricsBindingsFile::default();
        assert_eq!(file.version, BINDINGS_VERSION);

        let binding = LyricsBinding {
            song_id: String::new(),
            song_name: String::new(),
            singer: String::new(),
            source: "none".to_string(),
            confidence: 0.0,
            checked_at: 100,
        };
        assert!(negative_binding_is_fresh(
            &binding,
            100 + NEGATIVE_TTL_SECS - 1
        ));
        assert!(!negative_binding_is_fresh(
            &binding,
            100 + NEGATIVE_TTL_SECS
        ));
    }
}

#[cfg(test)]
mod detail_tests;
