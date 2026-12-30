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

export type LlmProvider = "local_pc" | "gemini" | "openai_compatible";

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
  hasApiKey: boolean;
  maskedApiKey: string;
  openaiBaseUrl: string;
  hasOpenaiApiKey: boolean;
  maskedOpenaiApiKey: string;
  openaiModel: string;
  openaiSupportsTools: boolean;
  openaiSupportsVision: boolean;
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
  apiKey?: string;
  clearApiKey?: boolean;
  openaiBaseUrl?: string;
  openaiApiKey?: string;
  clearOpenaiApiKey?: boolean;
  openaiModel?: string;
  openaiSupportsTools?: boolean;
  openaiSupportsVision?: boolean;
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
  message: string;
}

export interface LocalSttResult {
  text: string;
  engine: string;
}

export interface TextCommandFallbackResult {
  reply: string;
  viSubtitle?: string;
  toolsExecuted: string[];
}

export interface TianjiBridge {
  getConfig(): Promise<TianjiConfig>;
  saveConfig(update: TianjiConfigUpdate): Promise<TianjiConfig>;
  createLiveSession(): Promise<LiveSessionCredentials>;
  listVoices(): Promise<VoiceCatalogItem[]>;
  synthesizeSpeech(text: string, voiceOverride?: string): Promise<SpeechSynthesisResult>;
  sendTextCommandFallback(text: string, includeScreen?: boolean): Promise<TextCommandFallbackResult>;
  translateToVietnamese(zhText: string): Promise<string>;
  testOpenAIConnection(): Promise<OpenAITestResult>;
  getLocalOllamaStatus(): Promise<LocalOllamaStatus>;
  testLocalOllamaConnection(): Promise<OpenAITestResult>;
  getLocalSttStatus(): Promise<LocalSttStatus>;
  transcribeLocalAudio(
    samples: Float32Array,
    mode: "wake" | "command",
    wakePhrases: string[]
  ): Promise<LocalSttResult>;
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
}

declare global {
  interface Window {
    tianji: TianjiBridge;
  }
}
