use crate::config::{sanitize_female_voice, StoredConfig};
use crate::db::normalize_vn;
use crate::tools::{
    all_tool_definitions, execute_tool, format_prompt_tools_guide, is_known_tool_name,
    to_anthropic_tools, to_openai_tools_for_model, ToolContext,
};
use futures_util::StreamExt;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

pub const OLLAMA_API_ORIGIN: &str = "http://127.0.0.1:11434";
pub const OLLAMA_OPENAI_BASE_URL: &str = "http://127.0.0.1:11434/v1";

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
        r"\b(mo|bat|chay|khoi dong|play|open|launch|start|tim|kiem|search|phat|nghe|xem|nhac|bai hat|youtube|next|chuyen bai|bai tiep|bai sau|bai truoc|prev|tam dung|dung lai|pause|resume|phat tiep|tua|seek|toan man hinh|fullscreen|am luong|volume|mute|tat tieng|bat tieng|chup man hinh|nhin man hinh|screenshot|bam|click|nhan|go|nhap|type|cuon|scroll|tab|dong tab|mo tab|tai lai|reload|quay lai|tien toi|cua so|thu nho|phong to|dong lai|close|minimize|maximize|clipboard|copy|dan|paste|tim file|ghi nho|nho giup|thoi quen|routine|che do|viet code|chay script|tao file|doc file|xoa file|sua file|ghi file|don thu muc|sap xep|vao web|truy cap|kiem tra|tai ve|thong ke|chuyen doi|thu muc)\b",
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextCommandFallbackResult {
    pub reply: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vi_subtitle: Option<String>,
    pub tools_executed: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emotion: Option<String>,
    pub already_spoken: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenAITestResult {
    pub ok: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalOllamaStatus {
    pub installed: bool,
    pub running: bool,
    pub models: Vec<String>,
    pub active_model: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSessionCredentials {
    pub interaction_id: String,
    pub auth_token: String,
    pub voice: String,
    pub thinking_level: String,
}

pub struct LlmState {
    history: Mutex<Vec<Value>>,
}

impl Default for LlmState {
    fn default() -> Self {
        Self {
            history: Mutex::new(Vec::new()),
        }
    }
}

impl LlmState {
    pub fn reset_history(&self) {
        if let Ok(mut g) = self.history.lock() {
            g.clear();
        }
    }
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

fn strip_image_parts(messages: &mut [Value]) {
    for msg in messages.iter_mut() {
        if let Some(arr) = msg.get("content").and_then(|c| c.as_array()) {
            let text_only: String = arr
                .iter()
                .filter_map(|p| {
                    if p.get("type").and_then(|t| t.as_str()) == Some("text") {
                        p.get("text").and_then(|x| x.as_str()).map(|s| s.to_string())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            msg["content"] = json!(text_only);
        }
    }
}

pub fn normalize_openai_base_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return "http://localhost:11434/v1".to_string();
    }
    if let Some(stripped) = trimmed.strip_suffix("/chat/completions") {
        return stripped.trim_end_matches('/').to_string();
    }
    trimmed.to_string()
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
        "nut ",
        "o tim kiem",
        "dien vao",
        "tren man hinh",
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
            - Xưng \"天机\", gọi \"主人\". Khi nghe khẩu lệnh ({phrases}), đáp: \"天机系统已就绪，请主人吩咐。 ||VI|| Hệ thống Thiên Cơ đã sẵn sàng, xin chủ nhân phân phó.\""
        ),
        "guofeng_bilingual" => "CHỈ DÙNG CHO CÂU TRẢ LỜI CUỐI CÙNG (Song ngữ Trung–Việt cổ phong): mở đầu 2-4 chữ Hoa ngữ rồi nói tiếng Việt ngắn gọn.".to_string(),
        _ => "CHỈ DÙNG CHO CÂU TRẢ LỜI CUỐI CÙNG (Việt ngữ cổ trang): xưng \"Thiên Cơ\", gọi \"chủ nhân\", ngắn gọn 1-2 câu.".to_string(),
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
        - GUI desktop -> capture_screen_context rồi click_element / type_into_element\n\
        - Âm lượng -> set_volume | Cửa sổ -> manage_window | Ghi nhớ -> remember_fact / recall_memory / save_routine / run_routine\n\
        - {ext_note}\n\
        - Tùy chọn cảm xúc: có thể mở đầu câu trả lời cuối bằng [emotion:gentle] / [emotion:happy] / [emotion:focused] / [emotion:curious] / [emotion:proud] để nhân vật ảo biểu cảm tương ứng.\n\n\
        {persona}\n\n\
        {memory_context}"
    )
}

fn emit_speech_sentences(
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
    if let Some(pos) = slice.rfind(|c: char| matches!(c, '。' | '！' | '？' | '.' | '!' | '?' | '\n')) {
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
        if !chunk.is_empty() && chunk.chars().count() >= 2 && (voice_style != "guofeng_zh" || has_cjk(&chunk)) {
            *emitted_any = true;
            let _ = app.emit("agent:speech-chunk", chunk);
        }
    }
}

pub async fn run_text_turn(
    app: &AppHandle,
    llm_state: &Arc<LlmState>,
    tool_ctx: &Arc<ToolContext>,
    cfg: &StoredConfig,
    user_text: &str,
    include_screen: bool,
) -> Result<TextCommandFallbackResult, String> {
    let turn_start = Instant::now();
    let trimmed = user_text.trim();
    if trimmed.is_empty() {
        return Ok(TextCommandFallbackResult {
            reply: "天机在此，请主人吩咐。".into(),
            vi_subtitle: Some("Thiên Cơ ở đây, xin chủ nhân phân phó.".into()),
            tools_executed: Vec::new(),
            emotion: Some("gentle".into()),
            already_spoken: false,
        });
    }

    // 1. 0ms Fast-Path SQLite Routine Match
    if let Some(routine) = tool_ctx.db.find_matching_routine(trimmed) {
        let mut executed = Vec::new();
        for step in &routine.steps {
            let res = execute_tool(app, tool_ctx, cfg.confirm_sensitive_actions, &step.tool, &step.args).await;
            if res.ok {
                executed.push(step.tool.clone());
            }
        }
        let summary = tool_ctx
            .db
            .record_turn(turn_start.elapsed().as_millis() as u64, "fast_routine", executed.len());
        let _ = app.emit("telemetry:updated", &summary);
        return Ok(TextCommandFallbackResult {
            reply: routine.reply_zh,
            vi_subtitle: Some(routine.reply_vi),
            tools_executed: executed,
            emotion: Some("happy".into()),
            already_spoken: false,
        });
    }

    // 1b. Tier-1 On-Device Deterministic Intent Router (Siri App Intents / Google NLU: <1ms, 0 tokens, 0% hallucination!)
    if let Some(fast_res) = crate::intents::try_execute_fast_intent(app, tool_ctx, cfg, trimmed).await {
        let summary = tool_ctx.db.record_turn(
            turn_start.elapsed().as_millis() as u64,
            "instant_intent",
            fast_res.tools_executed.len(),
        );
        let _ = app.emit("telemetry:updated", &summary);
        return Ok(fast_res);
    }

    // Microsoft Copilot context grounding: auto-attach clipboard snippet when referenced
    let effective_user_text: String = if should_include_clipboard(trimmed) {
        if let Ok(clip) = crate::win_native::clipboard_read() {
            let clip_trim: String = clip.trim().chars().take(1200).collect();
            if !clip_trim.is_empty() {
                format!("{trimmed}\n\n[CLIPBOARD HIỆN TẠI]:\n{clip_trim}")
            } else {
                trimmed.to_string()
            }
        } else {
            trimmed.to_string()
        }
    } else {
        trimmed.to_string()
    };
    let trimmed = effective_user_text.as_str();

    let memory_ctx = tool_ctx.db.format_memories_for_prompt();
    let ext_connected = tool_ctx.ext.is_connected();
    let desktop_snapshot = crate::win_native::build_desktop_snapshot(ext_connected);
    let system_prompt = build_system_prompt(cfg, &memory_ctx, &desktop_snapshot, ext_connected);
    let need_vision = should_use_vision(trimmed, include_screen, &cfg.skydive_mode);

    let initial_screen_b64 = if need_vision {
        tokio::task::spawn_blocking(|| crate::win_native::capture_screen_context(true))
            .await
            .ok()
            .and_then(|r| r.ok())
            .map(|sc| {
                if let Ok(mut g) = tool_ctx.last_elements.lock() {
                    *g = sc.elements.clone();
                }
                sc.base64
            })
    } else {
        None
    };

    let res = match cfg.llm_provider.as_str() {
        "local_pc" => {
            run_openai_loop(
                app,
                llm_state,
                tool_ctx,
                cfg,
                OLLAMA_OPENAI_BASE_URL,
                "",
                if need_vision && !cfg.local_supports_vision {
                    &cfg.local_vision_model
                } else {
                    &cfg.local_model
                },
                cfg.local_supports_tools,
                cfg.local_supports_vision || need_vision,
                &system_prompt,
                trimmed,
                initial_screen_b64,
            )
            .await
        }
        "openai_compatible" => {
            let base = normalize_openai_base_url(&cfg.openai_base_url);
            run_openai_loop(
                app,
                llm_state,
                tool_ctx,
                cfg,
                &base,
                &cfg.effective_openai_key(),
                &cfg.openai_model,
                cfg.openai_supports_tools,
                cfg.openai_supports_vision,
                &system_prompt,
                trimmed,
                initial_screen_b64,
            )
            .await
        }
        "anthropic" => {
            run_anthropic_loop(
                app,
                llm_state,
                tool_ctx,
                cfg,
                &system_prompt,
                trimmed,
                initial_screen_b64,
            )
            .await
        }
        _ => {
            run_gemini_loop(
                app,
                llm_state,
                tool_ctx,
                cfg,
                &system_prompt,
                trimmed,
                initial_screen_b64,
            )
            .await
        }
    };

    let out = res?;
    let engine = match cfg.llm_provider.as_str() {
        "local_pc" => cfg.local_model.as_str(),
        "openai_compatible" => cfg.openai_model.as_str(),
        "anthropic" => cfg.anthropic_model.as_str(),
        _ => {
            if cfg.gemini_model.trim().is_empty() {
                "gemini-3.5-flash"
            } else {
                cfg.gemini_model.as_str()
            }
        }
    };
    let summary = tool_ctx.db.record_turn(
        turn_start.elapsed().as_millis() as u64,
        engine,
        out.tools_executed.len(),
    );
    let _ = app.emit("telemetry:updated", &summary);
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
async fn run_openai_loop(
    app: &AppHandle,
    llm_state: &Arc<LlmState>,
    tool_ctx: &Arc<ToolContext>,
    cfg: &StoredConfig,
    base_url: &str,
    api_key: &str,
    model: &str,
    supports_tools: bool,
    supports_vision: bool,
    system_prompt: &str,
    user_text: &str,
    initial_screen_b64: Option<String>,
) -> Result<TextCommandFallbackResult, String> {
    let norm_base = normalize_openai_base_url(base_url);
    let endpoint = format!("{norm_base}/chat/completions");
    let is_openrouter = norm_base.to_lowercase().contains("openrouter.ai");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;

    let mut use_native_tools = supports_tools;
    let mut use_temperature = !is_reasoning_model(model);
    let mut use_stream = true;
    let mut allow_tool_choice_required = true;
    let mut allow_vision = supports_vision;
    let mut prompt_guide_added = false;

    let mut effective_system = system_prompt.to_string();
    if !use_native_tools {
        effective_system.push_str(&format_prompt_tools_guide(model));
        prompt_guide_added = true;
    }

    let mut messages: Vec<Value> = vec![json!({ "role": "system", "content": effective_system })];
    if let Ok(g) = llm_state.history.lock() {
        let start = g.len().saturating_sub(12);
        messages.extend(g[start..].iter().cloned());
    }

    let user_content = if let Some(ref b64) = initial_screen_b64 {
        if allow_vision {
            json!([
                { "type": "text", "text": user_text },
                { "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{b64}") } }
            ])
        } else {
            json!(user_text)
        }
    } else {
        json!(user_text)
    };
    messages.push(json!({ "role": "user", "content": user_content }));

    let action_intent = requires_tool_action(user_text);
    let tools = to_openai_tools_for_model(model);

    let mut tools_executed: Vec<String> = Vec::new();
    let mut forced_retry_done = false;
    let mut final_raw_text = String::new();
    let mut already_spoken = false;
    let max_hops = 10usize;

    for hop in 0..max_hops {
        let mut assistant_text = String::new();
        let mut tool_calls: Vec<Value> = Vec::new();
        let mut stream_spoke = false;
        let mut compat_ok = false;

        for _compat_attempt in 0..4 {
            let mut body = json!({
                "model": model,
                "messages": messages,
                "stream": use_stream
            });
            if use_temperature {
                body["temperature"] = json!(0.15);
            }
            if use_native_tools && !tools.is_empty() {
                body["tools"] = Value::Array(tools.clone());
                if action_intent && hop == 0 && !forced_retry_done {
                    body["tool_choice"] = json!("auto");
                }
            }
            if forced_retry_done && tools_executed.is_empty() && use_native_tools && allow_tool_choice_required {
                body["tool_choice"] = json!("required");
                body["stream"] = json!(false);
            }

            let is_stream = body.get("stream").and_then(|v| v.as_bool()).unwrap_or(false);
            let mut req = client.post(&endpoint).json(&body);
            if !api_key.is_empty() {
                req = req.bearer_auth(api_key);
            }
            if is_openrouter {
                req = req.header("X-Title", "TianJi");
            }

            let resp = req
                .send()
                .await
                .map_err(|e| format!("LLM request failed ({endpoint}): {e}"))?;

            if resp.status().is_success() {
                if is_stream {
                    let allow_emit = use_native_tools && (!action_intent || !tools_executed.is_empty());
                    let (t, tcs, sp) =
                        read_openai_sse_stream(app, resp, allow_emit, &cfg.voice_style).await?;
                    assistant_text = t;
                    tool_calls = tcs;
                    stream_spoke = sp;
                } else {
                    let val: Value = resp.json().await.map_err(|e| e.to_string())?;
                    let msg = val.pointer("/choices/0/message").cloned().unwrap_or(json!({}));
                    assistant_text = msg
                        .get("content")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    tool_calls = msg
                        .get("tool_calls")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();
                    stream_spoke = false;
                }
                compat_ok = true;
                break;
            }

            let status = resp.status();
            let err_txt = resp.text().await.unwrap_or_default();
            let err_lower = err_txt.to_lowercase();

            if status.as_u16() == 400 || status.as_u16() == 422 {
                if use_temperature
                    && (err_lower.contains("temperature") || err_lower.contains("unsupported_value"))
                {
                    use_temperature = false;
                    continue;
                }
                if allow_tool_choice_required && err_lower.contains("tool_choice") {
                    allow_tool_choice_required = false;
                    continue;
                }
                if use_stream && err_lower.contains("stream") {
                    use_stream = false;
                    continue;
                }
                if allow_vision
                    && (err_lower.contains("image_url")
                        || err_lower.contains("vision")
                        || err_lower.contains("multimodal"))
                {
                    allow_vision = false;
                    strip_image_parts(&mut messages);
                    continue;
                }
                if use_native_tools
                    && (err_lower.contains("tool")
                        || err_lower.contains("function")
                        || err_lower.contains("does not support"))
                {
                    use_native_tools = false;
                    if !prompt_guide_added {
                        if let Some(sys) = messages.first_mut() {
                            let prev = sys.get("content").and_then(|v| v.as_str()).unwrap_or("");
                            sys["content"] = json!(format!("{prev}{}", format_prompt_tools_guide(model)));
                        }
                        prompt_guide_added = true;
                    }
                    continue;
                }
            }

            return Err(format!(
                "LLM HTTP {status}: {}",
                &err_txt[..err_txt.len().min(240)]
            ));
        }

        if !compat_ok {
            return Err("Không thương lượng được định dạng tương thích với model LLM này.".into());
        }
        if stream_spoke {
            already_spoken = true;
        }

        // Universal prompt-based tool call fallback when native tool_calls aren't used
        if tool_calls.is_empty() && (!use_native_tools || assistant_text.contains("<tool_call>")) {
            let clean_no_think = strip_thinking_tags(&assistant_text);
            let (remaining, prompt_calls) = parse_prompt_tool_calls(&clean_no_think);
            if !prompt_calls.is_empty() {
                messages.push(json!({ "role": "assistant", "content": clean_no_think }));
                let mut result_blocks = Vec::new();
                for (fname, fargs) in prompt_calls {
                    let tool_res =
                        execute_tool(app, tool_ctx, cfg.confirm_sensitive_actions, &fname, &fargs)
                            .await;
                    tools_executed.push(fname.clone());
                    let mut content_str = serde_json::to_string(&json!({
                        "ok": tool_res.ok,
                        "data": tool_res.data,
                        "error": tool_res.error
                    }))
                    .unwrap_or_else(|_| "{}".into());
                    if content_str.len() > 6000 {
                        content_str.truncate(6000);
                    }
                    result_blocks.push(format!("[TOOL RESULT for {fname}]: {content_str}"));
                }
                messages.push(json!({ "role": "user", "content": result_blocks.join("\n") }));
                continue;
            }
            assistant_text = remaining;
        }

        // Anti-hallucination guard: retry once when action intent skipped tools
        if use_native_tools
            && allow_tool_choice_required
            && action_intent
            && tools_executed.is_empty()
            && tool_calls.is_empty()
            && !forced_retry_done
        {
            forced_retry_done = true;
            continue;
        }

        if tool_calls.is_empty() {
            final_raw_text = assistant_text;
            break;
        }

        // Record assistant tool_calls turn
        messages.push(json!({
            "role": "assistant",
            "content": if assistant_text.is_empty() { Value::Null } else { json!(assistant_text) },
            "tool_calls": tool_calls
        }));

        for tc in &tool_calls {
            let tc_id = tc.get("id").and_then(|v| v.as_str()).unwrap_or("call_0");
            let fn_name = tc
                .pointer("/function/name")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let args_raw = tc.pointer("/function/arguments").cloned().unwrap_or(json!("{}"));
            let args: Value = match args_raw {
                Value::String(s) => serde_json::from_str(&s).unwrap_or(json!({})),
                other => other,
            };
            let tool_res =
                execute_tool(app, tool_ctx, cfg.confirm_sensitive_actions, fn_name, &args).await;
            tools_executed.push(fn_name.to_string());
            let mut content_str = serde_json::to_string(&json!({
                "ok": tool_res.ok,
                "data": tool_res.data,
                "error": tool_res.error
            }))
            .unwrap_or_else(|_| "{}".into());
            if content_str.len() > 6000 {
                content_str.truncate(6000);
            }
            messages.push(json!({
                "role": "tool",
                "tool_call_id": tc_id,
                "content": content_str
            }));
            if let Some(frame_b64) = tool_res.screen_frame_base64 {
                if allow_vision {
                    messages.push(json!({
                        "role": "user",
                        "content": [
                            { "type": "text", "text": "Ảnh chụp màn hình Set-of-Mark mới nhất sau công cụ:" },
                            { "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{frame_b64}") } }
                        ]
                    }));
                }
            }
        }
    }

    let (emotion, no_em_text) = extract_emotion_tag(&final_raw_text);
    let (reply, vi_subtitle) = split_zh_and_vi(&no_em_text);
    let final_reply = if reply.is_empty() {
        if !tools_executed.is_empty() {
            "谨遵主命，已执行完毕。".to_string()
        } else {
            "天机在此，请主人吩咐。".to_string()
        }
    } else {
        reply
    };

    // Persist clean history with tool execution annotation
    if let Ok(mut g) = llm_state.history.lock() {
        g.push(json!({ "role": "user", "content": user_text }));
        let annotated = if !tools_executed.is_empty() {
            format!("{final_reply} [Đã thực thi công cụ: {}]", tools_executed.join(", "))
        } else {
            final_reply.clone()
        };
        g.push(json!({ "role": "assistant", "content": annotated }));
        if g.len() > 24 {
            let drain = g.len() - 24;
            g.drain(0..drain);
        }
    }

    Ok(TextCommandFallbackResult {
        reply: final_reply,
        vi_subtitle,
        tools_executed,
        emotion,
        already_spoken,
    })
}

async fn read_openai_sse_stream(
    app: &AppHandle,
    resp: reqwest::Response,
    allow_emit: bool,
    voice_style: &str,
) -> Result<(String, Vec<Value>, bool), String> {
    let mut stream = resp.bytes_stream();
    let mut buf = String::new();
    let mut text = String::new();
    let mut emitted_len = 0usize;
    let mut stopped_at_sep = false;
    let mut emitted_any = false;
    let mut tc_map: HashMap<usize, (String, String, String)> = HashMap::new();

    while let Some(item) = stream.next().await {
        let bytes = item.map_err(|e| format!("SSE read error: {e}"))?;
        buf.push_str(&String::from_utf8_lossy(&bytes));
        while let Some(nl) = buf.find('\n') {
            let line = buf[..nl].trim().to_string();
            buf.drain(..=nl);
            if !line.starts_with("data:") {
                continue;
            }
            let data = line[5..].trim();
            if data == "[DONE]" {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(data) else {
                continue;
            };
            if let Some(delta_txt) = v.pointer("/choices/0/delta/content").and_then(|x| x.as_str()) {
                text.push_str(delta_txt);
                if allow_emit && tc_map.is_empty() && !text.contains("<tool_call") {
                    emit_speech_sentences(
                        app,
                        &text,
                        &mut emitted_len,
                        &mut stopped_at_sep,
                        &mut emitted_any,
                        voice_style,
                    );
                }
            }
            if let Some(tcs) = v.pointer("/choices/0/delta/tool_calls").and_then(|x| x.as_array()) {
                for tc in tcs {
                    let idx = tc.get("index").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
                    let entry = tc_map
                        .entry(idx)
                        .or_insert_with(|| (format!("call_{idx}"), String::new(), String::new()));
                    if let Some(id) = tc.get("id").and_then(|x| x.as_str()) {
                        if !id.is_empty() {
                            entry.0 = id.to_string();
                        }
                    }
                    if let Some(n) = tc.pointer("/function/name").and_then(|x| x.as_str()) {
                        entry.1.push_str(n);
                    }
                    if let Some(a) = tc.pointer("/function/arguments").and_then(|x| x.as_str()) {
                        entry.2.push_str(a);
                    }
                }
            }
        }
    }

    let mut keys: Vec<usize> = tc_map.keys().copied().collect();
    keys.sort();
    let tool_calls = keys
        .into_iter()
        .map(|k| {
            let (id, name, args) = tc_map.remove(&k).unwrap();
            json!({
                "id": id,
                "type": "function",
                "function": { "name": name, "arguments": args }
            })
        })
        .collect();
    Ok((text, tool_calls, emitted_any))
}

async fn run_anthropic_loop(
    app: &AppHandle,
    llm_state: &Arc<LlmState>,
    tool_ctx: &Arc<ToolContext>,
    cfg: &StoredConfig,
    system_prompt: &str,
    user_text: &str,
    initial_screen_b64: Option<String>,
) -> Result<TextCommandFallbackResult, String> {
    let api_key = cfg.effective_anthropic_key();
    if api_key.is_empty() {
        return Err("Chưa có Anthropic API Key. Hãy nhập khóa tại mục Linh Thạch.".into());
    }
    let base = cfg.anthropic_base_url.trim().trim_end_matches('/');
    let base = if base.is_empty() {
        crate::config::DEFAULT_ANTHROPIC_BASE_URL
    } else {
        base
    };
    let endpoint = format!("{base}/v1/messages");
    let model = if cfg.anthropic_model.trim().is_empty() {
        crate::config::DEFAULT_ANTHROPIC_MODEL
    } else {
        cfg.anthropic_model.trim()
    };

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;

    let mut messages: Vec<Value> = Vec::new();
    if let Ok(g) = llm_state.history.lock() {
        let start = g.len().saturating_sub(12);
        messages.extend(g[start..].iter().cloned());
    }

    let user_content = if let Some(ref b64) = initial_screen_b64 {
        if cfg.anthropic_supports_vision {
            json!([
                {
                    "type": "image",
                    "source": { "type": "base64", "media_type": "image/jpeg", "data": b64 }
                },
                { "type": "text", "text": user_text }
            ])
        } else {
            json!(user_text)
        }
    } else {
        json!(user_text)
    };
    messages.push(json!({ "role": "user", "content": user_content }));

    let tools = to_anthropic_tools(model);
    let mut tools_executed = Vec::new();
    let mut final_raw = String::new();

    for _hop in 0..10 {
        let body = json!({
            "model": model,
            "max_tokens": 1024,
            "system": system_prompt,
            "messages": messages,
            "tools": tools
        });
        let resp = client
            .post(&endpoint)
            .header("x-api-key", &api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Anthropic request failed: {e}"))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let err_txt = resp.text().await.unwrap_or_default();
            return Err(format!(
                "Anthropic HTTP {status}: {}",
                &err_txt[..err_txt.len().min(220)]
            ));
        }

        let val: Value = resp.json().await.map_err(|e| e.to_string())?;
        let blocks = val
            .get("content")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        let mut text_out = String::new();
        let mut tool_uses: Vec<(String, String, Value)> = Vec::new();
        for b in &blocks {
            match b.get("type").and_then(|t| t.as_str()).unwrap_or("") {
                "text" => {
                    if let Some(t) = b.get("text").and_then(|v| v.as_str()) {
                        text_out.push_str(t);
                    }
                }
                "tool_use" => {
                    let id = b.get("id").and_then(|v| v.as_str()).unwrap_or("tu_0").to_string();
                    let name = b.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let input = b.get("input").cloned().unwrap_or_else(|| json!({}));
                    if !name.is_empty() {
                        tool_uses.push((id, name, input));
                    }
                }
                _ => {}
            }
        }

        if tool_uses.is_empty() {
            final_raw = text_out;
            break;
        }

        messages.push(json!({ "role": "assistant", "content": blocks }));
        let mut result_blocks = Vec::new();
        for (tu_id, fname, fargs) in tool_uses {
            let tr = execute_tool(app, tool_ctx, cfg.confirm_sensitive_actions, &fname, &fargs).await;
            tools_executed.push(fname.clone());
            let mut content_str = serde_json::to_string(&json!({
                "ok": tr.ok,
                "data": tr.data,
                "error": tr.error
            }))
            .unwrap_or_else(|_| "{}".into());
            if content_str.len() > 6000 {
                content_str.truncate(6000);
            }
            result_blocks.push(json!({
                "type": "tool_result",
                "tool_use_id": tu_id,
                "content": content_str
            }));
            if let Some(b64) = tr.screen_frame_base64 {
                if cfg.anthropic_supports_vision {
                    result_blocks.push(json!({
                        "type": "image",
                        "source": { "type": "base64", "media_type": "image/jpeg", "data": b64 }
                    }));
                }
            }
        }
        messages.push(json!({ "role": "user", "content": result_blocks }));
    }

    let (emotion, no_em) = extract_emotion_tag(&final_raw);
    let (reply, vi_subtitle) = split_zh_and_vi(&no_em);
    let final_reply = if reply.is_empty() {
        "谨遵主命，已执行完毕。".into()
    } else {
        reply
    };
    if let Ok(mut g) = llm_state.history.lock() {
        g.push(json!({ "role": "user", "content": user_text }));
        g.push(json!({ "role": "assistant", "content": final_reply }));
        if g.len() > 24 {
            let drain = g.len() - 24;
            g.drain(0..drain);
        }
    }
    Ok(TextCommandFallbackResult {
        reply: final_reply,
        vi_subtitle,
        tools_executed,
        emotion,
        already_spoken: false,
    })
}

pub async fn test_anthropic_connection(
    base_url: &str,
    api_key: &str,
    model: &str,
) -> OpenAITestResult {
    let key = api_key.trim();
    if key.is_empty() {
        return OpenAITestResult {
            ok: false,
            message: "Chưa nhập Anthropic API Key.".into(),
            model: Some(model.to_string()),
        };
    }
    let base = base_url.trim().trim_end_matches('/');
    let base = if base.is_empty() {
        crate::config::DEFAULT_ANTHROPIC_BASE_URL
    } else {
        base
    };
    let endpoint = format!("{base}/v1/messages");
    let client = match reqwest::Client::builder().timeout(Duration::from_secs(12)).build() {
        Ok(c) => c,
        Err(e) => {
            return OpenAITestResult {
                ok: false,
                message: e.to_string(),
                model: None,
            }
        }
    };
    let start = Instant::now();
    match client
        .post(&endpoint)
        .header("x-api-key", key)
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": model,
            "max_tokens": 8,
            "messages": [{ "role": "user", "content": "OK" }]
        }))
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => OpenAITestResult {
            ok: true,
            message: format!("Kết nối Claude thành công ({} ms) · {model}", start.elapsed().as_millis()),
            model: Some(model.to_string()),
        },
        Ok(resp) => {
            let status = resp.status();
            let err = resp.text().await.unwrap_or_default();
            OpenAITestResult {
                ok: false,
                message: format!("HTTP {status}: {}", &err[..err.len().min(160)]),
                model: Some(model.to_string()),
            }
        }
        Err(e) => OpenAITestResult {
            ok: false,
            message: format!("Không kết nối được Anthropic: {e}"),
            model: Some(model.to_string()),
        },
    }
}

async fn run_gemini_loop(
    app: &AppHandle,
    llm_state: &Arc<LlmState>,
    tool_ctx: &Arc<ToolContext>,
    cfg: &StoredConfig,
    system_prompt: &str,
    user_text: &str,
    initial_screen_b64: Option<String>,
) -> Result<TextCommandFallbackResult, String> {
    let api_key = cfg.effective_gemini_key();
    if api_key.is_empty() {
        return Err("Chưa có Gemini API Key. Hãy nhập khóa tại mục Linh Thạch.".into());
    }
    let mut active_model = if cfg.gemini_model.trim().is_empty() {
        crate::config::DEFAULT_GEMINI_MODEL.to_string()
    } else {
        cfg.gemini_model.trim().to_string()
    };
    let mut model_fallback_used = false;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;

    let mut parts = vec![json!({ "text": user_text })];
    if let Some(b64) = initial_screen_b64 {
        parts.push(json!({ "inlineData": { "mimeType": "image/jpeg", "data": b64 } }));
    }
    let mut contents = vec![json!({ "role": "user", "parts": parts })];
    let declarations = all_tool_definitions();
    let action_intent = requires_tool_action(user_text);
    let mut tools_executed = Vec::new();
    let mut forced_retry = false;
    let mut final_raw = String::new();

    for _hop in 0..10 {
        let mut body = json!({
            "systemInstruction": { "parts": [{ "text": system_prompt }] },
            "contents": contents,
            "tools": [{ "functionDeclarations": declarations }],
            "generationConfig": { "temperature": 0.15 }
        });
        if forced_retry && tools_executed.is_empty() {
            body["toolConfig"] = json!({ "functionCallingConfig": { "mode": "ANY" } });
        }

        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{active_model}:generateContent?key={api_key}"
        );
        let resp = client
            .post(&url)
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Gemini request failed: {e}"))?;
        if resp.status().as_u16() == 404 && !model_fallback_used && active_model != "gemini-2.5-flash" {
            model_fallback_used = true;
            active_model = "gemini-2.5-flash".to_string();
            let retry_url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{active_model}:generateContent?key={api_key}"
            );
            let r2 = client
                .post(&retry_url)
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("Gemini fallback failed: {e}"))?;
            if !r2.status().is_success() {
                let status = r2.status();
                let err_txt = r2.text().await.unwrap_or_default();
                return Err(format!("Gemini HTTP {status}: {}", &err_txt[..err_txt.len().min(220)]));
            }
            let val: Value = r2.json().await.map_err(|e| e.to_string())?;
            let resp_parts = val
                .pointer("/candidates/0/content/parts")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let mut text_out = String::new();
            let mut calls: Vec<(String, Value)> = Vec::new();
            for p in &resp_parts {
                if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
                    text_out.push_str(t);
                }
                if let Some(fc) = p.get("functionCall") {
                    let n = fc.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let a = fc.get("args").cloned().unwrap_or(json!({}));
                    if !n.is_empty() {
                        calls.push((n, a));
                    }
                }
            }
            if calls.is_empty() {
                final_raw = text_out;
                break;
            }
            contents.push(json!({ "role": "model", "parts": resp_parts }));
            let mut fn_res_parts = Vec::new();
            for (fname, fargs) in calls {
                let tr = execute_tool(app, tool_ctx, cfg.confirm_sensitive_actions, &fname, &fargs).await;
                tools_executed.push(fname.clone());
                fn_res_parts.push(json!({
                    "functionResponse": {
                        "name": fname,
                        "response": { "ok": tr.ok, "data": tr.data, "error": tr.error }
                    }
                }));
                if let Some(b64) = tr.screen_frame_base64 {
                    fn_res_parts.push(json!({
                        "inlineData": { "mimeType": "image/jpeg", "data": b64 }
                    }));
                }
            }
            contents.push(json!({ "role": "user", "parts": fn_res_parts }));
            continue;
        }
        if !resp.status().is_success() {
            let status = resp.status();
            let err_txt = resp.text().await.unwrap_or_default();
            return Err(format!("Gemini HTTP {status}: {}", &err_txt[..err_txt.len().min(220)]));
        }
        let val: Value = resp.json().await.map_err(|e| e.to_string())?;
        let resp_parts = val
            .pointer("/candidates/0/content/parts")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        let mut text_out = String::new();
        let mut calls: Vec<(String, Value)> = Vec::new();
        for p in &resp_parts {
            if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
                text_out.push_str(t);
            }
            if let Some(fc) = p.get("functionCall") {
                let n = fc.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let a = fc.get("args").cloned().unwrap_or(json!({}));
                if !n.is_empty() {
                    calls.push((n, a));
                }
            }
        }

        if action_intent && tools_executed.is_empty() && calls.is_empty() && !forced_retry {
            forced_retry = true;
            continue;
        }
        if calls.is_empty() {
            final_raw = text_out;
            break;
        }

        contents.push(json!({ "role": "model", "parts": resp_parts }));
        let mut fn_res_parts = Vec::new();
        for (fname, fargs) in calls {
            let tr = execute_tool(app, tool_ctx, cfg.confirm_sensitive_actions, &fname, &fargs).await;
            tools_executed.push(fname.clone());
            fn_res_parts.push(json!({
                "functionResponse": {
                    "name": fname,
                    "response": { "ok": tr.ok, "data": tr.data, "error": tr.error }
                }
            }));
            if let Some(b64) = tr.screen_frame_base64 {
                fn_res_parts.push(json!({
                    "inlineData": { "mimeType": "image/jpeg", "data": b64 }
                }));
            }
        }
        contents.push(json!({ "role": "user", "parts": fn_res_parts }));
    }

    let (emotion, no_em) = extract_emotion_tag(&final_raw);
    let (reply, vi_subtitle) = split_zh_and_vi(&no_em);
    let final_reply = if reply.is_empty() {
        "谨遵主命，已执行完毕。".into()
    } else {
        reply
    };
    if let Ok(mut g) = llm_state.history.lock() {
        g.push(json!({ "role": "user", "content": user_text }));
        g.push(json!({ "role": "assistant", "content": final_reply }));
    }
    Ok(TextCommandFallbackResult {
        reply: final_reply,
        vi_subtitle,
        tools_executed,
        emotion,
        already_spoken: false,
    })
}

pub async fn create_live_session(cfg: &StoredConfig) -> Result<LiveSessionCredentials, String> {
    let api_key = cfg.effective_gemini_key();
    if api_key.is_empty() {
        return Err("Chưa có Gemini API Key. Hãy nhập khóa tại mục Linh Thạch.".into());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|e| e.to_string())?;
    let url = format!("https://generativelanguage.googleapis.com/v1beta/authTokens?key={api_key}");
    let expire = (chrono::Utc::now() + chrono::Duration::minutes(30)).to_rfc3339();
    let payload = json!({
        "uses": 1,
        "expireTime": expire
    });
    let resp = client
        .post(&url)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("authTokens request failed: {e}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let err_txt = resp.text().await.unwrap_or_default();
        return Err(format!(
            "Gemini authTokens HTTP {status}: {}",
            &err_txt[..err_txt.len().min(200)]
        ));
    }
    let val: Value = resp.json().await.map_err(|e| e.to_string())?;
    let token = val
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    Ok(LiveSessionCredentials {
        interaction_id: uuid::Uuid::new_v4().to_string(),
        auth_token: token,
        voice: sanitize_female_voice(&cfg.voice),
        thinking_level: cfg.thinking_level.clone(),
    })
}

pub async fn translate_to_vietnamese(cfg: &StoredConfig, zh_text: &str) -> Result<String, String> {
    let clean = zh_text.trim();
    if clean.is_empty() || !has_cjk(clean) {
        return Ok(clean.to_string());
    }
    let g_key = cfg.effective_gemini_key();
    if !g_key.is_empty() {
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-flash-lite:generateContent?key={g_key}"
        );
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|e| e.to_string())?;
        let resp = client
            .post(&url)
            .json(&json!({
                "contents": [{ "parts": [{ "text": format!("Dịch câu cổ phong tiếng Trung sau sang tiếng Việt ngắn gọn, tao nhã (chỉ trả về bản dịch): {clean}") }] }]
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if resp.status().is_success() {
            let v: Value = resp.json().await.unwrap_or(json!({}));
            if let Some(t) = v.pointer("/candidates/0/content/parts/0/text").and_then(|x| x.as_str()) {
                return Ok(t.trim().to_string());
            }
        }
    }
    Ok(clean.to_string())
}

pub async fn test_openai_connection(base_url: &str, api_key: &str, model: &str) -> OpenAITestResult {
    let norm_base = normalize_openai_base_url(base_url);
    let endpoint = format!("{norm_base}/chat/completions");
    let is_openrouter = norm_base.to_lowercase().contains("openrouter.ai");
    let client = match reqwest::Client::builder().timeout(Duration::from_secs(12)).build() {
        Ok(c) => c,
        Err(e) => {
            return OpenAITestResult {
                ok: false,
                message: e.to_string(),
                model: None,
            }
        }
    };
    let start = Instant::now();
    let mut body = json!({
        "model": model,
        "messages": [{ "role": "user", "content": "OK" }],
        "max_tokens": 5
    });
    if is_reasoning_model(model) {
        body = json!({
            "model": model,
            "messages": [{ "role": "user", "content": "OK" }],
            "max_completion_tokens": 16
        });
    }
    let build_req = |payload: &Value| {
        let mut r = client.post(&endpoint).json(payload);
        if !api_key.trim().is_empty() {
            r = r.bearer_auth(api_key.trim());
        }
        if is_openrouter {
            r = r.header("X-Title", "TianJi");
        }
        r
    };
    match build_req(&body).send().await {
        Ok(resp) if resp.status().is_success() => {
            let ms = start.elapsed().as_millis();
            OpenAITestResult {
                ok: true,
                message: format!("Kết nối thành công ({ms} ms) · Model: {model}"),
                model: Some(model.to_string()),
            }
        }
        Ok(resp) if resp.status().as_u16() == 400 => {
            let retry_body = json!({
                "model": model,
                "messages": [{ "role": "user", "content": "OK" }],
                "max_completion_tokens": 16
            });
            match build_req(&retry_body).send().await {
                Ok(r2) if r2.status().is_success() => OpenAITestResult {
                    ok: true,
                    message: format!("Kết nối thành công ({} ms) · Model: {model}", start.elapsed().as_millis()),
                    model: Some(model.to_string()),
                },
                Ok(r2) => {
                    let st = r2.status();
                    let err = r2.text().await.unwrap_or_default();
                    OpenAITestResult {
                        ok: false,
                        message: format!("HTTP {st}: {}", &err[..err.len().min(160)]),
                        model: Some(model.to_string()),
                    }
                }
                Err(e) => OpenAITestResult {
                    ok: false,
                    message: format!("Không kết nối được: {e}"),
                    model: Some(model.to_string()),
                },
            }
        }
        Ok(resp) => {
            let status = resp.status();
            let err = resp.text().await.unwrap_or_default();
            OpenAITestResult {
                ok: false,
                message: format!("HTTP {status}: {}", &err[..err.len().min(160)]),
                model: Some(model.to_string()),
            }
        }
        Err(e) => OpenAITestResult {
            ok: false,
            message: format!("Không kết nối được: {e}"),
            model: Some(model.to_string()),
        },
    }
}

pub async fn get_local_ollama_status(active_model: &str) -> LocalOllamaStatus {
    let client = match reqwest::Client::builder().timeout(Duration::from_secs(2)).build() {
        Ok(c) => c,
        Err(e) => {
            return LocalOllamaStatus {
                installed: false,
                running: false,
                models: Vec::new(),
                active_model: active_model.into(),
                message: e.to_string(),
            }
        }
    };
    let installed = dirs::data_local_dir()
        .map(|d| d.join("Programs").join("Ollama").join("ollama.exe").exists())
        .unwrap_or(false);
    match client.get(format!("{OLLAMA_API_ORIGIN}/api/tags")).send().await {
        Ok(resp) if resp.status().is_success() => {
            let v: Value = resp.json().await.unwrap_or(json!({}));
            let models: Vec<String> = v
                .get("models")
                .and_then(|x| x.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|m| m.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            LocalOllamaStatus {
                installed: true,
                running: true,
                message: format!("Ollama đang chạy ({} model)", models.len()),
                models,
                active_model: active_model.into(),
            }
        }
        _ => LocalOllamaStatus {
            installed,
            running: false,
            models: Vec::new(),
            active_model: active_model.into(),
            message: if installed {
                "Ollama đã cài nhưng chưa chạy.".into()
            } else {
                "Chưa tìm thấy Ollama cục bộ.".into()
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_intent_parser_and_thinking_strip() {
        assert_eq!(strip_thinking_tags("<think>abc</think>天机已就绪。"), "天机已就绪。");
        let (zh, vi) = split_zh_and_vi("谨遵主命。 ||VI|| Tuân lệnh chủ nhân.");
        assert_eq!(zh, "谨遵主命。");
        assert_eq!(vi.as_deref(), Some("Tuân lệnh chủ nhân."));

        let (zh2, vi2) = split_zh_and_vi("天机已遵命。 ||Thiên Cơ đã tuân lệnh.");
        assert_eq!(zh2, "天机已遵命。");
        assert_eq!(vi2.as_deref(), Some("Thiên Cơ đã tuân lệnh."));

        assert!(requires_tool_action("Tăng âm lượng lên một chút"));
        assert!(requires_tool_action("Mở Liên Minh Huyền Thoại"));
        assert!(requires_tool_action("Next bài tiếp theo trên YouTube"));
        assert!(requires_tool_action("Tạo file báo cáo trên Desktop"));
        assert!(!requires_tool_action("Xin chào"));

        let (em, stripped) = extract_emotion_tag("[emotion:happy] 谨遵主命。 ||VI|| Tuân lệnh.");
        assert_eq!(em.as_deref(), Some("happy"));
        assert_eq!(stripped, "谨遵主命。 ||VI|| Tuân lệnh.");

        // Reasoning model detector
        assert!(is_reasoning_model("o1"));
        assert!(is_reasoning_model("o3-mini"));
        assert!(is_reasoning_model("deepseek-reasoner"));
        assert!(is_reasoning_model("deepseek-r1:14b"));
        assert!(!is_reasoning_model("gpt-4o"));
        assert!(!is_reasoning_model("qwen3.8-27b-instruct"));

        // Universal prompt-based tool call parser
        let (rem, calls) = parse_prompt_tool_calls(
            r#"<tool_call>{"name":"play_youtube","arguments":{"query":"Nơi Này Có Anh"}}</tool_call>"#,
        );
        assert_eq!(rem, "");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "play_youtube");
        assert_eq!(calls[0].1["query"], "Nơi Này Có Anh");

        let (rem2, calls2) = parse_prompt_tool_calls(
            "```tool\n{\"name\":\"set_volume\",\"arguments\":{\"action\":\"up\"}}\n```",
        );
        assert_eq!(rem2, "");
        assert_eq!(calls2.len(), 1);
        assert_eq!(calls2[0].0, "set_volume");

        let (rem3, calls3) = parse_prompt_tool_calls(
            r#"```json
{"foo":"bar"}
```
Xin chào chủ nhân!"#,
        );
        assert!(calls3.is_empty());
        assert!(rem3.contains("Xin chào"));
    }
}
