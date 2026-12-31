import { hasCjkCharacters, lookupKnownViTranslation } from "../shared/replyParser";
import type { VoiceStyle } from "../shared/types";
import type { TranscriptEntry } from "./liveClient";

export class TranscriptView {
  private feed: HTMLDivElement;
  private telemetryStrip: HTMLDivElement;
  private captionElements = new Map<string, HTMLDivElement>();
  private lastLiveModelCaptionId: string | null = null;
  private getVoiceStyle: () => VoiceStyle;

  constructor(
    feed: HTMLDivElement,
    telemetryStrip: HTMLDivElement,
    getVoiceStyle: () => VoiceStyle
  ) {
    this.feed = feed;
    this.telemetryStrip = telemetryStrip;
    this.getVoiceStyle = getVoiceStyle;
  }

  getLastModelCaptionId(): string | null {
    return this.lastLiveModelCaptionId;
  }

  updateTelemetry(summary: {
    turns: number;
    lastSttMs?: number;
    lastLlmMs?: number;
    lastTotalMs?: number;
    lastToolCount?: number;
  }): void {
    const parts: string[] = [];
    if (typeof summary.lastSttMs === "number") {
      parts.push(`STT ${(summary.lastSttMs / 1000).toFixed(1)}s`);
    }
    if (typeof summary.lastLlmMs === "number") {
      parts.push(`AI ${(summary.lastLlmMs / 1000).toFixed(1)}s`);
    }
    if (typeof summary.lastTotalMs === "number") {
      parts.push(`Tổng ${(summary.lastTotalMs / 1000).toFixed(1)}s`);
    }
    if (typeof summary.lastToolCount === "number" && summary.lastToolCount > 0) {
      parts.push(`${summary.lastToolCount} tool`);
    }
    if (parts.length > 0) {
      this.telemetryStrip.textContent = parts.join(" · ");
      this.telemetryStrip.classList.remove("hidden");
    }
  }

  setCaptionViSubtitle(captionId: string, viText: string): void {
    const cleaned = viText.trim();
    if (!cleaned) return;
    const el = this.captionElements.get(captionId);
    if (!el) return;
    let sub = el.querySelector(".caption-vi-sub") as HTMLDivElement | null;
    if (!sub) {
      sub = document.createElement("div");
      sub.className = "caption-vi-sub";
      el.appendChild(sub);
    }
    sub.textContent = `Dịch: ${cleaned}`;
    this.feed.scrollTop = this.feed.scrollHeight;
  }

  attachViSubtitleIfNeeded(captionId: string, text: string): void {
    if (this.getVoiceStyle() !== "guofeng_zh" || !hasCjkCharacters(text)) {
      return;
    }
    const known = lookupKnownViTranslation(text);
    if (known) {
      this.setCaptionViSubtitle(captionId, known);
      return;
    }
    void window.tianji
      .translateToVietnamese(text)
      .then((vi) => {
        if (vi) this.setCaptionViSubtitle(captionId, vi);
      })
      .catch(() => {
        // Subtitle is best-effort and never blocks speech
      });
  }

  appendOrUpdate(
    entry: TranscriptEntry,
    viSubtitle?: string,
    toolsExecuted?: string[]
  ): void {
    const empty = this.feed.querySelector(".transcript-empty");
    if (empty) empty.remove();

    let el = this.captionElements.get(entry.id);
    if (!el) {
      el = document.createElement("div");
      el.className = `caption-item ${entry.source}`;
      const role = document.createElement("div");
      role.className = "caption-role";
      role.textContent =
        entry.source === "user"
          ? "Chủ nhân"
          : entry.source === "model"
          ? "Thiên Cơ"
          : "Hệ thống";
      const body = document.createElement("div");
      body.className = "caption-body";
      el.appendChild(role);
      el.appendChild(body);
      this.feed.appendChild(el);
      this.captionElements.set(entry.id, el);
    }

    const body = el.querySelector(".caption-body");
    if (body) {
      body.textContent = entry.text;
    }

    if (entry.source === "model") {
      this.lastLiveModelCaptionId = entry.id;
    }

    if (toolsExecuted && toolsExecuted.length > 0) {
      let tag = el.querySelector(".caption-tools-tag") as HTMLDivElement | null;
      if (!tag) {
        tag = document.createElement("div");
        tag.className = "caption-tools-tag";
        el.appendChild(tag);
      }
      const uniq = Array.from(new Set(toolsExecuted));
      tag.textContent = `✓ Đã thực thi: ${uniq.join(", ")}`;
    }

    if (viSubtitle) {
      this.setCaptionViSubtitle(entry.id, viSubtitle);
    } else if (entry.source === "model" && entry.final) {
      this.attachViSubtitleIfNeeded(entry.id, entry.text);
    }

    this.feed.scrollTop = this.feed.scrollHeight;
  }
}
