//! 网易云歌单抓取（匿名可用部分）。
//!
//! `playlist/detail` 对大歌单只会返回前几首 `tracks`，完整顺序在 `trackIds` 里；
//! 这里会用 `song/detail` 补齐缺失曲目，保证导入数量和顺序与歌单一致。

use super::{ExternalSource, ExternalTrack, PlaylistPage};
use base64::Engine as _;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::Deserialize;

const REFERER: &str = "https://music.163.com/";
const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";
const SONG_BATCH: usize = 300;
/// 批量重试的下限：再小就没有重试意义了。
const MIN_SONG_BATCH: usize = 20;

#[derive(Debug, Deserialize)]
struct Envelope {
    code: i64,
    playlist: Option<Playlist>,
}

#[derive(Debug, Deserialize)]
struct Playlist {
    #[serde(default)]
    name: String,
    #[serde(rename = "coverImgUrl", default)]
    cover_img_url: String,
    #[serde(default)]
    tracks: Vec<Song>,
    #[serde(rename = "trackIds", default)]
    track_ids: Vec<TrackId>,
    /// 每首歌的可播权限；`pl`（可播最大码率）大于 0 时匿名可播。
    #[serde(default)]
    privileges: Vec<Privilege>,
}

#[derive(Debug, Deserialize)]
struct Privilege {
    #[serde(default)]
    id: i64,
    #[serde(default)]
    pl: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct TrackId {
    #[serde(default)]
    id: i64,
}

#[derive(Debug, Deserialize)]
struct Song {
    #[serde(default)]
    id: i64,
    #[serde(default)]
    name: String,
    /// 新版返回 ar，`song/detail` 旧格式返回 artists；用 Value 兼容重复键。
    #[serde(default, alias = "artists")]
    ar: Vec<serde_json::Value>,
    #[serde(default, alias = "album")]
    al: Option<serde_json::Value>,
    /// 毫秒；`song/detail` 旧格式字段名为 duration。
    #[serde(default, alias = "duration")]
    dt: Option<u64>,
    /// 付费类型：0 免费、1 会员、4 购买专辑、8 低音质免费。
    #[serde(default)]
    fee: Option<u8>,
}

fn artist_names(artists: &[serde_json::Value]) -> Vec<String> {
    artists
        .iter()
        .filter_map(|artist| artist.get("name").and_then(|value| value.as_str()))
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

fn album_meta(album: Option<&serde_json::Value>) -> (Option<String>, Option<String>) {
    let Some(album) = album else {
        return (None, None);
    };
    let text = |key: &str| {
        album
            .get(key)
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    (text("name"), text("picUrl").or_else(|| text("blurPicUrl")))
}

#[derive(Debug, Deserialize)]
struct SongDetailEnvelope {
    #[serde(default)]
    songs: Vec<Song>,
}

pub(crate) fn api_url(id: &str) -> String {
    format!("https://music.163.com/api/v6/playlist/detail?id={id}&n=1000")
}

pub(crate) fn song_detail_url(ids: &[i64]) -> String {
    let list = ids
        .iter()
        .map(|id| id.to_string())
        .collect::<Vec<_>>()
        .join(",");
    format!("https://music.163.com/api/song/detail?ids=[{list}]")
}

/// 付费类型兜底：0 与 8 都表示匿名可播放（8 = 免费低音质/新付费模式）。
fn fee_is_playable(fee: Option<u8>) -> bool {
    matches!(fee, Some(0) | Some(8))
}

fn song_to_track(song: Song, playable: Option<bool>) -> Option<ExternalTrack> {
    if song.id <= 0 || song.name.trim().is_empty() {
        return None;
    }
    let (album, thumbnail_url) = album_meta(song.al.as_ref());
    Some(ExternalTrack {
        source: ExternalSource::Netease,
        song_id: song.id.to_string(),
        title: song.name.trim().to_owned(),
        artists: artist_names(&song.ar),
        album,
        thumbnail_url,
        duration_seconds: song.dt.unwrap_or(0) / 1000,
        bvid: None,
        match_confidence: None,
        match_manual: false,
        fee: song.fee,
        playable: playable.unwrap_or_else(|| fee_is_playable(song.fee)),
    })
}

/// 解析歌单详情；第二个返回值是按 `trackIds` 顺序缺失、需要补拉的歌曲 ID。
pub(crate) fn parse_playlist_json(
    body: &str,
) -> Result<(PlaylistPage, Vec<i64>, Vec<i64>), String> {
    let envelope: Envelope =
        serde_json::from_str(body).map_err(|error| format!("网易云歌单响应格式异常：{error}"))?;
    if envelope.code != 200 {
        return Err(match envelope.code {
            401 => "网易云歌单需要登录，请检查链接是否公开。".to_owned(),
            404 => "网易云歌单不存在或已删除。".to_owned(),
            code => format!("网易云歌单接口返回错误（代码 {code}）。"),
        });
    }
    let playlist = envelope
        .playlist
        .ok_or_else(|| "网易云歌单响应缺少 playlist。".to_owned())?;
    let privileges: std::collections::HashMap<i64, bool> = playlist
        .privileges
        .into_iter()
        .filter_map(|item| item.pl.map(|pl| (item.id, pl > 0)))
        .collect();
    let mut tracks: Vec<ExternalTrack> = playlist
        .tracks
        .into_iter()
        .filter_map(|song| {
            let playable = privileges.get(&song.id).copied();
            song_to_track(song, playable)
        })
        .collect();
    let ordered: Vec<i64> = playlist
        .track_ids
        .into_iter()
        .map(|item| item.id)
        .filter(|id| *id > 0)
        .collect();
    let missing: Vec<i64> = if ordered.is_empty() {
        Vec::new()
    } else {
        let present: std::collections::HashSet<String> =
            tracks.iter().map(|track| track.song_id.clone()).collect();
        ordered
            .iter()
            .filter(|id| !present.contains(&id.to_string()))
            .copied()
            .collect()
    };
    Ok((
        PlaylistPage {
            title: playlist.name.trim().to_owned(),
            cover_url: Some(playlist.cover_img_url.trim().to_owned()).filter(|url| !url.is_empty()),
            tracks,
        },
        ordered,
        missing,
    ))
}

pub(crate) fn parse_song_detail_json(body: &str) -> Result<Vec<ExternalTrack>, String> {
    let envelope: SongDetailEnvelope = serde_json::from_str(body)
        .map_err(|error| format!("网易云歌曲详情响应格式异常：{error}"))?;
    Ok(envelope
        .songs
        .into_iter()
        .filter_map(|song| song_to_track(song, None))
        .collect())
}

/// 按 `trackIds` 顺序合并详情与补齐结果，并去掉重复 ID。
pub(crate) fn merge_tracks(ordered: &[i64], tracks: Vec<ExternalTrack>) -> Vec<ExternalTrack> {
    let mut by_id: std::collections::HashMap<String, ExternalTrack> = tracks
        .into_iter()
        .map(|track| (track.song_id.clone(), track))
        .collect();
    let mut merged = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for id in ordered {
        let key = id.to_string();
        if !seen.insert(key.clone()) {
            continue;
        }
        if let Some(track) = by_id.remove(&key) {
            merged.push(track);
        }
    }
    // 没有 trackIds 或接口新增了条目时，按原顺序补齐剩余项。
    for track in by_id.into_values() {
        if seen.insert(track.song_id.clone()) {
            merged.push(track);
        }
    }
    merged
}

/// 网易云 `song/detail` 单次返回条数有上限（实测一次传 300 个 id 只回 201 首），
/// 所以这里按批请求后核对「请求 vs 返回」，把漏掉的 id 折半重试，直到拿到全部或确认取不到。
async fn fetch_songs(client: &reqwest::Client, ids: &[i64]) -> Result<Vec<ExternalTrack>, String> {
    let mut collected: Vec<ExternalTrack> = Vec::new();
    let mut pending: std::collections::VecDeque<i64> = ids.iter().copied().collect();
    let mut batch = SONG_BATCH;
    let mut guard = 0usize;
    while !pending.is_empty() {
        guard += 1;
        if guard > 10_000 {
            break;
        }
        let size = batch.min(pending.len());
        let chunk: Vec<i64> = pending.drain(..size).collect();
        let response = client
            .get(song_detail_url(&chunk))
            .header(reqwest::header::REFERER, REFERER)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .send()
            .await
            .map_err(|error| format!("网易云歌曲详情请求失败：{error}"))?;
        if !response.status().is_success() {
            return Err(format!(
                "网易云歌曲详情请求失败（HTTP {}）。",
                response.status()
            ));
        }
        let body = response
            .text()
            .await
            .map_err(|error| format!("网易云歌曲详情读取失败：{error}"))?;
        let got = parse_song_detail_json(&body)?;
        let got_ids: std::collections::HashSet<String> =
            got.iter().map(|track| track.song_id.clone()).collect();
        let missing: Vec<i64> = chunk
            .iter()
            .filter(|id| !got_ids.contains(&id.to_string()))
            .copied()
            .collect();
        collected.extend(got);
        if missing.is_empty() {
            // 这一批都拿到了，保持原来的批量大小继续。
            continue;
        }
        if batch <= MIN_SONG_BATCH {
            // 已经压到最小批量还拿不到：这些曲目本身取不到（下架/版权限制），放弃避免死循环。
            continue;
        }
        // 折半重试：先把漏掉的 id 放回队首，再用更小的批量请求。
        batch = (batch / 2).max(MIN_SONG_BATCH);
        for id in missing.into_iter().rev() {
            pending.push_front(id);
        }
    }
    Ok(collected)
}

pub(crate) async fn fetch_playlist(
    client: &reqwest::Client,
    id: &str,
) -> Result<PlaylistPage, String> {
    let response = client
        .get(api_url(id))
        .header(reqwest::header::REFERER, REFERER)
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .send()
        .await
        .map_err(|error| format!("网易云歌单请求失败：{error}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "网易云歌单请求失败（HTTP {}）。",
            response.status()
        ));
    }
    let body = response
        .text()
        .await
        .map_err(|error| format!("网易云歌单响应读取失败：{error}"))?;
    let (mut page, ordered, missing) = parse_playlist_json(&body)?;
    if !missing.is_empty() {
        page.tracks.extend(fetch_songs(client, &missing).await?);
    }
    if !ordered.is_empty() {
        page.tracks = merge_tracks(&ordered, page.tracks);
    }
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = r#"{
        "code": 200,
        "playlist": {
            "name": "测试歌单",
            "coverImgUrl": "https://p1.music.126.net/cover.jpg",
            "tracks": [
                {"id": 186016, "name": "晴天", "ar": [{"name": "周杰伦"}], "al": {"name": "叶惠美", "picUrl": "https://p1.music.126.net/a.jpg"}, "dt": 269000}
            ],
            "trackIds": [{"id": 186016}, {"id": 186017}, {"id": 186018}]
        }
    }"#;

    #[test]
    fn parses_playlist_metadata() {
        let (page, ordered, missing) = parse_playlist_json(FIXTURE).unwrap();
        assert_eq!(page.title, "测试歌单");
        assert_eq!(page.tracks.len(), 1);
        assert_eq!(ordered, vec![186016, 186017, 186018]);
        assert_eq!(missing, vec![186017, 186018]);
        let first = &page.tracks[0];
        assert_eq!(first.source, ExternalSource::Netease);
        assert_eq!(first.song_id, "186016");
        assert_eq!(first.title, "晴天");
        assert_eq!(first.artists, vec!["周杰伦".to_owned()]);
        assert_eq!(first.album.as_deref(), Some("叶惠美"));
        assert_eq!(first.duration_seconds, 269);
    }

    #[test]
    fn reports_api_errors() {
        assert!(parse_playlist_json(r#"{"code":404}"#)
            .unwrap_err()
            .contains("不存在"));
        assert!(parse_playlist_json("not json").is_err());
    }

    #[test]
    fn playable_follows_privileges_then_falls_back_to_fee() {
        // 真实响应里免费曲目的 fee 多为 8，VIP 才是 1；pl 是更准确的权限信号。
        let body = r#"{
            "code": 200,
            "playlist": {
                "name": "权限",
                "coverImgUrl": "",
                "tracks": [
                    {"id": 1, "name": "免费", "ar": [], "al": null, "dt": 1000, "fee": 8},
                    {"id": 2, "name": "会员", "ar": [], "al": null, "dt": 1000, "fee": 1},
                    {"id": 3, "name": "特权覆盖", "ar": [], "al": null, "dt": 1000, "fee": 1},
                    {"id": 4, "name": "无权限信息", "ar": [], "al": null, "dt": 1000, "fee": 0}
                ],
                "trackIds": [{"id": 1}, {"id": 2}, {"id": 3}, {"id": 4}],
                "privileges": [{"id": 1, "pl": 320000}, {"id": 2, "pl": 0}, {"id": 3, "pl": 128000}]
            }
        }"#;
        let (page, _, missing) = parse_playlist_json(body).unwrap();
        assert!(missing.is_empty());
        let playable: Vec<bool> = page.tracks.iter().map(|track| track.playable).collect();
        // 1: pl>0 可播；2: pl=0 不可播；3: 有特权 pl>0 覆盖 fee=1；4: 无 pl 时按 fee=0 兜底。
        assert_eq!(playable, vec![true, false, true, true]);
    }

    #[test]
    fn parses_legacy_song_detail_shape() {
        let legacy = r#"{"songs":[
            {"id":186017,"name":"稻香","artists":[{"name":"周杰伦"}],"album":{"name":"魔杰座","blurPicUrl":"https://p1.music.126.net/b.jpg"},"duration":223000}
        ]}"#;
        let tracks = parse_song_detail_json(legacy).unwrap();
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].artists, vec!["周杰伦".to_owned()]);
        assert_eq!(tracks[0].album.as_deref(), Some("魔杰座"));
        assert_eq!(tracks[0].duration_seconds, 223);
        assert_eq!(
            tracks[0].thumbnail_url.as_deref(),
            Some("https://p1.music.126.net/b.jpg")
        );
    }

    #[test]
    fn parses_song_detail_and_merges_in_order() {
        let detail = r#"{"songs":[
            {"id":186017,"name":"稻香","ar":[{"name":"周杰伦"}],"al":{"name":"魔杰座","picUrl":""},"dt":223000},
            {"id":186018,"name":"夜曲","ar":[{"name":"周杰伦"}],"al":null,"dt":226000}
        ]}"#;
        let extra = parse_song_detail_json(detail).unwrap();
        let (page, _, _) = parse_playlist_json(FIXTURE).unwrap();
        let mut tracks = page.tracks;
        tracks.extend(extra);
        let ordered = [186018, 186016, 186017];
        let merged = merge_tracks(&ordered, tracks);
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0].title, "夜曲");
        assert_eq!(merged[1].title, "晴天");
        assert_eq!(merged[2].title, "稻香");
    }

    #[test]
    fn builds_public_api_urls() {
        assert!(api_url("42").contains("id=42"));
        assert!(song_detail_url(&[1, 2]).contains("ids=[1,2]"));
    }
}

/// 用网易云搜索接口按关键词搜索单曲（分页），结果映射成搜索列表条目。
pub(crate) async fn search_tracks(
    keyword: &str,
    page: u32,
    limit: u32,
) -> Result<Vec<crate::search::SearchVideo>, String> {
    const NETEASE_SEARCH: &str = "https://music.163.com/api/search/get";
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|error| format!("创建搜索客户端失败：{error}"))?;
    let offset = u64::from(page.saturating_sub(1)) * u64::from(limit);
    let url = format!(
        "{NETEASE_SEARCH}?s={}&type=1&limit={limit}&offset={offset}",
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
        .await
        .map_err(|error| format!("网易云搜索请求失败：{error}"))?;
    if !response.status().is_success() {
        return Err(format!("网易云搜索失败：HTTP {}", response.status()));
    }
    let body = response
        .json::<serde_json::Value>()
        .await
        .map_err(|error| format!("网易云搜索响应解析失败：{error}"))?;
    let songs = body
        .get("result")
        .and_then(|result| result.get("songs"))
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut tracks = Vec::new();
    for song in songs {
        let Some(id) = song.get("id").and_then(serde_json::Value::as_i64) else {
            continue;
        };
        let title = song
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        if title.is_empty() {
            continue;
        }
        let uploader = song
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
        let duration_seconds = song
            .get("duration")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_default()
            / 1000;
        tracks.push(crate::search::SearchVideo {
            bvid: format!("netease:{id}"),
            title,
            uploader: if uploader.is_empty() {
                "网易云音乐".to_string()
            } else {
                uploader
            },
            thumbnail_url: song
                .pointer("/al/picUrl")
                .or_else(|| song.pointer("/album/picUrl"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            duration_seconds: u64::try_from(duration_seconds).unwrap_or_default(),
            play_count: None,
            pubdate: None,
        });
    }
    Ok(tracks)
}

/// 从详情 JSON 里按 id 找封面地址（兼容 album / al 两种字段）。
fn album_picture(detail: &serde_json::Value, song_id: &str) -> Option<String> {
    let songs = detail.get("songs")?.as_array()?;
    let song = songs
        .iter()
        .find(|song| {
            song.get("id")
                .and_then(serde_json::Value::as_i64)
                .map(|id| id.to_string() == song_id)
                .unwrap_or(false)
        })
        .or_else(|| songs.first())?;
    song.pointer("/album/picUrl")
        .or_else(|| song.pointer("/al/picUrl"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
}

/// 取单曲封面：先查 song/detail 拿 picUrl，再把图片抓成 data URL（带 Referer 绕防盗链）。
pub(crate) async fn song_cover(song_id: &str, size: Option<u32>) -> Option<String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .ok()?;
    // 方括号必须转义，否则 reqwest 解析 URL 时会丢掉 ids 参数。
    let detail_url = format!("https://music.163.com/api/song/detail?ids=[{song_id}]");
    // 详情接口同样可能返回 405（操作频繁）：最多试两次，中间等 1.2 秒。
    let mut detail: Option<serde_json::Value> = None;
    for attempt in 0..2 {
        if attempt > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
        }
        let Ok(response) = client
            .get(&detail_url)
            .header(reqwest::header::REFERER, REFERER)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .send()
            .await
        else {
            continue;
        };
        if response.status().as_u16() == 405 {
            continue;
        }
        if !response.status().is_success() {
            continue;
        }
        if let Ok(value) = response.json::<serde_json::Value>().await {
            detail = Some(value);
            break;
        }
    }
    let detail = detail?;
    // 新版接口把专辑放在 `album` 里，旧版是 `al`：两者都试。
    let picture = detail
        .pointer("/songs/0/album/picUrl")
        .or_else(|| detail.pointer("/songs/0/al/picUrl"))
        .and_then(serde_json::Value::as_str)?
        .to_owned();
    let picture = match size {
        Some(size) => format!("{picture}?param={size}y{size}"),
        None => picture,
    };
    // 限流（405）时等一下重试一次：加歌单是低频操作，重试代价很小。
    let mut response = client
        .get(&picture)
        .header(reqwest::header::REFERER, REFERER)
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .send()
        .await
        .ok()?;
    if response.status().as_u16() == 405 {
        tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
        response = client
            .get(&picture)
            .header(reqwest::header::REFERER, REFERER)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .send()
            .await
            .ok()?;
    }
    if !response.status().is_success() {
        return None;
    }
    let mime = if picture.contains(".png") {
        "image/png"
    } else {
        "image/jpeg"
    };
    let bytes = response.bytes().await.ok()?;
    if bytes.is_empty() {
        return None;
    }
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    Some(format!("data:{mime};base64,{encoded}"))
}
