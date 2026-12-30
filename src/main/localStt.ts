import { spawn, type ChildProcess } from "node:child_process";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { sanitizeSttTranscript, type SttMode } from "../shared/sttFilter";
import type { LocalSttResult, LocalSttStatus, SttModelPref } from "../shared/types";

export const LOCAL_STT_PORT = 18178;
const LOCAL_STT_HOST = "127.0.0.1";
const LOCAL_STT_ORIGIN = `http://${LOCAL_STT_HOST}:${LOCAL_STT_PORT}`;

const MODEL_PRIORITY: Record<SttModelPref, string[]> = {
  fast_small: [
    "ggml-small-q5_1.bin",
    "ggml-PhoWhisper-small.bin",
    "ggml-large-v3-turbo-q5_0.bin"
  ],
  accurate_turbo: [
    "ggml-large-v3-turbo-q5_0.bin",
    "ggml-small-q5_1.bin",
    "ggml-PhoWhisper-small.bin"
  ],
  phowhisper: [
    "ggml-PhoWhisper-small.bin",
    "ggml-small-q5_1.bin",
    "ggml-large-v3-turbo-q5_0.bin"
  ],
  gemini_flash: [
    "ggml-small-q5_1.bin",
    "ggml-PhoWhisper-small.bin",
    "ggml-large-v3-turbo-q5_0.bin"
  ]
};

function getEngineName(modelName: string): string {
  const lower = modelName.toLowerCase();
  if (lower.includes("turbo")) return "whisper-large-v3-turbo";
  if (lower.includes("phowhisper")) return "phowhisper-native";
  return "whisper-small-fast";
}

let serverProc: ChildProcess | null = null;
let startPromise: Promise<boolean> | null = null;
let activeModelPref: SttModelPref = "fast_small";
let runningModelName: string | null = null;

export function setPreferredSttModel(pref: SttModelPref): void {
  activeModelPref = pref;
}

export function getSttDirectory(): string {
  const appData =
    process.env.APPDATA || path.join(os.homedir(), "AppData", "Roaming");
  return path.join(appData, "TianJi", "stt");
}

function findSttAssets(
  pref: SttModelPref = activeModelPref
): { exePath: string; modelPath: string; modelName: string } | null {
  const dir = getSttDirectory();
  const exePath = path.join(dir, "whisper-server.exe");
  if (!fs.existsSync(exePath)) return null;

  const list = MODEL_PRIORITY[pref] ?? MODEL_PRIORITY.fast_small;
  for (const modelName of list) {
    const modelPath = path.join(dir, modelName);
    if (fs.existsSync(modelPath)) {
      return { exePath, modelPath, modelName };
    }
  }
  return null;
}

export function encodeFloat32ToWavBuffer(
  samples: Float32Array,
  sampleRate = 16_000
): Buffer {
  const numSamples = samples.length;
  const dataBytes = numSamples * 2;
  const buf = Buffer.alloc(44 + dataBytes);

  // RIFF header
  buf.write("RIFF", 0, "ascii");
  buf.writeUInt32LE(36 + dataBytes, 4);
  buf.write("WAVE", 8, "ascii");

  // fmt subchunk (PCM mono 16-bit)
  buf.write("fmt ", 12, "ascii");
  buf.writeUInt32LE(16, 16);
  buf.writeUInt16LE(1, 20); // PCM format
  buf.writeUInt16LE(1, 22); // mono
  buf.writeUInt32LE(sampleRate, 24);
  buf.writeUInt32LE(sampleRate * 2, 28); // byte rate
  buf.writeUInt16LE(2, 32); // block align
  buf.writeUInt16LE(16, 34); // bits per sample

  // data subchunk
  buf.write("data", 36, "ascii");
  buf.writeUInt32LE(dataBytes, 40);

  let offset = 44;
  for (let i = 0; i < numSamples; i++) {
    const clamped = Math.max(-1, Math.min(1, samples[i]));
    const int16 = clamped < 0 ? Math.round(clamped * 0x8000) : Math.round(clamped * 0x7fff);
    buf.writeInt16LE(int16, offset);
    offset += 2;
  }

  return buf;
}

async function pingLocalSttServer(timeoutMs = 1500): Promise<boolean> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const res = await fetch(`${LOCAL_STT_ORIGIN}/`, {
      method: "GET",
      signal: controller.signal
    });
    return res.status >= 200 && res.status < 500;
  } catch {
    return false;
  } finally {
    clearTimeout(timer);
  }
}

export async function ensureLocalSttRunning(): Promise<boolean> {
  if (await pingLocalSttServer(1200)) {
    return true;
  }
  if (startPromise) {
    return startPromise;
  }

  startPromise = (async () => {
    const assets = findSttAssets();
    if (!assets) return false;

    const cpuThreads = Math.max(4, Math.min(8, os.cpus().length - 2));
    const args = [
      "--host",
      LOCAL_STT_HOST,
      "--port",
      String(LOCAL_STT_PORT),
      "-m",
      assets.modelPath,
      "-l",
      "vi",
      "-t",
      String(cpuThreads),
      "-bs",
      "1",
      "-bo",
      "1",
      "--no-timestamps",
      "--suppress-nst"
    ];

    try {
      const child = spawn(assets.exePath, args, {
        cwd: path.dirname(assets.exePath),
        stdio: "ignore",
        windowsHide: true
      });
      serverProc = child;
      runningModelName = assets.modelName;
      child.on("exit", () => {
        if (serverProc === child) {
          serverProc = null;
          runningModelName = null;
        }
      });
      child.on("error", () => {
        if (serverProc === child) {
          serverProc = null;
          runningModelName = null;
        }
      });
    } catch {
      runningModelName = null;
      return false;
    }

    for (let i = 0; i < 20; i++) {
      await new Promise((resolve) => setTimeout(resolve, 500));
      if (await pingLocalSttServer(1000)) {
        return true;
      }
      if (!serverProc) {
        return false;
      }
    }
    return false;
  })();

  try {
    return await startPromise;
  } finally {
    startPromise = null;
  }
}

export function stopLocalSttServer(): void {
  if (serverProc) {
    try {
      serverProc.kill();
    } catch {
      // Ignore
    }
    serverProc = null;
  }
  runningModelName = null;
}

export async function restartLocalSttIfNeeded(preferred: SttModelPref): Promise<boolean> {
  activeModelPref = preferred;
  const assets = findSttAssets(preferred);
  if (!assets) return false;
  if (serverProc && runningModelName === assets.modelName && (await pingLocalSttServer(1000))) {
    return true;
  }
  stopLocalSttServer();
  await new Promise((resolve) => setTimeout(resolve, 250));
  return ensureLocalSttRunning();
}

export async function getLocalSttStatus(): Promise<LocalSttStatus> {
  const assets = findSttAssets();
  if (!assets) {
    return {
      available: false,
      running: false,
      engine: "wasm-fallback",
      message: "Chưa cài PhoWhisper native — dùng bộ nghe dự phòng trong trình duyệt."
    };
  }

  const running = await pingLocalSttServer(1200);
  const engine = getEngineName(assets.modelName);
  return {
    available: true,
    running,
    engine,
    modelName: assets.modelName,
    message: running
      ? `STT native đang chạy (${assets.modelName}).`
      : `STT native sẵn sàng (${assets.modelName}).`
  };
}

export async function transcribeWithLocalStt(
  samples: Float32Array,
  mode: SttMode,
  wakePhrases: string[]
): Promise<LocalSttResult> {
  const assets = findSttAssets();
  const engine = assets ? getEngineName(assets.modelName) : "phowhisper-native";
  const running = await ensureLocalSttRunning();
  if (!running) {
    return { text: "", engine };
  }

  const wavBuf = encodeFloat32ToWavBuffer(samples, 16_000);
  const wavBlob = new Blob([new Uint8Array(wavBuf)], { type: "audio/wav" });
  const form = new FormData();
  form.append("file", wavBlob, "audio.wav");
  form.append("temperature", "0.0");
  form.append("response_format", "json");
  form.append("language", "vi");

  const vocabBase = wakePhrases.length > 0 ? wakePhrases.join(", ") : "Tiểu Cơ, Tiểu Linh";
  if (mode === "wake") {
    form.append("prompt", vocabBase);
  } else {
    form.append(
      "prompt",
      `${vocabBase}, YouTube, Chrome, Spotify, Zalo, Facebook, Google, mở bài hát, phát nhạc, tăng âm lượng, giảm âm lượng`
    );
  }

  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 20_000);
  try {
    const res = await fetch(`${LOCAL_STT_ORIGIN}/inference`, {
      method: "POST",
      body: form,
      signal: controller.signal
    });
    if (!res.ok) {
      return { text: "", engine };
    }
    const json = (await res.json()) as { text?: string };
    const cleaned = sanitizeSttTranscript(json.text ?? "", mode);
    return { text: cleaned, engine };
  } catch {
    return { text: "", engine };
  } finally {
    clearTimeout(timer);
  }
}
