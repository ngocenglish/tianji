use crate::audio_dsp::{f32_to_pcm16_le, normalize_speech_gentle, SileroVadEngine};
use crate::config::StoredConfig;
use crate::db::Database;
use crate::media_session;
use crate::stt::SttManager;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

const TARGET_RATE: f32 = 16_000.0;
const RAW_RING_MAX_SAMPLES: usize = 16_000 * 16; // 16s clean continuous ASR buffer @ 16 kHz
const CLEAN_PRE_ROLL_SAMPLES: usize = 3_200; // 200 ms BEFORE speech onset
const CLEAN_POST_ROLL_SAMPLES: usize = 1_600; // 100 ms AFTER speech end

/// Sample-accurate speech slicer using Silero VAD's exact `seg.start` & `seg.len` offsets.
/// Fixes the catastrophic bug where trailing silence pushed into `raw_ring` chopped off speech onset!
pub(crate) fn slice_exact_speech(
    raw_ring: &VecDeque<f32>,
    total_samples: usize,
    seg_start: usize,
    seg_len: usize,
    pre_roll: usize,
    post_roll: usize,
) -> Vec<f32> {
    let ring_base = total_samples.saturating_sub(raw_ring.len());
    let abs_start = seg_start.saturating_sub(pre_roll).max(ring_base);
    let abs_end = seg_start.saturating_add(seg_len).saturating_add(post_roll).min(total_samples);
    if abs_end <= abs_start {
        return Vec::new();
    }
    let rel_start = abs_start - ring_base;
    let count = (abs_end - abs_start).min(raw_ring.len().saturating_sub(rel_start));
    raw_ring.iter().skip(rel_start).take(count).copied().collect()
}

/// Clean downsampler to 16 kHz.
/// Uses exact 3:1 FIR Hann `[0.25, 0.5, 0.25]` decimation for 48 kHz (zero jitter),
/// and HP 80 Hz + LP 7.4 kHz + linear interpolation for other capture rates.
pub(crate) fn downsample_to_16k(
    input: &[f32],
    capture_rate: u32,
    hp: &mut Biquad,
    lp: &mut Biquad,
    frac_pos: &mut f64,
    prev_sample: &mut f32,
    dec_buf: &mut Vec<f32>,
) -> Vec<f32> {
    if capture_rate == 48_000 {
        dec_buf.reserve(input.len());
        for &s in input {
            dec_buf.push(hp.process(s));
        }
        let frames = dec_buf.len() / 3;
        let mut out = Vec::with_capacity(frames);
        for i in 0..frames {
            let base = i * 3;
            let filtered = 0.25 * dec_buf[base] + 0.5 * dec_buf[base + 1] + 0.25 * dec_buf[base + 2];
            out.push(filtered.clamp(-1.0, 1.0));
        }
        dec_buf.drain(..frames * 3);
        return out;
    }

    let ratio = capture_rate as f64 / TARGET_RATE as f64;
    let mut out = Vec::with_capacity((input.len() as f64 / ratio.max(1.0)).ceil() as usize + 2);
    for &s in input {
        let filtered = lp.process(hp.process(s));
        if ratio <= 1.001 {
            out.push(filtered);
        } else {
            while *frac_pos < 1.0 {
                let interp = *prev_sample + (filtered - *prev_sample) * *frac_pos as f32;
                out.push(interp.clamp(-1.0, 1.0));
                *frac_pos += ratio;
            }
            *frac_pos -= 1.0;
        }
        *prev_sample = filtered;
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioInputDevice {
    pub id: String,
    pub label: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SttUtteranceEvent {
    pub mode: String,
    pub text: String,
    pub engine: String,
    pub stt_ms: u64,
}

pub(crate) struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Biquad {
    fn high_pass(sample_rate: f32, cutoff_hz: f32, q: f32) -> Self {
        let w0 = 2.0 * PI * cutoff_hz / sample_rate;
        let cosw0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b0: (1.0 + cosw0) / 2.0 / a0,
            b1: -(1.0 + cosw0) / a0,
            b2: (1.0 + cosw0) / 2.0 / a0,
            a1: (-2.0 * cosw0) / a0,
            a2: (1.0 - alpha) / a0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    fn low_pass(sample_rate: f32, cutoff_hz: f32, q: f32) -> Self {
        let w0 = 2.0 * PI * cutoff_hz / sample_rate;
        let cosw0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b0: (1.0 - cosw0) / 2.0 / a0,
            b1: (1.0 - cosw0) / a0,
            b2: (1.0 - cosw0) / 2.0 / a0,
            a1: (-2.0 * cosw0) / a0,
            a2: (1.0 - alpha) / a0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

pub fn list_audio_inputs() -> Vec<AudioInputDevice> {
    let host = cpal::default_host();
    let default_name = host
        .default_input_device()
        .and_then(|d| d.name().ok())
        .unwrap_or_default();
    let mut out = Vec::new();
    if let Ok(devices) = host.input_devices() {
        for dev in devices {
            if let Ok(name) = dev.name() {
                let is_def = !default_name.is_empty() && name == default_name;
                out.push(AudioInputDevice {
                    id: name.clone(),
                    label: name,
                    is_default: is_def,
                });
            }
        }
    }
    out
}

struct SharedControl {
    mode: String, // "off" | "wake" | "command" | "ptt"
    neural_filter: bool,
    tts_speaking: bool,
    tts_ended_at: Option<Instant>,
    active_device: String,
    flush_ptt: bool,
}

struct RunningSession {
    stop_flag: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    stream_thread: Option<JoinHandle<()>>,
}

pub struct NativeAudioController {
    ctrl: Arc<Mutex<SharedControl>>,
    session: Mutex<Option<RunningSession>>,
}

impl Default for NativeAudioController {
    fn default() -> Self {
        Self::new()
    }
}

impl NativeAudioController {
    pub fn new() -> Self {
        Self {
            ctrl: Arc::new(Mutex::new(SharedControl {
                mode: "off".into(),
                neural_filter: true,
                tts_speaking: false,
                tts_ended_at: None,
                active_device: String::new(),
                flush_ptt: false,
            })),
            session: Mutex::new(None),
        }
    }

    pub fn set_mode(&self, mode: &str) {
        if let Ok(mut g) = self.ctrl.lock() {
            if g.mode == "ptt" && mode != "ptt" {
                g.flush_ptt = true;
            }
            g.mode = mode.to_string();
        }
    }

    pub fn set_neural_filter(&self, enabled: bool) {
        if let Ok(mut g) = self.ctrl.lock() {
            g.neural_filter = enabled;
        }
    }

    pub fn set_tts_speaking(&self, speaking: bool) {
        if let Ok(mut g) = self.ctrl.lock() {
            if g.tts_speaking && !speaking {
                g.tts_ended_at = Some(Instant::now());
            }
            g.tts_speaking = speaking;
        }
    }

    pub fn is_running(&self) -> bool {
        self.session
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false)
    }

    pub fn stop(&self) {
        if let Ok(mut g) = self.session.lock() {
            if let Some(mut s) = g.take() {
                s.stop_flag.store(true, Ordering::SeqCst);
                if let Some(w) = s.worker.take() {
                    let _ = w.join();
                }
                if let Some(st) = s.stream_thread.take() {
                    let _ = st.join();
                }
            }
        }
        if let Ok(mut g) = self.ctrl.lock() {
            g.mode = "off".into();
        }
    }

    pub fn start(
        &self,
        app: AppHandle,
        device_name: &str,
        mode: &str,
        neural_filter: bool,
        cfg_store: Arc<Mutex<StoredConfig>>,
        stt: Arc<SttManager>,
        db: Arc<Database>,
    ) -> Result<(), String> {
        // Restart only if device changed or not yet running
        let same_device = self
            .ctrl
            .lock()
            .map(|g| g.active_device == device_name)
            .unwrap_or(false);
        if self.is_running() && same_device {
            if let Ok(mut g) = self.ctrl.lock() {
                g.mode = mode.to_string();
                g.neural_filter = neural_filter;
            }
            return Ok(());
        }

        self.stop();
        {
            let mut g = self.ctrl.lock().map_err(|_| "Audio ctrl lock poisoned")?;
            g.mode = mode.to_string();
            g.neural_filter = neural_filter;
            g.active_device = device_name.to_string();
            g.flush_ptt = false;
        }

        let stop_flag = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<Vec<f32>>();

        // Capture thread owns the cpal::Stream (!Send on some platforms)
        let stop_cap = stop_flag.clone();
        let dev_pref = device_name.to_string();
        let (rate_tx, rate_rx) = mpsc::channel::<Result<u32, String>>();

        let stream_thread = std::thread::spawn(move || {
            let host = cpal::default_host();
            let device = if !dev_pref.trim().is_empty() {
                host.input_devices()
                    .ok()
                    .and_then(|mut ds| ds.find(|d| d.name().ok().as_deref() == Some(dev_pref.trim())))
                    .or_else(|| host.default_input_device())
            } else {
                host.default_input_device()
            };
            let Some(device) = device else {
                let _ = rate_tx.send(Err("Không tìm thấy thiết bị Micro nào trên Windows.".into()));
                return;
            };
            let supported = match device.default_input_config() {
                Ok(c) => c,
                Err(e) => {
                    let _ = rate_tx.send(Err(format!("Không đọc được cấu hình Micro: {e}")));
                    return;
                }
            };
            let sample_rate = supported.sample_rate().0;
            let channels = supported.channels() as usize;
            let fmt = supported.sample_format();
            let cfg: StreamConfig = supported.into();

            let err_fn = |err| eprintln!("[TianJi WASAPI] Stream error: {err}");
            let tx_cb = tx.clone();

            let stream_res = match fmt {
                SampleFormat::F32 => device.build_input_stream(
                    &cfg,
                    move |data: &[f32], _| {
                        let mut mono = Vec::with_capacity(data.len() / channels.max(1));
                        for frame in data.chunks(channels.max(1)) {
                            let s: f32 = frame.iter().copied().sum::<f32>() / frame.len() as f32;
                            mono.push(s);
                        }
                        let _ = tx_cb.send(mono);
                    },
                    err_fn,
                    None,
                ),
                SampleFormat::I16 => device.build_input_stream(
                    &cfg,
                    move |data: &[i16], _| {
                        let mut mono = Vec::with_capacity(data.len() / channels.max(1));
                        for frame in data.chunks(channels.max(1)) {
                            let s: f32 = frame.iter().map(|&v| v as f32 / 32768.0).sum::<f32>() / frame.len() as f32;
                            mono.push(s);
                        }
                        let _ = tx_cb.send(mono);
                    },
                    err_fn,
                    None,
                ),
                SampleFormat::U16 => device.build_input_stream(
                    &cfg,
                    move |data: &[u16], _| {
                        let mut mono = Vec::with_capacity(data.len() / channels.max(1));
                        for frame in data.chunks(channels.max(1)) {
                            let s: f32 = frame.iter().map(|&v| (v as f32 - 32768.0) / 32768.0).sum::<f32>() / frame.len() as f32;
                            mono.push(s);
                        }
                        let _ = tx_cb.send(mono);
                    },
                    err_fn,
                    None,
                ),
                _ => Err(cpal::BuildStreamError::InvalidArgument),
            };

            let stream = match stream_res {
                Ok(s) => s,
                Err(_) => {
                    let _ = rate_tx.send(Err("Định dạng âm thanh Micro không được hỗ trợ.".into()));
                    return;
                }
            };

            if let Err(e) = stream.play() {
                let _ = rate_tx.send(Err(format!("Không thể bắt đầu thu âm WASAPI: {e}")));
                return;
            }
            let _ = rate_tx.send(Ok(sample_rate));

            while !stop_cap.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(40));
            }
            drop(stream);
        });

        let capture_rate = rate_rx
            .recv_timeout(Duration::from_secs(4))
            .map_err(|_| "Khởi tạo WASAPI timeout.".to_string())??;

        // Dedicated zero-drop DSP + RNNoise + Silero VAD v5 worker thread
        let stop_w = stop_flag.clone();
        let ctrl_w = self.ctrl.clone();
        let worker = std::thread::spawn(move || {
            let mut hp = Biquad::high_pass(capture_rate as f32, 80.0, 0.7071);
            let lp_cutoff = 7_400.0f32.min(capture_rate as f32 * 0.45);
            let mut lp = Biquad::low_pass(capture_rate as f32, lp_cutoff, 0.7071);
            let mut frac_pos = 0.0f64;
            let mut prev_sample = 0.0f32;
            let mut dec_buf: Vec<f32> = Vec::with_capacity(4800);

            let mut vad_mode = "wake".to_string();
            let mut vad = SileroVadEngine::load(&vad_mode).ok();
            // Continuous clean ASR ring buffer (NEVER distorted by RNNoise, NEVER chopped!)
            let mut raw_ring: VecDeque<f32> = VecDeque::with_capacity(RAW_RING_MAX_SAMPLES + 1024);
            let mut vad_total_samples: usize = 0;
            let mut ptt_buf: Vec<f32> = Vec::new();
            let mut last_amp_emit = Instant::now();
            let mut last_media_check = Instant::now() - Duration::from_secs(5);
            let mut media_playing_cached = false;
            let stt_busy = Arc::new(AtomicBool::new(false));
            let mut last_mode = String::from("wake");

            while !stop_w.load(Ordering::SeqCst) {
                let Ok(raw_chunk) = rx.recv_timeout(Duration::from_millis(60)) else {
                    continue;
                };

                // Check current state
                let (mode, _neural_filter, muted_by_tts, flush_ptt) = {
                    if let Ok(mut g) = ctrl_w.lock() {
                        let tail_active = g
                            .tts_ended_at
                            .map(|t| t.elapsed() < Duration::from_millis(240))
                            .unwrap_or(false);
                        let flush = g.flush_ptt;
                        g.flush_ptt = false;
                        (g.mode.clone(), g.neural_filter, g.tts_speaking || tail_active, flush)
                    } else {
                        ("off".into(), true, false, false)
                    }
                };

                if flush_ptt && !ptt_buf.is_empty() {
                    let seg = std::mem::take(&mut ptt_buf);
                    dispatch_stt(
                        app.clone(),
                        "command".into(),
                        seg,
                        cfg_store.clone(),
                        stt.clone(),
                        db.clone(),
                        stt_busy.clone(),
                    );
                }

                // Periodically refresh Windows media playback state (every 1.2s)
                if last_media_check.elapsed() >= Duration::from_millis(1200) {
                    media_playing_cached = media_session::is_media_playing();
                    last_media_check = Instant::now();
                }

                if mode == "off" || muted_by_tts {
                    if let Some(ref mut v) = vad {
                        v.clear();
                    }
                    raw_ring.clear();
                    dec_buf.clear();
                    vad_total_samples = 0;
                    continue;
                }

                if mode != last_mode {
                    last_mode = mode.clone();
                    let target_vad_mode = if mode == "command" { "command" } else { "wake" };
                    if target_vad_mode != vad_mode {
                        vad_mode = target_vad_mode.to_string();
                        vad = SileroVadEngine::load(&vad_mode).ok();
                    } else if let Some(ref mut v) = vad {
                        v.clear();
                    }
                    raw_ring.clear();
                    dec_buf.clear();
                    vad_total_samples = 0;
                }

                // 1. Clean downsample to 16 kHz (exact 3:1 FIR Hann for 48 kHz!)
                let raw_16k = downsample_to_16k(
                    &raw_chunk,
                    capture_rate,
                    &mut hp,
                    &mut lp,
                    &mut frac_pos,
                    &mut prev_sample,
                    &mut dec_buf,
                );
                if raw_16k.is_empty() {
                    continue;
                }

                // Always append untouched clean waveform to continuous ring buffer for ASR
                for &x in &raw_16k {
                    if raw_ring.len() >= RAW_RING_MAX_SAMPLES {
                        raw_ring.pop_front();
                    }
                    raw_ring.push_back(x);
                }
                vad_total_samples += raw_16k.len();

                // 2. Smooth USB-Mic AGC pre-amp ONLY for Silero VAD gating!
                //    Quiet USB mics get boosted up to 5× so desk-distance speech ALWAYS triggers Silero VAD v5;
                //    pure silence stays silent; ASR still receives the untouched clean raw_16k waveform!
                let chunk_rms = {
                    let sq: f64 = raw_16k.iter().map(|&x| (x as f64) * (x as f64)).sum();
                    (sq / raw_16k.len() as f64).sqrt() as f32
                };
                let vad_gain = if chunk_rms > 0.0012 && chunk_rms < 0.06 {
                    (0.06 / chunk_rms).min(5.0)
                } else {
                    1.0
                };
                let vad_input: Vec<f32> = if vad_gain > 1.05 {
                    raw_16k.iter().map(|&x| (x * vad_gain).clamp(-1.0, 1.0)).collect()
                } else {
                    raw_16k.clone()
                };

                // 3. Emit amplitude at ~15 Hz for 3D Armillary Orb / Avatar
                if last_amp_emit.elapsed() >= Duration::from_millis(65) {
                    let _ = app.emit("audio:amplitude", (chunk_rms * vad_gain * 7.5).min(1.0));
                    last_amp_emit = Instant::now();
                }

                // Push-to-Talk uses clean raw_16k directly, bypassing VAD & music guard
                if mode == "ptt" {
                    ptt_buf.extend_from_slice(&raw_16k);
                    if ptt_buf.len() > 16_000 * 14 {
                        let seg = std::mem::take(&mut ptt_buf);
                        dispatch_stt(
                            app.clone(),
                            "command".into(),
                            seg,
                            cfg_store.clone(),
                            stt.clone(),
                            db.clone(),
                            stt_busy.clone(),
                        );
                    }
                    continue;
                }

                // 4. Silero VAD v5 segmentation with EXACT sample offset slicing from raw_ring!
                let Some(ref mut vad_eng) = vad else {
                    continue;
                };
                let (_in_speech, maybe_seg) = vad_eng.push(&vad_input);

                if let Some(seg) = maybe_seg {
                    let exact_slice = slice_exact_speech(
                        &raw_ring,
                        vad_total_samples,
                        seg.start,
                        seg.len,
                        CLEAN_PRE_ROLL_SAMPLES,
                        CLEAN_POST_ROLL_SAMPLES,
                    );
                    let clean_slice = if exact_slice.len() >= 2_400 {
                        exact_slice
                    } else {
                        seg.samples
                    };

                    // Anti-loopback guard: when speakers are playing YouTube/music, reject weak bleed
                    let seg_rms = {
                        let sq: f64 = clean_slice.iter().map(|&x| (x as f64) * (x as f64)).sum();
                        (sq / clean_slice.len().max(1) as f64).sqrt() as f32
                    };
                    let min_len = if mode == "command" { 4_000 } else { 3_000 };
                    let min_rms = if media_playing_cached { 0.014 } else { 0.0035 };

                    if seg.len >= min_len && seg_rms >= min_rms && !stt_busy.load(Ordering::SeqCst) {
                        dispatch_stt(
                            app.clone(),
                            mode.clone(),
                            clean_slice,
                            cfg_store.clone(),
                            stt.clone(),
                            db.clone(),
                            stt_busy.clone(),
                        );
                    }
                }
            }
        });

        if let Ok(mut g) = self.session.lock() {
            *g = Some(RunningSession {
                stop_flag,
                worker: Some(worker),
                stream_thread: Some(stream_thread),
            });
        }
        Ok(())
    }
}

fn dispatch_stt(
    app: AppHandle,
    mode: String,
    samples: Vec<f32>,
    cfg_store: Arc<Mutex<StoredConfig>>,
    stt: Arc<SttManager>,
    db: Arc<Database>,
    busy: Arc<AtomicBool>,
) {
    let Some(norm) = normalize_speech_gentle(&samples) else {
        return;
    };
    let pcm_b64 = BASE64.encode(f32_to_pcm16_le(&norm));
    busy.store(true, Ordering::SeqCst);

    tauri::async_runtime::spawn(async move {
        let start = Instant::now();
        let cfg = cfg_store.lock().map(|g| g.clone()).unwrap_or_default();
        let res = stt
            .transcribe(&pcm_b64, &mode, &cfg.wake_phrases, &cfg)
            .await;
        let stt_ms = start.elapsed().as_millis() as u64;
        busy.store(false, Ordering::SeqCst);

        if let Ok(out) = res {
            let trimmed = out.text.trim();
            if !trimmed.is_empty() {
                if mode == "command" {
                    db.record_stt_latency(stt_ms, &out.engine);
                }
                let _ = app.emit(
                    "stt:utterance",
                    SttUtteranceEvent {
                        mode,
                        text: trimmed.to_string(),
                        engine: out.engine,
                        stt_ms,
                    },
                );
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_slice_exact_speech_preserves_onset_after_trailing_silence() {
        // 0.5s silence (0.0) + 0.8s speech (0.5) + 0.65s trailing silence (0.0)
        let mut ring = VecDeque::new();
        for _ in 0..8_000 {
            ring.push_back(0.0);
        }
        for _ in 0..12_800 {
            ring.push_back(0.5);
        }
        for _ in 0..10_400 {
            ring.push_back(0.0);
        }
        let total = ring.len(); // 31_200
        let sliced = slice_exact_speech(&ring, total, 8_000, 12_800, 3_200, 1_600);
        assert_eq!(sliced.len(), 3_200 + 12_800 + 1_600);
        // Verify pre-roll silence, FULL speech onset & end, and short post-roll are intact!
        assert_eq!(sliced[3_199], 0.0);
        assert_eq!(sliced[3_200], 0.5);
        assert_eq!(sliced[3_200 + 12_799], 0.5);
        assert_eq!(sliced[3_200 + 12_800], 0.0);
    }

    #[test]
    fn test_downsample_48k_to_16k_exact_ratio() {
        let mut hp = Biquad::high_pass(48_000.0, 80.0, 0.7071);
        let mut lp = Biquad::low_pass(48_000.0, 7_400.0, 0.7071);
        let mut frac = 0.0f64;
        let mut prev = 0.0f32;
        let mut dec_buf = Vec::new();
        let input: Vec<f32> = (0..480)
            .map(|i| (2.0 * PI * 440.0 * i as f32 / 48_000.0).sin() * 0.4)
            .collect();
        let out = downsample_to_16k(&input, 48_000, &mut hp, &mut lp, &mut frac, &mut prev, &mut dec_buf);
        assert_eq!(out.len(), 160);
        assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
    }

    #[test]
    #[ignore]
    fn live_test_wasapi_devices() {
        let devs = list_audio_inputs();
        println!("WASAPI inputs ({}): {:?}", devs.len(), devs);
        assert!(!devs.is_empty(), "Expected at least 1 audio input device");
    }
}
