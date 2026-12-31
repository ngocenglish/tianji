export const KNOWN_ZH_VI_MAP: Record<string, string> = {
  "天机系统已就绪，请主人吩咐。":
    "Hệ thống Thiên Cơ đã sẵn sàng, mời chủ nhân truyền lệnh.",
  "天机系统已就绪，请主人吩咐":
    "Hệ thống Thiên Cơ đã sẵn sàng, mời chủ nhân truyền lệnh.",
  "天机已遵命完成。": "Thiên Cơ đã phụng mệnh hoàn tất.",
  "天机已遵命完成": "Thiên Cơ đã phụng mệnh hoàn tất.",
  "谨遵主命。": "Kính tuân mệnh chủ nhân.",
  "天机在此。": "Thiên Cơ có mặt.",
  "我在。": "Có tôi.",
  "我在": "Có tôi."
};

export function hasCjkCharacters(text: string): boolean {
  return /[\u4e00-\u9fff]/.test(text);
}

export function lookupKnownViTranslation(zhText: string): string | undefined {
  const trimmed = zhText.trim();
  if (!trimmed) return undefined;
  return (
    KNOWN_ZH_VI_MAP[trimmed] ??
    KNOWN_ZH_VI_MAP[trimmed.replace(/[。！!？?]+$/, "")]
  );
}

export function splitZhAndVi(raw: string): {
  spokenZh: string;
  viSubtitle?: string;
} {
  const trimmed = raw.replace(/<think>[\s\S]*?<\/think>/gi, "").trim();
  if (!trimmed) {
    return { spokenZh: "" };
  }

  const markerRegex = /\|\|\s*VI\s*\|\|/i;
  if (markerRegex.test(trimmed)) {
    const parts = trimmed.split(markerRegex);
    const spokenZh = (parts[0] ?? "").replace(/\|\|\s*VI\s*\|\|/gi, "").trim();
    const viSubtitle = parts
      .slice(1)
      .join(" ")
      .replace(/\|\|\s*VI\s*\|\|/gi, "")
      .trim();
    return {
      spokenZh: spokenZh || trimmed,
      viSubtitle: viSubtitle || lookupKnownViTranslation(spokenZh)
    };
  }

  // Also support bare "||" separator when CJK text precedes it (e.g. from Qwen 27B)
  const bareIdx = trimmed.indexOf("||");
  if (bareIdx > 0) {
    const left = trimmed.slice(0, bareIdx).trim();
    const right = trimmed
      .slice(bareIdx + 2)
      .replace(/^VI\s*\|\|\s*/i, "")
      .trim();
    if (left && right && hasCjkCharacters(left)) {
      return {
        spokenZh: left,
        viSubtitle: right
      };
    }
  }

  return {
    spokenZh: trimmed,
    viSubtitle: lookupKnownViTranslation(trimmed)
  };
}
