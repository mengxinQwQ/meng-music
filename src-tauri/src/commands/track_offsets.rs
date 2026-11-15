use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// 单曲播放区间：start 秒起播，end 秒视为歌曲结束（跳真实结尾并自然触发 ended）。
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackOffset {
    pub start: Option<f64>,
    pub end: Option<f64>,
}

fn offsets_path() -> Result<(crate::storage::StorageGuard, PathBuf), String> {
    let guard = crate::storage::lock_storage()?;
    let path = crate::library::track_offsets_path(&guard)?;
    Ok((guard, path))
}

fn read_offsets(
    guard: &crate::storage::StorageGuard,
    path: &Path,
) -> Result<HashMap<String, TrackOffset>, String> {
    let bytes = match crate::storage::read(guard, path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(HashMap::new()),
        Err(error) => return Err(format!("track offsets read failed: {error}")),
    };
    if bytes.is_empty() {
        return Ok(HashMap::new());
    }
    let value: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("track offsets parse failed: {error}"))?;
    // 新格式 {version, offsets}；兼容旧版直接存 bvid 映射的文件。
    let map = value.get("offsets").cloned().unwrap_or(value);
    serde_json::from_value(map).map_err(|error| format!("track offsets parse failed: {error}"))
}

fn write_offsets(
    guard: &crate::storage::StorageGuard,
    path: &Path,
    offsets: &HashMap<String, TrackOffset>,
) -> Result<(), String> {
    let value = serde_json::json!({ "version": 1, "offsets": offsets });
    let bytes = serde_json::to_vec_pretty(&value)
        .map_err(|error| format!("track offsets encode failed: {error}"))?;
    crate::storage::write_bytes_atomic(guard, path, &bytes)
        .map_err(|error| format!("track offsets write failed: {error}"))
}

#[tauri::command]
pub(crate) fn list_track_offsets() -> Result<HashMap<String, TrackOffset>, String> {
    let (guard, path) = offsets_path()?;
    read_offsets(&guard, &path)
}

#[tauri::command]
pub(crate) fn set_track_offset(
    bvid: String,
    start: Option<f64>,
    end: Option<f64>,
) -> Result<(), String> {
    let key = bvid.trim();
    if key.is_empty() {
        return Err("invalid bvid for track offset".to_owned());
    }
    let validate = |value: Option<f64>| -> Result<Option<f64>, String> {
        match value {
            Some(seconds) if !seconds.is_finite() || seconds < 0.0 => {
                Err("invalid track offset seconds".to_owned())
            }
            other => Ok(other),
        }
    };
    let start = validate(start)?;
    let end = validate(end)?;
    if let (Some(start), Some(end)) = (start, end) {
        if end <= start {
            return Err("track offset end must be after start".to_owned());
        }
    }
    let (guard, path) = offsets_path()?;
    let mut offsets = read_offsets(&guard, &path)?;
    if start.is_none() && end.is_none() {
        offsets.remove(key);
    } else {
        offsets.insert(key.to_owned(), TrackOffset { start, end });
    }
    write_offsets(&guard, &path, &offsets)
}
