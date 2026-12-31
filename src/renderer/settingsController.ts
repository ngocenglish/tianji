import type {
  AssistantState,
  AvatarMode,
  LlmProvider,
  SkydiveMode,
  SttModelPref,
  ThinkingLevel,
  TianjiConfig,
  VoiceStyle
} from "../shared/types";
import { DEFAULT_READY_GREETING, parseWakePhrases } from "../shared/wakeMatcher";
import type { GuofengAvatarStage } from "./guofengAvatar";
import type { TianjiLiveClient } from "./liveClient";
import { sfx } from "./sfx";
import type { XiaoxiaoTtsPlayer } from "./ttsPlayer";
import type { WakeWordListener } from "./wakeListener";

export interface SettingsControllerDeps {
  getConfig: () => TianjiConfig;
  setConfig: (cfg: TianjiConfig) => void;
  getAssistantState: () => AssistantState;
  isKilled: () => boolean;
  isEdgeVoiceId: (voice: string) => boolean;
  applyAvatarMode: (mode: AvatarMode) => void;
  updateWakeToggleButton: () => void;
  updateDormantPillLabel: () => void;
  setIdleSubtitle: (cfg: TianjiConfig) => void;
  showNotice: (text: string) => void;
  liveClient: TianjiLiveClient;
  ttsPlayer: XiaoxiaoTtsPlayer;
  wakeListener: WakeWordListener;
  avatarStage: GuofengAvatarStage | null;
}

export interface SettingsController {
  applyConfigToUi: (cfg: TianjiConfig) => void;
  refreshMemoryCdpOverview: () => Promise<void>;
}

export function createSettingsController(deps: SettingsControllerDeps): SettingsController {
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
  const grounderPresetChips = document.getElementById("grounder-preset-chips") as HTMLDivElement | null;
  const inputGrounderUrl = document.getElementById("input-grounder-url") as HTMLInputElement | null;
  const inputGrounderModel = document.getElementById("input-grounder-model") as HTMLInputElement | null;
  const grounderKeyStatus = document.getElementById("grounder-key-status") as HTMLDivElement | null;
  const inputGrounderKey = document.getElementById("input-grounder-key") as HTMLInputElement | null;
  const btnClearGrounderKey = document.getElementById("btn-clear-grounder-key") as HTMLButtonElement | null;
  const selectSttModel = document.getElementById("select-stt-model") as HTMLSelectElement;
  const hardwareProfileStatus = document.getElementById("hardware-profile-status") as HTMLDivElement | null;
  const btnInstallUniversalStt = document.getElementById("btn-install-universal-stt") as HTMLButtonElement | null;
  const selectMicDevice = document.getElementById("select-mic-device") as HTMLSelectElement | null;
  const btnRefreshMics = document.getElementById("btn-refresh-mics") as HTMLButtonElement | null;
  const toggleNeuralAudioFilter = document.getElementById("toggle-neural-audio-filter") as HTMLInputElement | null;
  const memoryCdpStatus = document.getElementById("memory-cdp-status") as HTMLDivElement;
  const btnOpenExtension = document.getElementById("btn-open-extension") as HTMLButtonElement | null;
  const btnLaunchCdp = document.getElementById("btn-launch-cdp") as HTMLButtonElement;
  const selectAvatarMode = document.getElementById("select-avatar-mode") as HTMLSelectElement | null;
  const inputVrmFile = document.getElementById("input-vrm-file") as HTMLInputElement | null;
  const btnLoadVrm = document.getElementById("btn-load-vrm") as HTMLButtonElement | null;
  const vrmFileStatus = document.getElementById("vrm-file-status") as HTMLSpanElement | null;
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
      const preferred = selectLocalModel.value || status.activeModel || deps.getConfig().localModel;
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

  async function refreshMicDevices(): Promise<void> {
    if (!selectMicDevice) return;
    try {
      const saved = deps.getConfig().micDeviceId || "";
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

  async function refreshHardwareProfile(): Promise<void> {
    if (!hardwareProfileStatus) return;
    try {
      const [hw, sttStatus] = await Promise.all([
        window.tianji.getHardwareProfile?.(),
        window.tianji.getLocalSttStatus()
      ]);
      if (hw) {
        const recLabel =
          hw.recommendedStt === "tinyasr_vi"
            ? "TinyASR-VI INT4 (~39 MB, 0đ)"
            : hw.recommendedStt === "accurate_turbo"
            ? "CUDA Turbo + TinyASR"
            : hw.recommendedStt === "zipformer_vi"
            ? "Zipformer-30M-VI CPU (~46ms)"
            : "Whisper CPU Small";
        hardwareProfileStatus.textContent = `${hw.summary} · Gợi ý: ${recLabel}`;
      }
      if (btnInstallUniversalStt) {
        if (sttStatus.available && sttStatus.vadAvailable) {
          btnInstallUniversalStt.textContent = "TinyASR tiếng Việt: Đã sẵn sàng ✓";
          btnInstallUniversalStt.disabled = true;
        } else {
          btnInstallUniversalStt.textContent = "Tải TinyASR tiếng Việt (~39 MB · mọi PC · 0đ)";
          btnInstallUniversalStt.disabled = false;
        }
      }
    } catch {
      hardwareProfileStatus.textContent = "Chế độ tự thích ứng mọi cấu hình CPU/GPU.";
    }
  }

  function applyConfigToUi(cfg: TianjiConfig): void {
    deps.setConfig(cfg);
    sfx.enabled = cfg.sfxEnabled;
    selectLlmProvider.value = cfg.llmProvider;
    populateLocalModelOptions([cfg.localModel], cfg.localModel);
    toggleLocalTools.checked = cfg.localSupportsTools;
    toggleLocalVision.checked = cfg.localSupportsVision;
    syncProviderVisibility(cfg.llmProvider);
    if (inputGeminiModel) {
      inputGeminiModel.value = cfg.geminiModel || "gemini-2.5-flash";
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
    if (inputGrounderUrl) inputGrounderUrl.value = cfg.grounderBaseUrl || "";
    if (inputGrounderModel) inputGrounderModel.value = cfg.grounderModel || "";
    if (grounderKeyStatus) {
      grounderKeyStatus.textContent = cfg.hasGrounderApiKey
        ? `Đã nạp Grounder Key: ${cfg.maskedGrounderApiKey}`
        : cfg.grounderModel
        ? `Dùng ${cfg.grounderModel} (chung key OpenAI-Compatible nếu trống)`
        : "Mặc định: tự dùng API Vision / Gemini hiện có";
    }
    selectSttModel.value = cfg.sttModel || "tinyasr_vi";
    if (selectMicDevice) {
      const exists = Array.from(selectMicDevice.options).some(
        (o) => o.value === (cfg.micDeviceId || "")
      );
      if (exists) selectMicDevice.value = cfg.micDeviceId || "";
    }
    if (toggleNeuralAudioFilter) {
      toggleNeuralAudioFilter.checked = cfg.neuralAudioFilter ?? true;
    }
    const avMode = (cfg.avatarMode || "maiden_25d") as AvatarMode;
    if (selectAvatarMode) selectAvatarMode.value = avMode;
    deps.applyAvatarMode(avMode);
    deps.wakeListener.configureAudio(cfg.micDeviceId || "", cfg.neuralAudioFilter ?? true);
    selectVoiceStyle.value = cfg.voiceStyle;
    const matchingOption = Array.from(selectVoicePreset.options).find(
      (opt) => opt.value === cfg.voice
    );
    selectVoicePreset.value = matchingOption ? cfg.voice : "zh-CN-XiaoxiaoNeural";
    toggleEtherealVoice.checked = cfg.etherealVoiceEffect;
    deps.liveClient.setEtherealVoiceEffect(cfg.etherealVoiceEffect);
    deps.ttsPlayer.setEtherealEffect(cfg.etherealVoiceEffect);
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
    deps.updateWakeToggleButton();
    deps.wakeListener.updatePhrases(cfg.wakePhrases);
    if (deps.getAssistantState() === "dormant") {
      deps.setIdleSubtitle(cfg);
    }
  }

  selectLlmProvider.addEventListener("change", () => {
    syncProviderVisibility(selectLlmProvider.value as LlmProvider);
  });

  btnRefreshLocalModels.addEventListener("click", () => {
    void refreshLocalOllamaUi();
  });

  btnRefreshMics?.addEventListener("click", () => {
    void refreshMicDevices();
  });
  void refreshMicDevices();
  void refreshHardwareProfile();

  openaiPresetChips?.querySelectorAll<HTMLButtonElement>(".chip-btn").forEach((chip) => {
    chip.addEventListener("click", () => {
      const url = chip.dataset.url;
      const model = chip.dataset.model;
      if (url) inputOpenaiUrl.value = url;
      if (model) inputOpenaiModel.value = model;
      deps.showNotice(
        `Đã điền mẫu ${chip.textContent} — nhập API Key (nếu cần) rồi nhấn Lưu Linh Thạch.`
      );
    });
  });

  grounderPresetChips?.querySelectorAll<HTMLButtonElement>(".chip-btn").forEach((chip) => {
    chip.addEventListener("click", () => {
      if (inputGrounderUrl) inputGrounderUrl.value = chip.dataset.url ?? "";
      if (inputGrounderModel) inputGrounderModel.value = chip.dataset.model ?? "";
      deps.showNotice(`Đã chọn Grounder: ${chip.textContent} — nhấn Lưu Linh Thạch để áp dụng.`);
    });
  });

  btnClearGrounderKey?.addEventListener("click", async () => {
    const saved = await window.tianji.saveConfig({ clearGrounderApiKey: true });
    applyConfigToUi(saved);
    deps.showNotice("Đã xóa API Key riêng của Cloud Grounder.");
  });

  btnInstallUniversalStt?.addEventListener("click", async () => {
    if (!window.tianji.installUniversalStt) return;
    btnInstallUniversalStt.disabled = true;
    btnInstallUniversalStt.textContent = "Đang tải TinyASR...";
    try {
      const res = await window.tianji.installUniversalStt();
      deps.showNotice(res.message);
      void refreshHardwareProfile();
    } catch (err) {
      deps.showNotice(err instanceof Error ? err.message : "Lỗi tải TinyASR tiếng Việt.");
      btnInstallUniversalStt.disabled = false;
      btnInstallUniversalStt.textContent = "Thử tải lại TinyASR tiếng Việt";
    }
  });

  window.tianji.onSttInstallProgress?.((msg) => {
    if (hardwareProfileStatus && msg) {
      hardwareProfileStatus.textContent = msg;
    }
  });

  btnClearAnthropicKey?.addEventListener("click", async () => {
    const saved = await window.tianji.saveConfig({ clearAnthropicApiKey: true });
    applyConfigToUi(saved);
    deps.showNotice("Đã xóa Anthropic API Key.");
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
      if (res) deps.showNotice(res.message);
    } catch (err) {
      deps.showNotice(err instanceof Error ? err.message : "Lỗi kiểm tra kết nối Claude.");
    } finally {
      btnTestAnthropic.disabled = false;
      btnTestAnthropic.textContent = "Kiểm tra kết nối Claude";
    }
  });

  selectAvatarMode?.addEventListener("change", async () => {
    const mode = (selectAvatarMode.value as AvatarMode) || "maiden_25d";
    deps.applyAvatarMode(mode);
    const saved = await window.tianji.saveConfig({ avatarMode: mode });
    deps.setConfig(saved);
  });

  btnLoadVrm?.addEventListener("click", () => {
    inputVrmFile?.click();
  });

  inputVrmFile?.addEventListener("change", async () => {
    const file = inputVrmFile.files?.[0];
    if (!file || !deps.avatarStage) return;
    try {
      const name = await deps.avatarStage.loadVrmFile(file);
      if (vrmFileStatus) vrmFileStatus.textContent = name;
      if (selectAvatarMode) selectAvatarMode.value = "vrm_3d";
      deps.applyAvatarMode("vrm_3d");
      await window.tianji.saveConfig({ avatarMode: "vrm_3d" });
      deps.showNotice(`Đã nạp nhân vật 3D VRM: ${name}`);
    } catch (err) {
      deps.showNotice(err instanceof Error ? err.message : "Không nạp được file .vrm.");
    }
  });

  btnOpenExtension?.addEventListener("click", async () => {
    try {
      const res = await window.tianji.openExtensionFolder?.();
      deps.showNotice(
        res?.message || "Mở chrome://extensions → Load unpacked → chọn thư mục browser-extension."
      );
    } catch (err) {
      deps.showNotice(err instanceof Error ? err.message : "Không mở được thư mục Extension.");
    }
  });

  btnLaunchCdp.addEventListener("click", async () => {
    btnLaunchCdp.disabled = true;
    btnLaunchCdp.textContent = "Đang mở Chrome...";
    try {
      const res = await window.tianji.launchDebugBrowser();
      deps.showNotice(res.message);
      void refreshMemoryCdpOverview();
    } catch (err) {
      deps.showNotice(err instanceof Error ? err.message : "Không mở được Chrome Skydive.");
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
      deps.showNotice(res.message);
    } catch (err) {
      deps.showNotice(err instanceof Error ? err.message : "Lỗi kiểm tra Ollama cục bộ.");
    } finally {
      btnTestLocalOllama.disabled = false;
      btnTestLocalOllama.textContent = "Kiểm tra kết nối PC (Ollama)";
    }
  });

  btnClearOpenaiKey.addEventListener("click", async () => {
    const saved = await window.tianji.saveConfig({ clearOpenaiApiKey: true });
    applyConfigToUi(saved);
    deps.showNotice("Đã xóa OpenAI-Compatible API Key.");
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
      deps.showNotice(res.message);
    } catch (err) {
      deps.showNotice(err instanceof Error ? err.message : "Lỗi kiểm tra kết nối LLM.");
    } finally {
      btnTestOpenai.disabled = false;
      btnTestOpenai.textContent = "Kiểm tra kết nối LLM";
    }
  });

  toggleEtherealVoice.addEventListener("change", () => {
    deps.liveClient.setEtherealVoiceEffect(toggleEtherealVoice.checked);
    deps.ttsPlayer.setEtherealEffect(toggleEtherealVoice.checked);
  });

  btnPreviewVoice.addEventListener("click", () => {
    const chosen = selectVoicePreset.value;
    if (!deps.isEdgeVoiceId(chosen)) {
      deps.showNotice(
        "Giọng Gemini Live này chỉ nghe khi kết nối phiên Live API (cần quota gemini-live-1)."
      );
      return;
    }
    const style = selectVoiceStyle.value;
    const sample =
      style === "guofeng_zh"
        ? "天机系统已就绪，请主人吩咐。"
        : style === "guofeng_bilingual"
        ? "天机在此 — Hệ thống Thiên Cơ đã sẵn sàng."
        : inputReadyGreeting.value.trim() || DEFAULT_READY_GREETING;
    deps.ttsPlayer.stop();
    void deps.ttsPlayer.enqueue(sample, chosen);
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
      geminiModel: inputGeminiModel?.value.trim() || "gemini-2.5-flash",
      openaiBaseUrl: inputOpenaiUrl.value.trim(),
      openaiModel: inputOpenaiModel.value.trim() || "qwen2.5:7b",
      openaiApiKey: inputOpenaiKey.value.trim() || undefined,
      openaiSupportsTools: toggleOpenaiTools.checked,
      openaiSupportsVision: toggleOpenaiVision.checked,
      anthropicBaseUrl: inputAnthropicUrl?.value.trim() || "https://api.anthropic.com",
      anthropicModel: inputAnthropicModel?.value.trim() || "claude-sonnet-4-5",
      anthropicApiKey: inputAnthropicKey?.value.trim() || undefined,
      anthropicSupportsVision: toggleAnthropicVision?.checked ?? true,
      grounderBaseUrl: inputGrounderUrl?.value.trim() ?? "",
      grounderModel: inputGrounderModel?.value.trim() ?? "",
      grounderApiKey: inputGrounderKey?.value.trim() || undefined,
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
    if (inputGrounderKey) inputGrounderKey.value = "";
    applyConfigToUi(saved);
    const micChanged = deps.wakeListener.configureAudio(
      saved.micDeviceId || "",
      saved.neuralAudioFilter ?? true
    );
    if (saved.wakeWordEnabled && deps.getAssistantState() === "dormant" && !deps.isKilled()) {
      if (micChanged && deps.wakeListener.isRunning()) {
        deps.wakeListener.pause();
      }
      void deps.wakeListener.resume(saved.wakePhrases);
    } else if (!saved.wakeWordEnabled) {
      deps.wakeListener.pause();
      deps.updateDormantPillLabel();
    }
    sfx.playActionPulse();
    deps.showNotice("Đã lưu cấu hình Linh Thạch.");
  });

  btnClearKey.addEventListener("click", async () => {
    const saved = await window.tianji.saveConfig({ clearApiKey: true });
    applyConfigToUi(saved);
    deps.showNotice("Đã xóa API Key lưu cục bộ.");
  });

  btnQuitApp.addEventListener("click", () => {
    window.tianji.quit();
  });

  return {
    applyConfigToUi,
    refreshMemoryCdpOverview
  };
}
