export interface TtsPlayerCallbacks {
  onAmplitude?: (level: number) => void;
  onSpeakingChange?: (speaking: boolean) => void;
  onError?: (message: string) => void;
}

interface QueueItem {
  text: string;
  voiceOverride?: string;
}

/**
 * Plays Microsoft Edge Neural TTS audio (Xiaoxiao Mainland default)
 * with optional ethereal Spirit-Hall reverb and real-time voice amplitude metering.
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
    const duration = 0.95;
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

  async enqueue(text: string, voiceOverride?: string): Promise<void> {
    const cleaned = text.trim();
    if (!cleaned) return;
    this.queue.push({ text: cleaned, voiceOverride });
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
      let sum = 0;
      for (let i = 0; i < bins.length; i++) sum += bins[i];
      const level = Math.min(1, (sum / bins.length / 255) * 3.1);
      this.callbacks.onAmplitude?.(level);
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
        const res = await window.tianji.synthesizeSpeech(
          item.text,
          item.voiceOverride
        );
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
