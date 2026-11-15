// 音量均衡的 WebAudio 链路：audio → gain（可正可负）→ 限幅 → 输出。
// 只有浏览器支持 WebAudio 时才启用；否则调用方继续用音量（只能衰减）的旧方案。
type NormalizationGraph = { context: AudioContext; gain: GainNode; analyser: AnalyserNode };

let graph: NormalizationGraph | null = null;
let attempted = false;

function ensureNormalizationGraph(audio: HTMLAudioElement): NormalizationGraph | null {
  if (graph) return graph;
  if (attempted) return null;
  attempted = true;
  const constructor = (window as unknown as { AudioContext?: typeof AudioContext }).AudioContext;
  if (typeof constructor !== "function") return null;
  try {
    const context = new constructor();
    const source = context.createMediaElementSource(audio);
    const gain = context.createGain();
    const limiter = context.createDynamicsCompressor();
    // 只压峰值，不动动态：增益最多 +12dB 时不至于削波。
    limiter.threshold.value = -6;
    limiter.knee.value = 0;
    limiter.ratio.value = 20;
    limiter.attack.value = 0.003;
    limiter.release.value = 0.25;
    const analyser = context.createAnalyser();
    analyser.fftSize = 2048;
    source.connect(gain);
    gain.connect(limiter);
    limiter.connect(analyser);
    analyser.connect(context.destination);
    graph = { context, gain, analyser };
    return graph;
  } catch (error) {
    console.warn("音量均衡 WebAudio 不可用，回退到音量衰减：", error);
    return null;
  }
}

function isNormalizationGraphActive(): boolean {
  return graph !== null;
}

function resumeNormalizationGraph(): void {
  if (!graph) return;
  if (graph.context.state === "running") return;
  void graph.context.resume().catch(() => {});
}

/// 设置线性增益；smooth 为真时用 0.25s 的平滑，避免逐段切换时音量跳变。
function applyNormalizationGain(value: number, smooth = true): void {
  if (!graph) return;
  const target = Number.isFinite(value) ? Math.max(0, value) : 1;
  const now = graph.context.currentTime;
  if (smooth) {
    graph.gain.gain.setTargetAtTime(target, now, 0.25);
  } else {
    graph.gain.gain.setValueAtTime(target, now);
  }
}

export {
  applyNormalizationGain,
  ensureNormalizationGraph,
  isNormalizationGraphActive,
  resumeNormalizationGraph,
};
