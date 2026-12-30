export const DEFAULT_WAKE_PHRASES = ["Tiểu Cơ", "Tiểu Linh"];
export const DEFAULT_READY_GREETING = "Hệ thống Thiên Cơ đã sẵn sàng.";

export interface WakeMatchResult {
  matched: boolean;
  phrase?: string;
  normalizedTranscript: string;
}

const PHONETIC_ALIASES: Record<string, string[]> = {
  "tieu co": [
    "tieu co",
    "tieu ca",
    "tieu cu",
    "tieu ko",
    "tieu go",
    "thieu co",
    "chieu co",
    "kieu co",
    "xiaoji",
    "xiao ji"
  ],
  "tieu linh": [
    "tieu linh",
    "tieu lenh",
    "tieu dinh",
    "tieu binh",
    "tieu ninh",
    "thieu linh",
    "chieu linh",
    "kieu linh",
    "tieu lin",
    "xiaoling",
    "xiao ling"
  ],
  "bay dau": [
    "bay dau",
    "bay do",
    "bai dau",
    "by dau",
    "pay dau",
    "may dau",
    "bay dao",
    "bui dau",
    "vai dau"
  ],
  "thien co": [
    "thien co",
    "tien co",
    "thien ca",
    "thien cu",
    "thien ko",
    "chien co",
    "thien go",
    "tianji",
    "tian ji"
  ]
};

export function normalizeVietnamese(input: string): string {
  return input
    .toLowerCase()
    .replace(/[đĐ]/g, "d")
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[^a-z0-9\s]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

export function parseWakePhrases(raw: string): string[] {
  const parts = raw
    .split(/[,\n]+/)
    .map((p) => p.trim())
    .filter((p) => p.length > 0);
  if (parts.length === 0) {
    return [...DEFAULT_WAKE_PHRASES];
  }
  const seen = new Set<string>();
  const unique: string[] = [];
  for (const part of parts) {
    const key = normalizeVietnamese(part);
    if (!key || seen.has(key)) continue;
    seen.add(key);
    unique.push(part);
  }
  return unique.length > 0 ? unique : [...DEFAULT_WAKE_PHRASES];
}

export function levenshtein(a: string, b: string): number {
  if (a === b) return 0;
  if (a.length === 0) return b.length;
  if (b.length === 0) return a.length;

  const prev = new Array<number>(b.length + 1);
  const curr = new Array<number>(b.length + 1);
  for (let j = 0; j <= b.length; j++) prev[j] = j;

  for (let i = 1; i <= a.length; i++) {
    curr[0] = i;
    for (let j = 1; j <= b.length; j++) {
      const cost = a[i - 1] === b[j - 1] ? 0 : 1;
      curr[j] = Math.min(
        curr[j - 1] + 1,
        prev[j] + 1,
        prev[j - 1] + cost
      );
    }
    for (let j = 0; j <= b.length; j++) prev[j] = curr[j];
  }
  return prev[b.length];
}

export function matchWakePhrase(
  transcript: string,
  phrases: string[]
): WakeMatchResult {
  const normalizedTranscript = normalizeVietnamese(transcript);
  if (!normalizedTranscript) {
    return { matched: false, normalizedTranscript };
  }

  const effectivePhrases =
    phrases.length > 0 ? phrases : DEFAULT_WAKE_PHRASES;
  const words = normalizedTranscript.split(" ");

  for (const originalPhrase of effectivePhrases) {
    const normPhrase = normalizeVietnamese(originalPhrase);
    if (!normPhrase) continue;

    const candidates = [
      normPhrase,
      ...(PHONETIC_ALIASES[normPhrase] ?? [])
    ];

    // 1. Direct normalized substring match against phrase & phonetic aliases
    for (const candidate of candidates) {
      if (normalizedTranscript.includes(candidate)) {
        return { matched: true, phrase: originalPhrase, normalizedTranscript };
      }
    }

    // 2. Sliding word-window fuzzy match
    const phraseWords = normPhrase.split(" ");
    const winLen = phraseWords.length;
    const maxDist = normPhrase.length >= 8 ? 2 : normPhrase.length >= 5 ? 1 : 0;

    if (maxDist > 0 && words.length >= winLen) {
      for (let i = 0; i <= words.length - winLen; i++) {
        const windowStr = words.slice(i, i + winLen).join(" ");
        if (levenshtein(windowStr, normPhrase) <= maxDist) {
          return {
            matched: true,
            phrase: originalPhrase,
            normalizedTranscript
          };
        }
      }
    }
  }

  return { matched: false, normalizedTranscript };
}
