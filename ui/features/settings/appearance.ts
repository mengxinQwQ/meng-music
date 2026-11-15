import { installPageCallbacks } from "../../app/root-controls.ts";
import { installSettingsCallbacks, initializeTrackColumnPreferences } from "./root-settings.ts";
import { readLyricsStyle, setAudioMatchEnabled, setCloseToTrayEnabled, setDesktopLyricsEnabled, setLyricsLocked, setLyricsStyle } from "./audio-match-preference.ts";
import { invoke } from "../../platform/runtime-api.ts";
import { installPlaybackCallbacks } from "../playback/root-playback.ts";
import { createPlaybackCommands } from "../playback/playback-commands.ts";
import { effectivePlaybackVolume } from "../playback/playback-settings-state.ts";
import { createMediaAdapter, createMediaSessionAdapter } from "../../platform/media-adapter.ts";
import { normalizeSettingsAccent } from "./settings-state.ts";
import type { SettingsSnapshot } from "./settings-state.ts";
import { readSettingsPreference } from "./settings-adapter.ts";
import { readShuffleCollectionPrefs } from "../playback/playback-policy.ts";
import { clearPlaybackNotice } from "../playback/playback-notice.ts";
import { getApplicationStore } from "../home/home.ts";
import { choosePlaylistAndAdd, loadTrackOffsets, locateCurrentTrack, scrollActiveListToTop, openTrackOffset, removeCurrentFromPlaylist, rematchCurrentTrack, getLibrarySnapshot } from "../library/library-ui.ts";
import { clearSleepTimer, installSleepStatus, setSleepTimer } from "../playback/sleep-timer.ts";
import { advancePageWithinCurrentBv, clearPendingResume, getQueueSnapshot, getSessionSnapshot, playNext, playPrevious, refreshTrackLoudness, resumePendingPlayback, retreatPageWithinCurrentBv, showLoudnessNormalizationDialog } from "../playback/playback-core.ts";
import { finishSettingsPanelTransition, prepareSettingsPanel, renderSettingsSnapshot } from "./settings-view.ts";
import { renderPlaybackSettingsSnapshot } from "../playback/playback-settings-view.ts";
import { renderPlaybackMediaSession } from "../playback/playback-display-view.ts";
import { setPlaybackStatus } from "../playback/playback-messages.ts";
type ShortcutAction = keyof CommandContract.ShortcutBindings;
type Unlisten = Awaited<ReturnType<TauriEventApi["listen"]>>;




















const { invoke: invokeAppearance } = window.__TAURI__.core;

const THEME_KEY = "bilibili-music.theme";
const ACCENT_COLOR_KEY = "bilibili-music.accent-color";
const VOLUME_KEY = "bilibili-music.volume";
// 全局快捷键步长独立于滑块，方便 live 调整每次按键的幅度。
const GLOBAL_SHORTCUT_VOLUME_STEP = 0.05;
const LOUDNESS_NORMALIZATION_KEY = "bilibili-music.loudness-normalization";
const AUDIO_MATCH_KEY = "bilibili-music.audio-match";
const CLOSE_TO_TRAY_KEY = "bilibili-music.close-to-tray";
const DESKTOP_LYRICS_KEY = "bilibili-music.desktop-lyrics";
const LYRICS_LOCK_KEY = "bilibili-music.desktop-lyrics-lock";
const LYRICS_STYLE_KEY = "bilibili-music.desktop-lyrics-style";
const LYRICS_FONT_URL_KEY = "bilibili-music.desktop-lyrics-font-url";
let playbackSettingsMounted = false;
let playbackSettingsMedia: ReturnType<typeof createMediaAdapter> | null = null;
let normalizationAnimationFrame: number | null = null;

const root = document.documentElement;
const navItems = [...document.querySelectorAll<HTMLButtonElement & { dataset: DOMStringMap & { view: string } }>(".nav-item[data-view]")];
const homeView = null;
const searchView = document.querySelector<HTMLElement>("#view-search")!;
const favoritesView = document.querySelector<HTMLElement>("#view-favorites")!;
const playlistsView = document.querySelector<HTMLElement>("#view-playlists")!;
const placeholderView = document.querySelector<HTMLElement>("#view-placeholder")!;
const placeholderTitle = document.querySelector<HTMLHeadingElement>("#placeholder-title")!;
const settingsModal = document.querySelector<HTMLDivElement>("#settings-modal")!;
const openSettingsButton = document.querySelector<HTMLButtonElement>("#open-settings-button")!;
const closeSettingsButton = document.querySelector<HTMLButtonElement>("#close-settings-button")!;
const streamSourceSelect = document.querySelector<HTMLSelectElement>("#stream-source-select")!;
const audioCacheEnabled = document.querySelector<HTMLInputElement>("#audio-cache-enabled")!;
const audioCacheCapacity = document.querySelector<HTMLSelectElement>("#audio-cache-capacity")!;
const shortcutRecordButtons = [...document.querySelectorAll<HTMLButtonElement & { dataset: DOMStringMap & { shortcutAction: ShortcutAction } }>("[data-shortcut-action]")];

const playerAudio = document.querySelector<HTMLAudioElement>("#audio")!;
const openImmersiveButton = document.querySelector<HTMLButtonElement>("#open-immersive-button")!;
const immersivePlayer = document.querySelector<HTMLElement>("#immersive-player")!;
const loudnessNormalizationToggle = document.querySelector<HTMLInputElement>("#loudness-normalization-toggle")!;

let playbackDisplayMounted = false;



function settingsDom() { return {root,navItems,searchView,favoritesView,playlistsView,placeholderView,placeholderTitle,settingsModal,openSettingsButton}; }
type SettingsDom = ReturnType<typeof settingsDom>;

let settingsMounted = false;
function getSettingsSnapshot() { return getApplicationStore().getState().settings; }
function getSettingsActions() {
  const store = getApplicationStore();
  if (!settingsMounted) {
    settingsMounted = true;
    let previous: SettingsSnapshot | null = null;
    const render = () => { const current = store.getState().settings; if (current === previous) return; renderSettingsSnapshot(current, previous, settingsDom()); previous = current; };
    store.subscribe(render);
    render();
  }
  return store.actions.settings;
}

function clampNumber(value: unknown, min: number, max: number, fallback: number) {
  if (value === null || value === undefined || value === "") {
    return fallback;
  }
  const number = Number(value);
  if (!Number.isFinite(number)) {
    return fallback;
  }
  return Math.min(Math.max(number, min), max);
}

function isShortcutModifierCode(code: string) {
  return /^(Control|Alt|Shift|Meta)(Left|Right)$/.test(code);
}

function shortcutFromKeyboardEvent(event: KeyboardEvent) {
  const code = event.code || "";
  if (isShortcutModifierCode(code) || code === "Escape") {
    return null;
  }

  const namedKeys = new Set([
    "Backquote", "Backslash", "BracketLeft", "BracketRight", "Pause", "Comma", "Equal",
    "Minus", "Period", "Quote", "Semicolon", "Slash", "Backspace", "CapsLock", "Enter",
    "Space", "Tab", "Delete", "End", "Home", "Insert", "PageDown", "PageUp", "PrintScreen",
    "ScrollLock", "NumLock", "AudioVolumeDown", "AudioVolumeUp", "AudioVolumeMute", "MediaPlay",
    "MediaPause", "MediaPlayPause", "MediaStop", "MediaTrackNext", "MediaTrackPrevious",
  ]);
  let key = null;
  if (/^Key[A-Z]$/.test(code)) {
    key = code.slice(3);
  } else if (/^Digit[0-9]$/.test(code)) {
    key = code.slice(5);
  } else if (/^F(?:[1-9]|1[0-9]|2[0-4])$/.test(code)) {
    key = code;
  } else if (/^Numpad(?:[0-9]|Add|Decimal|Divide|Enter|Equal|Multiply|Subtract)$/.test(code)) {
    key = code;
  } else if (code.startsWith("Arrow")) {
    key = code.slice(5);
  } else if (namedKeys.has(code)) {
    key = code;
  }

  const modifiers = [];
  if (event.ctrlKey) modifiers.push("Ctrl");
  if (event.altKey) modifiers.push("Alt");
  if (event.shiftKey) modifiers.push("Shift");
  if (event.metaKey) modifiers.push("Super");
  if (!key || modifiers.length === 0) {
    return null;
  }
  return [...modifiers, key].join("+");
}



function shortcutButtonFor(action: ShortcutAction) {
  return shortcutRecordButtons.find((button) => button.dataset.shortcutAction === action);
}


function handleShortcutRecordingPointerDown(event: PointerEvent) {
  if (!(event.target as Element).closest?.("[data-shortcut-action]")) {
    cancelShortcutRecording();
  }
}

function handleShortcutRecordingKeydown(event: KeyboardEvent) {
  const recordingShortcutAction = getSettingsSnapshot().recordingShortcutAction;
  if (!recordingShortcutAction) return;
  event.preventDefault();
  event.stopImmediatePropagation();
  if (event.code === "Escape") {
    cancelShortcutRecording();
    return;
  }
  if (isShortcutModifierCode(event.code)) {
    return;
  }
  const shortcut = shortcutFromKeyboardEvent(event);
  if (!shortcut) {
    getSettingsActions().setNotice("请使用组合键");
    return;
  }
  const action = recordingShortcutAction;
  cancelShortcutRecording();
  void saveShortcutBinding(action, shortcut);
}

function cancelShortcutRecording() {
  if (!getSettingsSnapshot().recordingShortcutAction) return;
  getSettingsActions().cancelRecording();
  window.removeEventListener("keydown", handleShortcutRecordingKeydown, true);
  window.removeEventListener("pointerdown", handleShortcutRecordingPointerDown, true);
  window.removeEventListener("blur", cancelShortcutRecording);
}

function startShortcutRecording(action: ShortcutAction) {
  cancelShortcutRecording();
  getSettingsActions().beginRecording(action);
  const button = shortcutButtonFor(action);
  if (!button) return;
  window.addEventListener("keydown", handleShortcutRecordingKeydown, true);
  window.addEventListener("pointerdown", handleShortcutRecordingPointerDown, true);
  window.addEventListener("blur", cancelShortcutRecording);
}

async function saveShortcutBinding(action: ShortcutAction, value: string | null) { await getSettingsActions().saveShortcut(action, value); }

async function initializeShortcutSettings() {
  await getSettingsActions().loadShortcuts();
  installSettingsCallbacks({
    shortcut: action => startShortcutRecording(action),
    clearShortcut: action => { cancelShortcutRecording(); void saveShortcutBinding(action, null); },
  });
}

function getPlaybackDisplayActions() {
  const store = getApplicationStore();
  if (!playbackDisplayMounted) {
    playbackDisplayMounted = true;
    let previous: ReturnType<typeof store.getState>["playbackDisplay"] | null = null;
    const render = () => {
      const state = store.getState().playbackDisplay;
      if (state === previous) return;
      renderPlaybackMediaSession(state, previous, {
        setTrack: track => withMediaSession(session => createMediaSessionAdapter(session, init => new MediaMetadata(init)).setTrack(track)),
        setPlaybackState: state => withMediaSession(session => createMediaSessionAdapter(session, init => new MediaMetadata(init)).setPlaybackState(state)),
        setPosition: position => withMediaSession(session => createMediaSessionAdapter(session, init => new MediaMetadata(init)).setPosition(position)),
      });
      previous = state;
    };
    store.subscribe(render); render();
  }
  return store.actions.playbackDisplay;
}

function getPlaybackDisplaySnapshot() {
  getPlaybackDisplayActions();
  return getApplicationStore().getState().playbackDisplay;
}

function readPlaybackMediaSnapshot() {
  getPlaybackDisplayActions().observeMedia(getPlaybackMedia().getObservation());
  return getPlaybackDisplaySnapshot();
}

function updateProgress(value: number | string = getPlaybackMedia().getCurrentTime()) {
  getPlaybackDisplayActions().observeProgress(getPlaybackMedia().getObservation(), value);
}

function updatePlayPauseButton() {
  getPlaybackDisplayActions().observePlaying(getPlaybackMedia().getObservation());
}

function withMediaSession(callback: (mediaSession: MediaSession) => void) {
  try {
    if (!("mediaSession" in navigator)) {
      return;
    }
    callback(navigator.mediaSession);
  } catch {
    // Media Session is only a probe path; unsupported WebView2 builds must stay silent.
  }
}

function syncMediaSessionTrack(track: CurrentTrackDetail) {
  getPlaybackDisplayActions().setTrack(track);
}

function syncMediaSessionPlaybackState(state: MediaSessionPlaybackState) {
  getPlaybackDisplayActions().setSessionState(state);
}

function syncMediaSessionPosition() {
  getPlaybackDisplayActions().observePosition(getPlaybackMedia().getObservation());
}

function getPlaybackCommands() {
  return createPlaybackCommands({
    session: () => getSessionSnapshot(), resume: () => resumePendingPlayback(),
    shuffle: () => getQueueSnapshot().shuffle,
    retreat: () => retreatPageWithinCurrentBv(), advance: () => advancePageWithinCurrentBv(),
    previous: () => playPrevious(), next: () => playNext(), clearResume: () => clearPendingResume(), clearNotice: () => clearPlaybackNotice(),
    media: getPlaybackMedia, observe: readPlaybackMediaSnapshot,
    setSeeking: value => getPlaybackDisplayActions().setSeeking(value), syncPosition: syncMediaSessionPosition,
    diagnostic: (kind, message) => window.recordPlaybackDiag?.(kind, message),
    status: message => { setPlaybackStatus(message); },
  });
}

function shouldForwardMediaSessionAction(action: string, paused: boolean) {
  return action === "play" ? paused : action === "pause" && !paused;
}

function registerMediaSessionActionHandlers() {
  withMediaSession((mediaSession) => {
    const controls = createMediaSessionAdapter(mediaSession, init => new MediaMetadata(init));
    controls.setActionHandler("play", () => {
      window.recordPlaybackDiag?.("external-control", "Media Session play");
      if (shouldForwardMediaSessionAction("play", readPlaybackMediaSnapshot().paused)) {
        void getPlaybackCommands().togglePlayPause();
      } else {
        window.recordPlaybackDiag?.("external-control", "Media Session play ignored: already playing");
      }
    });
    controls.setActionHandler("pause", () => {
      window.recordPlaybackDiag?.("external-control", "Media Session pause");
      if (shouldForwardMediaSessionAction("pause", readPlaybackMediaSnapshot().paused)) {
        void getPlaybackCommands().togglePlayPause();
      } else {
        window.recordPlaybackDiag?.("external-control", "Media Session pause ignored: already paused");
      }
    });
    controls.setActionHandler("previoustrack", () => getPlaybackCommands().previous());
    controls.setActionHandler("nexttrack", () => getPlaybackCommands().next());
    controls.setActionHandler("seekto", details => { withMediaSession(() => getPlaybackCommands().seekTo(details.seekTime)); });
    controls.setActionHandler("seekbackward", details => { withMediaSession(() => getPlaybackCommands().seekBy(-1, details.seekOffset)); });
    controls.setActionHandler("seekforward", details => { withMediaSession(() => getPlaybackCommands().seekBy(1, details.seekOffset)); });
  });
}

function initializeTaskbarControls() {
  let disposed = false;
  let unlisten: Unlisten | null = null;
  let lastReported: boolean | null = null;
  let reports: Promise<void | null | undefined> = Promise.resolve();
  const events = ["play", "pause", "ended", "emptied", "error"];

  const reportPlaybackState = () => {
    const isPlaying = Boolean(
      playerAudio.currentSrc && !playerAudio.paused && !playerAudio.ended && !playerAudio.error,
    );
    if (disposed || isPlaying === lastReported) {
      return;
    }
    lastReported = isPlaying;
    // Serialize only this reporting channel; never await it in playback handlers.
    reports = reports.then(() => {
      if (!disposed) {
        return invokeAppearance("set_taskbar_playback_state", { isPlaying });
      }
    }).catch((error) => {
      console.warn("[taskbar] playback state report failed:", error);
    });
  };

  const stopListening = (stop: Unlisten) => {
    Promise.resolve(stop()).catch((error) => {
      console.warn("[taskbar] event cleanup failed:", error);
    });
  };
  window.__TAURI__.event.listen("taskbar-media-control", ({ payload }) => {
    if (disposed) {
      return;
    }
    if (payload === "play_pause") {
      window.recordPlaybackDiag?.("external-control", "taskbar play_pause");
      void getPlaybackCommands().togglePlayPause();
    } else if (payload === "previous") {
      getPlaybackCommands().previous();
    } else if (payload === "next") {
      getPlaybackCommands().next();
    }
  }).then((stop) => {
    if (disposed) {
      stopListening(stop);
    } else {
      unlisten = stop;
    }
  }).catch((error) => {
    console.warn("[taskbar] media control listener failed:", error);
  });

  for (const event of events) {
    playerAudio.addEventListener(event, reportPlaybackState);
  }
  reportPlaybackState();
  window.addEventListener("beforeunload", () => {
    disposed = true;
    for (const event of events) {
      playerAudio.removeEventListener(event, reportPlaybackState);
    }
    if (unlisten) {
      stopListening(unlisten);
    }
  }, { once: true });
}

function initializeGlobalShortcutControls() {
  let disposed = false;
  let unlisten: Unlisten | null = null;

  const stopListening = (stop: Unlisten) => {
    Promise.resolve(stop()).catch((error) => {
      console.warn("[shortcut] event cleanup failed:", error);
    });
  };

  window.__TAURI__.event.listen("global-shortcut", ({ payload }) => {
    if (disposed) return;
    if (payload === "previous") {
      getPlaybackCommands().previous();
    } else if (payload === "play_pause") {
      window.recordPlaybackDiag?.("external-control", "global shortcut play_pause");
      void getPlaybackCommands().togglePlayPause();
    } else if (payload === "next") {
      getPlaybackCommands().next();
    } else if (payload === "volume_up") {
      adjustVolumeByStep(1);
    } else if (payload === "volume_down") {
      adjustVolumeByStep(-1);
    }
  }).then((stop) => {
    if (disposed) stopListening(stop);
    else unlisten = stop;
  }).catch((error) => {
    console.warn("[shortcut] event listener failed:", error);
  });

  window.addEventListener("beforeunload", () => {
    disposed = true;
    if (unlisten) stopListening(unlisten);
  }, { once: true });
}

function syncImmersiveTrack() {
  updateProgress();
}

function openImmersive() {
  const currentTrack = getApplicationStore().getState().playbackDisplay.currentTrack;
  if (!currentTrack.hasCurrent && !playerAudio.currentSrc) {
    setPlaybackStatus("请先从队列中选择一首歌曲。");
    return;
  }
  syncImmersiveTrack();
  getPlaybackDisplayActions().showImmersive();
  requestAnimationFrame(() => {
    getPlaybackDisplayActions().setImmersiveOpen(true);
  });
}

function closeImmersive() {
  if (immersivePlayer.contains(document.activeElement)) {
    openImmersiveButton.focus({ preventScroll: true });
  }
  getPlaybackDisplayActions().setImmersiveOpen(false);
}

function openSettings() {
  prepareSettingsPanel(settingsDom());
  restoreStreamSource();
  restoreAudioCacheSettings();
  refreshAudioCacheUsage();
  const { order, limit } = readShuffleCollectionPrefs();
  getSettingsActions().restoreCollection(order, limit === 0 ? "all" : String(limit));
  getSettingsActions().panel(true);
}

async function restoreAudioCacheSettings() { await getSettingsActions().restoreCache(); }

async function refreshAudioCacheUsage() { await getSettingsActions().refreshCacheUsage(); }

async function saveAudioCacheSettings() { const mb = Math.max(100, Number(audioCacheCapacity.value) || 2048); await getSettingsActions().saveCache(audioCacheEnabled.checked, Math.round(mb * 1048576)); }

function closeSettings() { getSettingsActions().panel(false); }

function setActiveView(view: string) {
  if (getApplicationStore().getState().collection.active) getApplicationStore().actions.collection.close();
  getSettingsActions().navigate(view);
  window.dispatchEvent(new CustomEvent("bilibili-music-viewchange", { detail: { view } }));
}

function readAccentColor() {
  try {
    return normalizeSettingsAccent(readSettingsPreference(ACCENT_COLOR_KEY));
  } catch {
    return "pink";
  }
}

function applyAccentColor(value: unknown, persist = true) { getSettingsActions().setAccent(value, root.dataset.theme, persist); }

function initializeAccentColor() {
  installSettingsCallbacks({accent: value => applyAccentColor(value)});
  applyAccentColor(readAccentColor(), false);
  // data-theme 的变更在下一次绘制前同步变体，不改主题切换与动态背景逻辑。
  new MutationObserver(() => applyAccentColor(getSettingsSnapshot().accentColor, false))
    .observe(root, { attributes: true, attributeFilter: ["data-theme"] });
}

function applyTheme(theme: string | null, persist = true) { getSettingsActions().setTheme(theme, persist); }

function setGlassBlur(value: unknown, persist = true) { getSettingsActions().setSlider("blur", value, persist); }

function setPanelAlpha(value: unknown, persist = true) { getSettingsActions().setSlider("alpha", value, persist); }

function setBackgroundDim(value: unknown, persist = true) { getSettingsActions().setSlider("dim", value, persist); }

function resetBackground({ clearStorage = true } = {}) { getSettingsActions().resetBackground({ clearStorage }); }

async function restoreBackground() { await getSettingsActions().restoreBackground(); }

async function restoreStreamSource() { if (streamSourceSelect) await getSettingsActions().restoreSource(); }




async function openCurrentBilibiliVideo() {
  const currentTrack = getApplicationStore().getState().playbackDisplay.currentTrack;
  if (!currentTrack.bvid) {
    setPlaybackStatus("当前没有可打开的 B 站视频。");
    return;
  }
  try {
    await invokeAppearance("open_bilibili_video", { bvId: currentTrack.bvid });
  } catch (error) {
    setPlaybackStatus(`打开 B站失败：${error}`);
  }
}

function applyVolume(value: unknown, persist = true) {
  const safeValue = clampNumber(value, 0, 1, 1);
  if (normalizationAnimationFrame !== null) {
    cancelAnimationFrame(normalizationAnimationFrame);
    normalizationAnimationFrame = null;
  }
  getPlaybackSettingsActions().setUserVolume(safeValue);
  if (persist) {
    localStorage.setItem(VOLUME_KEY, String(safeValue));
  }
}

function adjustVolumeByStep(direction: number) {
  const nextVolume = Math.min(
    1,
    Math.max(0, getPlaybackSettingsSnapshot().userVolume + direction * GLOBAL_SHORTCUT_VOLUME_STEP),
  );
  applyVolume(nextVolume);
}

function updateEffectiveVolume(volume: number) {
  getPlaybackMedia().setVolume(volume);
}

function setNormalizationGain(gain: unknown) {
  if (normalizationAnimationFrame !== null) {
    cancelAnimationFrame(normalizationAnimationFrame);
    normalizationAnimationFrame = null;
  }
  const startVolume = getPlaybackMedia().getVolume();
  getPlaybackSettingsActions().setGain(gain);
  const targetVolume = effectivePlaybackVolume(getPlaybackSettingsSnapshot());
  if (startVolume === targetVolume) return;

  let startedAt: number | null = null;
  const step = (now: number) => {
    startedAt ??= now;
    const progress = Math.min(1, (now - startedAt) / 250);
    getPlaybackSettingsActions().applyEffectiveVolume(startVolume + (targetVolume - startVolume) * progress);
    if (progress < 1) {
      normalizationAnimationFrame = requestAnimationFrame(step);
    } else {
      normalizationAnimationFrame = null;
    }
  };
  normalizationAnimationFrame = requestAnimationFrame(step);
}

function isLoudnessNormalizationEnabled() {
  return getPlaybackSettingsSnapshot().normalizationEnabled;
}

function applyLoudnessNormalization(enabled: unknown, persist = true) {
  getPlaybackSettingsActions().setNormalizationEnabled(enabled);
  setNormalizationGain(1);
  if (persist) {
    try {
      localStorage.setItem(LOUDNESS_NORMALIZATION_KEY, String(isLoudnessNormalizationEnabled()));
    } catch (error) {
      console.warn("loudness normalization setting save failed:", error);
    }
  }
  refreshTrackLoudness();
}

function initializeLoudnessNormalization() {
  let enabled = false;
  try {
    enabled = localStorage.getItem(LOUDNESS_NORMALIZATION_KEY) === "true";
  } catch (error) {
    console.warn("loudness normalization setting read failed:", error);
  }
  applyLoudnessNormalization(enabled, false);
}

/** 音频匹配开关：默认关；开启后外部匹配会给候选做一次音频比对。 */
function applyAudioMatch(enabled: unknown) {
  setAudioMatchEnabled(enabled === true);
  if (!enabled) return;
  try {
    localStorage.setItem(AUDIO_MATCH_KEY, "true");
  } catch (error) {
    console.warn("audio match setting save failed:", error);
  }
}

function initializeAudioMatch() {
  let enabled = false;
  try {
    enabled = localStorage.getItem(AUDIO_MATCH_KEY) === "true";
  } catch (error) {
    console.warn("audio match setting read failed:", error);
  }
  applyAudioMatch(enabled);
}

/** 关闭按钮行为：默认直接退出；开启后关到托盘、音乐继续播放。 */
function applyCloseToTray(enabled: unknown, persist = true) {
  const on = enabled === true;
  setCloseToTrayEnabled(on);
  if (persist) {
    try {
      localStorage.setItem(CLOSE_TO_TRAY_KEY, String(on));
    } catch (error) {
      console.warn("close-to-tray setting save failed:", error);
    }
  }
  void invoke("set_close_to_tray", { enabled: on }).catch(error => console.warn("close-to-tray setting failed:", error));
}

/// 桌面歌词：显隐、锁定与样式都同步给歌词窗口，并持久化到本地偏好。
function applyDesktopLyrics(enabled: boolean, persist = true): void {
  setDesktopLyricsEnabled(enabled);
  if (persist) {
    try { localStorage.setItem(DESKTOP_LYRICS_KEY, String(enabled)); } catch (error) { console.warn("desktop lyrics setting save failed:", error); }
  }
  void invoke("set_desktop_lyrics_visible", { visible: enabled }).catch(error => console.warn("desktop lyrics toggle failed:", error));
  if (enabled) void invoke("set_desktop_lyrics_style", readLyricsStyle()).catch(error => console.warn("desktop lyrics style failed:", error));
}

function applyLyricsLock(locked: boolean, persist = true): void {
  setLyricsLocked(locked);
  if (persist) {
    try { localStorage.setItem(LYRICS_LOCK_KEY, String(locked)); } catch (error) { console.warn("lyrics lock save failed:", error); }
  }
  void invoke("set_desktop_lyrics_locked", { locked }).catch(error => console.warn("lyrics lock failed:", error));
}

function applyLyricsStyle(style: { color: string; size: number; font: string; fontUrl?: string | null; align?: string; transSize?: number }, persist = true, restartWindow = false): void {
  setLyricsStyle(style);
  if (persist) {
    try { localStorage.setItem(LYRICS_STYLE_KEY, JSON.stringify(style)); } catch (error) { console.warn("lyrics style save failed:", error); }
  }
  // fontUrl 只在「自定义字体」时有效：切回预设字体必须显式传 null，
  // 否则会一直沿用上次的字体文件，看起来就是「换字体没反应」。
  const fontUrl = style.font === "lyrics-custom" ? style.fontUrl ?? null : null;
  // 自定义字体用专用标记发送，避免窗口把 lyrics-custom 当成普通字体名。
  const fontToken = style.font === "lyrics-custom" ? "__custom__" : style.font;
  setLyricsStyle({ ...style, fontUrl });
  const align = style.align ?? "center";
  const transSize = style.transSize ?? 18;
  // 参数命名在两种 Tauri 约定下不同：先按 camelCase 发，失败再按 snake_case 重试一次。
  void invoke("set_desktop_lyrics_style", { color: style.color, size: style.size, font: fontToken, fontUrl, align, transSize })
    .catch(() => invoke("set_desktop_lyrics_style", { color: style.color, size: style.size, font: fontToken, font_url: fontUrl, align, trans_size: transSize } as never))
    .then(() => (restartWindow ? invoke("restart_desktop_lyrics", {}) : undefined))
    .catch(error => console.warn("desktop lyrics style failed:", error));
}

/// 选择一个本地字体文件作为桌面歌词字体：复制后由本地代理提供，并记住 URL。
async function chooseLyricsFont(): Promise<void> {
  try {
    const url = await invoke("choose_lyrics_font", {});
    if (!url) return;
    try { localStorage.setItem(LYRICS_FONT_URL_KEY, url); } catch (error) { console.warn("lyrics font url save failed:", error); }
    applyLyricsStyle({ ...readLyricsStyle(), font: "lyrics-custom", fontUrl: url }, true, true);
  } catch (error) {
    console.warn("choose lyrics font failed:", error);
  }
}

function initializeDesktopLyrics(): void {
  let style = readLyricsStyle();
  try {
    const stored = localStorage.getItem(LYRICS_STYLE_KEY);
    if (stored) {
      const parsed = JSON.parse(stored) as Partial<{ color: string; size: number; font: string; align: string; transSize: number }>;
      if (typeof parsed.color === "string" && parsed.color) style = { ...style, color: parsed.color };
      if (typeof parsed.size === "number" && Number.isFinite(parsed.size)) style = { ...style, size: parsed.size };
      if (typeof parsed.font === "string" && parsed.font) style = { ...style, font: parsed.font };
      if (typeof parsed.align === "string" && parsed.align) style = { ...style, align: parsed.align };
      if (typeof parsed.transSize === "number" && Number.isFinite(parsed.transSize)) style = { ...style, transSize: parsed.transSize };
    }
  } catch (error) { console.warn("lyrics style read failed:", error); }
  try {
    const fontUrl = localStorage.getItem(LYRICS_FONT_URL_KEY);
    // 只有当前选的是「自定义字体」才挂字体文件，否则预设字体应保持预设。
    if (fontUrl && style.font === "lyrics-custom") style = { ...style, fontUrl };
  } catch (error) { console.warn("lyrics font url read failed:", error); }
  applyLyricsStyle(style, false);
  let locked = false;
  let visible = false;
  try {
    locked = localStorage.getItem(LYRICS_LOCK_KEY) === "true";
    visible = localStorage.getItem(DESKTOP_LYRICS_KEY) === "true";
  } catch (error) { console.warn("desktop lyrics read failed:", error); }
  applyLyricsLock(locked, false);
  if (visible) applyDesktopLyrics(true, false);
}

function initializeCloseToTray() {
  let enabled = false;
  try {
    enabled = localStorage.getItem(CLOSE_TO_TRAY_KEY) === "true";
  } catch (error) {
    console.warn("close-to-tray setting read failed:", error);
  }
  applyCloseToTray(enabled, false);
}

function getPlaybackSettingsActions() {
  const store = getApplicationStore();
  if (!playbackSettingsMounted) {
    playbackSettingsMounted = true;
    let previous: ReturnType<typeof store.getState>["playbackSettings"] | null = null;
    const render = () => {
      const state = store.getState().playbackSettings;
      renderPlaybackSettingsSnapshot(state, previous, {
        setMediaVolume: volume => updateEffectiveVolume(volume),
        setVolumeControl: () => {},
        setNormalizationControl: () => {},
      });
      previous = state;
    };
    store.subscribe(render);
    render();
  }
  return store.actions.playbackSettings;
}

function getPlaybackSettingsSnapshot() {
  getPlaybackSettingsActions();
  return getApplicationStore().getState().playbackSettings;
}

function getPlaybackMedia() {
  return playbackSettingsMedia ??= createMediaAdapter(playerAudio);
}

function initializeSleepTimer(): void {
  const select = document.querySelector<HTMLSelectElement>("#sleep-timer-select");
  const custom = document.querySelector<HTMLInputElement>("#sleep-timer-custom");
  const track = document.querySelector<HTMLInputElement>("#sleep-timer-track");
  if (!select || !custom || !track) return;
  installSleepStatus(text => getSettingsActions().setNotice(text));
  const apply = () => {
    if (track.checked) { setSleepTimer("track"); return; }
    const value = select.value;
    if (value === "off") { clearSleepTimer(); return; }
    const minutes = value === "custom" ? Math.max(1, Math.min(1440, Number(custom.value) || 0)) : Number(value);
    if (!Number.isFinite(minutes) || minutes <= 0) { clearSleepTimer(); return; }
    setSleepTimer(minutes);
  };
  select.addEventListener("change", apply);
  custom.addEventListener("change", apply);
  track.addEventListener("change", apply);
  installSleepStatus(text => getSettingsActions().setNotice(text));
}

function applyStartupView(): void {
  const desired = getSettingsSnapshot().startupView;
  if (!desired || desired === "search") { if (getSettingsSnapshot().session.currentView !== "search") setActiveView("search"); return; }
  if (desired === "favorites") { setActiveView("favorites"); return; }
  const playlists = getLibrarySnapshot().playlists;
  if (playlists.some((playlist: { id: string }) => playlist.id === desired)) {
    setActiveView("playlists");
    getApplicationStore().actions.library.choosePlaylist(desired);
    return;
  }
  if (playlists.length === 0 && Date.now() - startupStartedAt < 8000) { window.setTimeout(applyStartupView, 300); return; }
  setActiveView("search");
}
const startupStartedAt = Date.now();
// 歌单滚动位置：滚动时就记下来，切回歌单时在若干帧内持续纠正，
// 覆盖「重新载入资料库后重绘把 scrollTop 冲成 0」的时机问题。
const playlistScrollPositions = new Map<string, number>();
let playlistRestoreUntil = 0;
function playlistScrollId(): string {
  return getApplicationStore().getState().library.selectedPlaylistId;
}
/** 找到歌单列表真正的滚动容器：自己滚就用自己的，否则找最近的滚动祖先。 */
function playlistScrollContainer(): HTMLElement | null {
  const list = document.querySelector<HTMLElement>("#playlist-tracks");
  if (!list) return null;
  const computed = typeof window.getComputedStyle === "function" ? window.getComputedStyle.bind(window) : null;
  const scrollable = (node: HTMLElement) => {
    if (node.scrollHeight <= node.clientHeight + 1) return false;
    // 测试替身没有 getComputedStyle：只认列表自身。
    if (!computed) return node === list;
    const overflow = computed(node).overflowY;
    return overflow === "auto" || overflow === "scroll" || overflow === "overlay";
  };
  if (scrollable(list)) return list;
  for (let node = list.parentElement; node; node = node.parentElement) {
    if (scrollable(node)) return node;
  }
  return null;
}
function savePlaylistScroll(): void {
  const container = playlistScrollContainer();
  const id = playlistScrollId();
  if (container && id) playlistScrollPositions.set(id, container.scrollTop);
}
function applyPlaylistScroll(): void {
  const id = playlistScrollId();
  if (!id) return;
  const target = playlistScrollPositions.get(id);
  // 没有记录过位置就不要写 0，否则会把原本自然保留的位置冲掉（切搜索再切回就是这样坏的）。
  if (target === undefined) return;
  const container = playlistScrollContainer();
  if (!container) return;
  if (Math.abs(container.scrollTop - target) > 1) container.scrollTop = target;
}
function restorePlaylistScroll(): void {
  playlistRestoreUntil = Date.now() + 800;
  applyPlaylistScroll();
  window.requestAnimationFrame?.(applyPlaylistScroll);
  window.requestAnimationFrame?.(() => window.requestAnimationFrame?.(applyPlaylistScroll));
  window.setTimeout(applyPlaylistScroll, 0);
  window.setTimeout(applyPlaylistScroll, 160);
}

function startAppearance() {
  loadTrackOffsets();
  initializeSleepTimer();
  getSettingsActions().setStartupView(readSettingsPreference("bilibili-music.startup-view") ?? "search", false);
  window.setTimeout(applyStartupView, 0);

installPageCallbacks({ playlist: id => {
  savePlaylistScroll();
  setActiveView("playlists");
  getApplicationStore().actions.library.choosePlaylist(id);
  restorePlaylistScroll();
}});
for (const item of navItems) {
  item.addEventListener("click", () => {
    const view = item.dataset.view ?? "";
    const current = getApplicationStore().getState().settings.session.currentView;
    const fromPlaylists = current === "playlists" && view !== "playlists";
    if (fromPlaylists) savePlaylistScroll();
    if (view === "playlists" && current === "playlists") {
      // 已经在本页：点「我的歌单」回总览。
      getApplicationStore().actions.library.showPlaylistOverview();
    }
    setActiveView(view);
    if (view === "playlists" && current !== "playlists") {
      const id = playlistScrollId();
      const saved = playlistScrollPositions.get(id);
      // 之前停在歌单详情的中间位置时，确保回来还是那个歌单详情。
      if (saved !== undefined && saved > 0 && !getApplicationStore().getState().library.view.playlistDetail) {
        getApplicationStore().actions.library.choosePlaylist(id);
      }
      restorePlaylistScroll();
    }
  });
}
// 滚动时就记住位置：切视图/重载资料库之前也不会丢。（测试替身没有 addEventListener）
if (typeof document.addEventListener === "function") {
  document.addEventListener("scroll", event => {
    const target = event.target;
    // 滚动容器可能是列表本身，也可能是它的某个祖先，统一按「在歌单页里滚」记录。
    if (!(target instanceof HTMLElement) || !target.closest("#view-playlists")) return;
    const id = playlistScrollId();
    if (id) playlistScrollPositions.set(id, target.scrollTop);
  }, true);
}
// 恢复窗口内，每次 store 提交（同步渲染完成后）再纠一次位置。
getApplicationStore().subscribe(() => {
  if (Date.now() < playlistRestoreUntil) applyPlaylistScroll();
});

// 合并歌单的进度：音频比对比较慢，实时把进度写进弹窗状态。
if (typeof window.__TAURI__?.event?.listen === "function") {
  void window.__TAURI__.event.listen("merge-progress", event => {
    const payload = event.payload as { done?: number; total?: number; duplicates?: number } | null;
    const done = Number(payload?.done ?? 0);
    const total = Number(payload?.total ?? 0);
    const duplicates = Number(payload?.duplicates ?? 0);
    if (total > 0) getApplicationStore().actions.library.setMergeProgress(`正在比对 ${done}/${total}，已确认重复 ${duplicates} 首…`);
  });
}
openSettingsButton.addEventListener("click", openSettings);
closeSettingsButton.addEventListener("click", closeSettings);
settingsModal.addEventListener("transitionend", (event) => finishSettingsPanelTransition(event, settingsDom()));
settingsModal.addEventListener("click", (event) => {
  if (event.target === settingsModal) {
    closeSettings();
  }
});

installSettingsCallbacks({
  theme: value => applyTheme(value), slider: (kind,value) => { if(kind === "blur") setGlassBlur(value); else if(kind === "alpha") setPanelAlpha(value); else setBackgroundDim(value); },
  chooseBackground: async () => { await getSettingsActions().chooseBackground(); }, resetBackground: () => resetBackground(),
  source: async value => { await getSettingsActions().changeSource(value); }, cache: saveAudioCacheSettings,
  collection: (kind,value) => getSettingsActions().saveCollection(kind,value), startupView: value => getSettingsActions().setStartupView(value), cacheCapacity: value => { void getSettingsActions().setCacheCapacity(value); }, openCacheFolder: () => { void getSettingsActions().openCacheFolder(); }, clearCache: async () => { await getSettingsActions().clearCache(); },
});
window.addEventListener("bilibili-music-audio-cache-updated", () => {
  if (settingsModal.classList.contains("is-open")) refreshAudioCacheUsage();
});

installSettingsCallbacks({clearHistory: async () => {
  getSettingsActions().setDataBusy("history", true);
  getSettingsActions().setNotice("正在清空搜索历史…");
  try {
    await invokeAppearance("clear_search_history");
    getSettingsActions().setNotice("搜索历史已清空。");
  } catch (error) {
    getSettingsActions().setNotice(`清空搜索历史失败：${error}`);
  } finally {
    getSettingsActions().setDataBusy("history", false);
  }
}});

installSettingsCallbacks({exportData: async () => {
  getSettingsActions().setDataBusy("backupExport", true);
  try {
    const saved = await invokeAppearance("export_data");
    getSettingsActions().setNotice(saved ? `已导出到：${saved}` : "");
  } catch (error) {
    getSettingsActions().setNotice(`导出失败：${error}`);
  } finally {
    getSettingsActions().setDataBusy("backupExport", false);
  }
}});

installSettingsCallbacks({importData: async (mode) => {
  const playlistsOnly = mode === "playlists";
  const ok = window.confirm(playlistsOnly
    ? "只导入歌单：会为压缩包里的每个歌单新建一条，收藏保持不变。继续？"
    : "导入歌单与收藏：歌单逐条新建，收藏合并去重，不会覆盖现有数据。继续？");
  if (!ok) return;
  getSettingsActions().setDataBusy("backupImport", true);
  try {
    const result = await invokeAppearance("import_data", { mode: mode ?? "all" });
    if (result) {
      try { sessionStorage.setItem("bili-music-import-result", result); } catch {}
      getSettingsActions().setNotice(`${result} 正在刷新…`);
      window.location.reload();
      return;
    }
    getSettingsActions().setNotice("");
  } catch (error) {
    getSettingsActions().setNotice(String(error));
  }
  getSettingsActions().setDataBusy("backupImport", false);
}});
installPlaybackCallbacks({
  openImmersive, closeImmersive,
  immersiveTransition: event => {
    if (event.target === immersivePlayer && !immersivePlayer.classList.contains("is-open")) getPlaybackDisplayActions().hideImmersive();
  },
  immersiveBackdrop: event => {
    if ((event.target as HTMLElement).dataset.closeImmersive === "true") closeImmersive();
  },
});
window.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    if (immersivePlayer.classList.contains("is-open")) {
      closeImmersive();
    }
    if (settingsModal.classList.contains("is-open")) {
      closeSettings();
    }
  }
});
window.addEventListener("bilibili-music-trackchange", (event) => {
  getApplicationStore().actions.playbackDisplay.setCurrentTrack(event.detail);
  syncImmersiveTrack();
  syncMediaSessionTrack(event.detail);
});

installPlaybackCallbacks({
  toggle: () => { void getPlaybackCommands().togglePlayPause(); },
  toggleImmersive: () => {
    window.recordPlaybackDiag?.("external-control", "immersive button");
    void getPlaybackCommands().togglePlayPause();
  },
  previousImmersive: () => { getPlaybackCommands().previous(); },
  nextImmersive: () => { getPlaybackCommands().next(); },
  openVideo: openCurrentBilibiliVideo,
  addPlaylist: () => { choosePlaylistAndAdd(); },
  removeFromPlaylist: () => { removeCurrentFromPlaylist(); },
  rematchCurrent: () => { rematchCurrentTrack(); },
  offset: () => { const queue = getQueueSnapshot(); openTrackOffset(queue.queue[queue.currentIndex] ?? null); },
  locate: () => { locateCurrentTrack(); },
  desktopLyrics: enabled => { applyDesktopLyrics(enabled); },
  lyricsLock: locked => { applyLyricsLock(locked); },
  top: () => { scrollActiveListToTop(); },
  volume: value => applyVolume(value),
  seekStart: () => getPlaybackDisplayActions().setSeeking(true),
  preview: value => { getPlaybackDisplayActions().setSeeking(true); updateProgress(Number(value)); },
  seek: value => getPlaybackCommands().seekSlider(Number(value)),
});
installSettingsCallbacks({normalization: enabled => {
  try {
    applyLoudnessNormalization(enabled);
  } finally {
    if (loudnessNormalizationToggle.checked) showLoudnessNormalizationDialog();
  }
}});

installSettingsCallbacks({audioMatch: enabled => applyAudioMatch(enabled)});
installSettingsCallbacks({closeToTray: enabled => applyCloseToTray(enabled)});
installSettingsCallbacks({lyricsColor: value => applyLyricsStyle({ ...readLyricsStyle(), color: value })});
installSettingsCallbacks({lyricsSize: value => applyLyricsStyle({ ...readLyricsStyle(), size: value })});
installSettingsCallbacks({lyricsFont: value => {
  // 选「自定义字体」直接弹出字体文件选择；选回其它字体则清掉字体文件。
  if (value === "lyrics-custom") { void chooseLyricsFont(); return; }
  applyLyricsStyle({ ...readLyricsStyle(), font: value, fontUrl: null }, true, true);
}});
installSettingsCallbacks({lyricsFontChoose: () => { void chooseLyricsFont(); }});
installSettingsCallbacks({lyricsAlign: value => applyLyricsStyle({ ...readLyricsStyle(), align: value === "left" ? "left" : "center" })});
installSettingsCallbacks({lyricsTransSize: value => applyLyricsStyle({ ...readLyricsStyle(), transSize: value })});

getPlaybackMedia().subscribe("timeupdate", () => {
  if (!getPlaybackDisplaySnapshot().isSeeking) {
    updateProgress();
    syncMediaSessionPosition();
  } else {
    getPlaybackDisplayActions().observeMedia(getPlaybackMedia().getObservation());
  }
});
getPlaybackMedia().subscribe("durationchange", () => {
  updateProgress();
  syncMediaSessionPosition();
});
getPlaybackMedia().subscribe("loadedmetadata", () => {
  updateProgress();
  syncMediaSessionPosition();
});
getPlaybackMedia().subscribe("play", () => {
  updatePlayPauseButton();
  syncMediaSessionPlaybackState("playing");
});
getPlaybackMedia().subscribe("pause", () => {
  updatePlayPauseButton();
  syncMediaSessionPlaybackState("paused");
});
getPlaybackMedia().subscribe("ended", () => {
  updatePlayPauseButton();
  syncMediaSessionPlaybackState("none");
});
getPlaybackMedia().subscribe("emptied", () => {
  getPlaybackDisplayActions().setSeeking(false);
  updateProgress(0);
  updatePlayPauseButton();
  syncMediaSessionPlaybackState("none");
});

initializeAccentColor();
initializeTrackColumnPreferences();
initializeShortcutSettings();
applyTheme(readSettingsPreference(THEME_KEY), false);
applyVolume(localStorage.getItem(VOLUME_KEY), false);
initializeLoudnessNormalization();
initializeAudioMatch();
initializeCloseToTray();
initializeDesktopLyrics();
updateProgress(0);
updatePlayPauseButton();
syncImmersiveTrack();
registerMediaSessionActionHandlers();
initializeTaskbarControls();
initializeGlobalShortcutControls();
void restoreBackground().finally(() => {
  try {
    const importResult = sessionStorage.getItem("bili-music-import-result");
    if (importResult) {
      sessionStorage.removeItem("bili-music-import-result");
      getSettingsActions().setNotice(importResult);
    }
  } catch {}
});
restoreStreamSource();
}

export { getPlaybackCommands, isLoudnessNormalizationEnabled, restorePlaylistScroll, setNormalizationGain, startAppearance };

export type { SettingsDom };
