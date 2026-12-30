export type SttMode = "wake" | "command";

export interface PreparedSttAudio {
  audio: Float32Array;
  rms: number;
  peak: number;
  voicedRatio: number;
  valid: boolean;
}

const KNOWN_HALLUCINATIONS = [
  "cam on cac ban da xem",
  "cam on cac ban da theo doi",
  "hay subscribe",
  "hay dang ky kenh",
  "dang ky kenh",
  "ghien mi go",
  "la la school",
  "phu de boi",
  "subtitles by",
  "thank you for watching",
  "thanks for watching"
];

function normalizeForCheck(text: string): string {
  return text
    .toLowerCase()
    .replace(/[đĐ]/g, "d")
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[^a-z0-9\s]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

function stripNonSpeechTags(text: string): string {
  return text
    .replace(/\[[^\]]*\]/g, " ")
    .replace(/\((?:nhạc|âm nhạc|music|applause|laughter|silence|blank)[^)]*\)/gi, " ")
    .replace(/♪[^♪]*♪/g, " ")
    .replace(/[♪♫]+/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

function hasConsecutiveNgramLoop(tokens: string[]): boolean {
  const maxN = Math.min(8, Math.floor(tokens.length / 2));
  for (let n = 1; n <= maxN; n++) {
    for (let i = 0; i <= tokens.length - n; i++) {
      let repeats = 1;
      while (i + (repeats + 1) * n <= tokens.length) {
        let same = true;
        for (let k = 0; k < n; k++) {
          if (tokens[i + k] !== tokens[i + repeats * n + k]) {
            same = false;
            break;
          }
        }
        if (!same) break;
        repeats += 1;
      }
      if (repeats >= 3) {
        return true;
      }
      if (tokens.length >= 8 && repeats >= 2 && repeats * n >= tokens.length * 0.6) {
        return true;
      }
    }
  }
  return false;
}

function collapseImmediateTailRepeat(text: string): string {
  const rawTokens = text.split(/\s+/).filter(Boolean);
  if (rawTokens.length < 4) return text;
  const normTokens = rawTokens.map(normalizeForCheck);

  for (let n = Math.min(5, Math.floor(rawTokens.length / 2)); n >= 2; n--) {
    const startA = rawTokens.length - 2 * n;
    const startB = rawTokens.length - n;
    let same = true;
    for (let k = 0; k < n; k++) {
      if (!normTokens[startA + k] || normTokens[startA + k] !== normTokens[startB + k]) {
        same = false;
        break;
      }
    }
    if (same) {
      return rawTokens.slice(0, startB).join(" ").replace(/[,.;:]+$/, "").trim();
    }
  }
  return text;
}

export function sanitizeSttTranscript(raw: string, mode: SttMode = "command"): string {
  const stripped = stripNonSpeechTags(raw ?? "");
  if (!stripped) return "";

  const normalized = normalizeForCheck(stripped);
  if (!normalized) return "";

  for (const phrase of KNOWN_HALLUCINATIONS) {
    if (normalized.includes(phrase)) {
      return "";
    }
  }

  const tokens = normalized.split(" ").filter(Boolean);
  if (tokens.length === 0) return "";

  if (hasConsecutiveNgramLoop(tokens)) {
    return "";
  }

  if (tokens.length >= 10) {
    const uniqueCount = new Set(tokens).size;
    if (uniqueCount / tokens.length < 0.4) {
      return "";
    }
  }

  const collapsed = collapseImmediateTailRepeat(stripped);
  if (!collapsed) return "";

  if (mode === "wake") {
    const wakeWords = collapsed.split(/\s+/).filter(Boolean);
    if (collapsed.length > 80 || wakeWords.length > 12) {
      return "";
    }
    return collapsed;
  }

  if (collapsed.length > 280) {
    return "";
  }

  return collapsed;
}

export function prepareAudioForStt(
  samples: Float32Array,
  sampleRate = 16_000
): PreparedSttAudio {
  if (!samples || samples.length === 0) {
    return { audio: new Float32Array(0), rms: 0, peak: 0, voicedRatio: 0, valid: false };
  }

  // Remove DC offset into a fresh buffer
  let sum = 0;
  for (let i = 0; i < samples.length; i++) sum += samples[i];
  const mean = sum / samples.length;

  const centered = new Float32Array(samples.length);
  for (let i = 0; i < samples.length; i++) {
    centered[i] = samples[i] - mean;
  }

  // Trim leading and trailing silence using 20ms frames
  const frameSize = Math.max(1, Math.round(sampleRate * 0.02));
  const frameCount = Math.floor(centered.length / frameSize);
  const trimThreshold = 0.008;

  let firstVoiced = -1;
  let lastVoiced = -1;
  for (let f = 0; f < frameCount; f++) {
    const start = f * frameSize;
    const end = Math.min(centered.length, start + frameSize);
    let sq = 0;
    for (let i = start; i < end; i++) sq += centered[i] * centered[i];
    const fRms = Math.sqrt(sq / Math.max(1, end - start));
    if (fRms >= trimThreshold) {
      if (firstVoiced === -1) firstVoiced = f;
      lastVoiced = f;
    }
  }

  if (firstVoiced === -1) {
    return { audio: new Float32Array(0), rms: 0, peak: 0, voicedRatio: 0, valid: false };
  }

  const margin = Math.round(sampleRate * 0.12);
  const trimStart = Math.max(0, firstVoiced * frameSize - margin);
  const trimEnd = Math.min(centered.length, (lastVoiced + 1) * frameSize + margin);
  const trimmed = centered.slice(trimStart, trimEnd);

  let sqTotal = 0;
  let peak = 0;
  for (let i = 0; i < trimmed.length; i++) {
    const v = trimmed[i];
    sqTotal += v * v;
    const av = Math.abs(v);
    if (av > peak) peak = av;
  }
  let rms = Math.sqrt(sqTotal / Math.max(1, trimmed.length));

  const trimmedFrames = Math.floor(trimmed.length / frameSize);
  let voicedFrames = 0;
  for (let f = 0; f < trimmedFrames; f++) {
    const start = f * frameSize;
    const end = Math.min(trimmed.length, start + frameSize);
    let sq = 0;
    for (let i = start; i < end; i++) sq += trimmed[i] * trimmed[i];
    const fRms = Math.sqrt(sq / Math.max(1, end - start));
    if (fRms >= 0.015) voicedFrames += 1;
  }
  const voicedRatio = trimmedFrames > 0 ? voicedFrames / trimmedFrames : 0;

  const minLen = Math.round(sampleRate * 0.28);
  const valid =
    trimmed.length >= minLen &&
    peak >= 0.045 &&
    rms >= 0.012 &&
    voicedRatio >= 0.14;

  if (!valid) {
    return { audio: trimmed, rms, peak, voicedRatio, valid: false };
  }

  // Gentle RMS-based normalization toward 0.11 with gain strictly clamped to [1.0, 2.4]
  // (avoids boosting quiet room noise into loud static)
  const targetRms = 0.11;
  const maxSafeGain = 0.85 / Math.max(1e-6, peak);
  const gain = Math.max(1.0, Math.min(2.4, maxSafeGain, targetRms / Math.max(1e-6, rms)));
  if (gain > 1.001) {
    for (let i = 0; i < trimmed.length; i++) {
      trimmed[i] = Math.max(-1, Math.min(1, trimmed[i] * gain));
    }
    peak = Math.min(1, peak * gain);
    rms = rms * gain;
  }

  return { audio: trimmed, rms, peak, voicedRatio, valid: true };
}
