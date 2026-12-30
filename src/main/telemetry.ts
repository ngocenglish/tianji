import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";

export interface TurnMetric {
  ts: string;
  sttMs?: number;
  sttEngine?: string;
  llmMs: number;
  llmEngine: string;
  toolCount: number;
  totalMs: number;
  fastPath?: boolean;
}

export interface TelemetrySummary {
  turns: number;
  lastSttMs?: number;
  lastSttEngine?: string;
  lastLlmMs?: number;
  lastLlmEngine?: string;
  lastTotalMs?: number;
  lastToolCount?: number;
  avgTotalMs?: number;
}

const recentTurns: TurnMetric[] = [];
let pendingSttMs: number | undefined;
let pendingSttEngine: string | undefined;

function getMetricsPath(): string {
  const appData =
    process.env.APPDATA || path.join(os.homedir(), "AppData", "Roaming");
  return path.join(appData, "TianJi", "metrics.jsonl");
}

function appendJsonl(entry: TurnMetric, filePath = getMetricsPath()): void {
  try {
    fs.mkdirSync(path.dirname(filePath), { recursive: true });
    fs.appendFileSync(filePath, `${JSON.stringify(entry)}\n`, "utf8");
  } catch {
    // Non-fatal
  }
}

export function recordSttLatency(ms: number, engine: string): void {
  pendingSttMs = Math.max(0, Math.round(ms));
  pendingSttEngine = engine;
}

export function recordTurnMetric(
  input: {
    llmMs: number;
    llmEngine: string;
    toolCount: number;
    fastPath?: boolean;
    sttMs?: number;
    sttEngine?: string;
  },
  persistPath?: string
): TurnMetric {
  const sttMs = input.sttMs ?? pendingSttMs;
  const sttEngine = input.sttEngine ?? pendingSttEngine;
  pendingSttMs = undefined;
  pendingSttEngine = undefined;

  const llmMs = Math.max(0, Math.round(input.llmMs));
  const totalMs = (sttMs ?? 0) + llmMs;
  const entry: TurnMetric = {
    ts: new Date().toISOString(),
    sttMs,
    sttEngine,
    llmMs,
    llmEngine: input.llmEngine,
    toolCount: input.toolCount,
    totalMs,
    fastPath: input.fastPath
  };

  recentTurns.push(entry);
  if (recentTurns.length > 50) {
    recentTurns.shift();
  }
  appendJsonl(entry, persistPath);
  return entry;
}

export function getTelemetrySummary(): TelemetrySummary {
  if (recentTurns.length === 0) {
    return {
      turns: 0,
      lastSttMs: pendingSttMs,
      lastSttEngine: pendingSttEngine
    };
  }
  const last = recentTurns[recentTurns.length - 1];
  const avg = Math.round(
    recentTurns.reduce((sum, item) => sum + item.totalMs, 0) / recentTurns.length
  );
  return {
    turns: recentTurns.length,
    lastSttMs: last.sttMs,
    lastSttEngine: last.sttEngine,
    lastLlmMs: last.llmMs,
    lastLlmEngine: last.llmEngine,
    lastTotalMs: last.totalMs,
    lastToolCount: last.toolCount,
    avgTotalMs: avg
  };
}

export function formatLatencyLine(summary: TelemetrySummary): string {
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
  return parts.join(" · ");
}
