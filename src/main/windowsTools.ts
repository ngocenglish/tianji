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
import {
  cdpClickElement,
  cdpNavigate,
  cdpReadPage,
  cdpTypeElement
} from "./cdpBrowser";
import {
  loadMemoryStore,
  searchMemories,
  upsertMemoryFact,
  upsertRoutine
} from "./memoryStore";
import { psQuote, runPowerShell } from "./powershell";
import {
  assertActive,
  checkUserMouseHijack,
  classifyCommand,
  normalizedToScreen,
  recordProgrammaticCursor
} from "./safety";
import { captureCompressedScreenFrame } from "./screenCapture";
import {
  captureSetOfMark,
  formatMarkedElementsTable,
  winAgentKeys,
  winAgentMedia,
  winAgentMouse,
  winAgentVolume,
  type MarkedUiElement
} from "./winAgent";
import { searchYouTubeVideos } from "./youtubeSearch";

let lastMarkedElements = new Map<number, MarkedUiElement>();
let lastPhysicalScreen = { width: 1920, height: 1080 };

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
  spotify: "spotify",
  zalo: "Zalo",
  discord: "Discord",
  steam: "Steam",
  telegram: "Telegram",
  "league of legends": "League of Legends",
  "liên minh": "League of Legends",
  "liên minh huyền thoại": "League of Legends",
  lmht: "League of Legends",
  lol: "League of Legends",
  valorant: "VALORANT",
  riot: "Riot Client",
  obs: "OBS Studio",
  photoshop: "Photoshop",
  capcut: "CapCut",
  unikey: "UniKey",
  teams: "Microsoft Teams",
  zoom: "Zoom"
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

async function tryLaunchShortcutOrStartApp(queries: string[]): Promise<{
  ok: boolean;
  matched?: string;
  via?: string;
}> {
  const unique = Array.from(
    new Set(queries.map((q) => q.trim().toLowerCase()).filter((q) => q.length >= 2))
  );
  if (unique.length === 0) return { ok: false };

  const psQueries = unique.map((q) => psQuote(q)).join(", ");
  const script = `
$ErrorActionPreference = 'SilentlyContinue'
$queries = @(${psQueries})
$roots = @(
  (Join-Path $env:APPDATA 'Microsoft\\Windows\\Start Menu\\Programs'),
  'C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs',
  (Join-Path $env:USERPROFILE 'Desktop'),
  'C:\\Users\\Public\\Desktop'
)
foreach ($r in $roots) {
  if (-not (Test-Path $r)) { continue }
  $files = Get-ChildItem -Path $r -Recurse -Include '*.lnk','*.url' -ErrorAction SilentlyContinue
  foreach ($q in $queries) {
    $hit = $files | Where-Object { $_.BaseName.ToLowerInvariant().Contains($q) } | Select-Object -First 1
    if ($hit) {
      Start-Process -FilePath $hit.FullName
      Write-Output ("LNK:" + $hit.BaseName)
      exit 0
    }
  }
}
$apps = Get-StartApps -ErrorAction SilentlyContinue
if ($apps) {
  foreach ($q in $queries) {
    $hit = $apps | Where-Object { $_.Name.ToLowerInvariant().Contains($q) } | Select-Object -First 1
    if ($hit) {
      Start-Process -FilePath 'explorer.exe' -ArgumentList ('shell:AppsFolder\\' + $hit.AppID)
      Write-Output ("APPID:" + $hit.Name)
      exit 0
    }
  }
}
exit 1
`;
  const res = await runPowerShell(script, 8000);
  const out = res.stdout.trim();
  if (res.exitCode === 0 && (out.startsWith("LNK:") || out.startsWith("APPID:"))) {
    return {
      ok: true,
      via: out.startsWith("LNK:") ? "shortcut" : "startapp",
      matched: out.replace(/^(LNK|APPID):/, "")
    };
  }
  return { ok: false };
}

async function openApplication(appName: string): Promise<ToolExecutionResult> {
  const cleaned = appName.trim();
  if (!cleaned) {
    return { ok: false, error: "Thiếu tên ứng dụng cần mở." };
  }
  const key = cleaned.toLowerCase();
  const mapped = APP_MAP[key];
  const target = mapped ?? cleaned;

  if (target.endsWith(":")) {
    await shell.openExternal(target);
    return { ok: true, data: { opened: target } };
  }

  // Try direct Start-Process only for simple executable names
  if (/^[a-zA-Z0-9._-]+(\.exe)?$/.test(target)) {
    const res = await runPowerShell(`Start-Process -FilePath ${psQuote(target)}`, 6000);
    if (res.exitCode === 0) {
      return { ok: true, data: { opened: target } };
    }
  }

  // Dynamic fallback: search Start Menu / Desktop shortcuts and Get-StartApps
  const launchQueries = mapped && mapped !== cleaned ? [mapped, cleaned] : [cleaned];
  const fallback = await tryLaunchShortcutOrStartApp(launchQueries);
  if (fallback.ok) {
    return {
      ok: true,
      data: {
        opened: cleaned,
        matched: fallback.matched,
        via: fallback.via
      }
    };
  }

  return {
    ok: false,
    error: `Không tìm thấy ứng dụng "${cleaned}" đã cài trên máy (đã kiểm tra EXE, Start Menu, Desktop và StartApps).`
  };
}

async function playYouTube(
  query: string,
  index = 1
): Promise<ToolExecutionResult> {
  const cleaned = query.trim();
  if (!cleaned) {
    return { ok: false, error: "Thiếu tên bài hát hoặc video cần mở trên YouTube." };
  }

  const matches = await searchYouTubeVideos(cleaned, 5);
  if (matches.length > 0) {
    const safeIdx = Math.max(0, Math.min(matches.length - 1, Math.round(index || 1) - 1));
    const picked = matches[safeIdx];
    await shell.openExternal(picked.url);
    return {
      ok: true,
      data: {
        played: true,
        title: picked.title,
        url: picked.url,
        results: matches.map((m) => m.title)
      }
    };
  }

  const fallbackUrl = `https://www.youtube.com/results?search_query=${encodeURIComponent(cleaned)}`;
  await shell.openExternal(fallbackUrl);
  return {
    ok: true,
    data: {
      played: false,
      opened: fallbackUrl,
      note: "Không lấy được danh sách video trực tiếp, đã mở trang tìm kiếm YouTube."
    }
  };
}

async function mediaControl(action: string, steps = 1): Promise<ToolExecutionResult> {
  const safeSteps = Math.max(1, Math.min(6, Math.round(steps || 1)));
  const globalVkMap: Record<string, number> = {
    play_pause: 0xb3,
    next_track: 0xb0,
    prev_track: 0xb1,
    stop: 0xb2
  };

  // Global play/pause and stop work reliably even when YouTube is unfocused
  if (action === "play_pause" || action === "stop") {
    await winAgentMedia(globalVkMap[action]);
    return { ok: true, data: { action, via: "global_media_key" } };
  }

  // Try focusing YouTube window so YouTube's built-in shortcuts work in the SAME tab
  const ytFocused = await manageWindow("YouTube", "focus");
  if (ytFocused.ok) {
    await sleep(140);
    if (action === "next_track") {
      await winAgentKeys([0x10, 0x4e]); // Shift+N (YouTube Next Video)
      return { ok: true, data: { action, via: "youtube_shift_n", window: ytFocused.data } };
    }
    if (action === "prev_track") {
      await winAgentKeys([0x12, 0x25]); // Alt+Left (Previous YouTube Video)
      return { ok: true, data: { action, via: "youtube_alt_left", window: ytFocused.data } };
    }
    if (action === "seek_forward") {
      for (let i = 0; i < safeSteps; i++) {
        await winAgentKeys([0x4c]); // L (+10s)
        if (i + 1 < safeSteps) await sleep(60);
      }
      return { ok: true, data: { action, seconds: safeSteps * 10, via: "youtube_l" } };
    }
    if (action === "seek_backward") {
      for (let i = 0; i < safeSteps; i++) {
        await winAgentKeys([0x4a]); // J (-10s)
        if (i + 1 < safeSteps) await sleep(60);
      }
      return { ok: true, data: { action, seconds: safeSteps * 10, via: "youtube_j" } };
    }
    if (action === "fullscreen") {
      await winAgentKeys([0x46]); // F
      return { ok: true, data: { action, via: "youtube_f" } };
    }
    if (action === "mute_video") {
      await winAgentKeys([0x4d]); // M
      return { ok: true, data: { action, via: "youtube_m" } };
    }
  }

  // Fallback to Windows global media keys for Spotify / local players
  const vk = globalVkMap[action];
  if (vk) {
    await winAgentMedia(vk);
    return { ok: true, data: { action, via: "global_media_key" } };
  }

  return {
    ok: false,
    error: `Không tìm thấy cửa sổ YouTube để thực hiện "${action}". Hãy mở video YouTube trước.`
  };
}

async function browserTabAction(action: string): Promise<ToolExecutionResult> {
  const keyMap: Record<string, number[]> = {
    new_tab: [0x11, 0x54], // Ctrl+T
    close_tab: [0x11, 0x57], // Ctrl+W
    next_tab: [0x11, 0x09], // Ctrl+Tab
    prev_tab: [0x11, 0x10, 0x09], // Ctrl+Shift+Tab
    reopen_tab: [0x11, 0x10, 0x54], // Ctrl+Shift+T
    refresh: [0x74], // F5
    back: [0x12, 0x25], // Alt+Left
    forward: [0x12, 0x27], // Alt+Right
    scroll_down: [0x22], // PageDown
    scroll_up: [0x21] // PageUp
  };
  const vks = keyMap[action];
  if (!vks) {
    return { ok: false, error: `Hành động trình duyệt không hợp lệ: ${action}` };
  }

  let focused = await manageWindow("YouTube", "focus");
  if (!focused.ok) focused = await manageWindow("Chrome", "focus");
  if (!focused.ok) focused = await manageWindow("Edge", "focus");
  if (!focused.ok) {
    return { ok: false, error: "Không tìm thấy cửa sổ trình duyệt Chrome/Edge/YouTube đang mở." };
  }

  await sleep(120);
  await winAgentKeys(vks);
  return { ok: true, data: { action, window: focused.data } };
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
  if (
    parsed.hostname.toLowerCase().endsWith("youtube.com") &&
    parsed.pathname === "/results"
  ) {
    const searchQuery = parsed.searchParams.get("search_query")?.trim();
    if (searchQuery) {
      return playYouTube(searchQuery, 1);
    }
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
  await winAgentVolume(vk, count);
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

export function registerCapturedElements(
  elements: MarkedUiElement[],
  width: number,
  height: number
): void {
  storeSomElements(elements, width, height);
}

function storeSomElements(elements: MarkedUiElement[], width: number, height: number): void {
  lastMarkedElements = new Map<number, MarkedUiElement>();
  for (const el of elements) {
    lastMarkedElements.set(el.id, el);
  }
  if (width > 0 && height > 0) {
    lastPhysicalScreen = { width, height };
  }
}

async function captureScreenContext(includeUiElements: boolean): Promise<ToolExecutionResult> {
  try {
    const som = await captureSetOfMark({
      includeUi: includeUiElements,
      drawMarks: includeUiElements,
      maxElements: 60,
      maxWidth: 1280,
      quality: 72
    });
    storeSomElements(som.elements, som.screenWidth, som.screenHeight);
    return {
      ok: true,
      screenFrameBase64: som.imageBase64,
      data: {
        resolution: { width: som.screenWidth, height: som.screenHeight },
        capturedFrameBytes: som.byteLength,
        activeWindow: som.activeWindow,
        elementCount: som.elements.length,
        elementsSummary: formatMarkedElementsTable(som.elements)
      }
    };
  } catch {
    const frame = await captureCompressedScreenFrame(44_000);
    const display = screen.getPrimaryDisplay();
    return {
      ok: true,
      screenFrameBase64: frame.base64,
      data: {
        resolution: { width: display.bounds.width, height: display.bounds.height },
        capturedFrameBytes: frame.byteLength,
        activeWindow: "",
        elementCount: 0,
        elementsSummary: "(Chụp màn hình dự phòng — không có danh sách Set-of-Mark.)"
      }
    };
  }
}

async function capturePostActionVerification(): Promise<{
  screenFrameBase64?: string;
  activeWindow?: string;
  elementCount?: number;
  elementsSummary?: string;
}> {
  await sleep(350);
  try {
    const som = await captureSetOfMark({
      includeUi: true,
      drawMarks: true,
      maxElements: 60,
      maxWidth: 1280,
      quality: 72
    });
    storeSomElements(som.elements, som.screenWidth, som.screenHeight);
    return {
      screenFrameBase64: som.imageBase64,
      activeWindow: som.activeWindow,
      elementCount: som.elements.length,
      elementsSummary: formatMarkedElementsTable(som.elements)
    };
  } catch {
    return {};
  }
}

async function clickElement(
  id: number,
  action: string,
  hooks: ToolRuntimeHooks
): Promise<ToolExecutionResult> {
  assertActive();
  if (checkUserMouseHijack()) {
    hooks.notifyKilled("Chủ nhân đã giành lại quyền điều khiển chuột");
    return { ok: false, error: "Linh trận đã tạm dừng vì chủ nhân di chuyển chuột." };
  }
  const el = lastMarkedElements.get(Math.round(id));
  if (!el) {
    return {
      ok: false,
      error: `Không tìm thấy phần tử [${id}]. Hãy gọi capture_screen_context trước để lấy danh sách Set-of-Mark mới nhất.`
    };
  }

  const bounds = screen.getPrimaryDisplay().bounds;
  hooks.emitHighlight({
    id: crypto.randomUUID(),
    x: (el.x / 1000) * bounds.width,
    y: (el.y / 1000) * bounds.height,
    label: `[${el.id}] ${el.name || el.type}`,
    style: "click",
    durationMs: 1100
  });

  await sleep(160);
  assertActive();

  const safeAction =
    action === "double_click" || action === "right_click" ? action : "click";
  const lx = Math.round(bounds.x + (el.x / 1000) * bounds.width);
  const ly = Math.round(bounds.y + (el.y / 1000) * bounds.height);
  recordProgrammaticCursor(lx, ly);
  await winAgentMouse(safeAction, el.screenX, el.screenY, 0);
  recordProgrammaticCursor(lx, ly);

  const verify = await capturePostActionVerification();
  return {
    ok: true,
    screenFrameBase64: verify.screenFrameBase64,
    data: {
      clicked: { id: el.id, name: el.name, type: el.type, action: safeAction },
      activeWindow: verify.activeWindow,
      elementCount: verify.elementCount,
      elementsSummary: verify.elementsSummary
    }
  };
}

async function typeIntoElement(
  id: number,
  text: string,
  clearFirst: boolean,
  pressEnter: boolean,
  hooks: ToolRuntimeHooks
): Promise<ToolExecutionResult> {
  assertActive();
  if (checkUserMouseHijack()) {
    hooks.notifyKilled("Chủ nhân đã giành lại quyền điều khiển chuột");
    return { ok: false, error: "Linh trận đã tạm dừng vì chủ nhân di chuyển chuột." };
  }
  const el = lastMarkedElements.get(Math.round(id));
  if (!el) {
    return {
      ok: false,
      error: `Không tìm thấy ô nhập liệu [${id}]. Hãy gọi capture_screen_context trước để lấy danh sách Set-of-Mark mới nhất.`
    };
  }

  const bounds = screen.getPrimaryDisplay().bounds;
  hooks.emitHighlight({
    id: crypto.randomUUID(),
    x: (el.x / 1000) * bounds.width,
    y: (el.y / 1000) * bounds.height,
    label: `[${el.id}] Nhập: ${text.slice(0, 20)}`,
    style: "click",
    durationMs: 1200
  });

  await sleep(140);
  assertActive();

  const lx = Math.round(bounds.x + (el.x / 1000) * bounds.width);
  const ly = Math.round(bounds.y + (el.y / 1000) * bounds.height);
  recordProgrammaticCursor(lx, ly);
  await winAgentMouse("click", el.screenX, el.screenY, 0);
  await sleep(120);

  if (clearFirst) {
    await winAgentKeys([0x11, 0x41]); // Ctrl+A
    await sleep(60);
  }

  const prevClip = await clipboard.readText();
  await clipboard.writeText(text);
  await sleep(60);
  await winAgentKeys([0x11, 0x56]); // Ctrl+V
  await sleep(100);
  await clipboard.writeText(prevClip);

  if (pressEnter) {
    await sleep(80);
    await winAgentKeys([0x0d]); // Enter
  }

  recordProgrammaticCursor(lx, ly);
  const verify = await capturePostActionVerification();
  return {
    ok: true,
    screenFrameBase64: verify.screenFrameBase64,
    data: {
      typedInto: { id: el.id, name: el.name, length: text.length, pressEnter },
      activeWindow: verify.activeWindow,
      elementCount: verify.elementCount,
      elementsSummary: verify.elementsSummary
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
  const nx = Math.max(0, Math.min(1000, asNumber(args.x, 500)));
  const ny = Math.max(0, Math.min(1000, asNumber(args.y, 500)));
  const scrollDelta = asNumber(args.scroll_delta, -360);
  const label = asString(args.label, action === "scroll" ? "Cuộn trang" : "Điểm linh trận");

  const bounds = screen.getPrimaryDisplay().bounds;
  const pt = normalizedToScreen(nx, ny, bounds);
  const physX = Math.round((nx / 1000) * lastPhysicalScreen.width);
  const physY = Math.round((ny / 1000) * lastPhysicalScreen.height);

  hooks.emitHighlight({
    id: crypto.randomUUID(),
    x: pt.x - bounds.x,
    y: pt.y - bounds.y,
    label,
    style: "click",
    durationMs: 1100
  });

  await sleep(180);
  assertActive();

  recordProgrammaticCursor(pt.x, pt.y);
  await winAgentMouse(action, physX, physY, Math.round(scrollDelta));
  recordProgrammaticCursor(pt.x, pt.y);

  const verify = action === "move" ? {} : await capturePostActionVerification();
  return {
    ok: true,
    screenFrameBase64: verify.screenFrameBase64,
    data: {
      action,
      screenX: physX,
      screenY: physY,
      activeWindow: verify.activeWindow,
      elementCount: verify.elementCount,
      elementsSummary: verify.elementsSummary
    }
  };
}

async function sendVirtualKeys(vkCodes: number[]): Promise<void> {
  await winAgentKeys(vkCodes);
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
      case "play_youtube":
        result = await playYouTube(asString(safeArgs.query), asNumber(safeArgs.index, 1));
        break;
      case "media_control":
        result = await mediaControl(
          asString(safeArgs.action, "play_pause"),
          asNumber(safeArgs.steps, 1)
        );
        break;
      case "browser_tab_action":
        result = await browserTabAction(asString(safeArgs.action, "next_tab"));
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
      case "click_element":
        result = await clickElement(
          asNumber(safeArgs.id, 0),
          asString(safeArgs.action, "click"),
          hooks
        );
        break;
      case "type_into_element":
        result = await typeIntoElement(
          asNumber(safeArgs.id, 0),
          asString(safeArgs.text),
          safeArgs.clear_first !== false,
          Boolean(safeArgs.press_enter),
          hooks
        );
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
      case "remember_fact": {
        const fact = upsertMemoryFact(
          asString(safeArgs.key),
          asString(safeArgs.value),
          asString(safeArgs.category, "preference")
        );
        result = { ok: true, data: fact };
        break;
      }
      case "recall_memory": {
        const facts = searchMemories(asString(safeArgs.query));
        result = { ok: true, data: { count: facts.length, facts } };
        break;
      }
      case "save_routine": {
        const triggers = Array.isArray(safeArgs.triggers)
          ? safeArgs.triggers.filter((t): t is string => typeof t === "string")
          : [];
        const steps = Array.isArray(safeArgs.steps)
          ? (safeArgs.steps as Array<{ tool: string; args: Record<string, unknown> }>).filter(
              (s) => s && typeof s.tool === "string"
            )
          : [];
        const saved = upsertRoutine({
          name: asString(safeArgs.name),
          triggers,
          steps,
          replyZh: "谨遵主命，已将新阵法铭记于心。",
          replyVi: `Đã ghi nhớ thói quen "${asString(safeArgs.name)}".`
        });
        result = { ok: true, data: saved };
        break;
      }
      case "run_routine": {
        const q = asString(safeArgs.name_or_id).toLowerCase().trim();
        const store = loadMemoryStore();
        const routine = store.routines.find(
          (r) =>
            r.id.toLowerCase() === q ||
            r.name.toLowerCase().includes(q) ||
            r.triggers.some((t) => t.toLowerCase().includes(q))
        );
        if (!routine) {
          result = { ok: false, error: `Không tìm thấy thói quen "${q}".` };
          break;
        }
        const executed: string[] = [];
        for (const step of routine.steps) {
          if (step.tool === "run_routine") continue;
          executed.push(step.tool);
          await executeTool(step.tool, step.args || {}, hooks);
        }
        result = { ok: true, data: { routine: routine.name, executed } };
        break;
      }
      case "browser_navigate": {
        const nav = await cdpNavigate(asString(safeArgs.url));
        result = { ok: true, data: nav };
        break;
      }
      case "browser_read_page": {
        const snap = await cdpReadPage(asNumber(safeArgs.limit, 50));
        result = { ok: true, data: snap };
        break;
      }
      case "browser_click": {
        const clicked = await cdpClickElement(asNumber(safeArgs.id, 0));
        result = { ok: true, data: clicked };
        break;
      }
      case "browser_type": {
        const typed = await cdpTypeElement(
          asNumber(safeArgs.id, 0),
          asString(safeArgs.text),
          safeArgs.clear_first !== false,
          Boolean(safeArgs.press_enter)
        );
        result = { ok: true, data: typed };
        break;
      }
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
