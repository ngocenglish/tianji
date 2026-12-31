const WS_URL = "ws://127.0.0.1:18179";
const KEEPALIVE_ALARM = "tianji-ws-keepalive";

let socket = null;
let reconnectTimer = null;
let connecting = false;

function scheduleReconnect() {
  if (reconnectTimer) return;
  reconnectTimer = setTimeout(() => {
    reconnectTimer = null;
    connect();
  }, 3000);
}

function sendJson(obj) {
  if (socket && socket.readyState === WebSocket.OPEN) {
    socket.send(JSON.stringify(obj));
  }
}

async function getActiveTab() {
  const tabs = await chrome.tabs.query({ active: true, lastFocusedWindow: true });
  if (tabs && tabs.length > 0) return tabs[0];
  const anyTabs = await chrome.tabs.query({ active: true });
  return anyTabs[0] || null;
}

async function findYouTubeTab() {
  const all = await chrome.tabs.query({ url: "*://*.youtube.com/*" });
  if (!all || all.length === 0) return null;
  const audible = all.find((t) => t.audible);
  if (audible) return audible;
  const active = all.find((t) => t.active);
  if (active) return active;
  return all[0];
}

function normalizeVn(input) {
  return String(input || "")
    .toLowerCase()
    .replace(/[đĐ]/g, "d")
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[^a-z0-9\s]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

function tabTitleMatches(title, url, rawQuery) {
  const qNorm = normalizeVn(rawQuery);
  if (!qNorm) return false;
  const hay = normalizeVn(`${title || ""} ${url || ""}`);
  if (hay.includes(qNorm)) return true;
  const tokens = qNorm.split(" ").filter((w) => w.length >= 2);
  if (tokens.length === 0) return false;
  const hits = tokens.filter((tok) => hay.includes(tok)).length;
  return hits * 100 >= tokens.length * 60;
}

async function findMatchingTab(target) {
  const all = await chrome.tabs.query({});
  const matches = all.filter((t) => tabTitleMatches(t.title, t.url, target));
  if (matches.length === 0) return null;
  return (
    matches.find((t) => t.audible) ||
    matches.find((t) => t.active) ||
    matches[0]
  );
}

async function handleRpc(method, params = {}) {
  switch (method) {
    case "ping":
      return { ok: true, version: "2.0.0" };

    case "list_tabs": {
      const tabs = await chrome.tabs.query({});
      return tabs.map((t) => ({
        id: t.id,
        title: t.title || "",
        url: t.url || "",
        active: Boolean(t.active),
        audible: Boolean(t.audible),
        windowId: t.windowId
      }));
    }

    case "navigate": {
      const url = String(params.url || "").trim();
      if (!url) throw new Error("Missing url");
      const newTab = Boolean(params.newTab);
      if (newTab) {
        const created = await chrome.tabs.create({ url, active: true });
        return { ok: true, tabId: created.id, url };
      }
      const tab = await getActiveTab();
      if (tab && tab.id != null) {
        await chrome.tabs.update(tab.id, { url, active: true });
        return { ok: true, tabId: tab.id, url };
      }
      const created = await chrome.tabs.create({ url, active: true });
      return { ok: true, tabId: created.id, url };
    }

    case "tab_action": {
      const action = String(params.action || "");
      const target = String(params.target || "").trim();
      const tab = await getActiveTab();
      if (action === "new_tab") {
        const created = await chrome.tabs.create({ active: true });
        return { ok: true, tabId: created.id };
      }
      if (action === "close_tab") {
        if (target) {
          const hit = await findMatchingTab(target);
          if (!hit || hit.id == null) {
            return { ok: false, error: `Không tìm thấy tab khớp với '${target}'.` };
          }
          await chrome.tabs.remove(hit.id);
          return { ok: true, tabId: hit.id, closedTitle: hit.title || "" };
        }
        if (!tab || tab.id == null) throw new Error("No active tab");
        await chrome.tabs.remove(tab.id);
        return { ok: true, tabId: tab.id, closedTitle: tab.title || "" };
      }
      if (action === "switch_tab") {
        if (!target) {
          return { ok: false, error: "Thiếu tên tab cần chuyển." };
        }
        const hit = await findMatchingTab(target);
        if (!hit || hit.id == null) {
          return { ok: false, error: `Không tìm thấy tab khớp với '${target}'.` };
        }
        if (hit.windowId != null) {
          await chrome.windows.update(hit.windowId, { focused: true }).catch(() => {});
        }
        await chrome.tabs.update(hit.id, { active: true });
        return { ok: true, tabId: hit.id, title: hit.title || "" };
      }
      if (!tab || tab.id == null) throw new Error("No active tab");
      if (action === "reload") {
        await chrome.tabs.reload(tab.id);
        return { ok: true };
      }
      if (action === "back") {
        await chrome.tabs.goBack(tab.id);
        return { ok: true };
      }
      if (action === "forward") {
        await chrome.tabs.goForward(tab.id);
        return { ok: true };
      }
      if (action === "next_tab" || action === "prev_tab") {
        const winTabs = await chrome.tabs.query({ windowId: tab.windowId });
        if (winTabs.length <= 1) return { ok: true, note: "only_one_tab" };
        const idx = winTabs.findIndex((t) => t.id === tab.id);
        const delta = action === "next_tab" ? 1 : -1;
        const target = winTabs[(idx + delta + winTabs.length) % winTabs.length];
        if (target && target.id != null) {
          await chrome.tabs.update(target.id, { active: true });
          return { ok: true, tabId: target.id, title: target.title };
        }
      }
      if (action === "scroll_down" || action === "scroll_up") {
        const dy = action === "scroll_down" ? 560 : -560;
        await chrome.scripting.executeScript({
          target: { tabId: tab.id },
          func: (amount) => window.scrollBy({ top: amount, behavior: "smooth" }),
          args: [dy]
        });
        return { ok: true };
      }
      throw new Error(`Unsupported tab_action: ${action}`);
    }

    case "read_page": {
      const tab = await getActiveTab();
      if (!tab || tab.id == null) throw new Error("No active tab");
      const [result] = await chrome.scripting.executeScript({
        target: { tabId: tab.id },
        func: () => {
          document.querySelectorAll("[data-tj-id]").forEach((el) => {
            el.removeAttribute("data-tj-id");
          });
          const selector =
            'a[href], button, input, textarea, select, [role="button"], [role="link"], [contenteditable="true"]';
          const nodes = Array.from(document.querySelectorAll(selector));
          const elements = [];
          let idCounter = 1;
          for (const el of nodes) {
            if (idCounter > 50) break;
            const rect = el.getBoundingClientRect();
            if (rect.width < 4 || rect.height < 4) continue;
            if (
              rect.bottom < 0 ||
              rect.top > window.innerHeight + 120 ||
              rect.right < 0 ||
              rect.left > window.innerWidth
            ) {
              continue;
            }
            const style = window.getComputedStyle(el);
            if (style.visibility === "hidden" || style.display === "none") continue;
            const rawText = (
              el.innerText ||
              el.getAttribute("aria-label") ||
              el.getAttribute("placeholder") ||
              el.getAttribute("title") ||
              el.value ||
              ""
            )
              .replace(/\s+/g, " ")
              .trim()
              .slice(0, 80);
            if (!rawText && el.tagName !== "INPUT" && el.tagName !== "TEXTAREA") continue;
            const tjId = String(idCounter++);
            el.setAttribute("data-tj-id", tjId);
            elements.push({
              id: Number(tjId),
              tag: el.tagName.toLowerCase(),
              type: el.getAttribute("type") || "",
              text: rawText,
              x: Math.round(rect.left + rect.width / 2),
              y: Math.round(rect.top + rect.height / 2)
            });
          }
          return {
            url: location.href,
            title: document.title,
            elements
          };
        }
      });
      return result?.result || { url: tab.url, title: tab.title, elements: [] };
    }

    case "click": {
      const tab = await getActiveTab();
      if (!tab || tab.id == null) throw new Error("No active tab");
      const targetId = params.id != null ? String(params.id) : null;
      const selector = params.selector ? String(params.selector) : null;
      const textMatch = params.text ? String(params.text).toLowerCase().trim() : null;
      const [result] = await chrome.scripting.executeScript({
        target: { tabId: tab.id },
        func: (idArg, selArg, txtArg) => {
          let el = null;
          if (idArg) el = document.querySelector(`[data-tj-id="${idArg}"]`);
          if (!el && selArg) el = document.querySelector(selArg);
          if (!el && txtArg) {
            const candidates = Array.from(
              document.querySelectorAll('a, button, [role="button"], [role="link"], input[type="submit"]')
            );
            el = candidates.find((c) => {
              const t = (c.innerText || c.getAttribute("aria-label") || c.getAttribute("title") || "")
                .toLowerCase()
                .trim();
              return t && t.includes(txtArg);
            });
          }
          if (!el) return { ok: false, error: "Element not found" };
          el.scrollIntoView({ behavior: "instant", block: "center" });
          el.click();
          const label = (el.innerText || el.getAttribute("aria-label") || el.tagName)
            .replace(/\s+/g, " ")
            .trim()
            .slice(0, 80);
          return { ok: true, clicked: label };
        },
        args: [targetId, selector, textMatch]
      });
      return result?.result || { ok: false, error: "Script execution failed" };
    }

    case "type": {
      const tab = await getActiveTab();
      if (!tab || tab.id == null) throw new Error("No active tab");
      const targetId = params.id != null ? String(params.id) : null;
      const selector = params.selector ? String(params.selector) : null;
      const text = String(params.text ?? "");
      const submit = Boolean(params.submit);
      const [result] = await chrome.scripting.executeScript({
        target: { tabId: tab.id },
        func: (idArg, selArg, textArg, submitArg) => {
          let el = null;
          if (idArg) el = document.querySelector(`[data-tj-id="${idArg}"]`);
          if (!el && selArg) el = document.querySelector(selArg);
          if (!el) {
            el = document.querySelector(
              'input[type="search"], input[name="search_query"], input[type="text"], textarea, [contenteditable="true"]'
            );
          }
          if (!el) return { ok: false, error: "Input element not found" };
          el.scrollIntoView({ behavior: "instant", block: "center" });
          el.focus();
          if (el.isContentEditable) {
            el.textContent = textArg;
            el.dispatchEvent(new InputEvent("input", { bubbles: true, data: textArg }));
          } else {
            const proto =
              el.tagName === "TEXTAREA"
                ? HTMLTextAreaElement.prototype
                : HTMLInputElement.prototype;
            const setter = Object.getOwnPropertyDescriptor(proto, "value")?.set;
            if (setter) {
              setter.call(el, textArg);
            } else {
              el.value = textArg;
            }
            el.dispatchEvent(new Event("input", { bubbles: true }));
            el.dispatchEvent(new Event("change", { bubbles: true }));
          }
          if (submitArg) {
            el.dispatchEvent(
              new KeyboardEvent("keydown", { key: "Enter", code: "Enter", keyCode: 13, which: 13, bubbles: true })
            );
            el.dispatchEvent(
              new KeyboardEvent("keyup", { key: "Enter", code: "Enter", keyCode: 13, which: 13, bubbles: true })
            );
            if (el.form) {
              try {
                el.form.requestSubmit ? el.form.requestSubmit() : el.form.submit();
              } catch (_) {}
            }
          }
          return { ok: true, typed: textArg, submitted: submitArg };
        },
        args: [targetId, selector, text, submit]
      });
      return result?.result || { ok: false, error: "Script execution failed" };
    }

    case "youtube_control": {
      const action = String(params.action || "");
      const ytTab = await findYouTubeTab();
      if (!ytTab || ytTab.id == null) {
        return { ok: false, reason: "no_youtube_tab" };
      }
      const [result] = await chrome.scripting.executeScript({
        target: { tabId: ytTab.id },
        func: (act) => {
          const video = document.querySelector("video");
          if (act === "play_pause") {
            if (!video) return { ok: false, error: "No <video> element" };
            if (video.paused) {
              void video.play();
              return { ok: true, state: "playing", title: document.title };
            }
            video.pause();
            return { ok: true, state: "paused", title: document.title };
          }
          if (act === "mute" || act === "mute_video") {
            if (!video) return { ok: false, error: "No <video> element" };
            video.muted = !video.muted;
            return { ok: true, muted: video.muted, title: document.title };
          }
          if (act === "seek_forward") {
            if (!video) return { ok: false, error: "No <video> element" };
            video.currentTime = Math.min(video.duration || video.currentTime + 15, video.currentTime + 15);
            return { ok: true, currentTime: Math.round(video.currentTime) };
          }
          if (act === "seek_back" || act === "seek_backward") {
            if (!video) return { ok: false, error: "No <video> element" };
            video.currentTime = Math.max(0, video.currentTime - 15);
            return { ok: true, currentTime: Math.round(video.currentTime) };
          }
          if (act === "fullscreen") {
            const btn = document.querySelector(".ytp-fullscreen-button");
            if (btn) {
              btn.click();
              return { ok: true, title: document.title };
            }
            return { ok: false, error: "No fullscreen button" };
          }
          if (act === "next" || act === "next_track") {
            const nextBtn = document.querySelector(".ytp-next-button");
            if (nextBtn && nextBtn.getAttribute("href") && nextBtn.getAttribute("aria-disabled") !== "true") {
              nextBtn.click();
              return { ok: true, via: "ytp-next-button", title: document.title };
            }
            // Fallback for single non-playlist videos: click first recommended video
            const rec = document.querySelector(
              'ytd-compact-video-renderer a#thumbnail[href*="/watch"], yt-lockup-view-model a[href*="/watch"], #related a[href*="/watch"]'
            );
            if (rec) {
              rec.click();
              return { ok: true, via: "recommended_video", href: rec.getAttribute("href") };
            }
            if (nextBtn) {
              nextBtn.click();
              return { ok: true, via: "ytp-next-button-fallback" };
            }
            return { ok: false, error: "No next video control found" };
          }
          if (act === "prev" || act === "prev_track") {
            const prevBtn = document.querySelector(".ytp-prev-button");
            if (prevBtn && prevBtn.getAttribute("aria-disabled") !== "true") {
              prevBtn.click();
              return { ok: true, via: "ytp-prev-button" };
            }
            history.back();
            return { ok: true, via: "history_back" };
          }
          return { ok: false, error: `Unknown youtube_control action: ${act}` };
        },
        args: [action]
      });
      return result?.result || { ok: false, error: "Script execution failed" };
    }

    default:
      throw new Error(`Unknown RPC method: ${method}`);
  }
}

function connect() {
  if (connecting) return;
  if (socket && (socket.readyState === WebSocket.OPEN || socket.readyState === WebSocket.CONNECTING)) {
    return;
  }
  connecting = true;
  try {
    const ws = new WebSocket(WS_URL);
    socket = ws;

    ws.onopen = () => {
      connecting = false;
      sendJson({ event: "hello", version: "2.0.0", browser: navigator.userAgent });
    };

    ws.onmessage = async (ev) => {
      let msg;
      try {
        msg = JSON.parse(String(ev.data));
      } catch {
        return;
      }
      if (!msg || typeof msg.id === "undefined" || !msg.method) return;
      try {
        const result = await handleRpc(msg.method, msg.params || {});
        sendJson({ id: msg.id, ok: true, result });
      } catch (err) {
        sendJson({
          id: msg.id,
          ok: false,
          error: err instanceof Error ? err.message : String(err)
        });
      }
    };

    ws.onclose = () => {
      connecting = false;
      if (socket === ws) socket = null;
      scheduleReconnect();
    };

    ws.onerror = () => {
      connecting = false;
      try {
        ws.close();
      } catch {}
    };
  } catch {
    connecting = false;
    scheduleReconnect();
  }
}

chrome.runtime.onInstalled.addListener(() => {
  chrome.alarms.create(KEEPALIVE_ALARM, { periodInMinutes: 0.5 });
  connect();
});

chrome.runtime.onStartup.addListener(() => {
  chrome.alarms.create(KEEPALIVE_ALARM, { periodInMinutes: 0.5 });
  connect();
});

chrome.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name === KEEPALIVE_ALARM) {
    connect();
  }
});

chrome.alarms.create(KEEPALIVE_ALARM, { periodInMinutes: 0.5 });
connect();
