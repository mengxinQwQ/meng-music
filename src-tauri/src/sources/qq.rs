//! QQ 音乐歌单抓取（匿名可用部分）。

use super::{ExternalSource, ExternalTrack, PlaylistPage};
use serde::Deserialize;

const REFERER: &str = "https://y.qq.com/";
const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";

#[derive(Debug, Deserialize)]
struct Envelope {
    #[serde(default)]
    cdlist: Vec<Cd>,
}

#[derive(Debug, Deserialize)]
struct Cd {
    #[serde(default)]
    dissname: String,
    #[serde(default)]
    logo: String,
    #[serde(default)]
    songlist: Vec<Song>,
}

#[derive(Debug, Deserialize)]
struct Song {
    #[serde(default)]
    songid: i64,
    #[serde(default)]
    songmid: String,
    #[serde(default)]
    songname: String,
    #[serde(default)]
    singer: Vec<Singer>,
    #[serde(default)]
    albumname: String,
    /// 秒。
    #[serde(default)]
    interval: u64,
}

#[derive(Debug, Deserialize)]
struct Singer {
    #[serde(default)]
    name: String,
}

pub(crate) fn api_url(id: &str) -> String {
    format!(
        "https://c.y.qq.com/qzone/fcg-bin/fcg_ucc_getcdinfo_byids_cp.fcg?disstid={id}&type=1&json=1&utf8=1&onlysong=0&format=json"
    )
}

pub(crate) fn parse_playlist_json(body: &str) -> Result<PlaylistPage, String> {
    // QQ 音乐部分响应会在 JSON 外包裹一层 JSONP 回调。
    let trimmed = body.trim();
    let json = if trimmed.starts_with("callback(") && trimmed.ends_with(')') {
        &trimmed["callback(".len()..trimmed.len() - 1]
    } else {
        trimmed
    };
    let envelope: Envelope =
        serde_json::from_str(json).map_err(|error| format!("QQ 音乐歌单响应格式异常：{error}"))?;
    let cd = envelope
        .cdlist
        .into_iter()
        .next()
        .ok_or_else(|| "QQ 音乐歌单不存在或需要登录。".to_owned())?;
    let tracks = cd
        .songlist
        .into_iter()
        .filter(|song| !song.songname.trim().is_empty())
        .map(|song| ExternalTrack {
            source: ExternalSource::Qq,
            song_id: if song.songmid.trim().is_empty() {
                song.songid.to_string()
            } else {
                song.songmid.trim().to_owned()
            },
            title: song.songname.trim().to_owned(),
            artists: song
                .singer
                .into_iter()
                .map(|singer| singer.name.trim().to_owned())
                .filter(|name| !name.is_empty())
                .collect(),
            album: Some(song.albumname.trim().to_owned()).filter(|name| !name.is_empty()),
            thumbnail_url: None,
            duration_seconds: song.interval,
            bvid: None,
            match_confidence: None,
            match_manual: false,
            fee: None,
            playable: false,
        })
        .collect();
    Ok(PlaylistPage {
        title: cd.dissname.trim().to_owned(),
        cover_url: Some(cd.logo.trim().to_owned()).filter(|url| !url.is_empty()),
        tracks,
    })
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
        .map_err(|error| format!("QQ 音乐歌单请求失败：{error}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "QQ 音乐歌单请求失败（HTTP {}）。",
            response.status()
        ));
    }
    let body = response
        .text()
        .await
        .map_err(|error| format!("QQ 音乐歌单响应读取失败：{error}"))?;
    parse_playlist_json(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = r#"{
        "cdlist": [{
            "dissname": "测试歌单",
            "logo": "https://y.gtimg.cn/music/photo/cover.jpg",
            "songlist": [
                {"songid": 102065756, "songmid": "003OUlho2HcRHC", "songname": "晴天", "singer": [{"name": "周杰伦"}], "albumname": "叶惠美", "interval": 269},
                {"songid": 102065757, "songmid": "", "songname": "稻香", "singer": [{"name": "周杰伦"}], "albumname": "", "interval": 223}
            ]
        }]
    }"#;

    #[test]
    fn parses_qq_playlist_metadata() {
        let page = parse_playlist_json(FIXTURE).unwrap();
        assert_eq!(page.title, "测试歌单");
        assert_eq!(page.tracks.len(), 2);
        assert_eq!(page.tracks[0].song_id, "003OUlho2HcRHC");
        assert_eq!(page.tracks[0].artists, vec!["周杰伦".to_owned()]);
        assert_eq!(page.tracks[0].duration_seconds, 269);
        // 缺少 songmid 时退回数字 songid。
        assert_eq!(page.tracks[1].song_id, "102065757");
        assert!(page.tracks[1].album.is_none());
    }

    #[test]
    fn tolerates_jsonp_wrapper() {
        let wrapped = format!("callback({FIXTURE})");
        assert_eq!(parse_playlist_json(&wrapped).unwrap().tracks.len(), 2);
    }

    #[test]
    fn reports_missing_playlist() {
        assert!(parse_playlist_json(r#"{"cdlist":[]}"#)
            .unwrap_err()
            .contains("不存在"));
    }
}
