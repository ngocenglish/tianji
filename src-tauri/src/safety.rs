use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::oneshot;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CommandTier {
    Safe,
    Confirm,
    Blocked,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SafetyStatus {
    pub killed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmationRequest {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub action_summary: String,
}

#[derive(Debug, Clone)]
pub struct PendingVoiceAction {
    pub tool_name: String,
    pub args: serde_json::Value,
    pub summary_vi: String,
    pub question_vi: String,
    pub question_zh: String,
    pub created_at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceConfirmDecision {
    Approve,
    Deny,
    Unrelated,
}

/// Diacritic-aware classifier for hands-free Vietnamese/English voice confirmations.
/// Distinguishes "đúng" (Approve) from "dừng"/"đừng" (Deny) before normalized matching.
pub fn classify_voice_confirmation(raw: &str) -> VoiceConfirmDecision {
    let lower = raw
        .trim()
        .to_lowercase()
        .trim_matches(|c: char| matches!(c, ',' | '.' | '!' | '?' | ':' | ';' | '"' | '\''))
        .trim()
        .to_string();
    if lower.is_empty() {
        return VoiceConfirmDecision::Unrelated;
    }
    let tokens: Vec<&str> = lower
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| !w.is_empty())
        .collect();
    if tokens.is_empty() || tokens.len() > 8 {
        return VoiceConfirmDecision::Unrelated;
    }
    let joined = tokens.join(" ");

    const DENY_DIACRITIC_EXACT_OR_PHRASES: &[&str] = &[
        "không",
        "hủy",
        "huỷ",
        "hủy bỏ",
        "huỷ bỏ",
        "thôi",
        "dừng",
        "dừng lại",
        "đừng",
        "bỏ đi",
        "không cần nữa",
        "không tắt nữa",
        "không làm",
        "no",
        "cancel",
        "stop",
        "abort",
        "never mind",
    ];
    for p in DENY_DIACRITIC_EXACT_OR_PHRASES {
        if joined == *p || tokens.contains(p) || joined.starts_with(&format!("{p} ")) {
            return VoiceConfirmDecision::Deny;
        }
    }

    let norm = crate::db::normalize_vn(&lower);
    let norm_tokens: Vec<&str> = norm.split_whitespace().collect();
    const DENY_NORM: &[&str] = &[
        "khong", "huy", "huy bo", "thoi", "bo di", "dung lai", "dung tat", "dung lam",
        "khong can nua",
    ];
    for p in DENY_NORM {
        if norm == *p || norm_tokens.contains(p) || norm.starts_with(&format!("{p} ")) {
            return VoiceConfirmDecision::Deny;
        }
    }

    const APPROVE_DIACRITIC: &[&str] = &[
        "đúng",
        "đúng rồi",
        "có",
        "chắc",
        "chắc chắn",
        "xác nhận",
        "đồng ý",
        "ừ",
        "ừm",
        "vâng",
        "dạ",
        "được",
        "làm đi",
        "chạy đi",
        "tắt đi",
        "thực hiện",
        "ok",
        "oke",
        "okay",
        "yes",
        "confirm",
        "sure",
        "yeah",
        "yep",
    ];
    for p in APPROVE_DIACRITIC {
        if joined == *p || tokens.contains(p) {
            return VoiceConfirmDecision::Approve;
        }
    }

    const APPROVE_NORM: &[&str] = &[
        "co",
        "chac",
        "chac chan",
        "xac nhan",
        "dong y",
        "duoc",
        "vang",
        "thuc hien",
        "lam di",
        "chay di",
        "tat di",
        "khoi dong di",
        "dung roi",
        "u",
        "um",
    ];
    for p in APPROVE_NORM {
        if norm == *p || norm_tokens.contains(p) {
            return VoiceConfirmDecision::Approve;
        }
    }

    VoiceConfirmDecision::Unrelated
}

static BLOCKED_PATTERNS: Lazy<Vec<Regex>> = Lazy::new(|| {
    [
        r"(?i)\bformat(\.com|\.exe)?\s+[a-z]:",
        r"(?i)\bdiskpart\b",
        r"(?i)\bbcdedit\b",
        r"(?i)\breg\s+delete\b",
        r"(?i)\bstop-computer\b",
        r"(?i)\brestart-computer\b",
        r"(?i)\bshutdown(\.exe)?\s+/[srp]",
        r#"(?i)\bremove-item\b[\s\S]*(-recurse|-r\b)[\s\S]*([a-z]:\\($|\s|["'])|\\windows\\|\\system32\\)"#,
        r"(?i)\brm\s+-rf\s+(/|[a-z]:\\)",
        r"(?i)\bdel\s+/[fsq]+[\s\S]*([a-z]:\\windows|\\system32)",
        r"(?i)\bcmdkey\b",
        r"(?i)\bmimikatz\b",
        r"(?i)\bnetsh\s+advfirewall\s+set\b",
        r"(?i)\bcipher\s+/w",
        r"(?i)\.ssh(\\|/|$)",
        r"(?i)appdata\\local\\google\\chrome\\user data.*login data",
        r"(?i)appdata\\local\\microsoft\\edge\\user data.*login data",
    ]
    .iter()
    .filter_map(|p| Regex::new(p).ok())
    .collect()
});

static DISALLOWED_SAFE_TOKENS: Lazy<Vec<Regex>> = Lazy::new(|| {
    [
        r"[;|>&`]",
        r"\$\(",
        r"(?i)\bremove-",
        r"(?i)\bset-",
        r"(?i)\bstop-",
        r"(?i)\bnew-",
        r"(?i)\bstart-",
        r"(?i)\binvoke-",
        r"(?i)\biex\b",
        r"(?i)\bdel\b",
        r"(?i)\berase\b",
        r"(?i)\brm\b",
        r"(?i)\brmdir\b",
        r"(?i)\bmove-",
        r"(?i)\bcopy-",
        r"(?i)\brename-",
        r"(?i)\bclear-",
        r"(?i)\badd-",
        r"(?i)\breg\s+",
        r"(?i)\bcurl\b",
        r"(?i)\bwget\b",
    ]
    .iter()
    .filter_map(|p| Regex::new(p).ok())
    .collect()
});

static SAFE_PREFIXES: Lazy<Vec<Regex>> = Lazy::new(|| {
    [
        r"(?i)^get-date(\s+.*)?$",
        r"(?i)^get-process(\s+.*)?$",
        r"(?i)^get-childitem(\s+.*)?$",
        r"(?i)^get-location(\s+.*)?$",
        r"(?i)^get-computerinfo(\s+.*)?$",
        r"(?i)^get-volume(\s+.*)?$",
        r"(?i)^get-netipaddress(\s+.*)?$",
        r"(?i)^get-clipboard(\s+.*)?$",
        r"(?i)^whoami(\s+.*)?$",
        r"(?i)^hostname$",
        r"(?i)^ipconfig(\s+/all)?$",
        r"(?i)^systeminfo$",
        r"(?i)^dir(\s+.*)?$",
        r"(?i)^ls(\s+.*)?$",
        r"(?i)^pwd$",
    ]
    .iter()
    .filter_map(|p| Regex::new(p).ok())
    .collect()
});

pub fn classify_command(command: &str) -> CommandTier {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return CommandTier::Blocked;
    }
    for rx in BLOCKED_PATTERNS.iter() {
        if rx.is_match(trimmed) {
            return CommandTier::Blocked;
        }
    }
    let has_unsafe = DISALLOWED_SAFE_TOKENS.iter().any(|rx| rx.is_match(trimmed));
    if !has_unsafe && SAFE_PREFIXES.iter().any(|rx| rx.is_match(trimmed)) {
        return CommandTier::Safe;
    }
    CommandTier::Confirm
}

struct InnerSafety {
    killed: bool,
    reason: Option<String>,
    last_cursor: Option<(i32, i32, Instant)>,
}

pub struct SafetyController {
    inner: Mutex<InnerSafety>,
    pending_confirms: Mutex<HashMap<String, oneshot::Sender<bool>>>,
    pending_voice_action: Mutex<Option<PendingVoiceAction>>,
    acting_count: AtomicUsize,
    last_acted_at: Mutex<Option<Instant>>,
}

pub struct ActingGuard<'a> {
    ctrl: &'a SafetyController,
}

impl<'a> Drop for ActingGuard<'a> {
    fn drop(&mut self) {
        self.ctrl.acting_count.fetch_sub(1, Ordering::SeqCst);
        if let Ok(mut g) = self.ctrl.last_acted_at.lock() {
            *g = Some(Instant::now());
        }
    }
}

impl Default for SafetyController {
    fn default() -> Self {
        Self::new()
    }
}

impl SafetyController {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(InnerSafety {
                killed: false,
                reason: None,
                last_cursor: None,
            }),
            pending_confirms: Mutex::new(HashMap::new()),
            pending_voice_action: Mutex::new(None),
            acting_count: AtomicUsize::new(0),
            last_acted_at: Mutex::new(None),
        }
    }

    pub fn begin_acting(&self) -> ActingGuard<'_> {
        self.acting_count.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut g) = self.last_acted_at.lock() {
            *g = Some(Instant::now());
        }
        ActingGuard { ctrl: self }
    }

    pub fn is_recently_acting(&self) -> bool {
        if self.acting_count.load(Ordering::SeqCst) > 0 {
            return true;
        }
        self.last_acted_at
            .lock()
            .ok()
            .and_then(|g| g.map(|t| t.elapsed() <= Duration::from_secs(3)))
            .unwrap_or(false)
    }

    pub fn is_killed(&self) -> bool {
        self.inner.lock().map(|g| g.killed).unwrap_or(false)
    }

    pub fn status(&self) -> SafetyStatus {
        self.inner
            .lock()
            .map(|g| SafetyStatus {
                killed: g.killed,
                reason: g.reason.clone(),
            })
            .unwrap_or(SafetyStatus {
                killed: false,
                reason: None,
            })
    }

    pub fn trip(&self, reason: &str) -> SafetyStatus {
        if let Ok(mut g) = self.inner.lock() {
            g.killed = true;
            g.reason = Some(reason.to_string());
            g.last_cursor = None;
        }
        // Deny all pending confirmations
        if let Ok(mut map) = self.pending_confirms.lock() {
            for (_, tx) in map.drain() {
                let _ = tx.send(false);
            }
        }
        self.clear_pending_voice_action();
        self.status()
    }

    pub fn reset(&self) -> SafetyStatus {
        if let Ok(mut g) = self.inner.lock() {
            g.killed = false;
            g.reason = None;
            g.last_cursor = None;
        }
        self.clear_pending_voice_action();
        self.status()
    }

    pub fn set_pending_voice_action(&self, action: PendingVoiceAction) {
        if let Ok(mut g) = self.pending_voice_action.lock() {
            *g = Some(action);
        }
    }

    pub fn clear_pending_voice_action(&self) {
        if let Ok(mut g) = self.pending_voice_action.lock() {
            *g = None;
        }
    }

    pub fn take_pending_voice_action(&self) -> Option<PendingVoiceAction> {
        if let Ok(mut g) = self.pending_voice_action.lock() {
            if let Some(p) = g.take() {
                if p.created_at.elapsed() <= Duration::from_secs(60) {
                    return Some(p);
                }
            }
        }
        None
    }

    pub fn peek_pending_voice_action(&self) -> Option<PendingVoiceAction> {
        if let Ok(mut g) = self.pending_voice_action.lock() {
            if let Some(ref p) = *g {
                if p.created_at.elapsed() <= Duration::from_secs(60) {
                    return Some(p.clone());
                }
            }
            *g = None;
        }
        None
    }

    pub fn assert_active(&self) -> Result<(), String> {
        let st = self.status();
        if st.killed {
            return Err(format!(
                "Linh trận đang bị phong ấn ({}). Hãy gỡ phong ấn để tiếp tục.",
                st.reason.unwrap_or_else(|| "khẩn cấp".into())
            ));
        }
        Ok(())
    }

    pub fn record_cursor(&self, x: i32, y: i32) {
        if let Ok(mut g) = self.inner.lock() {
            g.last_cursor = Some((x, y, Instant::now()));
        }
    }

    pub fn check_hijack(&self, cur_x: i32, cur_y: i32) -> bool {
        let should_trip = if let Ok(g) = self.inner.lock() {
            if let Some((lx, ly, at)) = g.last_cursor {
                if at.elapsed() <= Duration::from_millis(2500) {
                    let dist = (((cur_x - lx) as f64).powi(2) + ((cur_y - ly) as f64).powi(2)).sqrt();
                    dist > 110.0
                } else {
                    false
                }
            } else {
                false
            }
        } else {
            false
        };
        if should_trip {
            self.trip("Chủ nhân đã giành lại quyền điều khiển chuột");
            return true;
        }
        false
    }

    pub fn create_confirm_request(
        &self,
        title: &str,
        detail: &str,
        action_summary: &str,
    ) -> (ConfirmationRequest, oneshot::Receiver<bool>) {
        let id = Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel();
        if let Ok(mut map) = self.pending_confirms.lock() {
            map.insert(id.clone(), tx);
        }
        let req = ConfirmationRequest {
            id,
            title: title.to_string(),
            detail: detail.to_string(),
            action_summary: action_summary.to_string(),
        };
        (req, rx)
    }

    pub fn resolve_confirm(&self, id: &str, approved: bool) {
        if let Ok(mut map) = self.pending_confirms.lock() {
            if let Some(tx) = map.remove(id) {
                let _ = tx.send(approved);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_classify_command_tiers() {
        assert_eq!(classify_command("Get-Date"), CommandTier::Safe);
        assert_eq!(classify_command("Get-Process"), CommandTier::Safe);
        assert_eq!(classify_command("whoami"), CommandTier::Safe);
        assert_eq!(classify_command("Get-ChildItem Desktop"), CommandTier::Safe);

        assert_eq!(classify_command("Get-Process | Stop-Process -Name notepad"), CommandTier::Confirm);
        assert_eq!(classify_command("New-Item -Path test.txt"), CommandTier::Confirm);
        assert_eq!(classify_command("echo hello; Get-Date"), CommandTier::Confirm);

        assert_eq!(classify_command("format C:"), CommandTier::Blocked);
        assert_eq!(classify_command("Remove-Item -Recurse -Force C:\\"), CommandTier::Blocked);
        assert_eq!(classify_command("reg delete HKLM\\Software\\Test"), CommandTier::Blocked);
        assert_eq!(classify_command("cmdkey /list"), CommandTier::Blocked);
        assert_eq!(classify_command("   "), CommandTier::Blocked);
    }

    #[test]
    fn test_kill_switch_transitions() {
        let sc = SafetyController::new();
        assert!(!sc.is_killed());
        assert!(sc.assert_active().is_ok());
        sc.trip("test");
        assert!(sc.is_killed());
        assert!(sc.assert_active().is_err());
        sc.reset();
        assert!(!sc.is_killed());

        assert!(!sc.is_recently_acting());
        {
            let _guard = sc.begin_acting();
            assert!(sc.is_recently_acting());
        }
        assert!(sc.is_recently_acting());
    }

    #[test]
    fn test_voice_confirmation_classifier_and_pending_state() {
        for phrase in ["Có", "Chắc chắn", "Xác nhận", "Đúng rồi!", "Tắt đi", "OK", "Được"] {
            assert_eq!(
                classify_voice_confirmation(phrase),
                VoiceConfirmDecision::Approve,
                "Expected Approve for {phrase}"
            );
        }
        for phrase in ["Không", "Hủy", "Dừng lại", "Đừng tắt", "Thôi", "Không chắc", "Cancel"] {
            assert_eq!(
                classify_voice_confirmation(phrase),
                VoiceConfirmDecision::Deny,
                "Expected Deny for {phrase}"
            );
        }
        for phrase in ["Mở Chrome giúp tôi", "Mấy giờ rồi", "Tăng âm lượng"] {
            assert_eq!(
                classify_voice_confirmation(phrase),
                VoiceConfirmDecision::Unrelated,
                "Expected Unrelated for {phrase}"
            );
        }

        let sc = SafetyController::new();
        sc.set_pending_voice_action(PendingVoiceAction {
            tool_name: "system_power".into(),
            args: serde_json::json!({ "action": "shutdown" }),
            summary_vi: "Tắt máy".into(),
            question_vi: "Chủ nhân có chắc chắn muốn tắt máy không?".into(),
            question_zh: "主人确定要关机吗？".into(),
            created_at: Instant::now(),
        });
        assert!(sc.peek_pending_voice_action().is_some());
        let taken = sc.take_pending_voice_action();
        assert!(taken.is_some());
        assert!(sc.peek_pending_voice_action().is_none());
    }
}
