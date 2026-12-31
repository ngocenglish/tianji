use crate::audio_dsp::{f32_to_pcm16_le, normalize_speech_gentle, RnnoiseStream, SileroVadSegmenter};
use crate::config::StoredConfig;
use crate::db::Database;
use crate::media_session;
use crate::stt::SttManager;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

const TARGET_RATE: f32 = 16_000.0;
pub const RNNOISE_16K_BLOCK: usize = 160; // RNNOISE_FRAME_SIZE (480 @ 48kHz) / 3 = 160 @ 16kHz (10ms)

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
    media_poll_thread: Option<JoinHandle<()>>,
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
                if let Some(mp) = s.media_poll_thread.take() {
                    let _ = mp.join();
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
        // Bounded channel ensures WASAPI audio callback never blocks or grows unboundedly
        let (tx, rx) = mpsc::sync_channel::<Vec<f32>>(64);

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
                        let _ = tx_cb.try_send(mono);
                    },
                    err_fn,
                    None,
                ),
                SampleFormat::I16 => device.build_input_stream(
                    &cfg,
                    move |data: &[i16], _| {
                        let mut mono = Vec::with_capacity(data.len() / channels.max(1));
                        for frame in data.chunks(channels.max(1)) {
                            let s: f32 = frame.iter().map(|&v| v as f32 / 32768.0).sum::<f32>()
                                / frame.len() as f32;
                            mono.push(s);
                        }
                        let _ = tx_cb.try_send(mono);
                    },
                    err_fn,
                    None,
                ),
                SampleFormat::U16 => device.build_input_stream(
                    &cfg,
                    move |data: &[u16], _| {
                        let mut mono = Vec::with_capacity(data.len() / channels.max(1));
                        for frame in data.chunks(channels.max(1)) {
                            let s: f32 = frame
                                .iter()
                                .map(|&v| (v as f32 - 32768.0) / 32768.0)
                                .sum::<f32>()
                                / frame.len() as f32;
                            mono.push(s);
                        }
                        let _ = tx_cb.try_send(mono);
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

        // Offload blocking WinRT GSMTC polling to its own lightweight thread
        let media_playing = Arc::new(AtomicBool::new(false));
        let stop_mp = stop_flag.clone();
        let mp_flag = media_playing.clone();
        let media_poll_thread = std::thread::spawn(move || {
            while !stop_mp.load(Ordering::SeqCst) {
                mp_flag.store(media_session::is_media_playing(), Ordering::Relaxed);
                for _ in 0..12 {
                    if stop_mp.load(Ordering::SeqCst) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        });

        // Dedicated zero-drop DSP + RNNoise + pure-Rust Silero VAD worker thread
        let stop_w = stop_flag.clone();
        let ctrl_w = self.ctrl.clone();
        let media_w = media_playing.clone();
        let worker = std::thread::spawn(move || {
            let mut hp = Biquad::high_pass(capture_rate as f32, 80.0, 0.7071);
            let lp_cutoff = 7_400.0f32.min(capture_rate as f32 * 0.45);
            let mut lp = Biquad::low_pass(capture_rate as f32, lp_cutoff, 0.7071);
            let mut frac_pos = 0.0f64;
            let mut prev_sample = 0.0f32;
            let mut dec_buf: Vec<f32> = Vec::with_capacity(4800);

            let mut rnnoise = RnnoiseStream::new();
            let mut vad_mode = String::from("wake");
            let mut vad = SileroVadSegmenter::load(&vad_mode).ok();
            let mut last_vad_retry = Instant::now();
            let mut pending_16k: Vec<f32> = Vec::with_capacity(2048);
            let mut ptt_buf: Vec<f32> = Vec::new();
            let mut pending_cmd: Option<Vec<f32>> = None;
            let mut last_amp_emit = Instant::now();
            let stt_busy = Arc::new(AtomicBool::new(false));
            let mut last_mode = String::from("wake");

            while !stop_w.load(Ordering::SeqCst) {
                let Ok(raw_chunk) = rx.recv_timeout(Duration::from_millis(60)) else {
                    continue;
                };

                let (mode, neural_filter, muted_by_tts, flush_ptt) = {
                    if let Ok(mut g) = ctrl_w.lock() {
                        let tail_active = g
                            .tts_ended_at
                            .map(|t| t.elapsed() < Duration::from_millis(250))
                            .unwrap_or(false);
                        let flush = g.flush_ptt;
                        g.flush_ptt = false;
                        (
                            g.mode.clone(),
                            g.neural_filter,
                            g.tts_speaking || tail_active,
                            flush,
                        )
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

                if mode == "off" || muted_by_tts {
                    if let Some(ref mut v) = vad {
                        v.clear();
                    }
                    rnnoise.reset();
                    pending_16k.clear();
                    dec_buf.clear();
                    pending_cmd = None;
                    continue;
                }

                if mode == "command" && !stt_busy.load(Ordering::SeqCst) {
                    if let Some(seg) = pending_cmd.take() {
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
                }

                if mode != last_mode {
                    last_mode = mode.clone();
                    pending_16k.clear();
                    let target_vad_mode = if mode == "command" { "command" } else { "wake" };
                    if target_vad_mode != vad_mode {
                        vad_mode = target_vad_mode.to_string();
                        if let Some(ref mut v) = vad {
                            v.set_mode(&vad_mode);
                        } else {
                            vad = SileroVadSegmenter::load(&vad_mode).ok();
                        }
                    } else if let Some(ref mut v) = vad {
                        v.clear();
                    }
                }

                // Periodically retry loading Silero VAD if user installs TinyASR while app is running
                if vad.is_none() && last_vad_retry.elapsed() >= Duration::from_secs(3) {
                    last_vad_retry = Instant::now();
                    vad = SileroVadSegmenter::load(&vad_mode).ok();
                }

                // 1. Clean downsample to 16 kHz (exact 3:1 FIR Hann for 48 kHz)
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

                // 2. Emit amplitude at ~15 Hz for 3D Armillary Orb / Avatar
                if last_amp_emit.elapsed() >= Duration::from_millis(65) {
                    let sq: f64 = raw_16k.iter().map(|&x| (x as f64) * (x as f64)).sum();
                    let rms = (sq / raw_16k.len() as f64).sqrt() as f32;
                    let _ = app.emit("audio:amplitude", (rms * 9.0).min(1.0));
                    last_amp_emit = Instant::now();
                }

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

                // 3. Accumulate 16 kHz audio into exact 160-sample (10ms) blocks so RNNoise output
                //    and clean raw audio stay strictly 1:1 sample-locked with zero phase drift.
                pending_16k.extend_from_slice(&raw_16k);
                let usable = (pending_16k.len() / RNNOISE_16K_BLOCK) * RNNOISE_16K_BLOCK;
                if usable == 0 {
                    continue;
                }
                let aligned_raw: Vec<f32> = pending_16k.drain(..usable).collect();

                let vad_base = if neural_filter {
                    let (denoised, _vad_prob) = rnnoise.process_16k(&aligned_raw);
                    if denoised.len() == aligned_raw.len() {
                        denoised
                    } else {
                        aligned_raw.clone()
                    }
                } else {
                    aligned_raw.clone()
                };

                // Gentle USB-mic AGC applied ONLY to VAD gating (aligned_raw stays untouched for ASR)
                let vad_rms = {
                    let sq: f64 = vad_base.iter().map(|&x| (x as f64) * (x as f64)).sum();
                    (sq / vad_base.len().max(1) as f64).sqrt() as f32
                };
                let vad_gain = if vad_rms > 0.0015 && vad_rms < 0.05 {
                    (0.05 / vad_rms).min(4.0)
                } else {
                    1.0
                };
                let vad_input: Vec<f32> = if vad_gain > 1.05 {
                    vad_base.iter().map(|&x| (x * vad_gain).clamp(-1.0, 1.0)).collect()
                } else {
                    vad_base
                };

                // 4. Silero VAD segmentation on denoised stream, slicing exact paired clean audio
                let Some(ref mut vad_eng) = vad else {
                    continue;
                };
                let (_in_speech, completed_list) = vad_eng.push_paired(&vad_input, &aligned_raw);

                let media_active = media_w.load(Ordering::Relaxed);
                let min_len = if mode == "command" {
                    if media_active { 5_600 } else { 4_000 }
                } else {
                    3_600
                };
                let min_rms = if media_active { 0.020 } else { 0.006 };

                for clean_slice in completed_list {
                    let sq: f64 = clean_slice.iter().map(|&x| (x as f64) * (x as f64)).sum();
                    let seg_rms = (sq / clean_slice.len().max(1) as f64).sqrt() as f32;
                    if clean_slice.len() >= min_len && seg_rms >= min_rms {
                        if !stt_busy.load(Ordering::SeqCst) {
                            dispatch_stt(
                                app.clone(),
                                mode.clone(),
                                clean_slice,
                                cfg_store.clone(),
                                stt.clone(),
                                db.clone(),
                                stt_busy.clone(),
                            );
                        } else if mode == "command" {
                            pending_cmd = Some(clean_slice);
                        }
                    }
                }
            }
        });

        if let Ok(mut g) = self.session.lock() {
            *g = Some(RunningSession {
                stop_flag,
                worker: Some(worker),
                stream_thread: Some(stream_thread),
                media_poll_thread: Some(media_poll_thread),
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

        match res {
            Ok(out) => {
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
            Err(e) => {
                eprintln!("[TianJi STT] transcribe failed ({mode}): {e}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let out = downsample_to_16k(
            &input,
            48_000,
            &mut hp,
            &mut lp,
            &mut frac,
            &mut prev,
            &mut dec_buf,
        );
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
