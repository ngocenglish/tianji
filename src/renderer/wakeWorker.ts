import { env, pipeline } from "@huggingface/transformers";
import { sanitizeSttTranscript, type SttMode } from "../shared/sttFilter";

type AsrCallable = (
  audio: Float32Array,
  options?: Record<string, unknown>
) => Promise<{ text?: string } | Array<{ text?: string }>>;

let asr: AsrCallable | null = null;
let loadingPromise: Promise<AsrCallable> | null = null;

function configureRuntime(): void {
  env.allowLocalModels = false;
  env.useBrowserCache = true;
  const ortBase = self.location.href.includes("/assets/")
    ? new URL("../ort/", self.location.href).href
    : new URL("./ort/", self.location.href).href;
  const wasmCfg = env.backends?.onnx?.wasm;
  if (wasmCfg) {
    wasmCfg.wasmPaths = {
      mjs: `${ortBase}ort-wasm-simd-threaded.asyncify.mjs`,
      wasm: `${ortBase}ort-wasm-simd-threaded.asyncify.wasm`
    };
    // Avoid SharedArrayBuffer COOP/COEP requirement inside Electron file:// pages
    wasmCfg.numThreads = 1;
  }
}

async function ensurePipeline(): Promise<AsrCallable> {
  if (asr) return asr;
  if (loadingPromise) return loadingPromise;

  configureRuntime();

  loadingPromise = (async () => {
    const models = [
      "onnx-community/PhoWhisper-base-ONNX",
      "onnx-community/whisper-base",
      "onnx-community/whisper-tiny"
    ];
    let lastError: unknown = null;

    for (const modelId of models) {
      try {
        self.postMessage({
          type: "status",
          status: "loading",
          progress: 0,
          message: `Đang tải mô hình nghe khẩu lệnh (${modelId})...`
        });

        const loaded = await pipeline(
          "automatic-speech-recognition",
          modelId,
          {
            dtype: "q8",
            device: "wasm",
            progress_callback: (info: { status?: string; progress?: number; file?: string }) => {
              if (typeof info.progress === "number") {
                self.postMessage({
                  type: "status",
                  status: "loading",
                  progress: Math.round(info.progress),
                  message: info.file ? `Đang tải ${info.file}` : undefined
                });
              }
            }
          }
        );

        asr = loaded as unknown as AsrCallable;
        self.postMessage({ type: "status", status: "ready" });
        return asr;
      } catch (err) {
        lastError = err;
      }
    }

    loadingPromise = null;
    const msg =
      lastError instanceof Error ? lastError.message : String(lastError);
    self.postMessage({
      type: "status",
      status: "error",
      message: `Không tải được mô hình wake-word offline: ${msg}`
    });
    throw lastError;
  })();

  return loadingPromise;
}

self.addEventListener("message", async (ev: MessageEvent) => {
  const data = ev.data as
    | { type: "init" }
    | {
        type: "transcribe";
        id: number;
        generation?: number;
        mode?: SttMode;
        audio: Float32Array;
      };

  if (!data || typeof data !== "object") return;

  if (data.type === "init") {
    try {
      await ensurePipeline();
    } catch {
      // Status already posted
    }
    return;
  }

  if (data.type === "transcribe") {
    const mode: SttMode = data.mode === "command" ? "command" : "wake";
    try {
      const transcriber = await ensurePipeline();
      const output = await transcriber(data.audio, {
        language: "vietnamese",
        task: "transcribe",
        return_timestamps: false,
        condition_on_previous_text: false,
        no_repeat_ngram_size: 3,
        repetition_penalty: 1.18,
        max_new_tokens: mode === "wake" ? 28 : 96
      });
      const rawText = Array.isArray(output)
        ? output.map((item) => item.text ?? "").join(" ").trim()
        : (output?.text ?? "").trim();
      const text = sanitizeSttTranscript(rawText, mode);

      self.postMessage({
        type: "result",
        id: data.id,
        generation: data.generation,
        text
      });
    } catch (err) {
      self.postMessage({
        type: "result",
        id: data.id,
        generation: data.generation,
        text: "",
        error: err instanceof Error ? err.message : String(err)
      });
    }
  }
});
