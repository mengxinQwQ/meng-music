import { readSettingsCollectionPrefs } from "../settings/settings-adapter.ts";
import { MAX_AUDIO_RECOVERIES } from "../../shared/controller-runtime.ts";

function readShuffleCollectionPrefs(): ReturnType<typeof readSettingsCollectionPrefs> { return readSettingsCollectionPrefs(); }

function shouldRecoverAudio(errorCode: number | undefined, isCurrent: boolean, hasPlayed: boolean, attempts: number): boolean {
  return errorCode === 2 && isCurrent && hasPlayed && attempts < MAX_AUDIO_RECOVERIES;
}

// 与 src-tauri/src/loudness.rs::lufs_to_gain 有两份公式实现，改一处必须同步。
function lufsToGain(lufs: number | null | undefined): number {
  if (lufs === null || lufs === undefined || !Number.isFinite(lufs)) {
    return 1.0;
  }
  const gainDb = Math.min(0, Math.max(-12, -14 - lufs));
  return 10 ** (gainDb / 20);
}

type LoudnessProfile = { integratedLufs: number; segments: readonly number[] };

/// 逐段均衡：把每段 RMS 换算成相对整轨 LUFS 的响度，再算到目标电平的增益。
/// 与整轨公式同源（-14 LUFS），区别是允许放大 +12dB，交给限幅器兜底。
function profileGainDb(profile: LoudnessProfile | null | undefined, timeSeconds: number): number | null {
  if (!profile || !Number.isFinite(profile.integratedLufs) || !profile.segments.length) return null;
  const segments = profile.segments.filter((value) => Number.isFinite(value));
  if (!segments.length) return null;
  const mean = segments.reduce((sum, value) => sum + value, 0) / segments.length;
  const offset = profile.integratedLufs - mean;
  const index = Math.min(segments.length - 1, Math.max(0, Math.floor(Number(timeSeconds) / 2)));
  const lufs = segments[index] + offset;
  const gainDb = -14 - lufs;
  return Math.min(12, Math.max(-18, gainDb));
}

function dbToGain(db: number): number {
  return 10 ** (db / 20);
}

export { dbToGain, lufsToGain, profileGainDb, readShuffleCollectionPrefs, shouldRecoverAudio };
