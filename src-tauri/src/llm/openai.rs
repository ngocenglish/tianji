use super::prompt::{
    emit_speech_sentences, extract_emotion_tag, flush_remaining_speech, is_reasoning_model,
    parse_prompt_tool_calls, requires_tool_action, split_zh_and_vi, strip_thinking_tags,
};
use super::{build_pending_confirm_result, LlmState, OpenAITestResult, TextCommandFallbackResult};
use crate::config::StoredConfig;
use crate::tools::{execute_tool, format_prompt_tools_guide, to_openai_tools_for_model, ToolContext};
use crate::util::{http_client, truncate_chars};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::AppHandle;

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

#[allow(clippy::too_many_arguments)]
pub async fn run_openai_loop(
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
    let is_local = norm_base.contains("127.0.0.1") || norm_base.contains("localhost");
    let is_openrouter = norm_base.to_lowercase().contains("openrouter.ai");
    let client = http_client();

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
    messages.extend(llm_state.snapshot_history(12));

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
    let max_hops = 12usize;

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
            if forced_retry_done
                && tools_executed.is_empty()
                && use_native_tools
                && allow_tool_choice_required
            {
                body["tool_choice"] = json!("required");
                body["stream"] = json!(false);
            }

            let is_stream = body.get("stream").and_then(|v| v.as_bool()).unwrap_or(false);
            let mut req = client
                .post(&endpoint)
                .timeout(Duration::from_secs(if is_local { 120 } else { 60 }))
                .json(&body);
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
                    let allow_emit =
                        use_native_tools && (!action_intent || !tools_executed.is_empty());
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
                            sys["content"] =
                                json!(format!("{prev}{}", format_prompt_tools_guide(model)));
                        }
                        prompt_guide_added = true;
                    }
                    continue;
                }
            }

            return Err(format!(
                "LLM HTTP {status}: {}",
                truncate_chars(&err_txt, 240)
            ));
        }

        if !compat_ok {
            return Err("Không thương lượng được định dạng tương thích với model LLM này.".into());
        }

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
                    let raw_json = serde_json::to_string(&json!({
                        "ok": tool_res.ok,
                        "data": tool_res.data,
                        "error": tool_res.error
                    }))
                    .unwrap_or_else(|_| "{}".into());
                    let content_str = truncate_chars(&raw_json, 6000);
                    result_blocks.push(format!("[TOOL RESULT for {fname}]: {content_str}"));
                }
                messages.push(json!({ "role": "user", "content": result_blocks.join("\n") }));
                continue;
            }
            assistant_text = remaining;
        }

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
            already_spoken = stream_spoke;
            final_raw_text = assistant_text;
            break;
        }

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
            if tool_res.error.as_deref() == Some("AWAITING_VOICE_CONFIRMATION") {
                if let Some(pending) = tool_ctx.safety.peek_pending_voice_action() {
                    return Ok(build_pending_confirm_result(cfg, &pending, tools_executed));
                }
            }
            tools_executed.push(fn_name.to_string());
            let raw_json = serde_json::to_string(&json!({
                "ok": tool_res.ok,
                "data": tool_res.data,
                "error": tool_res.error
            }))
            .unwrap_or_else(|_| "{}".into());
            let content_str = truncate_chars(&raw_json, 6000);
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
        already_spoken,
        needs_confirmation: false,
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

    if allow_emit && tc_map.is_empty() && !text.contains("<tool_call") {
        flush_remaining_speech(
            app,
            &text,
            &mut emitted_len,
            &mut stopped_at_sep,
            &mut emitted_any,
            voice_style,
        );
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

pub async fn test_openai_connection(base_url: &str, api_key: &str, model: &str) -> OpenAITestResult {
    let norm_base = normalize_openai_base_url(base_url);
    let endpoint = format!("{norm_base}/chat/completions");
    let is_local = norm_base.contains("127.0.0.1") || norm_base.contains("localhost");
    let is_openrouter = norm_base.to_lowercase().contains("openrouter.ai");
    let client = http_client();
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
        let mut r = client
            .post(&endpoint)
            .timeout(Duration::from_secs(if is_local { 35 } else { 12 }))
            .json(payload);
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
                    message: format!(
                        "Kết nối thành công ({} ms) · Model: {model}",
                        start.elapsed().as_millis()
                    ),
                    model: Some(model.to_string()),
                },
                Ok(r2) => {
                    let st = r2.status();
                    let err = r2.text().await.unwrap_or_default();
                    OpenAITestResult {
                        ok: false,
                        message: format!("HTTP {st}: {}", truncate_chars(&err, 160)),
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
                message: format!("HTTP {status}: {}", truncate_chars(&err, 160)),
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
