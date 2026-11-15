//! 外部音源的匿名直链解析（当前只支持网易云免费曲目）。

use reqwest::Url;
use std::time::Duration;

const REFERER: &str = "https://music.163.com/";
const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";

pub(crate) fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(20))
        // 直链是 302，需要拿到 Location 后自己决定是否可用。
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|error| format!("无法创建直链客户端：{error}"))
}

/// 网易云匿名外链：免费曲目会 302 到 `*.music.126.net` 的音频文件；
/// 会员/下架曲目会 302 到错误页，这里直接判为不可用。
pub(crate) async fn resolve_netease(
    client: &reqwest::Client,
    song_id: &str,
) -> Result<String, String> {
    if song_id.is_empty() || !song_id.chars().all(|c| c.is_ascii_digit()) {
        return Err("网易云曲目 ID 不合法。".to_owned());
    }
    let response = client
        .get(format!(
            "https://music.163.com/song/media/outer/url?id={song_id}.mp3"
        ))
        .header(reqwest::header::REFERER, REFERER)
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .send()
        .await
        .map_err(|error| format!("网易云直链请求失败：{error}"))?;
    let status = response.status();
    if !status.is_redirection() {
        if let Some(url) = resolve_netease_enhance(client, song_id).await {
            return Ok(url);
        }
        return Err("该曲目需要会员或已下架（网易云未返回音频地址）。".to_owned());
    }
    let location = response
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| "网易云直链响应缺少地址。".to_owned())?;
    let target = Url::parse(location).map_err(|_| "网易云直链地址无效。".to_owned())?;
    let host = target
        .host_str()
        .ok_or_else(|| "网易云直链地址无效。".to_owned())?
        .to_ascii_lowercase();
    if !(host == "music.126.net" || host.ends_with(".music.126.net")) {
        return Err("该曲目需要会员或已下架。".to_owned());
    }
    if !matches!(target.scheme(), "http" | "https") {
        return Err("网易云直链协议不受支持。".to_owned());
    }
    Ok(target.to_string())
}

async fn resolve_netease_enhance(client: &reqwest::Client, song_id: &str) -> Option<String> {
    let response = client
        .get(format!(
            "https://music.163.com/api/song/enhance/player/url?ids=%5B{song_id}%5D&br=320000"
        ))
        .header(reqwest::header::REFERER, REFERER)
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .send()
        .await
        .ok()?;
    let value: serde_json::Value = response.json().await.ok()?;
    let url = value.get("data")?.get(0)?.get("url")?.as_str()?;
    let target = Url::parse(url).ok()?;
    let host = target.host_str()?.to_ascii_lowercase();
    if !(host == "music.126.net" || host.ends_with(".music.126.net")) {
        return None;
    }
    Some(target.to_string())
}
/// 取网易云专辑封面；用于合成条目缺失封面时的兜底。
pub(crate) async fn netease_cover(client: &reqwest::Client, song_id: &str) -> Option<String> {
    let urls = [
        format!("https://music.163.com/api/song/detail/?id={song_id}&ids=%5B{song_id}%5D"),
        format!("https://music.163.com/api/song/detail?ids=%5B{song_id}%5D"),
    ];
    for url in urls {
        let Ok(response) = client
            .get(url)
            .header(reqwest::header::REFERER, REFERER)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .header(reqwest::header::ACCEPT, "application/json, text/plain, */*")
            .send()
            .await
        else {
            continue;
        };
        let Ok(value) = response.json::<serde_json::Value>().await else {
            continue;
        };
        let Some(song) = value.get("songs").and_then(|songs| songs.get(0)) else {
            continue;
        };
        let Some(url) = song
            .get("album")
            .and_then(|album| album.get("picUrl"))
            .and_then(|url| url.as_str())
            .or_else(|| {
                song.get("al")
                    .and_then(|album| album.get("picUrl"))
                    .and_then(|url| url.as_str())
            })
        else {
            continue;
        };
        return Some(if url.starts_with("//") {
            format!("https:{url}")
        } else {
            url.to_owned()
        });
    }
    None
}
/// 探测是否可匿名播放；只用于导入时决定是否保留为直链条目。
pub(crate) async fn probe_netease(song_id: &str) -> bool {
    match http_client() {
        Ok(client) => resolve_netease(&client, song_id).await.is_ok(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_song_ids() {
        let client = http_client().unwrap();
        // 纯本地校验，不发起请求：ID 不合法时在请求前就返回。
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        for id in ["", "abc", "-1", "1.5"] {
            assert!(runtime.block_on(resolve_netease(&client, id)).is_err());
        }
    }
}
