import { spawn } from "node:child_process";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";

export const CDP_PORT = 9222;
const CDP_ORIGIN = `http://127.0.0.1:${CDP_PORT}`;

export interface CdpTarget {
  id: string;
  title: string;
  type: string;
  url: string;
  webSocketDebuggerUrl?: string;
}

export interface BrowserDomElement {
  id: number;
  tag: string;
  type: string;
  text: string;
  href?: string;
  placeholder?: string;
  selector: string;
}

export interface BrowserPageSnapshot {
  title: string;
  url: string;
  elements: BrowserDomElement[];
}

export function selectBestCdpTarget(targets: CdpTarget[]): CdpTarget | null {
  const pages = targets.filter(
    (t) =>
      t.type === "page" &&
      Boolean(t.webSocketDebuggerUrl) &&
      !t.url.startsWith("devtools://") &&
      !t.url.startsWith("chrome-extension://")
  );
  if (pages.length === 0) return null;
  const realWeb = pages.find(
    (t) => t.url.startsWith("http://") || t.url.startsWith("https://")
  );
  return realWeb ?? pages[0];
}

async function listCdpTargets(timeoutMs = 1500): Promise<CdpTarget[] | null> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const res = await fetch(`${CDP_ORIGIN}/json/list`, {
      method: "GET",
      signal: controller.signal
    });
    if (!res.ok) return null;
    const json = (await res.json()) as CdpTarget[];
    return Array.isArray(json) ? json : null;
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

export async function getCdpStatus(): Promise<{
  connected: boolean;
  port: number;
  activeTitle?: string;
  activeUrl?: string;
}> {
  const targets = await listCdpTargets(1200);
  if (!targets) {
    return { connected: false, port: CDP_PORT };
  }
  const best = selectBestCdpTarget(targets);
  return {
    connected: true,
    port: CDP_PORT,
    activeTitle: best?.title,
    activeUrl: best?.url
  };
}

function findChromeExecutable(): string | null {
  const candidates = [
    path.join(process.env.ProgramFiles || "C:\\Program Files", "Google\\Chrome\\Application\\chrome.exe"),
    path.join(process.env["ProgramFiles(x86)"] || "C:\\Program Files (x86)", "Google\\Chrome\\Application\\chrome.exe"),
    path.join(process.env.LOCALAPPDATA || "", "Google\\Chrome\\Application\\chrome.exe"),
    path.join(process.env["ProgramFiles(x86)"] || "C:\\Program Files (x86)", "Microsoft\\Edge\\Application\\msedge.exe"),
    path.join(process.env.ProgramFiles || "C:\\Program Files", "Microsoft\\Edge\\Application\\msedge.exe")
  ];
  for (const c of candidates) {
    try {
      if (c && fs.existsSync(c)) return c;
    } catch {
      // Ignore
    }
  }
  return null;
}

export async function launchDebugChrome(initialUrl = "https://www.google.com"): Promise<{
  ok: boolean;
  message: string;
}> {
  const existing = await listCdpTargets(1000);
  if (existing) {
    return { ok: true, message: `Chrome Skydive (CDP :${CDP_PORT}) đã sẵn sàng.` };
  }

  const exe = findChromeExecutable();
  if (!exe) {
    return { ok: false, message: "Không tìm thấy Google Chrome hoặc Microsoft Edge trên máy." };
  }

  const appData =
    process.env.APPDATA || path.join(os.homedir(), "AppData", "Roaming");
  const profileDir = path.join(appData, "TianJi", "chrome-profile");
  fs.mkdirSync(profileDir, { recursive: true });

  const child = spawn(
    exe,
    [
      `--remote-debugging-port=${CDP_PORT}`,
      `--user-data-dir=${profileDir}`,
      "--no-first-run",
      "--no-default-browser-check",
      initialUrl
    ],
    {
      detached: true,
      stdio: "ignore",
      windowsHide: false
    }
  );
  child.unref();

  for (let i = 0; i < 16; i++) {
    await new Promise((r) => setTimeout(r, 400));
    if (await listCdpTargets(1000)) {
      return {
        ok: true,
        message: `Đã mở trình duyệt Skydive (CDP :${CDP_PORT}).`
      };
    }
  }
  return {
    ok: false,
    message: `Đã mở trình duyệt nhưng chưa thấy cổng CDP :${CDP_PORT} phản hồi.`
  };
}

async function sendCdpCommand(
  wsUrl: string,
  method: string,
  params: Record<string, unknown> = {},
  timeoutMs = 6000
): Promise<Record<string, unknown>> {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(wsUrl);
    const id = 1;
    let settled = false;
    const timer = setTimeout(() => {
      if (settled) return;
      settled = true;
      try {
        ws.close();
      } catch {
        // Ignore
      }
      reject(new Error(`CDP timeout (${method})`));
    }, timeoutMs);

    ws.addEventListener("open", () => {
      ws.send(JSON.stringify({ id, method, params }));
    });
    ws.addEventListener("message", (ev) => {
      try {
        const msg = JSON.parse(String(ev.data)) as {
          id?: number;
          result?: Record<string, unknown>;
          error?: { message?: string };
        };
        if (msg.id !== id) return;
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        try {
          ws.close();
        } catch {
          // Ignore
        }
        if (msg.error) {
          reject(new Error(msg.error.message || `CDP error (${method})`));
        } else {
          resolve(msg.result ?? {});
        }
      } catch {
        // Ignore unrelated events
      }
    });
    ws.addEventListener("error", () => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      reject(new Error(`Không kết nối được WebSocket CDP (${method})`));
    });
  });
}

async function withActiveTarget<T>(
  fn: (target: CdpTarget) => Promise<T>
): Promise<T> {
  const targets = await listCdpTargets(1500);
  if (!targets) {
    throw new Error(
      `Chưa kết nối được Chrome Skydive (cổng ${CDP_PORT}). Hãy bấm "Mở Chrome chế độ Skydive (CDP)" trong tab Linh Thạch.`
    );
  }
  const best = selectBestCdpTarget(targets);
  if (!best || !best.webSocketDebuggerUrl) {
    throw new Error("Không tìm thấy tab web nào trong Chrome CDP.");
  }
  return fn(best);
}

let lastDomElements = new Map<number, BrowserDomElement>();

export async function cdpNavigate(url: string): Promise<{ url: string; title: string }> {
  const trimmed = url.trim();
  const parsed = new URL(trimmed);
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    throw new Error("Chỉ cho phép điều hướng tới URL http:// hoặc https://.");
  }
  return withActiveTarget(async (target) => {
    await sendCdpCommand(target.webSocketDebuggerUrl!, "Page.navigate", {
      url: parsed.toString()
    });
    await new Promise((r) => setTimeout(r, 900));
    const snap = await cdpReadPage();
    return { url: snap.url, title: snap.title };
  });
}

export async function cdpReadPage(limit = 50): Promise<BrowserPageSnapshot> {
  const expr = `(() => {
    const out = [];
    const candidates = Array.from(document.querySelectorAll('a[href], button, input, textarea, select, [role="button"], [role="link"]'));
    let nextId = 1;
    for (const el of candidates) {
      if (out.length >= ${Math.max(10, Math.min(80, limit))}) break;
      const rect = el.getBoundingClientRect();
      if (rect.width < 8 || rect.height < 8) continue;
      if (rect.bottom < 0 || rect.top > window.innerHeight + 250) continue;
      const style = window.getComputedStyle(el);
      if (style.visibility === 'hidden' || style.display === 'none' || Number(style.opacity) === 0) continue;
      el.setAttribute('data-tj-id', String(nextId));
      const rawText = (el.innerText || el.getAttribute('aria-label') || el.getAttribute('title') || el.getAttribute('placeholder') || el.value || '').replace(/\\s+/g, ' ').trim();
      const tag = el.tagName.toLowerCase();
      if (!rawText && tag !== 'input' && tag !== 'textarea' && tag !== 'select') continue;
      out.push({
        id: nextId,
        tag,
        type: el.getAttribute('type') || el.getAttribute('role') || tag,
        text: rawText.slice(0, 70),
        href: tag === 'a' ? (el.href || '').slice(0, 120) : undefined,
        placeholder: el.getAttribute('placeholder') || undefined,
        selector: '[data-tj-id="' + nextId + '"]'
      });
      nextId++;
    }
    return { title: document.title || '', url: location.href || '', elements: out };
  })()`;

  return withActiveTarget(async (target) => {
    const res = await sendCdpCommand(target.webSocketDebuggerUrl!, "Runtime.evaluate", {
      expression: expr,
      returnByValue: true
    });
    const value = (res.result as { value?: BrowserPageSnapshot } | undefined)?.value;
    if (!value) {
      throw new Error("Không đọc được DOM của trang web.");
    }
    lastDomElements = new Map<number, BrowserDomElement>();
    for (const el of value.elements) {
      lastDomElements.set(el.id, el);
    }
    return value;
  });
}

export async function cdpClickElement(id: number): Promise<{ clicked: BrowserDomElement; page: BrowserPageSnapshot }> {
  const el = lastDomElements.get(Math.round(id));
  if (!el) {
    throw new Error(`Không tìm thấy phần tử web [${id}]. Hãy gọi browser_read_page trước.`);
  }
  return withActiveTarget(async (target) => {
    const expr = `(() => {
      const node = document.querySelector(${JSON.stringify(el.selector)});
      if (!node) return false;
      node.scrollIntoView({ block: 'center' });
      node.click();
      return true;
    })()`;
    const res = await sendCdpCommand(target.webSocketDebuggerUrl!, "Runtime.evaluate", {
      expression: expr,
      returnByValue: true
    });
    const ok = Boolean((res.result as { value?: unknown } | undefined)?.value);
    if (!ok) {
      throw new Error(`Không click được phần tử web [${id}]. Trang có thể đã thay đổi.`);
    }
    await new Promise((r) => setTimeout(r, 600));
    const page = await cdpReadPage();
    return { clicked: el, page };
  });
}

export async function cdpTypeElement(
  id: number,
  text: string,
  clearFirst = true,
  pressEnter = false
): Promise<{ typed: BrowserDomElement; page: BrowserPageSnapshot }> {
  const el = lastDomElements.get(Math.round(id));
  if (!el) {
    throw new Error(`Không tìm thấy ô nhập web [${id}]. Hãy gọi browser_read_page trước.`);
  }
  return withActiveTarget(async (target) => {
    const expr = `(() => {
      const node = document.querySelector(${JSON.stringify(el.selector)});
      if (!node) return false;
      node.scrollIntoView({ block: 'center' });
      node.focus();
      const val = ${JSON.stringify(text)};
      const nextVal = ${clearFirst ? "val" : "(node.value || '') + val"};
      const proto = node.tagName === 'TEXTAREA' ? window.HTMLTextAreaElement.prototype : window.HTMLInputElement.prototype;
      const setter = Object.getOwnPropertyDescriptor(proto, 'value')?.set;
      if (setter) setter.call(node, nextVal);
      else node.value = nextVal;
      node.dispatchEvent(new Event('input', { bubbles: true }));
      node.dispatchEvent(new Event('change', { bubbles: true }));
      if (${pressEnter ? "true" : "false"}) {
        node.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true }));
        node.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true }));
        if (node.form) { try { node.form.requestSubmit ? node.form.requestSubmit() : node.form.submit(); } catch {} }
      }
      return true;
    })()`;
    const res = await sendCdpCommand(target.webSocketDebuggerUrl!, "Runtime.evaluate", {
      expression: expr,
      returnByValue: true
    });
    const ok = Boolean((res.result as { value?: unknown } | undefined)?.value);
    if (!ok) {
      throw new Error(`Không nhập được vào ô [${id}]. Trang có thể đã thay đổi.`);
    }
    await new Promise((r) => setTimeout(r, pressEnter ? 800 : 350));
    const page = await cdpReadPage();
    return { typed: el, page };
  });
}
