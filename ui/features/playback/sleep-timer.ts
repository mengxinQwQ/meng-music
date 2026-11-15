// 定时关闭：倒计时到点暂停播放；也可选择「播完当前歌曲再暂停」。
let timer: number | null = null;
let pauseAfterTrack = false;
let statusListener: ((text: string) => void) | null = null;

function pausePlayback(): void {
  const audio = document.querySelector("#audio");
  if (audio instanceof HTMLAudioElement) audio.pause();
}

function report(text: string): void {
  statusListener?.(text);
}

function installSleepStatus(listener: (text: string) => void): void {
  statusListener = listener;
}

/** 播放核心在 ended 时先调用；返回 true 表示本次不要自动下一首。 */
function takePauseAfterTrack(): boolean {
  if (!pauseAfterTrack) return false;
  pauseAfterTrack = false;
  report("已按「播完当前歌曲暂停」暂停");
  return true;
}

function clearSleepTimer(): void {
  if (timer !== null) { window.clearTimeout(timer); timer = null; }
  pauseAfterTrack = false;
  report("");
}

function setSleepTimer(mode: "off" | "track" | number): void {
  clearSleepTimer();
  if (mode === "off") return;
  if (mode === "track") {
    pauseAfterTrack = true;
    report("播完当前歌曲后暂停");
    return;
  }
  const minutes = Math.max(1, Math.round(mode));
  timer = window.setTimeout(() => {
    timer = null;
    pausePlayback();
    report("定时关闭已到，已暂停播放");
  }, minutes * 60_000);
  report(`${minutes} 分钟后暂停播放`);
}
export { clearSleepTimer, installSleepStatus, setSleepTimer, takePauseAfterTrack };