import { contextBridge, ipcRenderer } from "electron";
import type {
  ConfirmationRequest,
  HighlightPayload,
  SafetyStatus,
  TelemetrySummary,
  TianjiBridge,
  TianjiConfig,
  TianjiConfigUpdate
} from "../shared/types";

const bridge: TianjiBridge = {
  getConfig: () => ipcRenderer.invoke("config:get"),
  saveConfig: (update: TianjiConfigUpdate) => ipcRenderer.invoke("config:save", update),
  createLiveSession: () => ipcRenderer.invoke("gemini:create-session"),
  listVoices: () => ipcRenderer.invoke("gemini:list-voices"),
  synthesizeSpeech: (text: string, voiceOverride?: string) =>
    ipcRenderer.invoke("tts:synthesize", text, voiceOverride),
  sendTextCommandFallback: (text: string, includeScreen?: boolean) =>
    ipcRenderer.invoke("gemini:text-turn", text, includeScreen),
  translateToVietnamese: (zhText: string) =>
    ipcRenderer.invoke("gemini:translate-vi", zhText),
  testOpenAIConnection: () => ipcRenderer.invoke("openai:test-connection"),
  getLocalOllamaStatus: () => ipcRenderer.invoke("local-ollama:status"),
  testLocalOllamaConnection: () => ipcRenderer.invoke("local-ollama:test"),
  getLocalSttStatus: () => ipcRenderer.invoke("stt:status"),
  transcribeLocalAudio: (
    samples: Float32Array,
    mode: "wake" | "command",
    wakePhrases: string[]
  ) => ipcRenderer.invoke("stt:transcribe", samples, mode, wakePhrases),
  getTelemetrySummary: () => ipcRenderer.invoke("telemetry:get"),
  getMemoryOverview: () => ipcRenderer.invoke("memory:overview"),
  launchDebugBrowser: () => ipcRenderer.invoke("browser:launch-debug"),
  resetChatHistory: () => ipcRenderer.invoke("chat:reset-history"),
  captureScreenFrame: (maxBytes?: number) =>
    ipcRenderer.invoke("screen:capture-frame", maxBytes),
  executeTool: (name: string, args: Record<string, unknown>) =>
    ipcRenderer.invoke("tool:execute", name, args),
  setIgnoreMouseEvents: (ignore: boolean) =>
    ipcRenderer.send("overlay:set-ignore-mouse", ignore),
  respondConfirmation: (id: string, approved: boolean) =>
    ipcRenderer.send("confirm:respond", id, approved),
  resetSafety: () => ipcRenderer.invoke("safety:reset"),
  tripKillSwitch: (reason: string) => ipcRenderer.invoke("safety:kill", reason),
  getScreenBounds: () => ipcRenderer.invoke("screen:get-bounds"),
  hideOverlay: () => ipcRenderer.send("overlay:hide"),
  showOverlay: () => ipcRenderer.send("overlay:show"),
  quit: () => ipcRenderer.send("app:quit"),

  onHighlight: (callback: (payload: HighlightPayload) => void) => {
    const handler = (_ev: Electron.IpcRendererEvent, payload: HighlightPayload) =>
      callback(payload);
    ipcRenderer.on("overlay:highlight", handler);
    return () => ipcRenderer.removeListener("overlay:highlight", handler);
  },

  onConfirmRequest: (callback: (req: ConfirmationRequest) => void) => {
    const handler = (_ev: Electron.IpcRendererEvent, req: ConfirmationRequest) =>
      callback(req);
    ipcRenderer.on("overlay:confirm-request", handler);
    return () => ipcRenderer.removeListener("overlay:confirm-request", handler);
  },

  onToggleListen: (callback: () => void) => {
    const handler = () => callback();
    ipcRenderer.on("shortcut:toggle-listen", handler);
    return () => ipcRenderer.removeListener("shortcut:toggle-listen", handler);
  },

  onSafetyKilled: (callback: (status: SafetyStatus) => void) => {
    const handler = (_ev: Electron.IpcRendererEvent, status: SafetyStatus) =>
      callback(status);
    ipcRenderer.on("safety:killed", handler);
    return () => ipcRenderer.removeListener("safety:killed", handler);
  },

  onOpenDrawer: (callback: () => void) => {
    const handler = () => callback();
    ipcRenderer.on("overlay:open-drawer", handler);
    return () => ipcRenderer.removeListener("overlay:open-drawer", handler);
  },

  onBackgroundBoot: (callback: (isBackground: boolean) => void) => {
    const handler = (_ev: Electron.IpcRendererEvent, isBackground: boolean) =>
      callback(isBackground);
    ipcRenderer.on("app:background-boot", handler);
    return () => ipcRenderer.removeListener("app:background-boot", handler);
  },

  onConfigUpdated: (callback: (cfg: TianjiConfig) => void) => {
    const handler = (_ev: Electron.IpcRendererEvent, cfg: TianjiConfig) =>
      callback(cfg);
    ipcRenderer.on("config:updated", handler);
    return () => ipcRenderer.removeListener("config:updated", handler);
  },

  onAgentProgress: (callback: (status: string) => void) => {
    const handler = (_ev: Electron.IpcRendererEvent, status: string) =>
      callback(status);
    ipcRenderer.on("agent:progress", handler);
    return () => ipcRenderer.removeListener("agent:progress", handler);
  },

  onSpeechChunk: (callback: (sentence: string) => void) => {
    const handler = (_ev: Electron.IpcRendererEvent, sentence: string) =>
      callback(sentence);
    ipcRenderer.on("agent:speech-chunk", handler);
    return () => ipcRenderer.removeListener("agent:speech-chunk", handler);
  },

  onTelemetryUpdated: (callback: (summary: TelemetrySummary) => void) => {
    const handler = (_ev: Electron.IpcRendererEvent, summary: TelemetrySummary) =>
      callback(summary);
    ipcRenderer.on("telemetry:updated", handler);
    return () => ipcRenderer.removeListener("telemetry:updated", handler);
  }
};

contextBridge.exposeInMainWorld("tianji", bridge);
