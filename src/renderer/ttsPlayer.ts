import type { SpeechSynthesisResult } from "../shared/types";

export interface LipSyncFrame {
  level: number;
  aa: number;
  oh: number;
  ee: number;
}

export interface TtsPlayerCallbacks {
  onAmplitude?: (level: number) => void;
  onLipSync?: (frame: LipSyncFrame) => void;
  onSpeakingChange?: (speaking: boolean) => void;
  onError?: (message: string) => void;
}

interface QueueItem {
  text: string;
  voiceOverride?: string;
  synthPromise: Promise<SpeechSynthesisResult>;
}

/**
 * AIRI-inspired low-latency Microsoft Edge Neural TTS player (Xiaoxiao Mainland default)
 * featuring parallel sentence prefetching (0ms inter-sentence gap) and 3-band formant
 * lip-sync metering (aa / oh / ee) for real-time virtual avatar animation.
 */
export class XiaoxiaoTtsPlayer {
  private callbacks: TtsPlayerCallbacks;
  private queue: QueueItem[] = [];
  private playing = false;
  private generation = 0;
  private etherealEnabled = true;

  private audioCtx: AudioContext | null = null;
  private wetGain: GainNode | null = null;
  private currentSource: AudioBufferSourceNode | null = null;
  private analyser: AnalyserNode | null = null;
  private ampRafId = 0;
  private impulseBuffer: AudioBuffer | null = null;
  // In-memory LRU-like cache (max 12 short replies) for 0ms wake greeting playback!
  private audioCache = new Map<string, SpeechSynthesisResult>();

  constructor(callbacks: TtsPlayerCallbacks = {}) {
    this.callbacks = callbacks;
  }

  setEtherealEffect(enabled: boolean): void {
    this.etherealEnabled = enabled;
    if (this.wetGain && this.audioCtx) {
      this.wetGain.gain.setTargetAtTime(
        enabled ? 0.14 : 0.0,
        this.audioCtx.currentTime,
        0.05
      );
    }
  }

  isPlaying(): boolean {
    return this.playing || this.queue.length > 0;
  }

  private ensureAudioContext(): AudioContext {
    if (!this.audioCtx || this.audioCtx.state === "closed") {
      const AudioCtx =
        window.AudioContext ||
        (window as unknown as { webkitAudioContext: typeof AudioContext })
          .webkitAudioContext;
      this.audioCtx = new AudioCtx();
      this.impulseBuffer = null;
      this.wetGain = null;
      this.analyser = null;
    }
    return this.audioCtx;
  }

  private getImpulse(ctx: AudioContext): AudioBuffer {
    if (this.impulseBuffer && this.impulseBuffer.sampleRate === ctx.sampleRate) {
      return this.impulseBuffer;
    }
    const duration = 0.9;
    const len = Math.floor(ctx.sampleRate * duration);
    const buf = ctx.createBuffer(2, len, ctx.sampleRate);
    for (let ch = 0; ch < 2; ch++) {
      const d = buf.getChannelData(ch);
      for (let i = 0; i < len; i++) {
        const t = i / len;
        const env = Math.min(1, i / (ctx.sampleRate * 0.02)) * Math.pow(1 - t, 2.9);
        d[i] = (Math.random() * 2 - 1) * env * 0.55;
      }
    }
    this.impulseBuffer = buf;
    return buf;
  }

  private async fetchWithCache(
    text: string,
    voiceOverride?: string,
    voiceStyleOverride?: string
  ): Promise<SpeechSynthesisResult> {
    const cacheKey = `${voiceOverride ?? "default"}::${voiceStyleOverride ?? "default"}::${text}`;
    const hit = this.audioCache.get(cacheKey);
    if (hit) return hit;
    const res = await window.tianji.synthesizeSpeech(text, voiceOverride, voiceStyleOverride);
    if (text.length <= 60 && res.audioBase64) {
      if (this.audioCache.size >= 12) {
        const oldest = this.audioCache.keys().next().value;
        if (oldest) this.audioCache.delete(oldest);
      }
      this.audioCache.set(cacheKey, res);
    }
    return res;
  }

  prewarm(text: string, voiceOverride?: string, voiceStyleOverride?: string): void {
    const cleaned = text.trim();
    if (!cleaned) return;
    void this.fetchWithCache(cleaned, voiceOverride, voiceStyleOverride).catch(() => {});
  }

  async enqueue(
    text: string,
    voiceOverride?: string,
    voiceStyleOverride?: string
  ): Promise<void> {
    const cleaned = text.trim();
    if (!cleaned) return;
    // Prefetch synthesis immediately (0ms cache hit for repeated greetings!)
    const synthPromise = this.fetchWithCache(cleaned, voiceOverride, voiceStyleOverride);
    this.queue.push({ text: cleaned, voiceOverride, synthPromise });
    if (!this.playing) {
      void this.drainQueue();
    }
  }

  stop(): void {
    this.generation += 1;
    this.queue = [];
    if (this.currentSource) {
      try {
        this.currentSource.stop();
      } catch {
        // Already stopped
      }
      this.currentSource = null;
    }
    if (this.ampRafId) {
      cancelAnimationFrame(this.ampRafId);
      this.ampRafId = 0;
    }
    this.callbacks.onLipSync?.({ level: 0, aa: 0, oh: 0, ee: 0 });
    if (this.playing) {
      this.playing = false;
      this.callbacks.onSpeakingChange?.(false);
    }
  }

  private startAmplitudeMeter(analyser: AnalyserNode): void {
    if (this.ampRafId) cancelAnimationFrame(this.ampRafId);
    const bins = new Uint8Array(analyser.frequencyBinCount);
    const tick = () => {
      if (!this.playing || !this.currentSource) return;
      analyser.getByteFrequencyData(bins);
      const n = bins.length;
      let total = 0;
      let low = 0; // oh / rounding (150–650 Hz)
      let mid = 0; // aa / open jaw (650–2200 Hz)
      let high = 0; // ee / brightness (2200–4500 Hz)
      const lowEnd = Math.max(2, Math.floor(n * 0.12));
      const midEnd = Math.max(lowEnd + 2, Math.floor(n * 0.36));
      const highEnd = Math.max(midEnd + 2, Math.floor(n * 0.68));
      for (let i = 0; i < n; i++) {
        const v = bins[i];
        total += v;
        if (i < lowEnd) low += v;
        else if (i < midEnd) mid += v;
        else if (i < highEnd) high += v;
      }
      const level = Math.min(1, (total / n / 255) * 3.1);
      const oh = Math.min(1, (low / lowEnd / 255) * 2.2);
      const aa = Math.min(1, (mid / (midEnd - lowEnd) / 255) * 2.5);
      const ee = Math.min(1, (high / (highEnd - midEnd) / 255) * 3.0);
      this.callbacks.onAmplitude?.(level);
      this.callbacks.onLipSync?.({ level, aa, oh, ee });
      this.ampRafId = requestAnimationFrame(tick);
    };
    this.ampRafId = requestAnimationFrame(tick);
  }

  private async drainQueue(): Promise<void> {
    const myGen = this.generation;
    this.playing = true;
    this.callbacks.onSpeakingChange?.(true);

    while (this.queue.length > 0 && myGen === this.generation) {
      const item = this.queue.shift()!;
      try {
        const res = await item.synthPromise;
        if (myGen !== this.generation) break;

        const binary = atob(res.audioBase64);
        const bytes = new Uint8Array(binary.length);
        for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);

        const ctx = this.ensureAudioContext();
        if (ctx.state === "suspended") {
          await ctx.resume();
        }
        const decoded = await ctx.decodeAudioData(bytes.buffer.slice(0));
        if (myGen !== this.generation) break;

        await new Promise<void>((resolve) => {
          const src = ctx.createBufferSource();
          src.buffer = decoded;

          const master = ctx.createGain();
          master.gain.value = 1.0;

          const analyser = ctx.createAnalyser();
          analyser.fftSize = 256;
          this.analyser = analyser;

          const dry = ctx.createGain();
          dry.gain.value = 0.96;

          const filter = ctx.createBiquadFilter();
          filter.type = "lowpass";
          filter.frequency.value = 3800;

          const convolver = ctx.createConvolver();
          convolver.buffer = this.getImpulse(ctx);

          const wet = ctx.createGain();
          wet.gain.value = this.etherealEnabled ? 0.14 : 0.0;
          this.wetGain = wet;

          src.connect(dry);
          dry.connect(master);

          src.connect(filter);
          filter.connect(convolver);
          convolver.connect(wet);
          wet.connect(master);

          master.connect(analyser);
          analyser.connect(ctx.destination);

          this.currentSource = src;
          this.startAmplitudeMeter(analyser);

          src.onended = () => {
            if (this.currentSource === src) {
              this.currentSource = null;
            }
            if (this.ampRafId) {
              cancelAnimationFrame(this.ampRafId);
              this.ampRafId = 0;
            }
            this.callbacks.onLipSync?.({ level: 0, aa: 0, oh: 0, ee: 0 });
            resolve();
          };

          src.start(0);
        });
      } catch (err) {
        if (myGen === this.generation) {
          this.callbacks.onError?.(
            err instanceof Error ? err.message : "Không phát được giọng Xiaoxiao."
          );
        }
      }
    }

    if (myGen === this.generation) {
      this.playing = false;
      this.callbacks.onLipSync?.({ level: 0, aa: 0, oh: 0, ee: 0 });
      this.callbacks.onSpeakingChange?.(false);
    }
  }

  destroy(): void {
    this.stop();
    if (this.audioCtx) {
      void this.audioCtx.close().catch(() => {});
      this.audioCtx = null;
    }
  }
}
