use crate::audio_dsp::{pcm16_le_to_f32, sherpa_bin_dir, sherpa_dir, silero_model_path};
use crate::config::{tianji_data_dir, StoredConfig};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use reqwest::multipart;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::net::TcpStream;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const WHISPER_PORT: u16 = 18178;
const ZIPFORMER_PORT: u16 = 18177;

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
}

impl Default for SttManager {
    fn default() -> Self {
        Self {
            state: Mutex::new(ServerHandles {
                whisper_child: None,
                whisper_model: String::new(),
                zipformer_child: None,
            }),
        }
    }
}

pub fn stt_dir() -> PathBuf {
    tianji_data_dir().join("stt")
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

/// Append 1 lightweight diagnostic line per utterance to `%APPDATA%\TianJi\stt_trace.log` (auto-capped at 128 KB).
fn append_stt_trace(mode: &str, engine: &str, ms: u64, raw: &str, clean: &str) {
    use std::io::Write;
    let path = tianji_data_dir().join("stt_trace.log");
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 128 * 1024 {
            let _ = std::fs::write(&path, "");
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let ts = chrono::Local::now().format("%H:%M:%S%.3f");
        let _ = writeln!(f, "[{ts}] mode={mode} engine={engine} ms={ms} raw={raw:?} clean={clean:?}");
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
        ("phây búc", "Facebook"),
        ("gu gồ", "Google"),
        ("tích tóc", "TikTok"),
        ("tíc tóc", "TikTok"),
        ("gia lô", "Zalo"),
        ("nốt pát", "Notepad"),
        ("rì mích", "remix"),
        ("ri mích", "remix"),
        ("mở ét", "mở Edge"),
        ("tắt ét", "tắt Edge"),
    ];
    for (pat, repl) in REPLACEMENTS {
        let lower = s.to_lowercase();
        if lower.contains(pat) {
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
    // Reject hyphen-stuttered gibberish like "Pa-ta-pa-ta-pă-mở"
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
    // Strip punctuation before repetition checks so shifting commas cannot evade loop detection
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

    // Detect n-gram repetition loop up to 10-grams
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

    // Unique-word ratio guard catches scrambled Whisper loops
    if clean_words.len() >= 10 {
        let unique: HashSet<&str> = clean_words.iter().map(|s| s.as_str()).collect();
        if (unique.len() as f32 / clean_words.len() as f32) < 0.42 {
            return String::new();
        }
    }

    // Frequent-bigram flood guard (catches non-adjacent looping clauses)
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
    // Reject tiny meaningless fragments unless valid Vietnamese short command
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
        let zip_ok = is_zipformer_available();
        let whisper_bin = whisper_bin_path();
        let (model_name, model_path) = resolve_model_file(&cfg.stt_model);
        let whisper_ok = whisper_bin.exists() && model_path.exists();
        let vad_ok = sherpa_bin_dir().join("sherpa-onnx-c-api.dll").exists()
            && silero_model_path().exists();

        let running = self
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

        let hw = crate::hardware::detect_hardware_profile();
        let cuda_turbo_ok = is_whisper_cuda() && stt_dir().join("ggml-large-v3-turbo-q5_0.bin").exists();
        let (active_model, msg) = if cfg.stt_model == "auto" {
            if cuda_turbo_ok && zip_ok {
                (
                    "auto:zipformer-wake+cuda-turbo-cmd".to_string(),
                    format!("Tự động (Wake Zipformer 35ms + Lệnh CUDA Turbo Việt+Anh) · {}", hw.summary),
                )
            } else if zip_ok {
                (
                    "auto:zipformer-vi".to_string(),
                    format!("Tự động (Zipformer-30M-VI 6000h ~35ms, 0đ) · {}", hw.summary),
                )
            } else if cuda_turbo_ok {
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
                    "Chưa cài gói giọng nói offline — nhấn 'Tải gói giọng nói phổ thông' bên dưới.".into(),
                )
            }
        } else if cfg.stt_model == "zipformer_vi" && zip_ok {
            (
                "Zipformer-30M-RNNT-6000h".to_string(),
                "Zipformer-30M-RNNT-6000h (Việt Nam, ~46ms, 0đ) + RNNoise + Silero VAD v5".into(),
            )
        } else if cfg.stt_model == "gemini_flash" && !cfg.effective_gemini_key().is_empty() {
            (
                "gemini-3.5-flash-lite".to_string(),
                "Gemini 3.5 Flash Lite (lệnh) + Zipformer/Whisper offline (wake)".into(),
            )
        } else if whisper_ok {
            (
                model_name.to_string(),
                format!("Whisper offline sẵn sàng ({model_name}) + chống lặp + RNNoise"),
            )
        } else {
            (
                "none".to_string(),
                "Chưa tìm thấy Zipformer / Whisper trong %APPDATA%\\TianJi\\stt\\".into(),
            )
        };

        LocalSttStatus {
            available: zip_ok || whisper_ok || !cfg.effective_gemini_key().is_empty(),
            running,
            engine: cfg.stt_model.clone(),
            model_name: Some(active_model),
            vad_available: vad_ok,
            rnnoise_available: true,
            message: msg,
        }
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
            // Keep whisper-server alive only if running on CUDA GPU; free RAM if CPU-only fallback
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
                cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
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

        // sherpa-onnx offline WS protocol: [sample_rate: i32 LE][num_bytes: i32 LE][f32 samples LE...]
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
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(450))
            .build()
            .ok();
        let Some(c) = client else { return false };
        c.get(format!("http://127.0.0.1:{WHISPER_PORT}/health"))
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
            // Keep Zipformer alive alongside CUDA whisper-server so wake stays ~46ms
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
                .map(|g| g.whisper_child.is_some() && !g.whisper_model.is_empty() && g.whisper_model != model_name)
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
            match self.spawn_whisper_binary(&cuda_bin, model_name, model_path, threads).await {
                Ok(()) => return Ok(()),
                Err(e) => {
                    eprintln!("[TianJi STT] CUDA whisper-server failed, falling back to CPU: {e}");
                }
            }
        }

        if cpu_bin.exists() {
            return self.spawn_whisper_binary(&cpu_bin, model_name, model_path, threads).await;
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
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-flash-lite:generateContent?key={api_key}"
        );
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| e.to_string())?;
        let resp = client
            .post(&url)
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("Gemini STT request failed: {e}"))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let err_text = resp.text().await.unwrap_or_default();
            return Err(format!(
                "Gemini STT HTTP {status}: {}",
                &err_text[..err_text.len().min(180)]
            ));
        }
        let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
        let text = val
            .pointer("/candidates/0/content/parts/0/text")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        Ok(text.trim().to_string())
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
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| e.to_string())?;
        let resp = client
            .post(format!("http://127.0.0.1:{WHISPER_PORT}/inference"))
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
        let stt_start = Instant::now();

        // 1. Explicit Gemini cloud STT (only if user chose gemini_flash)
        let use_gemini_explicit = mode == "command" && cfg.stt_model == "gemini_flash" && !g_key.is_empty();
        if use_gemini_explicit {
            if let Ok(raw) = Self::transcribe_gemini_flash(&wav, &g_key, wake_phrases).await {
                let clean = sanitize_stt_text(&raw);
                append_stt_trace(mode, "gemini-3.5-flash-lite", stt_start.elapsed().as_millis() as u64, &raw, &clean);
                return Ok(LocalSttResult {
                    text: clean,
                    engine: "gemini-3.5-flash-lite".into(),
                });
            }
        }

        // 2. HYBRID COMMAND MODE: When NVIDIA CUDA + Whisper Large-v3-Turbo are ready,
        //    use Turbo for mixed Vietnamese+English commands (Zipformer's 2000-token vocab has 0 English words!),
        //    while keeping Zipformer-30M-VI (~35ms) exclusively for crisp Vietnamese wake word detection!
        let cuda_ready = is_whisper_cuda() && stt_dir().join("ggml-large-v3-turbo-q5_0.bin").exists();
        if mode == "command" && (cfg.stt_model == "accurate_turbo" || (cfg.stt_model == "auto" && cuda_ready)) {
            let (m_name, m_path) = resolve_model_file("accurate_turbo");
            if m_path.exists() {
                // Empty prompt prevents Whisper from hallucinating fake phrases!
                match self.transcribe_whisper_http(wav.clone(), m_name, &m_path, "").await {
                    Ok(raw) => {
                        let clean = normalize_vn_tech_terms(&sanitize_stt_text(&raw));
                        let eng = if cuda_ready {
                            format!("whisper-cuda:{m_name}")
                        } else {
                            format!("whisper:{m_name}")
                        };
                        append_stt_trace(mode, &eng, stt_start.elapsed().as_millis() as u64, &raw, &clean);
                        return Ok(LocalSttResult {
                            text: clean,
                            engine: eng,
                        });
                    }
                    Err(e) => {
                        eprintln!("[TianJi STT] Whisper turbo failed, falling back to Zipformer: {e}");
                    }
                }
            }
        }

        // 3. Vietnamese Zipformer-30M-RNNT-6000h (~35ms, 0đ, ZERO hallucination, universal on EVERY CPU!)
        let prefer_zipformer = mode == "wake"
            || cfg.stt_model == "auto"
            || cfg.stt_model == "zipformer_vi"
            || cfg.stt_model == "gemini_flash";
        if prefer_zipformer && is_zipformer_available() {
            match self.transcribe_zipformer(&pcm_bytes).await {
                Ok(raw) => {
                    let clean = normalize_vn_tech_terms(&sanitize_stt_text(&raw));
                    append_stt_trace(mode, "zipformer-vi-6000h", stt_start.elapsed().as_millis() as u64, &raw, &clean);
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

        // 4. Fallback local Whisper server (empty prompt in command mode to avoid hallucination!)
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
        let eng = format!("whisper:{model_name}");
        append_stt_trace(mode, &eng, stt_start.elapsed().as_millis() as u64, &raw, &clean);
        Ok(LocalSttResult {
            text: clean,
            engine: eng,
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
    }
}

/// Download and unpack the lightweight universal CPU offline STT bundle (~45 MB)
/// so TianJi runs free offline Vietnamese voice on EVERY Windows 10/11 PC (no GPU needed).
pub async fn install_universal_cpu_stt(app: &AppHandle) -> Result<String, String> {
    let vad_path = silero_model_path();
    let vad_ready = vad_path.exists();
    if is_zipformer_available() && vad_ready {
        return Ok("Đã có sẵn gói giọng nói phổ thông (Zipformer-30M-VI + Silero VAD v5).".into());
    }

    let s_dir = sherpa_dir();
    let b_dir = sherpa_bin_dir();
    std::fs::create_dir_all(&b_dir).map_err(|e| format!("Không tạo được thư mục sherpa/bin: {e}"))?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| e.to_string())?;

    async fn download_to(
        client: &reqwest::Client,
        app: &AppHandle,
        url: &str,
        dest: &Path,
        label: &str,
    ) -> Result<(), String> {
        let _ = app.emit("stt:install-progress", format!("Đang tải {label}..."));
        let resp = client
            .get(url)
            .send()
            .await
            .map_err(|e| format!("Lỗi tải {label}: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Tải {label} thất bại (HTTP {})", resp.status()));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("Lỗi đọc dữ liệu {label}: {e}"))?;
        std::fs::write(dest, &bytes).map_err(|e| format!("Lỗi lưu {label}: {e}"))?;
        Ok(())
    }

    fn extract_tar_bz2(archive: &Path, dest_dir: &Path) -> Result<(), String> {
        let mut cmd = Command::new("tar");
        cmd.args([
            "-xjf",
            &archive.to_string_lossy(),
            "-C",
            &dest_dir.to_string_lossy(),
            "--strip-components=1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000);
        let out = cmd
            .output()
            .map_err(|e| format!("Không chạy được tar để giải nén: {e}"))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(format!("Giải nén thất bại: {}", stderr.trim()));
        }
        Ok(())
    }

    // 1. Silero VAD v5 (~2.2 MB)
    if !vad_path.exists() {
        download_to(
            &client,
            app,
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx",
            &vad_path,
            "Silero VAD v5 (2.2 MB)",
        )
        .await?;
    }

    // 2. sherpa-onnx Windows x64 CPU MT-Release (no VCRedist needed)
    if !zipformer_ws_bin_path().exists() {
        let tmp_bin = s_dir.join("sherpa-bin.tar.bz2");
        let tmp_extract = s_dir.join("_bin_tmp");
        let _ = std::fs::remove_dir_all(&tmp_extract);
        std::fs::create_dir_all(&tmp_extract).map_err(|e| e.to_string())?;
        download_to(
            &client,
            app,
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.13.8/sherpa-onnx-v1.13.8-win-x64-shared-MT-Release-no-tts.tar.bz2",
            &tmp_bin,
            "sherpa-onnx CPU runtime",
        )
        .await?;
        let _ = app.emit("stt:install-progress", "Đang giải nén sherpa-onnx CPU...");
        extract_tar_bz2(&tmp_bin, &tmp_extract)?;
        let unpacked_bin = tmp_extract.join("bin");
        let src_dir = if unpacked_bin.exists() { unpacked_bin } else { tmp_extract.clone() };
        if let Ok(entries) = std::fs::read_dir(&src_dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_file() {
                    if let Some(fname) = p.file_name() {
                        let _ = std::fs::copy(&p, b_dir.join(fname));
                    }
                }
            }
        }
        let _ = std::fs::remove_file(&tmp_bin);
        let _ = std::fs::remove_dir_all(&tmp_extract);
    }

    // 3. Zipformer-30M-VI INT8 (6000h Vietnamese, ~25 MB)
    if find_zipformer_files().is_none() {
        let model_dir = zipformer_model_dir();
        std::fs::create_dir_all(&model_dir).map_err(|e| e.to_string())?;
        let tmp_model = s_dir.join("zipformer-vi.tar.bz2");
        download_to(
            &client,
            app,
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-zipformer-vi-30M-int8-2026-02-09.tar.bz2",
            &tmp_model,
            "Zipformer-30M-VI (25 MB)",
        )
        .await?;
        let _ = app.emit("stt:install-progress", "Đang giải nén Zipformer-30M-VI...");
        extract_tar_bz2(&tmp_model, &model_dir)?;
        let _ = std::fs::remove_file(&tmp_model);
    }

    let _ = app.emit("stt:install-progress", "Hoàn tất cài đặt gói giọng nói phổ thông!");
    Ok("Đã cài xong gói giọng nói phổ thông (Zipformer-30M-VI + Silero VAD v5 — chạy 0đ trên mọi PC!).".into())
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
        assert_eq!(u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]), 16_000);
        assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 16);

        assert_eq!(normalize_zipformer_case("MỞ YOUTUBE"), "mở youtube");
        assert_eq!(normalize_zipformer_case("Mở Chrome"), "Mở Chrome");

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
        assert_eq!(
            sanitize_stt_text(
                "bây giờ anh đã đánh bây giờ anh đã đánh bây giờ anh đã đánh bây giờ anh đã đánh"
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
    async fn live_test_zipformer_vi_ws() {
        assert!(is_zipformer_available(), "Zipformer-30M-VI not installed");
        let wav_path = zipformer_model_dir().join("test_wavs").join("0.wav");
        let bytes = std::fs::read(&wav_path).expect("test wav missing");
        // Skip 44-byte WAV header to get PCM16LE
        let pcm = &bytes[44..];
        let mgr = SttManager::default();
        let start = Instant::now();
        let text = mgr.transcribe_zipformer(pcm).await.expect("Zipformer WS failed");
        let elapsed = start.elapsed().as_millis();
        mgr.shutdown();
        println!("Zipformer-VI WS output ({elapsed} ms): {text}");
        assert!(!text.is_empty());
        assert!(text.contains("hỗ trợ") || text.contains("gạo"));
    }
}
