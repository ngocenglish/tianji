import { sanitizeSttTranscript } from "../shared/sttFilter";
import { DEFAULT_WAKE_PHRASES, matchWakePhrase } from "../shared/wakeMatcher";

export type WakeListenerStatus = "off" | "loading" | "listening" | "error";
export type WakeListenerMode = "wake" | "command" | "ptt";

export interface WakeDetectedEvent {
  phrase: string;
  transcript: string;
  remainder?: string;
}

export interface WakeListenerCallbacks {
  onStatus: (status: WakeListenerStatus, detail?: string, progress?: number) => void;
  onWakeDetected: (event: WakeDetectedEvent) => void;
  onCommandHeard?: (transcript: string) => void;
  onBargeIn?: () => void;
  onAmplitude?: (level: number) => void;
}

/**
 * WakeWordListener v2.1 — backed by TianJi's native Rust WASAPI (`cpal`) continuous
 * ring-buffer audio engine (zero dropped frames, 400ms pre-roll, Biquad HP/LP,
 * pure-Rust RNNoise, Silero VAD v5, hard TTS echo guard, and offline Zipformer-VI STT).
 */
export class WakeWordListener {
  private callbacks: WakeListenerCallbacks;
  private phrases: string[] = [...DEFAULT_WAKE_PHRASES];
  private mode: WakeListenerMode = "wake";
  private micDeviceId = "";
  private active = false;
  private cooldownUntil = 0;
  private ipcChain: Promise<void> = Promise.resolve();
  private unsubAmp: (() => void) | null = null;
  private unsubUtt: (() => void) | null = null;

  private enqueueIpc(fn: () => Promise<void> | undefined): Promise<void> {
    const next = this.ipcChain.then(async () => {
      await fn();
    });
    this.ipcChain = next.catch(() => {});
    return next;
  }

  constructor(callbacks: WakeListenerCallbacks) {
    this.callbacks = callbacks;
  }

  isRunning(): boolean {
    return this.active;
  }

  getMode(): WakeListenerMode {
    return this.mode;
  }

  configureAudio(micDeviceId: string, _neuralAudioFilter: boolean): boolean {
    const micChanged = micDeviceId !== this.micDeviceId;
    this.micDeviceId = micDeviceId;
    return micChanged;
  }

  setMode(mode: WakeListenerMode): void {
    this.mode = mode;
    if (this.active) {
      void this.enqueueIpc(() => window.tianji.setAudioMode?.(mode));
    }
  }

  setTtsSpeaking(speaking: boolean): void {
    void window.tianji.setTtsSpeaking?.(speaking).catch(() => {});
  }

  setBargeInWatch(_enabled: boolean): void {
    // Hard TTS echo guard handles self-hearing natively in Rust;
    // users interrupt cleanly with Alt+Space or typing.
  }

  updatePhrases(phrases: string[]): void {
    this.phrases = phrases.length > 0 ? [...phrases] : [...DEFAULT_WAKE_PHRASES];
  }

  private ensureSubscriptions(): void {
    if (!this.unsubAmp && window.tianji.onAudioAmplitude) {
      this.unsubAmp = window.tianji.onAudioAmplitude((level) => {
        if (this.active) {
          this.callbacks.onAmplitude?.(level);
        }
      });
    }
    if (!this.unsubUtt && window.tianji.onSttUtterance) {
      this.unsubUtt = window.tianji.onSttUtterance((ev) => {
        if (!this.active || !ev.text) return;
        const effectiveMode = ev.mode === "wake" ? "wake" : "command";
        const cleaned = sanitizeSttTranscript(ev.text, effectiveMode);
        if (!cleaned) return;

        if (effectiveMode === "command") {
          this.callbacks.onCommandHeard?.(cleaned);
          return;
        }

        if (Date.now() < this.cooldownUntil) return;
        const match = matchWakePhrase(cleaned, this.phrases);
        if (match.matched && match.phrase) {
          this.cooldownUntil = Date.now() + 2500;
          this.setMode("wake");
          this.pause();
          this.callbacks.onWakeDetected({
            phrase: match.phrase,
            transcript: cleaned,
            remainder: match.remainder
          });
        }
      });
    }
  }

  async start(phrases: string[]): Promise<void> {
    this.updatePhrases(phrases);
    this.ensureSubscriptions();
    if (this.active) {
      await this.enqueueIpc(() => window.tianji.setAudioMode?.(this.mode)).catch(() => {});
      return;
    }

    this.active = true;
    try {
      const targetMode = this.mode;
      const targetMic = this.micDeviceId || undefined;
      await this.enqueueIpc(() => window.tianji.startNativeAudio?.(targetMode, targetMic));
      if (!this.active) return;
      this.callbacks.onStatus("listening");
    } catch (err) {
      this.active = false;
      const msg = err instanceof Error ? err.message : String(err);
      this.callbacks.onStatus("error", `Không mở được Micro WASAPI: ${msg}`);
    }
  }

  pause(): void {
    this.active = false;
    void this.enqueueIpc(() => window.tianji.setAudioMode?.("off"));
    this.callbacks.onStatus("off");
  }

  async resume(phrases?: string[]): Promise<void> {
    if (phrases) this.updatePhrases(phrases);
    await this.start(this.phrases);
  }

  stop(): void {
    this.active = false;
    void this.enqueueIpc(() => window.tianji.stopNativeAudio?.());
    if (this.unsubAmp) {
      this.unsubAmp();
      this.unsubAmp = null;
    }
    if (this.unsubUtt) {
      this.unsubUtt();
      this.unsubUtt = null;
    }
    this.callbacks.onStatus("off");
  }
}
