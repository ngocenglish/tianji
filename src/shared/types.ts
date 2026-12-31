export type AssistantState =
  | "dormant"
  | "connecting"
  | "listening"
  | "speaking"
  | "acting"
  | "error"
  | "killed";

export type ThinkingLevel = "minimal" | "low" | "medium";

export type VoiceStyle = "guofeng_vi" | "guofeng_bilingual" | "guofeng_zh";

export type LlmProvider = "local_pc" | "gemini" | "openai_compatible" | "anthropic";

export type SkydiveMode = "auto" | "gemini_vision" | "local_vision" | "off";

export type SttModelPref =
  | "auto"
  | "tinyasr_vi"
  | "zipformer_vi"
  | "fast_small"
  | "accurate_turbo"
  | "phowhisper"
  | "gemini_flash";

export interface HardwareProfile {
  cpuThreads: number;
  ramTotalGb: number;
  gpuName: string;
  gpuVendor: string;
  vramMb: number;
  hasNvidiaCuda: boolean;
  recommendedThreads: number;
  recommendedStt: string;
  recommendedLocalModel?: string;
  recommendedLocalVisionModel?: string;
  summary: string;
}

export type AvatarMode = "maiden_25d" | "vrm_3d" | "orb_3d";

export interface TelemetrySummary {
  turns: number;
  lastSttMs?: number;
  lastSttEngine?: string;
  lastLlmMs?: number;
  lastLlmEngine?: string;
  lastTotalMs?: number;
  lastToolCount?: number;
  avgTotalMs?: number;
}

export interface MemoryOverview {
  factCount: number;
  routineNames: string[];
  cdpConnected: boolean;
  cdpUrl?: string;
  extensionConnected?: boolean;
}

export interface LocalOllamaStatus {
  installed: boolean;
  running: boolean;
  models: string[];
  activeModel: string;
  message: string;
}

export interface OpenAITestResult {
  ok: boolean;
  message: string;
  model?: string;
}

export interface VoiceCatalogItem {
  id: string;
  label: string;
  languageCode?: string;
  gender?: string;
  pitch?: string;
  description?: string;
}

export interface TianjiConfig {
  llmProvider: LlmProvider;
  localModel: string;
  localSupportsTools: boolean;
  localSupportsVision: boolean;
  skydiveMode: SkydiveMode;
  localVisionModel: string;
  sttModel: SttModelPref;
  micDeviceId: string;
  neuralAudioFilter: boolean;
  avatarMode: AvatarMode;
  hasApiKey: boolean;
  maskedApiKey: string;
  geminiModel?: string;
  openaiBaseUrl: string;
  hasOpenaiApiKey: boolean;
  maskedOpenaiApiKey: string;
  openaiModel: string;
  openaiSupportsTools: boolean;
  openaiSupportsVision: boolean;
  anthropicBaseUrl?: string;
  hasAnthropicApiKey?: boolean;
  maskedAnthropicApiKey?: string;
  anthropicModel?: string;
  anthropicSupportsVision?: boolean;
  grounderBaseUrl?: string;
  hasGrounderApiKey?: boolean;
  maskedGrounderApiKey?: string;
  grounderModel?: string;
  voice: string;
  voiceStyle: VoiceStyle;
  etherealVoiceEffect: boolean;
  screenVisionFpsMs: number;
  sfxEnabled: boolean;
  confirmSensitiveActions: boolean;
  thinkingLevel: ThinkingLevel;
  autoLaunch: boolean;
  startHidden: boolean;
  wakeWordEnabled: boolean;
  wakePhrases: string[];
  readyGreeting: string;
  autoGreetOnAwaken: boolean;
  autoSleepSeconds: number;
}

export interface TianjiConfigUpdate {
  llmProvider?: LlmProvider;
  localModel?: string;
  localSupportsTools?: boolean;
  localSupportsVision?: boolean;
  skydiveMode?: SkydiveMode;
  localVisionModel?: string;
  sttModel?: SttModelPref;
  micDeviceId?: string;
  neuralAudioFilter?: boolean;
  avatarMode?: AvatarMode;
  apiKey?: string;
  clearApiKey?: boolean;
  geminiModel?: string;
  openaiBaseUrl?: string;
  openaiApiKey?: string;
  clearOpenaiApiKey?: boolean;
  openaiModel?: string;
  openaiSupportsTools?: boolean;
  openaiSupportsVision?: boolean;
  anthropicBaseUrl?: string;
  anthropicApiKey?: string;
  clearAnthropicApiKey?: boolean;
  anthropicModel?: string;
  anthropicSupportsVision?: boolean;
  grounderBaseUrl?: string;
  grounderApiKey?: string;
  clearGrounderApiKey?: boolean;
  grounderModel?: string;
  voice?: string;
  voiceStyle?: VoiceStyle;
  etherealVoiceEffect?: boolean;
  screenVisionFpsMs?: number;
  sfxEnabled?: boolean;
  confirmSensitiveActions?: boolean;
  thinkingLevel?: ThinkingLevel;
  autoLaunch?: boolean;
  startHidden?: boolean;
  wakeWordEnabled?: boolean;
  wakePhrases?: string[];
  readyGreeting?: string;
  autoGreetOnAwaken?: boolean;
  autoSleepSeconds?: number;
}

export type HighlightStyle = "point" | "region" | "click" | "warn";

export interface HighlightPayload {
  id: string;
  x: number;
  y: number;
  width?: number;
  height?: number;
  label: string;
  style: HighlightStyle;
  durationMs: number;
}

export interface ToolExecutionRequest {
  name: string;
  args: Record<string, unknown>;
}

export interface ToolExecutionResult {
  ok: boolean;
  data?: unknown;
  error?: string;
  screenFrameBase64?: string;
}

export interface ConfirmationRequest {
  id: string;
  title: string;
  detail: string;
  actionSummary: string;
}

export interface ScreenFrameResult {
  base64: string;
  byteLength: number;
  width: number;
  height: number;
  hash: string;
}

export interface LiveSessionCredentials {
  interactionId: string;
  authToken: string;
  voice: string;
  thinkingLevel: ThinkingLevel;
}

export interface SafetyStatus {
  killed: boolean;
  reason?: string;
}

export interface SpeechSynthesisResult {
  audioBase64: string;
  mimeType: string;
  usedVoice: string;
}

export interface LocalSttStatus {
  available: boolean;
  running: boolean;
  engine: string;
  modelName?: string;
  vadAvailable?: boolean;
  rnnoiseAvailable?: boolean;
  tinyasrAvailable?: boolean;
  message: string;
}

export interface AudioInputDevice {
  id: string;
  label: string;
  isDefault: boolean;
}

export interface SttUtteranceEvent {
  mode: string;
  text: string;
  engine: string;
  sttMs: number;
}

export interface TextCommandFallbackResult {
  reply: string;
  viSubtitle?: string;
  toolsExecuted: string[];
  emotion?: string;
  alreadySpoken?: boolean;
  needsConfirmation?: boolean;
}

export interface TianjiBridge {
  getConfig(): Promise<TianjiConfig>;
  saveConfig(update: TianjiConfigUpdate): Promise<TianjiConfig>;
  createLiveSession(): Promise<LiveSessionCredentials>;
  listVoices(): Promise<VoiceCatalogItem[]>;
  synthesizeSpeech(
    text: string,
    voiceOverride?: string,
    voiceStyleOverride?: string
  ): Promise<SpeechSynthesisResult>;
  sendTextCommandFallback(text: string, includeScreen?: boolean): Promise<TextCommandFallbackResult>;
  translateToVietnamese(zhText: string): Promise<string>;
  testGeminiConnection?(): Promise<OpenAITestResult>;
  testOpenAIConnection(): Promise<OpenAITestResult>;
  testAnthropicConnection?(): Promise<OpenAITestResult>;
  getHardwareProfile?(): Promise<HardwareProfile>;
  installUniversalStt?(): Promise<{ ok: boolean; message: string }>;
  onSttInstallProgress?(callback: (msg: string) => void): () => void;
  getLocalOllamaStatus(): Promise<LocalOllamaStatus>;
  pullLocalOllamaModel?(model: string): Promise<{ ok: boolean; message: string }>;
  onOllamaPullProgress?(callback: (msg: string) => void): () => void;
  testLocalOllamaConnection(): Promise<OpenAITestResult>;
  getLocalSttStatus(): Promise<LocalSttStatus>;
  listAudioInputs?(): Promise<AudioInputDevice[]>;
  startNativeAudio?(mode: "off" | "wake" | "command" | "ptt", deviceName?: string): Promise<void>;
  stopNativeAudio?(): Promise<void>;
  setAudioMode?(mode: "off" | "wake" | "command" | "ptt"): Promise<void>;
  setTtsSpeaking?(speaking: boolean): Promise<void>;
  duckMedia?(): Promise<boolean>;
  restoreMedia?(resume: boolean): Promise<void>;
  onAudioAmplitude?(callback: (level: number) => void): () => void;
  onSttUtterance?(callback: (ev: SttUtteranceEvent) => void): () => void;
  getTelemetrySummary(): Promise<TelemetrySummary>;
  getMemoryOverview(): Promise<MemoryOverview>;
  launchDebugBrowser(): Promise<{ ok: boolean; message: string }>;
  openExtensionFolder?: () => Promise<{ ok: boolean; message: string }>;
  resetChatHistory(): Promise<void>;
  captureScreenFrame(maxBytes?: number): Promise<ScreenFrameResult>;
  executeTool(name: string, args: Record<string, unknown>): Promise<ToolExecutionResult>;
  setIgnoreMouseEvents(ignore: boolean): void;
  respondConfirmation(id: string, approved: boolean): void;
  resetSafety(): Promise<SafetyStatus>;
  tripKillSwitch(reason: string): Promise<SafetyStatus>;
  getScreenBounds(): Promise<{ x: number; y: number; width: number; height: number }>;
  hideOverlay(): void;
  showOverlay(): void;
  quit(): void;

  onHighlight(callback: (payload: HighlightPayload) => void): () => void;
  onConfirmRequest(callback: (req: ConfirmationRequest) => void): () => void;
  onToggleListen(callback: () => void): () => void;
  onSafetyKilled(callback: (status: SafetyStatus) => void): () => void;
  onOpenDrawer(callback: () => void): () => void;
  onBackgroundBoot(callback: (isBackground: boolean) => void): () => void;
  onConfigUpdated(callback: (cfg: TianjiConfig) => void): () => void;
  onAgentProgress(callback: (status: string) => void): () => void;
  onSpeechChunk(callback: (sentence: string) => void): () => void;
  onTelemetryUpdated(callback: (summary: TelemetrySummary) => void): () => void;
}

declare global {
  interface Window {
    tianji: TianjiBridge;
  }
}
