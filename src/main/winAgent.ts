import { spawn, type ChildProcessWithoutNullStreams } from "node:child_process";

export interface MarkedUiElement {
  id: number;
  name: string;
  type: string;
  /** Normalized horizontal center 0..1000 across primary physical screen */
  x: number;
  /** Normalized vertical center 0..1000 across primary physical screen */
  y: number;
  /** Physical pixel center X */
  screenX: number;
  /** Physical pixel center Y */
  screenY: number;
  w: number;
  h: number;
}

export interface SomCaptureResult {
  activeWindow: string;
  screenWidth: number;
  screenHeight: number;
  imageBase64: string;
  byteLength: number;
  elements: MarkedUiElement[];
}

export interface WinAgentCaptureOptions {
  includeUi?: boolean;
  drawMarks?: boolean;
  maxElements?: number;
  maxWidth?: number;
  quality?: number;
}

export function formatMarkedElementsTable(elements: MarkedUiElement[]): string {
  if (!elements || elements.length === 0) {
    return "(Không tìm thấy phần tử UI Automation tương tác nào trong cửa sổ hiện tại.)";
  }
  return elements
    .map((el) => {
      const safeName = (el.name || "").replace(/\s+/g, " ").trim().slice(0, 56);
      return `[${el.id}] ${el.type}: "${safeName}" @ (${el.x},${el.y})`;
    })
    .join("\n");
}

const RES_PREFIX = "@@TJ_RES@@";

const PS_DAEMON_SCRIPT = `
$ErrorActionPreference = 'SilentlyContinue'
[Console]::InputEncoding = [System.Text.Encoding]::UTF8
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing, WindowsBase

$cs = @"
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows;
using System.Windows.Automation;

public class TjEl {
  public int id;
  public string name;
  public string type;
  public int x;
  public int y;
  public int screenX;
  public int screenY;
  public int w;
  public int h;
}

public class TjCap {
  public string activeWindow;
  public int screenWidth;
  public int screenHeight;
  public string imageBase64;
  public int byteLength;
  public List<TjEl> elements;
}

public static class TjWinAgent {
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder sb, int maxCount);
  [DllImport("user32.dll")] public static extern int GetSystemMetrics(int nIndex);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int X, int Y);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT lpPoint);
  [DllImport("user32.dll")] public static extern void mouse_event(uint dwFlags, int dx, int dy, int dwData, int dwExtraInfo);
  [DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, int dwExtraInfo);

  [StructLayout(LayoutKind.Sequential)]
  public struct POINT { public int X; public int Y; }

  public const uint LEFTDOWN = 0x0002;
  public const uint LEFTUP = 0x0004;
  public const uint RIGHTDOWN = 0x0008;
  public const uint RIGHTUP = 0x0010;
  public const uint WHEEL = 0x0800;

  static TjWinAgent() {
    try { SetProcessDpiAwarenessContext(new IntPtr(-4)); }
    catch {
      try { SetProcessDPIAware(); } catch {}
    }
  }

  public static void Init() {}

  public static int[] CursorPos() {
    POINT p;
    GetCursorPos(out p);
    return new int[] { p.X, p.Y };
  }

  public static void Mouse(string action, int x, int y, int wheel) {
    SetCursorPos(x, y);
    if (action == "click") {
      mouse_event(LEFTDOWN, 0, 0, 0, 0);
      mouse_event(LEFTUP, 0, 0, 0, 0);
    } else if (action == "double_click") {
      mouse_event(LEFTDOWN, 0, 0, 0, 0);
      mouse_event(LEFTUP, 0, 0, 0, 0);
      System.Threading.Thread.Sleep(55);
      mouse_event(LEFTDOWN, 0, 0, 0, 0);
      mouse_event(LEFTUP, 0, 0, 0, 0);
    } else if (action == "right_click") {
      mouse_event(RIGHTDOWN, 0, 0, 0, 0);
      mouse_event(RIGHTUP, 0, 0, 0, 0);
    } else if (action == "scroll") {
      mouse_event(WHEEL, 0, 0, wheel, 0);
    }
  }

  public static void Keys(byte[] vks) {
    for (int i = 0; i < vks.Length; i++) keybd_event(vks[i], 0, 0, 0);
    System.Threading.Thread.Sleep(30);
    for (int i = vks.Length - 1; i >= 0; i--) keybd_event(vks[i], 0, 2, 0);
  }

  public static void Tap(byte vk, int count) {
    for (int i = 0; i < count; i++) {
      keybd_event(vk, 0, 0, 0);
      keybd_event(vk, 0, 2, 0);
    }
  }

  private static bool IsInteractive(ControlType ct) {
    if (ct == null) return false;
    return ct == ControlType.Button
      || ct == ControlType.Edit
      || ct == ControlType.Hyperlink
      || ct == ControlType.MenuItem
      || ct == ControlType.TabItem
      || ct == ControlType.ListItem
      || ct == ControlType.ComboBox
      || ct == ControlType.CheckBox
      || ct == ControlType.RadioButton
      || ct == ControlType.TreeItem;
  }

  private static ImageCodecInfo GetJpegCodec() {
    foreach (var c in ImageCodecInfo.GetImageEncoders()) {
      if (c.FormatID == ImageFormat.Jpeg.Guid) return c;
    }
    return null;
  }

  public static TjCap Capture(bool includeUi, bool drawMarks, int maxElements, int maxWidth, long quality) {
    int sw = GetSystemMetrics(0);
    int sh = GetSystemMetrics(1);
    if (sw <= 0) sw = 1920;
    if (sh <= 0) sh = 1080;

    IntPtr hwnd = GetForegroundWindow();
    StringBuilder sb = new StringBuilder(512);
    if (hwnd != IntPtr.Zero) GetWindowText(hwnd, sb, 512);
    string title = sb.ToString();

    List<TjEl> els = new List<TjEl>();
    if (includeUi && hwnd != IntPtr.Zero) {
      try {
        AutomationElement root = AutomationElement.FromHandle(hwnd);
        if (root != null) {
          TreeWalker walker = TreeWalker.ControlViewWalker;
          Queue<AutomationElement> q = new Queue<AutomationElement>();
          q.Enqueue(root);
          HashSet<string> seen = new HashSet<string>();
          int visited = 0;
          int nextId = 1;
          while (q.Count > 0 && visited < 1200 && els.Count < maxElements) {
            AutomationElement cur = q.Dequeue();
            visited++;
            try {
              ControlType ct = cur.Current.ControlType;
              if (!cur.Current.IsOffscreen && IsInteractive(ct)) {
                Rect r = cur.Current.BoundingRectangle;
                if (!r.IsEmpty && r.Width >= 8 && r.Height >= 8 && r.Width <= sw && r.Height <= sh) {
                  int cx = (int)Math.Round(r.X + r.Width / 2.0);
                  int cy = (int)Math.Round(r.Y + r.Height / 2.0);
                  if (cx >= 0 && cx < sw && cy >= 0 && cy < sh) {
                    string name = (cur.Current.Name ?? "").Trim();
                    string typeName = ct.ProgrammaticName.Replace("ControlType.", "");
                    string dedupKey = typeName + "|" + (cx / 12) + "|" + (cy / 12) + "|" + name;
                    if ((name.Length > 0 || ct == ControlType.Edit || ct == ControlType.ComboBox) && !seen.Contains(dedupKey)) {
                      seen.Add(dedupKey);
                      TjEl el = new TjEl();
                      el.id = nextId++;
                      el.name = name.Length > 64 ? name.Substring(0, 64) : name;
                      el.type = typeName;
                      el.screenX = cx;
                      el.screenY = cy;
                      el.x = (int)Math.Round((cx / (double)sw) * 1000.0);
                      el.y = (int)Math.Round((cy / (double)sh) * 1000.0);
                      el.w = (int)Math.Round(r.Width);
                      el.h = (int)Math.Round(r.Height);
                      els.Add(el);
                    }
                  }
                }
              }
            } catch {}

            try {
              AutomationElement child = walker.GetFirstChild(cur);
              int childGuard = 0;
              while (child != null && childGuard < 120 && visited + q.Count < 1400) {
                q.Enqueue(child);
                childGuard++;
                try { child = walker.GetNextSibling(child); } catch { break; }
              }
            } catch {}
          }
        }
      } catch {}
    }

    using (Bitmap full = new Bitmap(sw, sh, PixelFormat.Format24bppRgb)) {
      using (Graphics g = Graphics.FromImage(full)) {
        g.CopyFromScreen(0, 0, 0, 0, new System.Drawing.Size(sw, sh), CopyPixelOperation.SourceCopy);
        if (drawMarks && els.Count > 0) {
          g.SmoothingMode = SmoothingMode.AntiAlias;
          using (Pen boxPen = new Pen(Color.FromArgb(220, 184, 50, 39), 2.0f))
          using (SolidBrush badgeBrush = new SolidBrush(Color.FromArgb(235, 184, 50, 39)))
          using (SolidBrush textBrush = new SolidBrush(Color.White))
          using (Font badgeFont = new Font("Segoe UI", 10.0f, System.Drawing.FontStyle.Bold)) {
            foreach (var el in els) {
              int rx = Math.Max(0, el.screenX - el.w / 2);
              int ry = Math.Max(0, el.screenY - el.h / 2);
              int rw = Math.Min(sw - rx, Math.Max(14, el.w));
              int rh = Math.Min(sh - ry, Math.Max(14, el.h));
              g.DrawRectangle(boxPen, rx, ry, rw, rh);
              string lbl = el.id.ToString();
              SizeF sz = g.MeasureString(lbl, badgeFont);
              int bw = Math.Max(18, (int)Math.Ceiling(sz.Width) + 4);
              int bh = Math.Max(16, (int)Math.Ceiling(sz.Height));
              int bx = Math.Max(0, Math.Min(sw - bw, rx));
              int by = Math.Max(0, Math.Min(sh - bh, ry));
              g.FillRectangle(badgeBrush, bx, by, bw, bh);
              g.DrawString(lbl, badgeFont, textBrush, bx + 2, by);
            }
          }
        }
      }

      int outW = sw;
      int outH = sh;
      if (maxWidth > 0 && sw > maxWidth) {
        outW = maxWidth;
        outH = Math.Max(1, (int)Math.Round(sh * (maxWidth / (double)sw)));
      }

      using (Bitmap scaled = (outW == sw && outH == sh) ? null : new Bitmap(outW, outH, PixelFormat.Format24bppRgb)) {
        Bitmap target = full;
        if (scaled != null) {
          using (Graphics gs = Graphics.FromImage(scaled)) {
            gs.InterpolationMode = InterpolationMode.HighQualityBicubic;
            gs.DrawImage(full, 0, 0, outW, outH);
          }
          target = scaled;
        }
        using (MemoryStream ms = new MemoryStream()) {
          ImageCodecInfo codec = GetJpegCodec();
          EncoderParameters ep = new EncoderParameters(1);
          ep.Param[0] = new EncoderParameter(System.Drawing.Imaging.Encoder.Quality, quality);
          target.Save(ms, codec, ep);
          byte[] bytes = ms.ToArray();
          TjCap cap = new TjCap();
          cap.activeWindow = title;
          cap.screenWidth = sw;
          cap.screenHeight = sh;
          cap.imageBase64 = Convert.ToBase64String(bytes);
          cap.byteLength = bytes.Length;
          cap.elements = els;
          return cap;
        }
      }
    }
  }
}
"@

Add-Type -TypeDefinition $cs -ReferencedAssemblies UIAutomationClient,UIAutomationTypes,System.Drawing,WindowsBase
[TjWinAgent]::Init()

while ($null -ne ($line = [Console]::In.ReadLine())) {
  if ([string]::IsNullOrWhiteSpace($line)) { continue }
  try {
    $cmd = $line | ConvertFrom-Json
    $op = [string]$cmd.op
    if ($op -eq "ping") {
      $out = @{ ok = $true }
    } elseif ($op -eq "cursor_pos") {
      $p = [TjWinAgent]::CursorPos()
      $out = @{ ok = $true; x = $p[0]; y = $p[1] }
    } elseif ($op -eq "mouse") {
      [TjWinAgent]::Mouse([string]$cmd.action, [int]$cmd.x, [int]$cmd.y, [int]$cmd.wheel)
      $out = @{ ok = $true }
    } elseif ($op -eq "keys") {
      $vks = [byte[]]@($cmd.vks | ForEach-Object { [byte]$_ })
      [TjWinAgent]::Keys($vks)
      $out = @{ ok = $true }
    } elseif ($op -eq "tap") {
      [TjWinAgent]::Tap([byte]$cmd.vk, [int]$cmd.count)
      $out = @{ ok = $true }
    } elseif ($op -eq "capture") {
      $cap = [TjWinAgent]::Capture([bool]$cmd.includeUi, [bool]$cmd.drawMarks, [int]$cmd.maxElements, [int]$cmd.maxWidth, [long]$cmd.quality)
      $out = @{ ok = $true; data = $cap }
    } else {
      $out = @{ ok = $false; error = "unknown op: $op" }
    }
  } catch {
    $out = @{ ok = $false; error = $_.Exception.Message }
  }
  $json = $out | ConvertTo-Json -Compress -Depth 6
  [Console]::Out.WriteLine("${RES_PREFIX}$json")
  [Console]::Out.Flush()
}
`;

let daemon: ChildProcessWithoutNullStreams | null = null;
let stdoutBuf = "";
let queue: Array<{
  resolve: (value: Record<string, unknown>) => void;
  reject: (err: Error) => void;
  timer: NodeJS.Timeout;
}> = [];
let dispatchChain: Promise<void> = Promise.resolve();

function failAllPending(err: Error): void {
  const pending = queue;
  queue = [];
  for (const item of pending) {
    clearTimeout(item.timer);
    item.reject(err);
  }
}

function ensureDaemon(): ChildProcessWithoutNullStreams {
  if (daemon && !daemon.killed && daemon.exitCode === null) {
    return daemon;
  }

  const encoded = Buffer.from(PS_DAEMON_SCRIPT, "utf16le").toString("base64");
  const child = spawn(
    "powershell.exe",
    ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", encoded],
    {
      stdio: ["pipe", "pipe", "pipe"],
      windowsHide: true
    }
  );
  daemon = child;
  stdoutBuf = "";

  child.stdout.setEncoding("utf8");
  child.stdout.on("data", (chunk: string) => {
    stdoutBuf += chunk;
    let nlIdx: number;
    while ((nlIdx = stdoutBuf.indexOf("\n")) !== -1) {
      const rawLine = stdoutBuf.slice(0, nlIdx).replace(/\r$/, "");
      stdoutBuf = stdoutBuf.slice(nlIdx + 1);
      if (!rawLine.startsWith(RES_PREFIX)) continue;
      const jsonStr = rawLine.slice(RES_PREFIX.length);
      const pending = queue.shift();
      if (!pending) continue;
      clearTimeout(pending.timer);
      try {
        const parsed = JSON.parse(jsonStr) as Record<string, unknown>;
        pending.resolve(parsed);
      } catch (err) {
        pending.reject(err instanceof Error ? err : new Error(String(err)));
      }
    }
  });

  child.on("exit", () => {
    if (daemon === child) {
      daemon = null;
      failAllPending(new Error("Tiến trình WinAgent đã dừng."));
    }
  });

  child.on("error", (err) => {
    if (daemon === child) {
      daemon = null;
      failAllPending(err);
    }
  });

  return child;
}

function sendCommand(
  payload: Record<string, unknown>,
  timeoutMs = 10_000
): Promise<Record<string, unknown>> {
  const run = () =>
    new Promise<Record<string, unknown>>((resolve, reject) => {
      const child = ensureDaemon();
      const timer = setTimeout(() => {
        const idx = queue.findIndex((q) => q.timer === timer);
        if (idx !== -1) queue.splice(idx, 1);
        reject(new Error(`WinAgent timeout sau ${timeoutMs}ms (${String(payload.op)})`));
      }, timeoutMs);
      queue.push({ resolve, reject, timer });
      child.stdin.write(`${JSON.stringify(payload)}\n`, "utf8");
    });

  const next = dispatchChain.then(run, run);
  dispatchChain = next.then(
    () => undefined,
    () => undefined
  );
  return next;
}

export async function captureSetOfMark(
  options: WinAgentCaptureOptions = {}
): Promise<SomCaptureResult> {
  const res = await sendCommand(
    {
      op: "capture",
      includeUi: options.includeUi !== false,
      drawMarks: options.drawMarks !== false,
      maxElements: options.maxElements ?? 60,
      maxWidth: options.maxWidth ?? 1280,
      quality: options.quality ?? 72
    },
    12_000
  );
  if (!res.ok || !res.data) {
    throw new Error(String(res.error || "Chụp Set-of-Mark thất bại."));
  }
  const d = res.data as Partial<SomCaptureResult>;
  return {
    activeWindow: d.activeWindow ?? "",
    screenWidth: d.screenWidth ?? 1920,
    screenHeight: d.screenHeight ?? 1080,
    imageBase64: d.imageBase64 ?? "",
    byteLength: d.byteLength ?? 0,
    elements: Array.isArray(d.elements) ? d.elements : []
  };
}

export async function winAgentMouse(
  action: string,
  screenX: number,
  screenY: number,
  wheel = 0
): Promise<void> {
  const res = await sendCommand({
    op: "mouse",
    action,
    x: Math.round(screenX),
    y: Math.round(screenY),
    wheel: Math.round(wheel)
  });
  if (!res.ok) throw new Error(String(res.error || "WinAgent mouse thất bại."));
}

export async function winAgentKeys(vks: number[]): Promise<void> {
  const res = await sendCommand({ op: "keys", vks });
  if (!res.ok) throw new Error(String(res.error || "WinAgent keys thất bại."));
}

export async function winAgentVolume(vk: number, count: number): Promise<void> {
  const res = await sendCommand({ op: "tap", vk, count });
  if (!res.ok) throw new Error(String(res.error || "WinAgent volume thất bại."));
}

export async function winAgentMedia(vk: number): Promise<void> {
  const res = await sendCommand({ op: "tap", vk, count: 1 });
  if (!res.ok) throw new Error(String(res.error || "WinAgent media thất bại."));
}

export async function winAgentCursorPos(): Promise<{ x: number; y: number }> {
  const res = await sendCommand({ op: "cursor_pos" }, 3000);
  if (!res.ok) throw new Error(String(res.error || "Không đọc được vị trí chuột."));
  return { x: Number(res.x) || 0, y: Number(res.y) || 0 };
}

export function stopWinAgent(): void {
  if (daemon) {
    try {
      daemon.kill();
    } catch {
      // Ignore
    }
    daemon = null;
  }
  failAllPending(new Error("WinAgent đã đóng."));
}
