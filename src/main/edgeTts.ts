import { EdgeTTS } from "@andresaya/edge-tts";
import type { SpeechSynthesisResult, VoiceStyle } from "../shared/types";

export const DEFAULT_XIAOXIAO_VOICE = "zh-CN-XiaoxiaoNeural";

export const EDGE_FEMALE_VOICES = new Set([
  "zh-CN-XiaoxiaoNeural",
  "zh-CN-XiaoyiNeural",
  "vi-VN-HoaiMyNeural"
]);

export function isEdgeVoice(voice: string): boolean {
  return EDGE_FEMALE_VOICES.has(voice);
}

export function cleanTextForSpeech(raw: string): string {
  return raw
    .replace(/```[\s\S]*?```/g, " ")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/https?:\/\/\S+/g, " ")
    .replace(/\*\*([^*]+)\*\*/g, "$1")
    .replace(/\*([^*]+)\*/g, "$1")
    .replace(/[#_~>]+/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

export function resolveEdgeVoiceForText(
  requestedVoice: string,
  _text: string,
  _voiceStyle: VoiceStyle
): string {
  if (requestedVoice === "zh-CN-XiaoxiaoMultilingualNeural") {
    return DEFAULT_XIAOXIAO_VOICE;
  }
  return EDGE_FEMALE_VOICES.has(requestedVoice)
    ? requestedVoice
    : DEFAULT_XIAOXIAO_VOICE;
}

export async function synthesizeEdgeSpeech(
  text: string,
  voice: string,
  voiceStyle: VoiceStyle
): Promise<SpeechSynthesisResult> {
  const cleaned = cleanTextForSpeech(text);
  if (!cleaned) {
    throw new Error("Không có nội dung văn bản để đọc.");
  }

  const usedVoice = resolveEdgeVoiceForText(voice, cleaned, voiceStyle);
  const tts = new EdgeTTS({ timeout: 10_000 });
  const result = await tts.generate(cleaned, usedVoice, {
    outputFormat: "audio-24khz-48kbitrate-mono-mp3",
    rate: "-4%",
    timeout: 10_000
  });

  if (!result.audio || result.audio.byteLength === 0) {
    throw new Error("Không nhận được dữ liệu âm thanh từ dịch vụ giọng Xiaoxiao.");
  }

  return {
    audioBase64: Buffer.from(result.audio).toString("base64"),
    mimeType: "audio/mpeg",
    usedVoice
  };
}
