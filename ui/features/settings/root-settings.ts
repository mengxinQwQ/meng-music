
type SettingsCallbacks = {
  theme(value: string): void; accent(value: string): void;
  slider(kind: "blur" | "alpha" | "dim", value: string): void;
  chooseBackground(): void; resetBackground(): void;
  source(value: string): void; cache(): void; collection(kind: "order" | "limit", value: string): void;
  clearCache(): void; clearHistory(): void; exportData(): void; importData(mode?: "all" | "playlists"): void; purge(): void;
  shortcut(action: keyof CommandContract.ShortcutBindings): void; clearShortcut(action: keyof CommandContract.ShortcutBindings): void; normalization(enabled: boolean): void; audioMatch(enabled: boolean): void; closeToTray(enabled: boolean): void; lyricsColor(value: string): void; lyricsSize(value: number): void; lyricsFont(value: string): void; lyricsFontChoose(): void; lyricsAlign(value: string): void; lyricsTransSize(value: number): void; startupView(value: string): void; cacheCapacity(value: string): void; openCacheFolder(): void;
};
const settingsHandlers: Partial<SettingsCallbacks> = {};
const settingsCallbacks = Object.freeze<SettingsCallbacks>({
  theme: value => settingsHandlers.theme?.(value), accent: value => settingsHandlers.accent?.(value), slider: (kind, value) => settingsHandlers.slider?.(kind, value),
  chooseBackground: () => settingsHandlers.chooseBackground?.(), resetBackground: () => settingsHandlers.resetBackground?.(),
  source: value => settingsHandlers.source?.(value), cache: () => settingsHandlers.cache?.(), collection: (kind, value) => settingsHandlers.collection?.(kind, value), clearCache: () => settingsHandlers.clearCache?.(), clearHistory: () => settingsHandlers.clearHistory?.(),
  exportData: () => settingsHandlers.exportData?.(), importData: () => settingsHandlers.importData?.(), purge: () => settingsHandlers.purge?.(), shortcut: action => settingsHandlers.shortcut?.(action), clearShortcut: action => settingsHandlers.clearShortcut?.(action),
  normalization: enabled => settingsHandlers.normalization?.(enabled),
  audioMatch: enabled => settingsHandlers.audioMatch?.(enabled),
  closeToTray: enabled => settingsHandlers.closeToTray?.(enabled),
  lyricsColor: value => settingsHandlers.lyricsColor?.(value),
  lyricsSize: value => settingsHandlers.lyricsSize?.(value),
  lyricsFont: value => settingsHandlers.lyricsFont?.(value),
  lyricsFontChoose: () => settingsHandlers.lyricsFontChoose?.(),
  lyricsAlign: value => settingsHandlers.lyricsAlign?.(value),
  lyricsTransSize: value => settingsHandlers.lyricsTransSize?.(value),
  startupView: value => settingsHandlers.startupView?.(value), cacheCapacity: value => settingsHandlers.cacheCapacity?.(value), openCacheFolder: () => settingsHandlers.openCacheFolder?.(),
});
function installSettingsCallbacks(next: Partial<SettingsCallbacks>): void { Object.assign(settingsHandlers, next); }
let trackColumnInitialization = () => {};
function installTrackColumnInitialization(initialize: () => void): void { trackColumnInitialization = initialize; }
function initializeTrackColumnPreferences(): void { trackColumnInitialization(); }
export { installSettingsCallbacks, settingsCallbacks, installTrackColumnInitialization, initializeTrackColumnPreferences };
export type { SettingsCallbacks };
