import type { GoogleGenAI, InteractionWebRTCTransport } from "@google/genai";
import type { AssistantState, VoiceStyle } from "../shared/types";

export interface TranscriptEntry {
  id: string;
  source: "user" | "model" | "system";
  text: string;
  final: boolean;
}

export interface LiveClientCallbacks {
  onStateChange: (state: AssistantState) => void;
  onTranscript: (entry: TranscriptEntry) => void;
  onAmplitude: (level: number) => void;
  onError: (message: string) => void;
  onVisionChange: (active: boolean) => void;
  onActionPulse: () => void;
  onActivity?: () => void;
  onModelSentenceReady?: (text: string) => void;
  onInterrupted?: () => void;
}

interface LiveWireEvent {
  event_type?: string;
  transcript_id?: string;
  source?: string;
  transcription_type?: string;
  text?: string;
  status?: string;
  call_id?: string;
  name?: string;
  arguments?: Record<string, unknown>;
  error?: { message?: string; code?: string };
}

type LiveSessionHandle = Awaited<
  ReturnType<GoogleGenAI["interactions"]["connect"]>
>;

export class TianjiLiveClient {
  private callbacks: LiveClientCallbacks;
  private audioElement: HTMLAudioElement;
  private session: LiveSessionHandle | null = null;
  private transport: InteractionWebRTCTransport | null = null;
  private mediaStream: MediaStream | null = null;
  private clientAi: GoogleGenAI | null = null;
  private interactionId: string | null = null;
  private running = false;
  private muted = false;
  private visionTimer: number | null = null;
  private lastFrameHash = "";
  private audioCtx: AudioContext | null = null;
  private micAnalyser: AnalyserNode | null = null;
  private ampRafId = 0;
  private playbackAudioCtx: AudioContext | null = null;
  private wetGainNode: GainNode | null = null;
  private etherealEnabled = true;
  private attachedStreamId: string | null = null;
  private onAudioPlayHandler: (() => void) | null = null;
  private suppressRemoteAudio = false;
  private modelTranscriptBuffers = new Map<string, string>();
  private spokenTranscriptIds = new Set<string>();

  constructor(audioElement: HTMLAudioElement, callbacks: LiveClientCallbacks) {
    this.audioElement = audioElement;
    this.callbacks = callbacks;
  }

  isConnected(): boolean {
    return this.running && this.session !== null;
  }

  isMuted(): boolean {
    return this.muted;
  }

  isVisionActive(): boolean {
    return this.visionTimer !== null;
  }

  setEtherealVoiceEffect(enabled: boolean): void {
    this.etherealEnabled = enabled;
    if (this.wetGainNode && this.playbackAudioCtx) {
      this.wetGainNode.gain.setTargetAtTime(
        enabled ? 0.16 : 0.0,
        this.playbackAudioCtx.currentTime,
        0.06
      );
    }
  }

  private createSpiritHallImpulse(ctx: AudioContext, durationSec = 1.1): AudioBuffer {
    const length = Math.floor(ctx.sampleRate * durationSec);
    const impulse = ctx.createBuffer(2, length, ctx.sampleRate);
    for (let ch = 0; ch < 2; ch++) {
      const data = impulse.getChannelData(ch);
      for (let i = 0; i < length; i++) {
        const t = i / length;
        // Smooth early attack + ancient jade temple decay envelope
        const env = Math.min(1, i / (ctx.sampleRate * 0.02)) * Math.pow(1 - t, 2.8);
        data[i] = (Math.random() * 2 - 1) * env * 0.65;
      }
    }
    return impulse;
  }

  private async tryAttachSpiritHallEffect(): Promise<void> {
    if (this.suppressRemoteAudio) {
      this.audioElement.muted = true;
      return;
    }
    const stream =
      (this.audioElement.srcObject as MediaStream | null) ??
      ((this.transport?.remoteMediaStream as unknown as MediaStream | undefined) ?? null);
    if (!stream || stream.getAudioTracks().length === 0) return;
    if (this.attachedStreamId === stream.id && this.playbackAudioCtx) return;

    try {
      const AudioCtx =
        window.AudioContext ||
        (window as unknown as { webkitAudioContext: typeof AudioContext })
          .webkitAudioContext;
      if (!AudioCtx) return;

      if (this.playbackAudioCtx) {
        await this.playbackAudioCtx.close().catch(() => {});
        this.playbackAudioCtx = null;
        this.wetGainNode = null;
      }

      const ctx = new AudioCtx();
      const source = ctx.createMediaStreamSource(stream);
      const dryGain = ctx.createGain();
      dryGain.gain.value = 0.96;

      const filter = ctx.createBiquadFilter();
      filter.type = "lowpass";
      filter.frequency.value = 3600;
      filter.Q.value = 0.6;

      const convolver = ctx.createConvolver();
      convolver.buffer = this.createSpiritHallImpulse(ctx, 1.1);

      const wetGain = ctx.createGain();
      wetGain.gain.value = this.etherealEnabled ? 0.16 : 0.0;

      source.connect(dryGain);
      dryGain.connect(ctx.destination);

      source.connect(filter);
      filter.connect(convolver);
      convolver.connect(wetGain);
      wetGain.connect(ctx.destination);

      if (ctx.state === "suspended") {
        await ctx.resume();
      }

      if (ctx.state === "running") {
        this.playbackAudioCtx = ctx;
        this.wetGainNode = wetGain;
        this.attachedStreamId = stream.id;
        // Safety: only mute raw <audio> once Web Audio graph is live & running
        this.audioElement.muted = true;
      } else {
        await ctx.close().catch(() => {});
        this.audioElement.muted = false;
      }
    } catch {
      // Never lose audio playback if DSP fails
      this.audioElement.muted = false;
    }
  }

  async connect(
    visionIntervalMs = 1500,
    etherealVoiceEffect = true,
    suppressRemoteAudio = false
  ): Promise<void> {
    if (this.running) return;
    this.etherealEnabled = etherealVoiceEffect;
    this.suppressRemoteAudio = suppressRemoteAudio;
    this.modelTranscriptBuffers.clear();
    this.spokenTranscriptIds.clear();
    this.callbacks.onStateChange("connecting");

    try {
      const creds = await window.tianji.createLiveSession();
      this.interactionId = creds.interactionId;

      this.mediaStream = await navigator.mediaDevices.getUserMedia({
        audio: {
          echoCancellation: true,
          noiseSuppression: true,
          autoGainControl: true
        }
      });

      this.setupAmplitudeMeter(this.mediaStream);

      const { GoogleGenAI, InteractionWebRTCTransport } = await import("@google/genai");

      this.clientAi = new GoogleGenAI({
        apiKey: creds.authToken,
        apiVersion: "v1beta"
      });

      this.transport = new InteractionWebRTCTransport({
        mediaStream: this.mediaStream,
        audioElement: this.audioElement
      });

      this.session = await this.clientAi.interactions.connect(
        this.interactionId,
        {
          transport: this.transport,
          api_version: "v1beta"
        },
        { timeout_ms: 30_000 }
      );

      this.audioElement.muted = this.suppressRemoteAudio;
      if (!this.suppressRemoteAudio) {
        this.onAudioPlayHandler = () => {
          void this.tryAttachSpiritHallEffect();
        };
        this.audioElement.addEventListener("loadedmetadata", this.onAudioPlayHandler);
        this.audioElement.addEventListener("play", this.onAudioPlayHandler);
      }

      this.running = true;
      this.muted = false;
      this.callbacks.onStateChange("listening");
      this.callbacks.onTranscript({
        id: `sys-${Date.now()}`,
        source: "system",
        text: "Thiên Cơ đã khai mở thần thức (Gemini Live WebRTC).",
        final: true
      });

      void this.consumeEvents(visionIntervalMs);
    } catch (err) {
      await this.cleanup();
      const message =
        err instanceof Error ? err.message : "Không thể kết nối Gemini Live API.";
      this.callbacks.onError(message);
      this.callbacks.onStateChange("error");
      throw err;
    }
  }

  private setupAmplitudeMeter(stream: MediaStream): void {
    try {
      const AudioCtx =
        window.AudioContext ||
        (window as unknown as { webkitAudioContext: typeof AudioContext })
          .webkitAudioContext;
      if (!AudioCtx) return;
      this.audioCtx = new AudioCtx();
      const src = this.audioCtx.createMediaStreamSource(stream);
      this.micAnalyser = this.audioCtx.createAnalyser();
      this.micAnalyser.fftSize = 256;
      src.connect(this.micAnalyser);

      const data = new Uint8Array(this.micAnalyser.frequencyBinCount);
      const tick = () => {
        if (!this.micAnalyser) return;
        this.micAnalyser.getByteFrequencyData(data);
        let sum = 0;
        for (let i = 0; i < data.length; i++) sum += data[i];
        const avg = sum / data.length / 255;
        this.callbacks.onAmplitude(Math.min(1, avg * 2.8));
        this.ampRafId = requestAnimationFrame(tick);
      };
      this.ampRafId = requestAnimationFrame(tick);
    } catch {
      // Optional meter
    }
  }

  private async consumeEvents(visionIntervalMs: number): Promise<void> {
    while (this.running && this.session) {
      try {
        let shouldReconnect = false;
        for await (const raw of this.session.receive()) {
          if (!this.running) break;
          const ev = raw as unknown as LiveWireEvent;

          switch (ev.event_type) {
            case "interaction.requires_reconnection":
              shouldReconnect = true;
              break;
            case "output.transcript.start":
            case "output.transcript.delta":
            case "output.transcript.stop": {
              const source = ev.source === "user" ? "user" : "model";
              const tid = ev.transcript_id || `${source}-latest`;
              if (ev.text) {
                this.callbacks.onActivity?.();
                this.callbacks.onTranscript({
                  id: `${source}:${tid}`,
                  source,
                  text: ev.text,
                  final: ev.transcription_type === "final" || ev.event_type === "output.transcript.stop"
                });
                if (source === "model" && this.suppressRemoteAudio) {
                  this.modelTranscriptBuffers.set(tid, ev.text);
                }
              }
              if (
                source === "model" &&
                this.suppressRemoteAudio &&
                (ev.transcription_type === "final" ||
                  ev.event_type === "output.transcript.stop") &&
                !this.spokenTranscriptIds.has(tid)
              ) {
                const finalText = (this.modelTranscriptBuffers.get(tid) ?? ev.text ?? "").trim();
                if (finalText) {
                  this.spokenTranscriptIds.add(tid);
                  this.callbacks.onModelSentenceReady?.(finalText);
                }
              }
              break;
            }
            case "output.interrupted":
              this.callbacks.onActivity?.();
              this.callbacks.onInterrupted?.();
              this.callbacks.onStateChange("listening");
              break;
            case "interaction.status_update":
              if (ev.status === "in_progress") {
                this.callbacks.onActivity?.();
                this.callbacks.onStateChange("speaking");
              } else if (ev.status === "requires_action") {
                this.callbacks.onActivity?.();
                this.callbacks.onStateChange("acting");
              } else if (ev.status === "idle") {
                this.callbacks.onStateChange("listening");
              } else if (ev.status === "failed") {
                this.callbacks.onError("Phiên đàm đạo gặp sự cố.");
                this.callbacks.onStateChange("error");
              }
              break;
            case "function_call":
              await this.handleFunctionCall(ev);
              break;
            case "error":
              this.callbacks.onError(
                ev.error?.message || ev.error?.code || "Lỗi từ Gemini Live API."
              );
              break;
            default:
              break;
          }
        }

        if (shouldReconnect && this.running && this.clientAi && this.interactionId && this.transport) {
          this.session.detach();
          this.session = await this.clientAi.interactions.connect(
            this.interactionId,
            { transport: this.transport, api_version: "v1beta" },
            { timeout_ms: 30_000 }
          );
          if (this.visionTimer !== null) {
            this.stopScreenVision();
            this.startScreenVision(visionIntervalMs);
          }
          continue;
        }
        break;
      } catch (err) {
        if (!this.running) break;
        const message =
          err instanceof Error ? err.message : "Mất kết nối phiên Live.";
        this.callbacks.onError(message);
        this.callbacks.onStateChange("error");
        break;
      }
    }

    if (this.running) {
      await this.disconnect();
    }
  }

  private async handleFunctionCall(ev: LiveWireEvent): Promise<void> {
    if (!this.session || !ev.call_id || !ev.name) return;
    this.callbacks.onStateChange("acting");
    this.callbacks.onActionPulse();

    const args =
      ev.arguments && typeof ev.arguments === "object" ? ev.arguments : {};

    const res = await window.tianji.executeTool(ev.name, args);

    if (res.screenFrameBase64 && this.session) {
      try {
        await this.session.send({
          event_type: "input.video.append",
          data: res.screenFrameBase64,
          mime_type: "image/jpeg"
        });
      } catch {
        // Ignore frame append error if channel busy
      }
    }

    try {
      await this.session.send({
        event_type: "function_result",
        call_id: ev.call_id,
        name: ev.name,
        is_error: !res.ok,
        result: res.ok ? (res.data ?? { ok: true }) : { error: res.error ?? "failed" }
      });
    } catch {
      // Ignore if session closed mid-tool
    }

    if (this.running) {
      this.callbacks.onStateChange("listening");
    }
  }

  toggleMicMute(): boolean {
    this.muted = !this.muted;
    if (this.transport) {
      this.transport.setAudioEnabled(!this.muted);
    } else if (this.mediaStream) {
      for (const track of this.mediaStream.getAudioTracks()) {
        track.enabled = !this.muted;
      }
    }
    return this.muted;
  }

  startScreenVision(intervalMs = 1500): void {
    if (!this.running || this.visionTimer !== null) return;
    const baseInterval = Math.max(800, Math.min(5000, intervalMs));
    this.lastFrameHash = "";
    let inFlight = false;
    let staticStreak = 0;

    const scheduleNext = () => {
      if (!this.running || this.visionTimer === null) return;
      const nextDelay =
        staticStreak >= 3 ? Math.min(4000, Math.round(baseInterval * 1.8)) : baseInterval;
      this.visionTimer = window.setTimeout(() => {
        void pushFrame();
      }, nextDelay);
    };

    const pushFrame = async () => {
      if (!this.running || !this.session) return;
      if (inFlight) {
        scheduleNext();
        return;
      }
      inFlight = true;
      try {
        const frame = await window.tianji.captureScreenFrame(44_000);
        if (frame.hash !== this.lastFrameHash) {
          this.lastFrameHash = frame.hash;
          staticStreak = 0;
          await this.session.send({
            event_type: "input.video.append",
            data: frame.base64,
            mime_type: "image/jpeg"
          });
        } else {
          staticStreak = Math.min(staticStreak + 1, 10);
        }
      } catch {
        // Skip transient capture errors
      } finally {
        inFlight = false;
        scheduleNext();
      }
    };

    this.visionTimer = window.setTimeout(() => {
      void pushFrame();
    }, 50);
    this.callbacks.onVisionChange(true);
  }

  stopScreenVision(): void {
    if (this.visionTimer !== null) {
      window.clearTimeout(this.visionTimer);
      this.visionTimer = null;
    }
    this.callbacks.onVisionChange(false);
  }

  toggleScreenVision(intervalMs = 1500): boolean {
    if (this.visionTimer !== null) {
      this.stopScreenVision();
      return false;
    }
    this.startScreenVision(intervalMs);
    return true;
  }

  async sendWakeGreeting(
    greetingText: string,
    heardPhrase?: string,
    voiceStyle: VoiceStyle = "guofeng_vi",
    isFirstWake = true
  ): Promise<void> {
    if (!this.session) return;
    const cleanGreeting = greetingText.trim();
    if (!cleanGreeting) return;
    this.callbacks.onActivity?.();

    let prompt: string;
    if (!isFirstWake) {
      if (voiceStyle === "guofeng_zh") {
        prompt = `主人再次呼唤了唤醒词“${heardPhrase ?? "天机"}”。请只用极简短的古风中文回答两个字：“我在。”，不要重复“请主人吩咐”。`;
      } else {
        prompt = `Chủ nhân vừa gọi lại khẩu lệnh "${heardPhrase ?? "đánh thức"}". Hãy đáp ngắn gọn ĐÚNG 2 chữ "Có tôi." bằng giọng nữ tự nhiên, tuyệt đối KHÔNG lặp lại "xin chủ nhân phân phó".`;
      }
    } else if (voiceStyle === "guofeng_zh") {
      prompt = `主人刚刚呼唤了唤醒词“${heardPhrase ?? "天机"}”。请立刻用古风中文庄重回答：“天机系统已就绪，请主人吩咐。”`;
    } else if (voiceStyle === "guofeng_bilingual") {
      prompt = `Chủ nhân vừa gọi khẩu lệnh "${heardPhrase ?? "đánh thức"}". Hãy đáp ngay bằng giọng cổ phong Trung–Việt: mở đầu bằng "天机在此 — " rồi nối ngay câu "${cleanGreeting}".`;
    } else {
      prompt = heardPhrase
        ? `Chủ nhân vừa gọi khẩu lệnh "${heardPhrase}". Hãy đáp ngay bằng giọng nói ngữ điệu cổ trang Trung Quốc đúng câu: "${cleanGreeting}"`
        : `Phiên đàm đạo vừa được đánh thức. Hãy đáp ngay bằng giọng nói ngữ điệu cổ trang Trung Quốc đúng câu: "${cleanGreeting}"`;
    }

    await this.session.send({
      event_type: "input",
      content: [{ type: "text", text: prompt }],
      mode: "immediate"
    });
  }

  async sendTextImmediate(text: string): Promise<void> {
    const cleaned = text.trim();
    if (!cleaned || !this.session) return;
    this.callbacks.onActivity?.();

    this.callbacks.onTranscript({
      id: `user-txt-${Date.now()}`,
      source: "user",
      text: cleaned,
      final: true
    });

    await this.session.send({
      event_type: "input",
      content: [{ type: "text", text: cleaned }],
      mode: "immediate"
    });
  }

  async disconnect(): Promise<void> {
    this.running = false;
    this.stopScreenVision();
    const s = this.session;
    this.session = null;
    if (s) {
      try {
        await s.complete();
      } catch {
        try {
          s.detach();
        } catch {
          // Ignore close error
        }
      }
    }
    await this.cleanup();
    this.callbacks.onStateChange("dormant");
  }

  private async cleanup(): Promise<void> {
    if (this.ampRafId) {
      cancelAnimationFrame(this.ampRafId);
      this.ampRafId = 0;
    }
    this.micAnalyser = null;
    if (this.audioCtx) {
      try {
        await this.audioCtx.close();
      } catch {
        // Ignore
      }
      this.audioCtx = null;
    }
    if (this.onAudioPlayHandler) {
      this.audioElement.removeEventListener("loadedmetadata", this.onAudioPlayHandler);
      this.audioElement.removeEventListener("play", this.onAudioPlayHandler);
      this.onAudioPlayHandler = null;
    }
    this.audioElement.muted = false;
    this.attachedStreamId = null;
    this.wetGainNode = null;
    if (this.playbackAudioCtx) {
      try {
        await this.playbackAudioCtx.close();
      } catch {
        // Ignore
      }
      this.playbackAudioCtx = null;
    }
    if (this.mediaStream) {
      for (const track of this.mediaStream.getTracks()) {
        track.stop();
      }
      this.mediaStream = null;
    }
    this.transport = null;
    this.clientAi = null;
    this.interactionId = null;
  }
}
