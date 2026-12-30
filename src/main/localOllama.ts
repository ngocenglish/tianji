import { execFileSync, spawn } from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";
import type { LocalOllamaStatus } from "../shared/types";

export const OLLAMA_API_ORIGIN = "http://127.0.0.1:11434";
export const OLLAMA_OPENAI_BASE_URL = "http://127.0.0.1:11434/v1";
export const DEFAULT_LOCAL_MODEL = "qwen2.5:3b";

export function findOllamaExecutable(): string | null {
  const candidates: string[] = [];
  if (process.env.LOCALAPPDATA) {
    candidates.push(path.join(process.env.LOCALAPPDATA, "Programs", "Ollama", "ollama.exe"));
  }
  candidates.push("C:\\Program Files\\Ollama\\ollama.exe");
  if (process.env.ProgramFiles) {
    candidates.push(path.join(process.env.ProgramFiles, "Ollama", "ollama.exe"));
  }

  for (const candidate of candidates) {
    try {
      if (fs.existsSync(candidate)) {
        return candidate;
      }
    } catch {
      // Ignore inaccessible path
    }
  }

  try {
    const output = execFileSync("where.exe", ["ollama"], {
      encoding: "utf8",
      windowsHide: true,
      timeout: 3000
    });
    const firstLine = output
      .split(/\r?\n/)
      .map((line) => line.trim())
      .find((line) => line.length > 0 && fs.existsSync(line));
    if (firstLine) {
      return firstLine;
    }
  } catch {
    // ollama not on PATH
  }

  return null;
}

export async function fetchOllamaModels(timeoutMs = 3000): Promise<string[] | null> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const res = await fetch(`${OLLAMA_API_ORIGIN}/api/tags`, {
      method: "GET",
      signal: controller.signal
    });
    if (!res.ok) {
      return null;
    }
    const json = (await res.json()) as {
      models?: Array<{ name?: string }>;
    };
    const names = Array.isArray(json.models)
      ? json.models
          .map((m) => (typeof m.name === "string" ? m.name.trim() : ""))
          .filter((name) => name.length > 0)
      : [];
    return Array.from(new Set(names)).sort((a, b) => a.localeCompare(b));
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

export async function ensureLocalOllamaRunning(): Promise<boolean> {
  if ((await fetchOllamaModels(2000)) !== null) {
    return true;
  }

  const exe = findOllamaExecutable();
  if (!exe) {
    return false;
  }

  try {
    const child = spawn(exe, ["serve"], {
      detached: true,
      stdio: "ignore",
      windowsHide: true
    });
    child.unref();
  } catch {
    return false;
  }

  for (let i = 0; i < 8; i++) {
    await new Promise((resolve) => setTimeout(resolve, 500));
    if ((await fetchOllamaModels(1200)) !== null) {
      return true;
    }
  }

  return false;
}

export async function getLocalOllamaStatus(activeModel: string): Promise<LocalOllamaStatus> {
  const targetModel = activeModel.trim() || DEFAULT_LOCAL_MODEL;
  const models = await fetchOllamaModels(2500);
  if (models !== null) {
    const hasTarget = models.some(
      (m) => m === targetModel || m.split(":")[0] === targetModel
    );
    const message = hasTarget
      ? `Ollama đang chạy (${models.length} model). Sẵn sàng: ${targetModel}`
      : models.length > 0
      ? `Ollama đang chạy (${models.length} model), nhưng chưa có "${targetModel}". Chạy: ollama pull ${targetModel}`
      : `Ollama đang chạy nhưng chưa có model nào. Chạy: ollama pull ${targetModel}`;
    return {
      installed: true,
      running: true,
      models,
      activeModel: targetModel,
      message
    };
  }

  const exe = findOllamaExecutable();
  if (exe !== null) {
    return {
      installed: true,
      running: false,
      models: [],
      activeModel: targetModel,
      message: "Ollama đã cài nhưng chưa chạy — TianJi sẽ tự khởi động khi kết nối."
    };
  }

  return {
    installed: false,
    running: false,
    models: [],
    activeModel: targetModel,
    message: "Chưa tìm thấy Ollama trên PC. Hãy cài Ollama (winget install Ollama.Ollama)."
  };
}
