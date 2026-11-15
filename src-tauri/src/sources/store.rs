//! 外部歌单导入记录：记录 B站条目对应的网易云 / QQ 曲目，供「重匹配」使用。

use serde::{Deserialize, Serialize};
use std::path::Path;

pub(crate) const FILE: &str = "external-matches.json";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalMatchRecord {
    pub bvid: String,
    pub source: String,
    pub song_id: String,
    pub title: String,
    #[serde(default)]
    pub artists: Vec<String>,
    #[serde(default)]
    pub duration_seconds: u64,
    #[serde(default)]
    pub playlist_id: String,
    /// B站侧标题，缓存命中时直接复用，避免再搜一次。
    #[serde(default)]
    pub video_title: String,
    #[serde(default)]
    pub uploader: String,
    #[serde(default)]
    pub thumbnail_url: String,
    /// 上次匹配的置信度；缓存命中时据此还原本来的档次。
    #[serde(default)]
    pub confidence: Option<f64>,
    /// B站视频时长（与曲目时长可能不同），缓存命中时用于条目展示。
    #[serde(default)]
    pub video_duration_seconds: Option<u64>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct MatchFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    records: Vec<ExternalMatchRecord>,
}

fn read_file(guard: &crate::storage::StorageGuard, path: &Path) -> Result<MatchFile, String> {
    if !path.exists() {
        return Ok(MatchFile {
            version: 1,
            records: Vec::new(),
        });
    }
    let content = crate::storage::read_to_string(guard, path)
        .map_err(|error| format!("读取外部匹配记录失败：{error}"))?;
    if content.trim().is_empty() {
        return Ok(MatchFile {
            version: 1,
            records: Vec::new(),
        });
    }
    serde_json::from_str(&content).map_err(|error| format!("解析外部匹配记录失败：{error}"))
}

/// 合并写入；同一个 bvid 只保留最新记录。
///
/// 前端保存的旧记录只有基础字段，这里对新增的展示字段做「空值不覆盖」，
/// 避免刚写入的缓存元数据被后续的 remember 冲掉。
pub(crate) fn remember(
    guard: &crate::storage::StorageGuard,
    path: &Path,
    incoming: Vec<ExternalMatchRecord>,
) -> Result<(), String> {
    let mut file = read_file(guard, path)?;
    file.version = 1;
    for mut record in incoming {
        let key = record.bvid.to_ascii_lowercase();
        // 一首歌只保留一条记录：换了 B站 匹配后，旧 bvid 的记录要丢掉，
        // 否则按 songId 查缓存会命中旧匹配。
        file.records.retain(|item| {
            item.bvid.to_ascii_lowercase() == key
                || item.source != record.source
                || item.song_id != record.song_id
        });
        if let Some(existing) = file
            .records
            .iter_mut()
            .find(|item| item.bvid.to_ascii_lowercase() == key)
        {
            let keep = |incoming: &str, current: &str| {
                if incoming.trim().is_empty() {
                    current.to_owned()
                } else {
                    incoming.to_owned()
                }
            };
            record.video_title = keep(&record.video_title, &existing.video_title);
            record.uploader = keep(&record.uploader, &existing.uploader);
            record.thumbnail_url = keep(&record.thumbnail_url, &existing.thumbnail_url);
            if record.confidence.is_none() {
                record.confidence = existing.confidence;
            }
            if record.video_duration_seconds.is_none() {
                record.video_duration_seconds = existing.video_duration_seconds;
            }
            *existing = record;
        } else {
            file.records.push(record);
        }
    }
    crate::storage::write_json_atomic(guard, path, &file)
        .map_err(|error| format!("保存外部匹配记录失败：{error}"))
}

/// 按「来源 + 曲目 ID」查缓存；只认真正的 B站条目（合成 ID 不能当匹配结果）。
pub(crate) fn find_by_song(
    guard: &crate::storage::StorageGuard,
    path: &Path,
    source: &str,
    song_id: &str,
) -> Result<Option<ExternalMatchRecord>, String> {
    let file = read_file(guard, path)?;
    Ok(file.records.into_iter().find(|record| {
        record.source == source
            && record.song_id == song_id
            && (record.bvid.starts_with("BV") || record.bvid.starts_with("bv"))
    }))
}

pub(crate) fn list(
    guard: &crate::storage::StorageGuard,
    path: &Path,
    bvids: &[String],
) -> Result<Vec<ExternalMatchRecord>, String> {
    let file = read_file(guard, path)?;
    // 歌单里的外部音源条目用 `netease:<id>` / `qq:<id>` 合成 ID，重匹配时是按这个 ID 查的，
    // 而记录里的 bvid 是匹配到的 B站视频；两种键都要认，否则这些条目会「查不到记录」。
    let wanted_bvids: std::collections::HashSet<String> = bvids
        .iter()
        .filter(|bvid| !bvid.contains(':'))
        .map(|bvid| bvid.to_ascii_lowercase())
        .collect();
    let wanted_songs: std::collections::HashSet<(String, String)> = bvids
        .iter()
        .filter_map(|bvid| {
            bvid.split_once(':').and_then(|(source, song_id)| {
                matches!(source, "netease" | "qq")
                    .then(|| (source.to_ascii_lowercase(), song_id.to_ascii_lowercase()))
            })
        })
        .collect();
    Ok(file
        .records
        .into_iter()
        .filter(|record| {
            wanted_bvids.contains(&record.bvid.to_ascii_lowercase())
                || wanted_songs.contains(&(
                    record.source.to_ascii_lowercase(),
                    record.song_id.to_ascii_lowercase(),
                ))
        })
        .collect())
}

/// 读取全部记录，供合并去重一次性建立索引。
pub(crate) fn all(
    guard: &crate::storage::StorageGuard,
    path: &Path,
) -> Result<Vec<ExternalMatchRecord>, String> {
    Ok(read_file(guard, path)?.records)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(bvid: &str, song_id: &str) -> ExternalMatchRecord {
        ExternalMatchRecord {
            bvid: bvid.into(),
            source: "netease".into(),
            song_id: song_id.into(),
            title: "Letters to me".into(),
            artists: vec!["歌手".into()],
            duration_seconds: 200,
            playlist_id: "p1".into(),
            video_title: String::new(),
            uploader: String::new(),
            thumbnail_url: String::new(),
            confidence: None,
            video_duration_seconds: None,
        }
    }

    #[test]
    fn merges_and_filters_records() {
        let dir = std::env::temp_dir().join(format!("bili-ext-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE);
        let guard = crate::storage::lock_storage().unwrap();
        remember(&guard, &path, vec![record("BV1", "1"), record("BV2", "2")]).unwrap();
        remember(&guard, &path, vec![record("BV1", "9")]).unwrap();
        let all = list(&guard, &path, &["bv1".into(), "BV2".into()]).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(
            all.iter().find(|item| item.bvid == "BV1").unwrap().song_id,
            "9"
        );
        assert!(list(&guard, &path, &["BV9".into()]).unwrap().is_empty());
        // 歌单里的外部条目用合成 ID 查询，要按 source+songId 命中同一条记录。
        let by_song = list(&guard, &path, &["netease:2".into()]).unwrap();
        assert_eq!(by_song.len(), 1);
        assert_eq!(by_song[0].bvid, "BV2");
        assert!(list(&guard, &path, &["qq:2".into()]).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn remember_keeps_cached_metadata_when_a_bare_record_arrives() {
        let dir = std::env::temp_dir().join(format!("bili-ext-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE);
        let guard = crate::storage::lock_storage().unwrap();
        let mut rich = record("BV1", "1");
        rich.video_title = "B站标题".into();
        rich.uploader = "UP 主".into();
        rich.thumbnail_url = "https://example.test/cover.jpg".into();
        rich.confidence = Some(0.82);
        remember(&guard, &path, vec![rich]).unwrap();
        // 前端补记录时只带基础字段，不覆盖缓存元数据。
        remember(&guard, &path, vec![record("BV1", "1")]).unwrap();
        let found = find_by_song(&guard, &path, "netease", "1")
            .unwrap()
            .expect("cached record");
        assert_eq!(found.video_title, "B站标题");
        assert_eq!(found.uploader, "UP 主");
        assert_eq!(found.confidence, Some(0.82));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn remember_replaces_the_previous_match_of_the_same_song() {
        let dir = std::env::temp_dir().join(format!("bili-ext-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE);
        let guard = crate::storage::lock_storage().unwrap();
        remember(&guard, &path, vec![record("BV1", "1")]).unwrap();
        // 改了匹配：同一个 songId 换成另一个 bvid，旧记录必须消失。
        remember(&guard, &path, vec![record("BV2", "1")]).unwrap();
        let found = find_by_song(&guard, &path, "netease", "1")
            .unwrap()
            .expect("match record");
        assert_eq!(found.bvid, "BV2");
        assert!(list(&guard, &path, &["BV1".into()]).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn find_by_song_ignores_synthetic_library_ids() {
        let dir = std::env::temp_dir().join(format!("bili-ext-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE);
        let guard = crate::storage::lock_storage().unwrap();
        remember(&guard, &path, vec![record("netease:1", "1")]).unwrap();
        assert!(find_by_song(&guard, &path, "netease", "1")
            .unwrap()
            .is_none());
        remember(&guard, &path, vec![record("BV1", "1")]).unwrap();
        assert_eq!(
            find_by_song(&guard, &path, "netease", "1")
                .unwrap()
                .expect("bv record")
                .bvid,
            "BV1"
        );
        // 来源不匹配时不命中。
        assert!(find_by_song(&guard, &path, "qq", "1").unwrap().is_none());
        std::fs::remove_dir_all(&dir).ok();
    }
}
