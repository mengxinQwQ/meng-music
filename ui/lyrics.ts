// 桌面歌词窗口：显示当前歌词行、应用样式、解锁时支持拖动、记住窗口位置。
type LyricsStyle = {
  color: string;
  size: number;
  font: string;
  fontUrl?: string | null;
  align?: string;
  transSize?: number;
};
type LyricsPayload = { line: string; trans: string };

const POSITION_KEY = "bilibili-music.desktop-lyrics-position";
/// 歌词页脚本版本：用来确认窗口跑的是不是最新一轮代码。
const BUILD_TAG = "v64";
const lineElement = document.querySelector<HTMLElement>("#lyrics-line");
const transElement = document.querySelector<HTMLElement>("#lyrics-trans");
const shell = document.documentElement;
let locked = false;
let loadedFontUrl = "";
// 字体加载是异步的：用户在加载过程中换字体时，旧结果必须丢弃。
let fontGeneration = 0;

function toText(value: unknown): string {
  return typeof value === "string" ? value : "";
}

let currentFontFamily = "\"Microsoft YaHei\", \"PingFang SC\", sans-serif";
let currentFaceSource = "";
/// 字体当前尝试到哪一步：asset / proxy / data / preset。
let fontStage = "preset";

/// 用一段带 !important 的样式规则强制字体：不依赖元素引用，也不会被别的规则盖住。
function applyFontFamily(family: string): void {
  currentFontFamily = family;
  shell.style.setProperty("--lyrics-font", family);
  if (lineElement) lineElement.style.fontFamily = family;
  if (transElement) transElement.style.fontFamily = family;
  let style = document.querySelector<HTMLStyleElement>("#lyrics-font-rule");
  if (!style) {
    style = document.createElement("style");
    style.id = "lyrics-font-rule";
    document.head.append(style);
  }
  // 换字体时把选中的字体名原样塞进规则里；自定义字体带 @font-face。
  style.textContent = `${currentFaceSource}#lyrics-line,#lyrics-trans,#lyrics-shell{font-family:${family} !important;}`;
  try {
    localStorage.setItem("bilibili-music.lyrics-font-applied", JSON.stringify({ family, stage: fontStage, tag: BUILD_TAG, at: Date.now() }));
  } catch {
    // 记录失败不影响显示。
  }
}

function writeFontFace(source: string): void {
  currentFaceSource = `@font-face{font-family:"lyrics-custom";src:url("${source}");}`;
  applyFontFamily("\"lyrics-custom\", sans-serif");
}

async function fontLoads(): Promise<boolean> {
  if (typeof document.fonts?.load !== "function") return true;
  try {
    const faces = await document.fonts.load('16px "lyrics-custom"', "歌词");
    return faces.length > 0;
  } catch {
    return false;
  }
}

async function applyCustomFont(url: string): Promise<void> {
  // 空字符串表示「按路径加载」（状态恢复场景）：不能和初始的 "" 相等就直接退出。
  if (url && url === loadedFontUrl) return;
  loadedFontUrl = url || "custom";
  const generation = ++fontGeneration;
  // 1) asset 协议（同源、不受混合内容限制）；2) 本地代理地址；3) 最后才走 IPC 的 data URL。
  try {
    const path = await window.__TAURI__?.core?.invoke("get_lyrics_font_path", {});
    if (generation !== fontGeneration) return;
    if (typeof path === "string" && path) {
      const convert = window.__TAURI__?.core?.convertFileSrc;
      writeFontFace(typeof convert === "function" ? convert(path) : path);
      if (await fontLoads()) return;
    }
  } catch (error) {
    console.warn("asset font failed:", error);
  }
  if (generation !== fontGeneration) return;
  if (url) {
    fontStage = "proxy";
    writeFontFace(url);
    if (await fontLoads()) return;
  }
  if (generation !== fontGeneration) return;
  // 二进制字节 + Blob 地址：不依赖 asset 授权，也不做大字符串 IPC。
  try {
    fontStage = "blob";
    const bytes = await window.__TAURI__?.core?.invoke("get_lyrics_font_bytes", {});
    if (generation !== fontGeneration) return;
    if (bytes && Number((bytes as ArrayBuffer).byteLength) > 0) {
      const blobUrl = URL.createObjectURL(new Blob([bytes as ArrayBuffer], { type: "font/ttf" }));
      writeFontFace(blobUrl);
      if (await fontLoads()) return;
    }
  } catch (error) {
    console.warn("blob font failed:", error);
  }
  if (generation !== fontGeneration) return;
  try {
    fontStage = "data";
    const data = await window.__TAURI__?.core?.invoke("get_lyrics_font_data", {});
    if (generation !== fontGeneration) return;
    if (typeof data === "string" && data) {
      writeFontFace(data);
      if (await fontLoads()) return;
    }
  } catch (error) {
    console.warn("custom lyrics font unavailable:", error);
  }
  // 所有来源都加载失败：回退到可读字体，并把失败状态回报给设置面板。
  if (generation !== fontGeneration) return;
  fontStage = "failed";
  currentFaceSource = "";
  applyFontFamily("\"Microsoft YaHei\", sans-serif");
}

/// 窗口宽度跟着文字走：拖动时看到的范围就和歌词本身差不多大。
function applyFitScale(scale: number): void {
  shell.style.setProperty("--lyrics-scale", String(scale));
}

/// 可用宽度：优先用当前显示器宽度（留边），取不到时退回 1600。
async function availableWidth(): Promise<number> {
  const windowApi = window.__TAURI__?.window?.getCurrentWindow?.();
  try {
    const monitor = await windowApi?.currentMonitor?.();
    const factor = monitor?.scaleFactor || window.devicePixelRatio || 1;
    const physical = monitor?.size?.width ?? 0;
    if (physical > 0) return Math.max(320, Math.min(3840, physical / factor - 48));
  } catch {
    // 忽略：退回默认宽度。
  }
  return 1600;
}

function fitWindow(): void {
  const windowApi = window.__TAURI__?.window?.getCurrentWindow?.();
  if (!windowApi?.setSize) return;
  requestAnimationFrame(() => {
    void (async () => {
      // 先按 1.0 量一次，长句超出屏幕时缩小字体，保证整句仍在窗口里居中显示。
      applyFitScale(1);
      await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      const limit = await availableWidth();
      const scale = window.devicePixelRatio || 1;
      const textWidth = Math.max(lineElement?.scrollWidth ?? 0, transElement?.scrollWidth ?? 0);
      const textHeight = (lineElement?.offsetHeight ?? 0) + (transElement?.offsetHeight ?? 0);
      let fit = 1;
      if (textWidth > 0 && textWidth + 48 > limit) {
        fit = Math.max(0.55, (limit - 48) / textWidth);
        applyFitScale(fit);
        await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      }
      const width = Math.min(limit, Math.max(180, textWidth * fit + 48));
      const height = Math.min(260, Math.max(56, textHeight * fit + 20));
      const position = new window.__TAURI__.dpi.PhysicalSize(
        Math.round(width * scale),
        Math.round(height * scale),
      );
      void windowApi.setSize(position).catch(() => {});
    })();
  });
}

function applyStyle(value: unknown): void {
  if (!value || typeof value !== "object") return;
  const { color, size, font, fontUrl, align, transSize } = value as Partial<LyricsStyle>;
  if (typeof color === "string" && color) shell.style.setProperty("--lyrics-color", color);
  if (typeof size === "number" && Number.isFinite(size)) {
    shell.style.setProperty("--lyrics-size", `${Math.min(96, Math.max(14, size))}px`);
  }
  if (typeof transSize === "number" && Number.isFinite(transSize)) {
    shell.style.setProperty("--lyrics-trans-size", `${Math.min(48, Math.max(10, transSize))}px`);
  }
  const alignment = align === "left" ? "left" : "center";
  shell.style.setProperty("--lyrics-align", alignment);
  shell.style.setProperty("--lyrics-align-items", alignment === "left" ? "flex-start" : "center");
  if (typeof fontUrl === "string" && fontUrl) {
    applyCustomFont(fontUrl);
  } else if (font === "__custom__" || font === "lyrics-custom") {
    // 主窗口用专用标记表示「自定义字体」：这里自己去取字体文件路径并加载。
    fontGeneration += 1;
    loadedFontUrl = "";
    void applyCustomFont("");
  } else if (typeof font === "string" && font) {
    // 换回系统/预设字体时，作废还在路上的自定义字体加载结果，并清掉 @font-face。
    fontGeneration += 1;
    loadedFontUrl = "";
    currentFaceSource = "";
    applyFontFamily(font);
  }
  fitWindow();
}

function applyLine(payload: unknown): void {
  if (!payload || typeof payload !== "object") return;
  const { line, trans } = payload as Partial<LyricsPayload>;
  if (lineElement) lineElement.textContent = toText(line);
  if (transElement) transElement.textContent = toText(trans);
  fitWindow();
}

function applyLock(next: unknown): void {
  locked = next === true;
  document.body.classList.toggle("is-draggable", !locked);
}

function startDrag(event: PointerEvent): void {
  if (locked || event.button !== 0) return;
  const windowApi = window.__TAURI__?.window?.getCurrentWindow?.();
  if (!windowApi?.startDragging) return;
  void Promise.resolve(windowApi.startDragging()).catch(() => {});
}

function restorePosition(): void {
  const windowApi = window.__TAURI__?.window?.getCurrentWindow?.();
  if (!windowApi?.setPosition) return;
  let saved: { x: number; y: number } | null = null;
  try {
    const raw = localStorage.getItem(POSITION_KEY);
    saved = raw ? (JSON.parse(raw) as { x: number; y: number }) : null;
  } catch {
    saved = null;
  }
  if (saved && Number.isFinite(saved.x) && Number.isFinite(saved.y)) {
    void windowApi.setPosition(new window.__TAURI__.dpi.PhysicalPosition(saved.x, saved.y));
  }
  void windowApi.onMoved?.(event => {
    try {
      localStorage.setItem(POSITION_KEY, JSON.stringify({ x: event.payload.x, y: event.payload.y }));
    } catch {
      // 位置记忆失败不影响歌词显示。
    }
  });
}

function listen(): void {
  const eventApi = window.__TAURI__?.event;
  if (!eventApi?.listen) return;
  void eventApi.listen("desktop-lyrics-line", event => applyLine(event.payload));
  void eventApi.listen("desktop-lyrics-style", event => applyStyle(event.payload));
  void eventApi.listen("desktop-lyrics-lock", event => applyLock(event.payload));
}

applyStyle({ color: "#ffffff", size: 42, font: "Microsoft YaHei" });
document.addEventListener("pointerdown", startDrag);
listen();
restorePosition();
// 页面脚本晚于窗口创建，主动拉一次状态，避免首帧样式/歌词丢失。
void window.__TAURI__?.core?.invoke("desktop_lyrics_ready", {}).catch(() => {});
