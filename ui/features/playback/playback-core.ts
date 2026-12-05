import {revealPlaybackBar} from "../../app/shell-stages.ts";
import { installPageCallbacks } from "../../app/root-controls.ts";
import { readSearchDraft } from "../../platform/draft-ports.ts";
import { installPlaybackCallbacks } from "./root-playback.ts";
import { readPreparedAudio, rememberPreparedAudio, scheduleAudioPrefetch } from "./audio-prefetch.ts";
import { findEnabledPageIndex, isPageDisabled, pickRandomEnabledPageIndex } from "../pages/page-selection.ts";
import { buildDisplayTrack, displayThumbnailUrl, formatDuration, isBvId, normalizeTrack, normalizeVideoPage, playbackFailureMessage, playbackTrackSnapshot, unavailableTrackReason } from "../../shared/track-utils.ts";
import type { SearchPageCommit } from "../search/search-state.ts";
import { invoke } from "../../platform/runtime-api.ts";
import { audio, resumePlayPauseButton } from "../../platform/main-window-refs.ts";
import { LOOP_MODES, MAX_AUDIO_RECOVERIES, MAX_CONSECUTIVE_RESOLVE_FAILURES, PLAYBACK_STATE_SAVE_INTERVAL_MS } from "../../shared/controller-runtime.ts";
import { dbToGain, lufsToGain, readShuffleCollectionPrefs, shouldRecoverAudio } from "./playback-policy.ts";
import { applyNormalizationGain, ensureNormalizationGraph, isNormalizationGraphActive, resumeNormalizationGraph } from "./normalization-audio.ts";
import { clearPlaybackNotice, showPlaybackNotice } from "./playback-notice.ts";
import type { PageSelection } from "../tracks/track-list-model.ts";
import type { QueueInput } from "./playback-queue-state.ts";
import { libraryQueueEntries } from "./playback-queue-state.ts";
import { getApplicationStore } from "../home/home.ts";
import { clearLibraryUnavailable, getLibrarySnapshot, markLibraryUnavailable, openLoudnessModal, renderLibraryViews } from "../library/library-ui.ts";
import { appendSearchDisplay, fillSearchMetadata, getSearchSnapshot, recognizeSearchBv, renderSearchResults, resetSearchForBv, runSearch, setSearchPlaybackBusy } from "../search/search.ts";
import { getPlaybackCommands, isLoudnessNormalizationEnabled, setNormalizationGain } from "../settings/appearance.ts";
import { setPlaybackStatus } from "./playback-messages.ts";
type PlaybackStartPage = Partial<Omit<CommandContract.VideoPage, "page" | "cid"> & Pick<CommandContract.PlaybackState, "page" | "cid">>;

let cacheRequestPromise: Promise<void> | null = null;
let recoveryPromise: Promise<void> | null = null;


function getRequestSnapshot() { return getApplicationStore().getState().playbackRequest; }
function getRequestActions() { return getApplicationStore().actions.playbackRequest; }

function getSessionSnapshot() { return getApplicationStore().getState().playbackSession; }
function getSessionActions() { return getApplicationStore().actions.playbackSession; }

function getQueueSnapshot() { return getApplicationStore().getState().playbackQueue; }
function getQueueActions() { return getApplicationStore().actions.playbackQueue; }

function currentTrackSnapshot() {
  const displayTrack = getQueueSnapshot().currentDisplayTrack;
  if (
    displayTrack &&
    getSessionSnapshot().currentPages.length > 1 &&
    getQueueSnapshot().currentIndex >= 0 &&
    getQueueSnapshot().currentIndex < getQueueSnapshot().queue.length
  ) {
    return {
      ...displayTrack,
      hasCurrent: true,
    };
  }

  const video = getQueueActions().activeTrack();
  return {
    bvid: video?.bvid ?? "",
    title: video?.title ?? "尚未播放",
    uploader: video?.uploader ?? "—",
    thumbnailUrl: displayThumbnailUrl(video?.thumbnailUrl ?? ""),
    durationSeconds: Number(video?.durationSeconds) || 0,
    hasCurrent:
      getQueueSnapshot().currentIndex >= 0 &&
      getQueueSnapshot().currentIndex < getQueueSnapshot().queue.length,
  };
}

function currentPlayableTrack(): CommandContract.TrackSnapshotInput | null {
  if (
    getQueueSnapshot().currentIndex < 0 ||
    getQueueSnapshot().currentIndex >= getQueueSnapshot().queue.length
  ) {
    return null;
  }
  const track = normalizeTrack(getQueueActions().activeTrack());
  return track.bvid ? track : null;
}

function resetCurrentPageState() {
  getSessionActions().setCurrentPages([]);
  getQueueActions().resetPage();

}

function hasMultipleCurrentPages() {
  return getSessionSnapshot().currentPages.length > 1;
}

function currentVideoPage() {
  if (!hasMultipleCurrentPages()) {
    return null;
  }
  return getSessionSnapshot().currentPages[getQueueSnapshot().currentPageIndex] ?? null;
}

function currentAudioCacheCid() {
  return currentVideoPage()?.cid ?? getSessionSnapshot().currentPages[0]?.cid ?? null;
}


const pagesCache = new Map<string, CommandContract.VideoPage[]>();
const selectedPageByBvid = new Map<string, number>();

async function loadPagesForCurrentVideo(video: CommandContract.TrackSnapshotInput, requestVersion: number) {
  resetCurrentPageState();
  // 网易云 / QQ 合成条目没有分P，跳过接口避免误报。
  if (video.bvid.startsWith("netease:") || video.bvid.startsWith("qq:")) return true;
  try {
    const cached = pagesCache.get(video.bvid);
    const pages = cached ?? await invoke("get_video_pages", { bvId: video.bvid });
    if (!getRequestActions().isCurrent(requestVersion)) {
      return false;
    }
    const normalized = (Array.isArray(pages) ? pages : []).map(normalizeVideoPage).filter((page) => page.cid > 0);
    if (!cached) pagesCache.set(video.bvid, normalized);
    getSessionActions().setCurrentPages(normalized);
    // 固定默认分P：同一首歌再次播放沿用上次手动选择的页，没有则第一页。
    const preferred = selectedPageByBvid.get(video.bvid) ?? 0;
    getQueueActions().selectPage(preferred >= 0 && preferred < normalized.length ? preferred : 0);
  } catch (error) {
    if (getRequestActions().isCurrent(requestVersion)) {
      console.warn(`get_video_pages failed for ${video.bvid}; treating as single-P:`, error);
      resetCurrentPageState();
      showPlaybackNotice("分P列表获取失败，暂按单个视频播放。");
    }
  }
  return getRequestActions().isCurrent(requestVersion);
}

function emitCurrentTrackChanged() {
  const snapshot = currentTrackSnapshot();
  const cid = currentAudioCacheCid();
  const identity = JSON.stringify([snapshot.bvid, cid === null ? "page" : "cid", cid ?? getQueueSnapshot().currentPageIndex]);
  if (identity !== getSessionSnapshot().lastEmittedTrackIdentity) {
    getSessionActions().setTrackIdentity(identity);
    getSessionActions().setPlayRecorded(false);
    getSessionActions().setLoudnessAnalyzed(false);
    getSessionActions().setCacheRequested(false);
    cacheRequestPromise = null;
  }
  window.dispatchEvent(
    new CustomEvent("bilibili-music-trackchange", {
      detail: snapshot,
    }),
  );
}

function resetRandomRemaining() { getQueueActions().resetRandom(Math.random); }

function markRandomIndexPlayed(index: number) { getQueueActions().markPlayed(index); }

function stopAudioElement() {
  window.recordPlaybackDiag("stopAudioElement", String(new Error().stack ?? "").split("\n").slice(1, 5).join(" | "));
  getRequestActions().invalidateAudio();
  audio.pause();
  audio.removeAttribute("src");
  audio.load();
}

async function cancelCurrentPlayback() {
  getRequestActions().beginRequest();
  stopAudioElement();
  setSearchPlaybackBusy(false);
  try {
    await invoke("cancel_prepare_audio");
  } catch {
    // There may be no active resolver to cancel.
  }
}

function clearPendingResume() {
  getSessionActions().setPendingResume(null);
  getSessionActions().setResumeInProgress(false);
}

function savePlaybackState() {
  getSessionActions().setLastSavedAt(Date.now());
  if (getQueueSnapshot().queue.length === 0) {
    invoke("clear_playback_state").catch((error) => {
      console.warn("clear playback state failed:", error);
    });
    return;
  }

  const page = currentVideoPage();
  const resume = getSessionSnapshot().pendingResume;
  const currentTime = Number(audio.currentTime);
  const hasCollections = getQueueSnapshot().queue.some(entry => entry.collection);
  invoke("save_playback_state", {
    state: {
      version: hasCollections ? 2 : 1,
      queue: hasCollections ? getQueueActions().persistedQueue() : getQueueSnapshot().queue.map(playbackTrackSnapshot),
      ...(hasCollections ? { traversal: getQueueActions().persistedTraversal() } : {}),
      currentIndex: Math.max(
        0,
        Math.min(getQueueSnapshot().currentIndex, getQueueSnapshot().queue.length - 1),
      ),
      positionSeconds: resume?.positionSeconds ??
        (getQueueSnapshot().queue[getQueueSnapshot().currentIndex]?.collection && getRequestSnapshot().activeAudioVersion !== getRequestSnapshot().requestVersion ? 0 : Number.isFinite(currentTime) ? Math.max(0, currentTime) : 0),
      page: resume?.page ?? page?.page ?? null,
      cid: resume?.cid ?? page?.cid ?? null,
      savedAt: Math.floor(Date.now() / 1000),
    },
  }).catch((error) => {
    console.warn("save playback state failed:", error);
  });
}

function renderRestoredPlaybackUi(track: CommandContract.TrackSnapshotInput, positionSeconds: number) {
  const totalSeconds = Math.max(0, Number(track.durationSeconds) || 0);
  const safePosition = Math.max(
    0,
    Math.min(Number(positionSeconds) || 0, totalSeconds || Number(positionSeconds) || 0),
  );
  const sliderMax = Math.max(totalSeconds, safePosition);
  getApplicationStore().actions.playbackDisplay.setRenderedTrack({ title: track.title, uploader: track.uploader, thumbnailUrl: displayThumbnailUrl(track.thumbnailUrl) });
  getApplicationStore().actions.playbackDisplay.restoreProgress(safePosition, sliderMax, formatDuration(totalSeconds));
  setPlaybackStatus("已恢复上次播放，点击播放继续。");
}

async function restoreFullQueueFromLibrary(state: { queue: readonly { entryId?: string }[]; currentIndex: number }): Promise<void> {
  // 旧版本保存时把队列截断到 200 条，恢复后用所在歌单重建完整队列。
  if (state.queue.length !== 200) return;
  const currentEntryId = state.queue[Math.max(0, state.currentIndex)]?.entryId;
  if (!currentEntryId) return;
  for (let attempt = 0; attempt < 20; attempt += 1) {
    const playlist = getLibrarySnapshot().playlists.find(entry => entry.items.some(item => item.entryId === currentEntryId));
    if (playlist) {
      const entries = libraryQueueEntries(playlist.items);
      const index = playlist.items.findIndex(item => item.entryId === currentEntryId);
      if (entries.length > state.queue.length && index >= 0) {
        getQueueActions().replaceQueue(entries, "playlist", null, playlist.id);
        getQueueActions().restoreSelection(index);
        updateQueueUi();
        renderLibraryViews();
        emitCurrentTrackChanged();
      }
      return;
    }
    await new Promise(resolve => setTimeout(resolve, 300));
  }
}

async function warmRestoredAudio(track: CommandContract.TrackSnapshotInput): Promise<void> {
  if (!track?.bvid || !track.bvid.startsWith("BV")) return;
  if (typeof rememberPreparedAudio !== "function") return;
  void invoke("get_video_pages", { bvId: track.bvid }).catch(() => {});
  try {
    const info = await invoke("prepare_audio", {
      bvId: track.bvid, cid: null, cacheCid: null, page: null, part: null, durationSeconds: track.durationSeconds || null,
    });
    rememberPreparedAudio(track.bvid, null, info);
  } catch { /* 预热失败时点击播放会走原有解析 */ }
}

const PLAYBACK_MODE_KEY = "bilibili-music.playback-mode";

type SavedPlaybackMode = { loopMode: string; shuffle: boolean; shuffleMode: string };

function readSavedPlaybackMode(): SavedPlaybackMode | null {
  try {
    const raw = globalThis.localStorage?.getItem?.(PLAYBACK_MODE_KEY) ?? null;
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<SavedPlaybackMode>;
    const loopMode = parsed?.loopMode === "single" || parsed?.loopMode === "sequence" || parsed?.loopMode === "list" ? parsed.loopMode : "list";
    const shuffleMode = parsed?.shuffleMode === "fresh" || parsed?.shuffleMode === "nostalgic" || parsed?.shuffleMode === "balanced" ? parsed.shuffleMode : "balanced";
    return { loopMode, shuffle: parsed?.shuffle === true, shuffleMode };
  } catch {
    return null;
  }
}

/// 记住播放模式（顺序/列表循环/单曲、随机及档位），下次启动恢复。
function persistPlaybackMode(): void {
  try {
    const queue = getQueueSnapshot();
    globalThis.localStorage?.setItem?.(PLAYBACK_MODE_KEY, JSON.stringify({ loopMode: queue.loopMode, shuffle: queue.shuffle, shuffleMode: queue.shuffleMode }));
  } catch {
    // 存不了播放模式不影响播放本身。
  }
}

function restorePlaybackMode(): void {
  const saved = readSavedPlaybackMode();
  if (!saved) return;
  const favorites = getLibrarySnapshot().favoriteBvids;
  getQueueActions().setPlaybackMode(saved.shuffle ? saved.shuffleMode : saved.loopMode, Math.random, favorites);
}

async function restorePlaybackState() {
  try {
    const state = await invoke("get_playback_state");
    if (
      !state ||
      !Array.isArray(state.queue) ||
      state.queue.length === 0 ||
      getQueueSnapshot().queue.length > 0 ||
      getQueueSnapshot().currentIndex >= 0 ||
      audio.currentSrc
    ) {
      return;
    }

    setQueue(state.queue, { save: false });
    getQueueActions().restoreSelection(state.currentIndex);
    if (typeof restoreFullQueueFromLibrary === "function") void restoreFullQueueFromLibrary(state);
    if (state.version === 2 && state.traversal) getQueueActions().restoreTraversal(state.traversal);
    else resetRandomRemaining();
    updateQueueUi();
    renderLibraryViews();
    const track = currentPlayableTrack();
    if (!track) {
      return;
    }
    const resume = {
      positionSeconds: Math.max(0, Number(state.positionSeconds) || 0),
      page: state.page == null ? null : Math.max(1, Math.round(Number(state.page) || 1)),
      cid: state.cid == null ? null : Math.max(0, Math.round(Number(state.cid) || 0)),
    };
    getSessionActions().setPendingResume(resume);
    if (typeof warmRestoredAudio === "function") void warmRestoredAudio(track);
    renderRestoredPlaybackUi(track, resume.positionSeconds);
    if (typeof window !== "undefined" && typeof window.setTimeout === "function") window.setTimeout(() => renderRestoredPlaybackUi(track, resume.positionSeconds), 0);
    emitCurrentTrackChanged();
  } catch (error) {
    console.warn("restore playback state failed:", error);
  }
}

function setQueue(videos: readonly QueueInput[], { save = true } = {}) {
  clearPendingResume();
  getQueueActions().replaceQueue(videos);
  getRequestActions().resetFailures();
  resetCurrentPageState();
  clearPlaybackNotice();
  resetRandomRemaining();
  updateQueueUi();
  renderLibraryViews();
  emitCurrentTrackChanged();
  if (save) {
    savePlaybackState();
  }
}

function appendSearchResults(videos: readonly CommandContract.SearchVideo[], page?: SearchPageCommit) {
  const uniqueVideos = appendSearchDisplay(videos, (unique) => {
    if (getQueueActions().appendSearchQueue(unique, getSearchSnapshot().requestVersion, Math.random)) {
      savePlaybackState();
    }
  }, page);
  if (uniqueVideos.length === 0) {
    updateQueueUi();
    return 0;
  }
  updateQueueUi();
  emitCurrentTrackChanged();
  return uniqueVideos.length;
}

function updateQueueUi() {
  void getSearchSnapshot();
}


function playCurrentVideoPage(page: CommandContract.VideoPage) {
  clearPendingResume();
  const pageIndex = getSessionSnapshot().currentPages.findIndex(
    (candidate) => candidate.cid === page.cid || candidate.page === page.page,
  );
  if (pageIndex < 0 || pageIndex === getQueueSnapshot().currentPageIndex) {
    return;
  }
  const active = getQueueActions().activeTrack();
  if (active) selectedPageByBvid.set(active.bvid, pageIndex);
  if (getQueueSnapshot().queue[getQueueSnapshot().currentIndex]?.collection) {
    getQueueActions().selectCollectionPage(pageIndex, currentAudioCacheCid(), getRequestSnapshot().activeAudioVersion === getRequestSnapshot().requestVersion);
  } else getQueueActions().selectPage(pageIndex);

  loadCurrentTrack({ keepPage: true });
}


function showLoudnessNormalizationDialog() {
  openLoudnessModal();
}

function waitForAudioMetadata() {
  return waitForRecoveryMetadata(getRequestSnapshot().requestVersion);
}

function recoveryAttemptsFor(version: number) {
  if (getSessionSnapshot().recoveryVersion !== version) {
    getSessionActions().setRecoveryVersion(version);
    getSessionActions().setRecoveryAttempts(0);
  }
  return getSessionSnapshot().recoveryAttempts;
}

function refundRecoveryAttempt(version: number) {
  if (getSessionSnapshot().recoveryVersion === version) getSessionActions().setRecoveryAttempts(getSessionSnapshot().recoveryAttempts - 1);
}

function waitForRecoveryMetadata(version: number) {
  if (audio.readyState >= HTMLMediaElement.HAVE_METADATA) return Promise.resolve(true);
  return new Promise<boolean>((resolve, reject) => {
    const cleanup = () => {
      audio.removeEventListener("loadedmetadata", loaded);
      audio.removeEventListener("error", failed);
      audio.removeEventListener("emptied", emptied);
    };
    const loaded = () => { cleanup(); resolve(true); };
    const failed = () => { cleanup(); reject(audio.error ?? new Error("audio metadata load failed")); };
    const emptied = () => {
      if (!getRequestActions().isCurrent(version)) { cleanup(); resolve(false); }
    };
    audio.addEventListener("loadedmetadata", loaded);
    audio.addEventListener("error", failed);
    audio.addEventListener("emptied", emptied);
  });
}

async function recoverCurrentAudio(version: number, sourceUrl: string, position: number, wasPlaying: boolean) {
  if (!getRequestActions().isCurrent(version) || sourceUrl !== getRequestSnapshot().activeAudioUrl) {
    window.recordPlaybackDiag("audio-recovery", "abandoned before prepare_audio");
    return;
  }
  const video = getQueueActions().activeTrack();
  if (!video) return;
  const page = currentVideoPage();
  getSessionActions().setRecoveryAttempts(getSessionSnapshot().recoveryAttempts + 1);
  window.recordPlaybackDiag("audio-recovery", `start attempt=${getSessionSnapshot().recoveryAttempts} position=${position}`);
  try {
    const externalSource = video.bvid.startsWith("netease:") ? "netease" : video.bvid.startsWith("qq:") ? "qq" : "";
    const info = externalSource
      ? await invoke("prepare_external_audio", {
          source: externalSource,
          songId: video.bvid.slice(externalSource.length + 1),
          title: video.title,
          uploader: video.uploader,
          thumbnailUrl: video.thumbnailUrl,
          durationSeconds: video.durationSeconds,
        })
      : await invoke("prepare_audio", {
          bvId: video.bvid,
          cid: page?.cid ?? null,
          cacheCid: currentAudioCacheCid(),
          page: page?.page ?? null,
          part: page?.part ?? null,
          durationSeconds: page?.durationSeconds ?? null,
        });
    if (!getRequestActions().isCurrent(version) || sourceUrl !== getRequestSnapshot().activeAudioUrl) {
      refundRecoveryAttempt(version);
      window.recordPlaybackDiag("audio-recovery", "abandoned after prepare_audio");
      return;
    }
    getRequestActions().replaceAudio(info.audioUrl, performance.now());
    audio.src = info.audioUrl;
    audio.load();
    const loaded = await waitForRecoveryMetadata(version);
    if (!loaded || !getRequestActions().isCurrent(version)) {
      refundRecoveryAttempt(version);
      window.recordPlaybackDiag("audio-recovery", "abandoned while loading metadata");
      return;
    }
    const maxPosition = Number.isFinite(audio.duration) ? Math.max(0, audio.duration - 1) : position;
    audio.currentTime = Math.min(Math.max(0, position), maxPosition);
    if (wasPlaying) await audio.play();
    if (!getRequestActions().isCurrent(version)) {
      refundRecoveryAttempt(version);
      window.recordPlaybackDiag("audio-recovery", "abandoned after play");
      return;
    }
    window.recordPlaybackDiag("audio-recovery", `success attempt=${getSessionSnapshot().recoveryAttempts}`);
  } catch (error) {
    if (!getRequestActions().isCurrent(version) || String(error).includes("audio resolution was cancelled")) {
      refundRecoveryAttempt(version);
      window.recordPlaybackDiag("audio-recovery", `abandoned: ${error}`);
      return;
    }
    window.recordPlaybackDiag("audio-recovery", `failed: ${error}`);
    showPlaybackNotice(`${playbackFailureMessage(error)}，播放已中断。`, { persistent: true });
  }
}

function handleAudioRecoveryError(event: Event) {
  const version = getRequestSnapshot().requestVersion;
  const isCurrent = getRequestSnapshot().activeAudioVersion === version &&
    getRequestSnapshot().activeAudioUrl === audio.currentSrc &&
    event.timeStamp >= getRequestSnapshot().audioActivatedAt;
  const attempts = recoveryAttemptsFor(version);
  if (recoveryPromise) {
    if (audio.error?.code === 2 && isCurrent) {
      window.recordPlaybackDiag("audio-recovery", "abandoned: recovery already running");
    }
    return;
  }
  if (!shouldRecoverAudio(audio.error?.code, isCurrent, getSessionSnapshot().playingAudioVersion === version, attempts)) {
    if (audio.error?.code === 2 && isCurrent && getSessionSnapshot().playingAudioVersion === version && attempts >= MAX_AUDIO_RECOVERIES) {
      window.recordPlaybackDiag("audio-recovery", "limit reached");
      showPlaybackNotice(`${playbackFailureMessage("request failed")}，播放已中断。`, { persistent: true });
    }
    return;
  }
  const sourceUrl = audio.currentSrc;
  const position = audio.currentTime;
  const wasPlaying = getSessionSnapshot().playbackIntended;
  const recovery = Promise.resolve().then(() => recoverCurrentAudio(version, sourceUrl, position, wasPlaying));
  recoveryPromise = recovery;
  const clear = () => { if (recoveryPromise === recovery) recoveryPromise = null; };
  void recovery.then(clear, clear);
}


async function refreshTrackLoudness(audioUrlHint?: string) {
  const queryVersion = getSessionActions().nextLoudnessQuery();
  const requestVersion = getRequestSnapshot().requestVersion;
  if (!isLoudnessNormalizationEnabled()) {
    if (typeof isNormalizationGraphActive === "function" && isNormalizationGraphActive()) applyNormalizationGain(1, false);
    setNormalizationGain(1);
    return;
  }
  const bvid = getQueueActions().activeTrack()?.bvid;
  const cid = currentVideoPage()?.cid ?? getSessionSnapshot().currentPages[0]?.cid;
  const audioUrl = audioUrlHint || getRequestSnapshot().activeAudioUrl;
  if (!bvid || !cid || !audioUrl) {
    if (typeof isNormalizationGraphActive === "function" && isNormalizationGraphActive()) applyNormalizationGain(1, false);
    setNormalizationGain(1);
    return;
  }
  const key = `${bvid}:${cid}`;
  let lufs: number | null = null;
  try {
    lufs = await invoke("get_track_loudness", { key });
    if ((lufs === null || !Number.isFinite(lufs)) && audioUrl) {
      // 起播前先分析；超时则保持原音量，绝不播放中途再改。
      lufs = await Promise.race([
        invoke("analyze_track_loudness", { audioUrl, key }),
        new Promise<number | null>((resolve) => window.setTimeout(() => resolve(null), 8000)),
      ]);
    }
  } catch (error) {
    console.warn("track loudness prepare failed:", error);
    lufs = null;
  }
  if (queryVersion !== getSessionSnapshot().loudnessQueryVersion || !getRequestActions().isCurrent(requestVersion)) return;
  // 整首一致：只用整轨 LUFS 算一个增益（不按段落浮动），段落间原有的强弱对比保留。
  const graph = typeof ensureNormalizationGraph === "function" ? ensureNormalizationGraph(audio) : null;
  if (graph) {
    if (typeof resumeNormalizationGraph === "function") resumeNormalizationGraph();
    setNormalizationGain(1);
    // 允许放大到 +12dB：小声的歌也能被抬上来；限幅器负责不削波。
    // 允许放大到 +12dB：小声的歌也能被抬上来；限幅器负责不削波。
    const gainDb = lufs === null || !Number.isFinite(lufs) ? 0 : Math.min(12, Math.max(-18, -14 - lufs));
    applyNormalizationGain(dbToGain(gainDb), false);
    return;
  }
  setNormalizationGain(lufsToGain(lufs));
}

function analyzeCurrentTrackAtThreshold() {
  // 响度只在起播前应用；播放过程中不再分析或改变音量。
  return;
}


async function loadCurrentTrack({
  keepPage = false,
  startPage = null,
  resumePosition = null,
  randomStartPage = false,
}: { keepPage?: boolean; startPage?: PlaybackStartPage | null; resumePosition?: number | null; randomStartPage?: boolean } = {}) {
  const index = getQueueSnapshot().currentIndex;
  let video = getQueueActions().activeTrack();
  if (!video) {
    return;
  }

  const requestVersion = getRequestActions().beginRequest();
  // 外部音源（netease:/qq:）没有分P，后面不会再有带 cid 的切歌事件：
  // 先发一个 pending 通知，让歌词页立刻显示「正在匹配歌词…」和匹配按钮。
  if (video.bvid.includes(":")) {
    window.dispatchEvent(new CustomEvent("bili-track-changed", { detail: { bvid: video.bvid, cid: 0, pending: true } }));
  }
  stopAudioElement();
  setSearchPlaybackBusy(true);
  revealPlaybackBar();
  setPlaybackStatus("正在解析音频…");

  try {
    const entry = getQueueSnapshot().queue[index];
    if (entry.collection && getQueueSnapshot().collectionNeedsRefresh) {
      const reference = entry.entryId && (getQueueSnapshot().queueSource === "favorites" || getQueueSnapshot().queueSource === "playlist")
        ? { entryId: entry.entryId, playlistId: getQueueSnapshot().playlistId } : null;
      const result = await getApplicationStore().actions.collection.resolveForPlayback(entry.collection.data, reference, () => getRequestActions().isCurrent(requestVersion));
      if (!result) return;
      getQueueActions().freezeCollection(result.snapshot, readShuffleCollectionPrefs().order, Math.random);
      if (result.notice) showPlaybackNotice(result.notice);
      video = getQueueActions().activeTrack();
      if (!video) return;
      randomStartPage = getQueueSnapshot().shuffle && readShuffleCollectionPrefs().order === "random";
    }
    if (!keepPage) {
      const stillCurrent = await loadPagesForCurrentVideo(video, requestVersion);
      if (!stillCurrent) {
        return;
      }
    }

    const selectDefaultPage = (random = false) => {
      const isDisabled = (page: CommandContract.VideoPage) => isPageDisabled(getLibrarySnapshot().disabledPages, video.bvid, page.cid);
      const pageIndex = random
        ? pickRandomEnabledPageIndex(getSessionSnapshot().currentPages, isDisabled, Math.random)
        : findEnabledPageIndex(getSessionSnapshot().currentPages, 0, 1, isDisabled);
      if (pageIndex < 0) throw new Error("all pages disabled by user");
      getQueueActions().selectPage(pageIndex);

    };

    if (!startPage && !keepPage && resumePosition === null && hasMultipleCurrentPages()) {
      selectDefaultPage(randomStartPage);
    }

    if (startPage) {
      const startPageIndex = getSessionSnapshot().currentPages.findIndex(
        (page) => page.cid === startPage.cid || page.page === startPage.page,
      );
      if (startPageIndex >= 0) {
        getQueueActions().selectPage(startPageIndex);

      } else if (hasMultipleCurrentPages()) {
        selectDefaultPage();
      }
    }

    const page = currentVideoPage();
    if (recoveryPromise) {
      const recovery = recoveryPromise;
      void invoke("cancel_prepare_audio").catch(() => {});
      await recovery.catch(() => {});
      if (!getRequestActions().isCurrent(requestVersion)) return;
    }
    const externalSource = video.bvid.startsWith("netease:") ? "netease" : video.bvid.startsWith("qq:") ? "qq" : "";
    const cachedInfo = !externalSource && typeof readPreparedAudio === "function" ? readPreparedAudio(video.bvid, page?.cid ?? null) : null;
    const info = cachedInfo ?? (externalSource
      ? await invoke("prepare_external_audio", {
          source: externalSource,
          songId: video.bvid.slice(externalSource.length + 1),
          title: video.title,
          uploader: video.uploader,
          thumbnailUrl: video.thumbnailUrl,
          durationSeconds: video.durationSeconds,
        })
      : await invoke("prepare_audio", {
          bvId: video.bvid,
          cid: page?.cid ?? null,
          cacheCid: currentAudioCacheCid(),
          page: page?.page ?? null,
          part: page?.part ?? null,
          durationSeconds: page?.durationSeconds ?? null,
        }));
    if (!externalSource && cachedInfo === null && typeof rememberPreparedAudio === "function") {
      rememberPreparedAudio(video.bvid, page?.cid ?? null, info);
    }
    if (!getRequestActions().isCurrent(requestVersion)) {
      return;
    }

    getRequestActions().resetFailures();
    const unavailableKey = video.bvid.toLowerCase();
    if (clearLibraryUnavailable(unavailableKey)) {
      invoke("clear_track_unavailable", { bvid: video.bvid })
        .catch((error) => console.warn("unavailable track clear failed:", error));
      renderLibraryViews();
    }

    const displayTrack = buildDisplayTrack(video, info, page);
    getQueueActions().setDisplayTrack(displayTrack);
    if (!displayTrack) {
      getQueueActions().fillTrackMetadata(index, {
        title: info.title,
        uploader: info.uploader,
        thumbnailUrl: displayThumbnailUrl(info.thumbnailUrl),
        durationSeconds: info.durationSeconds,
      });
      if (
        getQueueSnapshot().queueSearchVersion === getSearchSnapshot().requestVersion &&
        getSearchSnapshot().results[index]
      ) {
        fillSearchMetadata(index, getSearchSnapshot().requestVersion, {
          title: info.title,
          uploader: info.uploader,
          thumbnailUrl: displayThumbnailUrl(info.thumbnailUrl),
          durationSeconds: info.durationSeconds,
        });
      }
    }
    const visibleTrack = displayTrack ?? {
      title: info.title,
      uploader: info.uploader,
      thumbnailUrl: displayThumbnailUrl(info.thumbnailUrl),
      durationSeconds: info.durationSeconds,
    };
    getApplicationStore().actions.playbackDisplay.setRenderedTrack({ title: visibleTrack.title, uploader: visibleTrack.uploader, thumbnailUrl: displayThumbnailUrl(visibleTrack.thumbnailUrl) });
    getApplicationStore().actions.playbackDisplay.setTrackDuration(formatDuration(visibleTrack.durationSeconds));
    emitCurrentTrackChanged();
    // 外部音源没有分P：cid 用 0，照样通知歌词页换歌（否则会一直显示上一首的歌词）。
    window.dispatchEvent(new CustomEvent("bili-track-changed", { detail: { bvid: video.bvid, cid: page?.cid ?? getSessionSnapshot().currentPages[0]?.cid ?? 0 } }));
    await refreshTrackLoudness(info.audioUrl);
    // 响度分析可能耗时几秒；等待期间用户可能又切了歌，此时绝不能再用旧地址覆盖音频。
    if (!getRequestActions().isCurrent(requestVersion)) {
      return;
    }
    getRequestActions().activateAudio(requestVersion, info.audioUrl, performance.now());
    audio.src = info.audioUrl;
    audio.load();
    if (resumePosition !== null) {
      await waitForAudioMetadata();
      if (!getRequestActions().isCurrent(requestVersion)) {
        return;
      }
      try {
        const maxPosition = Math.max(0, Number(audio.duration) - 1);
        audio.currentTime = Math.min(
          Math.max(0, Number(resumePosition) || 0),
          Number.isFinite(maxPosition) ? maxPosition : 0,
        );
      } catch (error) {
        console.warn("restore playback seek failed:", error);
      }
      clearPendingResume();
    }
    if (!displayTrack) {
      renderSearchResults();
      renderLibraryViews();
    }
    savePlaybackState();

    try {
    await audio.play();
      if (typeof scheduleAudioPrefetch === "function") scheduleAudioPrefetch(index);
      if (getRequestActions().isCurrent(requestVersion)) {
        setPlaybackStatus("在线播放中。");
      }
    } catch (error) {
      if (getRequestActions().isCurrent(requestVersion)) {
        setPlaybackStatus("音频已就绪，点击播放。");
      }
      if (resumePosition !== null) {
        console.warn("restored audio could not start playing:", error);
      }
    }
  } catch (error) {
    if (!getRequestActions().isCurrent(requestVersion)) {
      return;
    }

    if (String(error).includes("audio resolution was cancelled")) return;
    if (resumePosition !== null) {
      clearPendingResume();
      console.warn(`restore playback failed for ${video.bvid}:`, error);
      void loadCurrentTrack({ keepPage: currentVideoPage() !== null });
      return;
    }

    console.error(`prepare_audio failed for ${video.bvid}:`, error);
    const externalFailure = video.bvid.startsWith("netease:") || video.bvid.startsWith("qq:") ? `外部音源播放失败：${String(error)}` : "";

    const unavailableReason = unavailableTrackReason(error);
    if (unavailableReason) {
      markLibraryUnavailable(video.bvid.toLowerCase(), unavailableReason);
      invoke("mark_track_unavailable", { bvid: video.bvid, reason: unavailableReason })
        .catch((markError) => console.warn("unavailable track mark failed:", markError));
      renderLibraryViews();
    }

    getQueueActions().settleCollectionUnit(currentAudioCacheCid());
    getRequestActions().recordFailure();
    if (
      getRequestSnapshot().consecutiveResolveFailures >=
      MAX_CONSECUTIVE_RESOLVE_FAILURES
    ) {
      const message = "队列中多首无法播放，已停止。";
      setPlaybackStatus(message);
      showPlaybackNotice(message, { persistent: true });
      return;
    }

    if (advancePageWithinCurrentBv({ automatic: true, skipFailed: true })) {
      showPlaybackNotice(`${playbackFailureMessage(error, true)}，已自动跳过。`);
      return;
    }

    const advanced = playNext({ automatic: true, skipFailed: true });
    if (advanced) {
      showPlaybackNotice(externalFailure || `${playbackFailureMessage(error)}，已自动跳过。`);
    } else {
      const message = externalFailure || `${playbackFailureMessage(error)}，队列中没有可继续播放的内容。`;
      setPlaybackStatus(message);
      showPlaybackNotice(message, { persistent: true });
    }
  } finally {
    if (getRequestActions().isCurrent(requestVersion)) {
      setSearchPlaybackBusy(false);
    }
  }
}

async function resumePendingPlayback() {
  if (!getSessionSnapshot().pendingResume || getSessionSnapshot().resumeInProgress || audio.currentSrc) {
    return;
  }
  const resume = { ...getSessionSnapshot().pendingResume };
  getSessionActions().setResumeInProgress(true);
  try {
    await loadCurrentTrack({
      startPage: resume,
      resumePosition: resume.positionSeconds,
    });
  } catch (error) {
    clearPendingResume();
    console.warn("resume playback failed:", error);
  } finally {
    getSessionActions().setResumeInProgress(false);
  }
}

function playBvId(bvId: string) {
  const queueIndex = getQueueSnapshot().queue.findIndex(
    (video) => !video.collection && video.bvid.toLowerCase() === bvId.toLowerCase(),
  );
  if (queueIndex >= 0) {
    playQueueIndex(queueIndex);
    return;
  }

  setQueue([
    {
      bvid: bvId,
      title: bvId,
      uploader: "",
      thumbnailUrl: "",
      durationSeconds: 0,
    },
  ]);
  playQueueIndex(0);
}

function playSearchResult(index: number, pageSelection: PageSelection | null = null) {
  if (index < 0 || index >= getSearchSnapshot().results.length) {
    return;
  }

  playListItem("search", getSearchSnapshot().results, index, {
    searchVersion: getSearchSnapshot().requestVersion,
    ...(pageSelection ?? {}),
  });
}

function playListItem(
  source: string,
  videos: readonly QueueInput[],
  index: number,
  { searchVersion = null, playlistId = null, startPage = null, pages = [] }: { searchVersion?: number | null; playlistId?: string | null; startPage?: PlaybackStartPage | null; pages?: CommandContract.VideoPage[] } = {},
) {
  if (index < 0 || index >= videos.length) {
    return;
  }

  const currentVideo = getQueueSnapshot().queue[getQueueSnapshot().currentIndex];
  const targetBvid = String(videos[index]?.bvid ?? "").toLowerCase();
  const isCurrentQueueItem =
    !startPage &&
    targetBvid &&
    getQueueSnapshot().queueSource === source &&
    getQueueSnapshot().currentIndex === index &&
    String(currentVideo?.bvid ?? "").toLowerCase() === targetBvid &&
    currentVideo?.entryId === videos[index]?.entryId &&
    (source !== "search" && source !== "collection" || getQueueSnapshot().queueSearchVersion === searchVersion) &&
    (source !== "playlist" || getQueueSnapshot().playlistId === playlistId);
  if (isCurrentQueueItem) {
    if (audio.paused) {
      void audio.play().catch(() => {});
    }
    return;
  }

  getQueueActions().replaceQueue(videos, source, searchVersion, playlistId);
  getRequestActions().resetFailures();
  resetCurrentPageState();
  clearPlaybackNotice();
  resetRandomRemaining();
  playQueueIndex(index, { recordCurrent: false, startPage, pages });
}

function playQueueIndex(
  index: number,
  {
    recordCurrent = true,
    preserveFailureStreak = false,
    startPage = null,
    pages = [],
    randomStartPage = false,
    historyCid = null,
    historySelection = false,
  }: { recordCurrent?: boolean; preserveFailureStreak?: boolean; startPage?: PlaybackStartPage | null; pages?: CommandContract.VideoPage[]; randomStartPage?: boolean; historyCid?: number | null; historySelection?: boolean } = {},
) {
  if (index < 0 || index >= getQueueSnapshot().queue.length) {
    return;
  }
  getApplicationStore().actions.collection.setPrompt("", null);
  clearPendingResume();

  if (!preserveFailureStreak) {
    getRequestActions().resetFailures();
    clearPlaybackNotice();
  }

  const current = getQueueSnapshot().queue[getQueueSnapshot().currentIndex];
  const recordAudio = !current?.collection || getRequestSnapshot().activeAudioVersion === getRequestSnapshot().requestVersion;
  const cid = currentVideoPage()?.cid ?? (getQueueSnapshot().queue.some(entry => entry.collection) ? getSessionSnapshot().currentPages[0]?.cid ?? null : null);
  getQueueActions().selectIndex(index, recordCurrent && recordAudio, cid, !historySelection && historyCid == null);
  resetCurrentPageState();
  if (startPage) {
    const normalizedPages = pages.map(normalizeVideoPage).filter((page) => page.cid > 0);
    const startPageIndex = normalizedPages.findIndex(
      (page) => page.cid === startPage.cid || page.page === startPage.page,
    );
    if (normalizedPages.length > 1 && startPageIndex >= 0) {
      getSessionActions().setCurrentPages(normalizedPages);
      getQueueActions().selectPage(startPageIndex);
    }
  }

  markRandomIndexPlayed(index);
  updateQueueUi();
  emitCurrentTrackChanged();
  if (currentVideoPage()) {
    loadCurrentTrack({ keepPage: true });
  } else {
    loadCurrentTrack({ randomStartPage, ...(historyCid != null ? { startPage: { cid: historyCid } } : {}) });
  }
}

function takeRandomNext() { return getQueueActions().takeRandomNext(Math.random, getLibrarySnapshot().favoriteBvids); }

function advancePageWithinCurrentBv({ automatic = false, skipFailed = false } = {}) {
  if (getQueueSnapshot().queue[getQueueSnapshot().currentIndex]?.collection) {
    if (automatic && getQueueSnapshot().loopMode === "single" && !skipFailed) {
      loadCurrentTrack({ keepPage: true }); return true;
    }
    if (automatic) getQueueActions().settleCollectionUnit(getSessionSnapshot().currentPages[getQueueSnapshot().currentPageIndex]?.cid ?? null);
    const recordCurrent = getRequestSnapshot().activeAudioVersion === getRequestSnapshot().requestVersion;
    const navigation = getQueueActions().advanceCollection(getSessionSnapshot().currentPages, getLibrarySnapshot().disabledPages, Math.random, readShuffleCollectionPrefs(), getSessionSnapshot().currentPages[getQueueSnapshot().currentPageIndex]?.cid ?? null, recordCurrent);
    if (!navigation) return false;
    loadCurrentTrack({ keepPage: navigation === "page", ...(navigation === "member" ? { randomStartPage: getQueueSnapshot().shuffle && readShuffleCollectionPrefs().order === "random" } : {}) }); return true;
  }
  if (!hasMultipleCurrentPages()) return false;
  if (automatic && getQueueSnapshot().loopMode === "single" && !skipFailed) {
    loadCurrentTrack({ keepPage: true }); return true;
  }
  if (!getQueueActions().advancePage(getSessionSnapshot().currentPages, getLibrarySnapshot().disabledPages, Math.random, readShuffleCollectionPrefs)) return false;

  loadCurrentTrack({ keepPage: true });
  return true;
}

function retreatPageWithinCurrentBv() {
  if (getQueueSnapshot().queue[getQueueSnapshot().currentIndex]?.collection) {
    if (!getQueueSnapshot().history.length) return false;
    playPrevious(); return true;
  }
  if (!getQueueActions().retreatPage(getSessionSnapshot().currentPages, getLibrarySnapshot().disabledPages)) return false;

  loadCurrentTrack({ keepPage: true });
  return true;
}

function playNext({ automatic = false, skipFailed = false } = {}) {
  if (getQueueSnapshot().queue[getQueueSnapshot().currentIndex]?.collection) {
    const recordCurrent = getRequestSnapshot().activeAudioVersion === getRequestSnapshot().requestVersion;
    if (getQueueActions().advanceCollection([], getLibrarySnapshot().disabledPages, Math.random, readShuffleCollectionPrefs(), getSessionSnapshot().currentPages[getQueueSnapshot().currentPageIndex]?.cid ?? null, recordCurrent)) {
      loadCurrentTrack({ randomStartPage: getQueueSnapshot().shuffle && readShuffleCollectionPrefs().order === "random" }); return true;
    }
  }
  const navigation = getQueueActions().nextNavigation(automatic, skipFailed, Math.random);
  if (navigation.kind === "empty") {
    if (!automatic) showPlaybackNotice("暂无可播放的歌曲", { kind: "info" });
    return false;
  }
  if (navigation.kind === "queue" && navigation.repeat) {
    playQueueIndex(navigation.index, { recordCurrent: false });
    return true;
  }
  if (navigation.kind === "end") {
    if (automatic) setPlaybackStatus("队列播放完毕。");
    else showPlaybackNotice(getQueueSnapshot().shuffle ? "本轮随机播放已结束" : "已经是最后一首了", { kind: "info" });
    return false;
  }
  playQueueIndex(navigation.index, {
    preserveFailureStreak: skipFailed,
    ...(getQueueSnapshot().shuffle && readShuffleCollectionPrefs().order === "random" ? { randomStartPage: true } : {}),
  });
  return true;
}

function playPrevious() {
  const navigation = getQueueActions().previousNavigation(getSessionSnapshot().currentPages);
  if (navigation.kind === "empty") {
    showPlaybackNotice("暂无可播放的歌曲", { kind: "info" }); return;
  }
  if (navigation.kind === "page") {
     loadCurrentTrack({ keepPage: true }); return;
  }
  if (navigation.kind === "queue") {
    playQueueIndex(navigation.index, { recordCurrent: false, ...("cid" in navigation ? { historyCid: navigation.cid, historySelection: true } : {}) }); return;
  }
  showPlaybackNotice(getQueueSnapshot().shuffle ? "暂无上一首播放记录" : "已经是第一首了", { kind: "info" });
}

function initPlaybackSearch() {
installPageCallbacks({submit: async event => {
  event.preventDefault();
  const query = readSearchDraft().trim();
  if (!query) {
    return;
  }

  if (isBvId(query)) {
    // 粘贴/输入 BV 号只把该视频放进搜索结果列表，不打断当前播放，也不改写播放队列。
    const pasteVersion = resetSearchForBv();
    recognizeSearchBv(query, "，正在读取视频信息…");
    void showPastedBvResult(query, pasteVersion);
    return;
  }

  await runSearch({ userKeyword: query, recordHistory: true });
  return;
}});
}

/** 把粘贴的 BV 号作为唯一一条结果显示在搜索列表里；只有点击该行才会开始播放。 */
async function showPastedBvResult(bvid: string, version: number): Promise<void> {
  try {
    const meta = await invoke("get_video_meta", { bvid });
    if (version !== getSearchSnapshot().requestVersion) return;
    appendSearchDisplay([{
      bvid,
      title: meta.title || bvid,
      uploader: meta.uploader,
      thumbnailUrl: meta.thumbnail_url,
      durationSeconds: Number(meta.duration) || 0,
      playCount: null,
      pubdate: null,
    }], () => {});
    recognizeSearchBv(bvid, "，已显示在搜索结果中，点击即可播放。");
  } catch (error) {
    if (version !== getSearchSnapshot().requestVersion) return;
    // 详情拿不到（已删除/私密/网络异常）时仍然保留这一行，播放时会重新解析并给出提示。
    appendSearchDisplay([{
      bvid,
      title: bvid,
      uploader: "",
      thumbnailUrl: "",
      durationSeconds: 0,
      playCount: null,
      pubdate: null,
    }], () => {});
    recognizeSearchBv(bvid, `，视频信息获取失败：${error}`);
  }
}

function initPlaybackResume() {
resumePlayPauseButton?.addEventListener("click", (event) => {
  if (!getPlaybackCommands().hasPendingResume()) {
    return;
  }
  event.preventDefault();
  event.stopImmediatePropagation();
  void getPlaybackCommands().togglePlayPause();
}, true);
}

function initPlaybackPersistenceAndCache() {
audio.addEventListener("timeupdate", () => {
  const now = Date.now();
  if (now - getSessionSnapshot().lastPlaybackStateSavedAt >= PLAYBACK_STATE_SAVE_INTERVAL_MS) {
    savePlaybackState();
  }
});

audio.addEventListener("timeupdate", () => {
  if (getSessionSnapshot().cacheRequestedForCurrentTrack) return;
  const dur = Number(audio.duration);
  const threshold = dur > 0 ? Math.min(30, dur * 0.9) : 30;
  if (audio.currentTime < threshold) return;
  const snapshot = currentTrackSnapshot();
  const bvid = snapshot.bvid;
  const cid = currentAudioCacheCid();
  const audioUrl = getRequestSnapshot().activeAudioUrl;
  if (
    !bvid || !cid || !audioUrl || !snapshot.title || !snapshot.uploader ||
    !snapshot.thumbnailUrl || !snapshot.durationSeconds ||
    !getRequestActions().isCurrent(getRequestSnapshot().activeAudioVersion) ||
    audioUrl !== audio.currentSrc
  ) return;
  getSessionActions().setCacheRequested(true);
  const request = invoke("cache_track_audio", {
    audioUrl, bvid, cid,
    title: snapshot.title,
    uploader: snapshot.uploader,
    thumbnailUrl: snapshot.thumbnailUrl,
    durationSeconds: Math.round(Number(snapshot.durationSeconds)),
  }).then((result) => {
    console.debug("cache_track_audio:", result);
    if (result === "cached") window.dispatchEvent(new Event("bilibili-music-audio-cache-updated"));
  }).catch((error) => console.warn("cache_track_audio failed:", error));
  cacheRequestPromise = request;
  void request.then(() => {
    if (cacheRequestPromise === request) cacheRequestPromise = null;
  });
});
}

let startOffsetAppliedKey = "";

function enforceTrackOffsets(): void {
  const track = getQueueActions().activeTrack();
  if (!track) return;
  const offset = getLibrarySnapshot().trackOffsets?.get(track.bvid.toLowerCase()) ?? null;
  const duration = Number(audio.duration);
  const known = Number.isFinite(duration) && duration > 0;
  const key = track.bvid.toLowerCase();
  // 播放越过起点后允许下次重播再次跳过片头。
  if (offset?.start != null && startOffsetAppliedKey === key && audio.currentTime > offset.start + 1) {
    startOffsetAppliedKey = "";
  }
  if (offset?.start != null && offset.start > 0 && !audio.seeking && startOffsetAppliedKey !== key) {
    if (audio.currentTime + 0.25 < offset.start) {
      startOffsetAppliedKey = key;
      try { audio.currentTime = offset.start; } catch { /* 元数据未就绪时忽略 */ }
    }
  }
  if (offset?.end != null && !audio.seeking && known && audio.currentTime >= offset.end && audio.currentTime < duration - 0.1) {
    // 跳到真实结尾，让播放器自然触发 ended，沿用循环与失败跳过逻辑。
    try { audio.currentTime = Math.max(offset.end, duration - 0.05); } catch { /* 忽略 */ }
  }
}
function initPlaybackRecord() {
audio.addEventListener("timeupdate", () => {
  if (getSessionSnapshot().playRecordedForCurrentTrack) return;
  const dur = Number(audio.duration);
  const threshold = dur > 0 ? Math.min(30, dur * 0.9) : 30;
  if (audio.currentTime < threshold) return;
  const snapshot = currentTrackSnapshot();
  if (!snapshot.bvid) return;
  getSessionActions().setPlayRecorded(true);
  invoke("record_play", { track: snapshot }).catch(() => {});
});
}

function initPlaybackAudioIdentity() {
// 本地代理会返回 CORS 头；元素必须声明 anonymous，否则 WebAudio 收到的是静音（tainted media）。
try { audio.crossOrigin = "anonymous"; } catch { /* 旧环境忽略 */ }
audio.addEventListener("play", () => {
  getSessionActions().setPlaybackIntended(true);
  // 每次播放都确保 WebAudio 链路已建立并处于运行态，否则会出现"进度在走但没声音"。
  if (typeof ensureNormalizationGraph === "function") ensureNormalizationGraph(audio);
  if (typeof resumeNormalizationGraph === "function") resumeNormalizationGraph();
});
audio.addEventListener("pause", () => { getSessionActions().setPlaybackIntended(false); if (typeof savePlaybackState === "function") savePlaybackState(); });
audio.addEventListener("playing", () => {
  if (getRequestActions().isCurrent(getRequestSnapshot().activeAudioVersion) &&
      getRequestSnapshot().activeAudioUrl === audio.currentSrc) {
    getSessionActions().setPlayingVersion(getRequestSnapshot().activeAudioVersion);
  }
});

}

function initPlaybackModes() {
installPlaybackCallbacks({
  loop: () => { getQueueActions().cycleLoop(LOOP_MODES); if (typeof persistPlaybackMode === "function") persistPlaybackMode(); updateQueueUi(); },
  shuffle: checked => { getQueueActions().changeShuffle(checked, Math.random); if (typeof persistPlaybackMode === "function") persistPlaybackMode(); updateQueueUi(); },
    shuffleMode: mode => { getQueueActions().changeShuffleMode(mode, Math.random, getLibrarySnapshot().favoriteBvids); if (typeof persistPlaybackMode === "function") persistPlaybackMode(); updateQueueUi(); },
    mode: value => { getQueueActions().setPlaybackMode(value, Math.random, getLibrarySnapshot().favoriteBvids); if (typeof persistPlaybackMode === "function") persistPlaybackMode(); updateQueueUi(); },
});
if (typeof audio !== "undefined" && typeof audio.addEventListener === "function") audio.addEventListener("timeupdate", () => { if (typeof enforceTrackOffsets === "function") enforceTrackOffsets(); });
}


export {
  advancePageWithinCurrentBv, analyzeCurrentTrackAtThreshold, appendSearchResults, clearPendingResume, currentPlayableTrack, currentVideoPage, emitCurrentTrackChanged, getQueueSnapshot, getRequestSnapshot, getSessionSnapshot, handleAudioRecoveryError, hasMultipleCurrentPages, initPlaybackAudioIdentity, initPlaybackModes, initPlaybackPersistenceAndCache, initPlaybackRecord, initPlaybackResume, initPlaybackSearch, playCurrentVideoPage, playListItem, playNext, playPrevious, playSearchResult, refreshTrackLoudness, restorePlaybackMode, restorePlaybackState, resumePendingPlayback, retreatPageWithinCurrentBv, savePlaybackState, showLoudnessNormalizationDialog, updateQueueUi };
