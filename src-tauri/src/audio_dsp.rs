use crate::config::tianji_data_dir;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use libloading::{Library, Symbol};
use nnnoiseless::DenoiseState;
use serde::{Deserialize, Serialize};
use std::ffi::{c_char, CString};
use std::path::PathBuf;
use std::sync::Mutex;

#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::System::LibraryLoader::SetDllDirectoryW;

pub const RNNOISE_FRAME_SIZE: usize = DenoiseState::FRAME_SIZE; // 480 samples @ 48 kHz (10ms)
pub const SILERO_WINDOW_SIZE: usize = 512; // 512 samples @ 16 kHz (32ms)

pub fn sherpa_dir() -> PathBuf {
    tianji_data_dir().join("stt").join("sherpa")
}

pub fn sherpa_bin_dir() -> PathBuf {
    sherpa_dir().join("bin")
}

pub fn silero_model_path() -> PathBuf {
    sherpa_dir().join("silero_vad_v5.onnx")
}

pub fn sherpa_capi_dll_path() -> PathBuf {
    sherpa_bin_dir().join("sherpa-onnx-c-api.dll")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VadChunkResult {
    pub available: bool,
    pub in_speech: bool,
    pub vad_prob: f32,
    pub denoised_rms: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub segment_pcm16_base64: Option<String>,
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
        // Upsample 3× (16 kHz → 48 kHz) via linear interpolation and scale to RNNoise's [-32768, 32767] range
        for &s in samples_16k {
            let clamped = s.clamp(-1.0, 1.0);
            let p = self.prev_16k;
            self.in_buf_48k.push((p + (clamped - p) * (1.0 / 3.0)) * 32767.0);
            self.in_buf_48k.push((p + (clamped - p) * (2.0 / 3.0)) * 32767.0);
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

        // Decimate 3:1 back to 16 kHz with 3-tap [0.25, 0.5, 0.25] anti-aliasing filter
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

#[derive(Debug, Clone)]
pub(crate) struct VadSegment {
    pub start: usize,
    pub len: usize,
    pub samples: Vec<f32>,
}

/// Remove DC offset, reject quiet noise, and apply USB-mic-friendly RMS normalization (max gain 8.0×).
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
    if rms < 0.003 || peak < 0.015 {
        return None;
    }

    let target_rms = 0.12f32;
    let max_safe_gain = 0.88 / peak.max(1e-6);
    let gain = (target_rms / rms.max(1e-6)).min(8.0).min(max_safe_gain).max(1.0);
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

// ===== Exact C-API structs matching sherpa-onnx v1.13.8 sherpa-onnx/c-api/c-api.h =====

#[repr(C)]
struct SherpaOnnxSileroVadModelConfig {
    model: *const c_char,
    threshold: f32,
    min_silence_duration: f32,
    min_speech_duration: f32,
    window_size: i32,
    max_speech_duration: f32,
}

#[repr(C)]
struct SherpaOnnxTenVadModelConfig {
    model: *const c_char,
    threshold: f32,
    min_silence_duration: f32,
    min_speech_duration: f32,
    window_size: i32,
    max_speech_duration: f32,
}

#[repr(C)]
struct SherpaOnnxVadModelConfig {
    silero_vad: SherpaOnnxSileroVadModelConfig,
    sample_rate: i32,
    num_threads: i32,
    provider: *const c_char,
    debug: i32,
    ten_vad: SherpaOnnxTenVadModelConfig,
}

#[repr(C)]
struct SherpaOnnxSpeechSegment {
    start: i32,
    samples: *mut f32,
    n: i32,
}

enum SherpaVadOpaque {}

type FnCreateVad = unsafe extern "C" fn(*const SherpaOnnxVadModelConfig, f32) -> *const SherpaVadOpaque;
type FnDestroyVad = unsafe extern "C" fn(*const SherpaVadOpaque);
type FnAcceptWaveform = unsafe extern "C" fn(*const SherpaVadOpaque, *const f32, i32);
type FnEmpty = unsafe extern "C" fn(*const SherpaVadOpaque) -> i32;
type FnDetected = unsafe extern "C" fn(*const SherpaVadOpaque) -> i32;
type FnPop = unsafe extern "C" fn(*const SherpaVadOpaque);
type FnClear = unsafe extern "C" fn(*const SherpaVadOpaque);
type FnFront = unsafe extern "C" fn(*const SherpaVadOpaque) -> *const SherpaOnnxSpeechSegment;
type FnDestroySegment = unsafe extern "C" fn(*const SherpaOnnxSpeechSegment);

pub(crate) struct SileroVadEngine {
    lib: Library,
    vad: *const SherpaVadOpaque,
    mode: String,
    residual: Vec<f32>,
    _model_cstr: CString,
    _provider_cstr: CString,
}

// Safety: SileroVadEngine is always protected inside Mutex<...>
unsafe impl Send for SileroVadEngine {}

impl Drop for SileroVadEngine {
    fn drop(&mut self) {
        if !self.vad.is_null() {
            unsafe {
                if let Ok(destroy) =
                    self.lib.get::<FnDestroyVad>(b"SherpaOnnxDestroyVoiceActivityDetector\0")
                {
                    destroy(self.vad);
                }
            }
            self.vad = std::ptr::null();
        }
    }
}

impl SileroVadEngine {
    pub(crate) fn load(mode: &str) -> Result<Self, String> {
        let dll_path = sherpa_capi_dll_path();
        let model_path = silero_model_path();
        if !dll_path.exists() || !model_path.exists() {
            return Err("Missing sherpa-onnx-c-api.dll or silero_vad_v5.onnx".into());
        }

        #[cfg(windows)]
        unsafe {
            let wide: Vec<u16> = sherpa_bin_dir()
                .as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect();
            let _ = SetDllDirectoryW(PCWSTR(wide.as_ptr()));
        }

        let lib = unsafe {
            Library::new(&dll_path).map_err(|e| format!("Failed to load sherpa-onnx-c-api.dll: {e}"))?
        };
        let model_cstr = CString::new(model_path.to_string_lossy().as_bytes())
            .map_err(|e| e.to_string())?;
        let provider_cstr = CString::new("cpu").unwrap();

        let (threshold, min_silence, min_speech, max_speech) = if mode == "command" {
            (0.32f32, 0.55f32, 0.18f32, 11.0f32)
        } else {
            (0.35f32, 0.32f32, 0.16f32, 3.2f32)
        };

        let cfg = SherpaOnnxVadModelConfig {
            silero_vad: SherpaOnnxSileroVadModelConfig {
                model: model_cstr.as_ptr(),
                threshold,
                min_silence_duration: min_silence,
                min_speech_duration: min_speech,
                window_size: SILERO_WINDOW_SIZE as i32,
                max_speech_duration: max_speech,
            },
            sample_rate: 16_000,
            num_threads: 1,
            provider: provider_cstr.as_ptr(),
            debug: 0,
            ten_vad: SherpaOnnxTenVadModelConfig {
                model: std::ptr::null(),
                threshold: 0.5,
                min_silence_duration: 0.5,
                min_speech_duration: 0.25,
                window_size: 256,
                max_speech_duration: 20.0,
            },
        };

        let vad = unsafe {
            let create: Symbol<FnCreateVad> = lib
                .get(b"SherpaOnnxCreateVoiceActivityDetector\0")
                .map_err(|e| format!("Missing CreateVAD symbol: {e}"))?;
            create(&cfg, 30.0)
        };
        if vad.is_null() {
            return Err("SherpaOnnxCreateVoiceActivityDetector returned NULL".into());
        }

        Ok(Self {
            lib,
            vad,
            mode: mode.to_string(),
            residual: Vec::with_capacity(SILERO_WINDOW_SIZE * 2),
            _model_cstr: model_cstr,
            _provider_cstr: provider_cstr,
        })
    }

    pub(crate) fn clear(&mut self) {
        self.residual.clear();
        unsafe {
            if let Ok(f) = self.lib.get::<FnClear>(b"SherpaOnnxVoiceActivityDetectorClear\0") {
                f(self.vad);
            }
        }
    }

    /// Feeds 16 kHz f32 audio into Silero VAD v5.
    /// Returns `(currently_in_speech, completed_speech_segment_with_exact_sample_offset)`.
    pub(crate) fn push(&mut self, samples_16k: &[f32]) -> (bool, Option<VadSegment>) {
        self.residual.extend_from_slice(samples_16k);
        let mut completed: Option<VadSegment> = None;

        unsafe {
            let accept: Result<Symbol<FnAcceptWaveform>, _> =
                self.lib.get(b"SherpaOnnxVoiceActivityDetectorAcceptWaveform\0");
            let empty_fn: Result<Symbol<FnEmpty>, _> =
                self.lib.get(b"SherpaOnnxVoiceActivityDetectorEmpty\0");
            let front_fn: Result<Symbol<FnFront>, _> =
                self.lib.get(b"SherpaOnnxVoiceActivityDetectorFront\0");
            let pop_fn: Result<Symbol<FnPop>, _> =
                self.lib.get(b"SherpaOnnxVoiceActivityDetectorPop\0");
            let destroy_seg: Result<Symbol<FnDestroySegment>, _> =
                self.lib.get(b"SherpaOnnxDestroySpeechSegment\0");
            let detected_fn: Result<Symbol<FnDetected>, _> =
                self.lib.get(b"SherpaOnnxVoiceActivityDetectorDetected\0");

            if let (Ok(acc), Ok(is_empty), Ok(front), Ok(pop), Ok(dseg), Ok(det)) =
                (accept, empty_fn, front_fn, pop_fn, destroy_seg, detected_fn)
            {
                while self.residual.len() >= SILERO_WINDOW_SIZE {
                    acc(self.vad, self.residual.as_ptr(), SILERO_WINDOW_SIZE as i32);
                    self.residual.drain(..SILERO_WINDOW_SIZE);
                }

                while is_empty(self.vad) == 0 {
                    let seg_ptr = front(self.vad);
                    if !seg_ptr.is_null() {
                        let seg = &*seg_ptr;
                        if !seg.samples.is_null() && seg.n > 0 {
                            let slice = std::slice::from_raw_parts(seg.samples, seg.n as usize);
                            completed = Some(VadSegment {
                                start: seg.start.max(0) as usize,
                                len: seg.n as usize,
                                samples: slice.to_vec(),
                            });
                        }
                        dseg(seg_ptr);
                    }
                    pop(self.vad);
                }

                let in_speech = det(self.vad) != 0;
                return (in_speech, completed);
            }
        }
        (false, None)
    }
}

struct PipelineInner {
    rnnoise: RnnoiseStream,
    vad: Option<SileroVadEngine>,
    vad_init_failed: bool,
}

pub struct AudioPipeline {
    inner: Mutex<PipelineInner>,
}

impl Default for AudioPipeline {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioPipeline {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(PipelineInner {
                rnnoise: RnnoiseStream::new(),
                vad: None,
                vad_init_failed: false,
            }),
        }
    }

    pub fn is_vad_available(&self) -> bool {
        sherpa_capi_dll_path().exists() && silero_model_path().exists()
    }

    pub fn reset(&self, mode: &str) {
        if let Ok(mut g) = self.inner.lock() {
            g.rnnoise.reset();
            if let Some(ref mut v) = g.vad {
                if v.mode != mode {
                    g.vad = SileroVadEngine::load(mode).ok();
                } else {
                    v.clear();
                }
            }
        }
    }

    pub fn process_chunk(
        &self,
        pcm16_base64: &str,
        mode: &str,
        neural_filter_enabled: bool,
    ) -> VadChunkResult {
        let Ok(raw_bytes) = BASE64.decode(pcm16_base64.trim()) else {
            return VadChunkResult {
                available: false,
                in_speech: false,
                vad_prob: 0.0,
                denoised_rms: 0.0,
                segment_pcm16_base64: None,
            };
        };
        let raw_f32 = pcm16_le_to_f32(&raw_bytes);
        if raw_f32.is_empty() {
            return VadChunkResult {
                available: false,
                in_speech: false,
                vad_prob: 0.0,
                denoised_rms: 0.0,
                segment_pcm16_base64: None,
            };
        }

        let Ok(mut g) = self.inner.lock() else {
            return VadChunkResult {
                available: false,
                in_speech: false,
                vad_prob: 0.0,
                denoised_rms: 0.0,
                segment_pcm16_base64: None,
            };
        };

        let (processed, vad_prob) = if neural_filter_enabled {
            g.rnnoise.process_16k(&raw_f32)
        } else {
            (raw_f32, 0.0)
        };

        let denoised_rms = if processed.is_empty() {
            0.0
        } else {
            let sq: f64 = processed.iter().map(|&s| (s as f64) * (s as f64)).sum();
            (sq / processed.len() as f64).sqrt() as f32
        };

        // Lazily initialize Silero VAD v5 engine matching the requested mode
        let need_load = match g.vad.as_ref() {
            Some(v) => v.mode != mode,
            None => !g.vad_init_failed,
        };
        if need_load {
            match SileroVadEngine::load(mode) {
                Ok(engine) => {
                    g.vad = Some(engine);
                    g.vad_init_failed = false;
                }
                Err(e) => {
                    eprintln!("[TianJi SileroVAD] Init failed: {e}");
                    g.vad_init_failed = true;
                }
            }
        }

        let Some(ref mut vad) = g.vad else {
            return VadChunkResult {
                available: false,
                in_speech: false,
                vad_prob,
                denoised_rms,
                segment_pcm16_base64: None,
            };
        };

        let (in_speech, maybe_seg) = vad.push(&processed);
        let seg_b64 = maybe_seg
            .and_then(|s| normalize_speech_gentle(&s.samples))
            .map(|norm| BASE64.encode(f32_to_pcm16_le(&norm)));

        VadChunkResult {
            available: true,
            in_speech,
            vad_prob,
            denoised_rms,
            segment_pcm16_base64: seg_b64,
        }
    }

    /// Runs a fresh one-shot RNNoise denoise pass + gentle RMS normalization on a full utterance.
    #[allow(dead_code)]
    pub fn denoise_utterance(pcm16_bytes: &[u8]) -> Vec<u8> {
        let mut rn = RnnoiseStream::new();
        let f32s = pcm16_le_to_f32(pcm16_bytes);
        let (clean, _) = rn.process_16k(&f32s);
        if clean.is_empty() {
            return pcm16_bytes.to_vec();
        }
        match normalize_speech_gentle(&clean) {
            Some(norm) => f32_to_pcm16_le(&norm),
            None => f32_to_pcm16_le(&clean),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rnnoise_and_gentle_normalization() {
        let mut rn = RnnoiseStream::new();
        // Feed 0.2s of 440Hz tone at speech level
        let tone: Vec<f32> = (0..3200)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 16_000.0).sin() * 0.25)
            .collect();
        let (out, _vad) = rn.process_16k(&tone);
        assert!(out.len() > 2500);
        // Should preserve audio without NaN/Inf
        assert!(out.iter().all(|x| x.is_finite() && x.abs() <= 1.0));

        // Gentle normalization rejects quiet noise
        let quiet = vec![0.005f32; 4800];
        assert!(normalize_speech_gentle(&quiet).is_none());

        // Gentle normalization boosts quiet-but-valid USB mic speech by at most 8.0x
        let valid_speech: Vec<f32> = (0..4800)
            .map(|i| (2.0 * std::f32::consts::PI * 300.0 * i as f32 / 16_000.0).sin() * 0.05)
            .collect();
        let norm = normalize_speech_gentle(&valid_speech).expect("should accept valid speech");
        let max_out = norm.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        assert!(max_out <= 0.05 * 8.01 && max_out > 0.12, "max_out={max_out}");
    }

    #[test]
    #[ignore]
    fn live_test_silero_vad_v5() {
        let pipe = AudioPipeline::new();
        assert!(pipe.is_vad_available(), "Silero VAD files missing");
        // Feed 1.5s of silence → must NOT trigger speech
        let silence = vec![0i16; 1024];
        let sil_b64 = BASE64.encode(f32_to_pcm16_le(&silence.iter().map(|&x| x as f32).collect::<Vec<_>>()));
        for _ in 0..10 {
            let res = pipe.process_chunk(&sil_b64, "wake", true);
            assert!(res.available, "Silero VAD failed to initialize");
            assert!(res.segment_pcm16_base64.is_none());
        }
        println!("Silero VAD v5 + RNNoise initialized and verified cleanly!");
    }
}
