// 运行期偏好（纯模块，供资料库动作、设置面板与控制器共用）：
// - 音频匹配开关，默认关闭；
// - 关闭窗口后是否继续在后台播放（托盘），默认关闭。
// 不读 DOM / localStorage（存储由 settings/appearance.ts 负责）。
let audioMatchEnabled = false;
let closeToTrayEnabled = false;
let desktopLyricsEnabled = false;
let lyricsLocked = false;
let lyricsStyle: { color: string; size: number; font: string; fontUrl?: string | null; align?: string; transSize?: number } = { color: "#ffffff", size: 42, font: "Microsoft YaHei", align: "center", transSize: 18 };

function setAudioMatchEnabled(value: boolean): void {
  audioMatchEnabled = value === true;
}

function isAudioMatchEnabled(): boolean {
  return audioMatchEnabled;
}

function setCloseToTrayEnabled(value: boolean): void {
  closeToTrayEnabled = value === true;
}

function isCloseToTrayEnabled(): boolean {
  return closeToTrayEnabled;
}

function setDesktopLyricsEnabled(value: boolean): void { desktopLyricsEnabled = value === true; }
function isDesktopLyricsEnabled(): boolean { return desktopLyricsEnabled; }
function setLyricsLocked(value: boolean): void { lyricsLocked = value === true; }
function isLyricsLocked(): boolean { return lyricsLocked; }
function setLyricsStyle(value: { color: string; size: number; font: string; fontUrl?: string | null; align?: string; transSize?: number }): void { lyricsStyle = { ...value }; }
function readLyricsStyle(): { color: string; size: number; font: string; fontUrl?: string | null; align?: string; transSize?: number } { return { ...lyricsStyle }; }

export { isAudioMatchEnabled, isCloseToTrayEnabled, isDesktopLyricsEnabled, isLyricsLocked, readLyricsStyle, setAudioMatchEnabled, setCloseToTrayEnabled, setDesktopLyricsEnabled, setLyricsLocked, setLyricsStyle };
