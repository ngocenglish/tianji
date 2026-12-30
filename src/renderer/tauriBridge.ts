import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AudioInputDevice,
  ConfirmationRequest,
  HardwareProfile,
  HighlightPayload,
  LocalOllamaStatus,
  LocalSttResult,
  LocalSttStatus,
  MemoryOverview,
  OpenAITestResult,
  SafetyStatus,
  ScreenFrameResult,
  SpeechSynthesisResult,
  SttUtteranceEvent,
  TelemetrySummary,
  TextCommandFallbackResult,
  TianjiBridge,
  TianjiConfig,
  TianjiConfigUpdate,
  ToolExecutionResult,
  VadChunkResult,
  VoiceCatalogItem
} from "../shared/types";

function float32ToPcm16Base64(samples: Float32Array): string {
  const len = samples.length;
  const bytes = new Uint8Array(len * 2);
  const view = new DataView(bytes.buffer);
  for (let i = 0; i < len; i++) {
    const s = Math.max(-1, Math.min(1, samples[i]));
    view.setInt16(i * 2, s < 0 ? s * 0x8000 : s * 0x7fff, true);
  }
  // Chunked btoa to avoid call stack limits on longer commands
  let bin = "";
  const chunkSize = 0x8000;
  for (let i = 0; i < bytes.length; i += chunkSize) {
    bin += String.fromCharCode(...bytes.subarray(i, i + chunkSize));
  }
  return btoa(bin);
}

function subscribe<T>(eventName: string, callback: (payload: T) => void): () => void {
  let active = true;
  let unlisten: UnlistenFn | null = null;
  void listen<T>(eventName, (ev) => {
    if (active) callback(ev.payload);
  }).then((fn) => {
    if (active) {
      unlisten = fn;
    } else {
      fn();
    }
  });
  return () => {
    active = false;
    if (unlisten) unlisten();
  };
}

const bridge: TianjiBridge = {
  getConfig: () => invoke<TianjiConfig>("get_config"),
  saveConfig: (update: TianjiConfigUpdate) => invoke<TianjiConfig>("save_config_cmd", { update }),
  createLiveSession: () => invoke("create_live_session_cmd"),
  listVoices: () => invoke<VoiceCatalogItem[]>("list_voices"),
  synthesizeSpeech: (text: string, voiceOverride?: string) =>
    invoke<SpeechSynthesisResult>("synthesize_speech_cmd", {
      text,
      voiceOverride: voiceOverride ?? null
    }),
  sendTextCommandFallback: (text: string, includeScreen?: boolean) =>
    invoke<TextCommandFallbackResult>("send_text_turn_cmd", {
      text,
      includeScreen: includeScreen ?? false
    }),
  translateToVietnamese: (zhText: string) =>
    invoke<string>("translate_to_vietnamese_cmd", { zhText }),
  testOpenAIConnection: () => invoke<OpenAITestResult>("test_openai_connection_cmd"),
  testAnthropicConnection: () => invoke<OpenAITestResult>("test_anthropic_connection_cmd"),
  getHardwareProfile: () => invoke<HardwareProfile>("get_hardware_profile_cmd"),
  installUniversalStt: () => invoke<{ ok: boolean; message: string }>("install_universal_stt_cmd"),
  onSttInstallProgress: (callback: (msg: string) => void) =>
    subscribe<string>("stt:install-progress", callback),
  getLocalOllamaStatus: () => invoke<LocalOllamaStatus>("get_local_ollama_status_cmd"),
  testLocalOllamaConnection: () => invoke<OpenAITestResult>("test_local_ollama_connection_cmd"),
  getLocalSttStatus: () => invoke<LocalSttStatus>("get_local_stt_status_cmd"),
  pushAudioVadFrame: (samples: Float32Array, mode: "wake" | "command") =>
    invoke<VadChunkResult>("audio_vad_push_cmd", {
      pcm16Base64: float32ToPcm16Base64(samples),
      mode
    }),
  resetAudioVad: (mode: "wake" | "command") =>
    invoke<void>("audio_vad_reset_cmd", { mode }),
  listAudioInputs: () => invoke<AudioInputDevice[]>("list_audio_inputs_cmd"),
  startNativeAudio: (mode: "off" | "wake" | "command" | "ptt", deviceName?: string) =>
    invoke<void>("start_native_audio_cmd", { mode, deviceName: deviceName ?? null }),
  stopNativeAudio: () => invoke<void>("stop_native_audio_cmd"),
  setAudioMode: (mode: "off" | "wake" | "command" | "ptt") =>
    invoke<void>("set_audio_mode_cmd", { mode }),
  setTtsSpeaking: (speaking: boolean) =>
    invoke<void>("set_tts_speaking_cmd", { speaking }),
  duckMedia: () => invoke<boolean>("duck_media_cmd"),
  restoreMedia: (resume: boolean) => invoke<void>("restore_media_cmd", { resume }),
  onAudioAmplitude: (callback: (level: number) => void) =>
    subscribe<number>("audio:amplitude", callback),
  onSttUtterance: (callback: (ev: SttUtteranceEvent) => void) =>
    subscribe<SttUtteranceEvent>("stt:utterance", callback),
  transcribeLocalAudio: (
    samples: Float32Array,
    mode: "wake" | "command",
    wakePhrases: string[]
  ) =>
    invoke<LocalSttResult>("transcribe_local_audio_cmd", {
      pcm16Base64: float32ToPcm16Base64(samples),
      mode,
      wakePhrases
    }),
  getTelemetrySummary: () => invoke<TelemetrySummary>("get_telemetry_summary_cmd"),
  getMemoryOverview: () => invoke<MemoryOverview>("get_memory_overview_cmd"),
  launchDebugBrowser: () => invoke<{ ok: boolean; message: string }>("launch_debug_browser_cmd"),
  openExtensionFolder: () => invoke<{ ok: boolean; message: string }>("open_extension_folder_cmd"),
  resetChatHistory: () => invoke<void>("reset_chat_history_cmd"),
  captureScreenFrame: () => invoke<ScreenFrameResult>("capture_screen_frame_cmd"),
  executeTool: (name: string, args: Record<string, unknown>) =>
    invoke<ToolExecutionResult>("execute_tool_cmd", { name, args }),
  setIgnoreMouseEvents: (ignore: boolean) => {
    void invoke("set_ignore_mouse_events_cmd", { ignore });
  },
  respondConfirmation: (id: string, approved: boolean) => {
    void invoke("respond_confirmation_cmd", { id, approved });
  },
  resetSafety: () => invoke<SafetyStatus>("reset_safety_cmd"),
  tripKillSwitch: (reason: string) => invoke<SafetyStatus>("trip_kill_switch_cmd", { reason }),
  getScreenBounds: () =>
    invoke<{ x: number; y: number; width: number; height: number }>("get_screen_bounds_cmd"),
  hideOverlay: () => {
    void invoke("hide_overlay_cmd");
  },
  showOverlay: () => {
    void invoke("show_overlay_cmd");
  },
  quit: () => {
    void invoke("quit_app_cmd");
  },

  onHighlight: (callback: (payload: HighlightPayload) => void) =>
    subscribe<HighlightPayload>("overlay:highlight", callback),
  onConfirmRequest: (callback: (req: ConfirmationRequest) => void) =>
    subscribe<ConfirmationRequest>("overlay:confirm-request", callback),
  onToggleListen: (callback: () => void) => subscribe<unknown>("shortcut:toggle-listen", () => callback()),
  onSafetyKilled: (callback: (status: SafetyStatus) => void) =>
    subscribe<SafetyStatus>("safety:killed", callback),
  onOpenDrawer: (callback: () => void) => subscribe<unknown>("overlay:open-drawer", () => callback()),
  onBackgroundBoot: (callback: (isBackground: boolean) => void) =>
    subscribe<boolean>("app:background-boot", callback),
  onConfigUpdated: (callback: (cfg: TianjiConfig) => void) =>
    subscribe<TianjiConfig>("config:updated", callback),
  onAgentProgress: (callback: (status: string) => void) =>
    subscribe<string>("agent:progress", callback),
  onSpeechChunk: (callback: (sentence: string) => void) =>
    subscribe<string>("agent:speech-chunk", callback),
  onTelemetryUpdated: (callback: (summary: TelemetrySummary) => void) =>
    subscribe<TelemetrySummary>("telemetry:updated", callback)
};

// Expose global bridge for all renderer modules
window.tianji = bridge;

// Report physical pixel rects of interactive DOM zones to Rust for 30ms Win32 click-through hit-testing
function installInteractiveRectReporter(): void {
  const selectors = ["#orb-container", "#scroll-stage", "#confirm-modal"];
  let pendingRaf = 0;

  const pushRects = (): void => {
    pendingRaf = 0;
    const dpr = window.devicePixelRatio || 1;
    const rects: Array<{ x: number; y: number; w: number; h: number }> = [];
    for (const sel of selectors) {
      const el = document.querySelector(sel) as HTMLElement | null;
      if (!el || el.classList.contains("hidden")) continue;
      const r = el.getBoundingClientRect();
      if (r.width > 4 && r.height > 4) {
        // Add tiny 6px padding around interactive chrome for effortless clicking
        rects.push({
          x: Math.max(0, (r.left - 6) * dpr),
          y: Math.max(0, (r.top - 6) * dpr),
          w: (r.width + 12) * dpr,
          h: (r.height + 12) * dpr
        });
      }
    }
    void invoke("update_interactive_rects", { rects }).catch(() => {});
  };

  const schedule = (): void => {
    if (pendingRaf) return;
    pendingRaf = window.requestAnimationFrame(pushRects);
  };

  const start = (): void => {
    schedule();
    const ro = new ResizeObserver(schedule);
    const mo = new MutationObserver(schedule);
    for (const sel of selectors) {
      const el = document.querySelector(sel);
      if (el) {
        ro.observe(el);
        mo.observe(el, { attributes: true, attributeFilter: ["class", "style"] });
      }
    }
    window.addEventListener("resize", schedule);
    window.addEventListener("pointerup", schedule);
    window.setInterval(pushRects, 800);
  };

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", start, { once: true });
  } else {
    start();
  }
}

installInteractiveRectReporter();
