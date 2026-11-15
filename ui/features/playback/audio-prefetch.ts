import { invoke } from "../../platform/runtime-api.ts";
import { getApplicationStore } from "../home/home.ts";
import { audio } from "../../platform/main-window-refs.ts";

// 已解析播放地址的短期缓存：同一首歌再次播放、或预取命中的歌，直接复用地址。
const PREPARED_TTL_MS = 120_000;
const PREPARED_LIMIT = 20;
const PREFETCH_DELAY_MS = 800;
const PREFETCH_AHEAD = 3;

type PreparedAudioInfo = Awaited<ReturnType<typeof invoke<"prepare_audio">>>;

const prepared = new Map<string, { at: number; info: PreparedAudioInfo }>();
const inFlight = new Set<string>();
let scheduled: number | null = null;

function cacheKey(bvid: string, cid: number | null | undefined): string {
  return bvid + "|" + (cid ?? "");
}

function isSynthetic(bvid: string): boolean {
  return bvid.startsWith("netease:") || bvid.startsWith("qq:");
}

function readPreparedAudio(bvid: string, cid: number | null | undefined): PreparedAudioInfo | null {
  const keys = [cacheKey(bvid, cid), cacheKey(bvid, null)];
  for (const key of keys) {
    const entry = prepared.get(key);
    if (!entry) continue;
    if (Date.now() - entry.at > PREPARED_TTL_MS) {
      prepared.delete(key);
      continue;
    }
    return entry.info;
  }
  return null;
}

function rememberPreparedAudio(bvid: string, cid: number | null | undefined, info: PreparedAudioInfo): void {
  const key = cacheKey(bvid, cid);
  if (prepared.size >= PREPARED_LIMIT && !prepared.has(key)) {
    const oldest = prepared.keys().next();
    if (!oldest.done) prepared.delete(oldest.value);
  }
  prepared.set(key, { at: Date.now(), info });
}

function scheduleAudioPrefetch(currentIndex: number): void {
  if (scheduled !== null) window.clearTimeout(scheduled);
  scheduled = window.setTimeout(() => {
    scheduled = null;
    void runPrefetch(currentIndex);
  }, PREFETCH_DELAY_MS);
}

function candidateIndexes(currentIndex: number): number[] {
  const state = getApplicationStore().getState().playbackQueue;
  const total = state.queue.length;
  if (total === 0) return [];
  if (state.shuffle) {
    // 末尾是下一首，向前取最多 5 首；只读取，不改变随机顺序。
    return [...new Set(state.randomRemaining.slice(-PREFETCH_AHEAD).reverse())].filter(index => index !== currentIndex);
  }
  const indexes: number[] = [];
  for (let step = 1; step <= PREFETCH_AHEAD; step += 1) {
    const index = currentIndex + step;
    if (index < total) indexes.push(index);
    else if (state.loopMode === "list") indexes.push(index - total);
    else break;
  }
  return indexes;
}

async function warmAudio(audioUrl: string): Promise<void> {
  if (!audioUrl) return;
  const response = await fetch(audioUrl, { headers: { Range: "bytes=0-262143" } });
  if (response.ok || response.status === 206) await response.arrayBuffer();
}

async function runPrefetch(currentIndex: number): Promise<void> {
  // 只有真正开始出声后才预取，避免起播阶段和测试环境空转抢资源。
  if (!(audio.currentTime > 0.5)) return;
  const state = getApplicationStore().getState().playbackQueue;
  for (const index of candidateIndexes(currentIndex)) {
    const now = getApplicationStore().getState().playbackQueue.currentIndex;
    if (now !== currentIndex || now < 0) return;
    const track = state.queue[index];
    if (!track || isSynthetic(track.bvid)) continue;
    const key = cacheKey(track.bvid, null);
    if (prepared.has(key) || inFlight.has(key)) continue;
    inFlight.add(key);
    try {
      const info = await invoke("prepare_audio", {
        bvId: track.bvid,
        cid: null,
        cacheCid: null,
        page: null,
        part: null,
        durationSeconds: track.durationSeconds || null,
      });
      prepared.set(key, { at: Date.now(), info });
      // 预热音频首段：让本地代理与 CDN 的 DNS/TLS/首字节提前建立，点下一首时更快出声。
      void warmAudio(info.audioUrl).catch(() => {});
    } catch {
      // 预取失败不提示，真正播放时仍会按原链路解析。
    } finally {
      inFlight.delete(key);
    }
  }
}

export { readPreparedAudio, rememberPreparedAudio, scheduleAudioPrefetch };
