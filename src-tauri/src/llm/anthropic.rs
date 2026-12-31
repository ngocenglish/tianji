use super::prompt::{emit_speech_sentences, extract_emotion_tag, requires_tool_action, split_zh_and_vi};
use super::{build_pending_confirm_result, LlmState, OpenAITestResult, TextCommandFallbackResult};
use crate::config::StoredConfig;
use crate::tools::{execute_tool, to_anthropic_tools, ToolContext};
use crate::util::{http_client, truncate_chars};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::AppHandle;

enum AnthropicBlockState {
    Text(String),
    ToolUse {
        id: String,
        name: String,
        partial_json: String,
    },
}

struct AnthropicSseAccumulator {
    blocks: BTreeMap<usize, AnthropicBlockState>,
    full_text: String,
    has_tool_use: bool,
}

impl AnthropicSseAccumulator {
    fn new() -> Self {
        Self {
            blocks: BTreeMap::new(),
            full_text: String::new(),
            has_tool_use: false,
        }
    }

    fn text_so_far(&self) -> &str {
        &self.full_text
    }

    fn has_tool_use(&self) -> bool {
        self.has_tool_use
    }

    fn feed_data(&mut self, data: &str) -> Option<String> {
        let Ok(v) = serde_json::from_str::<Value>(data) else {
            return None;
        };
        let ev_type = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        match ev_type {
            "content_block_start" => {
                let idx = v.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
                let cb = v.get("content_block").cloned().unwrap_or(Value::Null);
                let ctype = cb.get("type").and_then(|t| t.as_str()).unwrap_or("");
                if ctype == "text" {
                    let initial = cb.get("text").and_then(|t| t.as_str()).unwrap_or("");
                    if !initial.is_empty() {
                        self.full_text.push_str(initial);
                    }
                    self.blocks
                        .insert(idx, AnthropicBlockState::Text(initial.to_string()));
                    if !initial.is_empty() {
                        return Some(initial.to_string());
                    }
                } else if ctype == "tool_use" {
                    let id = cb
                        .get("id")
                        .and_then(|s| s.as_str())
                        .unwrap_or("tu_0")
                        .to_string();
                    let name = cb
                        .get("name")
                        .and_then(|s| s.as_str())
                        .unwrap_or("")
                        .to_string();
                    if !name.is_empty() {
                        self.has_tool_use = true;
                    }
                    self.blocks.insert(
                        idx,
                        AnthropicBlockState::ToolUse {
                            id,
                            name,
                            partial_json: String::new(),
                        },
                    );
                }
                None
            }
            "content_block_delta" => {
                let idx = v.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
                let delta = v.get("delta").cloned().unwrap_or(Value::Null);
                let dtype = delta.get("type").and_then(|t| t.as_str()).unwrap_or("");
                if dtype == "text_delta" {
                    let chunk = delta.get("text").and_then(|t| t.as_str()).unwrap_or("");
                    if !chunk.is_empty() {
                        self.full_text.push_str(chunk);
                        match self.blocks.get_mut(&idx) {
                            Some(AnthropicBlockState::Text(buf)) => buf.push_str(chunk),
                            _ => {
                                self.blocks
                                    .insert(idx, AnthropicBlockState::Text(chunk.to_string()));
                            }
                        }
                        return Some(chunk.to_string());
                    }
                } else if dtype == "input_json_delta" {
                    let pj = delta
                        .get("partial_json")
                        .and_then(|t| t.as_str())
                        .unwrap_or("");
                    if let Some(AnthropicBlockState::ToolUse { partial_json, .. }) =
                        self.blocks.get_mut(&idx)
                    {
                        partial_json.push_str(pj);
                    }
                }
                None
            }
            _ => None,
        }
    }

    fn finish(self) -> (String, Vec<Value>, Vec<(String, String, Value)>) {
        let mut content_blocks = Vec::new();
        let mut tool_uses = Vec::new();
        for (_idx, block) in self.blocks {
            match block {
                AnthropicBlockState::Text(text) => {
                    content_blocks.push(json!({ "type": "text", "text": text }));
                }
                AnthropicBlockState::ToolUse {
                    id,
                    name,
                    partial_json,
                } => {
                    let input: Value = if partial_json.trim().is_empty() {
                        json!({})
                    } else {
                        serde_json::from_str(&partial_json).unwrap_or_else(|_| json!({}))
                    };
                    if !name.is_empty() {
                        tool_uses.push((id.clone(), name.clone(), input.clone()));
                    }
                    content_blocks.push(json!({
                        "type": "tool_use",
                        "id": id,
                        "name": name,
                        "input": input
                    }));
                }
            }
        }
        (self.full_text, content_blocks, tool_uses)
    }
}

async fn read_anthropic_sse_stream(
    app: &AppHandle,
    resp: reqwest::Response,
    allow_emit: bool,
    voice_style: &str,
) -> Result<(String, Vec<Value>, Vec<(String, String, Value)>, bool), String> {
    let mut stream = resp.bytes_stream();
    let mut buf = String::new();
    let mut acc = AnthropicSseAccumulator::new();
    let mut emitted_len = 0usize;
    let mut stopped_at_sep = false;
    let mut emitted_any = false;

    while let Some(item) = stream.next().await {
        let bytes = item.map_err(|e| format!("Anthropic SSE read error: {e}"))?;
        buf.push_str(&String::from_utf8_lossy(&bytes));
        while let Some(nl) = buf.find('\n') {
            let line = buf[..nl].trim().to_string();
            buf.drain(..=nl);
            if !line.starts_with("data:") {
                continue;
            }
            let data = line[5..].trim();
            if data == "[DONE]" || data.is_empty() {
                continue;
            }
            if acc.feed_data(data).is_some() && allow_emit && !acc.has_tool_use() {
                emit_speech_sentences(
                    app,
                    acc.text_so_far(),
                    &mut emitted_len,
                    &mut stopped_at_sep,
                    &mut emitted_any,
                    voice_style,
                );
            }
        }
    }

    let (full_text, blocks, tool_uses) = acc.finish();
    Ok((full_text, blocks, tool_uses, emitted_any))
}

fn parse_anthropic_non_stream_blocks(blocks: &[Value]) -> (String, Vec<(String, String, Value)>) {
    let mut text_out = String::new();
    let mut tool_uses: Vec<(String, String, Value)> = Vec::new();
    for b in blocks {
        match b.get("type").and_then(|t| t.as_str()).unwrap_or("") {
            "text" => {
                if let Some(t) = b.get("text").and_then(|v| v.as_str()) {
                    text_out.push_str(t);
                }
            }
            "tool_use" => {
                let id = b
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("tu_0")
                    .to_string();
                let name = b
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let input = b.get("input").cloned().unwrap_or_else(|| json!({}));
                if !name.is_empty() {
                    tool_uses.push((id, name, input));
                }
            }
            _ => {}
        }
    }
    (text_out, tool_uses)
}

pub async fn run_anthropic_loop(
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

    let client = http_client();
    let mut messages = llm_state.snapshot_history(12);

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
    let action_intent = requires_tool_action(user_text);
    let mut forced_retry = false;
    let mut use_stream = true;
    let mut tools_executed = Vec::new();
    let mut final_raw = String::new();
    let mut already_spoken = false;

    for _hop in 0..12 {
        let mut text_out = String::new();
        let mut blocks: Vec<Value> = Vec::new();
        let mut tool_uses: Vec<(String, String, Value)> = Vec::new();
        let mut stream_spoke = false;
        let mut hop_ok = false;

        for _compat_attempt in 0..2 {
            let do_stream = use_stream && !(forced_retry && tools_executed.is_empty());
            let mut body = json!({
                "model": model,
                "max_tokens": 1024,
                "system": system_prompt,
                "messages": messages,
                "tools": tools,
                "stream": do_stream
            });
            if forced_retry && tools_executed.is_empty() {
                body["tool_choice"] = json!({ "type": "any" });
            }
            let resp = client
                .post(&endpoint)
                .timeout(Duration::from_secs(60))
                .header("x-api-key", &api_key)
                .header("anthropic-version", "2023-06-01")
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("Anthropic request failed: {e}"))?;

            if resp.status().is_success() {
                if do_stream {
                    let allow_emit = !action_intent || !tools_executed.is_empty();
                    let (t, b, tus, spoke) =
                        read_anthropic_sse_stream(app, resp, allow_emit, &cfg.voice_style).await?;
                    text_out = t;
                    blocks = b;
                    tool_uses = tus;
                    stream_spoke = spoke;
                } else {
                    let val: Value = resp.json().await.map_err(|e| e.to_string())?;
                    blocks = val
                        .get("content")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();
                    let (t, tus) = parse_anthropic_non_stream_blocks(&blocks);
                    text_out = t;
                    tool_uses = tus;
                    stream_spoke = false;
                }
                hop_ok = true;
                break;
            }

            let status = resp.status();
            let err_txt = resp.text().await.unwrap_or_default();
            if do_stream
                && (status.as_u16() == 400 || status.as_u16() == 422)
                && err_txt.to_lowercase().contains("stream")
            {
                use_stream = false;
                continue;
            }
            return Err(format!(
                "Anthropic HTTP {status}: {}",
                truncate_chars(&err_txt, 220)
            ));
        }

        if !hop_ok {
            return Err("Không nhận được phản hồi hợp lệ từ Anthropic API.".into());
        }
        if stream_spoke {
            already_spoken = true;
        }

        if action_intent && tools_executed.is_empty() && tool_uses.is_empty() && !forced_retry {
            forced_retry = true;
            continue;
        }
        if tool_uses.is_empty() {
            final_raw = text_out;
            break;
        }

        messages.push(json!({ "role": "assistant", "content": blocks }));
        let mut result_blocks = Vec::new();
        for (tu_id, fname, fargs) in tool_uses {
            let tr = execute_tool(app, tool_ctx, cfg.confirm_sensitive_actions, &fname, &fargs).await;
            if tr.error.as_deref() == Some("AWAITING_VOICE_CONFIRMATION") {
                if let Some(pending) = tool_ctx.safety.peek_pending_voice_action() {
                    return Ok(build_pending_confirm_result(cfg, &pending, tools_executed));
                }
            }
            tools_executed.push(fname.clone());
            let raw_json = serde_json::to_string(&json!({
                "ok": tr.ok,
                "data": tr.data,
                "error": tr.error
            }))
            .unwrap_or_else(|_| "{}".into());
            let content_str = truncate_chars(&raw_json, 6000);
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
    let start = Instant::now();
    match http_client()
        .post(&endpoint)
        .timeout(Duration::from_secs(12))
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
            message: format!(
                "Kết nối Claude thành công ({} ms) · {model}",
                start.elapsed().as_millis()
            ),
            model: Some(model.to_string()),
        },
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
            message: format!("Không kết nối được Anthropic: {e}"),
            model: Some(model.to_string()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::AnthropicSseAccumulator;
    use serde_json::json;

    #[test]
    fn test_anthropic_sse_text_delta_stream() {
        let mut acc = AnthropicSseAccumulator::new();
        assert_eq!(
            acc.feed_data(
                r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#
            ),
            None
        );
        assert_eq!(
            acc.feed_data(
                r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"天机已就绪。"}}"#
            )
            .as_deref(),
            Some("天机已就绪。")
        );
        assert_eq!(
            acc.feed_data(
                r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":" ||VI|| Thiên Cơ đã sẵn sàng."}}"#
            )
            .as_deref(),
            Some(" ||VI|| Thiên Cơ đã sẵn sàng.")
        );
        assert_eq!(acc.feed_data(r#"{"type":"message_stop"}"#), None);
        assert!(!acc.has_tool_use());
        let (full, blocks, tool_uses) = acc.finish();
        assert_eq!(full, "天机已就绪。 ||VI|| Thiên Cơ đã sẵn sàng.");
        assert_eq!(blocks.len(), 1);
        assert!(tool_uses.is_empty());
    }

    #[test]
    fn test_anthropic_sse_mixed_text_and_tool_use_stream() {
        let mut acc = AnthropicSseAccumulator::new();
        acc.feed_data(
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
        );
        acc.feed_data(
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Để ta mở nhạc. "}}"#,
        );
        acc.feed_data(
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_01","name":"play_youtube"}}"#,
        );
        acc.feed_data(
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"query\":"}}"#,
        );
        acc.feed_data(
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"\"Có Mình Và Ta\"}"}}"#,
        );
        assert!(acc.has_tool_use());
        let (full, blocks, tool_uses) = acc.finish();
        assert_eq!(full, "Để ta mở nhạc. ");
        assert_eq!(blocks.len(), 2);
        assert_eq!(tool_uses.len(), 1);
        assert_eq!(tool_uses[0].0, "toolu_01");
        assert_eq!(tool_uses[0].1, "play_youtube");
        assert_eq!(tool_uses[0].2, json!({ "query": "Có Mình Và Ta" }));
    }
}
