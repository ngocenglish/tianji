use crate::config::StoredConfig;
use crate::db::normalize_vn;
use crate::tools::is_known_tool_name;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

static THINK_RX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?is)<think>[\s\S]*?</think>").unwrap());
static TOOL_CALL_TAG_RX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?is)<tool_call>\s*([\s\S]*?)\s*</tool_call>").unwrap());
static TOOL_CALL_FENCE_RX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?is)```(?:tool|tool_call|json)\s*(\{[\s\S]*?\})\s*```").unwrap());
static EMOTION_RX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)^\s*\[emotion:\s*([a-z]+)\s*\]\s*").unwrap());
static ACTION_RX: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"\b(mo|bat|chay|khoi dong|khoi dong lai|play|open|launch|start|tim|kiem|search|phat|nghe|xem|nhac|bai hat|youtube|next|chuyen bai|bai tiep|bai sau|bai truoc|prev|tam dung|dung lai|pause|resume|phat tiep|tua|seek|toan man hinh|fullscreen|am luong|volume|mute|tat tieng|bat tieng|tat may|shutdown|restart|khoa man hinh|khoa may|ngu dong|cho may ngu|sleep|hibernate|dang xuat|huy tat may|chup man hinh|nhin man hinh|screenshot|bam|click|nhan|go|nhap|type|cuon|scroll|tab|dong tab|mo tab|tai lai|reload|quay lai|tien toi|cua so|thu nho|phong to|dong lai|close|minimize|maximize|clipboard|copy|dan|paste|tim file|ghi nho|nho giup|thoi quen|routine|che do|viet code|chay script|tao file|doc file|xoa file|sua file|ghi file|don thu muc|sap xep|vao web|truy cap|kiem tra|tai ve|thong ke|chuyen doi|thu muc)\b",
    )
    .unwrap()
});

pub fn extract_emotion_tag(raw: &str) -> (Option<String>, String) {
    if let Some(cap) = EMOTION_RX.captures(raw) {
        let em = cap.get(1).map(|m| m.as_str().to_lowercase());
        let rest = EMOTION_RX.replace(raw, "").to_string();
        return (em, rest);
    }
    (None, raw.to_string())
}

pub fn strip_thinking_tags(raw: &str) -> String {
    THINK_RX.replace_all(raw, "").trim().to_string()
}

pub fn has_cjk(s: &str) -> bool {
    s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
}

pub fn split_zh_and_vi(raw: &str) -> (String, Option<String>) {
    let cleaned = strip_thinking_tags(raw);
    if let Some(idx) = cleaned.find("||VI||") {
        let zh = cleaned[..idx].trim().to_string();
        let vi = cleaned[idx + 6..].trim().to_string();
        return (zh, if vi.is_empty() { None } else { Some(vi) });
    }
    if let Some(idx) = cleaned.find("||") {
        let left = cleaned[..idx].trim().to_string();
        let right = cleaned[idx + 2..].trim().to_string();
        if has_cjk(&left) && !right.is_empty() {
            return (left, Some(right));
        }
    }
    (cleaned, None)
}

pub fn requires_tool_action(user_text: &str) -> bool {
    if user_text.matches('-').count() >= 2 {
        return false;
    }
    let norm = normalize_vn(user_text);
    if norm.is_empty() {
        return false;
    }
    if matches!(
        norm.trim(),
        "tam biet" | "cam on" | "cam on nhe" | "xin chao" | "chao" | "ok" | "duoc roi" | "thoi nhe"
    ) {
        return false;
    }
    ACTION_RX.is_match(&norm)
}

pub fn is_reasoning_model(model: &str) -> bool {
    let m = model.trim().to_lowercase();
    m == "o1"
        || m.starts_with("o1-")
        || m == "o3"
        || m.starts_with("o3-")
        || m.starts_with("o4-")
        || m.contains("deepseek-reasoner")
        || m.contains("deepseek-r1")
        || m.contains("qwq")
}

/// Universal prompt-based tool call extractor for models lacking native `tools` support.
/// Extracts `<tool_call>{...}</tool_call>` and fenced ```tool / ```json tool blocks.
pub fn parse_prompt_tool_calls(text: &str) -> (String, Vec<(String, Value)>) {
    let mut calls = Vec::new();
    let mut remaining = text.to_string();

    let extract_obj = |raw: &str| -> Option<(String, Value)> {
        let trimmed = raw.trim();
        let val: Value = serde_json::from_str(trimmed).ok()?;
        let name = val.get("name").and_then(|v| v.as_str())?.trim().to_string();
        if !is_known_tool_name(&name) {
            return None;
        }
        let args = val
            .get("arguments")
            .or_else(|| val.get("args"))
            .or_else(|| val.get("parameters"))
            .cloned()
            .unwrap_or_else(|| json!({}));
        Some((name, args))
    };

    remaining = TOOL_CALL_TAG_RX
        .replace_all(&remaining, |caps: &regex::Captures| {
            if let Some(parsed) = caps.get(1).and_then(|m| extract_obj(m.as_str())) {
                calls.push(parsed);
                String::new()
            } else {
                caps.get(0).map(|m| m.as_str().to_string()).unwrap_or_default()
            }
        })
        .to_string();

    remaining = TOOL_CALL_FENCE_RX
        .replace_all(&remaining, |caps: &regex::Captures| {
            if let Some(parsed) = caps.get(1).and_then(|m| extract_obj(m.as_str())) {
                calls.push(parsed);
                String::new()
            } else {
                caps.get(0).map(|m| m.as_str().to_string()).unwrap_or_default()
            }
        })
        .to_string();

    (remaining.trim().to_string(), calls)
}

pub fn should_use_vision(user_text: &str, include_screen: bool, skydive_mode: &str) -> bool {
    if skydive_mode == "off" {
        return false;
    }
    if include_screen {
        return true;
    }
    let norm = normalize_vn(user_text);
    [
        "man hinh",
        "nhin",
        "xem gi",
        "dang mo gi",
        "bam vao",
        "click vao",
        "nhan vao",
        "chon ",
        "dien ",
        "dang nhap",
        "nut ",
        "o tim kiem",
        "dien vao",
        "tren man hinh",
        "tren trang",
        "cua so nay",
        "bieu tuong",
        "menu",
        "icon",
        "screenshot",
    ]
    .iter()
    .any(|kw| norm.contains(kw))
}

pub fn should_include_clipboard(user_text: &str) -> bool {
    let norm = normalize_vn(user_text);
    [
        "clipboard",
        "vua copy",
        "moi copy",
        "sao chep",
        "doan nay",
        "doan vua",
        "dich doan",
        "tom tat doan",
    ]
    .iter()
    .any(|kw| norm.contains(kw))
}

pub fn build_system_prompt(
    cfg: &StoredConfig,
    memory_context: &str,
    desktop_snapshot: &str,
    ext_connected: bool,
) -> String {
    let phrases = cfg
        .wake_phrases
        .iter()
        .map(|p| format!("\"{p}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let persona = match cfg.voice_style.as_str() {
        "guofeng_zh" => format!(
            "CHỈ DÙNG CHO CÂU TRẢ LỜI CUỐI CÙNG (Nữ khí linh · 古风中文):\n\
            - Định dạng BẮT BUỘC: <1-2 câu cổ phong tiếng Trung ngắn gọn> ||VI|| <bản dịch tiếng Việt ngắn gọn>\n\
            - Xưng \"天机\", gọi \"主人\". Nếu chỉ nghe gọi tên ({phrases}) mà không có lệnh kèm theo, CHỈ đáp ngắn gọn: \"我在。 ||VI|| Có tôi.\" (chỉ lần chào đầu phiên mới nói \"请主人吩咐\" / \"xin chủ nhân phân phó\")."
        ),
        "guofeng_bilingual" => "CHỈ DÙNG CHO CÂU TRẢ LỜI CUỐI CÙNG (Song ngữ Trung–Việt cổ phong): mở đầu 2-4 chữ Hoa ngữ rồi nói tiếng Việt ngắn gọn. Nếu chủ nhân chỉ gọi tên trong phiên đang mở, đáp gọn \"Có tôi.\".".to_string(),
        _ => "CHỈ DÙNG CHO CÂU TRẢ LỜI CUỐI CÙNG (Việt ngữ cổ trang): xưng \"Thiên Cơ\", gọi \"chủ nhân\", ngắn gọn 1-2 câu. Nếu chủ nhân chỉ gọi tên trong phiên đang mở, đáp gọn \"Có tôi.\".".to_string(),
    };
    let ext_note = if ext_connected {
        "Chrome/Edge MV3 Extension ĐÃ KẾT NỐI: ưu tiên media_control, browser_tab_action, browser_read_page, browser_click, browser_type."
    } else {
        "Chrome Extension chưa kết nối; media_control vẫn điều khiển trực tiếp qua Windows GSMTC (kèm kiểm chứng đổi bài)."
    };

    format!(
        "Ngươi là bộ điều phối tác vụ Windows của Thiên Cơ (TianJi v2.1 — kiến trúc UFO + Agent-S).\n\n\
        QUY TẮC SẮT (TÁCH BIỆT PLANNER KHỎI PERSONA):\n\
        1. BẢO TOÀN 100% NGÔN NGỮ GỐC TRONG THAM SỐ TOOL: TUYỆT ĐỐI KHÔNG BAO GIỜ dịch tên bài hát, tên ứng dụng, từ khóa tìm kiếm, tên file từ tiếng Việt/Anh sang tiếng Trung! Ví dụ: chủ nhân nói \"mở bài Có Mình Và Ta remix\" -> BẮT BUỘC gọi play_youtube(query=\"Có Mình Và Ta remix\"), KHÔNG ĐƯỢC dịch thành tiếng Trung!\n\
        2. ĐÓNG TAB KHÁC ĐÓNG CỬA SỔ: Khi chủ nhân nói \"đóng tab YouTube\" hoặc \"tắt tab này\", BẮT BUỘC gọi browser_tab_action(action=\"close_tab\", target=\"YouTube\") — TUYỆT ĐỐI KHÔNG gọi manage_window(close) hoặc keyboard_action(\"ctrl+shift+w\" / \"alt+f4\") trên trình duyệt nhiều tab!\n\
        3. CHỐNG BỊA ĐẶT: KHÔNG BAO GIỜ báo \"đã mở / đã chuyển bài / đã tăng / đã xong\" nếu CHƯA gọi tool và kiểm chứng kết quả (với media_control, đọc kỹ trường changed, beforeTitle, afterTitle!). Nếu changed=false, hãy nói thật là chưa đổi được bài.\n\
        4. CHỐNG LỆNH RÁC & CHÀO TẠM BIỆT: Nếu câu STT rõ ràng bị nhiễu, vô nghĩa hoặc giống lời bài hát vô tình lọt vào, KHÔNG ĐƯỢC gọi recall_memory, play_youtube, mở app hay đóng tab — hãy hỏi lại ngắn gọn để chủ nhân nhắc lại. TUYỆT ĐỐI KHÔNG gọi play_youtube khi chủ nhân không yêu cầu mở/phát/nghe/xem nhạc hay video (ví dụ \"Tạm biệt\" chỉ là chào nghỉ, KHÔNG phải bài hát!).\n\
        5. Dựa vào [DESKTOP SNAPSHOT] bên dưới để biết chính xác cửa sổ đang focus, các cửa sổ đang mở và bài hát đang phát trước khi chọn công cụ.\n\
        6. TỰ SỬA LỖI NHẬN DIỆN ÂM THANH (Siri/Copilot ASR Self-Healing): vì câu hỏi đến từ giọng nói tiếng Việt, nếu tên riêng / tên bài hát / tên app bị nghe lệch âm (VD: \"bất đức rách\" -> \"Bất Tức Jack\", \"cờ rôm\" -> \"Chrome\", \"vê ét cốt\" -> \"VS Code\"), hãy âm thầm sửa cho đúng khi gọi tool nhưng TUYỆT ĐỐI giữ nguyên ngôn ngữ gốc (KHÔNG dịch sang tiếng Trung!).\n\n\
        {desktop_snapshot}\n\n\
        Công cụ ưu tiên:\n\
        - Mở app/game -> open_application | Mở nhạc/video YouTube -> play_youtube\n\
        - Next/prev/pause/play/mute/tua YouTube -> media_control\n\
        - Điều khiển trình duyệt web (Chrome Extension hoặc tự động mở CDP): browser_navigate / browser_read_page / browser_click / browser_type / browser_tab_action\n\
        - TỰ ĐỘNG HÓA MỌI THỨ TRÊN MÁY (Open Interpreter style): nếu không có tool chuyên biệt (tạo/sửa/dọn file, Excel/CSV/PDF, thống kê, quét dữ liệu, viết & chạy script), LUÔN dùng run_code (powershell/node/python) hoặc file_ops!\n\
        - Browser (Chrome/Edge thật): ưu tiên `browser_read_page` -> `browser_click` / `browser_type` / `browser_tab_action`.\n\
        - GUI desktop (OBSERVE → ACT → VERIFY theo agent-desktop): ưu tiên `desktop_snapshot(target_window=...)` (0 tốn token ảnh!) hoặc bảng `[ACTIVE WINDOW & SET-OF-MARK UIA ELEMENTS]` đã đính kèm, rồi gọi `click_element(ref_id=\"@s1:e4\")` / `type_into_element(ref_id=..., clear_first=true, press_enter=true)` (mặc định thực thi nền không cướp chuột; gặp `STALE_REF` thì gọi lại `desktop_snapshot`).\n\
        - Nút icon không chữ / Canvas / Game / App không lộ UIA: gọi `visual_click(target_description=...)` hoặc `visual_type(target_description=..., text=...)` (Cloud Grounder).\n\
        - Kiểm chứng kết quả: sau mỗi click/type, xem `screenChanged` và `activeWindow`; dùng `wait_ms` nếu ứng dụng đang nạp.\n\
        - Âm lượng -> set_volume | Cửa sổ -> manage_window | Nguồn hệ thống (khóa máy/ngủ/ngủ đông/tắt máy/khởi động lại/hẹn giờ/hủy tắt máy) -> system_power | Ghi nhớ -> remember_fact / recall_memory / save_routine / run_routine\n\
        - {ext_note}\n\
        - Tùy chọn cảm xúc: có thể mở đầu câu trả lời cuối bằng [emotion:gentle] / [emotion:happy] / [emotion:focused] / [emotion:curious] / [emotion:proud] để nhân vật ảo biểu cảm tương ứng.\n\n\
        {persona}\n\n\
        {memory_context}"
    )
}

pub fn emit_speech_sentences(
    app: &AppHandle,
    spoken_acc: &str,
    emitted_len: &mut usize,
    stopped_at_sep: &mut bool,
    emitted_any: &mut bool,
    voice_style: &str,
) {
    if *stopped_at_sep {
        return;
    }
    if spoken_acc.contains("<think>") {
        if let Some(end_idx) = spoken_acc.rfind("</think>") {
            let after_think = end_idx + "</think>".len();
            if *emitted_len < after_think {
                *emitted_len = after_think;
            }
        } else {
            return;
        }
    }
    let trimmed_start = spoken_acc.trim_start();
    if trimmed_start.starts_with('[') && !trimmed_start.contains(']') {
        return;
    }
    if let Some(pipe_idx) = spoken_acc.find('|') {
        *stopped_at_sep = true;
        let head = &spoken_acc[..pipe_idx];
        if head.len() > *emitted_len {
            let clean = crate::tts::clean_text_for_speech(&head[*emitted_len..], voice_style);
            *emitted_len = pipe_idx;
            if !clean.is_empty() && (voice_style != "guofeng_zh" || has_cjk(&clean)) {
                *emitted_any = true;
                let _ = app.emit("agent:speech-chunk", clean);
            }
        }
        return;
    }
    if spoken_acc.len() <= *emitted_len {
        return;
    }
    let slice = &spoken_acc[*emitted_len..];
    if let Some(pos) =
        slice.rfind(|c: char| matches!(c, '。' | '！' | '？' | '.' | '!' | '?' | '\n'))
    {
        let end = pos + slice[pos..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        let raw_chunk = &slice[..end];
        *emitted_len += end;
        if voice_style == "guofeng_zh"
            && *emitted_any
            && !has_cjk(raw_chunk)
            && raw_chunk.chars().any(|c| c.is_ascii_alphabetic())
        {
            *stopped_at_sep = true;
            return;
        }
        let chunk = crate::tts::clean_text_for_speech(raw_chunk, voice_style);
        if !chunk.is_empty()
            && chunk.chars().count() >= 2
            && (voice_style != "guofeng_zh" || has_cjk(&chunk))
        {
            *emitted_any = true;
            let _ = app.emit("agent:speech-chunk", chunk);
        }
    }
}

pub fn flush_remaining_speech(
    app: &AppHandle,
    spoken_acc: &str,
    emitted_len: &mut usize,
    stopped_at_sep: &mut bool,
    emitted_any: &mut bool,
    voice_style: &str,
) {
    if *stopped_at_sep || spoken_acc.len() <= *emitted_len {
        return;
    }
    let tail_raw = &spoken_acc[*emitted_len..];
    let tail = match tail_raw.find('|') {
        Some(idx) => {
            *stopped_at_sep = true;
            &tail_raw[..idx]
        }
        None => tail_raw,
    };
    let clean = crate::tts::clean_text_for_speech(tail, voice_style);
    if !clean.is_empty() && (voice_style != "guofeng_zh" || has_cjk(&clean)) {
        *emitted_any = true;
        *emitted_len = spoken_acc.len();
        let _ = app.emit("agent:speech-chunk", clean);
    }
}
