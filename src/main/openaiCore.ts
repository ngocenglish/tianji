import { splitZhAndVi } from "../shared/replyParser";
import type { ToolExecutionResult } from "../shared/types";
import type { FunctionToolDeclaration } from "./toolDefs";

export interface OpenAIMessagePart {
  type: "text" | "image_url";
  text?: string;
  image_url?: { url: string };
}

export interface OpenAIToolCall {
  id: string;
  type: "function";
  function: {
    name: string;
    arguments: string;
  };
}

export interface OpenAIChatMessage {
  role: "system" | "user" | "assistant" | "tool";
  content: string | OpenAIMessagePart[] | null;
  tool_calls?: OpenAIToolCall[];
  tool_call_id?: string;
  name?: string;
}

export interface OpenAIToolSchema {
  type: "function";
  function: {
    name: string;
    description: string;
    parameters: Record<string, unknown>;
  };
}

export interface OpenAIChatLoopOptions {
  baseUrl: string;
  apiKey?: string;
  model: string;
  systemPrompt: string;
  history: OpenAIChatMessage[];
  userText: string;
  tools: FunctionToolDeclaration[];
  supportsTools: boolean;
  supportsVision: boolean;
  initialScreenBase64?: string;
  fallbackReply: string;
  fallbackViSubtitle?: string;
  toolRunner: (
    name: string,
    args: Record<string, unknown>
  ) => Promise<ToolExecutionResult>;
  maxHops?: number;
  timeoutMs?: number;
  onProgress?: (msg: string) => void;
  onSpeechChunk?: (sentence: string) => void;
}

export interface OpenAIChatLoopResult {
  reply: string;
  viSubtitle?: string;
  toolsExecuted: string[];
  updatedHistory: OpenAIChatMessage[];
}

export function stripThinkingTags(text: string): string {
  return (text ?? "").replace(/<think>[\s\S]*?<\/think>/gi, "").trim();
}

function normalizeForIntent(text: string): string {
  return (text ?? "")
    .toLowerCase()
    .replace(/[đĐ]/g, "d")
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[^a-z0-9\s]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

const ACTION_INTENT_REGEX =
  /(\bmo\b|\bbat\b|\btat\b|\bphat\b|\bchay\b|tang am|giam am|tat tieng|\bbam\b|\bnhan\b|\bclick\b|dien vao|\bgo\b|\bcuon\b|\bdong\b|thu nho|phong to|tim file|tim kiem|chup man|tam dung|dung nhac|tiep tuc|bai tiep|bai truoc|chuyen bai|qua bai|doi bai|bo qua|\bnext\b|\bskip\b|\btua\b|toan man hinh|fullscreen|quay lai|lui lai|\bback\b|\bpause\b|\bstop\b|chuyen cua so|chuyen tab|mo tab|dong tab|tai lai|refresh|\bf5\b|sao chep|\bcopy\b|\bdan\b|\bpaste\b|khoa man hinh|\block\b|luu ghi nho|nho giup|vao web|truy cap|\bopen\b|\bplay\b|\blaunch\b|\bmute\b|\bunmute\b|\bvolume\b)/;

export function requiresToolAction(userText: string): boolean {
  const normalized = normalizeForIntent(userText);
  if (!normalized) return false;
  return ACTION_INTENT_REGEX.test(normalized);
}

export function normalizeOpenAIBaseUrl(raw: string): string {
  let cleaned = (raw ?? "").trim().replace(/\/+$/, "");
  if (!cleaned) {
    return "http://localhost:11434/v1";
  }
  cleaned = cleaned.replace(/\/chat\/completions$/i, "").replace(/\/+$/, "");
  return cleaned || "http://localhost:11434/v1";
}

export function toOpenAITools(tools: FunctionToolDeclaration[]): OpenAIToolSchema[] {
  return tools.map((t) => ({
    type: "function",
    function: {
      name: t.name,
      description: t.description,
      parameters: t.parameters
    }
  }));
}

export function parseOpenAIToolArguments(raw: unknown): Record<string, unknown> {
  if (!raw) return {};
  if (typeof raw === "object" && !Array.isArray(raw)) {
    return raw as Record<string, unknown>;
  }
  if (typeof raw === "string") {
    const trimmed = raw.trim();
    if (!trimmed) return {};
    try {
      const parsed = JSON.parse(trimmed);
      if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
        return parsed as Record<string, unknown>;
      }
    } catch {
      return {};
    }
  }
  return {};
}

interface ChatCompletionResponse {
  choices?: Array<{
    message?: {
      role?: string;
      content?: string | null;
      tool_calls?: OpenAIToolCall[];
    };
  }>;
  error?: { message?: string };
}

async function postChatCompletion(
  baseUrl: string,
  apiKey: string | undefined,
  body: Record<string, unknown>,
  timeoutMs: number
): Promise<{ status: number; json: ChatCompletionResponse; rawText: string }> {
  const headers: Record<string, string> = {
    "Content-Type": "application/json"
  };
  if (apiKey && apiKey.trim()) {
    headers.Authorization = `Bearer ${apiKey.trim()}`;
  }

  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const res = await fetch(`${baseUrl}/chat/completions`, {
      method: "POST",
      headers,
      body: JSON.stringify(body),
      signal: controller.signal
    });
    const rawText = await res.text();
    let json: ChatCompletionResponse = {};
    try {
      json = JSON.parse(rawText) as ChatCompletionResponse;
    } catch {
      // Non-JSON response body
    }
    return { status: res.status, json, rawText };
  } finally {
    clearTimeout(timer);
  }
}

interface StreamDeltaToolCall {
  index?: number;
  id?: string;
  type?: string;
  function?: { name?: string; arguments?: string };
}

async function postChatCompletionStream(
  baseUrl: string,
  apiKey: string | undefined,
  body: Record<string, unknown>,
  timeoutMs: number,
  onSpeechChunk: (sentence: string) => void
): Promise<{ status: number; json: ChatCompletionResponse; rawText: string; streamedSpeech: boolean }> {
  const headers: Record<string, string> = {
    "Content-Type": "application/json",
    Accept: "text/event-stream"
  };
  if (apiKey && apiKey.trim()) {
    headers.Authorization = `Bearer ${apiKey.trim()}`;
  }

  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const res = await fetch(`${baseUrl}/chat/completions`, {
      method: "POST",
      headers,
      body: JSON.stringify({ ...body, stream: true }),
      signal: controller.signal
    });

    const ct = (res.headers.get("content-type") || "").toLowerCase();
    if (!res.ok || !ct.includes("text/event-stream") || !res.body) {
      const rawText = await res.text();
      let json: ChatCompletionResponse = {};
      try {
        json = JSON.parse(rawText) as ChatCompletionResponse;
      } catch {
        // Non-JSON response body
      }
      return { status: res.status, json, rawText, streamedSpeech: false };
    }

    const reader = res.body.getReader();
    const decoder = new TextDecoder("utf-8");
    let sseBuf = "";
    let fullContent = "";
    let emittedLen = 0;
    let stopEmitting = false;
    let emittedCount = 0;
    const toolMap = new Map<number, OpenAIToolCall>();

    const flushSentences = (force = false) => {
      if (stopEmitting) return;
      // Never emit unclosed <think> content or Vietnamese subtitle after ||VI||
      const lowerThinkStart = fullContent.toLowerCase().indexOf("<think>");
      const lowerThinkEnd = fullContent.toLowerCase().indexOf("</think>");
      if (lowerThinkStart !== -1 && lowerThinkEnd === -1) return;

      const cleaned = stripThinkingTags(fullContent);
      const sepMatch = cleaned.match(/\|\|/);
      const viIdx = sepMatch?.index ?? -1;
      const spokenPart = viIdx >= 0 ? cleaned.slice(0, viIdx) : cleaned;
      if (viIdx >= 0) {
        stopEmitting = true;
      }

      const pending = spokenPart.slice(emittedLen);
      if (!pending) return;

      const sentenceRe = /[^。！？!?\n]*[。！？!?\n]/g;
      let m: RegExpExecArray | null;
      let lastEnd = 0;
      while ((m = sentenceRe.exec(pending)) !== null) {
        const piece = m[0].trim();
        lastEnd = m.index + m[0].length;
        if (piece.length >= 2) {
          onSpeechChunk(piece);
          emittedCount += 1;
        }
      }
      emittedLen += lastEnd;

      if ((force || stopEmitting) && spokenPart.length > emittedLen) {
        const tail = spokenPart.slice(emittedLen).trim();
        emittedLen = spokenPart.length;
        if (tail.length >= 2) {
          onSpeechChunk(tail);
          emittedCount += 1;
        }
      }
    };

    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      sseBuf += decoder.decode(value, { stream: true });
      let nl: number;
      while ((nl = sseBuf.indexOf("\n")) !== -1) {
        const line = sseBuf.slice(0, nl).trim();
        sseBuf = sseBuf.slice(nl + 1);
        if (!line.startsWith("data:")) continue;
        const data = line.slice(5).trim();
        if (!data || data === "[DONE]") continue;
        try {
          const parsed = JSON.parse(data) as {
            choices?: Array<{
              delta?: { content?: string; tool_calls?: StreamDeltaToolCall[] };
            }>;
          };
          const delta = parsed.choices?.[0]?.delta;
          if (!delta) continue;
          if (typeof delta.content === "string" && delta.content.length > 0) {
            fullContent += delta.content;
            if (toolMap.size === 0) {
              flushSentences(false);
            }
          }
          if (Array.isArray(delta.tool_calls)) {
            for (const tc of delta.tool_calls) {
              const idx = typeof tc.index === "number" ? tc.index : 0;
              const prev = toolMap.get(idx) ?? {
                id: tc.id || `call_${idx}`,
                type: "function" as const,
                function: { name: "", arguments: "" }
              };
              if (tc.id) prev.id = tc.id;
              if (tc.function?.name) prev.function.name += tc.function.name;
              if (tc.function?.arguments) prev.function.arguments += tc.function.arguments;
              toolMap.set(idx, prev);
            }
          }
        } catch {
          // Ignore malformed SSE chunk
        }
      }
    }

    const toolCalls = Array.from(toolMap.entries())
      .sort((a, b) => a[0] - b[0])
      .map((e) => e[1]);

    if (toolCalls.length === 0) {
      flushSentences(true);
    }

    return {
      status: res.status,
      rawText: "",
      streamedSpeech: toolCalls.length === 0 && emittedCount > 0,
      json: {
        choices: [
          {
            message: {
              role: "assistant",
              content: fullContent || null,
              tool_calls: toolCalls.length > 0 ? toolCalls : undefined
            }
          }
        ]
      }
    };
  } finally {
    clearTimeout(timer);
  }
}

export async function runOpenAIChatLoop(
  options: OpenAIChatLoopOptions
): Promise<OpenAIChatLoopResult> {
  const baseUrl = normalizeOpenAIBaseUrl(options.baseUrl);
  const maxHops = options.maxHops ?? 10;
  const timeoutMs = options.timeoutMs ?? 45_000;

  const userContent: string | OpenAIMessagePart[] =
    options.supportsVision && options.initialScreenBase64
      ? [
          { type: "text", text: options.userText },
          {
            type: "image_url",
            image_url: {
              url: `data:image/jpeg;base64,${options.initialScreenBase64}`
            }
          }
        ]
      : options.userText;

  const messages: OpenAIChatMessage[] = [
    { role: "system", content: options.systemPrompt },
    ...options.history,
    { role: "user", content: userContent }
  ];

  const openAiTools = toOpenAITools(options.tools);
  let useTools = options.supportsTools && openAiTools.length > 0;
  const needsActionTool = useTools && requiresToolAction(options.userText);
  let forcedRetryDone = false;
  const toolsExecuted: string[] = [];
  let finalRawText = "";

  for (let hop = 0; hop < maxHops; hop++) {
    const forceToolThisHop = forcedRetryDone && toolsExecuted.length === 0;
    const payload: Record<string, unknown> = {
      model: options.model,
      messages,
      temperature: 0.15
    };
    if (useTools) {
      payload.tools = openAiTools;
      payload.tool_choice = forceToolThisHop ? "required" : "auto";
    }

    // Do NOT stream speech before confirming whether an imperative action actually called a tool
    const allowStream =
      Boolean(options.onSpeechChunk) && !(hop === 0 && needsActionTool);
    let resp: { status: number; json: ChatCompletionResponse; rawText: string; streamedSpeech?: boolean };
    if (allowStream && options.onSpeechChunk) {
      resp = await postChatCompletionStream(
        baseUrl,
        options.apiKey,
        payload,
        timeoutMs,
        options.onSpeechChunk
      );
    } else {
      resp = await postChatCompletion(baseUrl, options.apiKey, payload, timeoutMs);
    }

    // Graceful fallback if endpoint rejects tool_choice: "required" with HTTP 400
    if (
      resp.status === 400 &&
      forceToolThisHop &&
      /tool_choice|required/i.test(resp.json.error?.message || resp.rawText)
    ) {
      payload.tool_choice = "auto";
      resp = await postChatCompletion(baseUrl, options.apiKey, payload, timeoutMs);
    }

    // Graceful retry without tools if the local model endpoint rejects function calling
    if (
      resp.status === 400 &&
      useTools &&
      /tool|function/i.test(resp.json.error?.message || resp.rawText)
    ) {
      useTools = false;
      delete payload.tools;
      delete payload.tool_choice;
      resp = await postChatCompletion(baseUrl, options.apiKey, payload, timeoutMs);
    }

    if (resp.status < 200 || resp.status >= 300) {
      const errMsg =
        resp.json.error?.message ||
        resp.rawText.slice(0, 200) ||
        `HTTP ${resp.status}`;
      throw new Error(`LLM OpenAI-compatible lỗi (${resp.status}): ${errMsg}`);
    }

    const msg = resp.json.choices?.[0]?.message;
    if (!msg) {
      throw new Error("Endpoint OpenAI-compatible không trả về nội dung phản hồi.");
    }

    const toolCalls = Array.isArray(msg.tool_calls) ? msg.tool_calls : [];
    if (!useTools || toolCalls.length === 0) {
      if (
        hop === 0 &&
        useTools &&
        needsActionTool &&
        !forcedRetryDone
      ) {
        forcedRetryDone = true;
        messages.push({
          role: "user",
          content:
            "CẢNH BÁO: Bạn CHƯA gọi công cụ nào. Không được bịa đã hoàn thành. Hãy gọi ngay function tool tương ứng để thực thi trên Windows."
        });
        continue;
      }
      finalRawText = (msg.content ?? "").trim();
      break;
    }

    messages.push({
      role: "assistant",
      content: msg.content ?? null,
      tool_calls: toolCalls
    });

    let capturedFrameForVision: string | undefined;
    for (const tc of toolCalls) {
      const name = tc.function?.name;
      if (!name) continue;
      options.onProgress?.(`Bước ${hop + 1}/${maxHops}: ${name}...`);
      toolsExecuted.push(name);
      const args = parseOpenAIToolArguments(tc.function.arguments);
      const toolRes = await options.toolRunner(name, args);
      if (toolRes.screenFrameBase64 && options.supportsVision) {
        capturedFrameForVision = toolRes.screenFrameBase64;
      }
      messages.push({
        role: "tool",
        tool_call_id: tc.id || `call_${hop}_${name}`,
        name,
        content: JSON.stringify(
          toolRes.ok ? (toolRes.data ?? { ok: true }) : { error: toolRes.error ?? "failed" }
        )
      });
    }

    if (capturedFrameForVision) {
      messages.push({
        role: "user",
        content: [
          { type: "text", text: "Đây là ảnh chụp màn hình mới nhất từ capture_screen_context." },
          {
            type: "image_url",
            image_url: {
              url: `data:image/jpeg;base64,${capturedFrameForVision}`
            }
          }
        ]
      });
    }
  }

  const sanitizedRawText = stripThinkingTags(finalRawText);
  const parsed = splitZhAndVi(sanitizedRawText || options.fallbackReply);
  const reply = parsed.spokenZh || options.fallbackReply;
  const viSubtitle =
    parsed.viSubtitle ?? (!sanitizedRawText ? options.fallbackViSubtitle : undefined);

  // Store clean text-only history (bounded, without heavy image payloads),
  // explicitly marking executed tools so future turns never learn tool-less roleplay.
  const assistantHistoryText =
    toolsExecuted.length > 0
      ? `[Đã thực thi công cụ: ${toolsExecuted.join(", ")}] ${reply}`
      : reply;
  const updatedHistory: OpenAIChatMessage[] = [
    ...options.history,
    { role: "user" as const, content: options.userText },
    { role: "assistant" as const, content: assistantHistoryText }
  ].slice(-16);

  return {
    reply,
    viSubtitle,
    toolsExecuted,
    updatedHistory
  };
}
