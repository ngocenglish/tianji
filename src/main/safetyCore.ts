export type CommandClassification = "safe" | "confirm" | "blocked";

export interface DisplayBounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface ScreenPoint {
  x: number;
  y: number;
}

const BLOCKED_PATTERNS: RegExp[] = [
  /\bformat(\.com|\.exe)?\s+[a-z]:/i,
  /\bdiskpart\b/i,
  /\bbcdedit\b/i,
  /\breg\s+delete\b/i,
  /\bstop-computer\b/i,
  /\brestart-computer\b/i,
  /\bshutdown(\.exe)?\s+\/[sr]/i,
  /\bremove-item\b[\s\S]*(-recurse|-r\b)[\s\S]*([a-z]:\\($|\s|["'])|\\windows\\|\\system32\\)/i,
  /\brm\s+-rf\s+(\/|[a-z]:\\)/i,
  /\bdel\s+\/[fsq]+[\s\S]*([a-z]:\\windows|\\system32)/i,
  /\bcmdkey\b/i,
  /\bmimikatz\b/i,
  /\bnetsh\s+advfirewall\s+set\b/i,
  /\bcipher\s+\/w/i,
  /\.ssh(\\|\/|$)/i,
  /appdata\\local\\google\\chrome\\user data.*login data/i,
  /appdata\\local\\microsoft\\edge\\user data.*login data/i
];

const DISALLOWED_SAFE_TOKENS: RegExp[] = [
  /[;|>&`]/,
  /\$\(/,
  /\bremove-/i,
  /\bset-/i,
  /\bstop-/i,
  /\bnew-/i,
  /\bstart-/i,
  /\binvoke-/i,
  /\biex\b/i,
  /\bdel\b/i,
  /\berase\b/i,
  /\brm\b/i,
  /\brdir\b/i,
  /\brmdir\b/i,
  /\bmove-/i,
  /\bcopy-/i,
  /\brename-/i,
  /\bclear-/i,
  /\badd-/i,
  /\breg\s+/i,
  /\bcurl\b/i,
  /\bwget\b/i
];

const SAFE_PREFIXES: RegExp[] = [
  /^get-date(\s+.*)?$/i,
  /^get-process(\s+.*)?$/i,
  /^get-childitem(\s+.*)?$/i,
  /^get-location(\s+.*)?$/i,
  /^get-computerinfo(\s+.*)?$/i,
  /^get-volume(\s+.*)?$/i,
  /^get-netipaddress(\s+.*)?$/i,
  /^get-clipboard(\s+.*)?$/i,
  /^whoami(\s+.*)?$/i,
  /^hostname$/i,
  /^ipconfig(\s+\/all)?$/i,
  /^systeminfo$/i,
  /^dir(\s+.*)?$/i,
  /^ls(\s+.*)?$/i,
  /^pwd$/i
];

export function classifyCommand(command: string): CommandClassification {
  const trimmed = command.trim();
  if (!trimmed) {
    return "blocked";
  }
  for (const pattern of BLOCKED_PATTERNS) {
    if (pattern.test(trimmed)) {
      return "blocked";
    }
  }
  const hasUnsafeToken = DISALLOWED_SAFE_TOKENS.some((rx) => rx.test(trimmed));
  if (!hasUnsafeToken && SAFE_PREFIXES.some((rx) => rx.test(trimmed))) {
    return "safe";
  }
  return "confirm";
}

export function normalizedToScreen(
  nx: number,
  ny: number,
  bounds: DisplayBounds
): ScreenPoint {
  const clampedX = Math.max(0, Math.min(1000, Number.isFinite(nx) ? nx : 0));
  const clampedY = Math.max(0, Math.min(1000, Number.isFinite(ny) ? ny : 0));
  return {
    x: Math.round(bounds.x + (clampedX / 1000) * bounds.width),
    y: Math.round(bounds.y + (clampedY / 1000) * bounds.height)
  };
}

export class KillSwitchController {
  private killed = false;
  private reason: string | undefined;
  private lastProgrammaticCursor: { x: number; y: number; timestamp: number } | null =
    null;

  isKilled(): boolean {
    return this.killed;
  }

  getStatus(): { killed: boolean; reason?: string } {
    return {
      killed: this.killed,
      reason: this.reason
    };
  }

  tripKillSwitch(reason: string): { killed: boolean; reason?: string } {
    this.killed = true;
    this.reason = reason;
    this.lastProgrammaticCursor = null;
    return this.getStatus();
  }

  resetKillSwitch(): { killed: boolean; reason?: string } {
    this.killed = false;
    this.reason = undefined;
    this.lastProgrammaticCursor = null;
    return this.getStatus();
  }

  assertActive(): void {
    if (this.killed) {
      throw new Error(
        `Linh trận đang bị phong ấn (${this.reason ?? "khẩn cấp"}). Hãy gỡ phong ấn để tiếp tục.`
      );
    }
  }

  recordProgrammaticCursor(x: number, y: number, now = Date.now()): void {
    this.lastProgrammaticCursor = { x, y, timestamp: now };
  }

  checkUserMouseHijack(
    currentCursor: ScreenPoint,
    now = Date.now(),
    maxAgeMs = 2500,
    distanceThresholdPx = 80
  ): boolean {
    if (!this.lastProgrammaticCursor) {
      return false;
    }
    if (now - this.lastProgrammaticCursor.timestamp > maxAgeMs) {
      return false;
    }
    const dx = currentCursor.x - this.lastProgrammaticCursor.x;
    const dy = currentCursor.y - this.lastProgrammaticCursor.y;
    const dist = Math.hypot(dx, dy);
    if (dist > distanceThresholdPx) {
      this.tripKillSwitch("Chủ nhân đã giành lại quyền điều khiển chuột");
      return true;
    }
    return false;
  }
}
