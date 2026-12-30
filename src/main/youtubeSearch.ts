export interface YouTubeVideoMatch {
  videoId: string;
  title: string;
  url: string;
}

function decodeJsonStringLiteral(raw: string): string {
  try {
    return JSON.parse(`"${raw}"`) as string;
  } catch {
    return raw.replace(/\\"/g, '"').replace(/\\u0026/gi, "&");
  }
}

export function parseYouTubeSearchHtml(
  html: string,
  limit = 5
): YouTubeVideoMatch[] {
  const results: YouTubeVideoMatch[] = [];
  const seen = new Set<string>();
  const re =
    /"videoRenderer":\{"videoId":"([a-zA-Z0-9_-]{11})"[\s\S]*?"title":\{"runs":\[\{"text":"((?:\\.|[^"\\])*)"/g;

  let match: RegExpExecArray | null;
  while ((match = re.exec(html)) !== null && results.length < limit) {
    const videoId = match[1];
    if (seen.has(videoId)) continue;
    seen.add(videoId);
    const title = decodeJsonStringLiteral(match[2]).trim();
    results.push({
      videoId,
      title: title || videoId,
      url: `https://www.youtube.com/watch?v=${videoId}`
    });
  }

  return results;
}

export async function searchYouTubeVideos(
  query: string,
  limit = 5
): Promise<YouTubeVideoMatch[]> {
  const cleaned = query.trim();
  if (!cleaned) return [];

  const searchUrl = `https://www.youtube.com/results?search_query=${encodeURIComponent(cleaned)}`;
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 8000);
  try {
    const res = await fetch(searchUrl, {
      method: "GET",
      headers: {
        "User-Agent":
          "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        "Accept-Language": "vi-VN,vi;q=0.9,en-US;q=0.8,en;q=0.7"
      },
      signal: controller.signal
    });
    if (!res.ok) return [];
    const html = await res.text();
    return parseYouTubeSearchHtml(html, limit);
  } catch {
    return [];
  } finally {
    clearTimeout(timer);
  }
}
