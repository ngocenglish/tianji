use super::prompt::{extract_emotion_tag, requires_tool_action, split_zh_and_vi};
use super::{build_pending_confirm_result, LlmState, OpenAITestResult, TextCommandFallbackResult};
use crate::config::StoredConfig;
use crate::tools::{all_tool_definitions, execute_tool, ToolContext};
use crate::util::{http_client, truncate_chars};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::AppHandle;

pub fn history_to_gemini_contents(history: &[Value]) -> Vec<Value> {
    history
        .iter()
        .filter_map(|msg| {
            let role = msg.get("role").and_then(|v| v.as_str())?;
            let text = msg.get("content").and_then(|v| v.as_str())?;
            if text.trim().is_empty() {
                return None;
            }
            let gem_role = if role == "assistant" { "model" } else { "user" };
            Some(json!({
                "role": gem_role,
                "parts": [{ "text": text }]
            }))
        })
        .collect()
}

async fn send_gemini_generate(
    api_key: &str,
    active_model: &mut String,
    model_fallback_used: &mut bool,
    body: &Value,
) -> Result<Value, String> {
    let client = http_client();
    loop {
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{active_model}:generateContent?key={api_key}"
        );
        let resp = client
            .post(&url)
            .timeout(Duration::from_secs(60))
            .json(body)
            .send()
            .await
            .map_err(|e| format!("Gemini request failed: {e}"))?;

        if resp.status().as_u16() == 404 && !*model_fallback_used && active_model != "gemini-2.5-flash" {
            *model_fallback_used = true;
            *active_model = "gemini-2.5-flash".to_string();
            continue;
        }
        if !resp.status().is_success() {
            let status = resp.status();
            let err_txt = resp.text().await.unwrap_or_default();
            return Err(format!(
                "Gemini HTTP {status}: {}",
                truncate_chars(&err_txt, 220)
            ));
        }
        return resp.json::<Value>().await.map_err(|e| e.to_string());
    }
}

pub async fn run_gemini_loop(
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

    let mut contents = history_to_gemini_contents(&llm_state.snapshot_history(12));
    let mut parts = vec![json!({ "text": user_text })];
    if let Some(b64) = initial_screen_b64 {
        parts.push(json!({ "inlineData": { "mimeType": "image/jpeg", "data": b64 } }));
    }
    contents.push(json!({ "role": "user", "parts": parts }));

    let declarations = all_tool_definitions();
    let action_intent = requires_tool_action(user_text);
    let mut tools_executed = Vec::new();
    let mut forced_retry = false;
    let mut final_raw = String::new();

    for _hop in 0..12 {
        let mut body = json!({
            "systemInstruction": { "parts": [{ "text": system_prompt }] },
            "contents": contents,
            "tools": [{ "functionDeclarations": declarations }],
            "generationConfig": { "temperature": 0.15 }
        });
        if forced_retry && tools_executed.is_empty() {
            body["toolConfig"] = json!({ "functionCallingConfig": { "mode": "ANY" } });
        }

        let val = send_gemini_generate(
            &api_key,
            &mut active_model,
            &mut model_fallback_used,
            &body,
        )
        .await?;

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
            if tr.error.as_deref() == Some("AWAITING_VOICE_CONFIRMATION") {
                if let Some(pending) = tool_ctx.safety.peek_pending_voice_action() {
                    return Ok(build_pending_confirm_result(cfg, &pending, tools_executed));
                }
            }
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
    let annotated = if !tools_executed.is_empty() {
        format!("{final_reply} [Đã thực thi công cụ: {}]", tools_executed.join(", "))
    } else {
        final_reply.clone()
    };
    llm_state.push_turn(user_text, &annotated);

    Ok(TextCommandFallbackResult {
        reply: final_reply,
        vi_subtitle,
        tools_executed,
        emotion,
        already_spoken: false,
        needs_confirmation: false,
    })
}

pub async fn test_gemini_connection(api_key: &str, model: &str) -> OpenAITestResult {
    let key = api_key.trim();
    if key.is_empty() {
        return OpenAITestResult {
            ok: false,
            message: "Chưa nhập Gemini API Key.".into(),
            model: None,
        };
    }
    let mut active_model = if model.trim().is_empty() {
        crate::config::DEFAULT_GEMINI_MODEL.to_string()
    } else {
        model.trim().to_string()
    };
    let mut fallback_used = false;
    let body = json!({
        "contents": [{ "parts": [{ "text": "OK" }] }],
        "generationConfig": { "maxOutputTokens": 4 }
    });
    let client = http_client();
    let start = Instant::now();
    loop {
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{active_model}:generateContent?key={key}"
        );
        match client
            .post(&url)
            .timeout(Duration::from_secs(12))
            .json(&body)
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                let ms = start.elapsed().as_millis();
                return OpenAITestResult {
                    ok: true,
                    message: format!("Kết nối Gemini thành công ({ms} ms) · Model: {active_model}"),
                    model: Some(active_model),
                };
            }
            Ok(resp)
                if resp.status().as_u16() == 404
                    && !fallback_used
                    && active_model != crate::config::DEFAULT_GEMINI_MODEL =>
            {
                fallback_used = true;
                active_model = crate::config::DEFAULT_GEMINI_MODEL.to_string();
                continue;
            }
            Ok(resp) => {
                let status = resp.status();
                let err = resp.text().await.unwrap_or_default();
                return OpenAITestResult {
                    ok: false,
                    message: format!("Gemini HTTP {status}: {}", truncate_chars(&err, 160)),
                    model: Some(active_model),
                };
            }
            Err(e) => {
                return OpenAITestResult {
                    ok: false,
                    message: format!("Không kết nối được Gemini: {e}"),
                    model: Some(active_model),
                };
            }
        }
    }
}
