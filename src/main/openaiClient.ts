import { hasCjkCharacters, lookupKnownViTranslation } from "../shared/replyParser";
import type {
  OpenAITestResult,
  TextCommandFallbackResult,
  TianjiConfig,
  ToolExecutionResult
} from "../shared/types";
import { getPublicConfig, resolveOpenAIApiKey } from "./config";
import {
  ensureLocalOllamaRunning,
  fetchOllamaModels,
  OLLAMA_OPENAI_BASE_URL
} from "./localOllama";
import {
  normalizeOpenAIBaseUrl,
  runOpenAIChatLoop,
  stripThinkingTags,
  type OpenAIChatMessage
} from "./openaiCore";
import { formatMemoriesForPrompt, loadMemoryStore } from "./memoryStore";
import { buildSystemPrompt } from "./promptBuilder";
import { captureCompressedScreenFrame } from "./screenCapture";
import { TIANJI_TOOLS } from "./toolDefs";
import { captureSetOfMark, formatMarkedElementsTable } from "./winAgent";
import { registerCapturedElements } from "./windowsTools";

let conversationHistory: OpenAIChatMessage[] = [];

interface ResolvedEndpoint {
  isLocal: boolean;
  baseUrl: string;
  apiKey?: string;
  model: string;
  supportsTools: boolean;
  supportsVision: boolean;
  timeoutMs: number;
}

function resolveEndpoint(
  cfg: TianjiConfig,
  providerOverride?: "local_pc" | "openai_compatible"
): ResolvedEndpoint {
  const provider = providerOverride ?? cfg.llmProvider;
  if (provider === "local_pc") {
    return {
      isLocal: true,
      baseUrl: OLLAMA_OPENAI_BASE_URL,
      apiKey: undefined,
      model: cfg.localModel,
      supportsTools: cfg.localSupportsTools,
      supportsVision: cfg.localSupportsVision,
      timeoutMs: 60_000
    };
  }
  return {
    isLocal: false,
    baseUrl: normalizeOpenAIBaseUrl(cfg.openaiBaseUrl),
    apiKey: resolveOpenAIApiKey(),
    model: cfg.openaiModel,
    supportsTools: cfg.openaiSupportsTools,
    supportsVision: cfg.openaiSupportsVision,
    timeoutMs: 45_000
  };
}

export function resetOpenAIHistory(): void {
  conversationHistory = [];
}

export interface OpenAITurnOptions {
  forceLocalVision?: boolean;
  onProgress?: (msg: string) => void;
  onSpeechChunk?: (sentence: string) => void;
}

export async function runOpenAICommandTurn(
  userText: string,
  toolRunner: (
    name: string,
    args: Record<string, unknown>
  ) => Promise<ToolExecutionResult>,
  includeScreen = false,
  options: OpenAITurnOptions = {}
): Promise<TextCommandFallbackResult> {
  const cfg = getPublicConfig();
  const endpoint = resolveEndpoint(
    cfg,
    options.forceLocalVision ? "local_pc" : undefined
  );
  if (options.forceLocalVision) {
    endpoint.model = cfg.localVisionModel || "qwen2.5vl:3b";
    endpoint.supportsVision = true;
    endpoint.supportsTools = true;
  }

  if (endpoint.isLocal) {
    const running = await ensureLocalOllamaRunning();
    if (!running) {
      throw new Error(
        "Chưa kết nối được Ollama trên PC (http://127.0.0.1:11434). Hãy kiểm tra Ollama đã cài và khởi động."
      );
    }
  }

  const mem = loadMemoryStore();
  const basePrompt = buildSystemPrompt({
    wakePhrases: cfg.wakePhrases,
    readyGreeting: cfg.readyGreeting,
    voiceStyle: cfg.voiceStyle,
    memoryContext: formatMemoriesForPrompt(mem.facts, mem.routines)
  });

  const systemPrompt =
    cfg.voiceStyle === "guofeng_zh"
      ? `${basePrompt}\n\nĐịnh dạng bắt buộc:\n- CHỈ sau khi đã gọi tool xong (hoặc khi chủ nhân chỉ trò chuyện không cần thao tác máy), mới trả lời đúng 1 dòng theo mẫu: <câu trả lời tiếng Trung cổ phong> ||VI|| <bản dịch tiếng Việt ngắn gọn của câu trả lời đó>\n- Trả lời trực tiếp kết quả thực tế (nếu tool báo lỗi thì nói rõ lỗi, không bịa thành công).`
      : basePrompt;

  let initialScreenBase64: string | undefined;
  let effectiveUserText = userText;
  if (includeScreen && endpoint.supportsVision) {
    options.onProgress?.("Thiên Nhãn đang quét màn hình Set-of-Mark...");
    try {
      const som = await captureSetOfMark({
        includeUi: true,
        drawMarks: true,
        maxElements: 60,
        maxWidth: 1280,
        quality: 72
      });
      registerCapturedElements(som.elements, som.screenWidth, som.screenHeight);
      initialScreenBase64 = som.imageBase64;
      effectiveUserText = `${userText}\n\n[Cửa sổ hiện tại: "${som.activeWindow}"]\n[Danh sách phần tử Set-of-Mark]:\n${formatMarkedElementsTable(som.elements)}`;
    } catch {
      try {
        const frame = await captureCompressedScreenFrame(44_000);
        initialScreenBase64 = frame.base64;
      } catch {
        // Optional screen attachment
      }
    }
  }

  const res = await runOpenAIChatLoop({
    baseUrl: endpoint.baseUrl,
    apiKey: endpoint.apiKey,
    model: endpoint.model,
    systemPrompt,
    history: conversationHistory,
    userText: effectiveUserText,
    tools: TIANJI_TOOLS,
    supportsTools: endpoint.supportsTools,
    supportsVision: endpoint.supportsVision,
    initialScreenBase64,
    timeoutMs: endpoint.timeoutMs,
    maxHops: 10,
    onProgress: options.onProgress,
    onSpeechChunk: options.onSpeechChunk,
    fallbackReply:
      cfg.voiceStyle === "guofeng_zh" ? "天机已遵命完成。" : "Bản linh đã phụng mệnh thi triển.",
    fallbackViSubtitle:
      cfg.voiceStyle === "guofeng_zh" ? "Thiên Cơ đã phụng mệnh hoàn tất." : undefined,
    toolRunner
  });

  conversationHistory = res.updatedHistory;
  return {
    reply: res.reply,
    viSubtitle: res.viSubtitle,
    toolsExecuted: res.toolsExecuted
  };
}

export async function translateWithOpenAI(zhText: string): Promise<string> {
  const cleaned = zhText.trim();
  if (!cleaned || !hasCjkCharacters(cleaned)) return "";

  const known = lookupKnownViTranslation(cleaned);
  if (known) return known;

  const cfg = getPublicConfig();
  const endpoint = resolveEndpoint(cfg);
  if (endpoint.isLocal) {
    const running = await ensureLocalOllamaRunning();
    if (!running) return "";
  }

  const headers: Record<string, string> = { "Content-Type": "application/json" };
  if (endpoint.apiKey) headers.Authorization = `Bearer ${endpoint.apiKey}`;

  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 18_000);
  try {
    const res = await fetch(`${endpoint.baseUrl}/chat/completions`, {
      method: "POST",
      headers,
      body: JSON.stringify({
        model: endpoint.model,
        temperature: 0.2,
        max_tokens: 120,
        messages: [
          {
            role: "system",
            content:
              "Bạn là biên dịch viên. Chỉ trả về duy nhất câu dịch tiếng Việt ngắn gọn, trang nhã cho câu tiếng Trung cổ phong được đưa ra."
          },
          { role: "user", content: cleaned }
        ]
      }),
      signal: controller.signal
    });
    if (!res.ok) return "";
    const json = (await res.json()) as {
      choices?: Array<{ message?: { content?: string } }>;
    };
    return stripThinkingTags(json.choices?.[0]?.message?.content ?? "");
  } catch {
    return "";
  } finally {
    clearTimeout(timer);
  }
}

export async function testOpenAIConnection(
  providerOverride?: "local_pc" | "openai_compatible"
): Promise<OpenAITestResult> {
  const cfg = getPublicConfig();
  const endpoint = resolveEndpoint(cfg, providerOverride);

  if (endpoint.isLocal) {
    const running = await ensureLocalOllamaRunning();
    if (!running) {
      return {
        ok: false,
        message:
          "Không tìm thấy hoặc không khởi động được Ollama trên PC (http://127.0.0.1:11434). Hãy cài Ollama trước."
      };
    }

    const installedModels = await fetchOllamaModels(3000);
    if (installedModels !== null) {
      const hasModel = installedModels.some(
        (m) => m === endpoint.model || m.split(":")[0] === endpoint.model
      );
      if (!hasModel) {
        const listHint =
          installedModels.length > 0
            ? ` Model đang có: ${installedModels.join(", ")}.`
            : "";
        return {
          ok: false,
          message: `Chưa có model "${endpoint.model}" trong Ollama.${listHint} Chạy: ollama pull ${endpoint.model}`
        };
      }
    }
  }

  const headers: Record<string, string> = { "Content-Type": "application/json" };
  if (endpoint.apiKey) headers.Authorization = `Bearer ${endpoint.apiKey}`;

  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), endpoint.isLocal ? 25_000 : 10_000);
  try {
    const res = await fetch(`${endpoint.baseUrl}/chat/completions`, {
      method: "POST",
      headers,
      body: JSON.stringify({
        model: endpoint.model,
        max_tokens: 24,
        messages: [{ role: "user", content: "Reply with OK only." }]
      }),
      signal: controller.signal
    });

    if (res.ok) {
      const label = endpoint.isLocal ? "Ollama cục bộ" : endpoint.baseUrl;
      return {
        ok: true,
        model: endpoint.model,
        message: `Kết nối thành công tới ${label} (model: ${endpoint.model}).`
      };
    }

    const errText = (await res.text()).slice(0, 180);
    return {
      ok: false,
      message: `Server trả HTTP ${res.status}: ${errText || "Kiểm tra tên model hoặc API Key."}`
    };
  } catch (err) {
    return {
      ok: false,
      message: `Không kết nối được ${endpoint.baseUrl}: ${err instanceof Error ? err.message : String(err)}`
    };
  } finally {
    clearTimeout(timer);
  }
}
