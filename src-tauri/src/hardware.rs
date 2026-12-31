use std::sync::OnceLock;
use serde::{Deserialize, Serialize};
use std::process::{Command, Stdio};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareProfile {
    pub cpu_threads: usize,
    pub ram_total_gb: f32,
    pub gpu_name: String,
    pub gpu_vendor: String,
    pub vram_mb: u64,
    pub has_nvidia_cuda: bool,
    pub recommended_threads: usize,
    pub recommended_stt: String,
    pub recommended_local_model: String,
    pub recommended_local_vision_model: String,
    pub summary: String,
}

pub fn recommend_local_models(
    vram_mb: u64,
    ram_total_gb: f32,
    has_nvidia_cuda: bool,
) -> (&'static str, &'static str) {
    if has_nvidia_cuda && vram_mb >= 22_000 {
        ("qwen2.5:32b", "qwen2.5vl:7b")
    } else if has_nvidia_cuda && vram_mb >= 11_000 {
        ("qwen2.5:14b", "qwen2.5vl:7b")
    } else if has_nvidia_cuda && vram_mb >= 5_500 {
        ("qwen2.5:7b", "qwen2.5vl:7b")
    } else if ram_total_gb >= 24.0 {
        ("qwen2.5:7b", "qwen2.5vl:3b")
    } else {
        ("qwen2.5:3b", "qwen2.5vl:3b")
    }
}

static HARDWARE_CACHE: OnceLock<HardwareProfile> = OnceLock::new();

#[cfg(windows)]
fn get_total_ram_gb() -> f32 {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    unsafe {
        let mut status = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut status).is_ok() {
            return (status.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0)) as f32;
        }
    }
    8.0
}

#[cfg(not(windows))]
fn get_total_ram_gb() -> f32 {
    8.0
}

fn probe_nvidia_smi() -> Option<(String, u64)> {
    let mut cmd = Command::new("nvidia-smi");
    cmd.args(["--query-gpu=name,memory.total", "--format=csv,noheader,nounits"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW

    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let first_line = text.lines().find(|l| !l.trim().is_empty())?;
    let mut parts = first_line.splitn(2, ',');
    let name = parts.next()?.trim().to_string();
    let vram_mb = parts.next()?.trim().parse::<u64>().ok().unwrap_or(0);
    if name.is_empty() {
        return None;
    }
    Some((name, vram_mb))
}

#[cfg(windows)]
fn probe_windows_gpu_name() -> Option<(String, String)> {
    let mut cmd = Command::new("powershell");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "(Get-CimInstance Win32_VideoController | Select-Object -First 1 -ExpandProperty Name)",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let name = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if name.is_empty() {
        return None;
    }
    let lower = name.to_lowercase();
    let vendor = if lower.contains("nvidia") || lower.contains("geforce") || lower.contains("quadro") || lower.contains("rtx") {
        "nvidia"
    } else if lower.contains("amd") || lower.contains("radeon") {
        "amd"
    } else if lower.contains("intel") || lower.contains("uhd") || lower.contains("iris") || lower.contains("arc") {
        "intel"
    } else {
        "unknown"
    };
    Some((name, vendor.to_string()))
}

#[cfg(not(windows))]
fn probe_windows_gpu_name() -> Option<(String, String)> {
    None
}

fn compute_hardware_profile() -> HardwareProfile {
    let cpu_threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let recommended_threads = (cpu_threads / 2).clamp(2, 8);
    let ram_total_gb = (get_total_ram_gb() * 10.0).round() / 10.0;

    let (gpu_name, gpu_vendor, vram_mb, has_nvidia_cuda) = if let Some((name, vram)) = probe_nvidia_smi() {
        (name, "nvidia".to_string(), vram, vram >= 2000)
    } else if let Some((name, vendor)) = probe_windows_gpu_name() {
        (name, vendor, 0, false)
    } else {
        ("CPU Only".to_string(), "unknown".to_string(), 0, false)
    };

    let recommended_stt = if crate::stt::is_tinyasr_available() {
        "tinyasr_vi".to_string()
    } else if has_nvidia_cuda
        && crate::stt::whisper_cuda_bin_path().exists()
        && crate::stt::stt_dir().join("ggml-large-v3-turbo-q5_0.bin").exists()
    {
        "accurate_turbo".to_string()
    } else if crate::stt::is_zipformer_available() {
        "zipformer_vi".to_string()
    } else {
        "tinyasr_vi".to_string()
    };

    let gpu_label = if has_nvidia_cuda && vram_mb > 0 {
        format!("{gpu_name} ({:.1} GB VRAM · CUDA)", vram_mb as f32 / 1024.0)
    } else {
        format!("{gpu_name} (chế độ CPU)")
    };

    let summary = format!("{cpu_threads} luồng CPU · {ram_total_gb:.1} GB RAM · {gpu_label}");

    let (rec_local, rec_local_vision) =
        recommend_local_models(vram_mb, ram_total_gb, has_nvidia_cuda);

    HardwareProfile {
        cpu_threads,
        ram_total_gb,
        gpu_name,
        gpu_vendor,
        vram_mb,
        has_nvidia_cuda,
        recommended_threads,
        recommended_stt,
        recommended_local_model: rec_local.to_string(),
        recommended_local_vision_model: rec_local_vision.to_string(),
        summary,
    }
}

pub fn detect_hardware_profile() -> HardwareProfile {
    HARDWARE_CACHE.get_or_init(compute_hardware_profile).clone()
}

pub fn can_use_cuda_whisper() -> bool {
    detect_hardware_profile().has_nvidia_cuda
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_hardware_profile_valid() {
        let p = detect_hardware_profile();
        assert!(p.cpu_threads >= 1);
        assert!(p.recommended_threads >= 2 && p.recommended_threads <= 8);
        assert!(!p.summary.is_empty());
        assert!(matches!(
            p.recommended_stt.as_str(),
            "tinyasr_vi" | "accurate_turbo" | "zipformer_vi" | "fast_small"
        ));
        assert!(!p.recommended_local_model.is_empty());
        assert!(!p.recommended_local_vision_model.is_empty());
    }

    #[test]
    fn test_recommend_local_models_tiers() {
        assert_eq!(recommend_local_models(24_576, 32.0, true), ("qwen2.5:32b", "qwen2.5vl:7b"));
        assert_eq!(recommend_local_models(12_288, 32.0, true), ("qwen2.5:14b", "qwen2.5vl:7b"));
        assert_eq!(recommend_local_models(8_192, 16.0, true), ("qwen2.5:7b", "qwen2.5vl:7b"));
        assert_eq!(recommend_local_models(0, 32.0, false), ("qwen2.5:7b", "qwen2.5vl:3b"));
        assert_eq!(recommend_local_models(4_096, 16.0, true), ("qwen2.5:3b", "qwen2.5vl:3b"));
    }
}
