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
  showNotice: (text: string, tone?: "info" | "success" | "error") => void;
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
  const localHwRecommendationEl = document.getElementById("local-hw-recommendation") as HTMLDivElement | null;
  const localModelPresetChips = document.getElementById("local-model-preset-chips") as HTMLDivElement | null;
  const selectLocalModel = document.getElementById("select-local-model") as HTMLSelectElement;
  const btnPullLocalModel = document.getElementById("btn-pull-local-model") as HTMLButtonElement | null;
  const btnRefreshLocalModels = document.getElementById("btn-refresh-local-models") as HTMLButtonElement;
  const inputLocalCustomModel = document.getElementById("input-local-custom-model") as HTMLInputElement | null;
  const btnUseCustomLocal = document.getElementById("btn-use-custom-local") as HTMLButtonElement | null;
  const selectLocalVisionModel = document.getElementById("select-local-vision-model") as HTMLSelectElement | null;
  const btnPullLocalVision = document.getElementById("btn-pull-local-vision") as HTMLButtonElement | null;
  const toggleLocalTools = document.getElementById("toggle-local-tools") as HTMLInputElement;
  const toggleLocalVision = document.getElementById("toggle-local-vision") as HTMLInputElement;
  const btnTestLocalOllama = document.getElementById("btn-test-local-ollama") as HTMLButtonElement;
  const geminiSettingsGroup = document.getElementById("gemini-settings-group") as HTMLDivElement;
  const inputGeminiModel = document.getElementById("input-gemini-model") as HTMLInputElement | null;
  const btnTestGemini = document.getElementById("btn-test-gemini") as HTMLButtonElement | null;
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

  const LOCAL_MODEL_PRESETS: Array<{ model: string; label: string }> = [
    { model: "qwen2.5:3b", label: "3B Nhẹ · 2GB" },
    { model: "qwen2.5:7b", label: "7B Khá · 5GB" },
    { model: "qwen2.5:14b", label: "14B Mạnh · 9GB" },
    { model: "qwen2.5:32b", label: "32B Pro · 20GB" },
    { model: "qwen3:8b", label: "Qwen3 8B" },
    { model: "qwen3:14b", label: "Qwen3 14B" },
    { model: "qwen3:30b-a3b", label: "Qwen3 30B MoE" }
  ];
  let installedOllamaModels: string[] = [];
  let recommendedLocalModel = "qwen2.5:3b";
  let pullingLocalModel = false;

  function syncLocalModelControls(selectedModel: string): void {
    const isInstalled = installedOllamaModels.includes(selectedModel);
    if (btnPullLocalModel && !pullingLocalModel) {
      btnPullLocalModel.textContent = isInstalled ? "Đã cài ✓" : "Tải model";
      btnPullLocalModel.disabled = isInstalled;
    }
    localModelPresetChips?.querySelectorAll<HTMLButtonElement>(".chip-btn").forEach((chip) => {
      const m = chip.dataset.model || "";
      chip.classList.toggle("active", m === selectedModel);
      const preset = LOCAL_MODEL_PRESETS.find((p) => p.model === m);
      if (preset) {
        const star = m === recommendedLocalModel ? "★ " : "";
        const tick = installedOllamaModels.includes(m) ? " ✓" : "";
        chip.textContent = `${star}${preset.label}${tick}`;
      }
    });
  }

  function syncLocalVisionControls(selectedVision: string): void {
    const isInstalled = installedOllamaModels.includes(selectedVision);
    if (btnPullLocalVision && !pullingLocalModel) {
      btnPullLocalVision.textContent = isInstalled ? "Đã cài ✓" : "Tải";
      btnPullLocalVision.disabled = isInstalled;
    }
  }

  function resolveSavableLocalModel(): string {
    const chosen = selectLocalModel.value || deps.getConfig().localModel;
    if (installedOllamaModels.length > 0 && !installedOllamaModels.includes(chosen)) {
      return deps.getConfig().localModel;
    }
    return chosen;
  }

  function populateLocalVisionOptions(installed: string[], activeVision: string): void {
    if (!selectLocalVisionModel) return;
    const visionInstalled = installed.filter((m) =>
      /vl|vision|llava|minicpm-v|gemma3/i.test(m)
    );
    const unique = Array.from(
      new Set(
        [activeVision, "qwen2.5vl:3b", "qwen2.5vl:7b", ...visionInstalled]
          .map((m) => m.trim())
          .filter((m) => m.length > 0)
      )
    );
    selectLocalVisionModel.innerHTML = "";
    for (const modelName of unique) {
      const opt = document.createElement("option");
      opt.value = modelName;
      opt.textContent = installed.includes(modelName) ? `${modelName} ✓` : modelName;
      selectLocalVisionModel.appendChild(opt);
    }
    selectLocalVisionModel.value = activeVision;
    syncLocalVisionControls(activeVision);
  }

  function populateLocalModelOptions(installed: string[], activeModel: string): void {
    installedOllamaModels = Array.from(
      new Set(installed.map((m) => m.trim()).filter((m) => m.length > 0))
    );
    selectLocalModel.innerHTML = "";

    if (installedOllamaModels.length > 0) {
      const instGroup = document.createElement("optgroup");
      instGroup.label = "Đã cài trên máy (Ollama)";
      for (const modelName of installedOllamaModels) {
        const opt = document.createElement("option");
        opt.value = modelName;
        const rec = modelName === recommendedLocalModel ? " · ★ Gợi ý" : "";
        opt.textContent = `${modelName} ✓${rec}`;
        instGroup.appendChild(opt);
      }
      selectLocalModel.appendChild(instGroup);
    }

    const suggestions = Array.from(
      new Set(
        [
          ...LOCAL_MODEL_PRESETS.map((p) => p.model),
          activeModel
        ]
          .map((m) => m.trim())
          .filter((m) => m.length > 0 && !installedOllamaModels.includes(m))
      )
    );
    if (suggestions.length > 0) {
      const sugGroup = document.createElement("optgroup");
      sugGroup.label = "Model mạnh / gợi ý (nhấn Tải để cài)";
      for (const modelName of suggestions) {
        const opt = document.createElement("option");
        opt.value = modelName;
        const preset = LOCAL_MODEL_PRESETS.find((p) => p.model === modelName);
        const rec = modelName === recommendedLocalModel ? " · ★ Gợi ý" : "";
        const label = preset ? `${modelName} (${preset.label}${rec} · chưa tải)` : `${modelName} (chưa tải)`;
        opt.textContent = label;
        sugGroup.appendChild(opt);
      }
      selectLocalModel.appendChild(sugGroup);
    }

    selectLocalModel.value = activeModel;
    syncLocalModelControls(activeModel);
  }

  async function refreshLocalOllamaUi(): Promise<void> {
    localOllamaStatusEl.textContent = "Đang kiểm tra Ollama cục bộ...";
    try {
      const status = await window.tianji.getLocalOllamaStatus();
      localOllamaStatusEl.textContent = status.message;
      let preferred = selectLocalModel.value || status.activeModel || deps.getConfig().localModel;
      if (status.running && status.models.length > 0 && !status.models.includes(preferred)) {
        preferred =
          status.models.find((m) => !/vl|vision|llava/i.test(m)) ?? status.models[0];
      }
      populateLocalModelOptions(status.models, preferred);
      populateLocalVisionOptions(
        status.models,
        selectLocalVisionModel?.value || deps.getConfig().localVisionModel || "qwen2.5vl:3b"
      );
    } catch (err) {
      localOllamaStatusEl.textContent =
        err instanceof Error ? err.message : "Không kiểm tra được trạng thái Ollama.";
    }
  }

  async function pullAndActivateModel(targetModel: string, isVision = false): Promise<void> {
    const clean = targetModel.trim();
    if (!clean) {
      deps.showNotice("Hãy nhập tên model Ollama hợp lệ.", "error");
      return;
    }
    if (!window.tianji.pullLocalOllamaModel) {
      deps.showNotice("Chưa hỗ trợ tải model Ollama trong phiên bản này.", "error");
      return;
    }
    pullingLocalModel = true;
    if (btnPullLocalModel) {
      btnPullLocalModel.disabled = true;
      btnPullLocalModel.textContent = "Đang tải...";
    }
    if (btnPullLocalVision) {
      btnPullLocalVision.disabled = true;
      btnPullLocalVision.textContent = "...";
    }
    if (btnUseCustomLocal) {
      btnUseCustomLocal.disabled = true;
      btnUseCustomLocal.textContent = "Đang tải...";
    }
    localOllamaStatusEl.textContent = `Đang tải ${clean} qua Ollama...`;
    try {
      const res = await window.tianji.pullLocalOllamaModel(clean);
      deps.showNotice(res.message, res.ok ? "success" : "error");
      localOllamaStatusEl.textContent = res.message;
      if (res.ok) {
        await refreshLocalOllamaUi();
        if (isVision) {
          populateLocalVisionOptions(installedOllamaModels, clean);
          const saved = await window.tianji.saveConfig({
            localVisionModel: clean
          });
          deps.setConfig(saved);
        } else {
          populateLocalModelOptions(installedOllamaModels, clean);
          const saved = await window.tianji.saveConfig({
            llmProvider: "local_pc",
            localModel: clean,
            localVisionModel: selectLocalVisionModel?.value || deps.getConfig().localVisionModel || "qwen2.5vl:3b",
            localSupportsTools: toggleLocalTools.checked,
            localSupportsVision: toggleLocalVision.checked
          });
          deps.setConfig(saved);
        }
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : `Lỗi tải model ${clean}.`;
      localOllamaStatusEl.textContent = msg;
      deps.showNotice(msg, "error");
    } finally {
      pullingLocalModel = false;
      if (btnUseCustomLocal) {
        btnUseCustomLocal.disabled = false;
        btnUseCustomLocal.textContent = "Tải/Dùng";
      }
      syncLocalModelControls(selectLocalModel.value || clean);
      syncLocalVisionControls(selectLocalVisionModel?.value || deps.getConfig().localVisionModel || "qwen2.5vl:3b");
    }
  }

  function syncProviderVisibility(provider: LlmProvider, refreshOllama = true): void {
    localPcSettingsGroup.classList.toggle("hidden", provider !== "local_pc");
    geminiSettingsGroup.classList.toggle("hidden", provider !== "gemini");
    openaiSettingsGroup.classList.toggle("hidden", provider !== "openai_compatible");
    anthropicSettingsGroup?.classList.toggle("hidden", provider !== "anthropic");
    if (provider === "local_pc" && refreshOllama) {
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

  async function refreshMicDevices(notifyUser = false): Promise<void> {
    if (!selectMicDevice) return;
    if (notifyUser && btnRefreshMics) {
      btnRefreshMics.disabled = true;
      btnRefreshMics.textContent = "...";
    }
    try {
      const saved = deps.getConfig().micDeviceId || "";
      selectMicDevice.innerHTML = "";
      const defOpt = document.createElement("option");
      defOpt.value = "";
      defOpt.textContent = "Mặc định Windows";
      selectMicDevice.appendChild(defOpt);
      let count = 0;
      if (window.tianji.listAudioInputs) {
        const nativeMics = await window.tianji.listAudioInputs();
        count = nativeMics.length;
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
      if (notifyUser) {
        deps.showNotice(`Đã quét ${count} thiết bị micro.`, "success");
      }
    } catch {
      if (notifyUser) {
        deps.showNotice("Không quét được danh sách micro.", "error");
      }
    } finally {
      if (notifyUser && btnRefreshMics) {
        btnRefreshMics.disabled = false;
        btnRefreshMics.textContent = "Quét";
      }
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
        recommendedLocalModel = hw.recommendedLocalModel || "qwen2.5:3b";
        const recVision = hw.recommendedLocalVisionModel || "qwen2.5vl:3b";
        if (localHwRecommendationEl) {
          localHwRecommendationEl.textContent = `Gợi ý cho máy bạn: ${recommendedLocalModel} · Vision: ${recVision}`;
        }
        syncLocalModelControls(selectLocalModel.value || deps.getConfig().localModel);
      }
      if (btnInstallUniversalStt) {
        const tinyReady =
          sttStatus.tinyasrAvailable ?? sttStatus.modelName === "tinyasr-vi-int4";
        if (tinyReady) {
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
    if (!pullingLocalModel) {
      const hadInstalled = installedOllamaModels.length > 0;
      populateLocalModelOptions(
        hadInstalled ? installedOllamaModels : [],
        cfg.localModel
      );
      populateLocalVisionOptions(
        installedOllamaModels,
        cfg.localVisionModel || "qwen2.5vl:3b"
      );
      toggleLocalTools.checked = cfg.localSupportsTools;
      toggleLocalVision.checked = cfg.localSupportsVision;
      syncProviderVisibility(cfg.llmProvider, cfg.llmProvider === "local_pc" && !hadInstalled);
    }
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
    const provider = selectLlmProvider.value as LlmProvider;
    void (async () => {
      syncProviderVisibility(provider, false);
      if (provider === "local_pc") {
        await refreshLocalOllamaUi();
        const saved = await window.tianji.saveConfig({
          llmProvider: "local_pc",
          localModel: selectLocalModel.value || deps.getConfig().localModel,
          localSupportsTools: toggleLocalTools.checked,
          localSupportsVision: toggleLocalVision.checked
        });
        deps.setConfig(saved);
        return;
      }
      const saved = await window.tianji.saveConfig({ llmProvider: provider });
      deps.setConfig(saved);
    })();
  });

  const persistLocalSettings = (): void => {
    void (async () => {
      const saved = await window.tianji.saveConfig({
        llmProvider: selectLlmProvider.value === "local_pc" ? "local_pc" : undefined,
        localModel: resolveSavableLocalModel(),
        localVisionModel: selectLocalVisionModel?.value || deps.getConfig().localVisionModel || "qwen2.5vl:3b",
        localSupportsTools: toggleLocalTools.checked,
        localSupportsVision: toggleLocalVision.checked
      });
      deps.setConfig(saved);
    })();
  };

  localModelPresetChips?.querySelectorAll<HTMLButtonElement>(".chip-btn").forEach((chip) => {
    chip.addEventListener("click", () => {
      const model = (chip.dataset.model || "").trim();
      if (!model) return;
      if (!Array.from(selectLocalModel.options).some((o) => o.value === model)) {
        populateLocalModelOptions(installedOllamaModels, model);
      } else {
        selectLocalModel.value = model;
        syncLocalModelControls(model);
      }
      if (installedOllamaModels.includes(model)) {
        persistLocalSettings();
        deps.showNotice(`Đã chọn model cục bộ ${model} ✓`, "success");
      } else {
        deps.showNotice(
          `Model ${model} chưa tải trên máy — nhấn nút 'Tải model' để tải trực tiếp qua Ollama.`
        );
      }
    });
  });

  selectLocalModel.addEventListener("change", () => {
    const model = selectLocalModel.value;
    syncLocalModelControls(model);
    if (installedOllamaModels.length === 0 || installedOllamaModels.includes(model)) {
      persistLocalSettings();
    } else {
      deps.showNotice(
        `Model ${model} chưa tải trên máy — nhấn nút 'Tải model' để tải trực tiếp qua Ollama.`
      );
    }
  });

  btnPullLocalModel?.addEventListener("click", () => {
    void pullAndActivateModel(selectLocalModel.value || deps.getConfig().localModel);
  });

  btnUseCustomLocal?.addEventListener("click", () => {
    const custom = (inputLocalCustomModel?.value || "").trim();
    if (!custom) {
      deps.showNotice("Hãy nhập tên model Ollama (VD: llama3.1:8b, gemma3:27b).");
      return;
    }
    if (installedOllamaModels.includes(custom)) {
      populateLocalModelOptions(installedOllamaModels, custom);
      persistLocalSettings();
      deps.showNotice(`Đã chọn model cục bộ ${custom} ✓`, "success");
      if (inputLocalCustomModel) inputLocalCustomModel.value = "";
      return;
    }
    void pullAndActivateModel(custom).then(() => {
      if (installedOllamaModels.includes(custom) && inputLocalCustomModel) {
        inputLocalCustomModel.value = "";
      }
    });
  });

  inputLocalCustomModel?.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      btnUseCustomLocal?.click();
    }
  });

  window.tianji.onOllamaPullProgress?.((msg) => {
    if (msg) {
      localOllamaStatusEl.textContent = msg;
    }
  });

  selectLocalVisionModel?.addEventListener("change", () => {
    const vision = selectLocalVisionModel.value;
    syncLocalVisionControls(vision);
    persistLocalSettings();
  });
  btnPullLocalVision?.addEventListener("click", () => {
    void pullAndActivateModel(
      selectLocalVisionModel?.value || deps.getConfig().localVisionModel || "qwen2.5vl:3b",
      true
    );
  });
  toggleLocalTools.addEventListener("change", persistLocalSettings);
  toggleLocalVision.addEventListener("change", persistLocalSettings);

  btnRefreshLocalModels.addEventListener("click", () => {
    void (async () => {
      btnRefreshLocalModels.disabled = true;
      btnRefreshLocalModels.textContent = "...";
      try {
        await refreshLocalOllamaUi();
      } finally {
        btnRefreshLocalModels.disabled = false;
        btnRefreshLocalModels.textContent = "Quét";
      }
    })();
  });

  btnRefreshMics?.addEventListener("click", () => {
    void refreshMicDevices(true);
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
    if (inputGrounderKey) inputGrounderKey.value = "";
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
      deps.showNotice(res.message, res.ok ? "success" : "error");
      if (!res.ok) {
        btnInstallUniversalStt.disabled = false;
        btnInstallUniversalStt.textContent = "Thử tải lại TinyASR tiếng Việt";
      }
      void refreshHardwareProfile();
    } catch (err) {
      deps.showNotice(err instanceof Error ? err.message : "Lỗi tải TinyASR tiếng Việt.", "error");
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
    if (inputAnthropicKey) inputAnthropicKey.value = "";
    const saved = await window.tianji.saveConfig({ clearAnthropicApiKey: true });
    applyConfigToUi(saved);
    deps.showNotice("Đã xóa Anthropic API Key.");
  });

  btnTestGemini?.addEventListener("click", async () => {
    const saved = await window.tianji.saveConfig({
      llmProvider: "gemini",
      geminiModel: inputGeminiModel?.value.trim() || "gemini-2.5-flash",
      apiKey: inputApiKey.value.trim() || undefined
    });
    inputApiKey.value = "";
    applyConfigToUi(saved);
    btnTestGemini.disabled = true;
    btnTestGemini.textContent = "Đang kiểm tra Gemini...";
    try {
      const res = await window.tianji.testGeminiConnection?.();
      if (res) deps.showNotice(res.message, res.ok ? "success" : "error");
    } catch (err) {
      deps.showNotice(err instanceof Error ? err.message : "Lỗi kiểm tra kết nối Gemini.", "error");
    } finally {
      btnTestGemini.disabled = false;
      btnTestGemini.textContent = "Kiểm tra kết nối Gemini";
    }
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
      if (res) deps.showNotice(res.message, res.ok ? "success" : "error");
    } catch (err) {
      deps.showNotice(err instanceof Error ? err.message : "Lỗi kiểm tra kết nối Claude.", "error");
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
      deps.showNotice(`Đã nạp nhân vật 3D VRM: ${name}`, "success");
    } catch (err) {
      deps.showNotice(err instanceof Error ? err.message : "Không nạp được file .vrm.", "error");
    } finally {
      inputVrmFile.value = "";
    }
  });

  btnOpenExtension?.addEventListener("click", async () => {
    try {
      const res = await window.tianji.openExtensionFolder?.();
      deps.showNotice(
        res?.message || "Mở chrome://extensions → Load unpacked → chọn thư mục browser-extension.",
        res?.ok ? "success" : "error"
      );
    } catch (err) {
      deps.showNotice(err instanceof Error ? err.message : "Không mở được thư mục Extension.", "error");
    }
  });

  btnLaunchCdp.addEventListener("click", async () => {
    btnLaunchCdp.disabled = true;
    btnLaunchCdp.textContent = "Đang mở Chrome...";
    try {
      const res = await window.tianji.launchDebugBrowser();
      deps.showNotice(res.message, res.ok ? "success" : "error");
      void refreshMemoryCdpOverview();
    } catch (err) {
      deps.showNotice(err instanceof Error ? err.message : "Không mở được Chrome Skydive.", "error");
    } finally {
      btnLaunchCdp.disabled = false;
      btnLaunchCdp.textContent = "Chrome CDP";
    }
  });

  btnTestLocalOllama.addEventListener("click", async () => {
    const selected = selectLocalModel.value || deps.getConfig().localModel;
    if (installedOllamaModels.length > 0 && !installedOllamaModels.includes(selected)) {
      deps.showNotice(
        `Model ${selected} chưa được tải — hãy nhấn 'Tải model' trước khi kiểm tra.`,
        "error"
      );
      return;
    }
    const saved = await window.tianji.saveConfig({
      llmProvider: selectLlmProvider.value as LlmProvider,
      localModel: resolveSavableLocalModel(),
      localVisionModel: selectLocalVisionModel?.value || deps.getConfig().localVisionModel || "qwen2.5vl:3b",
      localSupportsTools: toggleLocalTools.checked,
      localSupportsVision: toggleLocalVision.checked
    });
    applyConfigToUi(saved);

    btnTestLocalOllama.disabled = true;
    btnTestLocalOllama.textContent = "Đang kiểm tra...";
    try {
      const res = await window.tianji.testLocalOllamaConnection();
      localOllamaStatusEl.textContent = res.message;
      deps.showNotice(res.message, res.ok ? "success" : "error");
    } catch (err) {
      deps.showNotice(err instanceof Error ? err.message : "Lỗi kiểm tra Ollama cục bộ.", "error");
    } finally {
      btnTestLocalOllama.disabled = false;
      btnTestLocalOllama.textContent = "Kiểm tra kết nối PC (Ollama)";
    }
  });

  btnClearOpenaiKey.addEventListener("click", async () => {
    inputOpenaiKey.value = "";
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
      deps.showNotice(res.message, res.ok ? "success" : "error");
    } catch (err) {
      deps.showNotice(err instanceof Error ? err.message : "Lỗi kiểm tra kết nối LLM.", "error");
    } finally {
      btnTestOpenai.disabled = false;
      btnTestOpenai.textContent = "Kiểm tra kết nối LLM";
    }
  });

  toggleSfx.addEventListener("change", () => {
    sfx.enabled = toggleSfx.checked;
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
    const style = selectVoiceStyle.value as VoiceStyle;
    const isViVoice = chosen.startsWith("vi-");
    const effectiveStyle: VoiceStyle = isViVoice ? "guofeng_vi" : style;
    const sample = isViVoice
      ? inputReadyGreeting.value.trim() || DEFAULT_READY_GREETING
      : style === "guofeng_zh"
      ? "天机系统已就绪，请主人吩咐。"
      : style === "guofeng_bilingual"
      ? "天机在此 — Hệ thống Thiên Cơ đã sẵn sàng."
      : inputReadyGreeting.value.trim() || DEFAULT_READY_GREETING;
    deps.ttsPlayer.stop();
    void deps.ttsPlayer.enqueue(sample, chosen, effectiveStyle);
  });

  btnSaveSettings.addEventListener("click", async () => {
    const selectedLocal = selectLocalModel.value || deps.getConfig().localModel;
    const localUninstalled =
      installedOllamaModels.length > 0 && !installedOllamaModels.includes(selectedLocal);
    const savableLocal = resolveSavableLocalModel();
    const clampedVisionMs = Math.max(800, Math.min(5000, Number(inputVisionInterval.value) || 1500));
    const clampedAutoSleep = Math.max(0, Math.min(600, Number(inputAutoSleep.value) || 0));

    btnSaveSettings.disabled = true;
    btnSaveSettings.textContent = "Đang lưu...";
    try {
      const saved = await window.tianji.saveConfig({
        llmProvider: selectLlmProvider.value as LlmProvider,
        localModel: savableLocal,
        localVisionModel: selectLocalVisionModel?.value || deps.getConfig().localVisionModel || "qwen2.5vl:3b",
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
        screenVisionFpsMs: clampedVisionMs,
        sfxEnabled: toggleSfx.checked,
        confirmSensitiveActions: toggleConfirm.checked,
        autoLaunch: toggleAutolaunch.checked,
        startHidden: toggleStartHidden.checked,
        wakeWordEnabled: toggleWakeWord.checked,
        wakePhrases: parseWakePhrases(inputWakePhrases.value),
        readyGreeting: inputReadyGreeting.value.trim() || DEFAULT_READY_GREETING,
        autoGreetOnAwaken: toggleAutoGreet.checked,
        autoSleepSeconds: clampedAutoSleep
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
      if (localUninstalled) {
        deps.showNotice(
          `Đã lưu cấu hình (model ${selectedLocal} chưa tải nên tạm giữ ${savableLocal} — nhấn 'Tải model' để cài).`,
          "info"
        );
      } else {
        deps.showNotice("Đã lưu cấu hình Linh Thạch.", "success");
      }
    } catch (err) {
      deps.showNotice(err instanceof Error ? err.message : "Lỗi lưu cấu hình Linh Thạch.", "error");
    } finally {
      btnSaveSettings.disabled = false;
      btnSaveSettings.textContent = "Lưu Linh Thạch";
    }
  });

  btnClearKey.addEventListener("click", async () => {
    inputApiKey.value = "";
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
