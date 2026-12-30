import {
  BrowserWindow,
  Menu,
  Tray,
  app,
  globalShortcut,
  ipcMain,
  nativeImage,
  screen,
  session
} from "electron";
import * as fs from "node:fs";
import * as path from "node:path";
import type {
  ConfirmationRequest,
  HighlightPayload,
  TianjiConfigUpdate
} from "../shared/types";
import { shouldUseSkydiveVision } from "../shared/skydiveRouter";
import { getPublicConfig, resolveApiKey, updateConfig } from "./config";
import { synthesizeEdgeSpeech } from "./edgeTts";
import { getCdpStatus, launchDebugChrome } from "./cdpBrowser";
import {
  createLiveSession,
  listChineseAndVietnameseVoices,
  runTextCommandTurn,
  transcribeAudioWithGemini,
  translateChineseToVietnamese
} from "./gemini";
import { getLocalOllamaStatus } from "./localOllama";
import {
  encodeFloat32ToWavBuffer,
  ensureLocalSttRunning,
  getLocalSttStatus,
  restartLocalSttIfNeeded,
  setPreferredSttModel,
  stopLocalSttServer,
  transcribeWithLocalStt
} from "./localStt";
import { findMatchingRoutine, loadMemoryStore } from "./memoryStore";
import {
  getTelemetrySummary,
  recordSttLatency,
  recordTurnMetric
} from "./telemetry";
import { stopWinAgent } from "./winAgent";
import {
  resetOpenAIHistory,
  runOpenAICommandTurn,
  testOpenAIConnection,
  translateWithOpenAI
} from "./openaiClient";
import { resetKillSwitch, tripKillSwitch } from "./safety";
import { captureCompressedScreenFrame } from "./screenCapture";
import { executeTool } from "./windowsTools";

let mainWindow: BrowserWindow | null = null;
let tray: Tray | null = null;
let isQuitting = false;
let launchedInBackground = false;
const pendingConfirmations = new Map<string, (approved: boolean) => void>();

// Single instance lock so launching the shortcut again wakes the background instance
const gotSingleInstanceLock = app.requestSingleInstanceLock();
if (!gotSingleInstanceLock) {
  app.quit();
} else {
  app.on("second-instance", () => {
    showOverlayWindow();
    sendToRenderer("overlay:open-drawer");
  });
}

function createFallbackTrayIcon(): Electron.NativeImage {
  const size = 16;
  const buf = Buffer.alloc(size * size * 4);
  const cx = 7.5;
  const cy = 7.5;

  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const dist = Math.hypot(x - cx, y - cy);
      const idx = (y * size + x) * 4;
      if (dist <= 7.2) {
        if (dist >= 5.5) {
          // Pine-soot ink rim (#1C1A18)
          buf[idx] = 0x18;
          buf[idx + 1] = 0x1a;
          buf[idx + 2] = 0x1c;
          buf[idx + 3] = 0xff;
        } else if (Math.abs(x - cx) <= 2.3 && Math.abs(y - cy) <= 2.3) {
          // Cinnabar red seal square (#B83227)
          buf[idx] = 0x27;
          buf[idx + 1] = 0x32;
          buf[idx + 2] = 0xb8;
          buf[idx + 3] = 0xff;
        } else {
          // Xuan rice paper (#F5EFE4)
          buf[idx] = 0xe4;
          buf[idx + 1] = 0xef;
          buf[idx + 2] = 0xf5;
          buf[idx + 3] = 0xff;
        }
      }
    }
  }

  return nativeImage.createFromBitmap(buf, { width: size, height: size });
}

function loadAppIcon(): Electron.NativeImage {
  const candidates = [
    path.join(__dirname, "../../build/icon.png"),
    path.join(process.resourcesPath || "", "build/icon.png")
  ];
  for (const candidate of candidates) {
    try {
      if (fs.existsSync(candidate)) {
        const img = nativeImage.createFromPath(candidate);
        if (!img.isEmpty()) {
          return img.resize({ width: 32, height: 32 });
        }
      }
    } catch {
      // Try next candidate
    }
  }
  return createFallbackTrayIcon();
}

function sendToRenderer(channel: string, ...args: unknown[]): void {
  if (mainWindow && !mainWindow.isDestroyed()) {
    mainWindow.webContents.send(channel, ...args);
  }
}

function showOverlayWindow(): void {
  if (!mainWindow || mainWindow.isDestroyed()) return;
  if (!mainWindow.isVisible()) {
    mainWindow.showInactive();
  }
  mainWindow.setAlwaysOnTop(true, "screen-saver");
}

function hideOverlayWindow(): void {
  if (!mainWindow || mainWindow.isDestroyed()) return;
  mainWindow.hide();
}

function applyAutoLaunch(enabled: boolean): void {
  if (!app.isPackaged) {
    return;
  }
  try {
    app.setLoginItemSettings({
      openAtLogin: enabled,
      path: process.execPath,
      args: ["--background"]
    });
  } catch {
    // Ignore if OS policy blocks login item registration
  }
}

function emitHighlight(payload: HighlightPayload): void {
  showOverlayWindow();
  sendToRenderer("overlay:highlight", payload);
}

function requestConfirmation(req: ConfirmationRequest): Promise<boolean> {
  return new Promise((resolve) => {
    const timer = setTimeout(() => {
      pendingConfirmations.delete(req.id);
      resolve(false);
    }, 30_000);

    pendingConfirmations.set(req.id, (approved: boolean) => {
      clearTimeout(timer);
      pendingConfirmations.delete(req.id);
      resolve(approved);
    });

    showOverlayWindow();
    sendToRenderer("overlay:confirm-request", req);
  });
}

function refreshTrayMenu(): void {
  if (!tray) return;
  const cfg = getPublicConfig();
  const contextMenu = Menu.buildFromTemplate([
    {
      label: "Đánh thức / Tạm nghỉ (Alt+Space)",
      click: () => {
        showOverlayWindow();
        sendToRenderer("shortcut:toggle-listen");
      }
    },
    {
      label: "Mở TianJi Quyển",
      click: () => {
        showOverlayWindow();
        sendToRenderer("overlay:open-drawer");
      }
    },
    {
      label: "Hiện / Ẩn Ấn Thủy Mặc",
      click: () => {
        if (mainWindow && mainWindow.isVisible()) {
          hideOverlayWindow();
        } else {
          showOverlayWindow();
        }
      }
    },
    { type: "separator" },
    {
      label: "Nguồn trí tuệ AI",
      submenu: [
        {
          label: "PC Cục bộ (Ollama · 0đ)",
          type: "radio",
          checked: cfg.llmProvider === "local_pc",
          click: () => {
            const next = updateConfig({ llmProvider: "local_pc" });
            resetOpenAIHistory();
            refreshTrayMenu();
            sendToRenderer("config:updated", next);
          }
        },
        {
          label: "Gemini API",
          type: "radio",
          checked: cfg.llmProvider === "gemini",
          click: () => {
            const next = updateConfig({ llmProvider: "gemini" });
            resetOpenAIHistory();
            refreshTrayMenu();
            sendToRenderer("config:updated", next);
          }
        },
        {
          label: "OpenAI-Compatible",
          type: "radio",
          checked: cfg.llmProvider === "openai_compatible",
          click: () => {
            const next = updateConfig({ llmProvider: "openai_compatible" });
            resetOpenAIHistory();
            refreshTrayMenu();
            sendToRenderer("config:updated", next);
          }
        }
      ]
    },
    {
      label: "Tự chạy nền cùng Windows",
      type: "checkbox",
      checked: cfg.autoLaunch,
      click: (menuItem) => {
        const next = updateConfig({ autoLaunch: menuItem.checked });
        applyAutoLaunch(next.autoLaunch);
        refreshTrayMenu();
      }
    },
    {
      label: "Ngắt Linh Trận khẩn cấp (Alt+X)",
      click: () => {
        const status = tripKillSwitch("Khay hệ thống");
        showOverlayWindow();
        sendToRenderer("safety:killed", status);
      }
    },
    {
      label: "Gỡ phong ấn an toàn",
      click: () => {
        resetKillSwitch();
      }
    },
    { type: "separator" },
    {
      label: "Thoát hẳn TianJi",
      click: () => {
        isQuitting = true;
        app.quit();
      }
    }
  ]);

  tray.setContextMenu(contextMenu);
}

function createMainWindow(): void {
  const { bounds } = screen.getPrimaryDisplay();

  mainWindow = new BrowserWindow({
    x: bounds.x,
    y: bounds.y,
    width: bounds.width,
    height: bounds.height,
    show: !launchedInBackground,
    transparent: true,
    frame: false,
    alwaysOnTop: true,
    hasShadow: false,
    resizable: false,
    movable: false,
    fullscreenable: false,
    skipTaskbar: true,
    backgroundColor: "#00000000",
    title: "TianJi · 天机",
    webPreferences: {
      preload: path.join(__dirname, "../preload/index.cjs"),
      contextIsolation: true,
      nodeIntegration: false,
      backgroundThrottling: false
    }
  });

  mainWindow.setAlwaysOnTop(true, "screen-saver");
  mainWindow.setIgnoreMouseEvents(true, { forward: true });

  mainWindow.webContents.on("did-finish-load", () => {
    sendToRenderer("app:background-boot", launchedInBackground);
  });

  mainWindow.on("close", (event) => {
    if (!isQuitting) {
      event.preventDefault();
      hideOverlayWindow();
    }
  });

  mainWindow.on("closed", () => {
    mainWindow = null;
  });

  const rendererHtml = path.join(__dirname, "../renderer/index.html");
  void mainWindow.loadFile(rendererHtml);
}

function setupTray(): void {
  tray = new Tray(loadAppIcon());
  tray.setToolTip("TianJi · 天机 — Trợ lý thủy mặc chạy nền");
  refreshTrayMenu();

  tray.on("click", () => {
    showOverlayWindow();
    sendToRenderer("shortcut:toggle-listen");
  });

  if (launchedInBackground && process.platform === "win32") {
    try {
      tray.displayBalloon({
        title: "TianJi · 天机",
        content: "Đang chạy nền. Nhấn Alt+Space hoặc nhấp biểu tượng khay hệ thống để đánh thức."
      });
    } catch {
      // Balloon is optional on some Windows configurations
    }
  }
}

function setupShortcuts(): void {
  globalShortcut.register("Alt+Space", () => {
    showOverlayWindow();
    sendToRenderer("shortcut:toggle-listen");
  });
  globalShortcut.register("Alt+X", () => {
    const status = tripKillSwitch("Phím tắt khẩn cấp Alt+X");
    showOverlayWindow();
    sendToRenderer("safety:killed", status);
  });
  globalShortcut.register("CommandOrControl+Shift+X", () => {
    const status = tripKillSwitch("Phím tắt khẩn cấp Ctrl+Shift+X");
    showOverlayWindow();
    sendToRenderer("safety:killed", status);
  });
}

function setupIpc(): void {
  ipcMain.handle("config:get", () => getPublicConfig());
  ipcMain.handle("config:save", (_ev, update: TianjiConfigUpdate) => {
    const prev = getPublicConfig();
    const saved = updateConfig(update);
    if (typeof update.autoLaunch === "boolean") {
      applyAutoLaunch(saved.autoLaunch);
    }
    if (update.sttModel !== undefined && update.sttModel !== prev.sttModel) {
      void restartLocalSttIfNeeded(saved.sttModel);
    }
    refreshTrayMenu();
    return saved;
  });
  ipcMain.handle("gemini:create-session", () => createLiveSession());
  ipcMain.handle("gemini:list-voices", () => listChineseAndVietnameseVoices());
  ipcMain.handle("tts:synthesize", (_ev, text: string, voiceOverride?: string) => {
    const cfg = getPublicConfig();
    return synthesizeEdgeSpeech(text, voiceOverride || cfg.voice, cfg.voiceStyle);
  });
  ipcMain.handle(
    "gemini:text-turn",
    async (_ev, text: string, includeScreen?: boolean) => {
      const toolRunner = (name: string, args: Record<string, unknown>) =>
        executeTool(name, args, {
          emitHighlight,
          requestConfirmation,
          notifyKilled: (reason: string) => {
            showOverlayWindow();
            sendToRenderer("safety:killed", { killed: true, reason });
          }
        });
      const cfg = getPublicConfig();
      const tStart = Date.now();

      // 0ms fast-path for saved routines/macros
      const matchedRoutine = findMatchingRoutine(text);
      if (matchedRoutine) {
        const executed: string[] = [];
        for (const step of matchedRoutine.steps) {
          executed.push(step.tool);
          await toolRunner(step.tool, step.args || {});
        }
        recordTurnMetric({
          llmMs: Date.now() - tStart,
          llmEngine: `routine:${matchedRoutine.id}`,
          toolCount: executed.length,
          fastPath: true
        });
        sendToRenderer("telemetry:updated", getTelemetrySummary());
        return {
          reply: cfg.voiceStyle === "guofeng_zh" ? matchedRoutine.replyZh : matchedRoutine.replyVi,
          viSubtitle: cfg.voiceStyle === "guofeng_zh" ? matchedRoutine.replyVi : undefined,
          toolsExecuted: executed
        };
      }

      const onProgress = (msg: string) => sendToRenderer("agent:progress", msg);
      const onSpeechChunk = (sentence: string) => sendToRenderer("agent:speech-chunk", sentence);
      const useVision = shouldUseSkydiveVision(
        text,
        Boolean(includeScreen),
        cfg.skydiveMode
      );

      let result;
      let engineLabel: string = cfg.llmProvider;
      if (useVision) {
        if (
          cfg.skydiveMode === "auto" &&
          cfg.llmProvider === "openai_compatible" &&
          cfg.openaiSupportsVision
        ) {
          engineLabel = `${cfg.openaiModel}-vision`;
          result = await runOpenAICommandTurn(text, toolRunner, true, {
            onProgress,
            onSpeechChunk
          });
        } else if (
          cfg.skydiveMode === "gemini_vision" ||
          (cfg.skydiveMode === "auto" && Boolean(resolveApiKey()))
        ) {
          engineLabel = "gemini-3.5-flash-vision";
          result = await runTextCommandTurn(text, toolRunner, {
            includeScreen: true,
            onProgress
          });
        } else if (cfg.skydiveMode === "local_vision" || cfg.llmProvider === "local_pc") {
          engineLabel = cfg.localVisionModel || "qwen2.5vl:3b";
          result = await runOpenAICommandTurn(text, toolRunner, true, {
            forceLocalVision: true,
            onProgress,
            onSpeechChunk
          });
        } else {
          result = await runOpenAICommandTurn(text, toolRunner, Boolean(includeScreen), {
            onProgress,
            onSpeechChunk
          });
        }
      } else if (cfg.llmProvider === "local_pc" || cfg.llmProvider === "openai_compatible") {
        engineLabel = cfg.llmProvider === "local_pc" ? cfg.localModel : cfg.openaiModel;
        result = await runOpenAICommandTurn(text, toolRunner, Boolean(includeScreen), {
          onProgress,
          onSpeechChunk
        });
      } else {
        engineLabel = "gemini-3.5-flash";
        result = await runTextCommandTurn(text, toolRunner, { onProgress });
      }

      recordTurnMetric({
        llmMs: Date.now() - tStart,
        llmEngine: engineLabel,
        toolCount: result.toolsExecuted.length
      });
      sendToRenderer("telemetry:updated", getTelemetrySummary());
      return result;
    }
  );
  ipcMain.handle("gemini:translate-vi", (_ev, zhText: string) => {
    const provider = getPublicConfig().llmProvider;
    if (provider === "local_pc" || provider === "openai_compatible") {
      return translateWithOpenAI(zhText);
    }
    return translateChineseToVietnamese(zhText);
  });
  ipcMain.handle("openai:test-connection", () =>
    testOpenAIConnection("openai_compatible")
  );
  ipcMain.handle("local-ollama:status", () =>
    getLocalOllamaStatus(getPublicConfig().localModel)
  );
  ipcMain.handle("local-ollama:test", () => testOpenAIConnection("local_pc"));
  ipcMain.handle("stt:status", () => getLocalSttStatus());
  ipcMain.handle(
    "stt:transcribe",
    async (_ev, samples: Float32Array | ArrayBufferView, mode: "wake" | "command", wakePhrases: string[]) => {
      const byteLen = samples.byteLength - (samples.byteLength % 4);
      const copy = new Uint8Array(byteLen);
      copy.set(new Uint8Array(samples.buffer, samples.byteOffset, byteLen));
      const floatSamples = new Float32Array(copy.buffer);
      const safeMode = mode === "command" ? "command" : "wake";
      const safePhrases = Array.isArray(wakePhrases) ? wakePhrases : [];
      const cfg = getPublicConfig();
      const t0 = Date.now();

      // Ultra-fast Gemini Flash STT (~0.6s) for awakened commands when configured & key available;
      // keep idle wake-word listening 100% offline 0đ!
      if (safeMode === "command" && cfg.sttModel === "gemini_flash" && resolveApiKey()) {
        try {
          const wavBuf = encodeFloat32ToWavBuffer(floatSamples, 16_000);
          const text = await transcribeAudioWithGemini(wavBuf, safeMode, safePhrases);
          recordSttLatency(Date.now() - t0, "gemini-flash-stt");
          return { text, engine: "gemini-flash-stt" };
        } catch {
          // Graceful fallback to local whisper-server
        }
      }

      const res = await transcribeWithLocalStt(floatSamples, safeMode, safePhrases);
      recordSttLatency(Date.now() - t0, res.engine);
      return res;
    }
  );
  ipcMain.handle("telemetry:get", () => getTelemetrySummary());
  ipcMain.handle("memory:overview", async () => {
    const store = loadMemoryStore();
    const cdp = await getCdpStatus();
    return {
      factCount: store.facts.length,
      routineNames: store.routines.map((r) => r.name),
      cdpConnected: cdp.connected,
      cdpUrl: cdp.activeUrl
    };
  });
  ipcMain.handle("browser:launch-debug", () => launchDebugChrome());
  ipcMain.handle("chat:reset-history", () => {
    resetOpenAIHistory();
  });
  ipcMain.handle("screen:capture-frame", (_ev, maxBytes?: number) =>
    captureCompressedScreenFrame(maxBytes)
  );
  ipcMain.handle("screen:get-bounds", () => screen.getPrimaryDisplay().bounds);

  ipcMain.handle(
    "tool:execute",
    (_ev, name: string, args: Record<string, unknown>) =>
      executeTool(name, args, {
        emitHighlight,
        requestConfirmation,
        notifyKilled: (reason: string) => {
          showOverlayWindow();
          sendToRenderer("safety:killed", { killed: true, reason });
        }
      })
  );

  ipcMain.on("overlay:set-ignore-mouse", (_ev, ignore: boolean) => {
    if (!mainWindow || mainWindow.isDestroyed()) return;
    mainWindow.setIgnoreMouseEvents(Boolean(ignore), { forward: true });
  });

  ipcMain.on("overlay:hide", () => hideOverlayWindow());
  ipcMain.on("overlay:show", () => showOverlayWindow());

  ipcMain.on("confirm:respond", (_ev, id: string, approved: boolean) => {
    const resolver = pendingConfirmations.get(id);
    if (resolver) {
      resolver(Boolean(approved));
    }
  });

  ipcMain.handle("safety:reset", () => resetKillSwitch());
  ipcMain.handle("safety:kill", (_ev, reason: string) => {
    const status = tripKillSwitch(reason || "Chủ nhân chủ động phong ấn");
    showOverlayWindow();
    sendToRenderer("safety:killed", status);
    return status;
  });

  ipcMain.on("app:quit", () => {
    isQuitting = true;
    app.quit();
  });
}

if (gotSingleInstanceLock) {
  app.whenReady().then(() => {
    const cfg = getPublicConfig();
    launchedInBackground =
      process.argv.includes("--background") || cfg.startHidden;
    applyAutoLaunch(cfg.autoLaunch);

    session.defaultSession.setPermissionRequestHandler(
      (_webContents, _permission, callback) => {
        callback(true);
      }
    );
    session.defaultSession.setPermissionCheckHandler(() => true);
    session.defaultSession.setDevicePermissionHandler(() => true);

    setupIpc();
    createMainWindow();
    setupTray();
    setupShortcuts();

    if (cfg.wakeWordEnabled) {
      setPreferredSttModel(cfg.sttModel);
      void ensureLocalSttRunning();
    }

    screen.on("display-metrics-changed", () => {
      if (!mainWindow || mainWindow.isDestroyed()) return;
      const { bounds } = screen.getPrimaryDisplay();
      mainWindow.setBounds(bounds);
    });
  });

  app.on("before-quit", () => {
    isQuitting = true;
  });

  app.on("will-quit", () => {
    stopWinAgent();
    stopLocalSttServer();
    globalShortcut.unregisterAll();
    for (const [, resolve] of pendingConfirmations) {
      resolve(false);
    }
    pendingConfirmations.clear();
  });

  app.on("window-all-closed", () => {
    if (isQuitting) {
      app.quit();
    }
  });
}
