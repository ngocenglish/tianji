use super::openai::normalize_openai_base_url;
use super::prompt::strip_thinking_tags;
use crate::config::StoredConfig;
use crate::util::{http_client, truncate_chars};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};
use std::time::Duration;

static PAIR_RX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"[\(\[]\s*(\d{1,4}(?:\.\d+)?)\s*,\s*(\d{1,4}(?:\.\d+)?)\s*[\)\]]").unwrap());
static FENCE_JSON_RX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?is)```(?:json)?\s*([\s\S]*?)\s*```").unwrap());

#[derive(Debug, Clone)]
pub struct GroundPoint {
    pub x: f64,
    pub y: f64,
    pub label: String,
    pub provider: String,
}

fn clamp_coord(v: f64) -> f64 {
    if v >= 0.0 && v <= 1.0 {
        (v * 1000.0).clamp(0.0, 1000.0)
    } else {
        v.clamp(0.0, 1000.0)
    }
}

pub fn parse_grounding_coords(raw: &str) -> Result<(f64, f64, String), String> {
    let clean = strip_thinking_tags(raw);
    let candidate = FENCE_JSON_RX
        .captures(&clean)
        .and_then(|c| c.get(1).map(|m| m.as_str().trim().to_string()))
        .unwrap_or_else(|| clean.clone());

    let json_slice = if let (Some(s), Some(e)) = (candidate.find('{'), candidate.rfind('}')) {
        if e > s {
            &candidate[s..=e]
        } else {
            candidate.as_str()
        }
    } else {
        candidate.as_str()
    };

    if let Ok(val) = serde_json::from_str::<Value>(json_slice) {
        if val.get("found").and_then(|v| v.as_bool()) == Some(false) {
            let reason = val
                .get("reason")
                .or_else(|| val.get("label"))
                .and_then(|v| v.as_str())
                .unwrap_or("Không tìm thấy phần tử phù hợp trên màn hình.");
            return Err(reason.to_string());
        }
        let label = val
            .get("label")
            .and_then(|v| v.as_str())
            .unwrap_or("target")
            .to_string();
        if let (Some(x), Some(y)) = (
            val.get("x").and_then(|v| v.as_f64()),
            val.get("y").and_then(|v| v.as_f64()),
        ) {
            return Ok((clamp_coord(x), clamp_coord(y), label));
        }
        if let Some(arr) = val.get("bbox").and_then(|v| v.as_array()) {
            if arr.len() >= 4 {
                if let (Some(x1), Some(y1), Some(x2), Some(y2)) = (
                    arr[0].as_f64(),
                    arr[1].as_f64(),
                    arr[2].as_f64(),
                    arr[3].as_f64(),
                ) {
                    return Ok((
                        clamp_coord((x1 + x2) / 2.0),
                        clamp_coord((y1 + y2) / 2.0),
                        label,
                    ));
                }
            }
        }
        if let Some(arr) = val.get("box_2d").and_then(|v| v.as_array()) {
            if arr.len() >= 4 {
                if let (Some(y1), Some(x1), Some(y2), Some(x2)) = (
                    arr[0].as_f64(),
                    arr[1].as_f64(),
                    arr[2].as_f64(),
                    arr[3].as_f64(),
                ) {
                    return Ok((
                        clamp_coord((x1 + x2) / 2.0),
                        clamp_coord((y1 + y2) / 2.0),
                        label,
                    ));
                }
            }
        }
    }

    if let Some(cap) = PAIR_RX.captures(&clean) {
        let x = cap[1].parse::<f64>().unwrap_or(-1.0);
        let y = cap[2].parse::<f64>().unwrap_or(-1.0);
        if x >= 0.0 && y >= 0.0 {
            return Ok((clamp_coord(x), clamp_coord(y), "visual_target".into()));
        }
    }

    Err(format!(
        "Grounder không trả về tọa độ hợp lệ: {}",
        truncate_chars(&clean, 140)
    ))
}

fn grounding_prompt(target_description: &str) -> String {
    format!(
        "Hãy tìm CHÍNH XÁC vị trí trung tâm của phần tử giao diện sau trên ảnh chụp màn hình: \"{target_description}\".\n\
         Hệ tọa độ chuẩn hóa 0..1000 theo chiều ngang x (trái=0, phải=1000) và dọc y (trên=0, dưới=1000).\n\
         CHỈ trả về đúng 1 JSON hợp lệ (không giải thích thêm):\n\
         {{\"found\": true, \"x\": 500, \"y\": 320, \"label\": \"tên ngắn\"}}\n\
         Nếu thực sự không thấy trên màn hình, trả: {{\"found\": false, \"reason\": \"không thấy\"}}."
    )
}

async fn ground_via_openai_compatible(
    base_url: &str,
    api_key: &str,
    model: &str,
    target_description: &str,
    screen_b64: &str,
) -> Result<GroundPoint, String> {
    let norm = normalize_openai_base_url(base_url);
    let endpoint = format!("{norm}/chat/completions");
    let mut req = http_client()
        .post(&endpoint)
        .timeout(Duration::from_secs(30))
        .json(&json!({
            "model": model,
            "temperature": 0.0,
            "max_tokens": 160,
            "messages": [{
                "role": "user",
                "content": [
                    { "type": "text", "text": grounding_prompt(target_description) },
                    { "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{screen_b64}") } }
                ]
            }]
        }));
    if !api_key.is_empty() {
        req = req.bearer_auth(api_key);
    }
    if norm.to_lowercase().contains("openrouter.ai") {
        req = req.header("X-Title", "TianJi");
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Cloud Grounder request failed: {e}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let err_txt = resp.text().await.unwrap_or_default();
        return Err(format!(
            "Grounder HTTP {status}: {}",
            truncate_chars(&err_txt, 180)
        ));
    }
    let val: Value = resp.json().await.map_err(|e| e.to_string())?;
    let raw = val
        .pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let (x, y, label) = parse_grounding_coords(raw)?;
    Ok(GroundPoint {
        x,
        y,
        label,
        provider: format!("openai_vision:{model}"),
    })
}

async fn ground_via_gemini(
    api_key: &str,
    model: &str,
    target_description: &str,
    screen_b64: &str,
) -> Result<GroundPoint, String> {
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent?key={api_key}"
    );
    let resp = http_client()
        .post(&url)
        .timeout(Duration::from_secs(30))
        .json(&json!({
            "contents": [{
                "role": "user",
                "parts": [
                    { "text": grounding_prompt(target_description) },
                    { "inlineData": { "mimeType": "image/jpeg", "data": screen_b64 } }
                ]
            }],
            "generationConfig": { "temperature": 0.0 }
        }))
        .send()
        .await
        .map_err(|e| format!("Gemini Grounder failed: {e}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let err_txt = resp.text().await.unwrap_or_default();
        return Err(format!(
            "Gemini Grounder HTTP {status}: {}",
            truncate_chars(&err_txt, 180)
        ));
    }
    let val: Value = resp.json().await.map_err(|e| e.to_string())?;
    let raw = val
        .pointer("/candidates/0/content/parts/0/text")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let (x, y, label) = parse_grounding_coords(raw)?;
    Ok(GroundPoint {
        x,
        y,
        label,
        provider: format!("gemini:{model}"),
    })
}

async fn ground_via_anthropic(
    cfg: &StoredConfig,
    target_description: &str,
    screen_b64: &str,
) -> Result<GroundPoint, String> {
    let api_key = cfg.effective_anthropic_key();
    let base = cfg.anthropic_base_url.trim().trim_end_matches('/');
    let base = if base.is_empty() {
        crate::config::DEFAULT_ANTHROPIC_BASE_URL
    } else {
        base
    };
    let model = if cfg.anthropic_model.trim().is_empty() {
        crate::config::DEFAULT_ANTHROPIC_MODEL
    } else {
        cfg.anthropic_model.trim()
    };
    let resp = http_client()
        .post(format!("{base}/v1/messages"))
        .timeout(Duration::from_secs(30))
        .header("x-api-key", &api_key)
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": model,
            "max_tokens": 160,
            "messages": [{
                "role": "user",
                "content": [
                    { "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": screen_b64 } },
                    { "type": "text", "text": grounding_prompt(target_description) }
                ]
            }]
        }))
        .send()
        .await
        .map_err(|e| format!("Anthropic Grounder failed: {e}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let err_txt = resp.text().await.unwrap_or_default();
        return Err(format!(
            "Anthropic Grounder HTTP {status}: {}",
            truncate_chars(&err_txt, 180)
        ));
    }
    let val: Value = resp.json().await.map_err(|e| e.to_string())?;
    let raw = val
        .pointer("/content/0/text")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let (x, y, label) = parse_grounding_coords(raw)?;
    Ok(GroundPoint {
        x,
        y,
        label,
        provider: format!("anthropic:{model}"),
    })
}

/// Strictly Cloud-API Visual Grounder (UI-TARS-1.5 / Qwen-VL / Gemini / Claude).
/// Uses zero local CPU/GPU model inference.
pub async fn ground_visual_target(
    cfg: &StoredConfig,
    target_description: &str,
    screen_b64: &str,
) -> Result<GroundPoint, String> {
    if !cfg.grounder_base_url.trim().is_empty() && !cfg.grounder_model.trim().is_empty() {
        let key = {
            let k = cfg.effective_grounder_key();
            if k.is_empty() {
                cfg.effective_openai_key()
            } else {
                k
            }
        };
        return ground_via_openai_compatible(
            &cfg.grounder_base_url,
            &key,
            &cfg.grounder_model,
            target_description,
            screen_b64,
        )
        .await;
    }

    if cfg.llm_provider == "openai_compatible"
        && cfg.openai_supports_vision
        && !cfg.effective_openai_key().is_empty()
    {
        return ground_via_openai_compatible(
            &cfg.openai_base_url,
            &cfg.effective_openai_key(),
            &cfg.openai_model,
            target_description,
            screen_b64,
        )
        .await;
    }

    let gem_key = cfg.effective_gemini_key();
    if !gem_key.is_empty() {
        let gem_model = if cfg.gemini_model.trim().is_empty() {
            crate::config::DEFAULT_GEMINI_MODEL
        } else {
            cfg.gemini_model.trim()
        };
        return ground_via_gemini(&gem_key, gem_model, target_description, screen_b64).await;
    }

    if cfg.anthropic_supports_vision && !cfg.effective_anthropic_key().is_empty() {
        return ground_via_anthropic(cfg, target_description, screen_b64).await;
    }

    Err("Chưa có Cloud Vision/Grounder API Key để định vị nút đồ họa (hãy bật Vision hoặc cấu hình Cloud Grounder / Gemini API Key tại tab Linh Thạch).".into())
}

#[cfg(test)]
mod tests {
    use super::parse_grounding_coords;

    #[test]
    fn test_parse_grounding_coords_formats() {
        let (x, y, lbl) =
            parse_grounding_coords(r#"{"found": true, "x": 412, "y": 885, "label": "Nút Gửi"}"#)
                .unwrap();
        assert_eq!((x, y, lbl.as_str()), (412.0, 885.0, "Nút Gửi"));

        let err = parse_grounding_coords(r#"{"found": false, "reason": "Không thấy nút"}"#);
        assert!(err.is_err());

        let (x2, y2, _) = parse_grounding_coords("<think>scan...</think>\nclick (640, 210)").unwrap();
        assert_eq!((x2, y2), (640.0, 210.0));

        let (x3, y3, _) =
            parse_grounding_coords(r#"```json
{"found":true,"bbox":[100,200,300,400],"label":"icon"}
```"#)
            .unwrap();
        assert_eq!((x3, y3), (200.0, 300.0));
    }
}
