use crate::config::tianji_data_dir;
use nnnoiseless::DenoiseState;
use std::collections::VecDeque;
use std::path::PathBuf;
use tinyasr::{Vad, VadState};

pub const RNNOISE_FRAME_SIZE: usize = DenoiseState::FRAME_SIZE; // 480 samples @ 48 kHz (10ms)
pub const SILERO_WINDOW_SIZE: usize = 512; // 512 samples @ 16 kHz (32ms)
const PRE_ROLL_SAMPLES: usize = 4_000; // 250 ms clean pre-roll @ 16 kHz

pub fn sherpa_dir() -> PathBuf {
    tianji_data_dir().join("stt").join("sherpa")
}

pub fn sherpa_bin_dir() -> PathBuf {
    sherpa_dir().join("bin")
}

pub fn silero_model_path() -> PathBuf {
    let tiny_vad = tianji_data_dir()
        .join("stt")
        .join("tinyasr")
        .join("silero_vad.onnx");
    if tiny_vad.exists() {
        return tiny_vad;
    }
    let legacy = sherpa_dir().join("silero_vad_v5.onnx");
    if legacy.exists() {
        return legacy;
    }
    tiny_vad
}

/// Pure-Rust RNNoise stream wrapper (operates internally at 48 kHz, accepts/returns 16 kHz f32 in [-1, 1]).
pub struct RnnoiseStream {
    state: Box<DenoiseState<'static>>,
    in_buf_48k: Vec<f32>,
    prev_16k: f32,
}

impl Default for RnnoiseStream {
    fn default() -> Self {
        Self::new()
    }
}

impl RnnoiseStream {
    pub fn new() -> Self {
        Self {
            state: DenoiseState::new(),
            in_buf_48k: Vec::with_capacity(RNNOISE_FRAME_SIZE * 4),
            prev_16k: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.state = DenoiseState::new();
        self.in_buf_48k.clear();
        self.prev_16k = 0.0;
    }

    /// Denoises a chunk of 16 kHz f32 samples in [-1.0, 1.0].
    /// Returns `(denoised_16k_samples, max_neural_vad_prob)`.
    pub fn process_16k(&mut self, samples_16k: &[f32]) -> (Vec<f32>, f32) {
        if samples_16k.is_empty() {
            return (Vec::new(), 0.0);
        }
        for &s in samples_16k {
            let clamped = s.clamp(-1.0, 1.0);
            let p = self.prev_16k;
            self.in_buf_48k
                .push((p + (clamped - p) * (1.0 / 3.0)) * 32767.0);
            self.in_buf_48k
                .push((p + (clamped - p) * (2.0 / 3.0)) * 32767.0);
            self.in_buf_48k.push(clamped * 32767.0);
            self.prev_16k = clamped;
        }

        let mut out_48k = Vec::with_capacity(self.in_buf_48k.len());
        let mut frame_out = [0.0f32; RNNOISE_FRAME_SIZE];
        let mut max_vad = 0.0f32;

        while self.in_buf_48k.len() >= RNNOISE_FRAME_SIZE {
            let vad_prob = self
                .state
                .process_frame(&mut frame_out, &self.in_buf_48k[..RNNOISE_FRAME_SIZE]);
            if vad_prob > max_vad {
                max_vad = vad_prob;
            }
            out_48k.extend_from_slice(&frame_out);
            self.in_buf_48k.drain(..RNNOISE_FRAME_SIZE);
        }

        let mut out_16k = Vec::with_capacity(out_48k.len() / 3);
        let frames = out_48k.len() / 3;
        for i in 0..frames {
            let c = i * 3 + 1;
            let l = if c > 0 { out_48k[c - 1] } else { out_48k[c] };
            let m = out_48k[c];
            let r = if c + 1 < out_48k.len() {
                out_48k[c + 1]
            } else {
                out_48k[c]
            };
            let filtered = (0.25 * l + 0.5 * m + 0.25 * r) / 32767.0;
            out_16k.push(filtered.clamp(-1.0, 1.0));
        }

        (out_16k, max_vad)
    }
}

/// Remove DC offset, reject quiet noise, and apply USB-mic-friendly RMS normalization (max gain 5.0×).
pub fn normalize_speech_gentle(samples: &[f32]) -> Option<Vec<f32>> {
    if samples.len() < 2_400 {
        return None;
    }
    let mean = samples.iter().sum::<f32>() / samples.len() as f32;
    let mut centered: Vec<f32> = samples.iter().map(|&s| s - mean).collect();

    let mut sq = 0.0f64;
    let mut peak = 0.0f32;
    for &s in &centered {
        sq += (s as f64) * (s as f64);
        let a = s.abs();
        if a > peak {
            peak = a;
        }
    }
    let rms = (sq / centered.len() as f64).sqrt() as f32;
    if rms < 0.004 || peak < 0.018 {
        return None;
    }

    let target_rms = 0.12f32;
    let max_safe_gain = 0.88 / peak.max(1e-6);
    let gain = (target_rms / rms.max(1e-6)).min(5.0).min(max_safe_gain).max(1.0);
    if gain > 1.001 {
        for s in &mut centered {
            *s = (*s * gain).clamp(-1.0, 1.0);
        }
    }
    Some(centered)
}

pub fn pcm16_le_to_f32(bytes: &[u8]) -> Vec<f32> {
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.chunks_exact(2) {
        let s = i16::from_le_bytes([chunk[0], chunk[1]]);
        out.push(s as f32 / 32768.0);
    }
    out
}

pub fn f32_to_pcm16_le(samples: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 2);
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

#[derive(Debug, Clone, Copy)]
struct VadModeParams {
    threshold: f32,
    min_silence_samples: usize,
    min_speech_samples: usize,
    max_speech_samples: usize,
    tail_pad_samples: usize,
}

impl VadModeParams {
    fn for_mode(mode: &str) -> Self {
        if mode == "command" {
            Self {
                threshold: 0.48,
                min_silence_samples: 10_400, // 650 ms
                min_speech_samples: 4_000,   // 250 ms
                max_speech_samples: 176_000, // 11 s
                tail_pad_samples: 2_400,     // 150 ms
            }
        } else {
            Self {
                threshold: 0.54,
                min_silence_samples: 6_080, // 380 ms
                min_speech_samples: 3_840,  // 240 ms
                max_speech_samples: 48_000, // 3 s
                tail_pad_samples: 2_400,    // 150 ms
            }
        }
    }
}

/// Deterministic speech segment accumulator that preserves exact pre-roll and trims dead trailing silence.
pub(crate) struct VadGateState {
    mode: String,
    params: VadModeParams,
    pre_roll: VecDeque<f32>,
    active_speech: Vec<f32>,
    in_speech: bool,
    speech_samples: usize,
    silence_samples: usize,
    tail_kept: usize,
}

impl VadGateState {
    pub(crate) fn new(mode: &str) -> Self {
        Self {
            mode: mode.to_string(),
            params: VadModeParams::for_mode(mode),
            pre_roll: VecDeque::with_capacity(PRE_ROLL_SAMPLES + SILERO_WINDOW_SIZE),
            active_speech: Vec::new(),
            in_speech: false,
            speech_samples: 0,
            silence_samples: 0,
            tail_kept: 0,
        }
    }

    pub(crate) fn set_mode(&mut self, mode: &str) {
        if self.mode != mode {
            self.mode = mode.to_string();
            self.params = VadModeParams::for_mode(mode);
        }
        self.reset();
    }

    pub(crate) fn reset(&mut self) {
        self.pre_roll.clear();
        self.active_speech.clear();
        self.in_speech = false;
        self.speech_samples = 0;
        self.silence_samples = 0;
        self.tail_kept = 0;
    }

    pub(crate) fn is_in_speech(&self) -> bool {
        self.in_speech
    }

    /// Processes a single 512-sample raw window paired with its Silero speech probability.
    /// Returns `Some(utterance)` when an utterance completes.
    pub(crate) fn step_window(&mut self, raw_win: &[f32], prob: f32) -> Option<Vec<f32>> {
        if !self.in_speech {
            if prob >= self.params.threshold {
                self.in_speech = true;
                self.active_speech.clear();
                self.active_speech.extend(self.pre_roll.iter().copied());
                self.active_speech.extend_from_slice(raw_win);
                self.pre_roll.clear();
                self.speech_samples = raw_win.len();
                self.silence_samples = 0;
                self.tail_kept = 0;
            } else {
                for &s in raw_win {
                    if self.pre_roll.len() >= PRE_ROLL_SAMPLES {
                        self.pre_roll.pop_front();
                    }
                    self.pre_roll.push_back(s);
                }
            }
            return None;
        }

        if prob >= self.params.threshold * 0.85 {
            self.silence_samples = 0;
            self.tail_kept = 0;
            self.active_speech.extend_from_slice(raw_win);
            self.speech_samples += raw_win.len();
        } else {
            self.silence_samples += raw_win.len();
            if self.tail_kept < self.params.tail_pad_samples {
                self.active_speech.extend_from_slice(raw_win);
                self.tail_kept += raw_win.len();
            }
        }

        if self.silence_samples >= self.params.min_silence_samples
            || self.speech_samples >= self.params.max_speech_samples
        {
            let ready = if self.speech_samples >= self.params.min_speech_samples {
                Some(std::mem::take(&mut self.active_speech))
            } else {
                self.active_speech.clear();
                None
            };
            self.in_speech = false;
            self.speech_samples = 0;
            self.silence_samples = 0;
            self.tail_kept = 0;
            self.pre_roll.clear();
            return ready;
        }

        None
    }
}

/// Pure-Rust Silero VAD v5/v6 segmenter powered by `tinyasr::Vad` (zero `unsafe`, zero DLLs).
pub(crate) struct SileroVadSegmenter {
    vad: Vad,
    state: VadState,
    gate: VadGateState,
    denoised_residual: Vec<f32>,
    raw_residual: Vec<f32>,
}

impl SileroVadSegmenter {
    pub(crate) fn load(mode: &str) -> Result<Self, String> {
        let model_path = silero_model_path();
        if !model_path.exists() {
            return Err(format!("Missing Silero VAD ONNX at {}", model_path.display()));
        }
        let bytes = std::fs::read(&model_path)
            .map_err(|e| format!("Failed to read Silero VAD ONNX: {e}"))?;
        let vad = Vad::from_onnx(&bytes).map_err(|e| format!("Silero VAD load error: {e}"))?;
        Ok(Self {
            vad,
            state: VadState::new(),
            gate: VadGateState::new(mode),
            denoised_residual: Vec::with_capacity(SILERO_WINDOW_SIZE * 2),
            raw_residual: Vec::with_capacity(SILERO_WINDOW_SIZE * 2),
        })
    }

    pub(crate) fn set_mode(&mut self, mode: &str) {
        self.gate.set_mode(mode);
        self.clear();
    }

    pub(crate) fn clear(&mut self) {
        self.denoised_residual.clear();
        self.raw_residual.clear();
        self.state = VadState::new();
        self.gate.reset();
    }

    /// Feeds paired `(denoised_for_vad, untouched_raw_for_asr)` 16 kHz chunks.
    /// Returns `(currently_in_speech, all_completed_clean_segments)`.
    pub(crate) fn push_paired(
        &mut self,
        vad_samples_16k: &[f32],
        raw_samples_16k: &[f32],
    ) -> (bool, Vec<Vec<f32>>) {
        debug_assert_eq!(vad_samples_16k.len(), raw_samples_16k.len());
        self.denoised_residual.extend_from_slice(vad_samples_16k);
        self.raw_residual.extend_from_slice(raw_samples_16k);

        let mut completed = Vec::new();
        while self.denoised_residual.len() >= SILERO_WINDOW_SIZE
            && self.raw_residual.len() >= SILERO_WINDOW_SIZE
        {
            let prob = self
                .vad
                .chunk(&mut self.state, &self.denoised_residual[..SILERO_WINDOW_SIZE]);
            let raw_win = &self.raw_residual[..SILERO_WINDOW_SIZE];
            if let Some(seg) = self.gate.step_window(raw_win, prob) {
                completed.push(seg);
            }
            self.denoised_residual.drain(..SILERO_WINDOW_SIZE);
            self.raw_residual.drain(..SILERO_WINDOW_SIZE);
        }

        (self.gate.is_in_speech(), completed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rnnoise_and_gentle_normalization() {
        let mut rn = RnnoiseStream::new();
        let tone: Vec<f32> = (0..3200)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 16_000.0).sin() * 0.25)
            .collect();
        let (out, _vad) = rn.process_16k(&tone);
        assert!(out.len() > 2500);
        assert!(out.iter().all(|x| x.is_finite() && x.abs() <= 1.0));

        let quiet = vec![0.005f32; 4800];
        assert!(normalize_speech_gentle(&quiet).is_none());

        let valid_speech: Vec<f32> = (0..4800)
            .map(|i| (2.0 * std::f32::consts::PI * 300.0 * i as f32 / 16_000.0).sin() * 0.05)
            .collect();
        let norm = normalize_speech_gentle(&valid_speech).expect("should accept valid speech");
        let max_out = norm.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        assert!(max_out <= 0.05 * 5.01 && max_out > 0.11, "max_out={max_out}");
    }

    #[test]
    fn test_vad_gate_preroll_and_trim_silence() {
        let mut gate = VadGateState::new("wake");
        // Feed 10 silent pre-roll windows tagged with 0.1..1.0 marker
        for w in 0..10 {
            let win = vec![0.01f32 * (w as f32 + 1.0); SILERO_WINDOW_SIZE];
            assert!(gate.step_window(&win, 0.05).is_none());
        }
        // Feed 10 speech windows (10 * 512 = 5120 > min_speech 3840)
        for _ in 0..10 {
            let win = vec![0.5f32; SILERO_WINDOW_SIZE];
            assert!(gate.step_window(&win, 0.90).is_none());
        }
        assert!(gate.is_in_speech());

        // Feed 13 silent windows (13 * 512 = 6656 >= min_silence 6080)
        let mut emitted = None;
        for _ in 0..13 {
            let win = vec![0.0f32; SILERO_WINDOW_SIZE];
            if let Some(seg) = gate.step_window(&win, 0.02) {
                emitted = Some(seg);
            }
        }
        let seg = emitted.expect("should emit completed utterance");
        // Pre-roll (<=4000) + speech (5120) + bounded tail (~2560), NOT 6656 trailing silence!
        assert!(seg.len() >= 5120 + 3584);
        assert!(seg.len() <= 4000 + 5120 + 2560);
        // Verify earliest pre-roll sample is preserved at start
        assert!((seg[0] - 0.03).abs() < 0.001 || (seg[0] - 0.01).abs() < 0.001);
        assert!(!gate.is_in_speech());
    }

    #[test]
    fn test_rnnoise_160_block_exact_parity() {
        let mut rn = RnnoiseStream::new();
        let mut pending_16k: Vec<f32> = Vec::new();
        let chunk_sizes = [73usize, 100, 147, 213, 512, 99, 160, 41, 319];
        let mut total_in = 0usize;
        let mut total_aligned = 0usize;
        let mut total_denoised = 0usize;

        for (idx, &sz) in chunk_sizes.iter().enumerate() {
            let chunk: Vec<f32> = (0..sz)
                .map(|i| ((idx * 100 + i) as f32 * 0.05).sin() * 0.2)
                .collect();
            total_in += chunk.len();
            pending_16k.extend_from_slice(&chunk);
            let usable = (pending_16k.len() / 160) * 160;
            if usable == 0 {
                continue;
            }
            let aligned_raw: Vec<f32> = pending_16k.drain(..usable).collect();
            let (denoised, _) = rn.process_16k(&aligned_raw);
            assert_eq!(denoised.len(), aligned_raw.len());
            total_aligned += aligned_raw.len();
            total_denoised += denoised.len();
        }
        assert_eq!(total_aligned, total_denoised);
        assert_eq!(total_aligned + pending_16k.len(), total_in);
    }
}
