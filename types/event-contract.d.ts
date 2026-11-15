// Rust: taskbar.rs::clicked_action; shortcut_config.rs::ShortcutBindings::entries.
// JS: mini-player-host.js::miniPlayerState; mini.js::bindControls.
interface MiniPlayerStatePayload {
  imageScheme?: "light" | "dark";
  title: string;
  uploader: string;
  thumbnailUrl: string;
  status: string;
  hasCurrent: boolean;
  canPrevious: boolean;
  canNext: boolean;
  isPlaying: boolean;
  isFavorited: boolean;
  theme: string;
  backgroundPath?: string | null;
  backgroundDim?: number;
  backgroundVersion?: number;
  backgroundVersion?: number;
  dynamicColors?: readonly string[];
  accent: { r: number; g: number; b: number };
  notice: string;
}

interface TauriAppEventMap {
  "taskbar-media-control": "previous" | "play_pause" | "next";
  "global-shortcut": "previous" | "play_pause" | "next" | "volume_up" | "volume_down";
  "mini-player-state": MiniPlayerStatePayload;
  "mini-player-command": { action: "previous" | "toggle_play" | "next" | "toggle_favorite" };
  // The event plugin receives Option<JsonValue> and emits None as JSON null.
  "mini-player-ready": null;
  // 桌面歌词窗口：主窗口把当前行、样式与锁定态推过去。
  "desktop-lyrics-line": { line: string; trans: string };
  "desktop-lyrics-style": { color: string; size: number; font: string; fontUrl?: string | null; align?: string; transSize?: number };
  "desktop-lyrics-lock": boolean;
  // 合并歌单（音频比对）的进度。
  "merge-progress": { done: number; total: number; duplicates: number };
}

// Third-party names must be added explicitly by declaration merging. Framework
// names have their own namespace; neither fallback accepts an app event name.
interface TauriExternalEventMap {}
type TauriExternalEventName = `tauri://${string}` | `plugin:${string}` | keyof TauriExternalEventMap;
type TauriAppEventArguments<K extends keyof TauriAppEventMap> = TauriAppEventMap[K] extends null
  ? [payload?: null]
  : [payload: TauriAppEventMap[K]];

interface TauriEventApi {
  listen<K extends keyof TauriAppEventMap>(event: K, handler: (event: TauriEvent<TauriAppEventMap[K]>) => void): Promise<() => void>;
  listen<T = unknown>(event: TauriExternalEventName, handler: (event: TauriEvent<T>) => void, options?: { target: { kind: "Window"; label: string } }): Promise<() => void>;
  emit<K extends keyof TauriAppEventMap>(event: K, ...payload: TauriAppEventArguments<K>): Promise<void>;
  emit(event: TauriExternalEventName, payload?: unknown): Promise<void>;
  emitTo<K extends keyof TauriAppEventMap>(target: string, event: K, ...payload: TauriAppEventArguments<K>): Promise<void>;
  emitTo(target: string, event: TauriExternalEventName, payload?: unknown): Promise<void>;
}
