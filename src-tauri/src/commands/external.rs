//! 外部音源（网易云 / QQ 音乐）歌单导入与 B站匹配命令。

use crate::sources::matching::{self, Candidate, MatchQuality};
use crate::sources::store::ExternalMatchRecord;
use crate::sources::throttle::MatchOutcome as QueueOutcome;
use crate::sources::{self, ExternalPlaylist, ExternalSource, MatchOutcome};
use crate::AppState;
use std::path::PathBuf;
use std::time::Duration;

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .map_err(|error| format!("无法创建外部音源客户端：{error}"))
}

/// 拉取公开歌单元数据（不做匹配，匹配由 `match_external_track` 逐条完成）。
#[tauri::command]
pub(crate) async fn fetch_external_playlist(link: String) -> Result<ExternalPlaylist, String> {
    let (source, id) = sources::parse_playlist_link(&link)?;
    let client = http_client()?;
    let page = match source {
        ExternalSource::Netease => sources::netease::fetch_playlist(&client, &id).await?,
        ExternalSource::Qq => sources::qq::fetch_playlist(&client, &id).await?,
    };
    if page.tracks.is_empty() {
        return Err("该歌单没有可导入的曲目（可能为空或需要登录）。".to_owned());
    }
    Ok(ExternalPlaylist {
        source,
        title: page.title,
        cover_url: page.cover_url,
        tracks: page.tracks,
    })
}

fn matches_path() -> Result<(crate::storage::StorageGuard, PathBuf), String> {
    let guard = crate::storage::lock_storage()?;
    let path = crate::library::external_matches_path(&guard)?;
    Ok((guard, path))
}

/// 缓存命中：把上次的 B站匹配直接还原成结果，不再发起搜索。
fn cached_outcome(source: &str, song_id: &str) -> Option<MatchOutcome> {
    let (guard, path) = matches_path().ok()?;
    let record = sources::store::find_by_song(&guard, &path, source, song_id).ok()??;
    if record.video_title.trim().is_empty() {
        // 旧记录没有展示字段，无法重建条目，退回重新搜索。
        return None;
    }
    let confidence = record.confidence.unwrap_or(1.0);
    Some(MatchOutcome {
        bvid: record.bvid.clone(),
        title: record.video_title.clone(),
        uploader: record.uploader.clone(),
        thumbnail_url: record.thumbnail_url.clone(),
        duration_seconds: record
            .video_duration_seconds
            .unwrap_or(record.duration_seconds),
        confidence,
        quality: quality_label(matching::quality_for(confidence)).to_owned(),
    })
}

fn quality_label(quality: MatchQuality) -> &'static str {
    match quality {
        MatchQuality::High => "high",
        MatchQuality::Low => "low",
        MatchQuality::None => "none",
    }
}

fn cache_match(
    source: &str,
    song_id: &str,
    title: &str,
    artists: &[String],
    duration: u64,
    outcome: &MatchOutcome,
) {
    if source.is_empty() || song_id.is_empty() || !outcome.bvid.starts_with("BV") {
        return;
    }
    let Ok((guard, path)) = matches_path() else {
        return;
    };
    let record = ExternalMatchRecord {
        bvid: outcome.bvid.clone(),
        source: source.to_owned(),
        song_id: song_id.to_owned(),
        title: title.to_owned(),
        artists: artists.to_vec(),
        duration_seconds: duration,
        playlist_id: String::new(),
        video_title: outcome.title.clone(),
        uploader: outcome.uploader.clone(),
        thumbnail_url: outcome.thumbnail_url.clone(),
        confidence: Some(outcome.confidence),
        video_duration_seconds: Some(outcome.duration_seconds),
    };
    // 缓存只是加速手段，写失败不影响本次匹配结果。
    let _ = sources::store::remember(&guard, &path, vec![record]);
}

fn candidates(results: &[crate::search::SearchVideo]) -> Vec<Candidate> {
    results
        .iter()
        .map(|video| Candidate {
            bvid: video.bvid.clone(),
            title: video.title.clone(),
            uploader: video.uploader.clone(),
            duration_seconds: video.duration_seconds,
            // 搜索已限定音乐区（tids=3），这里不再叠加分区惩罚。
            tid: 3,
            page_count: 0,
            play_count: video.play_count,
        })
        .collect()
}

/// 音频校验用的源音频：只有网易云可匿名取流时才有（VIP 拿不到就跳过）。
async fn source_envelope(source: &str, song_id: &str) -> Option<Vec<f32>> {
    if source != "netease" || song_id.is_empty() {
        return None;
    }
    let client = crate::sources::audio::http_client().ok()?;
    let url = crate::sources::audio::resolve_netease(&client, song_id)
        .await
        .ok()?;
    crate::sources::audio_match::envelope_of(&url).await
}

/// 按元数据分数取前三名逐个比对音频，返回相似度最高的候选。
async fn audio_best(
    state: &AppState,
    ranked: &[(String, f64)],
    source_envelope: &[f32],
) -> Option<(String, f64)> {
    let mut best: Option<(String, f64)> = None;
    // 三首足够覆盖常见同名/翻唱；候选之间留间隔，避免连发 playurl 触发风控。
    for (bvid, _score) in ranked.iter().take(3) {
        let Some(envelope) = crate::sources::audio_match::video_envelope_cached(state, bvid).await
        else {
            continue;
        };
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        let similarity = crate::sources::audio_match::similarity(source_envelope, &envelope);
        if similarity >= crate::sources::audio_match::ACCEPT_SIMILARITY
            && best
                .as_ref()
                .is_none_or(|(_, current)| similarity > *current)
        {
            best = Some((bvid.clone(), similarity));
        }
    }
    best
}

/// 在 B站音乐区搜索并给单条曲目打分；返回最佳候选与置信度档次。
///
/// 走全局匹配队列：串行 + 最小间隔 + 风控退避，避免导入时连发搜索把 IP 打进 412。
/// `useCache` 为真时先查 `external-matches.json`，命中就直接返回（导入/重试场景）。
/// `audioMatch` 为真时，对「元数据拿不准」的候选再比一次音频（见 `sources::audio_match`）。
#[tauri::command]
pub(crate) async fn match_external_track(
    state: tauri::State<'_, AppState>,
    title: String,
    artists: Vec<String>,
    duration_seconds: u64,
    source: Option<String>,
    song_id: Option<String>,
    use_cache: Option<bool>,
    audio_match: Option<bool>,
) -> Result<Option<MatchOutcome>, String> {
    let title = title.trim().to_owned();
    if title.is_empty() {
        return Ok(None);
    }
    let source_name = source.unwrap_or_default();
    let song_id = song_id.unwrap_or_default();
    if use_cache.unwrap_or(false) && !source_name.is_empty() && !song_id.is_empty() {
        if let Some(outcome) = cached_outcome(&source_name, &song_id) {
            return Ok(Some(outcome));
        }
    }

    let query = if artists.is_empty() {
        title.clone()
    } else {
        format!("{title} {}", artists.join(" "))
    };
    state.match_queue.acquire().await;
    let mut results = match state
        .search
        .search_videos_page(&query, 1, Some(3), None, None, true)
        .await
    {
        Ok(results) => {
            state.match_queue.record(QueueOutcome::Success).await;
            results
        }
        Err(error) => {
            state
                .match_queue
                .record(QueueOutcome::from_error_message(&error))
                .await;
            return Err(error);
        }
    };
    let mut choice = matching::pick_best(&candidates(&results), &title, &artists, duration_seconds);

    // 只有第一轮没有高置信结果时才补一轮纯歌名搜索：多数曲目一次就够。
    if !artists.is_empty()
        && choice
            .as_ref()
            .is_none_or(|item| item.quality != MatchQuality::High)
    {
        state.match_queue.acquire().await;
        match state
            .search
            .search_videos_page(&title, 1, Some(3), None, None, true)
            .await
        {
            Ok(extra) => {
                state.match_queue.record(QueueOutcome::Success).await;
                for video in extra {
                    if !results.iter().any(|item| item.bvid == video.bvid) {
                        results.push(video);
                    }
                }
                choice =
                    matching::pick_best(&candidates(&results), &title, &artists, duration_seconds);
            }
            Err(error) => {
                // 补搜失败不影响已经拿到的第一轮结果，但要把退避记下来。
                state
                    .match_queue
                    .record(QueueOutcome::from_error_message(&error))
                    .await;
            }
        }
    }

    // 音频校验只处理「元数据拿不准」的情况：已经高置信的匹配不干预，避免把对的改错。
    // 开关打开时，无论元数据置信度高低都加入音频比对：按相似度在前五名里选最像的那个，
    // 相似度不够（或拿不到源音频）时保持元数据结果。
    // 音频校验只在「元数据拿不准」时才做：这一步每首最多 1 次源音频 + 3 次 playurl，
    // 全量跑会把 B站打成 412；高置信的匹配直接采信元数据结果。
    let ambiguous = choice
        .as_ref()
        .is_none_or(|item| item.quality != MatchQuality::High);
    if ambiguous && audio_match.unwrap_or(false) && !source_name.is_empty() {
        if let Some(envelope) = source_envelope(&source_name, &song_id).await {
            let ranked = matching::rank_candidates(
                &candidates(&results),
                &title,
                &artists,
                duration_seconds,
            );
            if let Some((bvid, _similarity)) = audio_best(&state, &ranked, &envelope).await {
                if let Some(score) = ranked
                    .iter()
                    .find(|(candidate, _)| candidate == &bvid)
                    .map(|(_, score)| *score)
                {
                    if score >= matching::LOW_CONFIDENCE_THRESHOLD {
                        choice = Some(matching::MatchChoice {
                            bvid,
                            confidence: score.max(0.7),
                            quality: MatchQuality::High,
                        });
                    }
                }
            }
        }
    }

    let Some(choice) = choice else {
        return Ok(None);
    };
    let Some(video) = results.into_iter().find(|video| video.bvid == choice.bvid) else {
        return Ok(None);
    };
    let outcome = MatchOutcome {
        bvid: video.bvid,
        title: video.title,
        uploader: video.uploader,
        thumbnail_url: video.thumbnail_url,
        duration_seconds: video.duration_seconds,
        confidence: choice.confidence,
        quality: quality_label(choice.quality).to_owned(),
    };
    cache_match(
        &source_name,
        &song_id,
        &title,
        &artists,
        duration_seconds,
        &outcome,
    );
    Ok(Some(outcome))
}

#[tauri::command]
pub(crate) fn remember_external_matches(records: Vec<ExternalMatchRecord>) -> Result<(), String> {
    if records.is_empty() {
        return Ok(());
    }
    let (guard, path) = matches_path()?;
    sources::store::remember(&guard, &path, records)
}

#[tauri::command]
pub(crate) fn list_external_matches(
    bvids: Vec<String>,
) -> Result<Vec<ExternalMatchRecord>, String> {
    let (guard, path) = matches_path()?;
    sources::store::list(&guard, &path, &bvids)
}
