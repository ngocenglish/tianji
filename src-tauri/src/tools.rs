use crate::db::Database;
use crate::ext_bridge::{
    cdp_click, cdp_list_tabs, cdp_navigate, cdp_read_page, cdp_type, cdp_youtube_control,
    ensure_browser_ready, BrowserBackend, ExtensionBridge,
};
use crate::interpreter;
use crate::safety::{classify_command, CommandTier, SafetyController};
use crate::win_native::{self, MarkedElement};
use crate::youtube;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;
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

pub struct ToolContext {
    pub db: Arc<Database>,
    pub safety: Arc<SafetyController>,
    pub ext: Arc<ExtensionBridge>,
    pub last_elements: Mutex<Vec<MarkedElement>>,
}

pub fn all_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "get_system_info",
            "description": "Lấy thông tin hệ thống Windows (CPU, RAM, uptime, độ phân giải màn hình, cửa sổ đang mở).",
            "parameters": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "open_application",
            "description": "Mở ứng dụng hoặc game đã cài trên Windows (Chrome, Edge, VS Code, Notepad, League of Legends, Spotify, Discord, Zalo, Explorer, Settings...).",
            "parameters": {
                "type": "object",
                "properties": {
                    "app_name": { "type": "string", "description": "Tên ứng dụng hoặc game" },
                    "args": { "type": "string", "description": "Tham số tùy chọn" }
                },
                "required": ["app_name"]
            }
        }),
        json!({
            "name": "open_url",
            "description": "Mở một đường dẫn URL bằng trình duyệt mặc định.",
            "parameters": {
                "type": "object",
                "properties": { "url": { "type": "string" } },
                "required": ["url"]
            }
        }),
        json!({
            "name": "play_youtube",
            "description": "Tìm và PHÁT TRỰC TIẾP video/bài hát trên YouTube (không dừng ở trang tìm kiếm).",
            "parameters": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Tên bài hát / ca sĩ / video" },
                    "index": { "type": "number", "description": "Vị trí kết quả (mặc định 1)" }
                },
                "required": ["query"]
            }
        }),
        json!({
            "name": "media_control",
            "description": "Điều khiển phát nhạc / YouTube: next_track (bài tiếp theo), prev_track (bài trước), play_pause (tạm dừng/phát tiếp), mute_video (tắt tiếng), seek_forward (tua tới), seek_backward (tua lùi), fullscreen (toàn màn hình).",
            "parameters": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["play_pause", "next_track", "prev_track", "mute_video", "seek_forward", "seek_backward", "fullscreen", "volume_up", "volume_down"]
                    }
                },
                "required": ["action"]
            }
        }),
        json!({
            "name": "browser_tab_action",
            "description": "Điều khiển tab trình duyệt Edge/Chrome thật (KHÔNG đóng cả cửa sổ!): close_tab (kèm target='YouTube' để đóng ĐÚNG 1 tab), switch_tab (kèm target), list_tabs, new_tab, next_tab, prev_tab, reload, back, forward, scroll_down, scroll_up.",
            "parameters": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["new_tab", "close_tab", "switch_tab", "next_tab", "prev_tab", "reload", "back", "forward", "scroll_down", "scroll_up", "list_tabs"]
                    },
                    "target": { "type": "string", "description": "Từ khóa tên tab khi close_tab hoặc switch_tab (VD: 'YouTube', 'Google')" }
                },
                "required": ["action"]
            }
        }),
        json!({
            "name": "manage_window",
            "description": "Quản lý cửa sổ Windows (list, focus, minimize, maximize, restore, close, snap_left, snap_right). LƯU Ý: KHÔNG dùng manage_window(close) để đóng tab trình duyệt — hãy dùng browser_tab_action(close_tab)!",
            "parameters": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["list", "focus", "minimize", "maximize", "restore", "close", "snap_left", "snap_right"] },
                    "target": { "type": "string", "description": "Từ khóa tiêu đề cửa sổ" },
                    "force_close_window": { "type": "boolean", "description": "Chỉ đặt true khi chủ nhân thực sự muốn THOÁT TOÀN BỘ trình duyệt nhiều tab" }
                },
                "required": ["action"]
            }
        }),
        json!({
            "name": "set_volume",
            "description": "Chỉnh âm lượng hệ thống Windows (up, down, mute, set).",
            "parameters": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["up", "down", "mute", "set"] },
                    "steps": { "type": "number", "description": "Số nấc (mặc định 3)" },
                    "level": { "type": "number", "description": "Mức phần trăm 0..100 khi action=set" }
                },
                "required": ["action"]
            }
        }),
        json!({
            "name": "clipboard_tool",
            "description": "Đọc hoặc ghi văn bản vào clipboard Windows.",
            "parameters": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["read", "write"] },
                    "text": { "type": "string" }
                },
                "required": ["action"]
            }
        }),
        json!({
            "name": "search_files",
            "description": "Tìm tệp tin theo tên trong Desktop, Documents, Downloads hoặc thư mục chỉ định.",
            "parameters": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "root": { "type": "string" }
                },
                "required": ["query"]
            }
        }),
        json!({
            "name": "capture_screen_context",
            "description": "Chụp ảnh màn hình kèm đánh số Set-of-Mark ([1], [2]...) các nút/ô nhập liệu để điều khiển GUI.",
            "parameters": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "click_element",
            "description": "Bấm vào phần tử Set-of-Mark theo ID từ lần capture_screen_context gần nhất.",
            "parameters": {
                "type": "object",
                "properties": {
                    "id": { "type": "number" },
                    "double_click": { "type": "boolean" }
                },
                "required": ["id"]
            }
        }),
        json!({
            "name": "type_into_element",
            "description": "Gõ văn bản (hỗ trợ đầy đủ tiếng Việt/Trung) vào phần tử Set-of-Mark theo ID hoặc vị trí con trỏ hiện tại.",
            "parameters": {
                "type": "object",
                "properties": {
                    "id": { "type": "number" },
                    "text": { "type": "string" },
                    "press_enter": { "type": "boolean" }
                },
                "required": ["text"]
            }
        }),
        json!({
            "name": "highlight_screen_region",
            "description": "Vẽ linh trận 3D Thủy Mặc đánh dấu một vị trí trên màn hình (tọa độ chuẩn hóa 0..1000).",
            "parameters": {
                "type": "object",
                "properties": {
                    "x": { "type": "number" },
                    "y": { "type": "number" },
                    "label": { "type": "string" },
                    "style": { "type": "string", "enum": ["point", "region", "click", "warn"] }
                },
                "required": ["x", "y", "label"]
            }
        }),
        json!({
            "name": "mouse_action",
            "description": "Di chuyển/bấm/cuộn chuột ở tọa độ chuẩn hóa 0..1000.",
            "parameters": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["move", "click", "double_click", "right_click", "scroll"] },
                    "x": { "type": "number" },
                    "y": { "type": "number" },
                    "button": { "type": "string", "enum": ["left", "right", "middle"] },
                    "delta": { "type": "number" }
                },
                "required": ["action"]
            }
        }),
        json!({
            "name": "keyboard_action",
            "description": "Gõ văn bản hoặc nhấn tổ hợp phím (ctrl+c, ctrl+v, alt+tab, win+d, enter, shift+n...).",
            "parameters": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["type_text", "press_keys"] },
                    "text": { "type": "string" },
                    "keys": { "type": "string" }
                },
                "required": ["action"]
            }
        }),
        json!({
            "name": "remember_fact",
            "description": "Ghi nhớ lâu dài sở thích hoặc thông tin về chủ nhân vào SQLite.",
            "parameters": {
                "type": "object",
                "properties": {
                    "key": { "type": "string" },
                    "value": { "type": "string" },
                    "category": { "type": "string" }
                },
                "required": ["key", "value"]
            }
        }),
        json!({
            "name": "recall_memory",
            "description": "Tra cứu ký ức dài hạn đã lưu trong SQLite.",
            "parameters": {
                "type": "object",
                "properties": { "query": { "type": "string" } }
            }
        }),
        json!({
            "name": "save_routine",
            "description": "Lưu chuỗi hành động (macro/thói quen) mới vào SQLite.",
            "parameters": {
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "triggers": { "type": "array", "items": { "type": "string" } },
                    "steps": { "type": "array", "items": { "type": "object" } }
                },
                "required": ["name", "triggers", "steps"]
            }
        }),
        json!({
            "name": "run_routine",
            "description": "Thực thi một thói quen/macro đã lưu (work_mode, relax_mode, clean_desktop...).",
            "parameters": {
                "type": "object",
                "properties": { "id_or_name": { "type": "string" } },
                "required": ["id_or_name"]
            }
        }),
        json!({
            "name": "browser_navigate",
            "description": "Điều hướng URL trực tiếp trong Chrome/Edge thật (qua Extension MV3 hoặc CDP).",
            "parameters": {
                "type": "object",
                "properties": {
                    "url": { "type": "string" },
                    "new_tab": { "type": "boolean" }
                },
                "required": ["url"]
            }
        }),
        json!({
            "name": "browser_read_page",
            "description": "Đọc DOM trang web đang mở trong Chrome/Edge thật và gắn nhãn [data-tj-id] 1..50.",
            "parameters": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "browser_click",
            "description": "Bấm phần tử DOM trong Chrome/Edge thật theo id (từ browser_read_page), selector CSS hoặc văn bản.",
            "parameters": {
                "type": "object",
                "properties": {
                    "id": { "type": "number" },
                    "selector": { "type": "string" },
                    "text": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "browser_type",
            "description": "Điền văn bản (tương thích React/Vue/YouTube) vào ô nhập liệu DOM trong Chrome/Edge thật.",
            "parameters": {
                "type": "object",
                "properties": {
                    "id": { "type": "number" },
                    "selector": { "type": "string" },
                    "text": { "type": "string" },
                    "submit": { "type": "boolean" }
                },
                "required": ["text"]
            }
        }),
        json!({
            "name": "run_safe_command",
            "description": "Chạy lệnh PowerShell an toàn (các lệnh nguy hiểm bị chặn; lệnh thay đổi hệ thống sẽ hiện Ấn Thẩm Duyệt).",
            "parameters": {
                "type": "object",
                "properties": { "command": { "type": "string" } },
                "required": ["command"]
            }
        }),
        json!({
            "name": "run_code",
            "description": "Tự động hóa mọi thứ trên máy tính bằng script (Open Interpreter style): viết & chạy mã PowerShell, Node.js, Python hoặc CMD (xử lý file/Excel/CSV/JSON, quét dữ liệu, thống kê, tự động hóa tác vụ Windows phức tạp).",
            "parameters": {
                "type": "object",
                "properties": {
                    "language": { "type": "string", "enum": ["powershell", "node", "python", "cmd"] },
                    "code": { "type": "string", "description": "Mã nguồn đầy đủ cần chạy" },
                    "cwd": { "type": "string", "description": "Thư mục làm việc tùy chọn" },
                    "timeout_secs": { "type": "number", "description": "Thời gian chờ tối đa (3..60, mặc định 25)" }
                },
                "required": ["language", "code"]
            }
        }),
        json!({
            "name": "file_ops",
            "description": "Thao tác tệp và thư mục trực tiếp trên Windows (read, write, append, list, mkdir, move, delete). Đường dẫn hệ thống/mật khẩu bị bảo vệ.",
            "parameters": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["read", "write", "append", "list", "mkdir", "move", "delete"] },
                    "path": { "type": "string" },
                    "content": { "type": "string" },
                    "destination": { "type": "string" }
                },
                "required": ["action", "path"]
            }
        }),
    ]
}

pub fn is_compact_model(model: &str) -> bool {
    let m = model.trim().to_lowercase();
    if m.is_empty() {
        return false;
    }
    const PATTERNS: &[&str] = &[
        ":0.5b", ":1b", ":1.5b", ":2b", ":3b", ":4b", "-0.5b", "-1b", "-1.5b", "-2b", "-3b", "-4b",
        "tiny", "nano", "phi3", "phi-3", "gemma:2b", "gemma2:2b", "smollm", "qwen2.5:0.5b",
        "qwen2.5:1.5b", "qwen2.5:3b", "llama3.2:1b", "llama3.2:3b",
    ];
    PATTERNS.iter().any(|p| m.contains(p))
}

pub fn core_tool_definitions() -> Vec<Value> {
    const CORE: &[&str] = &[
        "open_application",
        "open_url",
        "play_youtube",
        "media_control",
        "browser_tab_action",
        "manage_window",
        "set_volume",
        "run_code",
        "file_ops",
        "search_files",
        "capture_screen_context",
        "remember_fact",
    ];
    all_tool_definitions()
        .into_iter()
        .filter(|t| {
            t.get("name")
                .and_then(|n| n.as_str())
                .map(|n| CORE.contains(&n))
                .unwrap_or(false)
        })
        .collect()
}

pub fn tool_definitions_for_model(model: &str) -> Vec<Value> {
    if is_compact_model(model) {
        core_tool_definitions()
    } else {
        all_tool_definitions()
    }
}

pub fn to_openai_tools_for_model(model: &str) -> Vec<Value> {
    tool_definitions_for_model(model)
        .into_iter()
        .map(|t| {
            json!({
                "type": "function",
                "function": {
                    "name": t["name"],
                    "description": t["description"],
                    "parameters": t["parameters"]
                }
            })
        })
        .collect()
}

#[allow(dead_code)]
pub fn to_openai_tools() -> Vec<Value> {
    to_openai_tools_for_model("")
}

pub fn to_anthropic_tools(model: &str) -> Vec<Value> {
    tool_definitions_for_model(model)
        .into_iter()
        .map(|t| {
            json!({
                "name": t["name"],
                "description": t["description"],
                "input_schema": t["parameters"]
            })
        })
        .collect()
}

pub fn format_prompt_tools_guide(model: &str) -> String {
    let mut lines = Vec::new();
    for t in tool_definitions_for_model(model) {
        let name = t.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let desc = t.get("description").and_then(|v| v.as_str()).unwrap_or("");
        let params = t
            .get("parameters")
            .and_then(|p| p.get("properties"))
            .and_then(|p| p.as_object())
            .map(|o| o.keys().cloned().collect::<Vec<_>>().join(", "))
            .unwrap_or_default();
        lines.push(format!("- {name}({params}): {desc}"));
    }
    format!(
        "\n\n[UNIVERSAL TOOL CALLING MODE]\n\
        Khi cần điều khiển máy tính, hãy xuất ĐÚNG ĐỊNH DẠNG sau (có thể nhiều khối):\n\
        <tool_call>{{\"name\":\"ten_cong_cu\",\"arguments\":{{...}}}}</tool_call>\n\
        KHÔNG giải thích trước khi gọi công cụ. Sau khi nhận [TOOL RESULT], mới trả lời chủ nhân.\n\
        Danh sách công cụ:\n{}",
        lines.join("\n")
    )
}

pub fn is_known_tool_name(name: &str) -> bool {
    all_tool_definitions()
        .iter()
        .any(|t| t.get("name").and_then(|v| v.as_str()) == Some(name))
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
    if let Err(e) = ctx.safety.assert_active() {
        return ToolExecutionResult {
            ok: false,
            data: None,
            error: Some(e),
            screen_frame_base64: None,
        };
    }

    let _ = app.emit("agent:progress", format!("Đang thi pháp: {name}..."));
    let res = execute_tool_inner(app, ctx, confirm_sensitive, name, args).await;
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

async fn execute_tool_inner(
    app: &AppHandle,
    ctx: &Arc<ToolContext>,
    confirm_sensitive: bool,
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
            let app_name = args.get("app_name").and_then(|v| v.as_str()).unwrap_or("");
            let a = args.get("args").and_then(|v| v.as_str()).unwrap_or("");
            match win_native::open_application(app_name, a) {
                Ok(msg) => ok(json!({ "message": msg })),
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
            if ctx.ext.is_connected() && action != "switch_tab" {
                let rpc = if action == "list_tabs" {
                    ctx.ext.call("list_tabs", json!({})).await
                } else {
                    ctx.ext.call("tab_action", json!({ "action": action, "target": target })).await
                };
                if let Ok(res) = rpc {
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

        "capture_screen_context" => {
            let cap = tokio::task::spawn_blocking(|| win_native::capture_screen_context(true))
                .await
                .map_err(|e| e.to_string());
            match cap {
                Ok(Ok(res)) => {
                    if let Ok(mut g) = ctx.last_elements.lock() {
                        *g = res.elements.clone();
                    }
                    let table = win_native::format_elements_table(&res.elements);
                    ToolExecutionResult {
                        ok: true,
                        data: Some(json!({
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
            let id = args.get("id").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let dbl = args.get("double_click").and_then(|v| v.as_bool()).unwrap_or(false);
            let el = ctx
                .last_elements
                .lock()
                .ok()
                .and_then(|g| g.iter().find(|e| e.id == id).cloned());
            let Some(target) = el else {
                return err(format!("Không tìm thấy phần tử [{id}]. Hãy gọi capture_screen_context trước."));
            };
            let (cx, cy) = win_native::get_cursor_pos();
            if ctx.safety.check_hijack(cx, cy) {
                return err("Chủ nhân đã giành lại chuột — đã phong ấn an toàn.".into());
            }
            emit_highlight(app, target.screen_x, target.screen_y, &format!("[{}] {}", target.id, target.name), "click");
            let act = if dbl { "double_click" } else { "click" };
            match win_native::mouse_action_screen_px(act, target.screen_x, target.screen_y, "left", 0) {
                Ok((px, py)) => {
                    ctx.safety.record_cursor(px, py);
                    ok(json!({ "clicked": target.id, "name": target.name, "x": px, "y": py }))
                }
                Err(e) => err(e),
            }
        }

        "type_into_element" => {
            let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("");
            let enter = args.get("press_enter").and_then(|v| v.as_bool()).unwrap_or(false);
            if let Some(id) = args.get("id").and_then(|v| v.as_u64()) {
                let el = ctx
                    .last_elements
                    .lock()
                    .ok()
                    .and_then(|g| g.iter().find(|e| e.id == id as usize).cloned());
                if let Some(target) = el {
                    emit_highlight(app, target.screen_x, target.screen_y, &format!("[{}]", target.id), "click");
                    let _ = win_native::mouse_action_screen_px("click", target.screen_x, target.screen_y, "left", 0);
                    ctx.safety.record_cursor(target.screen_x, target.screen_y);
                    tokio::time::sleep(Duration::from_millis(80)).await;
                }
            }
            if let Err(e) = win_native::type_unicode_text(text) {
                return err(e);
            }
            if enter {
                let _ = win_native::press_key_combo("enter");
            }
            ok(json!({ "typed": text, "enter": enter }))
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
                let step_res = Box::pin(execute_tool_inner(app, ctx, confirm_sensitive, &step.tool, &step.args)).await;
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
                CommandTier::Confirm if confirm_sensitive => {
                    let (req, rx) = ctx.safety.create_confirm_request(
                        &format!("Ấn Thẩm Duyệt ({lang})"),
                        "Thiên Cơ xin phép chủ nhân trước khi thực thi đoạn mã tự động hóa này:",
                        code,
                    );
                    let _ = app.emit("overlay:confirm-request", &req);
                    let approved = tokio::time::timeout(Duration::from_secs(60), rx)
                        .await
                        .ok()
                        .and_then(|r| r.ok())
                        .unwrap_or(false);
                    if !approved {
                        return err("Chủ nhân đã từ chối hoặc hết hạn thẩm duyệt.".into());
                    }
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
            if interpreter::file_ops_needs_confirm(action) && confirm_sensitive {
                let summary = format!("{action} -> {path}{}", dest.map(|d| format!(" => {d}")).unwrap_or_default());
                let (req, rx) = ctx.safety.create_confirm_request(
                    "Ấn Thẩm Duyệt (Tệp tin)",
                    "Thiên Cơ xin phép chủ nhân thực hiện thao tác tệp tin này:",
                    &summary,
                );
                let _ = app.emit("overlay:confirm-request", &req);
                let approved = tokio::time::timeout(Duration::from_secs(60), rx)
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .unwrap_or(false);
                if !approved {
                    return err("Chủ nhân đã từ chối thao tác tệp tin.".into());
                }
            }
            match interpreter::file_ops(action, path, content, dest) {
                Ok(v) => ok(v),
                Err(e) => err(e),
            }
        }

        "run_safe_command" => {
            let cmd_str = args.get("command").and_then(|v| v.as_str()).unwrap_or("");
            match classify_command(cmd_str) {
                CommandTier::Blocked => err("Lệnh bị Phong Ấn An Toàn chặn vì rủi ro phá hủy hoặc nhạy cảm.".into()),
                CommandTier::Confirm if confirm_sensitive => {
                    let (req, rx) = ctx.safety.create_confirm_request(
                        "Ấn Thẩm Duyệt",
                        "Thiên Cơ xin phép chủ nhân trước khi thi triển lệnh PowerShell này:",
                        cmd_str,
                    );
                    let _ = app.emit("overlay:confirm-request", &req);
                    let approved = tokio::time::timeout(Duration::from_secs(60), rx)
                        .await
                        .ok()
                        .and_then(|r| r.ok())
                        .unwrap_or(false);
                    if !approved {
                        return err("Chủ nhân đã từ chối hoặc hết hạn thẩm duyệt.".into());
                    }
                    run_ps_command(cmd_str)
                }
                _ => run_ps_command(cmd_str),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compact_model_pruning_and_anthropic_schema() {
        assert!(is_compact_model("qwen2.5:3b"));
        assert!(is_compact_model("llama3.2:1b"));
        assert!(is_compact_model("gemma2:2b"));
        assert!(is_compact_model("phi3:mini"));
        assert!(!is_compact_model("qwen3.8-27b-instruct"));
        assert!(!is_compact_model("gpt-4o"));
        assert!(!is_compact_model("claude-sonnet-4-5"));

        assert_eq!(core_tool_definitions().len(), 12);
        assert_eq!(tool_definitions_for_model("qwen2.5:3b").len(), 12);
        assert!(tool_definitions_for_model("gpt-4o").len() >= 20);

        let a_tools = to_anthropic_tools("claude-sonnet-4-5");
        assert!(!a_tools.is_empty());
        assert!(a_tools[0].get("input_schema").is_some());
        assert!(a_tools[0].get("parameters").is_none());
        assert!(is_known_tool_name("play_youtube"));
        assert!(!is_known_tool_name("not_a_real_tool"));
    }
}
