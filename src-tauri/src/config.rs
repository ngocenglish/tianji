use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

const DPAPI_PREFIX: &str = "dpapi:";

#[cfg(windows)]
fn encrypt_secret(plain: &str) -> Result<String, String> {
    let trimmed = plain.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.starts_with(DPAPI_PREFIX) {
        return Ok(trimmed.to_string());
    }
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let mut input_bytes = trimmed.as_bytes().to_vec();
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: input_bytes.len() as u32,
        pbData: input_bytes.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    let res = unsafe {
        CryptProtectData(
            &in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    match res {
        Ok(()) if !out_blob.pbData.is_null() && out_blob.cbData > 0 => {
            let cipher = unsafe {
                std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize)
            };
            let encoded = format!("{DPAPI_PREFIX}{}", BASE64.encode(cipher));
            unsafe {
                let _ = LocalFree(HLOCAL(out_blob.pbData as *mut _));
            }
            Ok(encoded)
        }
        Ok(()) => Err("DPAPI CryptProtectData returned empty buffer".into()),
        Err(e) => Err(format!("DPAPI CryptProtectData failed: {e}")),
    }
}

#[cfg(not(windows))]
fn encrypt_secret(plain: &str) -> Result<String, String> {
    Ok(plain.trim().to_string())
}

#[cfg(windows)]
fn decrypt_secret(stored: &str) -> String {
    let trimmed = stored.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let Some(b64) = trimmed.strip_prefix(DPAPI_PREFIX) else {
        // Legacy plaintext value
        return trimmed.to_string();
    };
    let Ok(mut cipher_bytes) = BASE64.decode(b64) else {
        return String::new();
    };
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: cipher_bytes.len() as u32,
        pbData: cipher_bytes.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    let ok = unsafe {
        CryptUnprotectData(
            &in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok.is_ok() && !out_blob.pbData.is_null() && out_blob.cbData > 0 {
        let plain = unsafe {
            std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize)
        };
        let decoded = String::from_utf8_lossy(plain).to_string();
        unsafe {
            let _ = LocalFree(HLOCAL(out_blob.pbData as *mut _));
        }
        return decoded;
    }
    String::new()
}

#[cfg(not(windows))]
fn decrypt_secret(stored: &str) -> String {
    stored.trim().to_string()
}

pub const DEFAULT_VOICE: &str = "zh-CN-XiaoxiaoNeural";
pub const DEFAULT_GEMINI_MODEL: &str = "gemini-2.5-flash";
pub const DEFAULT_ANTHROPIC_BASE_URL: &str = "https://api.anthropic.com";
pub const DEFAULT_ANTHROPIC_MODEL: &str = "claude-sonnet-4-5";
pub const DEFAULT_LOCAL_MODEL: &str = "qwen2.5:3b";
pub const DEFAULT_LOCAL_VISION_MODEL: &str = "qwen2.5vl:3b";
pub const DEFAULT_OPENAI_BASE_URL: &str = "http://localhost:11434/v1";
pub const DEFAULT_OPENAI_MODEL: &str = "qwen2.5:7b";
pub const DEFAULT_READY_GREETING: &str = "Hệ thống Thiên Cơ đã sẵn sàng, xin chủ nhân phân phó.";

pub const ALLOWED_FEMALE_VOICES: &[&str] = &[
    "zh-CN-XiaoxiaoNeural",
    "zh-CN-XiaoyiNeural",
    "vi-VN-HoaiMyNeural",
    "Vindemiatrix",
    "Leda",
    "Kore",
    "Aoede",
    "Achernar",
    "Sulafat",
    "Zephyr",
    "Despina",
    "Callirrhoe",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceCatalogItem {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gender: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

pub fn female_voice_catalog() -> Vec<VoiceCatalogItem> {
    vec![
        VoiceCatalogItem {
            id: "zh-CN-XiaoxiaoNeural".into(),
            label: "Xiaoxiao (Natural) (Mainland) — mặc định".into(),
            language_code: Some("zh-CN".into()),
            gender: Some("female".into()),
            description: Some("Giọng nữ cổ phong trung quốc thanh tao, chuẩn Bắc Kinh".into()),
        },
        VoiceCatalogItem {
            id: "zh-CN-XiaoyiNeural".into(),
            label: "Xiaoyi (Natural) (Mainland) — Tiểu Nghệ trẻ trung".into(),
            language_code: Some("zh-CN".into()),
            gender: Some("female".into()),
            description: Some("Giọng nữ trong trẻo, linh hoạt".into()),
        },
        VoiceCatalogItem {
            id: "vi-VN-HoaiMyNeural".into(),
            label: "Hoài My (Natural) — Nữ Việt Nam chuẩn".into(),
            language_code: Some("vi-VN".into()),
            gender: Some("female".into()),
            description: Some("Giọng nữ tiếng Việt tự nhiên".into()),
        },
        VoiceCatalogItem {
            id: "Vindemiatrix".into(),
            label: "Vindemiatrix — Thanh cao, tiên tử".into(),
            language_code: Some("multi".into()),
            gender: Some("female".into()),
            description: Some("Gemini Live".into()),
        },
        VoiceCatalogItem {
            id: "Leda".into(),
            label: "Leda — Trẻ trung, trong trẻo".into(),
            language_code: Some("multi".into()),
            gender: Some("female".into()),
            description: Some("Gemini Live".into()),
        },
        VoiceCatalogItem {
            id: "Kore".into(),
            label: "Kore — Điềm tĩnh, uy nghi".into(),
            language_code: Some("multi".into()),
            gender: Some("female".into()),
            description: Some("Gemini Live".into()),
        },
        VoiceCatalogItem {
            id: "Aoede".into(),
            label: "Aoede — Bay bổng, thanh thoát".into(),
            language_code: Some("multi".into()),
            gender: Some("female".into()),
            description: Some("Gemini Live".into()),
        },
    ]
}

pub fn sanitize_female_voice(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("zh-CN-XiaoxiaoMultilingualNeural") {
        return DEFAULT_VOICE.to_string();
    }
    if ALLOWED_FEMALE_VOICES.iter().any(|v| v.eq_ignore_ascii_case(trimmed)) {
        for v in ALLOWED_FEMALE_VOICES {
            if v.eq_ignore_ascii_case(trimmed) {
                return (*v).to_string();
            }
        }
    }
    DEFAULT_VOICE.to_string()
}

pub fn default_wake_phrases() -> Vec<String> {
    vec!["Tiểu Cơ".to_string(), "Tiểu Linh".to_string()]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoredConfig {
    pub llm_provider: String,
    pub local_model: String,
    pub local_supports_tools: bool,
    pub local_supports_vision: bool,
    pub skydive_mode: String,
    pub local_vision_model: String,
    pub stt_model: String,
    pub mic_device_id: String,
    pub neural_audio_filter: bool,
    pub avatar_mode: String,
    pub api_key: String,
    pub gemini_model: String,
    pub openai_base_url: String,
    pub openai_api_key: String,
    pub openai_model: String,
    pub openai_supports_tools: bool,
    pub openai_supports_vision: bool,
    pub anthropic_base_url: String,
    pub anthropic_api_key: String,
    pub anthropic_model: String,
    pub anthropic_supports_vision: bool,
    pub grounder_base_url: String,
    pub grounder_api_key: String,
    pub grounder_model: String,
    pub voice: String,
    pub voice_style: String,
    pub ethereal_voice_effect: bool,
    pub screen_vision_fps_ms: u32,
    pub sfx_enabled: bool,
    pub confirm_sensitive_actions: bool,
    pub thinking_level: String,
    pub auto_launch: bool,
    pub start_hidden: bool,
    pub wake_word_enabled: bool,
    pub wake_phrases: Vec<String>,
    pub ready_greeting: String,
    pub auto_greet_on_awaken: bool,
    pub auto_sleep_seconds: u32,
}

impl Default for StoredConfig {
    fn default() -> Self {
        Self {
            llm_provider: "gemini".to_string(),
            local_model: DEFAULT_LOCAL_MODEL.to_string(),
            local_supports_tools: true,
            local_supports_vision: false,
            skydive_mode: "auto".to_string(),
            local_vision_model: DEFAULT_LOCAL_VISION_MODEL.to_string(),
            stt_model: "tinyasr_vi".to_string(),
            mic_device_id: String::new(),
            neural_audio_filter: true,
            avatar_mode: "maiden_25d".to_string(),
            api_key: String::new(),
            gemini_model: DEFAULT_GEMINI_MODEL.to_string(),
            openai_base_url: DEFAULT_OPENAI_BASE_URL.to_string(),
            openai_api_key: String::new(),
            openai_model: DEFAULT_OPENAI_MODEL.to_string(),
            openai_supports_tools: true,
            openai_supports_vision: false,
            anthropic_base_url: DEFAULT_ANTHROPIC_BASE_URL.to_string(),
            anthropic_api_key: String::new(),
            anthropic_model: DEFAULT_ANTHROPIC_MODEL.to_string(),
            anthropic_supports_vision: true,
            grounder_base_url: String::new(),
            grounder_api_key: String::new(),
            grounder_model: String::new(),
            voice: DEFAULT_VOICE.to_string(),
            voice_style: "guofeng_zh".to_string(),
            ethereal_voice_effect: true,
            screen_vision_fps_ms: 1500,
            sfx_enabled: true,
            confirm_sensitive_actions: true,
            thinking_level: "low".to_string(),
            auto_launch: true,
            start_hidden: false,
            wake_word_enabled: true,
            wake_phrases: default_wake_phrases(),
            ready_greeting: DEFAULT_READY_GREETING.to_string(),
            auto_greet_on_awaken: true,
            auto_sleep_seconds: 90,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TianjiConfig {
    pub llm_provider: String,
    pub local_model: String,
    pub local_supports_tools: bool,
    pub local_supports_vision: bool,
    pub skydive_mode: String,
    pub local_vision_model: String,
    pub stt_model: String,
    pub mic_device_id: String,
    pub neural_audio_filter: bool,
    pub avatar_mode: String,
    pub has_api_key: bool,
    pub masked_api_key: String,
    pub gemini_model: String,
    pub openai_base_url: String,
    pub has_openai_api_key: bool,
    pub masked_openai_api_key: String,
    pub openai_model: String,
    pub openai_supports_tools: bool,
    pub openai_supports_vision: bool,
    pub anthropic_base_url: String,
    pub has_anthropic_api_key: bool,
    pub masked_anthropic_api_key: String,
    pub anthropic_model: String,
    pub anthropic_supports_vision: bool,
    pub grounder_base_url: String,
    pub has_grounder_api_key: bool,
    pub masked_grounder_api_key: String,
    pub grounder_model: String,
    pub voice: String,
    pub voice_style: String,
    pub ethereal_voice_effect: bool,
    pub screen_vision_fps_ms: u32,
    pub sfx_enabled: bool,
    pub confirm_sensitive_actions: bool,
    pub thinking_level: String,
    pub auto_launch: bool,
    pub start_hidden: bool,
    pub wake_word_enabled: bool,
    pub wake_phrases: Vec<String>,
    pub ready_greeting: String,
    pub auto_greet_on_awaken: bool,
    pub auto_sleep_seconds: u32,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TianjiConfigUpdate {
    pub llm_provider: Option<String>,
    pub local_model: Option<String>,
    pub local_supports_tools: Option<bool>,
    pub local_supports_vision: Option<bool>,
    pub skydive_mode: Option<String>,
    pub local_vision_model: Option<String>,
    pub stt_model: Option<String>,
    pub mic_device_id: Option<String>,
    pub neural_audio_filter: Option<bool>,
    pub avatar_mode: Option<String>,
    pub api_key: Option<String>,
    pub clear_api_key: Option<bool>,
    pub gemini_model: Option<String>,
    pub openai_base_url: Option<String>,
    pub openai_api_key: Option<String>,
    pub clear_openai_api_key: Option<bool>,
    pub openai_model: Option<String>,
    pub openai_supports_tools: Option<bool>,
    pub openai_supports_vision: Option<bool>,
    pub anthropic_base_url: Option<String>,
    pub anthropic_api_key: Option<String>,
    pub clear_anthropic_api_key: Option<bool>,
    pub anthropic_model: Option<String>,
    pub anthropic_supports_vision: Option<bool>,
    pub grounder_base_url: Option<String>,
    pub grounder_api_key: Option<String>,
    pub clear_grounder_api_key: Option<bool>,
    pub grounder_model: Option<String>,
    pub voice: Option<String>,
    pub voice_style: Option<String>,
    pub ethereal_voice_effect: Option<bool>,
    pub screen_vision_fps_ms: Option<u32>,
    pub sfx_enabled: Option<bool>,
    pub confirm_sensitive_actions: Option<bool>,
    pub thinking_level: Option<String>,
    pub auto_launch: Option<bool>,
    pub start_hidden: Option<bool>,
    pub wake_word_enabled: Option<bool>,
    pub wake_phrases: Option<Vec<String>>,
    pub ready_greeting: Option<String>,
    pub auto_greet_on_awaken: Option<bool>,
    pub auto_sleep_seconds: Option<u32>,
}

pub fn tianji_data_dir() -> PathBuf {
    if let Some(appdata) = dirs::config_dir() {
        return appdata.join("TianJi");
    }
    PathBuf::from(".").join("TianJi")
}

pub fn config_path() -> PathBuf {
    tianji_data_dir().join("config.json")
}

pub fn mask_secret(secret: &str) -> String {
    let s = secret.trim();
    if s.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= 8 {
        return "••••••••".to_string();
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}••••{tail}")
}

impl StoredConfig {
    pub fn effective_gemini_key(&self) -> String {
        let trimmed = self.api_key.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
        std::env::var("GEMINI_API_KEY").unwrap_or_default().trim().to_string()
    }

    pub fn effective_openai_key(&self) -> String {
        let trimmed = self.openai_api_key.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
        std::env::var("OPENAI_API_KEY").unwrap_or_default().trim().to_string()
    }

    pub fn effective_anthropic_key(&self) -> String {
        let trimmed = self.anthropic_api_key.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
        std::env::var("ANTHROPIC_API_KEY").unwrap_or_default().trim().to_string()
    }

    pub fn effective_grounder_key(&self) -> String {
        let trimmed = self.grounder_api_key.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
        std::env::var("GROUNDER_API_KEY").unwrap_or_default().trim().to_string()
    }

    pub fn to_public(&self) -> TianjiConfig {
        let g_key = self.effective_gemini_key();
        let o_key = self.effective_openai_key();
        let a_key = self.effective_anthropic_key();
        let gr_key = self.effective_grounder_key();
        TianjiConfig {
            llm_provider: self.llm_provider.clone(),
            local_model: self.local_model.clone(),
            local_supports_tools: self.local_supports_tools,
            local_supports_vision: self.local_supports_vision,
            skydive_mode: self.skydive_mode.clone(),
            local_vision_model: self.local_vision_model.clone(),
            stt_model: self.stt_model.clone(),
            mic_device_id: self.mic_device_id.clone(),
            neural_audio_filter: self.neural_audio_filter,
            avatar_mode: self.avatar_mode.clone(),
            has_api_key: !g_key.is_empty(),
            masked_api_key: mask_secret(&g_key),
            gemini_model: if self.gemini_model.trim().is_empty() {
                DEFAULT_GEMINI_MODEL.to_string()
            } else {
                self.gemini_model.clone()
            },
            openai_base_url: self.openai_base_url.clone(),
            has_openai_api_key: !o_key.is_empty(),
            masked_openai_api_key: mask_secret(&o_key),
            openai_model: self.openai_model.clone(),
            openai_supports_tools: self.openai_supports_tools,
            openai_supports_vision: self.openai_supports_vision,
            anthropic_base_url: if self.anthropic_base_url.trim().is_empty() {
                DEFAULT_ANTHROPIC_BASE_URL.to_string()
            } else {
                self.anthropic_base_url.clone()
            },
            has_anthropic_api_key: !a_key.is_empty(),
            masked_anthropic_api_key: mask_secret(&a_key),
            anthropic_model: if self.anthropic_model.trim().is_empty() {
                DEFAULT_ANTHROPIC_MODEL.to_string()
            } else {
                self.anthropic_model.clone()
            },
            anthropic_supports_vision: self.anthropic_supports_vision,
            grounder_base_url: self.grounder_base_url.clone(),
            has_grounder_api_key: !gr_key.is_empty(),
            masked_grounder_api_key: mask_secret(&gr_key),
            grounder_model: self.grounder_model.clone(),
            voice: sanitize_female_voice(&self.voice),
            voice_style: self.voice_style.clone(),
            ethereal_voice_effect: self.ethereal_voice_effect,
            screen_vision_fps_ms: self.screen_vision_fps_ms.clamp(800, 5000),
            sfx_enabled: self.sfx_enabled,
            confirm_sensitive_actions: self.confirm_sensitive_actions,
            thinking_level: self.thinking_level.clone(),
            auto_launch: self.auto_launch,
            start_hidden: self.start_hidden,
            wake_word_enabled: self.wake_word_enabled,
            wake_phrases: if self.wake_phrases.is_empty() {
                default_wake_phrases()
            } else {
                self.wake_phrases.clone()
            },
            ready_greeting: if self.ready_greeting.trim().is_empty() {
                DEFAULT_READY_GREETING.to_string()
            } else {
                self.ready_greeting.clone()
            },
            auto_greet_on_awaken: self.auto_greet_on_awaken,
            auto_sleep_seconds: self.auto_sleep_seconds.min(600),
        }
    }

    pub fn apply_update(&mut self, u: TianjiConfigUpdate) {
        if let Some(v) = u.llm_provider {
            if matches!(v.as_str(), "local_pc" | "gemini" | "openai_compatible" | "anthropic") {
                self.llm_provider = v;
            }
        }
        if let Some(v) = u.local_model {
            if !v.trim().is_empty() {
                self.local_model = v.trim().to_string();
            }
        }
        if let Some(v) = u.local_supports_tools {
            self.local_supports_tools = v;
        }
        if let Some(v) = u.local_supports_vision {
            self.local_supports_vision = v;
        }
        if let Some(v) = u.skydive_mode {
            if matches!(v.as_str(), "auto" | "gemini_vision" | "local_vision" | "off") {
                self.skydive_mode = v;
            }
        }
        if let Some(v) = u.local_vision_model {
            if !v.trim().is_empty() {
                self.local_vision_model = v.trim().to_string();
            }
        }
        if let Some(v) = u.stt_model {
            if matches!(
                v.as_str(),
                "auto"
                    | "tinyasr_vi"
                    | "zipformer_vi"
                    | "fast_small"
                    | "accurate_turbo"
                    | "phowhisper"
                    | "gemini_flash"
            ) {
                self.stt_model = v;
            }
        }
        if let Some(v) = u.mic_device_id {
            self.mic_device_id = v.trim().to_string();
        }
        if let Some(v) = u.neural_audio_filter {
            self.neural_audio_filter = v;
        }
        if let Some(v) = u.avatar_mode {
            if matches!(v.as_str(), "maiden_25d" | "vrm_3d" | "orb_3d") {
                self.avatar_mode = v;
            }
        }
        if u.clear_api_key.unwrap_or(false) {
            self.api_key.clear();
        } else if let Some(k) = u.api_key {
            let trimmed = k.trim();
            if !trimmed.is_empty() && !trimmed.contains("••••") {
                self.api_key = trimmed.to_string();
            }
        }
        if let Some(v) = u.gemini_model {
            if !v.trim().is_empty() {
                self.gemini_model = v.trim().to_string();
            }
        }
        if let Some(v) = u.openai_base_url {
            if !v.trim().is_empty() {
                self.openai_base_url = v.trim().to_string();
            }
        }
        if u.clear_openai_api_key.unwrap_or(false) {
            self.openai_api_key.clear();
        } else if let Some(k) = u.openai_api_key {
            let trimmed = k.trim();
            if !trimmed.is_empty() && !trimmed.contains("••••") {
                self.openai_api_key = trimmed.to_string();
            }
        }
        if let Some(v) = u.openai_model {
            if !v.trim().is_empty() {
                self.openai_model = v.trim().to_string();
            }
        }
        if let Some(v) = u.openai_supports_tools {
            self.openai_supports_tools = v;
        }
        if let Some(v) = u.openai_supports_vision {
            self.openai_supports_vision = v;
        }
        if let Some(v) = u.anthropic_base_url {
            if !v.trim().is_empty() {
                self.anthropic_base_url = v.trim().to_string();
            }
        }
        if u.clear_anthropic_api_key.unwrap_or(false) {
            self.anthropic_api_key.clear();
        } else if let Some(k) = u.anthropic_api_key {
            let trimmed = k.trim();
            if !trimmed.is_empty() && !trimmed.contains("••••") {
                self.anthropic_api_key = trimmed.to_string();
            }
        }
        if let Some(v) = u.anthropic_model {
            if !v.trim().is_empty() {
                self.anthropic_model = v.trim().to_string();
            }
        }
        if let Some(v) = u.anthropic_supports_vision {
            self.anthropic_supports_vision = v;
        }
        if let Some(v) = u.grounder_base_url {
            self.grounder_base_url = v.trim().to_string();
        }
        if u.clear_grounder_api_key.unwrap_or(false) {
            self.grounder_api_key.clear();
        } else if let Some(k) = u.grounder_api_key {
            let trimmed = k.trim();
            if !trimmed.is_empty() && !trimmed.contains("••••") {
                self.grounder_api_key = trimmed.to_string();
            }
        }
        if let Some(v) = u.grounder_model {
            self.grounder_model = v.trim().to_string();
        }
        if let Some(v) = u.voice {
            self.voice = sanitize_female_voice(&v);
        }
        if let Some(v) = u.voice_style {
            if matches!(v.as_str(), "guofeng_vi" | "guofeng_bilingual" | "guofeng_zh") {
                self.voice_style = v;
            }
        }
        if let Some(v) = u.ethereal_voice_effect {
            self.ethereal_voice_effect = v;
        }
        if let Some(v) = u.screen_vision_fps_ms {
            self.screen_vision_fps_ms = v.clamp(800, 5000);
        }
        if let Some(v) = u.sfx_enabled {
            self.sfx_enabled = v;
        }
        if let Some(v) = u.confirm_sensitive_actions {
            self.confirm_sensitive_actions = v;
        }
        if let Some(v) = u.thinking_level {
            if matches!(v.as_str(), "minimal" | "low" | "medium") {
                self.thinking_level = v;
            }
        }
        if let Some(v) = u.auto_launch {
            self.auto_launch = v;
        }
        if let Some(v) = u.start_hidden {
            self.start_hidden = v;
        }
        if let Some(v) = u.wake_word_enabled {
            self.wake_word_enabled = v;
        }
        if let Some(list) = u.wake_phrases {
            let cleaned: Vec<String> = list
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .take(12)
                .collect();
            self.wake_phrases = if cleaned.is_empty() {
                default_wake_phrases()
            } else {
                cleaned
            };
        }
        if let Some(v) = u.ready_greeting {
            if !v.trim().is_empty() {
                self.ready_greeting = v.trim().to_string();
            }
        }
        if let Some(v) = u.auto_greet_on_awaken {
            self.auto_greet_on_awaken = v;
        }
        if let Some(v) = u.auto_sleep_seconds {
            self.auto_sleep_seconds = v.min(600);
        }
    }
}

pub fn load_config() -> StoredConfig {
    let path = config_path();
    let Ok(raw) = fs::read_to_string(&path) else {
        return StoredConfig::default();
    };
    let mut cfg: StoredConfig = serde_json::from_str(&raw).unwrap_or_default();
    let had_plaintext = [!cfg.api_key.trim().is_empty() && !cfg.api_key.trim().starts_with(DPAPI_PREFIX),
        !cfg.openai_api_key.trim().is_empty() && !cfg.openai_api_key.trim().starts_with(DPAPI_PREFIX),
        !cfg.anthropic_api_key.trim().is_empty() && !cfg.anthropic_api_key.trim().starts_with(DPAPI_PREFIX),
        !cfg.grounder_api_key.trim().is_empty() && !cfg.grounder_api_key.trim().starts_with(DPAPI_PREFIX)]
        .into_iter()
        .any(|b| b);

    cfg.api_key = decrypt_secret(&cfg.api_key);
    cfg.openai_api_key = decrypt_secret(&cfg.openai_api_key);
    cfg.anthropic_api_key = decrypt_secret(&cfg.anthropic_api_key);
    cfg.grounder_api_key = decrypt_secret(&cfg.grounder_api_key);
    cfg.voice = sanitize_female_voice(&cfg.voice);
    if cfg.gemini_model.trim().eq_ignore_ascii_case("gemini-3.5-flash") {
        cfg.gemini_model = DEFAULT_GEMINI_MODEL.to_string();
    }
    if cfg.wake_phrases.is_empty() {
        cfg.wake_phrases = default_wake_phrases();
    }
    if had_plaintext {
        let _ = save_config(&cfg);
    }
    cfg
}

pub fn save_config(cfg: &StoredConfig) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Cannot create config dir: {e}"))?;
    }
    let mut sealed = cfg.clone();
    sealed.api_key = encrypt_secret(&cfg.api_key)?;
    sealed.openai_api_key = encrypt_secret(&cfg.openai_api_key)?;
    sealed.anthropic_api_key = encrypt_secret(&cfg.anthropic_api_key)?;
    sealed.grounder_api_key = encrypt_secret(&cfg.grounder_api_key)?;
    let json = serde_json::to_string_pretty(&sealed)
        .map_err(|e| format!("Failed to serialize config: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("Failed to write config: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mask_secret_and_female_voice_allowlist() {
        assert_eq!(mask_secret(""), "");
        assert_eq!(mask_secret("short"), "••••••••");
        assert_eq!(mask_secret("AIzaSy1234567890abcd"), "AIza••••abcd");
        assert_eq!(sanitize_female_voice("zh-CN-YunxiNeural"), DEFAULT_VOICE);
        assert_eq!(
            sanitize_female_voice("zh-CN-XiaoxiaoMultilingualNeural"),
            DEFAULT_VOICE
        );
        assert_eq!(sanitize_female_voice("Leda"), "Leda");
    }

    #[test]
    fn test_dpapi_secret_roundtrip_and_legacy_plaintext() {
        assert_eq!(encrypt_secret("").unwrap(), "");
        assert_eq!(decrypt_secret(""), "");
        assert_eq!(decrypt_secret("legacy-plain-key"), "legacy-plain-key");

        let enc = encrypt_secret("AIzaSyTestSecretKey12345").unwrap();
        #[cfg(windows)]
        assert!(enc.starts_with(DPAPI_PREFIX));
        assert_eq!(decrypt_secret(&enc), "AIzaSyTestSecretKey12345");
    }
}
