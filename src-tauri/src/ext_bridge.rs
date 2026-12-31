use crate::util::http_client;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::accept_hdr_async;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::Message;

pub const EXT_WS_ADDR: &str = "127.0.0.1:18179";
pub const CDP_ORIGIN: &str = "http://127.0.0.1:9222";

/// Rejects arbitrary web pages from connecting to ws://127.0.0.1:18179 (CSWSH guard).
/// Only browser extensions (`chrome-extension://` for Chrome/Edge/Brave or `extension://` for Edge/Safari) are allowed.
pub fn is_allowed_extension_origin(origin: &str) -> bool {
    let norm = origin.trim().to_ascii_lowercase();
    norm.starts_with("chrome-extension://") || norm.starts_with("extension://")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserBackend {
    Extension,
    Cdp,
}

struct BridgeInner {
    active_conn_id: u64,
    tx: Option<mpsc::UnboundedSender<String>>,
    pending: HashMap<u64, oneshot::Sender<Result<Value, String>>>,
}

pub struct ExtensionBridge {
    inner: Mutex<BridgeInner>,
    next_id: AtomicU64,
    next_conn_id: AtomicU64,
}

impl Default for ExtensionBridge {
    fn default() -> Self {
        Self::new()
    }
}

impl ExtensionBridge {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(BridgeInner {
                active_conn_id: 0,
                tx: None,
                pending: HashMap::new(),
            }),
            next_id: AtomicU64::new(1),
            next_conn_id: AtomicU64::new(1),
        }
    }

    pub fn is_connected(&self) -> bool {
        self.inner.lock().map(|g| g.tx.is_some()).unwrap_or(false)
    }

    pub async fn start_server(self: std::sync::Arc<Self>) {
        let listener = match TcpListener::bind(EXT_WS_ADDR).await {
            Ok(l) => l,
            Err(e) => {
                eprintln!("[TianJi ExtBridge] Failed to bind {EXT_WS_ADDR}: {e}");
                return;
            }
        };
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            let bridge = self.clone();
            tokio::spawn(async move {
                let ws_res = accept_hdr_async(stream, |req: &Request, resp: Response| {
                    let origin = req
                        .headers()
                        .get("origin")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    if !is_allowed_extension_origin(origin) {
                        eprintln!("[TianJi ExtBridge] Rejected unauthorized WebSocket Origin: {origin:?}");
                        let mut err = ErrorResponse::new(Some("Forbidden WebSocket Origin".into()));
                        *err.status_mut() = StatusCode::FORBIDDEN;
                        return Err(err);
                    }
                    Ok(resp)
                })
                .await;
                let Ok(ws) = ws_res else {
                    return;
                };
                let (mut ws_write, mut ws_read) = ws.split();
                let (tx, mut rx) = mpsc::unbounded_channel::<String>();
                let my_conn_id = bridge.next_conn_id.fetch_add(1, Ordering::Relaxed);
                if let Ok(mut g) = bridge.inner.lock() {
                    g.active_conn_id = my_conn_id;
                    g.tx = Some(tx);
                }

                let writer = tokio::spawn(async move {
                    while let Some(msg) = rx.recv().await {
                        if ws_write.send(Message::Text(msg.into())).await.is_err() {
                            break;
                        }
                    }
                });

                while let Some(incoming) = ws_read.next().await {
                    let Ok(msg) = incoming else { break };
                    match msg {
                        Message::Text(text) => {
                            if let Ok(val) = serde_json::from_str::<Value>(&text) {
                                if let Some(id) = val.get("id").and_then(|v| v.as_u64()) {
                                    let ok = val.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
                                    let resp = if ok {
                                        Ok(val.get("result").cloned().unwrap_or(Value::Null))
                                    } else {
                                        Err(val
                                            .get("error")
                                            .and_then(|v| v.as_str())
                                            .unwrap_or("Extension RPC error")
                                            .to_string())
                                    };
                                    if let Ok(mut g) = bridge.inner.lock() {
                                        if let Some(waiter) = g.pending.remove(&id) {
                                            let _ = waiter.send(resp);
                                        }
                                    }
                                }
                            }
                        }
                        Message::Close(_) => break,
                        _ => {}
                    }
                }

                writer.abort();
                if let Ok(mut g) = bridge.inner.lock() {
                    if g.active_conn_id == my_conn_id {
                        g.tx = None;
                        for (_, waiter) in g.pending.drain() {
                            let _ = waiter.send(Err("Browser extension disconnected".into()));
                        }
                    }
                }
            });
        }
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (resp_tx, resp_rx) = oneshot::channel();
        let payload = json!({
            "id": id,
            "method": method,
            "params": params
        })
        .to_string();

        let send_res = {
            let mut g = self.inner.lock().map_err(|_| "Bridge lock poisoned")?;
            let tx = g
                .tx
                .clone()
                .ok_or_else(|| "Chrome Extension chưa kết nối (ws://127.0.0.1:18179)".to_string())?;
            g.pending.insert(id, resp_tx);
            tx.send(payload)
        };
        if send_res.is_err() {
            if let Ok(mut g) = self.inner.lock() {
                g.pending.remove(&id);
            }
            return Err("Không gửi được lệnh tới Chrome Extension".into());
        }

        match tokio::time::timeout(Duration::from_secs(10), resp_rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err("Extension RPC channel closed".into()),
            Err(_) => {
                if let Ok(mut g) = self.inner.lock() {
                    g.pending.remove(&id);
                }
                Err("Extension RPC timeout (10s)".into())
            }
        }
    }
}

/// Zero-friction browser selection: Extension (logged-in real Chrome) → existing CDP → auto-launch Skydive CDP!
pub async fn ensure_browser_ready(ext: &ExtensionBridge, allow_launch: bool) -> Result<BrowserBackend, String> {
    if ext.is_connected() {
        return Ok(BrowserBackend::Extension);
    }
    if check_cdp_available().await.is_some() {
        return Ok(BrowserBackend::Cdp);
    }
    if !allow_launch {
        return Err("Chưa có Chrome Extension hoặc CDP (:9222).".into());
    }
    launch_debug_browser()?;
    for _ in 0..16 {
        tokio::time::sleep(Duration::from_millis(300)).await;
        if check_cdp_available().await.is_some() {
            return Ok(BrowserBackend::Cdp);
        }
    }
    Err("Đã mở Chrome CDP nhưng chưa phản hồi trên cổng 9222.".into())
}

async fn cdp_fetch_targets() -> Result<Vec<Value>, String> {
    let resp = http_client()
        .get(format!("{CDP_ORIGIN}/json/list"))
        .timeout(Duration::from_secs(2))
        .send()
        .await
        .map_err(|_| "CDP chưa mở (cổng 9222)".to_string())?;
    resp.json::<Vec<Value>>().await.map_err(|e| e.to_string())
}

pub async fn check_cdp_available() -> Option<String> {
    let targets = cdp_fetch_targets().await.ok()?;
    for t in &targets {
        let typ = t.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let url = t.get("url").and_then(|v| v.as_str()).unwrap_or("");
        if typ == "page" && (url.starts_with("http://") || url.starts_with("https://")) {
            return Some(url.to_string());
        }
    }
    targets
        .first()
        .and_then(|t| t.get("url"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

pub async fn cdp_list_tabs() -> Result<Value, String> {
    let targets = cdp_fetch_targets().await?;
    let tabs: Vec<Value> = targets
        .into_iter()
        .filter(|t| t.get("type").and_then(|v| v.as_str()) == Some("page"))
        .map(|t| {
            json!({
                "id": t["id"],
                "title": t["title"],
                "url": t["url"]
            })
        })
        .collect();
    Ok(Value::Array(tabs))
}

async fn cdp_eval_target(ws_url: &str, expression: &str) -> Result<Value, String> {
    let (ws, _) = tokio_tungstenite::connect_async(ws_url)
        .await
        .map_err(|e| format!("CDP WS connect failed: {e}"))?;
    let (mut write, mut read) = ws.split();
    let req = json!({
        "id": 1,
        "method": "Runtime.evaluate",
        "params": {
            "expression": expression,
            "returnByValue": true,
            "awaitPromise": true
        }
    });
    write
        .send(Message::Text(req.to_string().into()))
        .await
        .map_err(|e| e.to_string())?;
    let result = tokio::time::timeout(Duration::from_secs(7), async {
        while let Some(Ok(Message::Text(txt))) = read.next().await {
            if let Ok(v) = serde_json::from_str::<Value>(&txt) {
                if v.get("id").and_then(|x| x.as_u64()) == Some(1) {
                    return Ok(v
                        .pointer("/result/result/value")
                        .cloned()
                        .unwrap_or(Value::Null));
                }
            }
        }
        Err("CDP closed before response".to_string())
    })
    .await
    .map_err(|_| "CDP evaluate timeout".to_string())?;
    let _ = write.close().await;
    result
}

pub async fn cdp_eval_active_page(expression: &str) -> Result<Value, String> {
    let targets = cdp_fetch_targets().await?;
    let target = targets
        .iter()
        .find(|t| {
            let typ = t.get("type").and_then(|v| v.as_str()).unwrap_or("");
            let url = t.get("url").and_then(|v| v.as_str()).unwrap_or("");
            typ == "page" && (url.starts_with("http://") || url.starts_with("https://"))
        })
        .or_else(|| targets.first())
        .ok_or_else(|| "Không tìm thấy tab CDP".to_string())?;
    let ws_url = target
        .get("webSocketDebuggerUrl")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Tab CDP thiếu webSocketDebuggerUrl".to_string())?;
    cdp_eval_target(ws_url, expression).await
}

pub async fn cdp_navigate(url: &str, new_tab: bool) -> Result<Value, String> {
    let full = if url.starts_with("http://") || url.starts_with("https://") {
        url.to_string()
    } else {
        format!("https://{url}")
    };
    if new_tab {
        let enc = urlencoding::encode(&full);
        let resp = http_client()
            .put(format!("{CDP_ORIGIN}/json/new?{enc}"))
            .timeout(Duration::from_secs(4))
            .send()
            .await
            .map_err(|e| format!("CDP new tab failed: {e}"))?;
        let v: Value = resp.json().await.unwrap_or(json!({ "url": full }));
        return Ok(json!({ "ok": true, "url": full, "targetId": v.get("id") }));
    }
    let lit = serde_json::to_string(&full).unwrap_or_else(|_| "\"\"".into());
    cdp_eval_active_page(&format!("location.href = {lit}; ({lit})")).await?;
    Ok(json!({ "ok": true, "url": full }))
}

pub async fn cdp_read_page() -> Result<Value, String> {
    let js = r#"(() => {
      document.querySelectorAll('[data-tj-id]').forEach(el => el.removeAttribute('data-tj-id'));
      const nodes = Array.from(document.querySelectorAll('a[href],button,input,textarea,select,[role="button"],[role="link"],[contenteditable="true"]'));
      const elements = [];
      let id = 1;
      for (const el of nodes) {
        if (id > 50) break;
        const r = el.getBoundingClientRect();
        if (r.width < 4 || r.height < 4 || r.bottom < 0 || r.top > window.innerHeight + 120) continue;
        const st = getComputedStyle(el);
        if (st.visibility === 'hidden' || st.display === 'none') continue;
        const txt = (el.innerText || el.getAttribute('aria-label') || el.getAttribute('placeholder') || el.getAttribute('title') || el.value || '').replace(/\s+/g,' ').trim().slice(0,80);
        if (!txt && el.tagName !== 'INPUT' && el.tagName !== 'TEXTAREA') continue;
        el.setAttribute('data-tj-id', String(id));
        elements.push({ id: id++, tag: el.tagName.toLowerCase(), text: txt });
      }
      return { url: location.href, title: document.title, elements };
    })()"#;
    cdp_eval_active_page(js).await
}

pub async fn cdp_click(args: &Value) -> Result<Value, String> {
    let id = args.get("id").and_then(|v| v.as_u64()).map(|n| n.to_string());
    let selector = args.get("selector").and_then(|v| v.as_str()).unwrap_or("");
    let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
    let id_json = serde_json::to_string(&id).unwrap_or("null".into());
    let sel_json = serde_json::to_string(selector).unwrap_or("\"\"".into());
    let txt_json = serde_json::to_string(&text).unwrap_or("\"\"".into());
    let js = format!(
        r#"(() => {{
          const id = {id_json}, sel = {sel_json}, txt = {txt_json};
          let el = id ? document.querySelector(`[data-tj-id="${{id}}"]`) : null;
          if (!el && sel) el = document.querySelector(sel);
          if (!el && txt) {{
            el = Array.from(document.querySelectorAll('a,button,[role="button"],[role="link"],input[type="submit"]'))
              .find(c => ((c.innerText||c.getAttribute('aria-label')||c.getAttribute('title')||'').toLowerCase().includes(txt)));
          }}
          if (!el) return {{ ok: false, error: 'Element not found' }};
          el.scrollIntoView({{ behavior: 'instant', block: 'center' }});
          el.click();
          return {{ ok: true, clicked: (el.innerText||el.getAttribute('aria-label')||el.tagName).trim().slice(0,80) }};
        }})()"#
    );
    cdp_eval_active_page(&js).await
}

pub async fn cdp_type(args: &Value) -> Result<Value, String> {
    let id = args.get("id").and_then(|v| v.as_u64()).map(|n| n.to_string());
    let selector = args.get("selector").and_then(|v| v.as_str()).unwrap_or("");
    let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("");
    let submit = args.get("submit").and_then(|v| v.as_bool()).unwrap_or(false);
    let id_json = serde_json::to_string(&id).unwrap_or("null".into());
    let sel_json = serde_json::to_string(selector).unwrap_or("\"\"".into());
    let txt_json = serde_json::to_string(text).unwrap_or("\"\"".into());
    let js = format!(
        r#"(() => {{
          const id = {id_json}, sel = {sel_json}, txt = {txt_json}, submit = {submit};
          let el = id ? document.querySelector(`[data-tj-id="${{id}}"]`) : null;
          if (!el && sel) el = document.querySelector(sel);
          if (!el) el = document.querySelector('input[type="search"],input[name="search_query"],input[type="text"],textarea,[contenteditable="true"]');
          if (!el) return {{ ok: false, error: 'Input not found' }};
          el.focus();
          if (el.isContentEditable) {{
            el.textContent = txt;
            el.dispatchEvent(new InputEvent('input', {{ bubbles: true, data: txt }}));
          }} else {{
            const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
            const setter = Object.getOwnPropertyDescriptor(proto, 'value')?.set;
            if (setter) setter.call(el, txt); else el.value = txt;
            el.dispatchEvent(new Event('input', {{ bubbles: true }}));
            el.dispatchEvent(new Event('change', {{ bubbles: true }}));
          }}
          if (submit && el.form) {{ try {{ el.form.requestSubmit ? el.form.requestSubmit() : el.form.submit(); }} catch {{}} }}
          return {{ ok: true, typed: txt, submitted: submit }};
        }})()"#
    );
    cdp_eval_active_page(&js).await
}

pub async fn cdp_youtube_control(action: &str) -> Result<Value, String> {
    let targets = cdp_fetch_targets().await?;
    let yt = targets
        .iter()
        .find(|t| {
            t.get("type").and_then(|v| v.as_str()) == Some("page")
                && t.get("url")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .contains("youtube.com")
        })
        .ok_or_else(|| "No YouTube CDP tab".to_string())?;
    let ws_url = yt
        .get("webSocketDebuggerUrl")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing ws url".to_string())?;
    let act_json = serde_json::to_string(action).unwrap_or("\"\"".into());
    let js = format!(
        r#"(() => {{
          const act = {act_json};
          const v = document.querySelector('video');
          if (act === 'play_pause') {{ if (!v) return {{ok:false}}; if (v.paused) {{ void v.play(); return {{ok:true,state:'playing'}}; }} v.pause(); return {{ok:true,state:'paused'}}; }}
          if (act === 'mute_video' || act === 'mute') {{ if (!v) return {{ok:false}}; v.muted = !v.muted; return {{ok:true,muted:v.muted}}; }}
          if (act === 'seek_forward') {{ if (!v) return {{ok:false}}; v.currentTime += 15; return {{ok:true,time:Math.round(v.currentTime)}}; }}
          if (act === 'seek_backward') {{ if (!v) return {{ok:false}}; v.currentTime = Math.max(0, v.currentTime - 15); return {{ok:true,time:Math.round(v.currentTime)}}; }}
          if (act === 'fullscreen') {{ const b = document.querySelector('.ytp-fullscreen-button'); if (b) {{ b.click(); return {{ok:true}}; }} return {{ok:false}}; }}
          if (act === 'next_track' || act === 'next') {{
            const nb = document.querySelector('.ytp-next-button');
            if (nb && nb.getAttribute('href') && nb.getAttribute('aria-disabled') !== 'true') {{ nb.click(); return {{ok:true,via:'ytp-next'}}; }}
            const rec = document.querySelector('ytd-compact-video-renderer a#thumbnail[href*="/watch"], yt-lockup-view-model a[href*="/watch"], #related a[href*="/watch"]');
            if (rec) {{ rec.click(); return {{ok:true,via:'recommended'}}; }}
            return {{ok:false}};
          }}
          if (act === 'prev_track' || act === 'prev') {{
            const pb = document.querySelector('.ytp-prev-button');
            if (pb && pb.getAttribute('aria-disabled') !== 'true') {{ pb.click(); return {{ok:true}}; }}
            history.back(); return {{ok:true,via:'back'}};
          }}
          return {{ok:false}};
        }})()"#
    );
    cdp_eval_target(ws_url, &js).await
}

pub fn launch_debug_browser() -> Result<String, String> {
    let candidates = [
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
    ];
    let exe = candidates
        .iter()
        .find(|p| std::path::Path::new(p).exists())
        .ok_or_else(|| "Không tìm thấy Chrome hoặc Edge trên máy.".to_string())?;
    let profile_dir = crate::config::tianji_data_dir().join("cdp-profile");
    let _ = std::fs::create_dir_all(&profile_dir);
    Command::new(exe)
        .args([
            "--remote-debugging-port=9222",
            &format!("--user-data-dir={}", profile_dir.to_string_lossy()),
            "--no-first-run",
            "https://www.youtube.com",
        ])
        .spawn()
        .map_err(|e| format!("Không mở được trình duyệt CDP: {e}"))?;
    Ok(format!("Đã mở {} chế độ Skydive CDP (cổng 9222).", exe))
}

pub fn open_extension_folder() -> Result<String, String> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("browser-extension"));
            candidates.push(dir.join("_up_").join("browser-extension"));
            candidates.push(dir.join("resources").join("browser-extension"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("browser-extension"));
        candidates.push(cwd.join("..").join("browser-extension"));
    }
    let found = candidates
        .into_iter()
        .find(|p| p.join("manifest.json").exists())
        .ok_or_else(|| "Không tìm thấy thư mục browser-extension.".to_string())?;
    Command::new("explorer.exe")
        .arg(&found)
        .spawn()
        .map_err(|e| format!("Không mở được Explorer: {e}"))?;
    Ok(found.to_string_lossy().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extension_origin_allowlist() {
        assert!(is_allowed_extension_origin("chrome-extension://abcdefghijklmnop"));
        assert!(is_allowed_extension_origin("extension://edge-ext-id-1234"));
        assert!(!is_allowed_extension_origin("https://evil.example.com"));
        assert!(!is_allowed_extension_origin("http://localhost:3000"));
        assert!(!is_allowed_extension_origin("null"));
        assert!(!is_allowed_extension_origin(""));
    }
}
