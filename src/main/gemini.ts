import { GoogleGenAI } from "@google/genai";
import type {
  LiveSessionCredentials,
  TextCommandFallbackResult,
  ToolExecutionResult,
  VoiceCatalogItem
} from "../shared/types";
import { getPublicConfig, resolveApiKey } from "./config";
import { isEdgeVoice } from "./edgeTts";
import { buildSystemPrompt } from "./promptBuilder";
import {
  hasCjkCharacters,
  lookupKnownViTranslation,
  splitZhAndVi
} from "../shared/replyParser";
import { TIANJI_TOOLS } from "./toolDefs";

export { buildSystemPrompt };

export const CURATED_FEMALE_VOICES: VoiceCatalogItem[] = [
  { id: "zh-CN-XiaoxiaoNeural", label: "Xiaoxiao (Natural) (Mainland) — mặc định", gender: "female", pitch: "high" },
  { id: "zh-CN-XiaoyiNeural", label: "Xiaoyi (Natural) (Mainland) — Tiểu Nghệ trẻ trung", gender: "female", pitch: "high" },
  { id: "vi-VN-HoaiMyNeural", label: "Hoài My (Natural) — Nữ Việt Nam chuẩn", gender: "female", pitch: "medium" },
  { id: "Vindemiatrix", label: "Vindemiatrix — Thanh cao, tiên tử (Gemini Live)", gender: "female", pitch: "high" },
  { id: "Leda", label: "Leda — Trẻ trung, trong trẻo (Gemini Live)", gender: "female", pitch: "high" },
  { id: "Kore", label: "Kore — Điềm tĩnh, uy nghi (Gemini Live)", gender: "female", pitch: "medium" },
  { id: "Aoede", label: "Aoede — Bay bổng, thanh thoát (Gemini Live)", gender: "female", pitch: "medium" },
  { id: "Achernar", label: "Achernar — Mềm mại, thoát tục (Gemini Live)", gender: "female", pitch: "medium" },
  { id: "Sulafat", label: "Sulafat — Ấm áp, trang nhã (Gemini Live)", gender: "female", pitch: "medium" },
  { id: "Zephyr", label: "Zephyr — Sáng trong, thanh lịch (Gemini Live)", gender: "female", pitch: "high" },
  { id: "Despina", label: "Despina — Mượt mà, khoan thai (Gemini Live)", gender: "female", pitch: "medium" },
  { id: "Callirrhoe", label: "Callirrhoe — Êm dịu, nhẹ nhàng (Gemini Live)", gender: "female", pitch: "medium" }
];

export async function createLiveSession(): Promise<LiveSessionCredentials> {
  const apiKey = resolveApiKey();
  if (!apiKey) {
    throw new Error(
      "Chưa có Gemini API Key. Hãy mở mục Linh Thạch (Cài đặt) trong TianJi Quyển để nhập khóa."
    );
  }

  const config = getPublicConfig();
  const client = new GoogleGenAI({ apiKey, apiVersion: "v1beta" });

  // When an Edge Neural voice (e.g. Xiaoxiao) is selected, Gemini Live still needs
  // a valid prebuilt voice name while the renderer mutes remote audio & plays Xiaoxiao.
  const selectedVoice = config.voice || "zh-CN-XiaoxiaoNeural";
  const geminiVoice = isEdgeVoice(selectedVoice) ? "Vindemiatrix" : selectedVoice;
  const speechEntry =
    config.voiceStyle === "guofeng_zh"
      ? { voice: geminiVoice, language: "zh-CN" }
      : { voice: geminiVoice };

  const interaction = await client.interactions.create({
    model: "gemini-live-1",
    store: false,
    system_instruction: buildSystemPrompt({
      wakePhrases: config.wakePhrases,
      readyGreeting: config.readyGreeting,
      voiceStyle: config.voiceStyle
    }),
    tools: [...TIANJI_TOOLS, { type: "google_search" }],
    generation_config: {
      thinking_level: config.thinkingLevel,
      speech_config: [speechEntry]
    },
    api_version: "v1beta"
  });

  const token = await client.interactions.authTokens.create(interaction.id, {
    api_version: "v1beta"
  });

  if (!token.auth_token) {
    throw new Error("Không nhận được auth_token từ Gemini Live API.");
  }

  return {
    interactionId: interaction.id,
    authToken: token.auth_token,
    voice: selectedVoice,
    thinkingLevel: config.thinkingLevel
  };
}

export async function listChineseAndVietnameseVoices(): Promise<VoiceCatalogItem[]> {
  return CURATED_FEMALE_VOICES;
}

const FALLBACK_TEXT_MODELS = ["gemini-2.5-flash", "gemini-2.0-flash"];

export async function runTextCommandTurn(
  userText: string,
  toolRunner: (name: string, args: Record<string, unknown>) => Promise<ToolExecutionResult>
): Promise<TextCommandFallbackResult> {
  const apiKey = resolveApiKey();
  if (!apiKey) {
    throw new Error("Chưa có Gemini API Key. Hãy nạp khóa tại mục Linh Thạch.");
  }

  const config = getPublicConfig();
  const client = new GoogleGenAI({ apiKey });
  const basePrompt = buildSystemPrompt({
    wakePhrases: config.wakePhrases,
    readyGreeting: config.readyGreeting,
    voiceStyle: config.voiceStyle
  });
  const systemInstruction =
    config.voiceStyle === "guofeng_zh"
      ? `${basePrompt}\n\nĐịnh dạng bắt buộc cho phản hồi văn bản:\n- Luôn trả lời trên đúng 1 dòng theo mẫu: <câu tiếng Trung cổ phong> ||VI|| <bản dịch tiếng Việt ngắn gọn>\n- Ví dụ: 谨遵主命，已为主人打开。 ||VI|| Tuân lệnh chủ nhân, đã mở giúp người.`
      : basePrompt;

  const functionDeclarations = TIANJI_TOOLS.map((t) => ({
    name: t.name,
    description: t.description,
    parametersJsonSchema: t.parameters
  }));

  const toolsExecuted: string[] = [];
  let lastError: unknown = null;

  for (const model of FALLBACK_TEXT_MODELS) {
    try {
      const contents: Array<Record<string, unknown>> = [
        { role: "user", parts: [{ text: userText }] }
      ];

      for (let hop = 0; hop < 3; hop++) {
        const res = await client.models.generateContent({
          model,
          contents: contents as never,
          config: {
            systemInstruction,
            tools: [{ functionDeclarations }]
          }
        });

        const calls = res.functionCalls;
        if (!calls || calls.length === 0) {
          const rawText = (res.text ?? "").trim();
          const fallbackZh = "天机已遵命完成。";
          const parsed = splitZhAndVi(
            rawText ||
              (config.voiceStyle === "guofeng_zh"
                ? fallbackZh
                : config.readyGreeting)
          );
          return {
            reply: parsed.spokenZh,
            viSubtitle: parsed.viSubtitle,
            toolsExecuted
          };
        }

        const candidateContent = res.candidates?.[0]?.content;
        if (candidateContent) {
          contents.push(candidateContent as unknown as Record<string, unknown>);
        }

        const responseParts: Array<Record<string, unknown>> = [];
        for (const call of calls) {
          if (!call.name) continue;
          toolsExecuted.push(call.name);
          const args =
            call.args && typeof call.args === "object"
              ? (call.args as Record<string, unknown>)
              : {};
          const toolRes = await toolRunner(call.name, args);
          responseParts.push({
            functionResponse: {
              name: call.name,
              response: toolRes.ok
                ? (toolRes.data ?? { ok: true })
                : { error: toolRes.error ?? "failed" }
            }
          });
        }

        contents.push({ role: "user", parts: responseParts });
      }

      return {
        reply:
          config.voiceStyle === "guofeng_zh"
            ? "天机已遵命完成。"
            : "Bản linh đã phụng mệnh thi triển.",
        viSubtitle:
          config.voiceStyle === "guofeng_zh"
            ? "Thiên Cơ đã phụng mệnh hoàn tất."
            : undefined,
        toolsExecuted
      };
    } catch (err) {
      lastError = err;
    }
  }

  throw lastError instanceof Error
    ? lastError
    : new Error("Không thể xử lý lệnh qua Gemini Flash.");
}

export async function translateChineseToVietnamese(zhText: string): Promise<string> {
  const cleaned = zhText.trim();
  if (!cleaned || !hasCjkCharacters(cleaned)) return "";

  const known = lookupKnownViTranslation(cleaned);
  if (known) return known;

  const apiKey = resolveApiKey();
  if (!apiKey) return "";

  const client = new GoogleGenAI({ apiKey });
  for (const model of FALLBACK_TEXT_MODELS) {
    try {
      const res = await client.models.generateContent({
        model,
        contents: `Dịch ngắn gọn câu tiếng Trung cổ phong sau sang tiếng Việt tự nhiên, trang nhã (chỉ trả về duy nhất câu dịch tiếng Việt, không giải thích): ${cleaned}`
      });
      const out = (res.text ?? "").trim();
      if (out) return out;
    } catch {
      // Try next fallback model
    }
  }
  return "";
}
