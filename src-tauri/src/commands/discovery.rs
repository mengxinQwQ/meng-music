use crate::ranking::RankingTrack;
use crate::search::SearchVideo;
use crate::AppState;

#[tauri::command]
pub(crate) async fn search_videos(
    state: tauri::State<'_, AppState>,
    keyword: String,
    page: Option<u32>,
    tids: Option<u32>,
    order: Option<String>,
    sort_mode: Option<String>,
    rerank: bool,
) -> Result<Vec<SearchVideo>, String> {
    // 兜底超时：B站 接口偶发不返回时，前端不能一直停在"正在搜索"。
    match tokio::time::timeout(
        std::time::Duration::from_secs(25),
        state.search.search_videos_page(
            &keyword,
            page.unwrap_or(1),
            tids,
            order.as_deref(),
            sort_mode.as_deref(),
            rerank,
        ),
    )
    .await
    {
        Ok(result) => result,
        Err(_) => Err("搜索超时：B站接口 25 秒内没有响应，请检查网络或稍后重试".to_string()),
    }
}

/// 加入歌单时按需补封面：把 `netease:<id>` 的专辑图抓成 data URL。
#[tauri::command]
pub(crate) async fn fetch_netease_cover(bvid: String) -> Result<Option<String>, String> {
    let Some(id) = bvid.trim().strip_prefix("netease:") else {
        return Ok(None);
    };
    if id.is_empty() {
        return Ok(None);
    }
    Ok(crate::sources::netease::song_cover(id, None).await)
}

/// 网易云源搜索：返回可以加入歌单/直接播放的 `netease:<id>` 条目。
#[tauri::command]
pub(crate) async fn search_netease_tracks(
    keyword: String,
    page: Option<u32>,
) -> Result<Vec<SearchVideo>, String> {
    crate::sources::netease::search_tracks(&keyword, page.unwrap_or(1), 30).await
}

#[tauri::command]
pub(crate) async fn get_music_ranking(
    state: tauri::State<'_, AppState>,
    force_refresh: Option<bool>,
) -> Result<Vec<RankingTrack>, String> {
    if !force_refresh.unwrap_or(false) {
        if let Some(cached) = state.ranking_cache.read().await.as_ref().cloned() {
            return Ok(cached);
        }
    }

    let tracks = state.ranking.music_ranking().await?;
    *state.ranking_cache.write().await = Some(tracks.clone());
    Ok(tracks)
}
