use crate::config::StoredConfig;
use crate::db::Database;
use crate::ext_bridge::{
    cdp_click, cdp_list_tabs, cdp_navigate, cdp_read_page, cdp_type, cdp_youtube_control,
    ensure_browser_ready, BrowserBackend, ExtensionBridge,
};
use crate::interpreter;
use crate::safety::{classify_command, CommandTier, PendingVoiceAction, SafetyController};
use crate::win_native::{self, parse_element_ref, MarkedElement};
use crate::youtube;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolExecutionResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen_frame_base64: Option<String>,
}

pub mod schema;
pub use schema::*;

pub struct ToolContext {
    pub config: Arc<Mutex<StoredConfig>>,
    pub db: Arc<Database>,
    pub safety: Arc<SafetyController>,
    pub ext: Arc<ExtensionBridge>,
    pub last_snapshot_id: Mutex<String>,
    pub last_elements: Mutex<Vec<MarkedElement>>,
}

fn resolve_element(
    ctx: &ToolContext,
    ref_id: Option<&str>,
    num_id: Option<u64>,
) -> Result<MarkedElement, String> {
    let cur_snap = ctx
        .last_snapshot_id
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    let parsed_id = if let Some(rs) = ref_id.map(str::trim).filter(|s| !s.is_empty()) {
        let Some((snap_opt, id)) = parse_element_ref(rs) else {
            return Err(format!("Mã phần tử '{rs}' không hợp lệ (ví dụ đúng: '@s1:e4' hoặc '4')."));
        };
        if let Some(ref snap) = snap_opt {
            if !cur_snap.is_empty() && snap != &cur_snap {
                return Err(format!(
                    "STALE_REF: Snapshot @{snap} đã hết hạn (hiện tại là @{cur_snap}). Hãy gọi desktop_snapshot hoặc capture_screen_context mới trước khi thao tác."
                ));
            }
        }
        id
    } else if let Some(n) = num_id {
        n as usize
    } else {
        return Err("Thiếu ref_id hoặc id phần tử. Hãy gọi desktop_snapshot trước.".into());
    };

    ctx.last_elements
        .lock()
        .ok()
        .and_then(|g| g.iter().find(|e| e.id == parsed_id).cloned())
        .ok_or_else(|| {
            format!("Không tìm thấy phần tử [{parsed_id}]. Hãy gọi desktop_snapshot hoặc capture_screen_context trước.")
        })
}

fn emit_highlight(app: &AppHandle, x_px: i32, y_px: i32, label: &str, style: &str) {
    let _ = app.emit(
        "overlay:highlight",
        json!({
            "id": uuid::Uuid::new_v4().to_string(),
            "x": x_px,
            "y": y_px,
            "label": label,
            "style": style,
            "durationMs": 1400
        }),
    );
}

pub async fn execute_tool(
    app: &AppHandle,
    ctx: &Arc<ToolContext>,
    confirm_sensitive: bool,
    name: &str,
    args: &Value,
) -> ToolExecutionResult {
    execute_tool_with_bypass(app, ctx, confirm_sensitive, false, name, args).await
}

pub async fn execute_tool_confirmed(
    app: &AppHandle,
    ctx: &Arc<ToolContext>,
    name: &str,
    args: &Value,
) -> ToolExecutionResult {
    execute_tool_with_bypass(app, ctx, false, true, name, args).await
}

async fn execute_tool_with_bypass(
    app: &AppHandle,
    ctx: &Arc<ToolContext>,
    confirm_sensitive: bool,
    bypass_confirm: bool,
    name: &str,
    args: &Value,
) -> ToolExecutionResult {
    if let Err(e) = ctx.safety.assert_active() {
        return ToolExecutionResult {
            ok: false,
            data: None,
            error: Some(e),
            screen_frame_base64: None,
        };
    }
    let _acting_guard = ctx.safety.begin_acting();

    let _ = app.emit("agent:progress", format!("Đang thi pháp: {name}..."));
    let res = execute_tool_inner(app, ctx, confirm_sensitive, bypass_confirm, name, args).await;
    let detail = if res.ok {
        res.data
            .as_ref()
            .map(|d| d.to_string())
            .unwrap_or_else(|| "ok".into())
    } else {
        res.error.clone().unwrap_or_else(|| "error".into())
    };
    ctx.db
        .log_audit(name, &args.to_string(), res.ok, &detail);
    res
}

fn request_voice_confirmation(
    ctx: &ToolContext,
    tool_name: &str,
    args: &Value,
    summary_vi: String,
    question_vi: String,
    question_zh: String,
) -> ToolExecutionResult {
    ctx.safety.set_pending_voice_action(PendingVoiceAction {
        tool_name: tool_name.to_string(),
        args: args.clone(),
        summary_vi: summary_vi.clone(),
        question_vi: question_vi.clone(),
        question_zh: question_zh.clone(),
        created_at: Instant::now(),
    });
    ToolExecutionResult {
        ok: false,
        data: Some(json!({
            "awaitingVoiceConfirmation": true,
            "summaryVi": summary_vi,
            "questionVi": question_vi,
            "questionZh": question_zh
        })),
        error: Some("AWAITING_VOICE_CONFIRMATION".into()),
        screen_frame_base64: None,
    }
}

async fn execute_tool_inner(
    app: &AppHandle,
    ctx: &Arc<ToolContext>,
    confirm_sensitive: bool,
    bypass_confirm: bool,
    name: &str,
    args: &Value,
) -> ToolExecutionResult {
    let ok = |data: Value| ToolExecutionResult {
        ok: true,
        data: Some(data),
        error: None,
        screen_frame_base64: None,
    };
    let err = |msg: String| ToolExecutionResult {
        ok: false,
        data: None,
        error: Some(msg),
        screen_frame_base64: None,
    };

    match name {
        "get_system_info" => ok(win_native::get_system_info()),

        "open_application" => {
            let app_name = args
                .get("app_name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let a = args
                .get("args")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            match tokio::task::spawn_blocking(move || win_native::open_application(&app_name, &a))
                .await
                .map_err(|e| e.to_string())
            {
                Ok(Ok(msg)) => {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    ok(json!({
                        "message": msg,
                        "activeWindow": win_native::get_foreground_window_title()
                    }))
                }
                Ok(Err(e)) => err(e),
                Err(e) => err(e),
            }
        }

        "open_url" => {
            let url = args.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
            if url.is_empty() {
                return err("Thiếu URL.".into());
            }
            let full = if url.starts_with("http://") || url.starts_with("https://") {
                url.to_string()
            } else {
                format!("https://{url}")
            };
            match win_native::shell_open(&full, "") {
                Ok(_) => ok(json!({ "opened": full })),
                Err(e) => err(e),
            }
        }

        "play_youtube" => {
            let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
            let idx = args.get("index").and_then(|v| v.as_u64()).unwrap_or(1).max(1) as usize - 1;
            match youtube::search_youtube(query, 5).await {
                Ok(list) if !list.is_empty() => {
                    let chosen = &list[idx.min(list.len() - 1)];
                    // Prefer real Chrome MV3 Extension to open cleanly in logged-in browser
                    if ctx.ext.is_connected() {
                        if let Ok(r) = ctx
                            .ext
                            .call("navigate", json!({ "url": chosen.url, "newTab": true }))
                            .await
                        {
                            return ok(json!({
                                "via": "chrome_extension",
                                "title": chosen.title,
                                "url": chosen.url,
                                "result": r
                            }));
                        }
                    }
                    match win_native::shell_open(&chosen.url, "") {
                        Ok(_) => ok(json!({
                            "via": "shell_open",
                            "title": chosen.title,
                            "url": chosen.url
                        })),
                        Err(e) => err(e),
                    }
                }
                Ok(_) => {
                    let url = format!(
                        "https://www.youtube.com/results?search_query={}",
                        urlencoding::encode(query)
                    );
                    let _ = win_native::shell_open(&url, "");
                    ok(json!({ "via": "search_fallback", "url": url }))
                }
                Err(e) => err(e),
            }
        }

        "media_control" => {
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("play_pause");
            let is_transport = matches!(action, "play_pause" | "next_track" | "prev_track" | "play" | "pause");

            // Priority 1: Real Chrome MV3 Extension YouTube DOM control (no focus steal) + GSMTC verify
            if ctx.ext.is_connected() && !matches!(action, "volume_up" | "volume_down") {
                let before = crate::media_session::get_now_playing();
                if let Ok(res) = ctx
                    .ext
                    .call("youtube_control", json!({ "action": action }))
                    .await
                {
                    if res.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
                        tokio::time::sleep(Duration::from_millis(320)).await;
                        let after = crate::media_session::get_now_playing();
                        return ok(json!({
                            "via": "chrome_extension",
                            "action": action,
                            "beforeTitle": before.as_ref().map(|m| m.title.clone()),
                            "afterTitle": after.as_ref().map(|m| m.title.clone()),
                            "result": res
                        }));
                    }
                }
            }

            // Priority 1b: CDP YouTube DOM control (auto-ready without manual extension)
            if !matches!(action, "volume_up" | "volume_down") {
                if let Ok(res) = cdp_youtube_control(action).await {
                    if res.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
                        return ok(json!({ "via": "cdp_youtube_dom", "action": action, "result": res }));
                    }
                }
            }

            // Priority 2: Native Windows WinRT GSMTC (verified before/after title & status!)
            if is_transport {
                if let Ok(outcome) = crate::media_session::control_media(action) {
                    if outcome.changed {
                        return ok(serde_json::to_value(outcome).unwrap_or(json!({ "ok": true })));
                    }
                    // If YouTube single video didn't advance via GSMTC, click UIA Next button / Shift+N
                    if matches!(action, "next_track" | "prev_track") {
                        let uia_note = if action == "next_track" {
                            tokio::task::spawn_blocking(win_native::uia_click_youtube_next)
                                .await
                                .ok()
                                .and_then(|r| r.ok())
                        } else if win_native::focus_youtube_window() {
                            tokio::time::sleep(Duration::from_millis(120)).await;
                            let _ = win_native::press_key_combo("shift+p");
                            Some("Đã gửi Shift+P".into())
                        } else {
                            None
                        };
                        tokio::time::sleep(Duration::from_millis(480)).await;
                        let after = crate::media_session::get_now_playing();
                        let changed = match (&outcome.before, &after) {
                            (Some(b), Some(a)) => b.title != a.title || b.status != a.status,
                            (None, Some(_)) => true,
                            _ => false,
                        };
                        return ok(json!({
                            "via": "gsmtc_plus_uia_next",
                            "action": action,
                            "changed": changed,
                            "uia": uia_note,
                            "beforeTitle": outcome.before.as_ref().map(|m| m.title.clone()),
                            "afterTitle": after.as_ref().map(|m| m.title.clone()),
                            "note": if changed { "Đã xác nhận đổi bài." } else { "Đã thử chuyển bài nhưng tiêu đề YouTube chưa đổi." }
                        }));
                    }
                    return ok(serde_json::to_value(outcome).unwrap_or(json!({ "ok": true })));
                }
            }

            // Priority 3: Focus YouTube window and send native keyboard shortcuts
            if matches!(
                action,
                "next_track" | "prev_track" | "seek_forward" | "seek_backward" | "fullscreen" | "mute_video"
            ) && win_native::focus_youtube_window()
            {
                tokio::time::sleep(Duration::from_millis(120)).await;
                let combo = match action {
                    "next_track" => "shift+n",
                    "prev_track" => "shift+p",
                    "seek_forward" => "l",
                    "seek_backward" => "j",
                    "fullscreen" => "f",
                    "mute_video" => "m",
                    _ => "k",
                };
                if win_native::press_key_combo(combo).is_ok() {
                    return ok(json!({ "via": "youtube_shortcut", "action": action, "keys": combo }));
                }
            }

            // Priority 4: Global hardware media keys
            match win_native::media_key(action) {
                Ok(_) => ok(json!({ "via": "media_key", "action": action })),
                Err(e) => err(e),
            }
        }

        "browser_tab_action" => {
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("");
            let target = args.get("target").and_then(|v| v.as_str()).unwrap_or("");
            if ctx.ext.is_connected() {
                let rpc = if action == "list_tabs" {
                    ctx.ext.call("list_tabs", json!({})).await
                } else {
                    ctx.ext
                        .call("tab_action", json!({ "action": action, "target": target }))
                        .await
                };
                if let Ok(res) = rpc {
                    if res.get("ok").and_then(|v| v.as_bool()) == Some(false) {
                        let msg = res
                            .get("error")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Không thao tác được tab.")
                            .to_string();
                        return err(msg);
                    }
                    return ok(json!({ "via": "chrome_extension", "action": action, "result": res }));
                }
            }
            if action == "list_tabs" {
                if let Ok(tabs) = cdp_list_tabs().await {
                    return ok(json!({ "via": "auto_cdp", "tabs": tabs }));
                }
                let uia_tabs = tokio::task::spawn_blocking(win_native::uia_list_browser_tabs)
                    .await
                    .unwrap_or_default();
                if !uia_tabs.is_empty() {
                    return ok(json!({ "via": "windows_uia", "tabs": uia_tabs }));
                }
                let browser_wins: Vec<_> = win_native::list_windows()
                    .into_iter()
                    .filter(|w| win_native::is_browser_window_title(&w.title))
                    .collect();
                return ok(json!({
                    "via": "window_titles_fallback",
                    "windows": browser_wins
                }));
            }
            if action == "close_tab" {
                let t = target.to_string();
                match tokio::task::spawn_blocking(move || win_native::uia_close_browser_tab(&t))
                    .await
                    .map_err(|e| e.to_string())
                {
                    Ok(Ok(msg)) => return ok(json!({ "via": "windows_uia", "message": msg })),
                    Ok(Err(e)) => return err(e),
                    Err(e) => return err(e),
                }
            }
            if action == "switch_tab" {
                let t = target.to_string();
                match tokio::task::spawn_blocking(move || win_native::uia_switch_browser_tab(&t))
                    .await
                    .map_err(|e| e.to_string())
                {
                    Ok(Ok(msg)) => return ok(json!({ "via": "windows_uia", "message": msg })),
                    Ok(Err(e)) => return err(e),
                    Err(e) => return err(e),
                }
            }
            // Always focus an open browser window BEFORE sending native tab shortcuts!
            let browser_focused = win_native::focus_any_browser_window();
            if !browser_focused {
                if action == "new_tab" {
                    let _ = win_native::shell_open("https://www.google.com", "");
                    return ok(json!({ "via": "shell_open", "action": "new_tab" }));
                }
                return err("Không có cửa sổ trình duyệt nào đang mở.".into());
            }
            let r = match action {
                "new_tab" => win_native::press_key_combo("ctrl+t"),
                "next_tab" => win_native::press_key_combo("ctrl+tab"),
                "prev_tab" => win_native::press_key_combo("ctrl+shift+tab"),
                "reload" => win_native::press_key_combo("ctrl+r"),
                "back" => win_native::press_key_combo("alt+left"),
                "forward" => win_native::press_key_combo("alt+right"),
                "scroll_down" => win_native::mouse_action("scroll", None, None, "left", -560).map(|_| ()),
                "scroll_up" => win_native::mouse_action("scroll", None, None, "left", 560).map(|_| ()),
                _ => Err(format!("Unsupported tab action without extension: {action}")),
            };
            match r {
                Ok(_) => ok(json!({ "via": "native_shortcut", "action": action })),
                Err(e) => err(e),
            }
        }

        "manage_window" => {
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("list");
            let target = args.get("target").and_then(|v| v.as_str()).unwrap_or("");
            let force = args.get("force_close_window").and_then(|v| v.as_bool()).unwrap_or(false);
            match win_native::manage_window_with_force(action, target, force) {
                Ok(v) => ok(v),
                Err(e) => err(e),
            }
        }

        "set_volume" => {
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("up");
            let steps = args.get("steps").and_then(|v| v.as_u64()).unwrap_or(3) as u32;
            let level = args.get("level").and_then(|v| v.as_u64()).map(|v| v as u32);
            match win_native::set_volume(action, steps, level) {
                Ok(v) => ok(v),
                Err(e) => err(e),
            }
        }

        "clipboard_tool" => {
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("read");
            if action == "write" {
                let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("");
                match win_native::clipboard_write(text) {
                    Ok(_) => ok(json!({ "ok": true, "length": text.len() })),
                    Err(e) => err(e),
                }
            } else {
                match win_native::clipboard_read() {
                    Ok(txt) => ok(json!({ "text": txt.chars().take(2000).collect::<String>() })),
                    Err(e) => err(e),
                }
            }
        }

        "search_files" => {
            let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
            let root = args.get("root").and_then(|v| v.as_str());
            let hits = win_native::search_files(query, root, 20);
            ok(json!({ "query": query, "count": hits.len(), "files": hits }))
        }

        "desktop_snapshot" => {
            let target_win = args
                .get("target_window")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let snap = tokio::task::spawn_blocking(move || {
                win_native::capture_desktop_snapshot_only(target_win.as_deref())
            })
            .await
            .map_err(|e| e.to_string());
            match snap {
                Ok(Ok(res)) => {
                    if let Ok(mut sg) = ctx.last_snapshot_id.lock() {
                        *sg = res.snapshot_id.clone();
                    }
                    if let Ok(mut g) = ctx.last_elements.lock() {
                        *g = res.elements.clone();
                    }
                    let table = win_native::format_elements_table(&res.elements);
                    ok(json!({
                        "snapshotId": res.snapshot_id,
                        "activeWindow": res.active_window,
                        "elementCount": res.elements.len(),
                        "elements": table
                    }))
                }
                Ok(Err(e)) => err(e),
                Err(e) => err(e),
            }
        }

        "capture_screen_context" => {
            let target_win = args
                .get("target_window")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let cap = tokio::task::spawn_blocking(move || {
                win_native::capture_screen_context_for_window(true, target_win.as_deref())
            })
            .await
            .map_err(|e| e.to_string());
            match cap {
                Ok(Ok(res)) => {
                    if let Ok(mut sg) = ctx.last_snapshot_id.lock() {
                        *sg = res.snapshot_id.clone();
                    }
                    if let Ok(mut g) = ctx.last_elements.lock() {
                        *g = res.elements.clone();
                    }
                    let table = win_native::format_elements_table(&res.elements);
                    ToolExecutionResult {
                        ok: true,
                        data: Some(json!({
                            "snapshotId": res.snapshot_id,
                            "activeWindow": res.active_window,
                            "width": res.width,
                            "height": res.height,
                            "elementCount": res.elements.len(),
                            "elements": table
                        })),
                        error: None,
                        screen_frame_base64: Some(res.base64),
                    }
                }
                Ok(Err(e)) => err(e),
                Err(e) => err(e),
            }
        }

        "click_element" => {
            let ref_id = args.get("ref_id").and_then(|v| v.as_str());
            let num_id = args.get("id").and_then(|v| v.as_u64());
            let dbl = args.get("double_click").and_then(|v| v.as_bool()).unwrap_or(false);
            let headed = args.get("headed").and_then(|v| v.as_bool()).unwrap_or(false);
            let button = args.get("button").and_then(|v| v.as_str()).unwrap_or("left");
            let target = match resolve_element(ctx, ref_id, num_id) {
                Ok(el) => el,
                Err(e) => return err(e),
            };
            let before_hash = tokio::task::spawn_blocking(win_native::quick_screen_hash)
                .await
                .unwrap_or_default();

            if !headed && !dbl && button.eq_ignore_ascii_case("left") {
                let target_clone = target.clone();
                if let Ok(Ok(mode)) = tokio::task::spawn_blocking(move || {
                    win_native::uia_interact_element(&target_clone, "invoke", None)
                })
                .await
                {
                    emit_highlight(
                        app,
                        target.screen_x,
                        target.screen_y,
                        &format!("[{}] {}", target.id, target.name),
                        "click",
                    );
                    tokio::time::sleep(Duration::from_millis(220)).await;
                    let after_hash = tokio::task::spawn_blocking(win_native::quick_screen_hash)
                        .await
                        .unwrap_or_default();
                    return ok(json!({
                        "clicked": target.id,
                        "refId": target.ref_id,
                        "name": target.name,
                        "executionMode": mode,
                        "screenChanged": before_hash != after_hash,
                        "activeWindow": win_native::get_foreground_window_title()
                    }));
                }
            }

            if target.hwnd != 0 {
                win_native::focus_window_hwnd(target.hwnd);
                tokio::time::sleep(Duration::from_millis(60)).await;
            }
            let (cx, cy) = win_native::get_cursor_pos();
            if ctx.safety.check_hijack(cx, cy) {
                return err("Chủ nhân đã giành lại chuột — đã phong ấn an toàn.".into());
            }
            emit_highlight(app, target.screen_x, target.screen_y, &format!("[{}] {}", target.id, target.name), "click");
            let act = if dbl {
                "double_click"
            } else if button.eq_ignore_ascii_case("right") {
                "right_click"
            } else {
                "click"
            };
            match win_native::mouse_action_screen_px(act, target.screen_x, target.screen_y, button, 0) {
                Ok((px, py)) => {
                    ctx.safety.record_cursor(px, py);
                    tokio::time::sleep(Duration::from_millis(220)).await;
                    let after_hash = tokio::task::spawn_blocking(win_native::quick_screen_hash)
                        .await
                        .unwrap_or_default();
                    ok(json!({
                        "clicked": target.id,
                        "refId": target.ref_id,
                        "name": target.name,
                        "executionMode": "headed_mouse",
                        "x": px,
                        "y": py,
                        "screenChanged": before_hash != after_hash,
                        "activeWindow": win_native::get_foreground_window_title()
                    }))
                }
                Err(e) => err(e),
            }
        }

        "type_into_element" => {
            let ref_id = args.get("ref_id").and_then(|v| v.as_str());
            let num_id = args.get("id").and_then(|v| v.as_u64());
            let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("");
            let enter = args.get("press_enter").and_then(|v| v.as_bool()).unwrap_or(false);
            let clear_first = args.get("clear_first").and_then(|v| v.as_bool()).unwrap_or(false);
            let headed = args.get("headed").and_then(|v| v.as_bool()).unwrap_or(false);

            let resolved_target = if ref_id.is_some() || num_id.is_some() {
                match resolve_element(ctx, ref_id, num_id) {
                    Ok(el) => Some(el),
                    Err(e) => return err(e),
                }
            } else {
                None
            };

            let before_hash = tokio::task::spawn_blocking(win_native::quick_screen_hash)
                .await
                .unwrap_or_default();

            if let Some(ref target) = resolved_target {
                if !headed
                    && !enter
                    && !clear_first
                    && target.actions.iter().any(|a| a == "set_value")
                {
                    let target_clone = target.clone();
                    let val_owned = text.to_string();
                    if let Ok(Ok(mode)) = tokio::task::spawn_blocking(move || {
                        win_native::uia_interact_element(&target_clone, "set_value", Some(&val_owned))
                    })
                    .await
                    {
                        emit_highlight(app, target.screen_x, target.screen_y, &format!("[{}]", target.id), "click");
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        let after_hash = tokio::task::spawn_blocking(win_native::quick_screen_hash)
                            .await
                            .unwrap_or_default();
                        return ok(json!({
                            "typed": text,
                            "refId": target.ref_id,
                            "executionMode": mode,
                            "screenChanged": before_hash != after_hash,
                            "activeWindow": win_native::get_foreground_window_title()
                        }));
                    }
                }
                if target.hwnd != 0 {
                    win_native::focus_window_hwnd(target.hwnd);
                    tokio::time::sleep(Duration::from_millis(60)).await;
                }
                emit_highlight(app, target.screen_x, target.screen_y, &format!("[{}]", target.id), "click");
                let _ = win_native::mouse_action_screen_px("click", target.screen_x, target.screen_y, "left", 0);
                ctx.safety.record_cursor(target.screen_x, target.screen_y);
                tokio::time::sleep(Duration::from_millis(80)).await;
            }
            if clear_first {
                let _ = win_native::press_key_combo("ctrl+a");
                tokio::time::sleep(Duration::from_millis(30)).await;
                let _ = win_native::press_key_combo("backspace");
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
            if let Err(e) = win_native::type_unicode_text(text) {
                return err(e);
            }
            if enter {
                let _ = win_native::press_key_combo("enter");
            }
            tokio::time::sleep(Duration::from_millis(220)).await;
            let after_hash = tokio::task::spawn_blocking(win_native::quick_screen_hash)
                .await
                .unwrap_or_default();
            ok(json!({
                "typed": text,
                "enter": enter,
                "clearFirst": clear_first,
                "executionMode": "headed_keyboard",
                "screenChanged": before_hash != after_hash,
                "activeWindow": win_native::get_foreground_window_title()
            }))
        }

        "visual_click" => {
            let desc = args.get("target_description").and_then(|v| v.as_str()).unwrap_or("").trim();
            if desc.is_empty() {
                return err("Thiếu target_description cho visual_click.".into());
            }
            let target_win = args
                .get("target_window")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let dbl = args.get("double_click").and_then(|v| v.as_bool()).unwrap_or(false);
            let button = args.get("button").and_then(|v| v.as_str()).unwrap_or("left");

            let cap = tokio::task::spawn_blocking(move || {
                win_native::capture_screen_context_for_window(false, target_win.as_deref())
            })
            .await
            .map_err(|e| e.to_string());
            let sc = match cap {
                Ok(Ok(s)) => s,
                Ok(Err(e)) => return err(e),
                Err(e) => return err(e),
            };
            let cfg_snap = ctx.config.lock().map(|g| g.clone()).unwrap_or_default();
            let pt = match crate::llm::grounder::ground_visual_target(&cfg_snap, desc, &sc.base64).await {
                Ok(p) => p,
                Err(e) => return err(e),
            };

            let (bx, by, bw, bh) = win_native::get_screen_bounds();
            let px = bx + ((pt.x.clamp(0.0, 1000.0) / 1000.0) * bw as f64).round() as i32;
            let py = by + ((pt.y.clamp(0.0, 1000.0) / 1000.0) * bh as f64).round() as i32;
            let (cx, cy) = win_native::get_cursor_pos();
            if ctx.safety.check_hijack(cx, cy) {
                return err("Chủ nhân đã giành lại chuột — đã phong ấn an toàn.".into());
            }
            emit_highlight(app, px, py, &pt.label, "click");
            let before_hash = tokio::task::spawn_blocking(win_native::quick_screen_hash)
                .await
                .unwrap_or_default();
            let act = if dbl {
                "double_click"
            } else if button.eq_ignore_ascii_case("right") {
                "right_click"
            } else {
                "click"
            };
            match win_native::mouse_action_screen_px(act, px, py, button, 0) {
                Ok((rx, ry)) => {
                    ctx.safety.record_cursor(rx, ry);
                    tokio::time::sleep(Duration::from_millis(240)).await;
                    let after_hash = tokio::task::spawn_blocking(win_native::quick_screen_hash)
                        .await
                        .unwrap_or_default();
                    ok(json!({
                        "grounded": true,
                        "x": pt.x,
                        "y": pt.y,
                        "label": pt.label,
                        "provider": pt.provider,
                        "screenChanged": before_hash != after_hash,
                        "activeWindow": win_native::get_foreground_window_title()
                    }))
                }
                Err(e) => err(e),
            }
        }

        "visual_type" => {
            let desc = args.get("target_description").and_then(|v| v.as_str()).unwrap_or("").trim();
            let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("");
            if desc.is_empty() {
                return err("Thiếu target_description cho visual_type.".into());
            }
            let target_win = args
                .get("target_window")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let enter = args.get("press_enter").and_then(|v| v.as_bool()).unwrap_or(false);
            let clear_first = args.get("clear_first").and_then(|v| v.as_bool()).unwrap_or(false);

            let cap = tokio::task::spawn_blocking(move || {
                win_native::capture_screen_context_for_window(false, target_win.as_deref())
            })
            .await
            .map_err(|e| e.to_string());
            let sc = match cap {
                Ok(Ok(s)) => s,
                Ok(Err(e)) => return err(e),
                Err(e) => return err(e),
            };
            let cfg_snap = ctx.config.lock().map(|g| g.clone()).unwrap_or_default();
            let pt = match crate::llm::grounder::ground_visual_target(&cfg_snap, desc, &sc.base64).await {
                Ok(p) => p,
                Err(e) => return err(e),
            };
            let (bx, by, bw, bh) = win_native::get_screen_bounds();
            let px = bx + ((pt.x.clamp(0.0, 1000.0) / 1000.0) * bw as f64).round() as i32;
            let py = by + ((pt.y.clamp(0.0, 1000.0) / 1000.0) * bh as f64).round() as i32;
            let (cx, cy) = win_native::get_cursor_pos();
            if ctx.safety.check_hijack(cx, cy) {
                return err("Chủ nhân đã giành lại chuột — đã phong ấn an toàn.".into());
            }
            emit_highlight(app, px, py, &pt.label, "click");
            let before_hash = tokio::task::spawn_blocking(win_native::quick_screen_hash)
                .await
                .unwrap_or_default();
            if let Err(e) = win_native::mouse_action_screen_px("click", px, py, "left", 0) {
                return err(e);
            }
            ctx.safety.record_cursor(px, py);
            tokio::time::sleep(Duration::from_millis(80)).await;
            if clear_first {
                let _ = win_native::press_key_combo("ctrl+a");
                tokio::time::sleep(Duration::from_millis(30)).await;
                let _ = win_native::press_key_combo("backspace");
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
            if let Err(e) = win_native::type_unicode_text(text) {
                return err(e);
            }
            if enter {
                let _ = win_native::press_key_combo("enter");
            }
            tokio::time::sleep(Duration::from_millis(240)).await;
            let after_hash = tokio::task::spawn_blocking(win_native::quick_screen_hash)
                .await
                .unwrap_or_default();
            ok(json!({
                "grounded": true,
                "typed": text,
                "x": pt.x,
                "y": pt.y,
                "label": pt.label,
                "provider": pt.provider,
                "screenChanged": before_hash != after_hash,
                "activeWindow": win_native::get_foreground_window_title()
            }))
        }

        "wait_ms" => {
            let ms = args
                .get("duration_ms")
                .and_then(|v| v.as_u64())
                .unwrap_or(500)
                .clamp(100, 5000);
            tokio::time::sleep(Duration::from_millis(ms)).await;
            ok(json!({
                "waitedMs": ms,
                "activeWindow": win_native::get_foreground_window_title()
            }))
        }

        "highlight_screen_region" => {
            let nx = args.get("x").and_then(|v| v.as_f64()).unwrap_or(500.0);
            let ny = args.get("y").and_then(|v| v.as_f64()).unwrap_or(500.0);
            let label = args.get("label").and_then(|v| v.as_str()).unwrap_or("TianJi");
            let style = args.get("style").and_then(|v| v.as_str()).unwrap_or("point");
            let (bx, by, bw, bh) = win_native::get_screen_bounds();
            let px = bx + ((nx.clamp(0.0, 1000.0) / 1000.0) * bw as f64).round() as i32;
            let py = by + ((ny.clamp(0.0, 1000.0) / 1000.0) * bh as f64).round() as i32;
            emit_highlight(app, px, py, label, style);
            ok(json!({ "x": px, "y": py, "label": label }))
        }

        "mouse_action" => {
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("click");
            let nx = args.get("x").and_then(|v| v.as_f64());
            let ny = args.get("y").and_then(|v| v.as_f64());
            let button = args.get("button").and_then(|v| v.as_str()).unwrap_or("left");
            let delta = args.get("delta").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let (cx, cy) = win_native::get_cursor_pos();
            if ctx.safety.check_hijack(cx, cy) {
                return err("Chủ nhân đã giành lại chuột — đã phong ấn an toàn.".into());
            }
            if action.eq_ignore_ascii_case("drag") {
                let x1 = nx.unwrap_or(500.0);
                let y1 = ny.unwrap_or(500.0);
                let x2 = args.get("to_x").and_then(|v| v.as_f64()).unwrap_or(x1);
                let y2 = args.get("to_y").and_then(|v| v.as_f64()).unwrap_or(y1);
                match win_native::mouse_drag_normalized(x1, y1, x2, y2, button) {
                    Ok((px, py)) => {
                        ctx.safety.record_cursor(px, py);
                        emit_highlight(app, px, py, "drag", "click");
                        return ok(json!({ "action": "drag", "x": px, "y": py }));
                    }
                    Err(e) => return err(e),
                }
            }
            match win_native::mouse_action(action, nx, ny, button, delta) {
                Ok((px, py)) => {
                    ctx.safety.record_cursor(px, py);
                    emit_highlight(app, px, py, action, "click");
                    ok(json!({ "action": action, "x": px, "y": py }))
                }
                Err(e) => err(e),
            }
        }

        "keyboard_action" => {
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("press_keys");
            if action == "type_text" {
                let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("");
                match win_native::type_unicode_text(text) {
                    Ok(_) => ok(json!({ "typed": text })),
                    Err(e) => err(e),
                }
            } else {
                let keys = args.get("keys").and_then(|v| v.as_str()).unwrap_or("");
                let kl = keys.trim().to_lowercase().replace(' ', "");
                let fg_is_browser = win_native::is_browser_window_title(&win_native::get_foreground_window_title());
                if fg_is_browser && (kl == "ctrl+shift+w" || kl == "alt+f4") {
                    return err("BỊ CHẶN: Không được gửi ctrl+shift+w / alt+f4 trên trình duyệt nhiều tab! Hãy dùng browser_tab_action(action='close_tab', target=...).".into());
                }
                match win_native::press_key_combo(keys) {
                    Ok(_) => ok(json!({ "keys": keys })),
                    Err(e) => err(e),
                }
            }
        }

        "remember_fact" => {
            let key = args.get("key").and_then(|v| v.as_str()).unwrap_or("");
            let value = args.get("value").and_then(|v| v.as_str()).unwrap_or("");
            let cat = args.get("category").and_then(|v| v.as_str()).unwrap_or("preference");
            match ctx.db.remember_fact(key, value, cat) {
                Ok(f) => ok(serde_json::to_value(f).unwrap_or(json!({}))),
                Err(e) => err(e),
            }
        }

        "recall_memory" => {
            let q = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
            match ctx.db.recall_memories(q) {
                Ok(list) => ok(json!({ "count": list.len(), "facts": list })),
                Err(e) => err(e),
            }
        }

        "save_routine" => {
            let rname = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let triggers: Vec<String> = args
                .get("triggers")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            let steps: Vec<crate::db::RoutineStep> = args
                .get("steps")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let def = crate::db::RoutineDef {
                id: String::new(),
                name: rname.to_string(),
                triggers,
                steps,
                reply_zh: "谨遵主命，已依例开启。".into(),
                reply_vi: format!("Đã thực thi thói quen \"{rname}\"."),
            };
            match ctx.db.save_routine(def) {
                Ok(saved) => ok(serde_json::to_value(saved).unwrap_or(json!({}))),
                Err(e) => err(e),
            }
        }

        "run_routine" => {
            let target = args.get("id_or_name").and_then(|v| v.as_str()).unwrap_or("");
            let routine = ctx.db.get_routine(target).ok().flatten();
            let Some(r) = routine else {
                return err(format!("Không tìm thấy thói quen '{target}'."));
            };
            let mut results = Vec::new();
            for step in &r.steps {
                let step_res = Box::pin(execute_tool_inner(
                    app,
                    ctx,
                    confirm_sensitive,
                    bypass_confirm,
                    &step.tool,
                    &step.args,
                ))
                .await;
                results.push(json!({ "tool": step.tool, "ok": step_res.ok }));
            }
            ok(json!({ "routine": r.name, "steps": results }))
        }

        "browser_navigate" => {
            let url = args.get("url").and_then(|v| v.as_str()).unwrap_or("");
            let new_tab = args.get("new_tab").and_then(|v| v.as_bool()).unwrap_or(false);
            match ensure_browser_ready(&ctx.ext, true).await {
                Ok(BrowserBackend::Extension) => match ctx
                    .ext
                    .call("navigate", json!({ "url": url, "newTab": new_tab }))
                    .await
                {
                    Ok(r) => ok(json!({ "via": "chrome_extension", "result": r })),
                    Err(e) => err(e),
                },
                Ok(BrowserBackend::Cdp) => match cdp_navigate(url, new_tab).await {
                    Ok(r) => ok(json!({ "via": "auto_cdp", "result": r })),
                    Err(e) => err(e),
                },
                Err(_) => match win_native::shell_open(url, "") {
                    Ok(_) => ok(json!({ "via": "shell_open", "url": url })),
                    Err(e) => err(e),
                },
            }
        }

        "browser_read_page" => {
            match ensure_browser_ready(&ctx.ext, true).await {
                Ok(BrowserBackend::Extension) => match ctx.ext.call("read_page", json!({})).await {
                    Ok(r) => ok(json!({ "via": "chrome_extension", "page": r })),
                    Err(e) => err(e),
                },
                Ok(BrowserBackend::Cdp) => match cdp_read_page().await {
                    Ok(v) => ok(json!({ "via": "auto_cdp", "page": v })),
                    Err(e) => err(e),
                },
                Err(e) => err(e),
            }
        }

        "browser_click" => {
            match ensure_browser_ready(&ctx.ext, true).await {
                Ok(BrowserBackend::Extension) => match ctx.ext.call("click", args.clone()).await {
                    Ok(r) => ok(json!({ "via": "chrome_extension", "result": r })),
                    Err(e) => err(e),
                },
                Ok(BrowserBackend::Cdp) => match cdp_click(args).await {
                    Ok(r) => ok(json!({ "via": "auto_cdp", "result": r })),
                    Err(e) => err(e),
                },
                Err(e) => err(e),
            }
        }

        "browser_type" => {
            match ensure_browser_ready(&ctx.ext, true).await {
                Ok(BrowserBackend::Extension) => match ctx.ext.call("type", args.clone()).await {
                    Ok(r) => ok(json!({ "via": "chrome_extension", "result": r })),
                    Err(e) => err(e),
                },
                Ok(BrowserBackend::Cdp) => match cdp_type(args).await {
                    Ok(r) => ok(json!({ "via": "auto_cdp", "result": r })),
                    Err(e) => err(e),
                },
                Err(e) => err(e),
            }
        }

        "run_code" => {
            let lang = args.get("language").and_then(|v| v.as_str()).unwrap_or("powershell");
            let code = args.get("code").and_then(|v| v.as_str()).unwrap_or("");
            let cwd = args.get("cwd").and_then(|v| v.as_str());
            let timeout = args.get("timeout_secs").and_then(|v| v.as_u64()).unwrap_or(25);
            match interpreter::classify_code(lang, code) {
                CommandTier::Blocked => err("Đoạn mã bị Phong Ấn An Toàn chặn vì chứa thao tác nguy hiểm/nhạy cảm.".into()),
                CommandTier::Confirm if confirm_sensitive && !bypass_confirm => {
                    let preview: String = code.trim().chars().take(80).collect();
                    request_voice_confirmation(
                        ctx,
                        "run_code",
                        args,
                        format!("Chạy mã {lang}: {preview}"),
                        format!("Chủ nhân có chắc chắn muốn chạy đoạn mã {lang} này không? Hãy nói 'Có' để xác nhận hoặc 'Không' để hủy."),
                        format!("主人确定要运行这段 {lang} 脚本吗？请说确定或取消。"),
                    )
                }
                _ => {
                    let l = lang.to_string();
                    let c = code.to_string();
                    let w = cwd.map(|s| s.to_string());
                    match tokio::task::spawn_blocking(move || interpreter::run_code(&l, &c, w.as_deref(), timeout))
                        .await
                        .map_err(|e| e.to_string())
                    {
                        Ok(Ok(r)) => ToolExecutionResult {
                            ok: r.ok,
                            data: Some(serde_json::to_value(&r).unwrap_or(json!({}))),
                            error: if r.ok { None } else { Some(r.stderr) },
                            screen_frame_base64: None,
                        },
                        Ok(Err(e)) => err(e),
                        Err(e) => err(e),
                    }
                }
            }
        }

        "file_ops" => {
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("list");
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let content = args.get("content").and_then(|v| v.as_str());
            let dest = args.get("destination").and_then(|v| v.as_str());
            if interpreter::is_protected_path(path) {
                return err("Đường dẫn thuộc vùng hệ thống/bảo mật được bảo vệ.".into());
            }
            if interpreter::file_ops_needs_confirm(action) && confirm_sensitive && !bypass_confirm {
                let summary = format!("{action} -> {path}{}", dest.map(|d| format!(" => {d}")).unwrap_or_default());
                return request_voice_confirmation(
                    ctx,
                    "file_ops",
                    args,
                    summary,
                    format!("Chủ nhân có chắc chắn muốn {action} tệp '{path}' không? Hãy nói 'Có' hoặc 'Không'."),
                    "主人确定要执行此文件操作吗？请说确定或取消。".to_string(),
                );
            }
            match interpreter::file_ops(action, path, content, dest) {
                Ok(v) => ok(v),
                Err(e) => err(e),
            }
        }

        "system_power" => {
            let action = args
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_lowercase();
            let delay_seconds = args
                .get("delay_seconds")
                .and_then(|v| v.as_u64())
                .map(|v| v.min(86_400) as u32);

            let always_confirm = matches!(
                action.as_str(),
                "shutdown" | "restart" | "hibernate" | "sign_out" | "logoff"
            );
            let need_confirm =
                !bypass_confirm && (always_confirm || (action == "sleep" && confirm_sensitive));

            if need_confirm {
                let delay = delay_seconds.unwrap_or(15);
                let (summary_vi, question_vi, question_zh) = match action.as_str() {
                    "shutdown" => (
                        format!("Tắt máy Windows sau {delay} giây"),
                        format!("Chủ nhân có chắc chắn muốn tắt máy sau {delay} giây không? Hãy nói 'Có' để xác nhận hoặc 'Không' để hủy."),
                        format!("主人确定要在{delay}秒后关闭电脑吗？请说确定或取消。"),
                    ),
                    "restart" => (
                        format!("Khởi động lại Windows sau {delay} giây"),
                        format!("Chủ nhân có chắc chắn muốn khởi động lại máy sau {delay} giây không? Hãy nói 'Có' để xác nhận hoặc 'Không' để hủy."),
                        format!("主人确定要在{delay}秒后重启电脑吗？请说确定或取消。"),
                    ),
                    "hibernate" => (
                        "Ngủ đông máy tính (Hibernate)".to_string(),
                        "Chủ nhân có chắc chắn muốn đưa máy vào chế độ ngủ đông không? Hãy nói 'Có' hoặc 'Không'.".to_string(),
                        "主人确定要让电脑进入休眠吗？请说确定或取消。".to_string(),
                    ),
                    "sleep" => (
                        "Đưa máy vào chế độ ngủ (Sleep)".to_string(),
                        "Chủ nhân có chắc chắn muốn cho máy ngủ không? Hãy nói 'Có' hoặc 'Không'.".to_string(),
                        "主人确定要让电脑睡眠吗？请说确定或取消。".to_string(),
                    ),
                    "sign_out" | "logoff" => (
                        "Đăng xuất tài khoản Windows".to_string(),
                        "Chủ nhân có chắc chắn muốn đăng xuất Windows không? Hãy nói 'Có' hoặc 'Không'.".to_string(),
                        "主人确定要注销当前账号吗？请说确定或取消。".to_string(),
                    ),
                    _ => (
                        format!("system_power({action})"),
                        "Chủ nhân có chắc chắn muốn thực hiện lệnh nguồn này không?".to_string(),
                        "主人确定要执行此电源操作吗？".to_string(),
                    ),
                };
                return request_voice_confirmation(
                    ctx,
                    "system_power",
                    args,
                    summary_vi,
                    question_vi,
                    question_zh,
                );
            }

            let act_owned = action.clone();
            match tokio::task::spawn_blocking(move || win_native::system_power(&act_owned, delay_seconds))
                .await
                .map_err(|e| e.to_string())
            {
                Ok(Ok(v)) => ok(v),
                Ok(Err(e)) => err(e),
                Err(e) => err(e),
            }
        }

        "run_safe_command" => {
            let cmd_str = args.get("command").and_then(|v| v.as_str()).unwrap_or("");
            match classify_command(cmd_str) {
                CommandTier::Blocked => err("Lệnh bị Phong Ấn An Toàn chặn vì rủi ro phá hủy hoặc nhạy cảm.".into()),
                CommandTier::Confirm if confirm_sensitive && !bypass_confirm => {
                    let preview: String = cmd_str.trim().chars().take(80).collect();
                    request_voice_confirmation(
                        ctx,
                        "run_safe_command",
                        args,
                        format!("Chạy lệnh PowerShell: {preview}"),
                        format!("Chủ nhân có chắc chắn muốn chạy lệnh \"{preview}\" không? Hãy nói 'Có' hoặc 'Không'."),
                        "主人确定要执行此 PowerShell 指令吗？请说确定或取消。".to_string(),
                    )
                }
                _ => {
                    let owned = cmd_str.to_string();
                    tokio::task::spawn_blocking(move || run_ps_command(&owned))
                        .await
                        .unwrap_or_else(|e| err(e.to_string()))
                }
            }
        }

        _ => err(format!("Công cụ không tồn tại: {name}")),
    }
}

fn run_ps_command(cmd_str: &str) -> ToolExecutionResult {
    #[cfg(windows)]
    {
        let script = format!("$ProgressPreference='SilentlyContinue'; {cmd_str}");
        let mut c = Command::new("powershell.exe");
        c.args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script]);
        c.creation_flags(0x0800_0000);
        match c.output() {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                ToolExecutionResult {
                    ok: out.status.success(),
                    data: Some(json!({
                        "stdout": stdout.chars().take(2500).collect::<String>(),
                        "stderr": stderr.chars().take(600).collect::<String>(),
                        "exitCode": out.status.code()
                    })),
                    error: if out.status.success() { None } else { Some(stderr) },
                    screen_frame_base64: None,
                }
            }
            Err(e) => ToolExecutionResult {
                ok: false,
                data: None,
                error: Some(e.to_string()),
                screen_frame_base64: None,
            },
        }
    }
    #[cfg(not(windows))]
    {
        let _ = cmd_str;
        ToolExecutionResult {
            ok: false,
            data: None,
            error: Some("Windows only".into()),
            screen_frame_base64: None,
        }
    }
}
