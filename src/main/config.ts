import { app } from "electron";
import * as fs from "node:fs";
import * as path from "node:path";
import type {
  LlmProvider,
  SkydiveMode,
  SttModelPref,
  ThinkingLevel,
  TianjiConfig,
  TianjiConfigUpdate,
  VoiceStyle
} from "../shared/types";
import { DEFAULT_LOCAL_MODEL } from "./localOllama";
import { normalizeOpenAIBaseUrl } from "./openaiCore";
import {
  DEFAULT_READY_GREETING,
  DEFAULT_WAKE_PHRASES
} from "../shared/wakeMatcher";

interface StoredConfig {
  llmProvider: LlmProvider;
  localModel: string;
  localSupportsTools: boolean;
  localSupportsVision: boolean;
  skydiveMode: SkydiveMode;
  localVisionModel: string;
  sttModel: SttModelPref;
  apiKey?: string;
  openaiBaseUrl: string;
  openaiApiKey?: string;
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

const DEFAULT_CONFIG: StoredConfig = {
  llmProvider: "gemini",
  localModel: DEFAULT_LOCAL_MODEL,
  localSupportsTools: true,
  localSupportsVision: false,
  skydiveMode: "auto",
  localVisionModel: "qwen2.5vl:3b",
  sttModel: "fast_small",
  openaiBaseUrl: "http://localhost:11434/v1",
  openaiModel: "qwen2.5:7b",
  openaiSupportsTools: true,
  openaiSupportsVision: false,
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

function sanitizeLlmProvider(input: unknown): LlmProvider {
  if (input === "local_pc" || input === "openai_compatible") {
    return input;
  }
  return "gemini";
}

function sanitizeSkydiveMode(input: unknown): SkydiveMode {
  if (
    input === "auto" ||
    input === "gemini_vision" ||
    input === "local_vision" ||
    input === "off"
  ) {
    return input;
  }
  return "auto";
}

function sanitizeSttModel(input: unknown): SttModelPref {
  if (
    input === "fast_small" ||
    input === "accurate_turbo" ||
    input === "phowhisper" ||
    input === "gemini_flash"
  ) {
    return input;
  }
  return "fast_small";
}

export const VERIFIED_FEMALE_VOICES = new Set([
  "zh-CN-XiaoxiaoNeural",
  "zh-CN-XiaoyiNeural",
  "vi-VN-HoaiMyNeural",
  "Vindemiatrix",
  "Achernar",
  "Kore",
  "Sulafat",
  "Aoede",
  "Leda",
  "Zephyr",
  "Despina",
  "Callirrhoe"
]);

function normalizeFemaleVoice(input: unknown): { voice: string; migrated: boolean } {
  if (typeof input === "string") {
    const trimmed = input.trim();
    if (VERIFIED_FEMALE_VOICES.has(trimmed)) {
      return { voice: trimmed, migrated: false };
    }
    const ciMatch = Array.from(VERIFIED_FEMALE_VOICES).find(
      (v) => v.toLowerCase() === trimmed.toLowerCase()
    );
    if (ciMatch) {
      return { voice: ciMatch, migrated: ciMatch !== trimmed };
    }
  }
  return { voice: DEFAULT_CONFIG.voice, migrated: true };
}

function sanitizeVoiceStyle(input: unknown): VoiceStyle {
  if (
    input === "guofeng_vi" ||
    input === "guofeng_bilingual" ||
    input === "guofeng_zh"
  ) {
    return input;
  }
  return DEFAULT_CONFIG.voiceStyle;
}

function sanitizeWakePhrases(input: unknown): string[] {
  if (!Array.isArray(input)) return [...DEFAULT_WAKE_PHRASES];
  const cleaned = input
    .filter((v): v is string => typeof v === "string")
    .map((v) => v.trim())
    .filter((v) => v.length > 0);
  return cleaned.length > 0 ? cleaned.slice(0, 12) : [...DEFAULT_WAKE_PHRASES];
}

function getConfigPath(): string {
  return path.join(app.getPath("userData"), "config.json");
}

function getAuditLogPath(): string {
  return path.join(app.getPath("userData"), "actions.log");
}

function readStoredConfig(): StoredConfig {
  const filePath = getConfigPath();
  try {
    if (!fs.existsSync(filePath)) {
      return { ...DEFAULT_CONFIG };
    }
    const raw = fs.readFileSync(filePath, "utf8");
    const parsed = JSON.parse(raw) as Partial<StoredConfig>;
    const voiceCheck = normalizeFemaleVoice(parsed.voice);
    const result: StoredConfig = {
      llmProvider: sanitizeLlmProvider(parsed.llmProvider),
      localModel:
        typeof parsed.localModel === "string" && parsed.localModel.trim()
          ? parsed.localModel.trim()
          : DEFAULT_CONFIG.localModel,
      localSupportsTools:
        typeof parsed.localSupportsTools === "boolean"
          ? parsed.localSupportsTools
          : DEFAULT_CONFIG.localSupportsTools,
      localSupportsVision:
        typeof parsed.localSupportsVision === "boolean"
          ? parsed.localSupportsVision
          : DEFAULT_CONFIG.localSupportsVision,
      skydiveMode: sanitizeSkydiveMode(parsed.skydiveMode),
      localVisionModel:
        typeof parsed.localVisionModel === "string" && parsed.localVisionModel.trim()
          ? parsed.localVisionModel.trim()
          : DEFAULT_CONFIG.localVisionModel,
      sttModel: sanitizeSttModel(parsed.sttModel),
      apiKey: typeof parsed.apiKey === "string" && parsed.apiKey.trim() ? parsed.apiKey.trim() : undefined,
      openaiBaseUrl: normalizeOpenAIBaseUrl(
        typeof parsed.openaiBaseUrl === "string"
          ? parsed.openaiBaseUrl
          : DEFAULT_CONFIG.openaiBaseUrl
      ),
      openaiApiKey:
        typeof parsed.openaiApiKey === "string" && parsed.openaiApiKey.trim()
          ? parsed.openaiApiKey.trim()
          : undefined,
      openaiModel:
        typeof parsed.openaiModel === "string" && parsed.openaiModel.trim()
          ? parsed.openaiModel.trim()
          : DEFAULT_CONFIG.openaiModel,
      openaiSupportsTools:
        typeof parsed.openaiSupportsTools === "boolean"
          ? parsed.openaiSupportsTools
          : DEFAULT_CONFIG.openaiSupportsTools,
      openaiSupportsVision:
        typeof parsed.openaiSupportsVision === "boolean"
          ? parsed.openaiSupportsVision
          : DEFAULT_CONFIG.openaiSupportsVision,
      voice: voiceCheck.voice,
      voiceStyle: sanitizeVoiceStyle(parsed.voiceStyle),
      etherealVoiceEffect:
        typeof parsed.etherealVoiceEffect === "boolean"
          ? parsed.etherealVoiceEffect
          : DEFAULT_CONFIG.etherealVoiceEffect,
      screenVisionFpsMs:
        typeof parsed.screenVisionFpsMs === "number" && Number.isFinite(parsed.screenVisionFpsMs)
          ? Math.max(800, Math.min(5000, Math.round(parsed.screenVisionFpsMs)))
          : DEFAULT_CONFIG.screenVisionFpsMs,
      sfxEnabled: typeof parsed.sfxEnabled === "boolean" ? parsed.sfxEnabled : DEFAULT_CONFIG.sfxEnabled,
      confirmSensitiveActions:
        typeof parsed.confirmSensitiveActions === "boolean"
          ? parsed.confirmSensitiveActions
          : DEFAULT_CONFIG.confirmSensitiveActions,
      thinkingLevel:
        parsed.thinkingLevel === "minimal" ||
        parsed.thinkingLevel === "low" ||
        parsed.thinkingLevel === "medium"
          ? parsed.thinkingLevel
          : DEFAULT_CONFIG.thinkingLevel,
      autoLaunch:
        typeof parsed.autoLaunch === "boolean"
          ? parsed.autoLaunch
          : DEFAULT_CONFIG.autoLaunch,
      startHidden:
        typeof parsed.startHidden === "boolean"
          ? parsed.startHidden
          : DEFAULT_CONFIG.startHidden,
      wakeWordEnabled:
        typeof parsed.wakeWordEnabled === "boolean"
          ? parsed.wakeWordEnabled
          : DEFAULT_CONFIG.wakeWordEnabled,
      wakePhrases: sanitizeWakePhrases(parsed.wakePhrases),
      readyGreeting:
        typeof parsed.readyGreeting === "string" && parsed.readyGreeting.trim()
          ? parsed.readyGreeting.trim()
          : DEFAULT_CONFIG.readyGreeting,
      autoGreetOnAwaken:
        typeof parsed.autoGreetOnAwaken === "boolean"
          ? parsed.autoGreetOnAwaken
          : DEFAULT_CONFIG.autoGreetOnAwaken,
      autoSleepSeconds:
        typeof parsed.autoSleepSeconds === "number" && Number.isFinite(parsed.autoSleepSeconds)
          ? Math.max(0, Math.min(600, Math.round(parsed.autoSleepSeconds)))
          : DEFAULT_CONFIG.autoSleepSeconds
    };
    if (voiceCheck.migrated) {
      try {
        writeStoredConfig(result);
      } catch {
        // Best-effort persistence on migration
      }
    }
    return result;
  } catch {
    return { ...DEFAULT_CONFIG };
  }
}

function writeStoredConfig(cfg: StoredConfig): void {
  const filePath = getConfigPath();
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  fs.writeFileSync(filePath, JSON.stringify(cfg, null, 2), "utf8");
}

export function resolveApiKey(): string | undefined {
  const stored = readStoredConfig();
  if (stored.apiKey && stored.apiKey.trim().length > 0) {
    return stored.apiKey.trim();
  }
  const envKey = process.env.GEMINI_API_KEY;
  if (envKey && envKey.trim().length > 0) {
    return envKey.trim();
  }
  return undefined;
}

export function resolveOpenAIApiKey(): string | undefined {
  const stored = readStoredConfig();
  if (stored.openaiApiKey && stored.openaiApiKey.trim().length > 0) {
    return stored.openaiApiKey.trim();
  }
  const envKey = process.env.OPENAI_API_KEY;
  if (envKey && envKey.trim().length > 0) {
    return envKey.trim();
  }
  return undefined;
}

export function maskApiKey(key?: string): string {
  if (!key) return "";
  if (key.length <= 8) return "****";
  return `${key.slice(0, 4)}...${key.slice(-4)}`;
}

export function getPublicConfig(): TianjiConfig {
  const stored = readStoredConfig();
  const effectiveKey = resolveApiKey();
  const effectiveOpenaiKey = resolveOpenAIApiKey();
  return {
    llmProvider: stored.llmProvider,
    localModel: stored.localModel,
    localSupportsTools: stored.localSupportsTools,
    localSupportsVision: stored.localSupportsVision,
    skydiveMode: stored.skydiveMode,
    localVisionModel: stored.localVisionModel,
    sttModel: stored.sttModel,
    hasApiKey: Boolean(effectiveKey),
    maskedApiKey: maskApiKey(effectiveKey),
    openaiBaseUrl: stored.openaiBaseUrl,
    hasOpenaiApiKey: Boolean(effectiveOpenaiKey),
    maskedOpenaiApiKey: maskApiKey(effectiveOpenaiKey),
    openaiModel: stored.openaiModel,
    openaiSupportsTools: stored.openaiSupportsTools,
    openaiSupportsVision: stored.openaiSupportsVision,
    voice: stored.voice,
    voiceStyle: stored.voiceStyle,
    etherealVoiceEffect: stored.etherealVoiceEffect,
    screenVisionFpsMs: stored.screenVisionFpsMs,
    sfxEnabled: stored.sfxEnabled,
    confirmSensitiveActions: stored.confirmSensitiveActions,
    thinkingLevel: stored.thinkingLevel,
    autoLaunch: stored.autoLaunch,
    startHidden: stored.startHidden,
    wakeWordEnabled: stored.wakeWordEnabled,
    wakePhrases: [...stored.wakePhrases],
    readyGreeting: stored.readyGreeting,
    autoGreetOnAwaken: stored.autoGreetOnAwaken,
    autoSleepSeconds: stored.autoSleepSeconds
  };
}

export function updateConfig(update: TianjiConfigUpdate): TianjiConfig {
  const current = readStoredConfig();
  const next: StoredConfig = { ...current };

  if (update.llmProvider !== undefined) {
    next.llmProvider = sanitizeLlmProvider(update.llmProvider);
  }
  if (typeof update.localModel === "string" && update.localModel.trim()) {
    next.localModel = update.localModel.trim();
  }
  if (typeof update.localSupportsTools === "boolean") {
    next.localSupportsTools = update.localSupportsTools;
  }
  if (typeof update.localSupportsVision === "boolean") {
    next.localSupportsVision = update.localSupportsVision;
  }
  if (update.skydiveMode !== undefined) {
    next.skydiveMode = sanitizeSkydiveMode(update.skydiveMode);
  }
  if (typeof update.localVisionModel === "string" && update.localVisionModel.trim()) {
    next.localVisionModel = update.localVisionModel.trim();
  }
  if (update.sttModel !== undefined) {
    next.sttModel = sanitizeSttModel(update.sttModel);
  }
  if (update.clearApiKey) {
    delete next.apiKey;
  } else if (typeof update.apiKey === "string") {
    const trimmed = update.apiKey.trim();
    if (trimmed) {
      next.apiKey = trimmed;
    }
  }
  if (typeof update.openaiBaseUrl === "string") {
    next.openaiBaseUrl = normalizeOpenAIBaseUrl(update.openaiBaseUrl);
  }
  if (update.clearOpenaiApiKey) {
    delete next.openaiApiKey;
  } else if (typeof update.openaiApiKey === "string") {
    const trimmed = update.openaiApiKey.trim();
    if (trimmed) {
      next.openaiApiKey = trimmed;
    }
  }
  if (typeof update.openaiModel === "string" && update.openaiModel.trim()) {
    next.openaiModel = update.openaiModel.trim();
  }
  if (typeof update.openaiSupportsTools === "boolean") {
    next.openaiSupportsTools = update.openaiSupportsTools;
  }
  if (typeof update.openaiSupportsVision === "boolean") {
    next.openaiSupportsVision = update.openaiSupportsVision;
  }

  if (typeof update.voice === "string") {
    next.voice = normalizeFemaleVoice(update.voice).voice;
  }
  if (update.voiceStyle !== undefined) {
    next.voiceStyle = sanitizeVoiceStyle(update.voiceStyle);
  }
  if (typeof update.etherealVoiceEffect === "boolean") {
    next.etherealVoiceEffect = update.etherealVoiceEffect;
  }
  if (typeof update.screenVisionFpsMs === "number" && Number.isFinite(update.screenVisionFpsMs)) {
    next.screenVisionFpsMs = Math.max(800, Math.min(5000, Math.round(update.screenVisionFpsMs)));
  }
  if (typeof update.sfxEnabled === "boolean") {
    next.sfxEnabled = update.sfxEnabled;
  }
  if (typeof update.confirmSensitiveActions === "boolean") {
    next.confirmSensitiveActions = update.confirmSensitiveActions;
  }
  if (
    update.thinkingLevel === "minimal" ||
    update.thinkingLevel === "low" ||
    update.thinkingLevel === "medium"
  ) {
    next.thinkingLevel = update.thinkingLevel;
  }
  if (typeof update.autoLaunch === "boolean") {
    next.autoLaunch = update.autoLaunch;
  }
  if (typeof update.startHidden === "boolean") {
    next.startHidden = update.startHidden;
  }
  if (typeof update.wakeWordEnabled === "boolean") {
    next.wakeWordEnabled = update.wakeWordEnabled;
  }
  if (Array.isArray(update.wakePhrases)) {
    next.wakePhrases = sanitizeWakePhrases(update.wakePhrases);
  }
  if (typeof update.readyGreeting === "string") {
    const trimmed = update.readyGreeting.trim();
    next.readyGreeting = trimmed || DEFAULT_READY_GREETING;
  }
  if (typeof update.autoGreetOnAwaken === "boolean") {
    next.autoGreetOnAwaken = update.autoGreetOnAwaken;
  }
  if (typeof update.autoSleepSeconds === "number" && Number.isFinite(update.autoSleepSeconds)) {
    next.autoSleepSeconds = Math.max(0, Math.min(600, Math.round(update.autoSleepSeconds)));
  }

  writeStoredConfig(next);
  return getPublicConfig();
}

export function appendAuditLog(entry: Record<string, unknown>): void {
  try {
    const logPath = getAuditLogPath();
    fs.mkdirSync(path.dirname(logPath), { recursive: true });
    const sanitized = {
      ts: new Date().toISOString(),
      ...entry
    };
    fs.appendFileSync(logPath, `${JSON.stringify(sanitized)}\n`, "utf8");
  } catch {
    // Ignore audit log errors so assistant stays responsive
  }
}
