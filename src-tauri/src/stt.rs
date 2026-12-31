use crate::audio_dsp::{pcm16_le_to_f32, sherpa_bin_dir, sherpa_dir, silero_model_path};
use crate::config::{tianji_data_dir, StoredConfig};
use crate::util::{http_client, truncate_chars};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use flate2::read::GzDecoder;
use futures_util::{SinkExt, StreamExt};
use reqwest::multipart;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::net::TcpStream;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const WHISPER_PORT: u16 = 18178;
const ZIPFORMER_PORT: u16 = 18177;

const TINYASR_VI_URL: &str =
    "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/vi.tzf.gz";
const TINYASR_VI_SHA256: &str =
    "57435cb0ccc03aabd571b15fe550dcb5474f7abc75d4e7f541aaa7d5cf6d25fe";
const TINYASR_VAD_URL: &str =
    "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/silero_vad.onnx.gz";
const TINYASR_VAD_SHA256: &str =
    "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSttStatus {
    pub available: bool,
    pub running: bool,
    pub engine: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_name: Option<String>,
    pub vad_available: bool,
    pub rnnoise_available: bool,
    pub tinyasr_available: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSttResult {
    pub text: String,
    pub engine: String,
}

struct ServerHandles {
    whisper_child: Option<Child>,
    whisper_model: String,
    zipformer_child: Option<Child>,
}

pub struct SttManager {
    state: Mutex<ServerHandles>,
    tinyasr_models: Mutex<Option<Arc<tinyasr::Models>>>,
}

impl Default for SttManager {
    fn default() -> Self {
        Self {
            state: Mutex::new(ServerHandles {
                whisper_child: None,
                whisper_model: String::new(),
                zipformer_child: None,
            }),
            tinyasr_models: Mutex::new(None),
        }
    }
}

pub fn stt_dir() -> PathBuf {
    tianji_data_dir().join("stt")
}

pub fn tinyasr_dir() -> PathBuf {
    stt_dir().join("tinyasr")
}

pub fn tinyasr_model_path() -> PathBuf {
    tinyasr_dir().join("vi.tzf")
}

pub fn tinyasr_vad_path() -> PathBuf {
    tinyasr_dir().join("silero_vad.onnx")
}

pub fn is_tinyasr_available() -> bool {
    tinyasr_model_path().exists() && tinyasr_vad_path().exists()
}

pub fn whisper_cuda_bin_path() -> PathBuf {
    stt_dir().join("cuda").join("whisper-server.exe")
}

pub fn whisper_cpu_bin_path() -> PathBuf {
    stt_dir().join("whisper-server.exe")
}

pub fn whisper_bin_path() -> PathBuf {
    if is_whisper_cuda() {
        return whisper_cuda_bin_path();
    }
    whisper_cpu_bin_path()
}

pub fn is_whisper_cuda() -> bool {
    whisper_cuda_bin_path().exists() && crate::hardware::can_use_cuda_whisper()
}

pub fn zipformer_model_dir() -> PathBuf {
    sherpa_dir().join("zipformer-vi-30M")
}

pub fn zipformer_ws_bin_path() -> PathBuf {
    sherpa_bin_dir().join("sherpa-onnx-offline-websocket-server.exe")
}

struct ZipformerFiles {
    encoder: PathBuf,
    decoder: PathBuf,
    joiner: PathBuf,
    tokens: PathBuf,
}

fn find_zipformer_files() -> Option<ZipformerFiles> {
    let dir = zipformer_model_dir();
    if !dir.exists() {
        return None;
    }
    let tokens = dir.join("tokens.txt");
    if !tokens.exists() {
        return None;
    }
    let mut encoder = None;
    let mut decoder = None;
    let mut joiner = None;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten() {
            let p = e.path();
            let name = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            if name.starts_with("encoder") && name.ends_with(".onnx") {
                if name.contains("int8") || encoder.is_none() {
                    encoder = Some(p);
                }
            } else if name.starts_with("decoder") && name.ends_with(".onnx") {
                if name.contains("int8") || decoder.is_none() {
                    decoder = Some(p);
                }
            } else if name.starts_with("joiner") && name.ends_with(".onnx") {
                if name.contains("int8") || joiner.is_none() {
                    joiner = Some(p);
                }
            }
        }
    }
    Some(ZipformerFiles {
        encoder: encoder?,
        decoder: decoder?,
        joiner: joiner?,
        tokens,
    })
}

pub fn is_zipformer_available() -> bool {
    zipformer_ws_bin_path().exists() && find_zipformer_files().is_some()
}

pub fn resolve_model_file(pref: &str) -> (&'static str, PathBuf) {
    let dir = stt_dir();
    let preferred = match pref {
        "accurate_turbo" => "ggml-large-v3-turbo-q5_0.bin",
        "phowhisper" => "ggml-PhoWhisper-small.bin",
        _ => "ggml-small-q5_1.bin",
    };
    let candidate = dir.join(preferred);
    if candidate.exists() {
        return (preferred, candidate);
    }
    for fallback in [
        "ggml-small-q5_1.bin",
        "ggml-PhoWhisper-small.bin",
        "ggml-large-v3-turbo-q5_0.bin",
    ] {
        let p = dir.join(fallback);
        if p.exists() {
            return (fallback, p);
        }
    }
    (preferred, candidate)
}

pub fn encode_pcm16_to_wav(pcm_le_bytes: &[u8], sample_rate: u32) -> Vec<u8> {
    let data_len = pcm_le_bytes.len() as u32;
    let byte_rate = sample_rate * 2;
    let mut wav = Vec::with_capacity(44 + pcm_le_bytes.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36u32 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.extend_from_slice(pcm_le_bytes);
    wav
}

/// Joins decoded `tinyasr::Word` tokens respecting `word.join`.
pub fn join_tinyasr_words(words: &[tinyasr::Word]) -> String {
    let mut out = String::new();
    for w in words {
        let t = w.text.trim();
        if t.is_empty() {
            continue;
        }
        if !out.is_empty() && !w.join {
            out.push(' ');
        }
        out.push_str(t);
    }
    out
}

/// Convert ALL-CAPS Zipformer Vietnamese output into readable lowercase text.
pub fn normalize_zipformer_case(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let has_lower = trimmed.chars().any(|c| c.is_lowercase());
    if !has_lower {
        trimmed.to_lowercase()
    } else {
        trimmed.to_string()
    }
}

/// Normalize common Vietnamese phonetic renderings of tech/media words output by local ASR.
pub fn normalize_vn_tech_terms(raw: &str) -> String {
    let mut s = raw.to_string();
    const REPLACEMENTS: &[(&str, &str)] = &[
        ("dưu túp", "YouTube"),
        ("giu túp", "YouTube"),
        ("diu túp", "YouTube"),
        ("du túp", "YouTube"),
        ("iu túp", "YouTube"),
        ("chờ rôm", "Chrome"),
        ("cờ rôm", "Chrome"),
        ("cơ rôm", "Chrome"),
        ("cờ rum", "Chrome"),
        ("cáp cắt", "CapCut"),
        ("cáp cất", "CapCut"),
        ("nếch bài", "next bài"),
        ("nét bài", "next bài"),
        ("đít cót", "Discord"),
        ("đít co", "Discord"),
        ("vê ét cốt", "VS Code"),
        ("vi ét cốt", "VS Code"),
    ];
    for (pat, repl) in REPLACEMENTS {
        if s.to_lowercase().contains(pat) {
            if let Ok(rx) = regex::Regex::new(&format!("(?i){}", regex::escape(pat))) {
                s = rx.replace_all(&s, *repl).to_string();
            }
        }
    }
    s
}

pub fn sanitize_stt_text(raw: &str) -> String {
    let mut text = raw.trim().to_string();
    if text.is_empty() {
        return String::new();
    }
    if text.matches('-').count() >= 3 {
        return String::new();
    }
    let lower = text.to_lowercase();
    for spam in [
        "[music]",
        "[âm nhạc]",
        "(blank audio)",
        "[blank_audio]",
        "[tiếng cười]",
        "[silence]",
        "cảm ơn các bạn đã xem video",
        "cảm ơn đã theo dõi",
        "hãy subscribe cho kênh",
        "đăng ký kênh",
        "ghiền mì gõ",
        "la la school",
        "thanks for watching",
        "thank you for watching",
    ] {
        if lower == spam || (lower.contains(spam) && lower.len() < spam.len() + 20) {
            return String::new();
        }
    }
    if (text.starts_with('[') && text.ends_with(']'))
        || (text.starts_with('(') && text.ends_with(')'))
    {
        return String::new();
    }
    let clean_words: Vec<String> = text
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| {
                matches!(
                    c,
                    ',' | '.' | '!' | '?' | ';' | ':' | '"' | '\'' | '(' | ')' | '[' | ']' | '-' | '—' | '…'
                )
            })
            .to_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect();

    if clean_words.len() >= 8 {
        for n in 1..=10 {
            if n * 3 > clean_words.len() {
                break;
            }
            let mut max_repeat = 1usize;
            let mut run = 1usize;
            let mut i = n;
            while i + n <= clean_words.len() {
                if clean_words[i - n..i] == clean_words[i..i + n] {
                    run += 1;
                    if run > max_repeat {
                        max_repeat = run;
                    }
                    i += n;
                } else {
                    run = 1;
                    i += 1;
                }
            }
            let limit = if n <= 2 { 4 } else { 3 };
            if max_repeat >= limit {
                return String::new();
            }
        }
    }

    if clean_words.len() >= 10 {
        let unique: HashSet<&str> = clean_words.iter().map(|s| s.as_str()).collect();
        if (unique.len() as f32 / clean_words.len() as f32) < 0.42 {
            return String::new();
        }
    }

    if clean_words.len() >= 14 {
        let mut bigrams: HashMap<(&str, &str), usize> = HashMap::new();
        for pair in clean_words.windows(2) {
            let cnt = bigrams.entry((pair[0].as_str(), pair[1].as_str())).or_insert(0);
            *cnt += 1;
            if *cnt >= 4 {
                return String::new();
            }
        }
    }
    text = text
        .trim_matches(|c: char| c == ' ' || c == '"' || c == '\'')
        .to_string();
    let norm_short = text.to_lowercase();
    if norm_short.chars().count() <= 2
        && !matches!(norm_short.as_str(), "mở" | "ok" | "có" | "ừ" | "tắt" | "đi" | "im")
    {
        return String::new();
    }
    text
}

impl SttManager {
    pub fn get_status(&self, cfg: &StoredConfig) -> LocalSttStatus {
        let tiny_ok = is_tinyasr_available();
        let zip_ok = is_zipformer_available();
        let whisper_bin = whisper_bin_path();
        let (model_name, model_path) = resolve_model_file(&cfg.stt_model);
        let whisper_ok = whisper_bin.exists() && model_path.exists();
        let vad_ok = silero_model_path().exists();

        let tiny_loaded = self
            .tinyasr_models
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false);
        let proc_running = self
            .state
            .lock()
            .map(|mut g| {
                let z_run = g
                    .zipformer_child
                    .as_mut()
                    .map(|c| c.try_wait().ok().flatten().is_none())
                    .unwrap_or(false);
                let w_run = g
                    .whisper_child
                    .as_mut()
                    .map(|c| c.try_wait().ok().flatten().is_none())
                    .unwrap_or(false);
                z_run || w_run
            })
            .unwrap_or(false);
        let running = tiny_loaded || proc_running;

        let hw = crate::hardware::detect_hardware_profile();
        let (active_model, msg) = if (cfg.stt_model == "tinyasr_vi" || cfg.stt_model == "auto") && tiny_ok {
            (
                "tinyasr-vi-int4".to_string(),
                format!(
                    "TinyASR Việt Nam (INT4 ~37 MB, pure-Rust, 0đ, dấu câu chuẩn) · {}",
                    hw.summary
                ),
            )
        } else if cfg.stt_model == "auto" {
            if zip_ok {
                (
                    "auto:zipformer-vi".to_string(),
                    format!("Tự động (Zipformer-30M-VI 6000h ~35ms, 0đ) · {}", hw.summary),
                )
            } else if is_whisper_cuda() && stt_dir().join("ggml-large-v3-turbo-q5_0.bin").exists() {
                (
                    "auto:cuda-turbo".to_string(),
                    format!("Tự động (CUDA Turbo + chống lặp) · {}", hw.summary),
                )
            } else if whisper_ok {
                (
                    format!("auto:whisper:{model_name}"),
                    format!("Tự động (Whisper CPU {model_name}) · {}", hw.summary),
                )
            } else {
                (
                    "none".to_string(),
                    "Chưa cài TinyASR tiếng Việt — nhấn 'Tải TinyASR tiếng Việt' bên dưới (~39 MB).".into(),
                )
            }
        } else if cfg.stt_model == "tinyasr_vi" {
            (
                "none".to_string(),
                "Chưa tải TinyASR Việt Nam — nhấn 'Tải TinyASR tiếng Việt (~39 MB)' bên dưới.".into(),
            )
        } else if cfg.stt_model == "zipformer_vi" && zip_ok {
            (
                "Zipformer-30M-RNNT-6000h".to_string(),
                "Zipformer-30M-RNNT-6000h (Việt Nam, ~46ms, 0đ) + RNNoise + Silero VAD".into(),
            )
        } else if cfg.stt_model == "gemini_flash" && !cfg.effective_gemini_key().is_empty() {
            (
                "gemini-2.5-flash-lite".to_string(),
                "Gemini 2.5 Flash Lite (lệnh) + TinyASR offline (wake)".into(),
            )
        } else if whisper_ok {
            (
                model_name.to_string(),
                format!("Whisper offline sẵn sàng ({model_name}) + chống lặp + RNNoise"),
            )
        } else {
            (
                "none".to_string(),
                "Chưa tìm thấy model STT trong %APPDATA%\\TianJi\\stt\\".into(),
            )
        };

        LocalSttStatus {
            available: tiny_ok || zip_ok || whisper_ok || !cfg.effective_gemini_key().is_empty(),
            running,
            engine: cfg.stt_model.clone(),
            model_name: Some(active_model),
            vad_available: vad_ok,
            rnnoise_available: true,
            tinyasr_available: tiny_ok,
            message: msg,
        }
    }

    fn ensure_tinyasr_models(&self) -> Result<Arc<tinyasr::Models>, String> {
        {
            let g = self
                .tinyasr_models
                .lock()
                .map_err(|_| "TinyASR lock poisoned")?;
            if let Some(ref m) = *g {
                return Ok(m.clone());
            }
        }
        let asr_path = tinyasr_model_path();
        let vad_path = tinyasr_vad_path();
        if !asr_path.exists() || !vad_path.exists() {
            return Err("Chưa cài model TinyASR (vi.tzf / silero_vad.onnx).".into());
        }
        let asr_bytes = std::fs::read(&asr_path)
            .map_err(|e| format!("Failed to read TinyASR model: {e}"))?;
        let vad_bytes = std::fs::read(&vad_path)
            .map_err(|e| format!("Failed to read TinyASR VAD: {e}"))?;
        let mut models = tinyasr::Models::load(tinyasr::Files {
            asr: &asr_bytes,
            vad: &vad_bytes,
        })
        .map_err(|e| format!("TinyASR load failed: {e}"))?;
        let threads = crate::hardware::detect_hardware_profile().recommended_threads;
        models.set_threads(threads);
        let arc = Arc::new(models);
        let mut g = self
            .tinyasr_models
            .lock()
            .map_err(|_| "TinyASR lock poisoned")?;
        *g = Some(arc.clone());
        Ok(arc)
    }

    async fn transcribe_tinyasr(
        &self,
        pcm_bytes: &[u8],
        mode: &str,
        _wake_phrases: &[String],
    ) -> Result<String, String> {
        let samples = pcm16_le_to_f32(pcm_bytes);
        if samples.len() < 1600 {
            return Ok(String::new());
        }
        let models = self.ensure_tinyasr_models()?;
        let beam = if mode == "wake" { 1 } else { 2 };

        tokio::task::spawn_blocking(move || {
            let tr = tinyasr::Transcription::new(&models, &samples, &["vi"], beam);
            let mut all_words = Vec::new();
            for piece in tr {
                all_words.extend(piece);
            }
            Ok(join_tinyasr_words(&all_words))
        })
        .await
        .map_err(|e| format!("TinyASR task failed: {e}"))?
    }

    async fn is_port_open(port: u16) -> bool {
        tokio::time::timeout(
            Duration::from_millis(250),
            TcpStream::connect(("127.0.0.1", port)),
        )
        .await
        .map(|r| r.is_ok())
        .unwrap_or(false)
    }

    async fn ensure_zipformer_server(&self) -> Result<(), String> {
        if Self::is_port_open(ZIPFORMER_PORT).await {
            return Ok(());
        }
        let bin = zipformer_ws_bin_path();
        let files = find_zipformer_files()
            .ok_or_else(|| "Thiếu model Zipformer-30M-VI trong %APPDATA%\\TianJi\\stt\\sherpa\\zipformer-vi-30M".to_string())?;
        if !bin.exists() {
            return Err("Thiếu sherpa-onnx-offline-websocket-server.exe".into());
        }

        {
            let mut g = self.state.lock().map_err(|_| "STT lock poisoned")?;
            if !is_whisper_cuda() {
                if let Some(mut wch) = g.whisper_child.take() {
                    let _ = wch.kill();
                    let _ = wch.wait();
                    g.whisper_model.clear();
                }
            }
            let alive = g
                .zipformer_child
                .as_mut()
                .map(|c| c.try_wait().ok().flatten().is_none())
                .unwrap_or(false);
            if !alive {
                let threads = crate::hardware::detect_hardware_profile().recommended_threads;
                let mut cmd = Command::new(&bin);
                cmd.current_dir(sherpa_bin_dir())
                    .args([
                        &format!("--tokens={}", files.tokens.to_string_lossy()),
                        &format!("--encoder={}", files.encoder.to_string_lossy()),
                        &format!("--decoder={}", files.decoder.to_string_lossy()),
                        &format!("--joiner={}", files.joiner.to_string_lossy()),
                        &format!("--num-threads={threads}"),
                        &format!("--port={ZIPFORMER_PORT}"),
                    ])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                #[cfg(windows)]
                cmd.creation_flags(0x0800_0000);
                let child = cmd
                    .spawn()
                    .map_err(|e| format!("Failed to spawn Zipformer WS server: {e}"))?;
                g.zipformer_child = Some(child);
            }
        }

        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline {
            if Self::is_port_open(ZIPFORMER_PORT).await {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(180)).await;
        }
        Err("Zipformer WebSocket server khởi động quá thời gian chờ.".into())
    }

    async fn transcribe_zipformer(&self, pcm_bytes: &[u8]) -> Result<String, String> {
        self.ensure_zipformer_server().await?;
        let samples = pcm16_le_to_f32(pcm_bytes);
        if samples.len() < 1600 {
            return Ok(String::new());
        }

        let (ws, _) = tokio::time::timeout(
            Duration::from_secs(5),
            connect_async(format!("ws://127.0.0.1:{ZIPFORMER_PORT}")),
        )
        .await
        .map_err(|_| "Zipformer WS connect timeout".to_string())?
        .map_err(|e| format!("Zipformer WS connect error: {e}"))?;

        let (mut write, mut read) = ws.split();

        let data_bytes = samples.len() * 4;
        let mut buf = Vec::with_capacity(8 + data_bytes);
        buf.extend_from_slice(&16_000i32.to_le_bytes());
        buf.extend_from_slice(&(data_bytes as i32).to_le_bytes());
        for s in samples {
            buf.extend_from_slice(&s.to_le_bytes());
        }

        for chunk in buf.chunks(10_240) {
            write
                .send(Message::Binary(chunk.to_vec().into()))
                .await
                .map_err(|e| format!("Zipformer WS send error: {e}"))?;
        }

        let raw_reply = tokio::time::timeout(Duration::from_secs(8), async {
            while let Some(msg) = read.next().await {
                match msg {
                    Ok(Message::Text(txt)) => return Ok(txt.to_string()),
                    Ok(Message::Close(_)) => break,
                    Err(e) => return Err(format!("Zipformer WS recv error: {e}")),
                    _ => {}
                }
            }
            Ok(String::new())
        })
        .await
        .map_err(|_| "Zipformer WS recv timeout".to_string())??;

        let _ = write.send(Message::Text("Done".into())).await;
        let _ = write.close().await;

        let extracted = if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw_reply) {
            v.get("text")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string()
        } else {
            raw_reply
        };
        Ok(normalize_zipformer_case(&extracted))
    }

    async fn is_whisper_healthy() -> bool {
        http_client()
            .get(format!("http://127.0.0.1:{WHISPER_PORT}/health"))
            .timeout(Duration::from_millis(450))
            .send()
            .await
            .map(|r| r.status().is_success())
            .unwrap_or(false)
    }

    async fn spawn_whisper_binary(
        &self,
        bin: &Path,
        model_name: &str,
        model_path: &Path,
        threads: usize,
    ) -> Result<(), String> {
        {
            let mut g = self.state.lock().map_err(|_| "STT lock poisoned")?;
            if !is_whisper_cuda() {
                if let Some(mut zch) = g.zipformer_child.take() {
                    let _ = zch.kill();
                    let _ = zch.wait();
                }
            }
            let mut cmd = Command::new(bin);
            if let Some(parent) = bin.parent() {
                cmd.current_dir(parent);
            }
            cmd.args([
                "-m",
                &model_path.to_string_lossy(),
                "--host",
                "127.0.0.1",
                "--port",
                &WHISPER_PORT.to_string(),
                "-t",
                &threads.to_string(),
                "-l",
                "vi",
                "-bs",
                "1",
                "-bo",
                "1",
                "-mc",
                "0",
                "-et",
                "2.2",
                "-nth",
                "0.6",
                "-nf",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
            #[cfg(windows)]
            cmd.creation_flags(0x0800_0000);
            let child = cmd
                .spawn()
                .map_err(|e| format!("Failed to spawn whisper-server: {e}"))?;
            g.whisper_child = Some(child);
            g.whisper_model = model_name.to_string();
        }

        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline {
            if Self::is_whisper_healthy().await {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        if let Ok(mut g) = self.state.lock() {
            if let Some(mut ch) = g.whisper_child.take() {
                let _ = ch.kill();
                let _ = ch.wait();
            }
            g.whisper_model.clear();
        }
        Err("whisper-server khởi động quá thời gian chờ.".into())
    }

    async fn ensure_whisper_server(&self, model_name: &str, model_path: &Path) -> Result<(), String> {
        if Self::is_whisper_healthy().await {
            let need_switch = self
                .state
                .lock()
                .map(|g| {
                    g.whisper_child.is_some()
                        && !g.whisper_model.is_empty()
                        && g.whisper_model != model_name
                })
                .unwrap_or(false);
            if !need_switch {
                return Ok(());
            }
            if let Ok(mut g) = self.state.lock() {
                if let Some(mut ch) = g.whisper_child.take() {
                    let _ = ch.kill();
                    let _ = ch.wait();
                }
                g.whisper_model.clear();
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }

        if !model_path.exists() {
            return Err("Không tìm thấy model Whisper GGML.".into());
        }

        let threads = crate::hardware::detect_hardware_profile().recommended_threads;
        let cuda_bin = whisper_cuda_bin_path();
        let cpu_bin = whisper_cpu_bin_path();

        if is_whisper_cuda() && cuda_bin.exists() {
            match self
                .spawn_whisper_binary(&cuda_bin, model_name, model_path, threads)
                .await
            {
                Ok(()) => return Ok(()),
                Err(e) => {
                    eprintln!("[TianJi STT] CUDA whisper-server failed, falling back to CPU: {e}");
                }
            }
        }

        if cpu_bin.exists() {
            return self
                .spawn_whisper_binary(&cpu_bin, model_name, model_path, threads)
                .await;
        }

        Err("Không tìm thấy whisper-server.exe.".into())
    }

    async fn transcribe_gemini_flash(
        wav_bytes: &[u8],
        api_key: &str,
        wake_phrases: &[String],
    ) -> Result<String, String> {
        let hint = if wake_phrases.is_empty() {
            "Tiểu Cơ, Tiểu Linh".to_string()
        } else {
            wake_phrases.join(", ")
        };
        let prompt = format!(
            "Chép lại CHÍNH XÁC từng chữ người nói trong đoạn âm thanh này (chủ yếu tiếng Việt, có thể xen tiếng Anh như Chrome, YouTube, Next, Pause, VS Code, Notepad, League of Legends). Từ đánh thức có thể là: {hint}. Chỉ trả về đúng câu nói nguyên văn, không thêm giải thích hay dấu ngoặc. Nếu chỉ có tạp âm/im lặng, trả về chuỗi rỗng."
        );
        let payload = serde_json::json!({
            "contents": [{
                "parts": [
                    { "text": prompt },
                    {
                        "inlineData": {
                            "mimeType": "audio/wav",
                            "data": BASE64.encode(wav_bytes)
                        }
                    }
                ]
            }],
            "generationConfig": {
                "temperature": 0.0,
                "maxOutputTokens": 120
            }
        });
        let client = http_client();
        for model in ["gemini-2.5-flash-lite", "gemini-2.5-flash"] {
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent?key={api_key}"
            );
            let resp = client
                .post(&url)
                .timeout(Duration::from_secs(10))
                .json(&payload)
                .send()
                .await
                .map_err(|e| format!("Gemini STT request failed: {e}"))?;
            if resp.status().as_u16() == 404 {
                continue;
            }
            if !resp.status().is_success() {
                let status = resp.status();
                let err_text = resp.text().await.unwrap_or_default();
                return Err(format!(
                    "Gemini STT HTTP {status}: {}",
                    truncate_chars(&err_text, 180)
                ));
            }
            let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
            let text = val
                .pointer("/candidates/0/content/parts/0/text")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            return Ok(text.trim().to_string());
        }
        Err("Không tìm thấy model Gemini STT khả dụng (404).".into())
    }

    async fn transcribe_whisper_http(
        &self,
        wav_bytes: Vec<u8>,
        model_name: &str,
        model_path: &Path,
        prompt: &str,
    ) -> Result<String, String> {
        self.ensure_whisper_server(model_name, model_path).await?;
        let part = multipart::Part::bytes(wav_bytes)
            .file_name("audio.wav")
            .mime_str("audio/wav")
            .map_err(|e| e.to_string())?;
        let form = multipart::Form::new()
            .part("file", part)
            .text("response_format", "json")
            .text("temperature", "0.0")
            .text("beam_size", "1")
            .text("best_of", "1")
            .text("prompt", prompt.to_string());
        let resp = http_client()
            .post(format!("http://127.0.0.1:{WHISPER_PORT}/inference"))
            .timeout(Duration::from_secs(20))
            .multipart(form)
            .send()
            .await
            .map_err(|e| format!("Whisper HTTP error: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Whisper HTTP {}", resp.status()));
        }
        let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
        Ok(val
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string())
    }

    pub async fn transcribe(
        &self,
        pcm16_base64: &str,
        mode: &str,
        wake_phrases: &[String],
        cfg: &StoredConfig,
    ) -> Result<LocalSttResult, String> {
        let pcm_bytes = BASE64
            .decode(pcm16_base64.trim())
            .map_err(|e| format!("Invalid PCM base64: {e}"))?;
        if pcm_bytes.len() < 3200 {
            return Ok(LocalSttResult {
                text: String::new(),
                engine: "too_short".into(),
            });
        }

        let wav = encode_pcm16_to_wav(&pcm_bytes, 16_000);
        let g_key = cfg.effective_gemini_key();

        // 1. Explicit Gemini cloud STT
        let use_gemini_explicit =
            mode == "command" && cfg.stt_model == "gemini_flash" && !g_key.is_empty();
        if use_gemini_explicit {
            if let Ok(raw) = Self::transcribe_gemini_flash(&wav, &g_key, wake_phrases).await {
                return Ok(LocalSttResult {
                    text: sanitize_stt_text(&raw),
                    engine: "gemini-flash-lite".into(),
                });
            }
        }

        // 2. PRIMARY: TinyASR Vietnamese INT4 (pure-Rust, ~37 MB, zero external servers)
        let prefer_tinyasr = mode == "wake"
            || cfg.stt_model == "tinyasr_vi"
            || cfg.stt_model == "auto"
            || cfg.stt_model == "gemini_flash";
        if prefer_tinyasr && is_tinyasr_available() {
            match self.transcribe_tinyasr(&pcm_bytes, mode, wake_phrases).await {
                Ok(raw) => {
                    let clean = normalize_vn_tech_terms(&sanitize_stt_text(&raw));
                    return Ok(LocalSttResult {
                        text: clean,
                        engine: "tinyasr-vi-int4".into(),
                    });
                }
                Err(e) => {
                    eprintln!("[TianJi STT] TinyASR failed, falling back: {e}");
                }
            }
        }

        // 3. Legacy Zipformer-30M-VI fallback
        let prefer_zipformer = mode == "wake"
            || cfg.stt_model == "auto"
            || cfg.stt_model == "zipformer_vi"
            || cfg.stt_model == "gemini_flash";
        if prefer_zipformer && is_zipformer_available() {
            match self.transcribe_zipformer(&pcm_bytes).await {
                Ok(raw) => {
                    let clean = normalize_vn_tech_terms(&sanitize_stt_text(&raw));
                    return Ok(LocalSttResult {
                        text: clean,
                        engine: "zipformer-vi-6000h".into(),
                    });
                }
                Err(e) => {
                    eprintln!("[TianJi STT] Zipformer failed, falling back to Whisper: {e}");
                }
            }
        }

        // 4. Explicit Whisper Large-v3-Turbo
        let cuda_ready =
            is_whisper_cuda() && stt_dir().join("ggml-large-v3-turbo-q5_0.bin").exists();
        if mode == "command" && cfg.stt_model == "accurate_turbo" {
            let (m_name, m_path) = resolve_model_file("accurate_turbo");
            if m_path.exists() {
                match self
                    .transcribe_whisper_http(wav.clone(), m_name, &m_path, "")
                    .await
                {
                    Ok(raw) => {
                        let clean = normalize_vn_tech_terms(&sanitize_stt_text(&raw));
                        return Ok(LocalSttResult {
                            text: clean,
                            engine: if cuda_ready {
                                format!("whisper-cuda:{m_name}")
                            } else {
                                format!("whisper:{m_name}")
                            },
                        });
                    }
                    Err(e) => {
                        eprintln!("[TianJi STT] Whisper turbo failed, falling back: {e}");
                    }
                }
            }
        }

        // 5. Fallback local Whisper server
        let (model_name, model_path) = resolve_model_file(if mode == "wake" {
            "fast_small"
        } else {
            &cfg.stt_model
        });
        let prompt = if mode == "wake" {
            wake_phrases.join(", ")
        } else {
            String::new()
        };
        let raw = self
            .transcribe_whisper_http(wav, model_name, &model_path, &prompt)
            .await?;
        let clean = normalize_vn_tech_terms(&sanitize_stt_text(&raw));
        Ok(LocalSttResult {
            text: clean,
            engine: format!("whisper:{model_name}"),
        })
    }

    pub fn shutdown(&self) {
        if let Ok(mut g) = self.state.lock() {
            if let Some(mut ch) = g.zipformer_child.take() {
                let _ = ch.kill();
                let _ = ch.wait();
            }
            if let Some(mut ch) = g.whisper_child.take() {
                let _ = ch.kill();
                let _ = ch.wait();
            }
            g.whisper_model.clear();
        }
        if let Ok(mut g) = self.tinyasr_models.lock() {
            *g = None;
        }
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Download, SHA-256 verify, and gunzip the pure-Rust TinyASR Vietnamese INT4 bundle (~39 MB total).
pub async fn install_universal_cpu_stt(app: &AppHandle) -> Result<String, String> {
    if is_tinyasr_available() {
        return Ok("Đã có sẵn TinyASR Việt Nam (vi.tzf + silero_vad.onnx — 0đ pure-Rust).".into());
    }

    let dir = tinyasr_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Không tạo được thư mục stt/tinyasr: {e}"))?;

    async fn download_verify_gunzip(
        app: &AppHandle,
        url: &str,
        expected_sha256: &str,
        dest: &Path,
        label: &str,
    ) -> Result<(), String> {
        let _ = app.emit("stt:install-progress", format!("Đang tải {label}..."));
        let resp = http_client()
            .get(url)
            .timeout(Duration::from_secs(180))
            .send()
            .await
            .map_err(|e| format!("Lỗi tải {label}: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Tải {label} thất bại (HTTP {})", resp.status()));
        }
        let gz_bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("Lỗi đọc dữ liệu {label}: {e}"))?;

        let actual_hash = sha256_hex(&gz_bytes);
        if !actual_hash.eq_ignore_ascii_case(expected_sha256) {
            return Err(format!(
                "Lỗi kiểm tra toàn vẹn SHA-256 cho {label} (nhận {actual_hash}, kỳ vọng {expected_sha256})."
            ));
        }

        let _ = app.emit("stt:install-progress", format!("Đang giải nén {label}..."));
        let dest_owned = dest.to_path_buf();
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            let mut decoder = GzDecoder::new(&gz_bytes[..]);
            let mut plain = Vec::new();
            decoder
                .read_to_end(&mut plain)
                .map_err(|e| format!("Lỗi giải nén gzip: {e}"))?;
            let tmp = dest_owned.with_extension("tmp");
            std::fs::write(&tmp, &plain).map_err(|e| format!("Lỗi ghi file tạm: {e}"))?;
            let _ = std::fs::remove_file(&dest_owned);
            std::fs::rename(&tmp, &dest_owned)
                .map_err(|e| format!("Lỗi lưu file đích: {e}"))?;
            Ok(())
        })
        .await
        .map_err(|e| e.to_string())??;
        Ok(())
    }

    if !tinyasr_vad_path().exists() {
        download_verify_gunzip(
            app,
            TINYASR_VAD_URL,
            TINYASR_VAD_SHA256,
            &tinyasr_vad_path(),
            "Silero VAD (1.9 MB)",
        )
        .await?;
    }

    if !tinyasr_model_path().exists() {
        download_verify_gunzip(
            app,
            TINYASR_VI_URL,
            TINYASR_VI_SHA256,
            &tinyasr_model_path(),
            "TinyASR Việt Nam INT4 (36.8 MB)",
        )
        .await?;
    }

    let _ = app.emit(
        "stt:install-progress",
        "Hoàn tất cài đặt TinyASR Việt Nam (pure-Rust, 0đ)!",
    );
    Ok("Đã cài xong TinyASR Việt Nam (vi.tzf + silero_vad.onnx — xác thực SHA-256 thành công, chạy 0đ trên mọi PC!).".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wav_header_case_and_hallucination_filter() {
        let pcm = vec![0u8; 320];
        let wav = encode_pcm16_to_wav(&pcm, 16_000);
        assert_eq!(wav.len(), 364);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(
            u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]),
            16_000
        );
        assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 16);

        assert_eq!(normalize_zipformer_case("MỞ YOUTUBE"), "mở youtube");
        assert_eq!(normalize_zipformer_case("Mở Chrome"), "Mở Chrome");

        let words = vec![
            tinyasr::Word {
                text: "Mở".into(),
                start: 0.0,
                end: 0.2,
                join: false,
            },
            tinyasr::Word {
                text: "YouTube".into(),
                start: 0.2,
                end: 0.5,
                join: false,
            },
            tinyasr::Word {
                text: ".".into(),
                start: 0.5,
                end: 0.5,
                join: true,
            },
        ];
        assert_eq!(join_tinyasr_words(&words), "Mở YouTube.");

        assert_eq!(
            sanitize_stt_text(
                "Bây giờ, anh đã đánh bây giờ, anh đã đánh bây giờ, anh đã đánh bây giờ, anh đã đánh bây giờ, anh đã đánh"
            ),
            ""
        );
        assert_eq!(
            sanitize_stt_text(
                "bây giờ, anh đã đánh bây giờ anh đã đánh, bây giờ anh đã đánh"
            ),
            ""
        );
        assert_eq!(sanitize_stt_text("Pa-ta-pa-ta-pă-mở"), "");
        assert_eq!(
            normalize_vn_tech_terms("mở du túp với cờ rôm"),
            "mở YouTube với Chrome"
        );
        assert_eq!(
            normalize_vn_tech_terms("nếch bài trên iu túp"),
            "next bài trên YouTube"
        );
        assert_eq!(sanitize_stt_text("[âm nhạc]"), "");
        assert_eq!(sanitize_stt_text("Cảm ơn các bạn đã xem video"), "");
        assert_eq!(
            sanitize_stt_text("Tiểu Cơ mở Chrome giúp tôi"),
            "Tiểu Cơ mở Chrome giúp tôi"
        );
    }

    #[tokio::test]
    #[ignore]
    async fn live_test_tinyasr_vi() {
        assert!(is_tinyasr_available(), "TinyASR vi.tzf or silero_vad.onnx missing");
        let mgr = SttManager::default();
        let models = mgr.ensure_tinyasr_models().expect("TinyASR Models::load failed");
        assert!(models.langs().contains(&"vi"), "Expected 'vi' language in vi.tzf: {:?}", models.langs());
        let pcm = vec![0u8; 6400];
        let out = mgr
            .transcribe_tinyasr(&pcm, "command", &["Tiểu Cơ".into()])
            .await
            .expect("TinyASR transcribe failed");
        assert_eq!(out, "");
        println!("TinyASR loaded cleanly with langs: {:?}", models.langs());
    }
}
