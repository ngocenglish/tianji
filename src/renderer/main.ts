import "./tauriBridge";
import type {
  AssistantState,
  AvatarMode,
  ConfirmationRequest,
  LlmProvider,
  TianjiConfig
} from "../shared/types";
import {
  buildWakeGreeting,
  DEFAULT_READY_GREETING,
  DEFAULT_WAKE_PHRASES,
  type WakeGreetingPayload
} from "../shared/wakeMatcher";
import { Armillary3DOrb } from "./armillary3d";
import { GuofengAvatarStage } from "./guofengAvatar";
import { TianjiLiveClient, type TranscriptEntry } from "./liveClient";
import { setupOrbInteraction } from "./orbInteraction";
import { OverlayCanvas } from "./overlayCanvas";
import { createSettingsController } from "./settingsController";
import { sfx } from "./sfx";
import { TranscriptView } from "./transcriptView";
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
  sttModel: "tinyasr_vi",
  micDeviceId: "",
  neuralAudioFilter: true,
  avatarMode: "maiden_25d",
  hasApiKey: false,
  maskedApiKey: "",
  geminiModel: "gemini-2.5-flash",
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
  grounderBaseUrl: "",
  hasGrounderApiKey: false,
  maskedGrounderApiKey: "",
  grounderModel: "",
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
let speechSynthPlaying = false;
let streamedChunkCount = 0;
let currentState: AssistantState = "dormant";
let wakeStatus: WakeListenerStatus = "off";
let wakeProgress = 0;
let wakeResumeTimer: number | null = null;
let autoSleepTimer: number | null = null;
let hasGreetedOnce = false;
let awaitingVoiceConfirm = false;
let isKilledState = false;
let activeConfirmId: string | null = null;
let lastKnownProvider: LlmProvider = currentConfig.llmProvider;

const overlayCanvas = new OverlayCanvas(overlayCanvasEl);
const astrolabe = new Armillary3DOrb(astrolabeCanvasEl);
const avatarStage = maidenCanvasEl ? new GuofengAvatarStage(maidenCanvasEl, vrmCanvasEl) : null;
const transcriptView = new TranscriptView(
  transcriptFeed,
  telemetryStrip,
  () => currentConfig.voiceStyle
);

const orbInteraction = setupOrbInteraction({
  orbContainer,
  scrollStage,
  scrollDrawer,
  confirmModal,
  astrolabe,
  avatarStage,
  onOrbTap: () => {
    void toggleAwaken();
  }
});

function updateIgnoreMouse(): void {
  orbInteraction.updateIgnoreMouse();
}

function applyAvatarMode(mode: AvatarMode): void {
  orbContainer.classList.toggle("mode-maiden", mode === "maiden_25d");
  orbContainer.classList.toggle("mode-vrm", mode === "vrm_3d");
  astrolabeCanvasEl.classList.toggle("hidden", mode !== "orb_3d");
  avatarStage?.setMode(mode);
  orbInteraction.syncScrollStagePlacement();
}

function isTtsSpeaking(): boolean {
  return ttsPlayer.isPlaying() || speechSynthPlaying;
}

function handleTtsSpeakingChange(speaking: boolean): void {
  // Hard echo guard: mute native WASAPI mic while assistant speaks + 250ms tail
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
    handleTtsSpeakingChange(speaking);
  },
  onError: (msg) => {
    showNotice(`Giọng Xiaoxiao: ${msg}`, "error");
  }
});

function showDrawer(): void {
  scrollStage.classList.remove("hidden");
  void refreshMemoryCdpOverview();
  updateIgnoreMouse();
}

async function refreshMemoryCdpOverview(): Promise<void> {
  await settingsController.refreshMemoryCdpOverview();
}

function updateTelemetryStrip(summary: {
  turns: number;
  lastSttMs?: number;
  lastLlmMs?: number;
  lastTotalMs?: number;
  lastToolCount?: number;
}): void {
  transcriptView.updateTelemetry(summary);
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

let noticeTimer: number | null = null;

function showNotice(text: string, tone: "info" | "success" | "error" = "info"): void {
  if (noticeTimer !== null) {
    window.clearTimeout(noticeTimer);
    noticeTimer = null;
  }
  noticeBanner.textContent = text;
  noticeBanner.classList.remove("hidden", "error", "success");
  if (tone === "error") noticeBanner.classList.add("error");
  else if (tone === "success") noticeBanner.classList.add("success");

  const ttl = tone === "error" ? 7000 : 5000;
  noticeTimer = window.setTimeout(() => {
    noticeTimer = null;
    if (noticeBanner.textContent === text) {
      noticeBanner.classList.add("hidden");
    }
  }, ttl);
}

noticeBanner.addEventListener("click", () => {
  if (noticeTimer !== null) {
    window.clearTimeout(noticeTimer);
    noticeTimer = null;
  }
  noticeBanner.classList.add("hidden");
});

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
    if (!("speechSynthesis" in window)) {
      queueMicrotask(() => {
        speechSynthPlaying = false;
        handleTtsSpeakingChange(false);
      });
      return;
    }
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
    utter.onstart = () => {
      speechSynthPlaying = true;
      handleTtsSpeakingChange(true);
    };
    const onDone = () => {
      speechSynthPlaying = false;
      handleTtsSpeakingChange(false);
    };
    utter.onend = onDone;
    utter.onerror = onDone;
    speechSynthPlaying = true;
    handleTtsSpeakingChange(true);
    window.speechSynthesis.speak(utter);
  } catch {
    speechSynthPlaying = false;
    queueMicrotask(() => handleTtsSpeakingChange(false));
  }
}

function consumeWakeGreeting(): { isFirst: boolean; payload: WakeGreetingPayload } {
  const isFirst = !hasGreetedOnce;
  hasGreetedOnce = true;
  return {
    isFirst,
    payload: buildWakeGreeting(isFirst, currentConfig.voiceStyle, currentConfig.readyGreeting)
  };
}

function speakWakeGreeting(payload?: WakeGreetingPayload): void {
  const resolved =
    payload ??
    buildWakeGreeting(!hasGreetedOnce, currentConfig.voiceStyle, currentConfig.readyGreeting);
  speakAssistantText(resolved.spoken);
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
  pendingSingleTurnEnd = false;
  awaitingVoiceConfirm = false;
  speechSynthPlaying = false;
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
    return currentConfig.geminiModel || "gemini-2.5-flash";
  return currentConfig.openaiModel;
}

function activeProviderSupportsVision(): boolean {
  if (currentConfig.llmProvider === "local_pc") return currentConfig.localSupportsVision;
  if (currentConfig.llmProvider === "anthropic")
    return currentConfig.anthropicSupportsVision ?? true;
  return currentConfig.openaiSupportsVision;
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
    return;
  }
  if (currentConfig.llmProvider === "anthropic" && !currentConfig.hasAnthropicApiKey) {
    showNotice("Hãy nạp Anthropic API Key tại tab Linh Thạch.");
    return;
  }

  openaiBusy = true;
  awaitingVoiceConfirm = false;
  streamedChunkCount = 0;
  textInputForm.setAttribute("aria-busy", "true");
  textCommandInput.disabled = true;
  const submitBtn = textInputForm.querySelector<HTMLButtonElement>(".send-btn");
  if (submitBtn) submitBtn.disabled = true;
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
    awaitingVoiceConfirm = Boolean(res.needsConfirmation);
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
    const replyText = res.reply.trim();
    if (!res.alreadySpoken && replyText.length > 0) {
      resAlreadyQuiet = false;
      speakAssistantText(replyText);
    } else if (res.alreadySpoken || streamedChunkCount > 0) {
      resAlreadyQuiet = !isTtsSpeaking();
    }
    void refreshMemoryCdpOverview();
  } catch (err) {
    showNotice(err instanceof Error ? err.message : "Không xử lý được lệnh.", "error");
    if (openaiVoiceActive) {
      setAssistantState("listening");
    } else {
      setAssistantState("dormant");
    }
  } finally {
    openaiBusy = false;
    textInputForm.removeAttribute("aria-busy");
    textCommandInput.disabled = false;
    if (submitBtn) submitBtn.disabled = false;
    // Keep voice listening open when awaiting hands-free Yes/No confirmation!
    if (openaiVoiceActive) {
      if (awaitingVoiceConfirm) {
        pendingSingleTurnEnd = false;
        if (!isTtsSpeaking() && resAlreadyQuiet && !openaiMuted) {
          setAssistantState("listening");
          wakeListener.setMode("command");
          void wakeListener.resume(currentConfig.wakePhrases);
        }
      } else {
        if (playedMusic) {
          showNotice("Đang phát nhạc — gọi \"Tiểu Cơ\" / \"Tiểu Linh\" hoặc nhấn Alt+Space để ra lệnh tiếp.");
        }
        if (isTtsSpeaking()) {
          pendingSingleTurnEnd = true;
        } else {
          pendingSingleTurnEnd = false;
          endOpenAIVoiceSession();
        }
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
        : openaiVoiceActive
        ? `Gemini (${getActiveModelName()}) · Đang nghe`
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

function appendOrUpdateTranscript(
  entry: TranscriptEntry,
  viSubtitle?: string,
  toolsExecuted?: string[]
): void {
  transcriptView.appendOrUpdate(entry, viSubtitle, toolsExecuted);
}

const liveClient = new TianjiLiveClient(remoteAudioEl, {
  onStateChange: (state) => setAssistantState(state),
  onTranscript: (entry) => appendOrUpdateTranscript(entry),
  onAmplitude: (level) => astrolabe.setAmplitude(level),
  onError: (msg) => {
    showNotice(msg, "error");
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
    const lastId = transcriptView.getLastModelCaptionId();
    if (lastId) {
      transcriptView.attachViSubtitleIfNeeded(lastId, text);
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
      showNotice(detail, "error");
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
    if (
      !awaitingVoiceConfirm &&
      /^(tạm biệt|tạm nghỉ|nghỉ ngơi|ngủ đi|thu trận|tắt đi|thôi nhé|thôi được rồi|dừng nghe|không cần nữa|cảm ơn nhé?)\b/i.test(
        lower.trim()
      )
    ) {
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
      pendingSingleTurnEnd = false;
      awaitingVoiceConfirm = false;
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
      const { payload } = consumeWakeGreeting();
      appendOrUpdateTranscript(
        {
          id: `wake-model-${Date.now()}`,
          source: "model",
          text: payload.display,
          final: true
        },
        payload.viSubtitle
      );
      speakWakeGreeting(payload);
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

const settingsController = createSettingsController({
  getConfig: () => currentConfig,
  setConfig: (cfg) => {
    currentConfig = cfg;
  },
  getAssistantState: () => currentState,
  isKilled: () => isKilledState,
  isEdgeVoiceId,
  applyAvatarMode,
  updateWakeToggleButton,
  updateDormantPillLabel,
  setIdleSubtitle: (cfg) => {
    sessionSubtitle.textContent = cfg.wakeWordEnabled
      ? `Chờ khẩu lệnh: ${cfg.wakePhrases.join(" / ")}`
      : "Khí linh chờ lệnh · Alt+Space";
  },
  showNotice,
  liveClient,
  ttsPlayer,
  wakeListener,
  avatarStage
});

function applyConfigToUi(cfg: TianjiConfig): void {
  settingsController.applyConfigToUi(cfg);
  lastKnownProvider = cfg.llmProvider;
}

async function startVoiceCommandSession(
  greetingOverride?: WakeGreetingPayload,
  noticeText?: string
): Promise<void> {
  pendingSingleTurnEnd = false;
  awaitingVoiceConfirm = false;
  openaiBusy = false;
  await window.tianji.resetChatHistory();
  // Siri / Google Auto Media Ducking: pause speaker music while listening to prevent mic bleed!
  lastMediaControlled = false;
  void window.tianji.duckMedia?.();
  openaiVoiceActive = true;
  openaiMuted = false;
  setAssistantState("listening");
  const modeLabel =
    currentConfig.llmProvider === "local_pc"
      ? `PC Cục bộ (${getActiveModelName()})`
      : currentConfig.llmProvider === "gemini"
      ? `Gemini (${getActiveModelName()})`
      : currentConfig.llmProvider === "anthropic"
      ? `Claude (${getActiveModelName()})`
      : `LLM (${getActiveModelName()})`;
  appendOrUpdateTranscript({
    id: `sys-oai-${Date.now()}`,
    source: "system",
    text: noticeText ?? `Đã kết nối chế độ ${modeLabel} + nghe tiếng Việt offline.`,
    final: true
  });
  if (currentConfig.autoGreetOnAwaken) {
    const payload = greetingOverride ?? consumeWakeGreeting().payload;
    appendOrUpdateTranscript(
      {
        id: `wake-model-${Date.now()}`,
        source: "model",
        text: payload.display,
        final: true
      },
      payload.viSubtitle
    );
    speakWakeGreeting(payload);
  } else {
    wakeListener.setMode("command");
    void wakeListener.resume(currentConfig.wakePhrases);
  }
  resetAutoSleepTimer();
}

async function awakenWithGreeting(heardPhrase?: string): Promise<void> {
  if (isAnySessionActive()) return;
  if (wakeResumeTimer !== null) {
    window.clearTimeout(wakeResumeTimer);
    wakeResumeTimer = null;
  }
  wakeListener.pause();
  isKilledState = false;
  pendingSingleTurnEnd = false;
  awaitingVoiceConfirm = false;
  safetyBanner.classList.add("hidden");
  await window.tianji.resetSafety();

  if (
    isLocalOrOpenAiProvider(currentConfig.llmProvider) ||
    (currentConfig.llmProvider === "gemini" && isEdgeVoiceId(currentConfig.voice))
  ) {
    await startVoiceCommandSession();
    return;
  }

  const { isFirst, payload } = consumeWakeGreeting();
  try {
    const useEdgeTts = isEdgeVoiceId(currentConfig.voice);
    await liveClient.connect(
      currentConfig.screenVisionFpsMs,
      currentConfig.etherealVoiceEffect,
      useEdgeTts
    );
    if (currentConfig.autoGreetOnAwaken && liveClient.isConnected()) {
      await liveClient.sendWakeGreeting(
        payload.display,
        heardPhrase,
        currentConfig.voiceStyle,
        isFirst
      );
    }
    resetAutoSleepTimer();
  } catch {
    await startVoiceCommandSession(
      payload,
      `Gemini Live chưa khả dụng — đã tự chuyển sang Gemini (${getActiveModelName()}) + nghe tiếng Việt offline.`
    );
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
    const isActive = el.dataset.tab === targetId;
    el.classList.toggle("active", isActive);
    el.setAttribute("aria-selected", String(isActive));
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
  orbInteraction.resetHoverZones();
  window.tianji.setIgnoreMouseEvents(true);
  window.tianji.hideOverlay();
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
      showNotice(err instanceof Error ? err.message : "Không gửi được lệnh.", "error");
    }
    return;
  }

  await runProviderTextTurn(value);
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

document.addEventListener("keydown", (e) => {
  if (e.key !== "Escape") return;
  if (!confirmModal.classList.contains("hidden")) {
    e.preventDefault();
    resolveConfirm(false);
    return;
  }
  const activeTag = (document.activeElement as HTMLElement | null)?.tagName;
  if (!scrollStage.classList.contains("hidden") && activeTag !== "SELECT") {
    hideDrawer();
  }
});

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
  btnConfirmApprove.focus();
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
    orbInteraction.resetHoverZones();
    window.tianji.setIgnoreMouseEvents(true);
  }
});

window.tianji.onConfigUpdated((cfg) => {
  const prevProvider = lastKnownProvider;
  applyConfigToUi(cfg);
  if (liveClient.isConnected() && cfg.llmProvider !== "gemini") {
    void liveClient.disconnect();
  } else if (openaiVoiceActive && currentState === "listening") {
    setAssistantState("listening");
  }
  if (cfg.llmProvider !== prevProvider) {
    showNotice(
      cfg.llmProvider === "local_pc"
        ? `Đã chuyển sang PC Cục bộ (${cfg.localModel})`
        : cfg.llmProvider === "openai_compatible"
        ? `Đã chuyển sang OpenAI-Compatible (${cfg.openaiModel})`
        : cfg.llmProvider === "anthropic"
        ? `Đã chuyển sang Anthropic Claude (${cfg.anthropicModel || "claude-sonnet-4-5"})`
        : `Đã chuyển sang Gemini API (${cfg.geminiModel || "gemini-2.5-flash"})`
    );
  }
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
