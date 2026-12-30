import { clipboard, screen, shell } from "electron";
import * as fs from "node:fs/promises";
import * as os from "node:os";
import * as path from "node:path";
import * as crypto from "node:crypto";
import type {
  ConfirmationRequest,
  HighlightPayload,
  HighlightStyle,
  ToolExecutionResult
} from "../shared/types";
import { appendAuditLog, getPublicConfig } from "./config";
import { psQuote, runPowerShell } from "./powershell";
import {
  assertActive,
  checkUserMouseHijack,
  classifyCommand,
  normalizedToScreen,
  recordProgrammaticCursor
} from "./safety";
import { captureCompressedScreenFrame } from "./screenCapture";

export interface ToolRuntimeHooks {
  emitHighlight: (payload: HighlightPayload) => void;
  requestConfirmation: (req: ConfirmationRequest) => Promise<boolean>;
  notifyKilled: (reason: string) => void;
}

const APP_MAP: Record<string, string> = {
  chrome: "chrome",
  "google chrome": "chrome",
  "trình duyệt": "chrome",
  edge: "msedge",
  "microsoft edge": "msedge",
  notepad: "notepad",
  "ghi chú": "notepad",
  calc: "calc",
  calculator: "calc",
  "máy tính": "calc",
  explorer: "explorer",
  "thư mục": "explorer",
  "file explorer": "explorer",
  vscode: "code",
  "vs code": "code",
  code: "code",
  powershell: "powershell",
  cmd: "cmd",
  terminal: "wt",
  settings: "ms-settings:",
  "cài đặt": "ms-settings:",
  paint: "mspaint",
  taskmgr: "taskmgr",
  "task manager": "taskmgr",
  word: "winword",
  excel: "excel",
  powerpoint: "powerpnt",
  spotify: "spotify"
};

const KEY_VK_MAP: Record<string, number> = {
  ctrl: 0x11,
  control: 0x11,
  alt: 0x12,
  shift: 0x10,
  win: 0x5b,
  meta: 0x5b,
  enter: 0x0d,
  return: 0x0d,
  escape: 0x1b,
  esc: 0x1b,
  tab: 0x09,
  space: 0x20,
  backspace: 0x08,
  delete: 0x2e,
  del: 0x2e,
  up: 0x26,
  down: 0x28,
  left: 0x25,
  right: 0x27,
  home: 0x24,
  end: 0x23,
  pgup: 0x21,
  pgdn: 0x22,
  f1: 0x70,
  f2: 0x71,
  f3: 0x72,
  f4: 0x73,
  f5: 0x74,
  f6: 0x75,
  f7: 0x76,
  f8: 0x77,
  f9: 0x78,
  f10: 0x79,
  f11: 0x7a,
  f12: 0x7b,
  a: 0x41,
  b: 0x42,
  c: 0x43,
  d: 0x44,
  e: 0x45,
  f: 0x46,
  g: 0x47,
  h: 0x48,
  i: 0x49,
  j: 0x4a,
  k: 0x4b,
  l: 0x4c,
  m: 0x4d,
  n: 0x4e,
  o: 0x4f,
  p: 0x50,
  q: 0x51,
  r: 0x52,
  s: 0x53,
  t: 0x54,
  u: 0x55,
  v: 0x56,
  w: 0x57,
  x: 0x58,
  y: 0x59,
  z: 0x5a,
  "0": 0x30,
  "1": 0x31,
  "2": 0x32,
  "3": 0x33,
  "4": 0x34,
  "5": 0x35,
  "6": 0x36,
  "7": 0x37,
  "8": 0x38,
  "9": 0x39
};

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function truncateText(text: string, maxLen = 3000): string {
  if (text.length <= maxLen) return text;
  return `${text.slice(0, maxLen)}\n...[đã cắt bớt ${text.length - maxLen} ký tự]`;
}

function asString(value: unknown, fallback = ""): string {
  return typeof value === "string" ? value : fallback;
}

function asNumber(value: unknown, fallback = 0): number {
  return typeof value === "number" && Number.isFinite(value) ? value : fallback;
}

async function getSystemInfo(): Promise<ToolExecutionResult> {
  const display = screen.getPrimaryDisplay();
  const clipText = await clipboard.readText();
  const script = `
Add-Type -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public class TjWinList {
  public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder sb, int maxCount);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  public static string GetActive() {
    var h = GetForegroundWindow();
    var sb = new StringBuilder(512);
    GetWindowText(h, sb, 512);
    return sb.ToString();
  }
  public static List<string> ListVisible() {
    var list = new List<string>();
    EnumWindows((hWnd, lParam) => {
      if (!IsWindowVisible(hWnd)) return true;
      var sb = new StringBuilder(512);
      int len = GetWindowText(hWnd, sb, 512);
      if (len > 0) {
        string t = sb.ToString().Trim();
        if (t.Length > 0 && t != "Program Manager") list.Add(t);
      }
      return true;
    }, IntPtr.Zero);
    return list;
  }
}
"@
$result = [PSCustomObject]@{
  activeWindow = [TjWinList]::GetActive()
  openWindows = @([TjWinList]::ListVisible() | Select-Object -First 15)
}
$result | ConvertTo-Json -Compress -Depth 3
`;
  const res = await runPowerShell(script, 6000);
  let activeWindow = "";
  let openWindows: string[] = [];
  if (res.exitCode === 0 && res.stdout.trim()) {
    try {
      const parsed = JSON.parse(res.stdout.trim()) as {
        activeWindow?: string;
        openWindows?: string[];
      };
      activeWindow = parsed.activeWindow ?? "";
      openWindows = Array.isArray(parsed.openWindows) ? parsed.openWindows : [];
    } catch {
      // Fallback safely
    }
  }

  return {
    ok: true,
    data: {
      localTime: new Date().toLocaleString("vi-VN"),
      platform: "Windows",
      displayBounds: display.bounds,
      scaleFactor: display.scaleFactor,
      activeWindow,
      openWindows,
      clipboardLength: clipText.length,
      clipboardPreview: clipText.slice(0, 120)
    }
  };
}

async function openApplication(appName: string): Promise<ToolExecutionResult> {
  const cleaned = appName.trim();
  if (!cleaned) {
    return { ok: false, error: "Thiếu tên ứng dụng cần mở." };
  }
  const key = cleaned.toLowerCase();
  const mapped = APP_MAP[key];
  let target = mapped;
  if (!target) {
    if (/^[a-zA-Z0-9._-]+(\.exe)?$/.test(cleaned)) {
      target = cleaned;
    } else {
      return {
        ok: false,
        error: `Không nhận diện được ứng dụng "${cleaned}". Hãy thử chrome, edge, notepad, calc, explorer, vscode, powershell, cmd, settings, paint, taskmgr, word, excel, spotify.`
      };
    }
  }

  if (target.endsWith(":")) {
    await shell.openExternal(target);
    return { ok: true, data: { opened: target } };
  }

  const res = await runPowerShell(`Start-Process -FilePath ${psQuote(target)}`, 6000);
  if (res.exitCode !== 0) {
    return {
      ok: false,
      error: res.stderr.trim() || `Không thể mở ứng dụng "${cleaned}".`
    };
  }
  return { ok: true, data: { opened: target } };
}

async function openUrl(url: string): Promise<ToolExecutionResult> {
  const trimmed = url.trim();
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return { ok: false, error: "URL không hợp lệ." };
  }
  if (parsed.protocol !== "https:" && parsed.protocol !== "http:") {
    return { ok: false, error: "Chỉ cho phép mở URL http:// hoặc https://." };
  }
  await shell.openExternal(parsed.toString());
  return { ok: true, data: { opened: parsed.toString() } };
}

async function manageWindow(
  titleQuery: string,
  action: string
): Promise<ToolExecutionResult> {
  const q = titleQuery.trim();
  if (!q) return { ok: false, error: "Thiếu từ khóa tiêu đề cửa sổ." };
  const validActions = new Set(["focus", "minimize", "maximize", "restore"]);
  if (!validActions.has(action)) {
    return { ok: false, error: `Hành động không hợp lệ: ${action}` };
  }

  const script = `
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public class TjWinCtrl {
  public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder sb, int maxCount);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
  public static string Act(string query, string action) {
    IntPtr found = IntPtr.Zero;
    string foundTitle = "";
    string ql = query.ToLowerInvariant();
    EnumWindows((hWnd, lParam) => {
      if (!IsWindowVisible(hWnd)) return true;
      var sb = new StringBuilder(512);
      if (GetWindowText(hWnd, sb, 512) > 0) {
        string title = sb.ToString();
        if (title.ToLowerInvariant().Contains(ql)) {
          found = hWnd;
          foundTitle = title;
          return false;
        }
      }
      return true;
    }, IntPtr.Zero);
    if (found == IntPtr.Zero) return "";
    if (action == "minimize") ShowWindow(found, 6);
    else if (action == "maximize") ShowWindow(found, 3);
    else if (action == "restore") ShowWindow(found, 9);
    else { ShowWindow(found, 9); SetForegroundWindow(found); }
    return foundTitle;
  }
}
"@
[TjWinCtrl]::Act(${psQuote(q)}, ${psQuote(action)})
`;
  const res = await runPowerShell(script, 6000);
  const matched = res.stdout.trim();
  if (!matched) {
    return { ok: false, error: `Không tìm thấy cửa sổ nào khớp "${q}".` };
  }
  return { ok: true, data: { window: matched, action } };
}

async function setVolume(action: string, steps: number): Promise<ToolExecutionResult> {
  const vk =
    action === "mute_toggle"
      ? 0xad
      : action === "up"
      ? 0xaf
      : action === "down"
      ? 0xae
      : 0;
  if (!vk) {
    return { ok: false, error: `Hành động âm lượng không hợp lệ: ${action}` };
  }
  const count = action === "mute_toggle" ? 1 : Math.max(1, Math.min(15, Math.round(steps || 3)));
  const script = `
Add-Type -TypeDefinition @"
using System.Runtime.InteropServices;
public class TjVol {
  [DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, int dwExtraInfo);
  public static void Tap(byte vk, int count) {
    for (int i = 0; i < count; i++) {
      keybd_event(vk, 0, 0, 0);
      keybd_event(vk, 0, 2, 0);
    }
  }
}
"@
[TjVol]::Tap(${vk}, ${count})
`;
  const res = await runPowerShell(script, 5000);
  if (res.exitCode !== 0) {
    return { ok: false, error: res.stderr.trim() || "Không thể chỉnh âm lượng." };
  }
  return { ok: true, data: { action, steps: count } };
}

async function searchFiles(query: string, folder: string): Promise<ToolExecutionResult> {
  const q = query.trim().toLowerCase();
  if (!q) return { ok: false, error: "Thiếu từ khóa tìm kiếm tệp." };

  const home = os.homedir();
  const rootMap: Record<string, string> = {
    Desktop: path.join(home, "Desktop"),
    Documents: path.join(home, "Documents"),
    Downloads: path.join(home, "Downloads"),
    Home: home
  };
  const root = rootMap[folder] ?? rootMap.Documents;
  const skipDirs = new Set(["node_modules", ".git", "appdata", "$recycle.bin", "dist", "build"]);
  const matches: Array<{ name: string; path: string; isDir: boolean }> = [];
  const queue: Array<{ dir: string; depth: number }> = [{ dir: root, depth: 0 }];
  const deadline = Date.now() + 4000;

  while (queue.length > 0 && matches.length < 25 && Date.now() < deadline) {
    const item = queue.shift();
    if (!item) break;
    let entries;
    try {
      entries = await fs.readdir(item.dir, { withFileTypes: true });
    } catch {
      continue;
    }
    for (const entry of entries) {
      if (matches.length >= 25 || Date.now() >= deadline) break;
      const lower = entry.name.toLowerCase();
      const fullPath = path.join(item.dir, entry.name);
      if (lower.includes(q)) {
        matches.push({ name: entry.name, path: fullPath, isDir: entry.isDirectory() });
      }
      if (entry.isDirectory() && item.depth < 4 && !skipDirs.has(lower)) {
        queue.push({ dir: fullPath, depth: item.depth + 1 });
      }
    }
  }

  return { ok: true, data: { folder: root, query, count: matches.length, matches } };
}

async function captureScreenContext(includeUiElements: boolean): Promise<ToolExecutionResult> {
  const frame = await captureCompressedScreenFrame(44_000);
  const display = screen.getPrimaryDisplay();
  const { bounds } = display;

  let activeWindow = "";
  let uiElements: Array<{ name: string; type: string; x: number; y: number }> = [];

  if (includeUiElements) {
    const script = `
$ErrorActionPreference = 'SilentlyContinue'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public class TjFg {
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder sb, int maxCount);
  public static string Title() {
    var sb = new StringBuilder(512);
    GetWindowText(GetForegroundWindow(), sb, 512);
    return sb.ToString();
  }
}
"@
$hwnd = [TjFg]::GetForegroundWindow()
$title = [TjFg]::Title()
$els = @()
if ($hwnd -ne [IntPtr]::Zero) {
  $root = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
  if ($root -ne $null) {
    $cond = New-Object System.Windows.Automation.OrCondition(
      (New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Button)),
      (New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Edit)),
      (New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Hyperlink)),
      (New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::MenuItem)),
      (New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::TabItem))
    )
    $found = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $cond)
    $max = [Math]::Min($found.Count, 80)
    for ($i = 0; $i -lt $max -and $els.Count -lt 40; $i++) {
      $el = $found.Item($i)
      $name = $el.Current.Name
      $rect = $el.Current.BoundingRectangle
      if (-not $name -or $rect.IsEmpty -or $rect.Width -le 0 -or $rect.Height -le 0) { continue }
      $cx = $rect.X + ($rect.Width / 2.0)
      $cy = $rect.Y + ($rect.Height / 2.0)
      $nx = [int][Math]::Round((($cx - ${bounds.x}) / ${Math.max(1, bounds.width)}) * 1000.0)
      $ny = [int][Math]::Round((($cy - ${bounds.y}) / ${Math.max(1, bounds.height)}) * 1000.0)
      if ($nx -ge 0 -and $nx -le 1000 -and $ny -ge 0 -and $ny -le 1000) {
        $els += [PSCustomObject]@{
          name = $name.Substring(0, [Math]::Min($name.Length, 60))
          type = $el.Current.ControlType.ProgrammaticName.Replace("ControlType.", "")
          x = $nx
          y = $ny
        }
      }
    }
  }
}
[PSCustomObject]@{ activeWindow = $title; uiElements = $els } | ConvertTo-Json -Compress -Depth 4
`;
    const res = await runPowerShell(script, 7000);
    if (res.exitCode === 0 && res.stdout.trim()) {
      try {
        const parsed = JSON.parse(res.stdout.trim()) as {
          activeWindow?: string;
          uiElements?: Array<{ name: string; type: string; x: number; y: number }>;
        };
        activeWindow = parsed.activeWindow ?? "";
        uiElements = Array.isArray(parsed.uiElements) ? parsed.uiElements : [];
      } catch {
        // Leave empty on parse failure
      }
    }
  }

  return {
    ok: true,
    screenFrameBase64: frame.base64,
    data: {
      resolution: { width: bounds.width, height: bounds.height },
      capturedFrameBytes: frame.byteLength,
      activeWindow,
      uiElements
    }
  };
}

async function mouseAction(
  args: Record<string, unknown>,
  hooks: ToolRuntimeHooks
): Promise<ToolExecutionResult> {
  assertActive();
  if (checkUserMouseHijack()) {
    hooks.notifyKilled("Chủ nhân đã giành lại quyền điều khiển chuột");
    return { ok: false, error: "Linh trận đã tạm dừng vì chủ nhân di chuyển chuột." };
  }

  const action = asString(args.action, "click");
  const nx = asNumber(args.x, 500);
  const ny = asNumber(args.y, 500);
  const scrollDelta = asNumber(args.scroll_delta, -360);
  const label = asString(args.label, action === "scroll" ? "Cuộn trang" : "Điểm linh trận");

  const bounds = screen.getPrimaryDisplay().bounds;
  const pt = normalizedToScreen(nx, ny, bounds);

  hooks.emitHighlight({
    id: crypto.randomUUID(),
    x: pt.x - bounds.x,
    y: pt.y - bounds.y,
    label,
    style: "click",
    durationMs: 1100
  });

  await sleep(220);
  assertActive();

  recordProgrammaticCursor(pt.x, pt.y);

  const script = `
Add-Type -TypeDefinition @"
using System.Runtime.InteropServices;
public class TjMouse {
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int X, int Y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint dwFlags, int dx, int dy, int dwData, int dwExtraInfo);
  public const uint LEFTDOWN = 0x0002;
  public const uint LEFTUP = 0x0004;
  public const uint RIGHTDOWN = 0x0008;
  public const uint RIGHTUP = 0x0010;
  public const uint WHEEL = 0x0800;
  public static void Act(string action, int x, int y, int wheel) {
    SetCursorPos(x, y);
    if (action == "click") {
      mouse_event(LEFTDOWN, 0, 0, 0, 0);
      mouse_event(LEFTUP, 0, 0, 0, 0);
    } else if (action == "double_click") {
      mouse_event(LEFTDOWN, 0, 0, 0, 0);
      mouse_event(LEFTUP, 0, 0, 0, 0);
      System.Threading.Thread.Sleep(60);
      mouse_event(LEFTDOWN, 0, 0, 0, 0);
      mouse_event(LEFTUP, 0, 0, 0, 0);
    } else if (action == "right_click") {
      mouse_event(RIGHTDOWN, 0, 0, 0, 0);
      mouse_event(RIGHTUP, 0, 0, 0, 0);
    } else if (action == "scroll") {
      mouse_event(WHEEL, 0, 0, wheel, 0);
    }
  }
}
"@
[TjMouse]::Act(${psQuote(action)}, ${pt.x}, ${pt.y}, ${Math.round(scrollDelta)})
`;
  const res = await runPowerShell(script, 5000);
  if (res.exitCode !== 0) {
    return { ok: false, error: res.stderr.trim() || "Thao tác chuột thất bại." };
  }

  recordProgrammaticCursor(pt.x, pt.y);
  return { ok: true, data: { action, screenX: pt.x, screenY: pt.y } };
}

async function sendVirtualKeys(vkCodes: number[]): Promise<void> {
  const arrLiteral = vkCodes.join(",");
  const script = `
Add-Type -TypeDefinition @"
using System.Runtime.InteropServices;
public class TjKeys {
  [DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, int dwExtraInfo);
  public static void Combo(byte[] vks) {
    for (int i = 0; i < vks.Length; i++) {
      keybd_event(vks[i], 0, 0, 0);
    }
    System.Threading.Thread.Sleep(35);
    for (int i = vks.Length - 1; i >= 0; i--) {
      keybd_event(vks[i], 0, 2, 0);
    }
  }
}
"@
[TjKeys]::Combo([byte[]]@(${arrLiteral}))
`;
  const res = await runPowerShell(script, 5000);
  if (res.exitCode !== 0) {
    throw new Error(res.stderr.trim() || "Không thể gửi phím bấm.");
  }
}

async function keyboardAction(args: Record<string, unknown>): Promise<ToolExecutionResult> {
  assertActive();
  const action = asString(args.action);

  if (action === "type_text") {
    const text = asString(args.text);
    if (!text) return { ok: false, error: "Thiếu nội dung văn bản cần gõ." };
    const previous = await clipboard.readText();
    await clipboard.writeText(text);
    await sleep(40);
    await sendVirtualKeys([0x11, 0x56]); // Ctrl+V
    await sleep(160);
    await clipboard.writeText(previous);
    return { ok: true, data: { typedLength: text.length } };
  }

  if (action === "press_keys") {
    const raw = asString(args.keys).trim().toLowerCase();
    if (!raw) return { ok: false, error: "Thiếu tên phím hoặc tổ hợp phím." };
    const parts = raw.split("+").map((p) => p.trim()).filter(Boolean);
    const vks: number[] = [];
    for (const part of parts) {
      const code = KEY_VK_MAP[part];
      if (!code) {
        return { ok: false, error: `Phím không được hỗ trợ: ${part}` };
      }
      vks.push(code);
    }
    await sendVirtualKeys(vks);
    return { ok: true, data: { pressed: raw } };
  }

  return { ok: false, error: `Hành động bàn phím không hợp lệ: ${action}` };
}

async function runSafeCommand(
  command: string,
  hooks: ToolRuntimeHooks
): Promise<ToolExecutionResult> {
  assertActive();
  const trimmed = command.trim();
  const level = classifyCommand(trimmed);

  if (level === "blocked") {
    return {
      ok: false,
      error: "Lệnh này bị Thiên Cơ phong ấn vì lý do an toàn hệ thống."
    };
  }

  if (level === "confirm" && getPublicConfig().confirmSensitiveActions) {
    const approved = await hooks.requestConfirmation({
      id: crypto.randomUUID(),
      title: "Ấn Thẩm Duyệt · Lệnh Hệ Thống",
      detail: "Lệnh PowerShell sau có thể thay đổi dữ liệu hoặc trạng thái máy tính.",
      actionSummary: trimmed
    });
    if (!approved) {
      return {
        ok: false,
        error: "Chủ nhân đã từ chối thực thi lệnh này."
      };
    }
  }

  const res = await runPowerShell(trimmed, 8000);
  return {
    ok: res.exitCode === 0,
    data: {
      exitCode: res.exitCode,
      stdout: truncateText(res.stdout.trim()),
      stderr: truncateText(res.stderr.trim())
    },
    error: res.exitCode === 0 ? undefined : truncateText(res.stderr.trim() || "Lệnh thất bại.")
  };
}

export async function executeTool(
  name: string,
  args: Record<string, unknown>,
  hooks: ToolRuntimeHooks
): Promise<ToolExecutionResult> {
  const safeArgs = args && typeof args === "object" ? args : {};
  let result: ToolExecutionResult;
  try {
    switch (name) {
      case "get_system_info":
        result = await getSystemInfo();
        break;
      case "open_application":
        result = await openApplication(asString(safeArgs.app_name));
        break;
      case "open_url":
        result = await openUrl(asString(safeArgs.url));
        break;
      case "manage_window":
        result = await manageWindow(asString(safeArgs.title_query), asString(safeArgs.action, "focus"));
        break;
      case "set_volume":
        result = await setVolume(asString(safeArgs.action, "up"), asNumber(safeArgs.steps, 3));
        break;
      case "clipboard_tool": {
        const action = asString(safeArgs.action, "read");
        if (action === "write") {
          const text = asString(safeArgs.text);
          await clipboard.writeText(text);
          result = { ok: true, data: { writtenLength: text.length } };
        } else {
          const currentText = await clipboard.readText();
          result = { ok: true, data: { text: truncateText(currentText) } };
        }
        break;
      }
      case "search_files":
        result = await searchFiles(asString(safeArgs.query), asString(safeArgs.folder, "Documents"));
        break;
      case "capture_screen_context":
        result = await captureScreenContext(safeArgs.include_ui_elements !== false);
        break;
      case "highlight_screen_region": {
        const bounds = screen.getPrimaryDisplay().bounds;
        const pt = normalizedToScreen(asNumber(safeArgs.x, 500), asNumber(safeArgs.y, 500), bounds);
        const styleRaw = asString(safeArgs.style, "point");
        const style: HighlightStyle =
          styleRaw === "region" || styleRaw === "click" || styleRaw === "warn"
            ? styleRaw
            : "point";
        const durationMs = Math.max(800, Math.min(8000, asNumber(safeArgs.duration_ms, 2600)));
        hooks.emitHighlight({
          id: crypto.randomUUID(),
          x: pt.x - bounds.x,
          y: pt.y - bounds.y,
          label: asString(safeArgs.label, "Linh trận chỉ dẫn"),
          style,
          durationMs
        });
        result = { ok: true, data: { highlighted: true, screenX: pt.x, screenY: pt.y } };
        break;
      }
      case "mouse_action":
        result = await mouseAction(safeArgs, hooks);
        break;
      case "keyboard_action":
        result = await keyboardAction(safeArgs);
        break;
      case "run_safe_command":
        result = await runSafeCommand(asString(safeArgs.command), hooks);
        break;
      default:
        result = { ok: false, error: `Chưa hỗ trợ pháp thuật/công cụ: ${name}` };
        break;
    }
  } catch (err) {
    result = {
      ok: false,
      error: err instanceof Error ? err.message : String(err)
    };
  }

  appendAuditLog({
    tool: name,
    ok: result.ok,
    error: result.error
  });
  return result;
}
