pub mod anthropic;
pub mod gemini;
pub mod grounder;
pub mod openai;
pub mod prompt;

pub use anthropic::test_anthropic_connection;
pub use gemini::test_gemini_connection;
pub use openai::test_openai_connection;

use crate::config::{sanitize_female_voice, StoredConfig};
use crate::safety::{classify_voice_confirmation, PendingVoiceAction, VoiceConfirmDecision};
use crate::tools::{execute_tool, execute_tool_confirmed, ToolContext};
use crate::util::http_client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

pub const OLLAMA_API_ORIGIN: &str = "http://127.0.0.1:11434";
pub const OLLAMA_OPENAI_BASE_URL: &str = "http://127.0.0.1:11434/v1";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextCommandFallbackResult {
    pub reply: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vi_subtitle: Option<String>,
    pub tools_executed: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emotion: Option<String>,
    pub already_spoken: bool,
    #[serde(default)]
    pub needs_confirmation: bool,
}

pub fn build_pending_confirm_result(
    cfg: &StoredConfig,
    pending: &PendingVoiceAction,
    mut tools_executed: Vec<String>,
) -> TextCommandFallbackResult {
    tools_executed.push(format!("{}_confirm", pending.tool_name));
    let (reply, vi_subtitle) = match cfg.voice_style.as_str() {
        "guofeng_zh" => (
            pending.question_zh.clone(),
            Some(pending.question_vi.clone()),
        ),
        "guofeng_bilingual" => (
            format!("请确认 — {}", pending.question_vi),
            Some(pending.question_vi.clone()),
        ),
        _ => (pending.question_vi.clone(), None),
    };
    TextCommandFallbackResult {
        reply,
        vi_subtitle,
        tools_executed,
        emotion: Some("curious".into()),
        already_spoken: false,
        needs_confirmation: true,
    }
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

    pub fn snapshot_history(&self, max_messages: usize) -> Vec<Value> {
        if let Ok(g) = self.history.lock() {
            let start = g.len().saturating_sub(max_messages);
            return g[start..].to_vec();
        }
        Vec::new()
    }

    pub fn push_turn(&self, user_text: &str, assistant_text: &str) {
        if let Ok(mut g) = self.history.lock() {
            g.push(json!({ "role": "user", "content": user_text }));
            g.push(json!({ "role": "assistant", "content": assistant_text }));
            if g.len() > 24 {
                let drain = g.len() - 24;
                g.drain(0..drain);
            }
        }
    }
}

fn active_provider_has_vision(cfg: &StoredConfig) -> bool {
    match cfg.llm_provider.as_str() {
        "local_pc" => cfg.local_supports_vision,
        "openai_compatible" => cfg.openai_supports_vision,
        "anthropic" => cfg.anthropic_supports_vision,
        _ => true,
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
    let _acting_guard = tool_ctx.safety.begin_acting();
    let turn_start = Instant::now();
    let trimmed = user_text.trim();
    if trimmed.is_empty() {
        let (reply, vi_subtitle) = match cfg.voice_style.as_str() {
            "guofeng_zh" => ("我在。".to_string(), Some("Có tôi.".to_string())),
            _ => ("Có tôi.".to_string(), None),
        };
        return Ok(TextCommandFallbackResult {
            reply,
            vi_subtitle,
            tools_executed: Vec::new(),
            emotion: Some("gentle".into()),
            already_spoken: false,
            needs_confirmation: false,
        });
    }

    // 0. Short-circuit pending hands-free voice confirmation ("Có" / "Chắc chắn" / "Không" / "Hủy")
    if let Some(pending) = tool_ctx.safety.take_pending_voice_action() {
        match classify_voice_confirmation(trimmed) {
            VoiceConfirmDecision::Approve => {
                let res =
                    execute_tool_confirmed(app, tool_ctx, &pending.tool_name, &pending.args).await;
                let msg_vi = if res.ok {
                    res.data
                        .as_ref()
                        .and_then(|d| d.get("message"))
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| format!("Đã thực hiện: {}.", pending.summary_vi))
                } else {
                    res.error
                        .clone()
                        .unwrap_or_else(|| "Không thực hiện được thao tác đã xác nhận.".into())
                };
                let zh = if res.ok {
                    "谨遵主命，已依嘱执行完毕。"
                } else {
                    "禀主人，执行过程中出现异常。"
                };
                let (reply, vi_subtitle) = match cfg.voice_style.as_str() {
                    "guofeng_zh" => (zh.to_string(), Some(msg_vi)),
                    "guofeng_bilingual" => (format!("{zh} — {msg_vi}"), Some(msg_vi)),
                    _ => (msg_vi, None),
                };
                let summary = tool_ctx.db.record_turn(
                    turn_start.elapsed().as_millis() as u64,
                    "voice_confirm",
                    1,
                );
                let _ = app.emit("telemetry:updated", &summary);
                return Ok(TextCommandFallbackResult {
                    reply,
                    vi_subtitle,
                    tools_executed: vec![pending.tool_name],
                    emotion: Some(if res.ok { "focused" } else { "curious" }.into()),
                    already_spoken: false,
                    needs_confirmation: false,
                });
            }
            VoiceConfirmDecision::Deny => {
                let msg_vi = format!("Đã hủy thao tác: {}.", pending.summary_vi);
                let (reply, vi_subtitle) = match cfg.voice_style.as_str() {
                    "guofeng_zh" => ("谨遵主命，已取消此操作。".to_string(), Some(msg_vi)),
                    "guofeng_bilingual" => (format!("谨遵主命 — {msg_vi}"), Some(msg_vi)),
                    _ => (msg_vi, None),
                };
                let summary = tool_ctx.db.record_turn(
                    turn_start.elapsed().as_millis() as u64,
                    "voice_cancel",
                    0,
                );
                let _ = app.emit("telemetry:updated", &summary);
                return Ok(TextCommandFallbackResult {
                    reply,
                    vi_subtitle,
                    tools_executed: Vec::new(),
                    emotion: Some("gentle".into()),
                    already_spoken: false,
                    needs_confirmation: false,
                });
            }
            VoiceConfirmDecision::Unrelated => {}
        }
    }

    // 1. 0ms Fast-Path SQLite Routine Match
    if let Some(routine) = tool_ctx.db.find_matching_routine(trimmed) {
        let mut executed = Vec::new();
        for step in &routine.steps {
            let res =
                execute_tool(app, tool_ctx, cfg.confirm_sensitive_actions, &step.tool, &step.args)
                    .await;
            if res.ok {
                executed.push(step.tool.clone());
            }
        }
        let summary = tool_ctx.db.record_turn(
            turn_start.elapsed().as_millis() as u64,
            "fast_routine",
            executed.len(),
        );
        let _ = app.emit("telemetry:updated", &summary);
        return Ok(TextCommandFallbackResult {
            reply: routine.reply_zh,
            vi_subtitle: Some(routine.reply_vi),
            tools_executed: executed,
            emotion: Some("happy".into()),
            already_spoken: false,
            needs_confirmation: false,
        });
    }

    // 1b. Tier-1 On-Device Deterministic Intent Router
    if let Some(fast_res) =
        crate::intents::try_execute_fast_intent(app, tool_ctx, cfg, trimmed).await
    {
        let summary = tool_ctx.db.record_turn(
            turn_start.elapsed().as_millis() as u64,
            "instant_intent",
            fast_res.tools_executed.len(),
        );
        let _ = app.emit("telemetry:updated", &summary);
        return Ok(fast_res);
    }

    // Microsoft Copilot context grounding (offloaded to blocking pool)
    let effective_user_text: String = if prompt::should_include_clipboard(trimmed) {
        let clip_res = tokio::task::spawn_blocking(crate::win_native::clipboard_read)
            .await
            .ok()
            .and_then(|r| r.ok());
        if let Some(clip) = clip_res {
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
    let desktop_snapshot = tokio::task::spawn_blocking(move || {
        crate::win_native::build_desktop_snapshot(ext_connected)
    })
    .await
    .unwrap_or_default();
    let system_prompt =
        prompt::build_system_prompt(cfg, &memory_ctx, &desktop_snapshot, ext_connected);
    let need_vision = prompt::should_use_vision(trimmed, include_screen, &cfg.skydive_mode);

    let captured_screen = if need_vision {
        tokio::task::spawn_blocking(|| crate::win_native::capture_screen_context(true))
            .await
            .ok()
            .and_then(|r| r.ok())
    } else {
        None
    };

    let mut grounded_user_text = trimmed.to_string();
    let initial_screen_b64 = if let Some(sc) = captured_screen {
        if let Ok(mut sg) = tool_ctx.last_snapshot_id.lock() {
            *sg = sc.snapshot_id.clone();
        }
        if let Ok(mut g) = tool_ctx.last_elements.lock() {
            *g = sc.elements.clone();
        }
        let som_table = crate::win_native::format_elements_table(&sc.elements);
        grounded_user_text.push_str(&format!(
            "\n\n[ACTIVE WINDOW & SET-OF-MARK UIA ELEMENTS (Snapshot @{} · {})]:\n{som_table}",
            sc.snapshot_id, sc.active_window
        ));
        Some(sc.base64)
    } else {
        None
    };
    let trimmed = grounded_user_text.as_str();

    // Route vision turns respecting `skydive_mode` ("auto" | "gemini_vision" | "local_vision" | "off")
    let has_screen = initial_screen_b64.is_some();
    let route_target = if has_screen {
        match cfg.skydive_mode.as_str() {
            "gemini_vision" if !cfg.effective_gemini_key().is_empty() => "gemini",
            "local_vision" => "local_vision",
            "auto" if !active_provider_has_vision(cfg) => {
                if !cfg.effective_gemini_key().is_empty() {
                    "gemini"
                } else if cfg.llm_provider == "local_pc" {
                    "local_vision"
                } else {
                    cfg.llm_provider.as_str()
                }
            }
            _ => cfg.llm_provider.as_str(),
        }
    } else {
        cfg.llm_provider.as_str()
    };

    let effective_screen_b64 = match route_target {
        "gemini" | "local_vision" => initial_screen_b64,
        _ if active_provider_has_vision(cfg) => initial_screen_b64,
        _ => None,
    };

    let res = match route_target {
        "local_vision" => {
            openai::run_openai_loop(
                app,
                llm_state,
                tool_ctx,
                cfg,
                OLLAMA_OPENAI_BASE_URL,
                "",
                &cfg.local_vision_model,
                false,
                true,
                &system_prompt,
                trimmed,
                effective_screen_b64,
            )
            .await
        }
        "local_pc" => {
            openai::run_openai_loop(
                app,
                llm_state,
                tool_ctx,
                cfg,
                OLLAMA_OPENAI_BASE_URL,
                "",
                if has_screen && !cfg.local_supports_vision {
                    &cfg.local_vision_model
                } else {
                    &cfg.local_model
                },
                cfg.local_supports_tools,
                cfg.local_supports_vision || (has_screen && effective_screen_b64.is_some()),
                &system_prompt,
                trimmed,
                effective_screen_b64,
            )
            .await
        }
        "openai_compatible" => {
            let base = openai::normalize_openai_base_url(&cfg.openai_base_url);
            openai::run_openai_loop(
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
                effective_screen_b64,
            )
            .await
        }
        "anthropic" => {
            anthropic::run_anthropic_loop(
                app,
                llm_state,
                tool_ctx,
                cfg,
                &system_prompt,
                trimmed,
                effective_screen_b64,
            )
            .await
        }
        _ => {
            gemini::run_gemini_loop(
                app,
                llm_state,
                tool_ctx,
                cfg,
                &system_prompt,
                trimmed,
                effective_screen_b64,
            )
            .await
        }
    };

    let out = res?;
    let engine = match route_target {
        "local_vision" => cfg.local_vision_model.as_str(),
        "local_pc" => cfg.local_model.as_str(),
        "openai_compatible" => cfg.openai_model.as_str(),
        "anthropic" => cfg.anthropic_model.as_str(),
        _ => {
            if cfg.gemini_model.trim().is_empty() {
                crate::config::DEFAULT_GEMINI_MODEL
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

pub async fn create_live_session(cfg: &StoredConfig) -> Result<LiveSessionCredentials, String> {
    let api_key = cfg.effective_gemini_key();
    if api_key.is_empty() {
        return Err("Chưa có Gemini API Key. Hãy nhập khóa tại mục Linh Thạch.".into());
    }
    let url = format!("https://generativelanguage.googleapis.com/v1beta/authTokens?key={api_key}");
    let expire = (chrono::Utc::now() + chrono::Duration::minutes(30)).to_rfc3339();
    let payload = json!({
        "uses": 1,
        "expireTime": expire
    });
    let resp = http_client()
        .post(&url)
        .timeout(Duration::from_secs(12))
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("authTokens request failed: {e}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let err_txt = resp.text().await.unwrap_or_default();
        return Err(format!(
            "Gemini authTokens HTTP {status}: {}",
            crate::util::truncate_chars(&err_txt, 200)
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
    if clean.is_empty() || !prompt::has_cjk(clean) {
        return Ok(clean.to_string());
    }
    let g_key = cfg.effective_gemini_key();
    if !g_key.is_empty() {
        let client = http_client();
        for model in ["gemini-2.5-flash-lite", "gemini-2.5-flash"] {
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent?key={g_key}"
            );
            let resp = client
                .post(&url)
                .timeout(Duration::from_secs(8))
                .json(&json!({
                    "contents": [{ "parts": [{ "text": format!("Dịch câu cổ phong tiếng Trung sau sang tiếng Việt ngắn gọn, tao nhã (chỉ trả về bản dịch): {clean}") }] }]
                }))
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if resp.status().as_u16() == 404 {
                continue;
            }
            if resp.status().is_success() {
                let v: Value = resp.json().await.unwrap_or(json!({}));
                if let Some(t) = v
                    .pointer("/candidates/0/content/parts/0/text")
                    .and_then(|x| x.as_str())
                {
                    return Ok(t.trim().to_string());
                }
            }
            break;
        }
    }
    Ok(clean.to_string())
}

pub async fn get_local_ollama_status(active_model: &str) -> LocalOllamaStatus {
    let installed = dirs::data_local_dir()
        .map(|d| d.join("Programs").join("Ollama").join("ollama.exe").exists())
        .unwrap_or(false);
    match http_client()
        .get(format!("{OLLAMA_API_ORIGIN}/api/tags"))
        .timeout(Duration::from_secs(2))
        .send()
        .await
    {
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

pub async fn pull_local_ollama_model(app: &AppHandle, model: &str) -> Result<String, String> {
    use futures_util::StreamExt;

    let clean_model = model.trim();
    if clean_model.is_empty() || clean_model.chars().any(|c| c.is_whitespace()) {
        return Err("Tên model Ollama không hợp lệ (không được để trống hoặc chứa khoảng trắng).".into());
    }

    let _ = app.emit(
        "ollama:pull-progress",
        format!("Đang kết nối Ollama để tải {clean_model}..."),
    );

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| format!("Không khởi tạo được HTTP client: {e}"))?;

    let resp = client
        .post(format!("{OLLAMA_API_ORIGIN}/api/pull"))
        .json(&json!({ "name": clean_model, "stream": true }))
        .send()
        .await
        .map_err(|e| format!("Không kết nối được Ollama ({OLLAMA_API_ORIGIN}): {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!(
            "Ollama HTTP {status}: {}",
            crate::util::truncate_chars(&body, 200)
        ));
    }

    let mut stream = resp.bytes_stream();
    let mut buf = String::new();
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let mut last_status = String::new();

    while let Some(chunk_res) = stream.next().await {
        let bytes = chunk_res.map_err(|e| format!("Lỗi đọc luồng tải Ollama: {e}"))?;
        buf.push_str(&String::from_utf8_lossy(&bytes));
        while let Some(nl) = buf.find('\n') {
            let line = buf[..nl].trim().to_string();
            buf.drain(..=nl);
            if line.is_empty() {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if let Some(err) = v.get("error").and_then(|x| x.as_str()) {
                return Err(format!("Ollama báo lỗi tải {clean_model}: {err}"));
            }
            let status = v
                .get("status")
                .and_then(|x| x.as_str())
                .unwrap_or("đang tải")
                .to_string();
            let completed = v.get("completed").and_then(|x| x.as_u64()).unwrap_or(0);
            let total = v.get("total").and_then(|x| x.as_u64()).unwrap_or(0);
            let status_changed = status != last_status;
            if status_changed || last_emit.elapsed() >= Duration::from_millis(180) {
                let msg = if total > 0 {
                    let pct = ((completed as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as u32;
                    let done_gb = completed as f64 / 1_000_000_000.0;
                    let tot_gb = total as f64 / 1_000_000_000.0;
                    format!("Đang tải {clean_model} · {pct}% ({done_gb:.1}/{tot_gb:.1} GB)")
                } else {
                    format!("Ollama ({clean_model}): {status}")
                };
                let _ = app.emit("ollama:pull-progress", msg);
                last_status = status;
                last_emit = Instant::now();
            }
        }
    }

    let _ = app.emit("ollama:pull-progress", format!("Đã tải xong {clean_model}!"));
    Ok(format!("Đã tải xong model {clean_model} trên Ollama!"))
}

#[cfg(test)]
mod tests {
    use super::gemini::history_to_gemini_contents;
    use super::prompt::{
        extract_emotion_tag, is_reasoning_model, parse_prompt_tool_calls, requires_tool_action,
        split_zh_and_vi, strip_thinking_tags,
    };
    use super::*;

    #[test]
    fn test_intent_parser_thinking_strip_and_gemini_history() {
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

        assert!(is_reasoning_model("o1"));
        assert!(is_reasoning_model("o3-mini"));
        assert!(is_reasoning_model("deepseek-reasoner"));
        assert!(is_reasoning_model("deepseek-r1:14b"));
        assert!(!is_reasoning_model("gpt-4o"));
        assert!(!is_reasoning_model("qwen3.8-27b-instruct"));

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

        // LlmState history cap at 24 messages + Gemini role mapping
        let st = LlmState::default();
        for i in 0..16 {
            st.push_turn(&format!("user {i}"), &format!("model {i}"));
        }
        let snap = st.snapshot_history(30);
        assert_eq!(snap.len(), 24);
        let gem = history_to_gemini_contents(&snap);
        assert_eq!(gem.len(), 24);
        assert_eq!(gem[0]["role"], "user");
        assert_eq!(gem[1]["role"], "model");
    }
}
