use serde_json::{json, Value};

pub fn all_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "get_system_info",
            "description": "Lấy thông tin hệ thống Windows (CPU, RAM, uptime, độ phân giải màn hình, cửa sổ đang mở).",
            "parameters": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "system_power",
            "description": "Điều khiển nguồn & phiên làm việc Windows: lock (khóa màn hình), sleep (ngủ), hibernate (ngủ đông), shutdown (tắt máy, có thể hẹn delay_seconds), restart (khởi động lại), sign_out (đăng xuất), cancel_shutdown (hủy hẹn giờ tắt máy). Các lệnh tắt/khởi động lại luôn yêu cầu Ấn Thẩm Duyệt xác nhận.",
            "parameters": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["lock", "sleep", "hibernate", "shutdown", "restart", "sign_out", "cancel_shutdown"]
                    },
                    "delay_seconds": {
                        "type": "number",
                        "description": "Số giây chờ trước khi tắt/khởi động lại (0..86400, mặc định 15)"
                    }
                },
                "required": ["action"]
            }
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
            "name": "desktop_snapshot",
            "description": "Đọc cây giao diện Windows UIA (không chụp ảnh, tiết kiệm token, độ trễ ~20ms) theo phong cách Vercel agent-desktop. Trả về snapshotId và các phần tử có ref_id (@s1:e4) + actions (invoke/set_value/toggle).",
            "parameters": {
                "type": "object",
                "properties": {
                    "target_window": { "type": "string", "description": "Từ khóa cửa sổ cần quét (bỏ trống = cửa sổ đang mở hiện tại)" }
                }
            }
        }),
        json!({
            "name": "capture_screen_context",
            "description": "Chụp ảnh màn hình kèm đánh số Set-of-Mark ([1], [2]...) các nút/ô nhập liệu để điều khiển GUI. Có thể truyền target_window để focus trước cửa sổ cần thao tác.",
            "parameters": {
                "type": "object",
                "properties": {
                    "target_window": { "type": "string", "description": "Từ khóa cửa sổ cần đưa lên trước rồi mới chụp & quét UIA (tùy chọn)" }
                }
            }
        }),
        json!({
            "name": "click_element",
            "description": "Bấm phần tử UIA theo ref_id (VD '@s1:e4') hoặc id. Mặc định thực thi nền qua UIA Pattern (không cướp chuột); đặt headed=true nếu cần bấm chuột vật lý.",
            "parameters": {
                "type": "object",
                "properties": {
                    "ref_id": { "type": "string", "description": "Mã định danh từ snapshot gần nhất (VD '@s1:e4')" },
                    "id": { "type": "number", "description": "Số thứ tự phần tử (nếu không truyền ref_id)" },
                    "double_click": { "type": "boolean" },
                    "button": { "type": "string", "enum": ["left", "right"] },
                    "headed": { "type": "boolean", "description": "true để buộc di chuyển & bấm chuột vật lý" }
                }
            }
        }),
        json!({
            "name": "type_into_element",
            "description": "Gõ văn bản (hỗ trợ đầy đủ tiếng Việt/Trung) vào phần tử UIA theo ref_id/id hoặc vị trí con trỏ hiện tại. Ưu tiên set_value nền khi không cần nhấn Enter.",
            "parameters": {
                "type": "object",
                "properties": {
                    "ref_id": { "type": "string", "description": "Mã định danh từ snapshot gần nhất (VD '@s1:e4')" },
                    "id": { "type": "number" },
                    "text": { "type": "string" },
                    "press_enter": { "type": "boolean" },
                    "clear_first": { "type": "boolean", "description": "Xóa sạch nội dung ô nhập (Ctrl+A + Backspace) trước khi gõ" },
                    "headed": { "type": "boolean" }
                },
                "required": ["text"]
            }
        }),
        json!({
            "name": "visual_click",
            "description": "Dùng Cloud Visual Grounder (UI-TARS-1.5 / Qwen-VL / Gemini) để định vị chính xác và bấm vào nút/icon/canvas/game mà cây UIA không nhìn thấy.",
            "parameters": {
                "type": "object",
                "properties": {
                    "target_description": { "type": "string", "description": "Mô tả rõ ràng nút/biểu tượng cần bấm (màu sắc, chữ, vị trí trên màn hình)" },
                    "target_window": { "type": "string" },
                    "double_click": { "type": "boolean" },
                    "button": { "type": "string", "enum": ["left", "right"] }
                },
                "required": ["target_description"]
            }
        }),
        json!({
            "name": "visual_type",
            "description": "Dùng Cloud Visual Grounder để tìm ô nhập liệu trên app đồ họa/canvas, bấm vào đó và gõ văn bản.",
            "parameters": {
                "type": "object",
                "properties": {
                    "target_description": { "type": "string", "description": "Mô tả ô nhập liệu cần gõ vào" },
                    "text": { "type": "string" },
                    "target_window": { "type": "string" },
                    "press_enter": { "type": "boolean" },
                    "clear_first": { "type": "boolean" }
                },
                "required": ["target_description", "text"]
            }
        }),
        json!({
            "name": "wait_ms",
            "description": "Chờ cửa sổ hoặc trang web phản hồi xong rồi mới bước tiếp (100..5000 ms).",
            "parameters": {
                "type": "object",
                "properties": {
                    "duration_ms": { "type": "number", "description": "Số milli-giây chờ (100..5000, mặc định 500)" }
                }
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
            "description": "Di chuyển/bấm/kéo-thả/cuộn chuột ở tọa độ chuẩn hóa 0..1000.",
            "parameters": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["move", "click", "double_click", "right_click", "drag", "scroll"] },
                    "x": { "type": "number" },
                    "y": { "type": "number" },
                    "to_x": { "type": "number", "description": "Tọa độ X đích (0..1000) khi action=drag" },
                    "to_y": { "type": "number", "description": "Tọa độ Y đích (0..1000) khi action=drag" },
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
        "browser_navigate",
        "browser_read_page",
        "browser_click",
        "browser_type",
        "manage_window",
        "set_volume",
        "clipboard_tool",
        "run_code",
        "file_ops",
        "search_files",
        "desktop_snapshot",
        "capture_screen_context",
        "click_element",
        "type_into_element",
        "visual_click",
        "visual_type",
        "mouse_action",
        "keyboard_action",
        "wait_ms",
        "system_power",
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

        assert_eq!(core_tool_definitions().len(), 26);
        assert_eq!(tool_definitions_for_model("qwen2.5:3b").len(), 26);
        assert!(tool_definitions_for_model("gpt-4o").len() >= 29);

        let a_tools = to_anthropic_tools("claude-sonnet-4-5");
        assert!(!a_tools.is_empty());
        assert!(a_tools[0].get("input_schema").is_some());
        assert!(a_tools[0].get("parameters").is_none());
        assert!(is_known_tool_name("play_youtube"));
        assert!(!is_known_tool_name("not_a_real_tool"));
    }
}
