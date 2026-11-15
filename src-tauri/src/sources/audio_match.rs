//! 音频校验（可选功能）：解码一小段音频，比较响度包络，给候选排序时做参考。
//!
//! 只取前 1MB（约 30–60 秒）在内存里解码，不落盘；解码器复用项目已有的 symphonia。
//! 设计原则：音频只用来「在候选之间排序」，不会否决元数据已经给出的高置信匹配。

use std::io::Cursor;
use std::time::Duration;
use symphonia::core::formats::{probe::Hint, TrackType};
use symphonia::core::io::MediaSourceStream;

/// 最多下载 1MB，够 30–60 秒。
const MAX_BYTES: u64 = 1_048_576;
/// 包络粒度：10ms 一帧。
const FRAME_MS: usize = 10;
/// 最多保留 40 秒包络。
const MAX_FRAMES: usize = 4_000;
/// 对齐时允许的最大偏移（帧）：±4 秒，覆盖常见片头。
const MAX_OFFSET: usize = 400;
/// 重叠部分至少要占较短一段的一半，短于这个比例视为无效比对。
const MIN_OVERLAP_RATIO: f64 = 0.5;
/// 视为「同一段录音」的相似度下限。
pub(crate) const ACCEPT_SIMILARITY: f64 = 0.55;

/// B站音频 CDN 需要 Referer；网易云直链用音乐站 Referer。按主机名判断，避免向无关域名发请求头。
fn referer_for(url: &reqwest::Url) -> &'static str {
    let host = url.host_str().unwrap_or_default();
    if host.ends_with("126.net") || host.ends_with("127.net") {
        "https://music.163.com/"
    } else if host.ends_with("bilivideo.com")
        || host.ends_with("bilivideo.cn")
        || host.ends_with("bilibili.com")
    {
        "https://www.bilibili.com"
    } else {
        "https://www.bilibili.com"
    }
}

async fn download(url: &str) -> Option<Vec<u8>> {
    let parsed = reqwest::Url::parse(url).ok()?;
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(25))
        .build()
        .ok()?;
    let mut response = client
        .get(parsed.clone())
        .header(reqwest::header::RANGE, format!("bytes=0-{}", MAX_BYTES - 1))
        .header(reqwest::header::REFERER, referer_for(&parsed))
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    // 服务端可能忽略 Range：自己按上限截断，绝不整首读进内存。
    let mut bytes = Vec::with_capacity(MAX_BYTES as usize);
    while bytes.len() < MAX_BYTES as usize {
        let chunk = response.chunk().await.ok()??;
        let take = (MAX_BYTES as usize - bytes.len()).min(chunk.len());
        bytes.extend_from_slice(&chunk[..take]);
        if take == 0 {
            break;
        }
    }
    (!bytes.is_empty()).then_some(bytes)
}

fn decode_envelope(bytes: Vec<u8>) -> Option<Vec<f32>> {
    let source = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("m4a");
    let mut format = symphonia::default::get_probe()
        .probe(&hint, source, Default::default(), Default::default())
        .ok()?;
    let track = format.default_track(TrackType::Audio)?.clone();
    let params = track.codec_params.as_ref()?.audio()?;
    let sample_rate = params.sample_rate.unwrap_or(44_100) as usize;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &Default::default())
        .ok()?;
    let frame_len = (sample_rate / (1_000 / FRAME_MS)).max(1);
    let mut envelope = Vec::with_capacity(MAX_FRAMES);
    let mut samples: Vec<f32> = Vec::new();
    while envelope.len() < MAX_FRAMES {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            Err(_) => break,
        };
        if packet.track_id != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(_) => break,
        };
        let channels = decoded.spec().channels().count().max(1);
        samples.resize(decoded.samples_interleaved(), 0.0);
        decoded.copy_to_slice_interleaved(samples.as_mut_slice());
        for chunk in samples.chunks(frame_len.saturating_mul(channels)) {
            if envelope.len() >= MAX_FRAMES {
                break;
            }
            let mut sum = 0.0f32;
            let mut count = 0usize;
            for frame in chunk.chunks(channels) {
                let mono = frame.iter().sum::<f32>() / channels as f32;
                sum += mono * mono;
                count += 1;
            }
            if count == 0 {
                continue;
            }
            envelope.push((sum / count as f32).sqrt());
        }
    }
    (!envelope.is_empty()).then_some(envelope)
}

/// 网易云歌曲的响度包络：拿不到（VIP/付费）返回 None。
pub(crate) async fn netease_song_envelope(song_id: &str) -> Option<Vec<f32>> {
    let client = crate::sources::audio::http_client().ok()?;
    let url = crate::sources::audio::resolve_netease(&client, song_id)
        .await
        .ok()?;
    envelope_of(&url).await
}

static ENVELOPE_CACHE: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<String, Option<Vec<f32>>>>,
> = std::sync::OnceLock::new();

/// 带缓存的视频包络：同一首候选在批量匹配中只取样一次，减少 B站 playurl 请求。
pub(crate) async fn video_envelope_cached(
    state: &crate::state::AppState,
    bvid: &str,
) -> Option<Vec<f32>> {
    if let Some(cached) = ENVELOPE_CACHE
        .get_or_init(Default::default)
        .lock()
        .ok()
        .and_then(|cache| cache.get(bvid).cloned())
    {
        return cached;
    }
    let fetched = video_envelope(state, bvid).await;
    if let Ok(mut cache) = ENVELOPE_CACHE.get_or_init(Default::default).lock() {
        cache.insert(bvid.to_owned(), fetched.clone());
    }
    fetched
}

/// B站视频（第 1P）的响度包络；只走游客解析，不落 yt-dlp。
pub(crate) async fn video_envelope(state: &crate::state::AppState, bvid: &str) -> Option<Vec<f32>> {
    let url = crate::resolve::audio_sample_url(state, bvid).await?;
    envelope_of(&url).await
}

/// 取一段音频的响度包络。
pub(crate) async fn envelope_of(url: &str) -> Option<Vec<f32>> {
    decode_envelope(download(url).await?)
}

fn normalized(window: &[f32]) -> Vec<f32> {
    let mean = window.iter().sum::<f32>() / window.len().max(1) as f32;
    let centered: Vec<f32> = window.iter().map(|value| value - mean).collect();
    let energy = (centered.iter().map(|value| value * value).sum::<f32>()
        / centered.len().max(1) as f32)
        .sqrt();
    if energy <= f32::EPSILON {
        return vec![0.0; centered.len()];
    }
    centered.into_iter().map(|value| value / energy).collect()
}

/// 取能量最集中的一段（默认 20 秒），避开片头、静音和尾奏。
fn loudest_window(envelope: &[f32]) -> Vec<f32> {
    let window = (2_000).min(envelope.len());
    if window == 0 {
        return Vec::new();
    }
    let mut best = 0usize;
    let mut best_energy = -1.0f32;
    for start in 0..=(envelope.len() - window) {
        let energy: f32 = envelope[start..start + window]
            .iter()
            .map(|value| value * value)
            .sum();
        if energy > best_energy {
            best_energy = energy;
            best = start;
        }
    }
    normalized(&envelope[best..best + window])
}

/// 归一化互相关；允许整体平移（片头/片尾），返回最佳相似度 0–1。
pub(crate) fn similarity(a: &[f32], b: &[f32]) -> f64 {
    let a = loudest_window(a);
    let b = loudest_window(b);
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut best = 0.0f64;
    for offset in -(MAX_OFFSET as isize)..=(MAX_OFFSET as isize) {
        let (a_start, b_start) = if offset >= 0 {
            (offset as usize, 0usize)
        } else {
            (0usize, (-offset) as usize)
        };
        let length = a.len().min(b.len()).saturating_sub(a_start.max(b_start));
        if length == 0 {
            continue;
        }
        let overlap = length as f64 / a.len().min(b.len()) as f64;
        if overlap < MIN_OVERLAP_RATIO {
            continue;
        }
        if a_start + length > a.len() || b_start + length > b.len() {
            continue;
        }
        let mut sum = 0.0f64;
        for index in 0..length {
            sum += a[a_start + index] as f64 * b[b_start + index] as f64;
        }
        best = best.max((sum / length as f64).clamp(0.0, 1.0));
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frames: usize, shift: usize) -> Vec<f32> {
        let mut values = vec![0.0f32; shift];
        values.extend((0..frames).map(|index| (index as f32 * 0.05).sin().abs() + 0.2));
        values
    }

    #[test]
    fn identical_envelopes_are_similar_and_shift_tolerant() {
        let base = tone(2_000, 0);
        assert!(similarity(&base, &base) > 0.9);
        // 前面多 2 秒（200 帧）的片头，仍然应该高度相似。
        let shifted = tone(2_000, 200);
        assert!(similarity(&base, &shifted) > 0.8);
    }

    #[test]
    fn unrelated_envelopes_score_low() {
        let a = tone(2_000, 0);
        let b: Vec<f32> = (0..2_000)
            .map(|index| ((index as f32 * 0.31).cos()).abs() + 0.1)
            .collect();
        assert!(similarity(&a, &b) < ACCEPT_SIMILARITY);
    }

    #[test]
    fn empty_or_flat_envelopes_do_not_panic() {
        assert_eq!(similarity(&[], &[]), 0.0);
        let flat = vec![0.5f32; 2_000];
        assert_eq!(similarity(&flat, &flat), 0.0);
    }
}
