import "./tauriBridge";
import type {
  AssistantState,
  AvatarMode,
  ConfirmationRequest,
  LlmProvider,
  SkydiveMode,
  SttModelPref,
  ThinkingLevel,
  TianjiConfig,
  VoiceStyle
} from "../shared/types";
import {
  hasCjkCharacters,
  lookupKnownViTranslation
} from "../shared/replyParser";
import {
  DEFAULT_READY_GREETING,
  DEFAULT_WAKE_PHRASES,
  parseWakePhrases
} from "../shared/wakeMatcher";
import { Armillary3DOrb } from "./armillary3d";
import { GuofengAvatarStage } from "./guofengAvatar";
import { TianjiLiveClient, type TranscriptEntry } from "./liveClient";
import { OverlayCanvas } from "./overlayCanvas";
import { sfx } from "./sfx";
import { XiaoxiaoTtsPlayer } from "./ttsPlayer";
import { WakeWordListener, type WakeListenerStatus } from "./wakeListener";

const EDGE_VOICE_IDS = new Set([
  "zh-CN-XiaoxiaoNeural",
  "zh-CN-XiaoyiNeural",
  "vi-VN-HoaiMyNeural"
]);

function isEdgeVoiceId(voice: string): boolean {
  return EDGE_VOICE_IDS.has(voice);
}

const STATE_LABELS: Record<AssistantState, string> = {
  dormant: "TĨNH TỌA",
  connecting: "KHAI ẤN...",
  listening: "ĐANG LẮNG NGHE",
  speaking: "ĐANG TRUYỀN ÂM",
  acting: "THI PHÁP",
  error: "LINH TRẬN LỖI",
  killed: "ĐÃ PHONG ẤN"
};

// Elements
const overlayCanvasEl = document.getElementById("overlay-canvas") as HTMLCanvasElement;
const astrolabeCanvasEl = document.getElementById("astrolabe-canvas") as HTMLCanvasElement;
const maidenCanvasEl = document.getElementById("maiden-canvas") as HTMLCanvasElement | null;
const vrmCanvasEl = document.getElementById("vrm-canvas") as HTMLCanvasElement | null;
const selectAvatarMode = document.getElementById("select-avatar-mode") as HTMLSelectElement | null;
const inputVrmFile = document.getElementById("input-vrm-file") as HTMLInputElement | null;
const btnLoadVrm = document.getElementById("btn-load-vrm") as HTMLButtonElement | null;
const vrmFileStatus = document.getElementById("vrm-file-status") as HTMLSpanElement | null;
const remoteAudioEl = document.getElementById("remote-audio") as HTMLAudioElement;
const orbContainer = document.getElementById("orb-container") as HTMLDivElement;
const orbStatusDot = document.getElementById("orb-status-dot") as HTMLSpanElement;
const orbStatusLabel = document.getElementById("orb-status-label") as HTMLSpanElement;
const drawerToggleBtn = document.getElementById("drawer-toggle-btn") as HTMLButtonElement;
const scrollStage = document.getElementById("scroll-stage") as HTMLDivElement;
const scrollDrawer = document.getElementById("scroll-drawer") as HTMLElement;
const sessionSubtitle = document.getElementById("session-subtitle") as HTMLDivElement;
const btnTestArray = document.getElementById("btn-test-array") as HTMLButtonElement;
const btnHideTray = document.getElementById("btn-hide-tray") as HTMLButtonElement;
const btnCloseDrawer = document.getElementById("btn-close-drawer") as HTMLButtonElement;
const btnAwaken = document.getElementById("btn-awaken") as HTMLButtonElement;
const btnMute = document.getElementById("btn-mute") as HTMLButtonElement;
const btnVision = document.getElementById("btn-vision") as HTMLButtonElement;
const btnKill = document.getElementById("btn-kill") as HTMLButtonElement;
const btnWakeToggle = document.getElementById("btn-wake-toggle") as HTMLButtonElement;
const btnUnseal = document.getElementById("btn-unseal") as HTMLButtonElement;
const safetyBanner = document.getElementById("safety-banner") as HTMLDivElement;
const safetyBannerText = document.getElementById("safety-banner-text") as HTMLSpanElement;
const noticeBanner = document.getElementById("notice-banner") as HTMLDivElement;
const telemetryStrip = document.getElementById("telemetry-strip") as HTMLDivElement;
const transcriptFeed = document.getElementById("transcript-feed") as HTMLDivElement;
const textInputForm = document.getElementById("text-input-form") as HTMLFormElement;
const textCommandInput = document.getElementById("text-command-input") as HTMLInputElement;

// Settings elements
const selectLlmProvider = document.getElementById("select-llm-provider") as HTMLSelectElement;
const localPcSettingsGroup = document.getElementById("local-pc-settings-group") as HTMLDivElement;
const localOllamaStatusEl = document.getElementById("local-ollama-status") as HTMLDivElement;
const selectLocalModel = document.getElementById("select-local-model") as HTMLSelectElement;
const btnRefreshLocalModels = document.getElementById("btn-refresh-local-models") as HTMLButtonElement;
const toggleLocalTools = document.getElementById("toggle-local-tools") as HTMLInputElement;
const toggleLocalVision = document.getElementById("toggle-local-vision") as HTMLInputElement;
const btnTestLocalOllama = document.getElementById("btn-test-local-ollama") as HTMLButtonElement;
const geminiSettingsGroup = document.getElementById("gemini-settings-group") as HTMLDivElement;
const inputGeminiModel = document.getElementById("input-gemini-model") as HTMLInputElement | null;
const openaiSettingsGroup = document.getElementById("openai-settings-group") as HTMLDivElement;
const openaiPresetChips = document.getElementById("openai-preset-chips") as HTMLDivElement | null;
const inputOpenaiUrl = document.getElementById("input-openai-url") as HTMLInputElement;
const inputOpenaiModel = document.getElementById("input-openai-model") as HTMLInputElement;
const openaiKeyStatus = document.getElementById("openai-key-status") as HTMLDivElement;
const inputOpenaiKey = document.getElementById("input-openai-key") as HTMLInputElement;
const btnClearOpenaiKey = document.getElementById("btn-clear-openai-key") as HTMLButtonElement;
const toggleOpenaiTools = document.getElementById("toggle-openai-tools") as HTMLInputElement;
const toggleOpenaiVision = document.getElementById("toggle-openai-vision") as HTMLInputElement;
const btnTestOpenai = document.getElementById("btn-test-openai") as HTMLButtonElement;
const anthropicSettingsGroup = document.getElementById("anthropic-settings-group") as HTMLDivElement | null;
const inputAnthropicUrl = document.getElementById("input-anthropic-url") as HTMLInputElement | null;
const inputAnthropicModel = document.getElementById("input-anthropic-model") as HTMLInputElement | null;
const anthropicKeyStatus = document.getElementById("anthropic-key-status") as HTMLDivElement | null;
const inputAnthropicKey = document.getElementById("input-anthropic-key") as HTMLInputElement | null;
const btnClearAnthropicKey = document.getElementById("btn-clear-anthropic-key") as HTMLButtonElement | null;
const toggleAnthropicVision = document.getElementById("toggle-anthropic-vision") as HTMLInputElement | null;
const btnTestAnthropic = document.getElementById("btn-test-anthropic") as HTMLButtonElement | null;
const apiKeyStatus = document.getElementById("api-key-status") as HTMLDivElement;
const inputApiKey = document.getElementById("input-api-key") as HTMLInputElement;
const btnClearKey = document.getElementById("btn-clear-key") as HTMLButtonElement;
const selectSkydiveMode = document.getElementById("select-skydive-mode") as HTMLSelectElement;
const selectSttModel = document.getElementById("select-stt-model") as HTMLSelectElement;
const hardwareProfileStatus = document.getElementById("hardware-profile-status") as HTMLDivElement | null;
const btnInstallUniversalStt = document.getElementById("btn-install-universal-stt") as HTMLButtonElement | null;
const selectMicDevice = document.getElementById("select-mic-device") as HTMLSelectElement | null;
const btnRefreshMics = document.getElementById("btn-refresh-mics") as HTMLButtonElement | null;
const toggleNeuralAudioFilter = document.getElementById("toggle-neural-audio-filter") as HTMLInputElement | null;
const memoryCdpStatus = document.getElementById("memory-cdp-status") as HTMLDivElement;
const btnOpenExtension = document.getElementById("btn-open-extension") as HTMLButtonElement | null;
const btnLaunchCdp = document.getElementById("btn-launch-cdp") as HTMLButtonElement;
const selectVoiceStyle = document.getElementById("select-voice-style") as HTMLSelectElement;
const selectVoicePreset = document.getElementById("select-voice-preset") as HTMLSelectElement;
const btnPreviewVoice = document.getElementById("btn-preview-voice") as HTMLButtonElement;
const toggleEtherealVoice = document.getElementById("toggle-ethereal-voice") as HTMLInputElement;
const selectThinking = document.getElementById("select-thinking") as HTMLSelectElement;
const inputVisionInterval = document.getElementById("input-vision-interval") as HTMLInputElement;
const toggleSfx = document.getElementById("toggle-sfx") as HTMLInputElement;
const toggleConfirm = document.getElementById("toggle-confirm") as HTMLInputElement;
const toggleAutolaunch = document.getElementById("toggle-autolaunch") as HTMLInputElement;
const toggleStartHidden = document.getElementById("toggle-start-hidden") as HTMLInputElement;
const toggleWakeWord = document.getElementById("toggle-wake-word") as HTMLInputElement;
const inputWakePhrases = document.getElementById("input-wake-phrases") as HTMLInputElement;
const inputReadyGreeting = document.getElementById("input-ready-greeting") as HTMLInputElement;
const toggleAutoGreet = document.getElementById("toggle-auto-greet") as HTMLInputElement;
const inputAutoSleep = document.getElementById("input-auto-sleep") as HTMLInputElement;
const btnSaveSettings = document.getElementById("btn-save-settings") as HTMLButtonElement;
const btnQuitApp = document.getElementById("btn-quit-app") as HTMLButtonElement;

// Confirmation modal elements
const confirmModal = document.getElementById("confirm-modal") as HTMLDivElement;
const confirmTitle = document.getElementById("confirm-title") as HTMLHeadingElement;
const confirmDetail = document.getElementById("confirm-detail") as HTMLParagraphElement;
const confirmCode = document.getElementById("confirm-code") as HTMLPreElement;
const btnConfirmApprove = document.getElementById("btn-confirm-approve") as HTMLButtonElement;
const btnConfirmDeny = document.getElementById("btn-confirm-deny") as HTMLButtonElement;

// State
let currentConfig: TianjiConfig = {
  llmProvider: "gemini",
  localModel: "qwen2.5:3b",
  localSupportsTools: true,
  localSupportsVision: false,
  skydiveMode: "auto",
  localVisionModel: "qwen2.5vl:3b",
  sttModel: "auto",
  micDeviceId: "",
  neuralAudioFilter: true,
  avatarMode: "maiden_25d",
  hasApiKey: false,
  maskedApiKey: "",
  geminiModel: "gemini-3.5-flash",
  openaiBaseUrl: "http://localhost:11434/v1",
  hasOpenaiApiKey: false,
  maskedOpenaiApiKey: "",
  openaiModel: "qwen2.5:7b",
  openaiSupportsTools: true,
  openaiSupportsVision: false,
  anthropicBaseUrl: "https://api.anthropic.com",
  hasAnthropicApiKey: false,
  maskedAnthropicApiKey: "",
  anthropicModel: "claude-sonnet-4-5",
  anthropicSupportsVision: true,
  voice: "zh-CN-XiaoxiaoNeural",
  voiceStyle: "guofeng_zh",
  etherealVoiceEffect: true,
  screenVisionFpsMs: 1500,
  sfxEnabled: true,
  confirmSensitiveActions: true,
  thinkingLevel: "low",
  autoLaunch: true,
  startHidden: false,
  wakeWordEnabled: true,
  wakePhrases: [...DEFAULT_WAKE_PHRASES],
  readyGreeting: DEFAULT_READY_GREETING,
  autoGreetOnAwaken: true,
  autoSleepSeconds: 90
};
let openaiVoiceActive = false;
let openaiMuted = false;
let openaiVisionOn = false;
let openaiBusy = false;
let pendingSingleTurnEnd = false;
let streamedChunkCount = 0;
let currentState: AssistantState = "dormant";
let wakeStatus: WakeListenerStatus = "off";
let wakeProgress = 0;
let wakeResumeTimer: number | null = null;
let autoSleepTimer: number | null = null;
let isKilledState = false;
let activeConfirmId: string | null = null;
const captionElements = new Map<string, HTMLDivElement>();
let hoveredZones = 0;
let leaveTimer: number | null = null;
let isDraggingOrb = false;

const overlayCanvas = new OverlayCanvas(overlayCanvasEl);
const astrolabe = new Armillary3DOrb(astrolabeCanvasEl);
const avatarStage = maidenCanvasEl ? new GuofengAvatarStage(maidenCanvasEl, vrmCanvasEl) : null;

function applyAvatarMode(mode: AvatarMode): void {
  orbContainer.classList.toggle("mode-maiden", mode === "maiden_25d");
  orbContainer.classList.toggle("mode-vrm", mode === "vrm_3d");
  astrolabeCanvasEl.classList.toggle("hidden", mode !== "orb_3d");
  avatarStage?.setMode(mode);
}

const ttsPlayer = new XiaoxiaoTtsPlayer({
  onAmplitude: (level) => {
    astrolabe.setAmplitude(level);
    avatarStage?.setAmplitude(level);
  },
  onLipSync: (frame) => {
    avatarStage?.setLipSync(frame);
  },
  onSpeakingChange: (speaking) => {
    // Hard echo guard: mute native WASAPI mic while Xiaoxiao speaks + 500ms tail
    wakeListener.setTtsSpeaking(speaking);
    if (speaking) {
      if (!isKilledState) setAssistantState("speaking");
    } else if (pendingSingleTurnEnd && !isKilledState) {
      pendingSingleTurnEnd = false;
      endOpenAIVoiceSession();
    } else if (openaiVoiceActive && !isKilledState) {
      setAssistantState("listening");
      if (!openaiMuted && !openaiBusy) {
        wakeListener.setMode("command");
        void wakeListener.resume(currentConfig.wakePhrases);
      }
    } else if (currentState === "speaking" && !liveClient.isConnected()) {
      setAssistantState(isKilledState ? "killed" : "dormant");
    } else if (currentState === "speaking" && liveClient.isConnected()) {
      setAssistantState("listening");
    }
  },
  onError: (msg) => {
    showNotice(`Giọng Xiaoxiao: ${msg}`);
  }
});

function showDrawer(): void {
  scrollStage.classList.remove("hidden");
  void refreshMemoryCdpOverview();
  updateIgnoreMouse();
}

async function refreshMemoryCdpOverview(): Promise<void> {
  try {
    const info = await window.tianji.getMemoryOverview();
    const extTxt = info.extensionConnected
      ? "Extension: Đã kết nối"
      : "Extension: Chưa cài";
    const cdpTxt = info.cdpConnected ? "CDP: Đã mở" : "CDP: Tắt";
    memoryCdpStatus.textContent = `SQLite: ${info.factCount} ký ức · ${info.routineNames.length} thói quen · ${extTxt} · ${cdpTxt}`;
  } catch {
    memoryCdpStatus.textContent = "Chưa đọc được trạng thái trí nhớ / trình duyệt.";
  }
}

function updateTelemetryStrip(summary: {
  turns: number;
  lastSttMs?: number;
  lastLlmMs?: number;
  lastTotalMs?: number;
  lastToolCount?: number;
}): void {
  const parts: string[] = [];
  if (typeof summary.lastSttMs === "number") {
    parts.push(`STT ${(summary.lastSttMs / 1000).toFixed(1)}s`);
  }
  if (typeof summary.lastLlmMs === "number") {
    parts.push(`AI ${(summary.lastLlmMs / 1000).toFixed(1)}s`);
  }
  if (typeof summary.lastTotalMs === "number") {
    parts.push(`Tổng ${(summary.lastTotalMs / 1000).toFixed(1)}s`);
  }
  if (typeof summary.lastToolCount === "number" && summary.lastToolCount > 0) {
    parts.push(`${summary.lastToolCount} tool`);
  }
  if (parts.length > 0) {
    telemetryStrip.textContent = parts.join(" · ");
    telemetryStrip.classList.remove("hidden");
  }
}

function hideDrawer(): void {
  scrollStage.classList.add("hidden");
  scrollDrawer.style.setProperty("--tilt-x", "0deg");
  scrollDrawer.style.setProperty("--tilt-y", "0deg");
  updateIgnoreMouse();
}

function toggleDrawer(): void {
  if (scrollStage.classList.contains("hidden")) {
    showDrawer();
  } else {
    hideDrawer();
  }
}

function showNotice(text: string): void {
  noticeBanner.textContent = text;
  noticeBanner.classList.remove("hidden");
  window.setTimeout(() => {
    if (noticeBanner.textContent === text) {
      noticeBanner.classList.add("hidden");
    }
  }, 5000);
}

function updateDormantPillLabel(): void {
  if (currentState !== "dormant") return;
  if (wakeStatus === "loading") {
    orbStatusLabel.textContent = wakeProgress > 0 ? `TẢI MÔ HÌNH ${wakeProgress}%` : "TẢI MÔ HÌNH...";
  } else if (wakeStatus === "listening") {
    const first = (currentConfig.wakePhrases[0] || "TIỂU CƠ").toUpperCase();
    orbStatusLabel.textContent = `CHỜ: ${first}`;
  } else if (wakeStatus === "error") {
    orbStatusLabel.textContent = "TĨNH TỌA (LỖI MIC)";
  } else {
    orbStatusLabel.textContent = STATE_LABELS.dormant;
  }
}

function clearAutoSleepTimer(): void {
  if (autoSleepTimer !== null) {
    window.clearTimeout(autoSleepTimer);
    autoSleepTimer = null;
  }
}

function isAnySessionActive(): boolean {
  return liveClient.isConnected() || openaiVoiceActive;
}

function resetAutoSleepTimer(): void {
  clearAutoSleepTimer();
  if (!isAnySessionActive() || currentConfig.autoSleepSeconds <= 0) return;
  autoSleepTimer = window.setTimeout(() => {
    autoSleepTimer = null;
    if (!isAnySessionActive()) return;
    sfx.playRest();
    appendOrUpdateTranscript({
      id: `sys-sleep-${Date.now()}`,
      source: "system",
      text: `Đã tĩnh tọa sau ${currentConfig.autoSleepSeconds} giây im lặng để tiết kiệm tài nguyên.`,
      final: true
    });
    if (openaiVoiceActive) {
      endOpenAIVoiceSession();
    } else {
      void liveClient.disconnect();
    }
  }, currentConfig.autoSleepSeconds * 1000);
}

function speakAssistantText(text: string): void {
  const spokenText = text.trim();
  if (!spokenText) return;
  if (isEdgeVoiceId(currentConfig.voice)) {
    void ttsPlayer.enqueue(spokenText, currentConfig.voice);
    return;
  }
  try {
    if (!("speechSynthesis" in window)) return;
    window.speechSynthesis.cancel();
    const utter = new SpeechSynthesisUtterance(spokenText);
    const voices = window.speechSynthesis.getVoices();
    const isNotMale = (name: string) => !/kangkang|\bmale\b|namminh/i.test(name);
    const isLikelyFemale = (name: string) =>
      /huihui|yaoyao|xiaoxiao|xiaoyi|female|linh|hoaimy/i.test(name);
    const langPrefix =
      currentConfig.voiceStyle === "guofeng_zh" || /[\u4e00-\u9fff]/.test(spokenText)
        ? "zh"
        : "vi";
    const langVoices = voices.filter(
      (v) => v.lang.toLowerCase().startsWith(langPrefix) && isNotMale(v.name)
    );
    const preferred =
      langVoices.find((v) => isLikelyFemale(v.name)) ??
      langVoices[0] ??
      voices.find((v) => isLikelyFemale(v.name) && isNotMale(v.name));
    if (preferred) {
      utter.voice = preferred;
      utter.lang = preferred.lang;
    } else {
      utter.lang = langPrefix === "zh" ? "zh-CN" : "vi-VN";
    }
    utter.rate = 0.95;
    utter.pitch = 1.08;
    window.speechSynthesis.speak(utter);
  } catch {
    // Best-effort offline feedback
  }
}

function speakWakeGreeting(): void {
  const greeting =
    currentConfig.voiceStyle === "guofeng_zh"
      ? "天机系统已就绪，请主人吩咐。"
      : currentConfig.readyGreeting;
  speakAssistantText(greeting);
}

function scheduleWakeResume(delayMs = 800): void {
  if (wakeResumeTimer !== null) {
    window.clearTimeout(wakeResumeTimer);
    wakeResumeTimer = null;
  }
  if (!currentConfig.wakeWordEnabled || isKilledState || isAnySessionActive()) {
    return;
  }
  wakeResumeTimer = window.setTimeout(() => {
    wakeResumeTimer = null;
    if (
      currentState === "dormant" &&
      currentConfig.wakeWordEnabled &&
      !isKilledState &&
      !isAnySessionActive()
    ) {
      wakeListener.setMode("wake");
      void wakeListener.resume(currentConfig.wakePhrases);
    }
  }, delayMs);
}

let lastMediaControlled = false;

function endOpenAIVoiceSession(): void {
  openaiVoiceActive = false;
  openaiMuted = false;
  openaiVisionOn = false;
  openaiBusy = false;
  overlayCanvas.setVisionActive(false);
  btnVision.classList.remove("active-jade");
  btnVision.textContent = "Thiên Nhãn";
  btnMute.textContent = "Micro: Mở";
  btnMute.classList.remove("danger");
  clearAutoSleepTimer();
  ttsPlayer.stop();
  const shouldResumeMedia = !lastMediaControlled;
  lastMediaControlled = false;
  void window.tianji.restoreMedia?.(shouldResumeMedia);
  wakeListener.setMode("wake");
  setAssistantState("dormant");
}

function isLocalOrOpenAiProvider(provider: LlmProvider): boolean {
  return (
    provider === "local_pc" ||
    provider === "openai_compatible" ||
    provider === "anthropic"
  );
}

function getActiveModelName(): string {
  if (currentConfig.llmProvider === "local_pc") return currentConfig.localModel;
  if (currentConfig.llmProvider === "anthropic")
    return currentConfig.anthropicModel || "claude-sonnet-4-5";
  if (currentConfig.llmProvider === "gemini")
    return currentConfig.geminiModel || "gemini-3.5-flash";
  return currentConfig.openaiModel;
}

function activeProviderSupportsVision(): boolean {
  if (currentConfig.llmProvider === "local_pc") return currentConfig.localSupportsVision;
  if (currentConfig.llmProvider === "anthropic")
    return currentConfig.anthropicSupportsVision ?? true;
  return currentConfig.openaiSupportsVision;
}

function populateLocalModelOptions(models: string[], activeModel: string): void {
  const unique = Array.from(
    new Set([activeModel, ...models].map((m) => m.trim()).filter((m) => m.length > 0))
  );
  selectLocalModel.innerHTML = "";
  for (const modelName of unique) {
    const opt = document.createElement("option");
    opt.value = modelName;
    opt.textContent = modelName;
    selectLocalModel.appendChild(opt);
  }
  selectLocalModel.value = activeModel;
}

async function refreshLocalOllamaUi(): Promise<void> {
  localOllamaStatusEl.textContent = "Đang kiểm tra Ollama cục bộ...";
  try {
    const status = await window.tianji.getLocalOllamaStatus();
    localOllamaStatusEl.textContent = status.message;
    const preferred = selectLocalModel.value || status.activeModel || currentConfig.localModel;
    populateLocalModelOptions(status.models, preferred);
  } catch (err) {
    localOllamaStatusEl.textContent =
      err instanceof Error ? err.message : "Không kiểm tra được trạng thái Ollama.";
  }
}

function syncProviderVisibility(provider: LlmProvider): void {
  localPcSettingsGroup.classList.toggle("hidden", provider !== "local_pc");
  geminiSettingsGroup.classList.toggle("hidden", provider !== "gemini");
  openaiSettingsGroup.classList.toggle("hidden", provider !== "openai_compatible");
  anthropicSettingsGroup?.classList.toggle("hidden", provider !== "anthropic");
  if (provider === "local_pc") {
    void refreshLocalOllamaUi();
  }
}

async function runProviderTextTurn(value: string): Promise<void> {
  appendOrUpdateTranscript({
    id: `user-txt-${Date.now()}`,
    source: "user",
    text: value,
    final: true
  });

  if (currentConfig.llmProvider === "gemini" && !currentConfig.hasApiKey) {
    showNotice("Hãy nạp Gemini API Key (hoặc chuyển sang PC Cục bộ / OpenAI-Compatible / Claude) tại tab Linh Thạch.");
    speakWakeGreeting();
    return;
  }
  if (currentConfig.llmProvider === "anthropic" && !currentConfig.hasAnthropicApiKey) {
    showNotice("Hãy nạp Anthropic API Key tại tab Linh Thạch.");
    return;
  }

  openaiBusy = true;
  streamedChunkCount = 0;
  if (openaiVoiceActive) wakeListener.pause();
  setAssistantState("acting");
  sessionSubtitle.textContent = `Đã nghe: ${value.slice(0, 42)}`;
  let playedMusic = false;
  let mediaControlled = false;
  let resAlreadyQuiet = true;
  try {
    const res = await window.tianji.sendTextCommandFallback(
      value,
      openaiVisionOn && (activeProviderSupportsVision() || currentConfig.skydiveMode !== "off")
    );
    playedMusic = res.toolsExecuted.includes("play_youtube");
    mediaControlled = res.toolsExecuted.some(
      (t) => t === "play_youtube" || t === "media_control"
    );
    lastMediaControlled = mediaControlled;
    if (res.emotion) avatarStage?.setEmotion(res.emotion);
    const capId = `model-fb-${Date.now()}`;
    appendOrUpdateTranscript(
      {
        id: capId,
        source: "model",
        text: res.reply,
        final: true
      },
      res.viSubtitle,
      res.toolsExecuted
    );
    resetAutoSleepTimer();
    if (!res.alreadySpoken && streamedChunkCount === 0) {
      resAlreadyQuiet = false;
      speakAssistantText(res.reply);
    } else if (res.alreadySpoken || streamedChunkCount > 0) {
      resAlreadyQuiet = false;
    }
    void refreshMemoryCdpOverview();
  } catch (err) {
    showNotice(err instanceof Error ? err.message : "Không xử lý được lệnh.");
    if (openaiVoiceActive) {
      setAssistantState("listening");
    } else {
      setAssistantState("dormant");
    }
  } finally {
    openaiBusy = false;
    // Single-Turn Safety: return to wake mode AFTER Xiaoxiao finishes speaking!
    if (openaiVoiceActive) {
      if (playedMusic) {
        showNotice("Đang phát nhạc — gọi \"Tiểu Cơ\" / \"Tiểu Linh\" hoặc nhấn Alt+Space để ra lệnh tiếp.");
      }
      if (currentState === "speaking" || !resAlreadyQuiet) {
        pendingSingleTurnEnd = true;
      } else {
        endOpenAIVoiceSession();
      }
    }
  }
}

function setAssistantState(state: AssistantState): void {
  currentState = state;
  astrolabe.setState(state);
  avatarStage?.setState(state);
  orbStatusDot.className = "";
  orbStatusDot.classList.add(state);
  if (state === "dormant") {
    updateDormantPillLabel();
    clearAutoSleepTimer();
  } else {
    orbStatusLabel.textContent = STATE_LABELS[state];
  }

  const connected = state === "listening" || state === "speaking" || state === "acting";
  btnMute.disabled = !connected;
  btnVision.disabled = !connected;
  btnAwaken.textContent = connected
    ? "Tạm nghỉ"
    : state === "connecting"
    ? "Đang mở..."
    : "Đánh thức";

  if (state === "dormant") {
    sessionSubtitle.textContent = currentConfig.wakeWordEnabled
      ? `Chờ khẩu lệnh: ${currentConfig.wakePhrases.join(" / ")}`
      : "Khí linh chờ lệnh · Alt+Space";
    scheduleWakeResume(800);
  } else if (state === "connecting") {
    sessionSubtitle.textContent = "Đang kết nối Gemini Live...";
  } else if (state === "listening") {
    sessionSubtitle.textContent =
      currentConfig.llmProvider === "local_pc"
        ? `PC Cục bộ (${getActiveModelName()}) · Đang nghe`
        : currentConfig.llmProvider === "openai_compatible"
        ? `LLM (${getActiveModelName()}) · Đang nghe`
        : currentConfig.llmProvider === "anthropic"
        ? `Claude (${getActiveModelName()}) · Đang nghe`
        : "Đang lắng nghe chủ nhân · Alt+Space";
    resetAutoSleepTimer();
  } else if (state === "speaking") {
    sessionSubtitle.textContent = "Thiên Cơ đang truyền âm...";
    resetAutoSleepTimer();
  } else if (state === "acting") {
    sessionSubtitle.textContent = "Đang thi triển pháp thuật Windows...";
    resetAutoSleepTimer();
  } else if (state === "killed") {
    sessionSubtitle.textContent = "Linh trận đã bị phong ấn · Alt+X";
    clearAutoSleepTimer();
  } else {
    sessionSubtitle.textContent = "Cần kiểm tra Linh Thạch / mạng";
    clearAutoSleepTimer();
  }
}

let lastLiveModelCaptionId: string | null = null;

function setCaptionViSubtitle(captionId: string, viText: string): void {
  const cleaned = viText.trim();
  if (!cleaned) return;
  const el = captionElements.get(captionId);
  if (!el) return;
  let sub = el.querySelector(".caption-vi-sub") as HTMLDivElement | null;
  if (!sub) {
    sub = document.createElement("div");
    sub.className = "caption-vi-sub";
    el.appendChild(sub);
  }
  sub.textContent = `Dịch: ${cleaned}`;
  transcriptFeed.scrollTop = transcriptFeed.scrollHeight;
}

function attachViSubtitleIfNeeded(captionId: string, text: string): void {
  if (currentConfig.voiceStyle !== "guofeng_zh" || !hasCjkCharacters(text)) {
    return;
  }
  const known = lookupKnownViTranslation(text);
  if (known) {
    setCaptionViSubtitle(captionId, known);
    return;
  }
  void window.tianji
    .translateToVietnamese(text)
    .then((vi) => {
      if (vi) setCaptionViSubtitle(captionId, vi);
    })
    .catch(() => {
      // Subtitle is best-effort and never blocks speech
    });
}

function appendOrUpdateTranscript(
  entry: TranscriptEntry,
  viSubtitle?: string,
  toolsExecuted?: string[]
): void {
  const empty = transcriptFeed.querySelector(".transcript-empty");
  if (empty) empty.remove();

  let el = captionElements.get(entry.id);
  if (!el) {
    el = document.createElement("div");
    el.className = `caption-item ${entry.source}`;
    const role = document.createElement("div");
    role.className = "caption-role";
    role.textContent =
      entry.source === "user"
        ? "Chủ nhân"
        : entry.source === "model"
        ? "Thiên Cơ"
        : "Hệ thống";
    const body = document.createElement("div");
    body.className = "caption-body";
    el.appendChild(role);
    el.appendChild(body);
    transcriptFeed.appendChild(el);
    captionElements.set(entry.id, el);
  }

  const body = el.querySelector(".caption-body");
  if (body) {
    body.textContent = entry.text;
  }

  if (entry.source === "model") {
    lastLiveModelCaptionId = entry.id;
  }

  if (toolsExecuted && toolsExecuted.length > 0) {
    let tag = el.querySelector(".caption-tools-tag") as HTMLDivElement | null;
    if (!tag) {
      tag = document.createElement("div");
      tag.className = "caption-tools-tag";
      el.appendChild(tag);
    }
    const uniq = Array.from(new Set(toolsExecuted));
    tag.textContent = `✓ Đã thực thi: ${uniq.join(", ")}`;
  }

  if (viSubtitle) {
    setCaptionViSubtitle(entry.id, viSubtitle);
  } else if (entry.source === "model" && entry.final) {
    attachViSubtitleIfNeeded(entry.id, entry.text);
  }

  transcriptFeed.scrollTop = transcriptFeed.scrollHeight;
}

const liveClient = new TianjiLiveClient(remoteAudioEl, {
  onStateChange: (state) => setAssistantState(state),
  onTranscript: (entry) => appendOrUpdateTranscript(entry),
  onAmplitude: (level) => astrolabe.setAmplitude(level),
  onError: (msg) => {
    showNotice(msg);
    appendOrUpdateTranscript({
      id: `err-${Date.now()}`,
      source: "system",
      text: `Lưu ý: ${msg}`,
      final: true
    });
  },
  onVisionChange: (active) => {
    overlayCanvas.setVisionActive(active);
    btnVision.classList.toggle("active-jade", active);
    btnVision.textContent = active ? "Thiên Nhãn: Bật" : "Thiên Nhãn";
  },
  onActionPulse: () => sfx.playActionPulse(),
  onActivity: () => resetAutoSleepTimer(),
  onModelSentenceReady: (text) => {
    if (isEdgeVoiceId(currentConfig.voice)) {
      void ttsPlayer.enqueue(text, currentConfig.voice);
    }
    if (lastLiveModelCaptionId) {
      attachViSubtitleIfNeeded(lastLiveModelCaptionId, text);
    }
  },
  onInterrupted: () => {
    ttsPlayer.stop();
  }
});

const wakeListener = new WakeWordListener({
  onStatus: (status, detail, progress) => {
    wakeStatus = status;
    wakeProgress = typeof progress === "number" ? progress : 0;
    updateDormantPillLabel();
    if (status === "error" && detail) {
      showNotice(detail);
    }
  },
  onAmplitude: (level) => {
    if (currentState === "dormant" || openaiVoiceActive) {
      astrolabe.setAmplitude(level * 0.78);
    }
  },
  onCommandHeard: (transcript) => {
    if (!openaiVoiceActive || isKilledState || openaiBusy) return;
    const lower = transcript.toLowerCase();
    if (/^(tạm biệt|tạm nghỉ|nghỉ ngơi|ngủ đi|thu trận|tắt đi|thôi nhé|thôi được rồi|dừng nghe|không cần nữa|cảm ơn nhé?)\b/i.test(lower.trim())) {
      sfx.playRest();
      endOpenAIVoiceSession();
      return;
    }
    resetAutoSleepTimer();
    void runProviderTextTurn(transcript);
  },
  onBargeIn: () => {
    if (isKilledState) return;
    ttsPlayer.stop();
    if (openaiVoiceActive && !openaiMuted && !openaiBusy) {
      setAssistantState("listening");
      wakeListener.setMode("command");
      void wakeListener.resume(currentConfig.wakePhrases);
    }
  },
  onWakeDetected: ({ phrase, transcript, remainder }) => {
    if (isKilledState || isAnySessionActive()) return;
    window.tianji.showOverlay();
    sfx.playAwaken();

    const orbRect = orbContainer.getBoundingClientRect();
    overlayCanvas.addHighlight({
      id: `wake-${Date.now()}`,
      x: orbRect.left + orbRect.width / 2,
      y: orbRect.top + orbRect.height / 2,
      label: remainder ? `Lệnh nhanh: ${remainder.slice(0, 28)}` : `Đã nghe: ${phrase}`,
      style: "point",
      durationMs: 2200
    });

    // Siri / Google One-Shot Command: execute immediately in ONE breath without greeting wait!
    if (
      remainder &&
      remainder.trim().length >= 3 &&
      (isLocalOrOpenAiProvider(currentConfig.llmProvider) || currentConfig.hasApiKey)
    ) {
      isKilledState = false;
      safetyBanner.classList.add("hidden");
      openaiVoiceActive = true;
      openaiMuted = false;
      openaiBusy = false;
      lastMediaControlled = false;
      void window.tianji.resetSafety();
      void runProviderTextTurn(remainder.trim());
      return;
    }

    appendOrUpdateTranscript({
      id: `wake-user-${Date.now()}`,
      source: "user",
      text: transcript,
      final: true
    });

    if (isLocalOrOpenAiProvider(currentConfig.llmProvider)) {
      void awakenWithGreeting(phrase);
    } else if (currentConfig.hasApiKey) {
      void awakenWithGreeting(phrase);
    } else {
      showDrawer();
      const isZh = currentConfig.voiceStyle === "guofeng_zh";
      const displayText = isZh
        ? "天机系统已就绪，请主人吩咐。"
        : currentConfig.readyGreeting;
      const viSub = isZh ? currentConfig.readyGreeting : undefined;
      appendOrUpdateTranscript(
        {
          id: `wake-model-${Date.now()}`,
          source: "model",
          text: displayText,
          final: true
        },
        viSub
      );
      speakWakeGreeting();
      showNotice("Chưa có Gemini API Key — đã phản hồi sẵn sàng cục bộ. Hãy nạp khóa ở tab Linh Thạch để điều khiển máy tính bằng AI.");
      scheduleWakeResume(2600);
    }
  }
});

function updateWakeToggleButton(): void {
  const shortPhrases = currentConfig.wakePhrases.slice(0, 2).join(" / ");
  btnWakeToggle.textContent = currentConfig.wakeWordEnabled
    ? `Khẩu lệnh: Bật (${shortPhrases})`
    : "Khẩu lệnh: Tắt";
  btnWakeToggle.classList.toggle("active-jade", currentConfig.wakeWordEnabled);
}

function applyConfigToUi(cfg: TianjiConfig): void {
  currentConfig = cfg;
  sfx.enabled = cfg.sfxEnabled;
  selectLlmProvider.value = cfg.llmProvider;
  populateLocalModelOptions([cfg.localModel], cfg.localModel);
  toggleLocalTools.checked = cfg.localSupportsTools;
  toggleLocalVision.checked = cfg.localSupportsVision;
  syncProviderVisibility(cfg.llmProvider);
  if (inputGeminiModel) {
    inputGeminiModel.value = cfg.geminiModel || "gemini-3.5-flash";
  }
  inputOpenaiUrl.value = cfg.openaiBaseUrl;
  inputOpenaiModel.value = cfg.openaiModel;
  openaiKeyStatus.textContent = cfg.hasOpenaiApiKey
    ? `Đã nạp khóa: ${cfg.maskedOpenaiApiKey}`
    : "Không dùng khóa (chế độ local)";
  toggleOpenaiTools.checked = cfg.openaiSupportsTools;
  toggleOpenaiVision.checked = cfg.openaiSupportsVision;
  if (inputAnthropicUrl) {
    inputAnthropicUrl.value = cfg.anthropicBaseUrl || "https://api.anthropic.com";
  }
  if (inputAnthropicModel) {
    inputAnthropicModel.value = cfg.anthropicModel || "claude-sonnet-4-5";
  }
  if (anthropicKeyStatus) {
    anthropicKeyStatus.textContent = cfg.hasAnthropicApiKey
      ? `Đã nạp khóa: ${cfg.maskedAnthropicApiKey}`
      : "Chưa nạp Anthropic API Key";
  }
  if (toggleAnthropicVision) {
    toggleAnthropicVision.checked = cfg.anthropicSupportsVision ?? true;
  }
  apiKeyStatus.textContent = cfg.hasApiKey
    ? `Đã nạp Linh Thạch: ${cfg.maskedApiKey}`
    : "Chưa nạp khóa (vào mục Linh Thạch để nhập Gemini API Key)";
  selectSkydiveMode.value = cfg.skydiveMode;
  selectSttModel.value = cfg.sttModel || "auto";
  if (selectMicDevice) {
    const exists = Array.from(selectMicDevice.options).some((o) => o.value === (cfg.micDeviceId || ""));
    if (exists) selectMicDevice.value = cfg.micDeviceId || "";
  }
  if (toggleNeuralAudioFilter) {
    toggleNeuralAudioFilter.checked = cfg.neuralAudioFilter ?? true;
  }
  const avMode = (cfg.avatarMode || "maiden_25d") as AvatarMode;
  if (selectAvatarMode) selectAvatarMode.value = avMode;
  applyAvatarMode(avMode);
  wakeListener.configureAudio(cfg.micDeviceId || "", cfg.neuralAudioFilter ?? true);
  selectVoiceStyle.value = cfg.voiceStyle;
  const matchingOption = Array.from(selectVoicePreset.options).find(
    (opt) => opt.value === cfg.voice
  );
  selectVoicePreset.value = matchingOption
    ? cfg.voice
    : "zh-CN-XiaoxiaoNeural";
  toggleEtherealVoice.checked = cfg.etherealVoiceEffect;
  liveClient.setEtherealVoiceEffect(cfg.etherealVoiceEffect);
  ttsPlayer.setEtherealEffect(cfg.etherealVoiceEffect);
  selectThinking.value = cfg.thinkingLevel;
  inputVisionInterval.value = String(cfg.screenVisionFpsMs);
  toggleSfx.checked = cfg.sfxEnabled;
  toggleConfirm.checked = cfg.confirmSensitiveActions;
  toggleAutolaunch.checked = cfg.autoLaunch;
  toggleStartHidden.checked = cfg.startHidden;
  toggleWakeWord.checked = cfg.wakeWordEnabled;
  inputWakePhrases.value = cfg.wakePhrases.join(", ");
  inputReadyGreeting.value = cfg.readyGreeting;
  toggleAutoGreet.checked = cfg.autoGreetOnAwaken;
  inputAutoSleep.value = String(cfg.autoSleepSeconds);
  updateWakeToggleButton();
  wakeListener.updatePhrases(cfg.wakePhrases);
  if (currentState === "dormant") {
    sessionSubtitle.textContent = cfg.wakeWordEnabled
      ? `Chờ khẩu lệnh: ${cfg.wakePhrases.join(" / ")}`
      : "Khí linh chờ lệnh · Alt+Space";
  }
}

async function awakenWithGreeting(heardPhrase?: string): Promise<void> {
  if (isAnySessionActive()) return;
  if (wakeResumeTimer !== null) {
    window.clearTimeout(wakeResumeTimer);
    wakeResumeTimer = null;
  }
  wakeListener.pause();
  isKilledState = false;
  safetyBanner.classList.add("hidden");
  await window.tianji.resetSafety();

  if (isLocalOrOpenAiProvider(currentConfig.llmProvider)) {
    await window.tianji.resetChatHistory();
    // Siri / Google Auto Media Ducking: pause speaker music while listening to prevent mic bleed!
    lastMediaControlled = false;
    void window.tianji.duckMedia?.();
    openaiVoiceActive = true;
    openaiMuted = false;
    openaiBusy = false;
    setAssistantState("listening");
    const modeLabel =
      currentConfig.llmProvider === "local_pc"
        ? `PC Cục bộ (${getActiveModelName()})`
        : currentConfig.llmProvider === "anthropic"
        ? `Claude (${getActiveModelName()})`
        : `LLM (${getActiveModelName()})`;
    appendOrUpdateTranscript({
      id: `sys-oai-${Date.now()}`,
      source: "system",
      text: `Đã kết nối chế độ ${modeLabel} + nghe tiếng Việt offline.`,
      final: true
    });
    if (currentConfig.autoGreetOnAwaken) {
      const isZh = currentConfig.voiceStyle === "guofeng_zh";
      const displayText = isZh
        ? "天机系统已就绪，请主人吩咐。"
        : currentConfig.readyGreeting;
      appendOrUpdateTranscript(
        {
          id: `wake-model-${Date.now()}`,
          source: "model",
          text: displayText,
          final: true
        },
        isZh ? currentConfig.readyGreeting : undefined
      );
      speakWakeGreeting();
    } else {
      wakeListener.setMode("command");
      void wakeListener.resume(currentConfig.wakePhrases);
    }
    resetAutoSleepTimer();
    return;
  }

  try {
    const useEdgeTts = isEdgeVoiceId(currentConfig.voice);
    await liveClient.connect(
      currentConfig.screenVisionFpsMs,
      currentConfig.etherealVoiceEffect,
      useEdgeTts
    );
    if (currentConfig.autoGreetOnAwaken && liveClient.isConnected()) {
      await liveClient.sendWakeGreeting(
        currentConfig.readyGreeting,
        heardPhrase,
        currentConfig.voiceStyle
      );
    }
    resetAutoSleepTimer();
  } catch {
    if (currentConfig.autoGreetOnAwaken) {
      speakWakeGreeting();
    }
    scheduleWakeResume(1500);
  }
}

async function toggleAwaken(): Promise<void> {
  if (openaiVoiceActive) {
    sfx.playRest();
    endOpenAIVoiceSession();
    return;
  }
  if (liveClient.isConnected()) {
    sfx.playRest();
    clearAutoSleepTimer();
    ttsPlayer.stop();
    await liveClient.disconnect();
    return;
  }

  if (currentConfig.llmProvider === "gemini" && !currentConfig.hasApiKey) {
    showDrawer();
    switchTab("panel-settings");
    showNotice("Chủ nhân hãy nhập Gemini API Key hoặc chuyển sang OpenAI-Compatible tại mục Linh Thạch.");
    return;
  }

  sfx.playAwaken();
  await awakenWithGreeting();
}

function switchTab(targetId: string): void {
  document.querySelectorAll(".tab-btn").forEach((btn) => {
    const el = btn as HTMLButtonElement;
    el.classList.toggle("active", el.dataset.tab === targetId);
  });
  document.querySelectorAll(".tab-panel").forEach((panel) => {
    panel.classList.toggle("active", panel.id === targetId);
  });
}

function triggerDemoSpiritArray(): void {
  sfx.playActionPulse();
  const cx = window.innerWidth * 0.5;
  const cy = window.innerHeight * 0.44;
  overlayCanvas.addHighlight({
    id: `demo-${Date.now()}`,
    x: cx,
    y: cy,
    label: "TianJi · 3D Thủy Mặc Linh Trận",
    style: "point",
    durationMs: 3200
  });
}

// Mouse pass-through handling for interactive zones
function updateIgnoreMouse(): void {
  const modalOpen = !confirmModal.classList.contains("hidden");
  const shouldCapture = hoveredZones > 0 || isDraggingOrb || modalOpen;
  window.tianji.setIgnoreMouseEvents(!shouldCapture);
}

document.querySelectorAll(".interactive-zone").forEach((zone) => {
  zone.addEventListener("mouseenter", () => {
    if (leaveTimer !== null) {
      window.clearTimeout(leaveTimer);
      leaveTimer = null;
    }
    hoveredZones += 1;
    updateIgnoreMouse();
  });
  zone.addEventListener("mouseleave", () => {
    hoveredZones = Math.max(0, hoveredZones - 1);
    if (hoveredZones === 0) {
      leaveTimer = window.setTimeout(() => {
        leaveTimer = null;
        updateIgnoreMouse();
      }, 90);
    }
  });
});

// Orb click + drag
let dragStartX = 0;
let dragStartY = 0;
let orbStartLeft = 0;
let orbStartTop = 0;
let dragMoved = false;

orbContainer.addEventListener("pointerdown", (e) => {
  if ((e.target as HTMLElement).id === "drawer-toggle-btn") return;
  isDraggingOrb = true;
  dragMoved = false;
  dragStartX = e.clientX;
  dragStartY = e.clientY;
  const rect = orbContainer.getBoundingClientRect();
  orbStartLeft = rect.left;
  orbStartTop = rect.top;
  orbContainer.setPointerCapture(e.pointerId);
  updateIgnoreMouse();
});

orbContainer.addEventListener("pointermove", (e) => {
  if (!isDraggingOrb) {
    const rect = orbContainer.getBoundingClientRect();
    const nx = (e.clientX - (rect.left + rect.width / 2)) / (rect.width / 2);
    const ny = (e.clientY - (rect.top + rect.height / 2)) / (rect.height / 2);
    astrolabe.setPointerTilt(nx, ny);
    avatarStage?.setPointerTilt(nx, ny);
    return;
  }
  const dx = e.clientX - dragStartX;
  const dy = e.clientY - dragStartY;
  if (Math.hypot(dx, dy) > 5) dragMoved = true;
  const nextLeft = Math.max(12, Math.min(window.innerWidth - 158, orbStartLeft + dx));
  const nextTop = Math.max(12, Math.min(window.innerHeight - 168, orbStartTop + dy));
  orbContainer.style.left = `${nextLeft}px`;
  orbContainer.style.top = `${nextTop}px`;
  orbContainer.style.right = "auto";
  orbContainer.style.bottom = "auto";
});

orbContainer.addEventListener("pointerleave", () => {
  astrolabe.setPointerTilt(0, 0);
});

orbContainer.addEventListener("pointerup", (e) => {
  if (!isDraggingOrb) return;
  isDraggingOrb = false;
  orbContainer.releasePointerCapture(e.pointerId);
  updateIgnoreMouse();
  if (!dragMoved) {
    void toggleAwaken();
  }
});

drawerToggleBtn.addEventListener("click", (e) => {
  e.stopPropagation();
  toggleDrawer();
});

btnCloseDrawer.addEventListener("click", () => {
  hideDrawer();
});

btnTestArray.addEventListener("click", () => {
  triggerDemoSpiritArray();
});

btnHideTray.addEventListener("click", () => {
  hideDrawer();
  hoveredZones = 0;
  window.tianji.setIgnoreMouseEvents(true);
  window.tianji.hideOverlay();
});

// Subtle 3D tilt + paper sheen tracking on the Xuan-paper scroll
let scrollInputFocused = false;
scrollDrawer.addEventListener("focusin", (e) => {
  const tag = (e.target as HTMLElement)?.tagName;
  if (tag === "INPUT" || tag === "SELECT" || tag === "TEXTAREA") {
    scrollInputFocused = true;
    scrollDrawer.style.setProperty("--tilt-x", "0deg");
    scrollDrawer.style.setProperty("--tilt-y", "0deg");
  }
});
scrollDrawer.addEventListener("focusout", () => {
  scrollInputFocused = false;
});
scrollStage.addEventListener("pointermove", (e) => {
  if (scrollInputFocused) return;
  const rect = scrollDrawer.getBoundingClientRect();
  const px = (e.clientX - rect.left) / Math.max(1, rect.width);
  const py = (e.clientY - rect.top) / Math.max(1, rect.height);
  const rx = (0.5 - py) * 4.4;
  const ry = (px - 0.5) * 4.4;
  scrollDrawer.style.setProperty("--tilt-x", `${rx.toFixed(2)}deg`);
  scrollDrawer.style.setProperty("--tilt-y", `${ry.toFixed(2)}deg`);
  scrollDrawer.style.setProperty("--sheen-x", `${Math.round(px * 100)}%`);
  scrollDrawer.style.setProperty("--sheen-y", `${Math.round(py * 100)}%`);
});
scrollStage.addEventListener("pointerleave", () => {
  scrollDrawer.style.setProperty("--tilt-x", "0deg");
  scrollDrawer.style.setProperty("--tilt-y", "0deg");
});

// Ink-bleed ripple micro-interaction on Guofeng buttons
document.addEventListener("click", (e) => {
  const btn = (e.target as HTMLElement)?.closest(
    ".pill-btn, .tab-btn, .icon-btn, .send-btn"
  ) as HTMLElement | null;
  if (!btn || (btn as HTMLButtonElement).disabled) return;
  const rect = btn.getBoundingClientRect();
  const size = Math.max(rect.width, rect.height) * 0.9;
  const ripple = document.createElement("span");
  ripple.className = "ink-ripple";
  ripple.style.width = `${size}px`;
  ripple.style.height = `${size}px`;
  ripple.style.left = `${e.clientX - rect.left - size / 2}px`;
  ripple.style.top = `${e.clientY - rect.top - size / 2}px`;
  btn.appendChild(ripple);
  window.setTimeout(() => ripple.remove(), 600);
});

document.querySelectorAll(".tab-btn").forEach((btn) => {
  btn.addEventListener("click", () => {
    const tab = (btn as HTMLButtonElement).dataset.tab;
    if (tab) switchTab(tab);
  });
});

btnAwaken.addEventListener("click", () => void toggleAwaken());

btnWakeToggle.addEventListener("click", async () => {
  const nextEnabled = !currentConfig.wakeWordEnabled;
  const saved = await window.tianji.saveConfig({ wakeWordEnabled: nextEnabled });
  applyConfigToUi(saved);
  if (nextEnabled && currentState === "dormant" && !isKilledState) {
    void wakeListener.resume(saved.wakePhrases);
  } else if (!nextEnabled) {
    wakeListener.pause();
    updateDormantPillLabel();
  }
});

btnMute.addEventListener("click", () => {
  if (openaiVoiceActive) {
    openaiMuted = !openaiMuted;
    btnMute.textContent = openaiMuted ? "Micro: Tắt" : "Micro: Mở";
    btnMute.classList.toggle("danger", openaiMuted);
    if (openaiMuted) {
      wakeListener.pause();
    } else if (currentState !== "speaking") {
      wakeListener.setMode("command");
      void wakeListener.resume(currentConfig.wakePhrases);
    }
    return;
  }
  const muted = liveClient.toggleMicMute();
  btnMute.textContent = muted ? "Micro: Tắt" : "Micro: Mở";
  btnMute.classList.toggle("danger", muted);
});

btnVision.addEventListener("click", () => {
  if (openaiVoiceActive) {
    if (!activeProviderSupportsVision() && currentConfig.skydiveMode === "off") {
      showNotice("Hãy bật Chế độ Skydive (hoặc 'Model hỗ trợ nhìn ảnh màn hình') trong tab Linh Thạch trước khi mở Thiên Nhãn.");
      return;
    }
    openaiVisionOn = !openaiVisionOn;
    overlayCanvas.setVisionActive(openaiVisionOn);
    btnVision.classList.toggle("active-jade", openaiVisionOn);
    btnVision.textContent = openaiVisionOn ? "Thiên Nhãn: Bật" : "Thiên Nhãn";
    return;
  }
  liveClient.toggleScreenVision(currentConfig.screenVisionFpsMs);
});

btnKill.addEventListener("click", () => {
  void window.tianji.tripKillSwitch("Chủ nhân nhấn nút Phong Ấn");
});

btnUnseal.addEventListener("click", async () => {
  await window.tianji.resetSafety();
  isKilledState = false;
  safetyBanner.classList.add("hidden");
  setAssistantState(liveClient.isConnected() ? "listening" : "dormant");
  showNotice("Đã gỡ phong ấn an toàn.");
});

textInputForm.addEventListener("submit", async (e) => {
  e.preventDefault();
  const value = textCommandInput.value.trim();
  if (!value) return;
  textCommandInput.value = "";

  if (liveClient.isConnected()) {
    try {
      await liveClient.sendTextImmediate(value);
    } catch (err) {
      showNotice(err instanceof Error ? err.message : "Không gửi được lệnh.");
    }
    return;
  }

  await runProviderTextTurn(value);
});

selectLlmProvider.addEventListener("change", () => {
  syncProviderVisibility(selectLlmProvider.value as LlmProvider);
});

btnRefreshLocalModels.addEventListener("click", () => {
  void refreshLocalOllamaUi();
});

async function refreshMicDevices(): Promise<void> {
  if (!selectMicDevice) return;
  try {
    const saved = currentConfig.micDeviceId || "";
    selectMicDevice.innerHTML = "";
    const defOpt = document.createElement("option");
    defOpt.value = "";
    defOpt.textContent = "Mặc định Windows";
    selectMicDevice.appendChild(defOpt);
    if (window.tianji.listAudioInputs) {
      const nativeMics = await window.tianji.listAudioInputs();
      for (const m of nativeMics) {
        const opt = document.createElement("option");
        opt.value = m.id;
        opt.textContent = m.isDefault ? `${m.label} (mặc định)` : m.label;
        selectMicDevice.appendChild(opt);
      }
    }
    selectMicDevice.value = Array.from(selectMicDevice.options).some((o) => o.value === saved)
      ? saved
      : "";
  } catch {
    // Ignore enumeration errors
  }
}

btnRefreshMics?.addEventListener("click", () => {
  void refreshMicDevices();
});
void refreshMicDevices();

// 1-click OpenAI-Compatible provider preset chips
openaiPresetChips?.querySelectorAll<HTMLButtonElement>(".chip-btn").forEach((chip) => {
  chip.addEventListener("click", () => {
    const url = chip.dataset.url;
    const model = chip.dataset.model;
    if (url) inputOpenaiUrl.value = url;
    if (model) inputOpenaiModel.value = model;
    showNotice(`Đã điền mẫu ${chip.textContent} — nhập API Key (nếu cần) rồi nhấn Lưu Linh Thạch.`);
  });
});

// Hardware profile & universal STT bootstrapper
async function refreshHardwareProfile(): Promise<void> {
  if (!hardwareProfileStatus) return;
  try {
    const [hw, sttStatus] = await Promise.all([
      window.tianji.getHardwareProfile?.(),
      window.tianji.getLocalSttStatus()
    ]);
    if (hw) {
      const recLabel =
        hw.recommendedStt === "accurate_turbo"
          ? "CUDA Turbo + Zipformer"
          : hw.recommendedStt === "zipformer_vi"
          ? "Zipformer-30M-VI CPU (~46ms)"
          : "Whisper CPU Small";
      hardwareProfileStatus.textContent = `${hw.summary} · Gợi ý: ${recLabel}`;
    }
    if (btnInstallUniversalStt) {
      if (sttStatus.available && sttStatus.vadAvailable) {
        btnInstallUniversalStt.textContent = "Gói giọng nói phổ thông: Đã sẵn sàng ✓";
        btnInstallUniversalStt.disabled = true;
      } else {
        btnInstallUniversalStt.textContent = "Tải gói giọng nói phổ thông (~45 MB · mọi PC)";
        btnInstallUniversalStt.disabled = false;
      }
    }
  } catch {
    hardwareProfileStatus.textContent = "Chế độ tự thích ứng mọi cấu hình CPU/GPU.";
  }
}
void refreshHardwareProfile();

btnInstallUniversalStt?.addEventListener("click", async () => {
  if (!window.tianji.installUniversalStt) return;
  btnInstallUniversalStt.disabled = true;
  btnInstallUniversalStt.textContent = "Đang tải gói phổ thông...";
  try {
    const res = await window.tianji.installUniversalStt();
    showNotice(res.message);
    void refreshHardwareProfile();
  } catch (err) {
    showNotice(err instanceof Error ? err.message : "Lỗi tải gói giọng nói phổ thông.");
    btnInstallUniversalStt.disabled = false;
    btnInstallUniversalStt.textContent = "Thử tải lại gói giọng nói phổ thông";
  }
});

window.tianji.onSttInstallProgress?.((msg) => {
  if (hardwareProfileStatus && msg) {
    hardwareProfileStatus.textContent = msg;
  }
});

// Anthropic Claude handlers
btnClearAnthropicKey?.addEventListener("click", async () => {
  const saved = await window.tianji.saveConfig({ clearAnthropicApiKey: true });
  applyConfigToUi(saved);
  showNotice("Đã xóa Anthropic API Key.");
});

btnTestAnthropic?.addEventListener("click", async () => {
  const saved = await window.tianji.saveConfig({
    llmProvider: "anthropic",
    anthropicBaseUrl: inputAnthropicUrl?.value.trim() || "https://api.anthropic.com",
    anthropicModel: inputAnthropicModel?.value.trim() || "claude-sonnet-4-5",
    anthropicApiKey: inputAnthropicKey?.value.trim() || undefined,
    anthropicSupportsVision: toggleAnthropicVision?.checked ?? true
  });
  if (inputAnthropicKey) inputAnthropicKey.value = "";
  applyConfigToUi(saved);
  btnTestAnthropic.disabled = true;
  btnTestAnthropic.textContent = "Đang kiểm tra Claude...";
  try {
    const res = await window.tianji.testAnthropicConnection?.();
    if (res) showNotice(res.message);
  } catch (err) {
    showNotice(err instanceof Error ? err.message : "Lỗi kiểm tra kết nối Claude.");
  } finally {
    btnTestAnthropic.disabled = false;
    btnTestAnthropic.textContent = "Kiểm tra kết nối Claude";
  }
});

selectAvatarMode?.addEventListener("change", async () => {
  const mode = (selectAvatarMode.value as AvatarMode) || "maiden_25d";
  applyAvatarMode(mode);
  const saved = await window.tianji.saveConfig({ avatarMode: mode });
  currentConfig = saved;
});

btnLoadVrm?.addEventListener("click", () => {
  inputVrmFile?.click();
});

inputVrmFile?.addEventListener("change", async () => {
  const file = inputVrmFile.files?.[0];
  if (!file || !avatarStage) return;
  try {
    const name = await avatarStage.loadVrmFile(file);
    if (vrmFileStatus) vrmFileStatus.textContent = name;
    if (selectAvatarMode) selectAvatarMode.value = "vrm_3d";
    applyAvatarMode("vrm_3d");
    await window.tianji.saveConfig({ avatarMode: "vrm_3d" });
    showNotice(`Đã nạp nhân vật 3D VRM: ${name}`);
  } catch (err) {
    showNotice(err instanceof Error ? err.message : "Không nạp được file .vrm.");
  }
});

btnOpenExtension?.addEventListener("click", async () => {
  try {
    const res = await window.tianji.openExtensionFolder?.();
    showNotice(res?.message || "Mở chrome://extensions → Load unpacked → chọn thư mục browser-extension.");
  } catch (err) {
    showNotice(err instanceof Error ? err.message : "Không mở được thư mục Extension.");
  }
});

btnLaunchCdp.addEventListener("click", async () => {
  btnLaunchCdp.disabled = true;
  btnLaunchCdp.textContent = "Đang mở Chrome...";
  try {
    const res = await window.tianji.launchDebugBrowser();
    showNotice(res.message);
    void refreshMemoryCdpOverview();
  } catch (err) {
    showNotice(err instanceof Error ? err.message : "Không mở được Chrome Skydive.");
  } finally {
    btnLaunchCdp.disabled = false;
    btnLaunchCdp.textContent = "Chrome CDP";
  }
});

btnTestLocalOllama.addEventListener("click", async () => {
  const saved = await window.tianji.saveConfig({
    llmProvider: selectLlmProvider.value as LlmProvider,
    localModel: selectLocalModel.value || "qwen2.5:3b",
    localSupportsTools: toggleLocalTools.checked,
    localSupportsVision: toggleLocalVision.checked
  });
  applyConfigToUi(saved);

  btnTestLocalOllama.disabled = true;
  btnTestLocalOllama.textContent = "Đang kiểm tra...";
  try {
    const res = await window.tianji.testLocalOllamaConnection();
    localOllamaStatusEl.textContent = res.message;
    showNotice(res.message);
  } catch (err) {
    showNotice(err instanceof Error ? err.message : "Lỗi kiểm tra Ollama cục bộ.");
  } finally {
    btnTestLocalOllama.disabled = false;
    btnTestLocalOllama.textContent = "Kiểm tra kết nối PC (Ollama)";
  }
});

btnClearOpenaiKey.addEventListener("click", async () => {
  const saved = await window.tianji.saveConfig({ clearOpenaiApiKey: true });
  applyConfigToUi(saved);
  showNotice("Đã xóa OpenAI-Compatible API Key.");
});

btnTestOpenai.addEventListener("click", async () => {
  const saved = await window.tianji.saveConfig({
    llmProvider: selectLlmProvider.value as LlmProvider,
    openaiBaseUrl: inputOpenaiUrl.value.trim(),
    openaiModel: inputOpenaiModel.value.trim() || "qwen2.5:7b",
    openaiApiKey: inputOpenaiKey.value.trim() || undefined,
    openaiSupportsTools: toggleOpenaiTools.checked,
    openaiSupportsVision: toggleOpenaiVision.checked
  });
  inputOpenaiKey.value = "";
  applyConfigToUi(saved);

  btnTestOpenai.disabled = true;
  btnTestOpenai.textContent = "Đang kiểm tra...";
  try {
    const res = await window.tianji.testOpenAIConnection();
    showNotice(res.message);
  } catch (err) {
    showNotice(err instanceof Error ? err.message : "Lỗi kiểm tra kết nối LLM.");
  } finally {
    btnTestOpenai.disabled = false;
    btnTestOpenai.textContent = "Kiểm tra kết nối LLM";
  }
});

toggleEtherealVoice.addEventListener("change", () => {
  liveClient.setEtherealVoiceEffect(toggleEtherealVoice.checked);
  ttsPlayer.setEtherealEffect(toggleEtherealVoice.checked);
});

btnPreviewVoice.addEventListener("click", () => {
  const chosen = selectVoicePreset.value;
  if (!isEdgeVoiceId(chosen)) {
    showNotice("Giọng Gemini Live này chỉ nghe khi kết nối phiên Live API (cần quota gemini-live-1).");
    return;
  }
  const style = selectVoiceStyle.value;
  const sample =
    style === "guofeng_zh"
      ? "天机系统已就绪，请主人吩咐。"
      : style === "guofeng_bilingual"
      ? "天机在此 — Hệ thống Thiên Cơ đã sẵn sàng."
      : inputReadyGreeting.value.trim() || DEFAULT_READY_GREETING;
  ttsPlayer.stop();
  void ttsPlayer.enqueue(sample, chosen);
});

btnSaveSettings.addEventListener("click", async () => {
  const saved = await window.tianji.saveConfig({
    llmProvider: selectLlmProvider.value as LlmProvider,
    localModel: selectLocalModel.value || "qwen2.5:3b",
    localSupportsTools: toggleLocalTools.checked,
    localSupportsVision: toggleLocalVision.checked,
    skydiveMode: selectSkydiveMode.value as SkydiveMode,
    sttModel: selectSttModel.value as SttModelPref,
    micDeviceId: selectMicDevice?.value ?? "",
    neuralAudioFilter: toggleNeuralAudioFilter?.checked ?? true,
    avatarMode: (selectAvatarMode?.value as AvatarMode) || "maiden_25d",
    apiKey: inputApiKey.value.trim() || undefined,
    geminiModel: inputGeminiModel?.value.trim() || "gemini-3.5-flash",
    openaiBaseUrl: inputOpenaiUrl.value.trim(),
    openaiModel: inputOpenaiModel.value.trim() || "qwen2.5:7b",
    openaiApiKey: inputOpenaiKey.value.trim() || undefined,
    openaiSupportsTools: toggleOpenaiTools.checked,
    openaiSupportsVision: toggleOpenaiVision.checked,
    anthropicBaseUrl: inputAnthropicUrl?.value.trim() || "https://api.anthropic.com",
    anthropicModel: inputAnthropicModel?.value.trim() || "claude-sonnet-4-5",
    anthropicApiKey: inputAnthropicKey?.value.trim() || undefined,
    anthropicSupportsVision: toggleAnthropicVision?.checked ?? true,
    voice: selectVoicePreset.value || "zh-CN-XiaoxiaoNeural",
    voiceStyle: selectVoiceStyle.value as VoiceStyle,
    etherealVoiceEffect: toggleEtherealVoice.checked,
    thinkingLevel: selectThinking.value as ThinkingLevel,
    screenVisionFpsMs: Number(inputVisionInterval.value) || 1500,
    sfxEnabled: toggleSfx.checked,
    confirmSensitiveActions: toggleConfirm.checked,
    autoLaunch: toggleAutolaunch.checked,
    startHidden: toggleStartHidden.checked,
    wakeWordEnabled: toggleWakeWord.checked,
    wakePhrases: parseWakePhrases(inputWakePhrases.value),
    readyGreeting: inputReadyGreeting.value.trim() || DEFAULT_READY_GREETING,
    autoGreetOnAwaken: toggleAutoGreet.checked,
    autoSleepSeconds: Math.max(0, Math.min(600, Number(inputAutoSleep.value) || 0))
  });
  inputApiKey.value = "";
  inputOpenaiKey.value = "";
  if (inputAnthropicKey) inputAnthropicKey.value = "";
  applyConfigToUi(saved);
  const micChanged = wakeListener.configureAudio(
    saved.micDeviceId || "",
    saved.neuralAudioFilter ?? true
  );
  if (saved.wakeWordEnabled && currentState === "dormant" && !isKilledState) {
    if (micChanged && wakeListener.isRunning()) {
      wakeListener.pause();
    }
    void wakeListener.resume(saved.wakePhrases);
  } else if (!saved.wakeWordEnabled) {
    wakeListener.pause();
    updateDormantPillLabel();
  }
  sfx.playActionPulse();
  showNotice("Đã lưu cấu hình Linh Thạch.");
});

btnClearKey.addEventListener("click", async () => {
  const saved = await window.tianji.saveConfig({ clearApiKey: true });
  applyConfigToUi(saved);
  showNotice("Đã xóa API Key lưu cục bộ.");
});

btnQuitApp.addEventListener("click", () => {
  window.tianji.quit();
});

// Confirmation Seal Modal handlers
function resolveConfirm(approved: boolean): void {
  if (!activeConfirmId) return;
  const id = activeConfirmId;
  activeConfirmId = null;
  confirmModal.classList.add("hidden");
  window.tianji.respondConfirmation(id, approved);
  updateIgnoreMouse();
}

btnConfirmApprove.addEventListener("click", () => resolveConfirm(true));
btnConfirmDeny.addEventListener("click", () => resolveConfirm(false));

// Main process IPC subscriptions
window.tianji.onHighlight((payload) => {
  overlayCanvas.addHighlight(payload);
  if (payload.style === "warn") sfx.playKillSeal();
  else sfx.playActionPulse();
});

window.tianji.onConfirmRequest((req: ConfirmationRequest) => {
  activeConfirmId = req.id;
  confirmTitle.textContent = req.title;
  confirmDetail.textContent = req.detail;
  confirmCode.textContent = req.actionSummary;
  confirmModal.classList.remove("hidden");
  sfx.playConfirmBell();
  updateIgnoreMouse();
});

window.tianji.onToggleListen(() => {
  void toggleAwaken();
});

window.tianji.onSafetyKilled((status) => {
  isKilledState = true;
  openaiVoiceActive = false;
  openaiBusy = false;
  wakeListener.setMode("wake");
  wakeListener.pause();
  ttsPlayer.stop();
  clearAutoSleepTimer();
  sfx.playKillSeal();
  overlayCanvas.triggerKillFlash();
  safetyBannerText.textContent = `Đã phong ấn: ${status.reason ?? "Khẩn cấp"}`;
  safetyBanner.classList.remove("hidden");
  setAssistantState("killed");
  if (liveClient.isConnected()) {
    void liveClient.disconnect().then(() => setAssistantState("killed"));
  }
});

window.tianji.onOpenDrawer(() => {
  showDrawer();
});

window.tianji.onBackgroundBoot((isBg) => {
  if (isBg) {
    hideDrawer();
    hoveredZones = 0;
    window.tianji.setIgnoreMouseEvents(true);
  }
});

window.tianji.onConfigUpdated((cfg) => {
  applyConfigToUi(cfg);
  showNotice(
    cfg.llmProvider === "local_pc"
      ? `Đã chuyển sang PC Cục bộ (${cfg.localModel})`
      : cfg.llmProvider === "openai_compatible"
      ? `Đã chuyển sang OpenAI-Compatible (${cfg.openaiModel})`
      : cfg.llmProvider === "anthropic"
      ? `Đã chuyển sang Anthropic Claude (${cfg.anthropicModel || "claude-sonnet-4-5"})`
      : `Đã chuyển sang Gemini API (${cfg.geminiModel || "gemini-3.5-flash"})`
  );
});

window.tianji.onAgentProgress((status) => {
  if (status && currentState === "acting") {
    sessionSubtitle.textContent = status;
  }
});

window.tianji.onSpeechChunk((sentence) => {
  if (!sentence || isKilledState) return;
  streamedChunkCount += 1;
  speakAssistantText(sentence);
});

window.tianji.onTelemetryUpdated((summary) => {
  updateTelemetryStrip(summary);
});

// Bootstrap
(async () => {
  const cfg = await window.tianji.getConfig();
  applyConfigToUi(cfg);
  setAssistantState("dormant");
  // Pre-warm Xiaoxiao greeting once so wake replies in 0ms!
  if (isEdgeVoiceId(cfg.voice)) {
    const warmText =
      cfg.voiceStyle === "guofeng_zh"
        ? "天机系统已就绪，请主人吩咐。"
        : cfg.readyGreeting;
    ttsPlayer.prewarm(warmText, cfg.voice);
  }
  if (!cfg.hasApiKey && cfg.llmProvider === "gemini" && !cfg.startHidden) {
    showDrawer();
  }
  updateIgnoreMouse();
})();
