use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::{HeaderValue, COOKIE, ORIGIN, USER_AGENT};
use tokio_tungstenite::tungstenite::Message;
use uuid::Uuid;

const TRUSTED_CLIENT_TOKEN: &str = "6A5AA1D4EAFF4E9FB37E23D68491D6F4";
const SEC_MS_GEC_VERSION: &str = "1-159.0.4402.55";
const CHROMIUM_FULL_VERSION: &str = "159.0.0.0";
const WSS_BASE: &str = "wss://api.msedgeservices.com/tts/cognitiveservices/websocket/v1";

static THINK_RX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?is)<think>[\s\S]*?</think>").unwrap());
static EMOTION_RX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)\[emotion:[^\]]*\]").unwrap());
static URL_RX: Lazy<Regex> = Lazy::new(|| Regex::new(r"https?://\S+").unwrap());
static MD_RX: Lazy<Regex> = Lazy::new(|| Regex::new(r"[`*_#>~]+").unwrap());

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechSynthesisResult {
    pub audio_base64: String,
    pub mime_type: String,
    pub used_voice: String,
}

pub fn has_cjk(s: &str) -> bool {
    s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
}

pub fn generate_sec_ms_gec(unix_secs: u64) -> String {
    let ticks = unix_secs + 11_644_473_600;
    let rounded = ticks - (ticks % 300);
    let windows_ticks = rounded as u128 * 10_000_000u128;
    let input = format!("{windows_ticks}{TRUSTED_CLIENT_TOKEN}");
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02X}")).collect()
}

pub fn escape_xml(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn clean_text_for_speech(raw: &str, voice_style: &str) -> String {
    let no_think = THINK_RX.replace_all(raw, "");
    let no_em = EMOTION_RX.replace_all(&no_think, "");

    // Cut off strictly at any bilingual separator
    let mut spoken = no_em.as_ref();
    for sep in ["||VI||", "||", "|", "\nDịch:", "Dịch:", "\nVI:", "(Dịch"] {
        if let Some(idx) = spoken.find(sep) {
            spoken = &spoken[..idx];
        }
    }
    let no_url = URL_RX.replace_all(spoken, "");
    let no_md = MD_RX.replace_all(&no_url, " ");

    // Pure Chinese lock: mathematically impossible to read Vietnamese/Latin lines aloud!
    if voice_style == "guofeng_zh" {
        let kept: Vec<String> = no_md
            .split(|c: char| matches!(c, '\n' | '\r'))
            .map(|line| line.trim())
            .filter(|line| !line.is_empty() && has_cjk(line))
            .map(|line| {
                // Keep CJK & Chinese punctuation only if mixed Latin leaked onto the same line
                line.chars()
                    .filter(|c| !c.is_ascii_alphabetic() && !matches!(c, 'À'..='ỹ'))
                    .collect::<String>()
            })
            .map(|s| s.trim().to_string())
            .filter(|s| has_cjk(s))
            .collect();
        return kept
            .join(" ")
            .replace('_', " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
    }

    no_md
        .replace('_', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn resolve_edge_voice(voice_pref: &str) -> &'static str {
    match voice_pref.trim() {
        "zh-CN-XiaoyiNeural" => "zh-CN-XiaoyiNeural",
        "vi-VN-HoaiMyNeural" => "vi-VN-HoaiMyNeural",
        // Strictly female Xiaoxiao default
        _ => "zh-CN-XiaoxiaoNeural",
    }
}

pub fn resolve_speech_payload(
    raw_text: &str,
    voice_pref: &str,
    voice_style: &str,
) -> Option<(String, &'static str, &'static str)> {
    let cleaned = clean_text_for_speech(raw_text, voice_style);
    if !cleaned.is_empty() {
        let used_voice = resolve_edge_voice(voice_pref);
        let ssml_lang = if used_voice.starts_with("vi-") {
            "vi-VN"
        } else {
            "zh-CN"
        };
        return Some((cleaned, used_voice, ssml_lang));
    }
    if voice_style == "guofeng_zh" {
        let fallback = clean_text_for_speech(raw_text, "guofeng_vi");
        if !fallback.is_empty() {
            return Some((fallback, "vi-VN-HoaiMyNeural", "vi-VN"));
        }
    }
    None
}

pub async fn synthesize_edge_speech(
    raw_text: &str,
    voice_pref: &str,
    voice_style: &str,
) -> Result<SpeechSynthesisResult, String> {
    let Some((cleaned, used_voice, ssml_lang)) =
        resolve_speech_payload(raw_text, voice_pref, voice_style)
    else {
        return Err("Empty text for speech synthesis".into());
    };

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let gec = generate_sec_ms_gec(now_secs);
    let conn_id = Uuid::new_v4().simple().to_string();
    let url = format!(
        "{WSS_BASE}?Ocp-Apim-Subscription-Key={TRUSTED_CLIENT_TOKEN}&Sec-MS-GEC={gec}&Sec-MS-GEC-Version={SEC_MS_GEC_VERSION}&ConnectionId={conn_id}"
    );

    let mut req = url
        .into_client_request()
        .map_err(|e| format!("Invalid Edge TTS request URL: {e}"))?;
    let muid = Uuid::new_v4().simple().to_string().to_uppercase();
    let ua = format!(
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{CHROMIUM_FULL_VERSION} Safari/537.36 Edg/{CHROMIUM_FULL_VERSION}"
    );
    let headers = req.headers_mut();
    headers.insert("Pragma", HeaderValue::from_static("no-cache"));
    headers.insert("Cache-Control", HeaderValue::from_static("no-cache"));
    headers.insert(
        ORIGIN,
        HeaderValue::from_static("chrome-extension://jdiccldimpdaibmpdkjnbmckianbfold"),
    );
    headers.insert(
        USER_AGENT,
        HeaderValue::from_str(&ua).map_err(|e| e.to_string())?,
    );
    headers.insert(
        COOKIE,
        HeaderValue::from_str(&format!("MUID={muid}")).map_err(|e| e.to_string())?,
    );

    let (ws_stream, _) = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        connect_async(req),
    )
    .await
    .map_err(|_| "Edge TTS WebSocket connect timeout".to_string())?
    .map_err(|e| format!("Edge TTS WebSocket connect failed: {e}"))?;

    let (mut write, mut read) = ws_stream.split();
    let ts = Utc::now().to_rfc2822();

    let speech_cfg = format!(
        "X-Timestamp:{ts}\r\nContent-Type:application/json; charset=utf-8\r\nPath:speech.config\r\n\r\n{{\"context\":{{\"synthesis\":{{\"audio\":{{\"metadataoptions\":{{\"sentenceBoundaryEnabled\":false,\"wordBoundaryEnabled\":false}},\"outputFormat\":\"audio-24khz-48kbitrate-mono-mp3\"}}}}}}}}"
    );
    write
        .send(Message::Text(speech_cfg.into()))
        .await
        .map_err(|e| format!("Edge TTS config send failed: {e}"))?;

    let req_id = Uuid::new_v4().simple().to_string();
    let escaped = escape_xml(&cleaned);
    let ssml = format!(
        "X-RequestId:{req_id}\r\nContent-Type:application/ssml+xml\r\nX-Timestamp:{ts}\r\nPath:ssml\r\n\r\n<speak version=\"1.0\" xmlns=\"http://www.w3.org/2001/10/synthesis\" xmlns:mstts=\"https://www.w3.org/2001/mstts\" xml:lang=\"{ssml_lang}\"><voice name=\"{used_voice}\"><prosody pitch=\"+0Hz\" rate=\"-4%\" volume=\"+0%\">{escaped}</prosody></voice></speak>"
    );
    write
        .send(Message::Text(ssml.into()))
        .await
        .map_err(|e| format!("Edge TTS SSML send failed: {e}"))?;

    let mut mp3_bytes: Vec<u8> = Vec::with_capacity(16 * 1024);
    let read_res = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        while let Some(msg) = read.next().await {
            match msg {
                Ok(Message::Binary(data)) => {
                    if data.len() >= 2 {
                        let header_len = u16::from_be_bytes([data[0], data[1]]) as usize;
                        if data.len() > 2 + header_len {
                            let header = String::from_utf8_lossy(&data[2..2 + header_len]);
                            if header.contains("Path:audio") {
                                mp3_bytes.extend_from_slice(&data[2 + header_len..]);
                            }
                        }
                    }
                }
                Ok(Message::Text(txt)) => {
                    if txt.contains("Path:turn.end") {
                        break;
                    }
                }
                Ok(Message::Close(_)) => break,
                Err(e) => return Err(format!("Edge TTS stream error: {e}")),
                _ => {}
            }
        }
        Ok(())
    })
    .await;

    let _ = write.close().await;
    match read_res {
        Ok(Ok(())) => {}
        Ok(Err(e)) => return Err(e),
        Err(_) => {
            if mp3_bytes.is_empty() {
                return Err("Edge TTS synthesis timeout".into());
            }
        }
    }

    if mp3_bytes.is_empty() {
        return Err("Edge TTS returned empty audio".into());
    }

    Ok(SpeechSynthesisResult {
        audio_base64: BASE64.encode(&mp3_bytes),
        mime_type: "audio/mpeg".to_string(),
        used_voice: used_voice.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sec_ms_gec_and_clean_text() {
        let g1 = generate_sec_ms_gec(1_700_000_100);
        let g2 = generate_sec_ms_gec(1_700_000_120);
        assert_eq!(g1.len(), 64);
        assert_eq!(g1, g2);
        assert_eq!(
            clean_text_for_speech("<think>abc</think>[emotion:happy] **天机** ||VI|| Thiên Cơ", "guofeng_zh"),
            "天机"
        );
        assert_eq!(
            clean_text_for_speech("[emotion:gentle] 谨遵主命。\nTuân lệnh chủ nhân.", "guofeng_zh"),
            "谨遵主命。"
        );
        assert_eq!(clean_text_for_speech("Chỉ có tiếng Việt thôi", "guofeng_zh"), "");
        assert_eq!(
            resolve_speech_payload(
                "Đã mở Chrome cho chủ nhân.",
                "zh-CN-XiaoxiaoNeural",
                "guofeng_zh"
            ),
            Some((
                "Đã mở Chrome cho chủ nhân.".to_string(),
                "vi-VN-HoaiMyNeural",
                "vi-VN"
            ))
        );
        assert_eq!(escape_xml("<a>&\"b\""), "&lt;a&gt;&amp;&quot;b&quot;");
        assert_eq!(resolve_edge_voice("zh-CN-YunxiNeural"), "zh-CN-XiaoxiaoNeural");
    }

    #[tokio::test]
    #[ignore]
    async fn live_test_xiaoxiao_tts() {
        let res = synthesize_edge_speech("天机系统已就绪，请主人吩咐。", "zh-CN-XiaoxiaoNeural", "guofeng_zh")
            .await
            .expect("Edge TTS live failed");
        let bytes = BASE64.decode(res.audio_base64).unwrap();
        println!("Synthesized Xiaoxiao MP3 bytes: {}", bytes.len());
        assert!(bytes.len() > 5000);
    }
}
