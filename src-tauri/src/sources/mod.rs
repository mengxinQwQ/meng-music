//! 外部音源（网易云 / QQ 音乐）的通用类型与链接解析。
//! 详细设计见 `docs/design/external-sources.md`。

pub(crate) mod audio;
pub(crate) mod audio_match;
pub(crate) mod matching;
pub mod netease;
pub mod qq;
pub(crate) mod store;
pub(crate) mod throttle;

use reqwest::Url;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExternalSource {
    Netease,
    Qq,
}

impl ExternalSource {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Netease => "netease",
            Self::Qq => "qq",
        }
    }
}

/// 一条外部音源曲目。`bvid` 是 B站自动/人工匹配结果，为空表示只能走直链。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalTrack {
    pub source: ExternalSource,
    pub song_id: String,
    pub title: String,
    #[serde(default)]
    pub artists: Vec<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
    #[serde(default)]
    pub duration_seconds: u64,
    #[serde(default)]
    pub bvid: Option<String>,
    #[serde(default)]
    pub match_confidence: Option<f64>,
    #[serde(default)]
    pub match_manual: bool,
    /// 网易云曲目的付费类型（0 免费、1 会员、4 购买专辑、8 低音质免费）；QQ 等其它来源为空。
    #[serde(default)]
    pub fee: Option<u8>,
    /// 匿名可直接播放：网易云按 `privileges.pl > 0` 判定，缺失时按 fee 0/8 兜底。
    #[serde(default)]
    pub playable: bool,
}

fn query_pairs_of(query: &str) -> Vec<(String, String)> {
    match Url::parse(&format!("https://placeholder.invalid/?{query}")) {
        Ok(url) => url
            .query_pairs()
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn playlist_ids(pairs: &[(String, String)]) -> Vec<String> {
    pairs
        .iter()
        .filter(|(key, _)| {
            matches!(
                key.as_str(),
                "id" | "disstid" | "playlistId" | "playlist_id"
            )
        })
        .map(|(_, value)| value.trim().to_owned())
        .collect()
}

/// 歌单抓取结果（未匹配状态）。
#[derive(Debug)]
pub(crate) struct PlaylistPage {
    pub title: String,
    pub cover_url: Option<String>,
    pub tracks: Vec<ExternalTrack>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalPlaylist {
    pub source: ExternalSource,
    pub title: String,
    pub cover_url: Option<String>,
    pub tracks: Vec<ExternalTrack>,
}

/// B站自动匹配结果。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchOutcome {
    pub bvid: String,
    pub title: String,
    pub uploader: String,
    pub thumbnail_url: String,
    pub duration_seconds: u64,
    pub confidence: f64,
    /// high / low / none
    pub quality: String,
}

/// 从粘贴的链接里识别平台与歌单 ID。
pub fn parse_playlist_link(input: &str) -> Result<(ExternalSource, String), String> {
    let invalid = || "歌单链接格式不正确，请粘贴网易云或 QQ 音乐的完整歌单链接。".to_owned();
    let url = Url::parse(input.trim()).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(invalid());
    }
    let host = url.host_str().ok_or_else(invalid)?.to_ascii_lowercase();
    if matches!(host.as_str(), "163cn.tv" | "c.y.qq.com") {
        return Err("暂不支持短链接，请在浏览器打开后复制完整歌单链接。".into());
    }

    let source = if matches!(
        host.as_str(),
        "music.163.com" | "y.music.163.com" | "interface.music.163.com"
    ) {
        ExternalSource::Netease
    } else if matches!(host.as_str(), "y.qq.com" | "i.y.qq.com" | "c6.y.qq.com") {
        ExternalSource::Qq
    } else {
        return Err(invalid());
    };

    let fragment = url.fragment().unwrap_or("");
    let route =
        format!("{}{}{}", url.path(), url.query().unwrap_or(""), fragment).to_ascii_lowercase();
    let is_qq = source == ExternalSource::Qq;
    let route_ok = route.contains("playlist") || (is_qq && route.contains("taoge"));
    if !route_ok {
        return Err(invalid());
    }

    let mut ids = playlist_ids(
        &url.query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect::<Vec<_>>(),
    );
    if ids.is_empty() {
        if let Some((_, value)) = fragment.split_once('?') {
            ids = playlist_ids(&query_pairs_of(value));
        }
    }
    if ids.is_empty() {
        let segments = url
            .path_segments()
            .map(|segments| {
                segments
                    .filter(|segment| !segment.is_empty())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for (index, segment) in segments.iter().enumerate() {
            if matches!(*segment, "playlist" | "taoge" | "disstid") {
                if let Some(id) = segments.get(index + 1) {
                    ids.push((*id).to_owned());
                }
            }
        }
    }
    ids.retain(|id| !id.is_empty());
    if ids.len() != 1 {
        return Err(invalid());
    }
    let id = ids.remove(0);
    if id.len() > 32 || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err(invalid());
    }
    Ok((source, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_netease_links() {
        for link in [
            "https://music.163.com/#/playlist?id=123456789",
            "https://music.163.com/playlist?id=123456789",
            "https://y.music.163.com/m/playlist?id=123456789",
            "https://music.163.com/playlist/123456789",
        ] {
            assert_eq!(
                parse_playlist_link(link).unwrap(),
                (ExternalSource::Netease, "123456789".to_owned()),
                "{link}"
            );
        }
    }

    #[test]
    fn parses_qq_links() {
        for link in [
            "https://y.qq.com/n/ryqq/playlist/8123456789",
            "https://i.y.qq.com/n2/m/share/details/taoge.html?id=8123456789",
            "https://y.qq.com/n/ryqq/playlist?disstid=8123456789",
        ] {
            assert_eq!(
                parse_playlist_link(link).unwrap(),
                (ExternalSource::Qq, "8123456789".to_owned()),
                "{link}"
            );
        }
    }

    #[test]
    fn rejects_ambiguous_or_unsupported_links() {
        for link in [
            "",
            "123456",
            "ftp://music.163.com/playlist?id=1",
            "https://evil.com/playlist?id=1",
            "https://music.163.com.evil.com/playlist?id=1",
            "https://music.163.com/playlist?id=abc",
            "https://music.163.com/playlist?id=",
            "https://music.163.com/playlist?id=1&id=2",
            "https://163cn.tv/abc",
            "https://c.y.qq.com/base/fcgi-bin/u?__=abc",
            "https://y.qq.com/n/ryqq/songDetail/abc",
            "https://music.163.com/song?id=123",
        ] {
            assert!(parse_playlist_link(link).is_err(), "{link}");
        }
    }
}
