import { prepareAudioForStt, sanitizeSttTranscript } from "../shared/sttFilter";
import { DEFAULT_WAKE_PHRASES, matchWakePhrase } from "../shared/wakeMatcher";

export type WakeListenerStatus = "off" | "loading" | "listening" | "error";

export type WakeListenerMode = "wake" | "command";

export interface WakeDetectedEvent {
  phrase: string;
  transcript: string;
}

export interface WakeListenerCallbacks {
  onStatus: (status: WakeListenerStatus, detail?: string, progress?: number) => void;
  onWakeDetected: (event: WakeDetectedEvent) => void;
  onCommandHeard?: (transcript: string) => void;
  onBargeIn?: () => void;
  onAmplitude?: (level: number) => void;
}

const TARGET_SAMPLE_RATE = 16_000;
const PRE_ROLL_SAMPLES = Math.floor(TARGET_SAMPLE_RATE * 0.45); // 450ms
const MIN_SPEECH_SAMPLES = Math.floor(TARGET_SAMPLE_RATE * 0.32); // 320ms
const MAX_WAKE_SAMPLES = Math.floor(TARGET_SAMPLE_RATE * 3.0); // 3.0s
const MAX_COMMAND_SAMPLES = Math.floor(TARGET_SAMPLE_RATE * 11.0); // 11.0s
const WAKE_SILENCE_HANGOVER_MS = 380;
const COMMAND_SILENCE_HANGOVER_MS = 820;
const BARGE_IN_RMS = 0.085;
const BARGE_IN_HOLD_MS = 240;

function downsampleTo16k(input: Float32Array, inputRate: number): Float32Array {
  if (inputRate === TARGET_SAMPLE_RATE) {
    return new Float32Array(input);
  }
  const ratio = inputRate / TARGET_SAMPLE_RATE;
  const outLen = Math.max(1, Math.round(input.length / ratio));
  const out = new Float32Array(outLen);
  const lastIdx = input.length - 1;
  for (let i = 0; i < outLen; i++) {
    const pos = i * ratio;
    const idx = Math.floor(pos);
    const frac = pos - idx;
    const a = input[Math.min(lastIdx, idx)];
    const b = input[Math.min(lastIdx, idx + 1)];
    out[i] = a + (b - a) * frac;
  }
  return out;
}

function concatFloat32(chunks: Float32Array[]): Float32Array {
  let total = 0;
  for (const c of chunks) total += c.length;
  const merged = new Float32Array(total);
  let offset = 0;
  for (const c of chunks) {
    merged.set(c, offset);
    offset += c.length;
  }
  return merged;
}

export class WakeWordListener {
  private callbacks: WakeListenerCallbacks;
  private phrases: string[] = [...DEFAULT_WAKE_PHRASES];
  private mode: WakeListenerMode = "wake";
  private worker: Worker | null = null;
  private workerReady = false;
  private workerBusy = false;
  private useNativeStt = false;
  private sttChecked = false;
  private nextReqId = 1;
  private generation = 0;
  private active = false;
  private stream: MediaStream | null = null;
  private audioCtx: AudioContext | null = null;
  private processor: ScriptProcessorNode | null = null;
  private sourceNode: MediaStreamAudioSourceNode | null = null;

  // VAD state
  private noiseFloor = 0.008;
  private inSpeech = false;
  private speechSamples = 0;
  private lastVoiceMs = 0;
  private preRoll: Float32Array = new Float32Array(0);
  private speechChunks: Float32Array[] = [];
  private cooldownUntil = 0;
  private bargeInWatch = false;
  private bargeInStartMs = 0;

  constructor(callbacks: WakeListenerCallbacks) {
    this.callbacks = callbacks;
  }

  isRunning(): boolean {
    return this.active;
  }

  getMode(): WakeListenerMode {
    return this.mode;
  }

  setMode(mode: WakeListenerMode): void {
    this.mode = mode;
    this.generation += 1;
    this.resetVad();
  }

  setBargeInWatch(enabled: boolean): void {
    this.bargeInWatch = enabled;
    this.bargeInStartMs = 0;
    if (enabled) {
      this.resetVad();
    }
  }

  updatePhrases(phrases: string[]): void {
    this.phrases = phrases.length > 0 ? [...phrases] : [...DEFAULT_WAKE_PHRASES];
  }

  private ensureWorker(): Worker {
    if (this.worker) return this.worker;
    this.worker = new Worker(new URL("./wakeWorker.ts", import.meta.url), {
      type: "module"
    });
    this.worker.addEventListener("message", (ev: MessageEvent) => {
      const msg = ev.data as {
        type?: string;
        status?: "loading" | "ready" | "error";
        progress?: number;
        message?: string;
        id?: number;
        generation?: number;
        text?: string;
      };
      if (msg.type === "status") {
        if (msg.status === "loading") {
          this.workerReady = false;
          this.callbacks.onStatus("loading", msg.message, msg.progress);
        } else if (msg.status === "ready") {
          this.workerReady = true;
          if (this.active) {
            this.callbacks.onStatus("listening");
          }
        } else if (msg.status === "error") {
          this.workerReady = false;
          this.callbacks.onStatus("error", msg.message);
        }
      } else if (msg.type === "result") {
        this.workerBusy = false;
        if (typeof msg.generation === "number" && msg.generation !== this.generation) {
          return;
        }
        this.handleTranscribedText(msg.text ?? "");
      }
    });
    return this.worker;
  }

  private handleTranscribedText(rawText: string): void {
    if (!this.active || !rawText) return;
    const cleaned = sanitizeSttTranscript(rawText, this.mode);
    if (!cleaned) return;

    if (this.mode === "command") {
      this.callbacks.onCommandHeard?.(cleaned);
      return;
    }

    if (Date.now() < this.cooldownUntil) return;
    const match = matchWakePhrase(cleaned, this.phrases);
    if (match.matched && match.phrase) {
      this.cooldownUntil = Date.now() + 2500;
      this.pause();
      this.callbacks.onWakeDetected({
        phrase: match.phrase,
        transcript: cleaned
      });
    }
  }

  private async transcribeViaNative(audio: Float32Array, myGen: number): Promise<void> {
    this.workerBusy = true;
    try {
      const aligned = new Float32Array(audio);
      const res = await window.tianji.transcribeLocalAudio(
        aligned,
        this.mode,
        this.phrases
      );
      if (myGen !== this.generation || !this.active) return;
      this.handleTranscribedText(res.text);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      console.warn("[TianJi STT] Native transcription failed:", msg);
      if (myGen === this.generation && this.active) {
        this.callbacks.onStatus("error", `Lỗi STT cục bộ: ${msg}`);
      }
    } finally {
      this.workerBusy = false;
    }
  }

  async start(phrases: string[]): Promise<void> {
    this.updatePhrases(phrases);
    if (this.active) return;

    this.active = true;

    if (!this.sttChecked) {
      this.sttChecked = true;
      try {
        const status = await window.tianji.getLocalSttStatus();
        if (status.available) {
          this.useNativeStt = true;
          this.workerReady = true;
        }
      } catch {
        this.useNativeStt = false;
      }
    }

    if (!this.active) return;

    if (this.useNativeStt) {
      this.workerReady = true;
    } else {
      const worker = this.ensureWorker();
      if (!this.workerReady) {
        this.callbacks.onStatus("loading", "Đang khởi tạo bộ nghe offline...");
        worker.postMessage({ type: "init" });
      }
    }

    try {
      this.stream = await navigator.mediaDevices.getUserMedia({
        audio: {
          echoCancellation: true,
          noiseSuppression: true,
          autoGainControl: true
        }
      });
    } catch (err) {
      this.active = false;
      this.callbacks.onStatus(
        "error",
        err instanceof Error ? `Không mở được micro: ${err.message}` : "Không mở được micro."
      );
      return;
    }

    if (!this.active) {
      this.releaseAudio();
      return;
    }

    const AudioCtx =
      window.AudioContext ||
      (window as unknown as { webkitAudioContext: typeof AudioContext })
        .webkitAudioContext;
    this.audioCtx = new AudioCtx();
    this.sourceNode = this.audioCtx.createMediaStreamSource(this.stream);
    this.processor = this.audioCtx.createScriptProcessor(4096, 1, 1);

    this.resetVad();

    this.processor.onaudioprocess = (ev) => {
      if (!this.active) return;
      const input = ev.inputBuffer.getChannelData(0);
      const chunk = downsampleTo16k(input, ev.inputBuffer.sampleRate);

      let sumSq = 0;
      for (let i = 0; i < chunk.length; i++) sumSq += chunk[i] * chunk[i];
      const rms = Math.sqrt(sumSq / chunk.length);

      if (this.callbacks.onAmplitude) {
        this.callbacks.onAmplitude(Math.min(1, rms * 8));
      }

      const now = Date.now();
      if (this.bargeInWatch) {
        if (rms >= BARGE_IN_RMS) {
          if (this.bargeInStartMs === 0) {
            this.bargeInStartMs = now;
          } else if (now - this.bargeInStartMs >= BARGE_IN_HOLD_MS) {
            this.bargeInStartMs = 0;
            this.bargeInWatch = false;
            this.resetVad();
            this.callbacks.onBargeIn?.();
          }
        } else {
          this.bargeInStartMs = 0;
        }
        return;
      }

      const threshold = Math.max(0.014, this.noiseFloor * 2.4);

      if (!this.inSpeech) {
        // Slowly track ambient noise floor within safe bounds
        this.noiseFloor = Math.max(
          0.004,
          Math.min(0.06, this.noiseFloor * 0.94 + rms * 0.06)
        );

        // Maintain rolling pre-roll buffer
        const merged = new Float32Array(
          Math.min(PRE_ROLL_SAMPLES, this.preRoll.length + chunk.length)
        );
        const keepFromPrev = Math.max(0, merged.length - chunk.length);
        if (keepFromPrev > 0 && this.preRoll.length >= keepFromPrev) {
          merged.set(this.preRoll.subarray(this.preRoll.length - keepFromPrev), 0);
        }
        const chunkOffset = Math.max(0, chunk.length - merged.length);
        merged.set(chunk.subarray(chunkOffset), keepFromPrev);
        this.preRoll = merged;

        if (rms > threshold && now >= this.cooldownUntil) {
          this.inSpeech = true;
          this.speechChunks = [this.preRoll, chunk];
          this.speechSamples = this.preRoll.length + chunk.length;
          this.lastVoiceMs = now;
        }
      } else {
        this.speechChunks.push(chunk);
        this.speechSamples += chunk.length;
        if (rms > Math.max(0.011, threshold * 0.72)) {
          this.lastVoiceMs = now;
        }

        const silenceElapsed = now - this.lastVoiceMs;
        const maxSamples =
          this.mode === "command" ? MAX_COMMAND_SAMPLES : MAX_WAKE_SAMPLES;
        const hangoverMs =
          this.mode === "command"
            ? COMMAND_SILENCE_HANGOVER_MS
            : WAKE_SILENCE_HANGOVER_MS;
        const minSamples =
          this.mode === "command"
            ? Math.floor(TARGET_SAMPLE_RATE * 0.36)
            : MIN_SPEECH_SAMPLES;

        if (silenceElapsed >= hangoverMs || this.speechSamples >= maxSamples) {
          if (
            this.speechSamples >= minSamples &&
            this.workerReady &&
            !this.workerBusy &&
            (this.useNativeStt || this.worker)
          ) {
            const utterance = concatFloat32(this.speechChunks);
            const prepared = prepareAudioForStt(utterance, TARGET_SAMPLE_RATE);
            if (prepared.valid) {
              if (this.useNativeStt) {
                void this.transcribeViaNative(prepared.audio, this.generation);
              } else if (this.worker) {
                this.workerBusy = true;
                const id = this.nextReqId++;
                this.worker.postMessage(
                  {
                    type: "transcribe",
                    id,
                    generation: this.generation,
                    mode: this.mode,
                    audio: prepared.audio
                  },
                  [prepared.audio.buffer]
                );
              }
            }
          }
          this.resetVad();
        }
      }
    };

    // Route through zero-gain sink so onaudioprocess fires without echoing mic
    const silentGain = this.audioCtx.createGain();
    silentGain.gain.value = 0;
    this.sourceNode.connect(this.processor);
    this.processor.connect(silentGain);
    silentGain.connect(this.audioCtx.destination);

    if (this.workerReady) {
      this.callbacks.onStatus("listening");
    }
  }

  private resetVad(): void {
    this.inSpeech = false;
    this.speechSamples = 0;
    this.speechChunks = [];
  }

  pause(): void {
    this.active = false;
    this.generation += 1;
    this.resetVad();
    this.releaseAudio();
    this.callbacks.onStatus("off");
  }

  async resume(phrases?: string[]): Promise<void> {
    if (phrases) this.updatePhrases(phrases);
    if (!this.active) {
      await this.start(this.phrases);
    }
  }

  stop(): void {
    this.generation += 1;
    this.pause();
    if (this.worker) {
      this.worker.terminate();
      this.worker = null;
      this.workerReady = false;
      this.workerBusy = false;
    }
  }

  private releaseAudio(): void {
    if (this.processor) {
      this.processor.onaudioprocess = null;
      try {
        this.processor.disconnect();
      } catch {
        // Ignore
      }
      this.processor = null;
    }
    if (this.sourceNode) {
      try {
        this.sourceNode.disconnect();
      } catch {
        // Ignore
      }
      this.sourceNode = null;
    }
    if (this.audioCtx) {
      void this.audioCtx.close().catch(() => {});
      this.audioCtx = null;
    }
    if (this.stream) {
      for (const track of this.stream.getTracks()) {
        track.stop();
      }
      this.stream = null;
    }
  }
}
