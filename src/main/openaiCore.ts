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

export async function runOpenAIChatLoop(
  options: OpenAIChatLoopOptions
): Promise<OpenAIChatLoopResult> {
  const baseUrl = normalizeOpenAIBaseUrl(options.baseUrl);
  const maxHops = options.maxHops ?? 4;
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
  const toolsExecuted: string[] = [];
  let finalRawText = "";

  for (let hop = 0; hop < maxHops; hop++) {
    const payload: Record<string, unknown> = {
      model: options.model,
      messages,
      temperature: 0.4
    };
    if (useTools) {
      payload.tools = openAiTools;
      payload.tool_choice = "auto";
    }

    let resp = await postChatCompletion(baseUrl, options.apiKey, payload, timeoutMs);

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

  // Store clean text-only history (bounded, without heavy image payloads)
  const updatedHistory: OpenAIChatMessage[] = [
    ...options.history,
    { role: "user" as const, content: options.userText },
    { role: "assistant" as const, content: reply }
  ].slice(-16);

  return {
    reply,
    viSubtitle,
    toolsExecuted,
    updatedHistory
  };
}
