import { desktopCapturer, screen } from "electron";
import * as crypto from "node:crypto";
import type { ScreenFrameResult } from "../shared/types";

const SIZE_STEPS: Array<{ width: number; height: number }> = [
  { width: 960, height: 540 },
  { width: 768, height: 432 },
  { width: 640, height: 360 }
];

const QUALITY_STEPS = [62, 48, 36, 26, 18];

export async function captureCompressedScreenFrame(
  maxBytes = 44_000
): Promise<ScreenFrameResult> {
  const primary = screen.getPrimaryDisplay();
  const safeMax = Math.max(8_000, Math.min(46_000, maxBytes));

  for (const size of SIZE_STEPS) {
    const sources = await desktopCapturer.getSources({
      types: ["screen"],
      thumbnailSize: size
    });

    const match =
      sources.find((s) => s.display_id === String(primary.id)) ?? sources[0];
    if (!match) {
      throw new Error("Không tìm thấy nguồn màn hình để chụp.");
    }

    const image = match.thumbnail;
    if (image.isEmpty()) {
      continue;
    }

    for (const quality of QUALITY_STEPS) {
      const buf = image.toJPEG(quality);
      if (buf.byteLength <= safeMax) {
        const hash = crypto.createHash("sha1").update(buf).digest("hex").slice(0, 16);
        const actualSize = image.getSize();
        return {
          base64: buf.toString("base64"),
          byteLength: buf.byteLength,
          width: actualSize.width,
          height: actualSize.height,
          hash
        };
      }
    }
  }

  throw new Error("Không thể nén khung hình màn hình dưới giới hạn DataChannel.");
}
