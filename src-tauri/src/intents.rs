use crate::config::StoredConfig;
use crate::db::normalize_vn;
use crate::llm::TextCommandFallbackResult;
use crate::tools::{execute_tool, ToolContext};
use chrono::{Datelike, Local};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::json;
use std::sync::Arc;
use tauri::AppHandle;

static VOLUME_PCT_RX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\b(?:dat\s+)?am\s+luong\s+(?:len\s+|xuong\s+|o\s+|la\s+)?(\d{1,3})\b").unwrap());
static POWER_HOURS_RX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\b(\d+)\s*(?:gio|tieng|h|hour|hours)\b").unwrap());
static POWER_MINS_RX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\b(\d+)\s*(?:phut|p|min|mins|minute|minutes)\b").unwrap());
static POWER_SECS_RX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\b(\d+)\s*(?:giay|s|sec|secs|second|seconds)\b").unwrap());

fn parse_power_delay_seconds(norm: &str) -> Option<u32> {
    let mut total: u64 = 0;
    let mut matched = false;
    if let Some(c) = POWER_HOURS_RX.captures(norm) {
        if let Ok(n) = c[1].parse::<u64>() {
            total = total.saturating_add(n.saturating_mul(3600));
            matched = true;
        }
    }
    if let Some(c) = POWER_MINS_RX.captures(norm) {
        if let Ok(n) = c[1].parse::<u64>() {
            total = total.saturating_add(n.saturating_mul(60));
            matched = true;
        }
    }
    if let Some(c) = POWER_SECS_RX.captures(norm) {
        if let Ok(n) = c[1].parse::<u64>() {
            total = total.saturating_add(n);
            matched = true;
        }
    }
    if matched {
        Some(total.min(86_400) as u32)
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FastIntent {
    TellTime,
    SetVolume {
        action: String,
        steps: u32,
        level: Option<u32>,
    },
    MediaControl {
        action: String,
    },
    BrowserTab {
        action: String,
        target: String,
    },
    PlayYoutube {
        query: String,
    },
    OpenApp {
        app_name: String,
    },
    OpenUrl {
        url: String,
        label: String,
    },
    WindowControl {
        action: String,
        target: String,
    },
    KeyboardShortcut {
        keys: String,
        label_vi: String,
        label_zh: String,
    },
    MouseScroll {
        delta: i32,
    },
    SystemPower {
        action: String,
        delay_seconds: Option<u32>,
    },
    SystemInfo,
    ShowDesktop,
}

fn map_known_app(norm: &str) -> Option<&'static str> {
    match norm.trim() {
        "chrome" | "google chrome" | "trinh duyet" => Some("Chrome"),
        "edge" | "microsoft edge" => Some("Edge"),
        "notepad" | "ghi chu" => Some("Notepad"),
        "vscode" | "vs code" | "code" | "visual studio code" => Some("VS Code"),
        "cursor" => Some("Cursor"),
        "terminal" | "windows terminal" | "wt" => Some("Terminal"),
        "powershell" => Some("PowerShell"),
        "cmd" | "command prompt" => Some("CMD"),
        "calc" | "calculator" | "may tinh" => Some("Calculator"),
        "explorer" | "file explorer" | "my computer" | "thu muc" => Some("Explorer"),
        "downloads" | "tai xuong" | "thu muc tai xuong" => Some("Downloads"),
        "desktop" => Some("Desktop"),
        "documents" | "tai lieu" | "thu muc tai lieu" => Some("Documents"),
        "settings" | "cai dat" => Some("Settings"),
        "control panel" | "bang dieu khien" => Some("Control Panel"),
        "snipping tool" | "cong cu chup man hinh" => Some("Snipping Tool"),
        "spotify" => Some("Spotify"),
        "discord" => Some("Discord"),
        "zalo" => Some("Zalo"),
        "telegram" => Some("Telegram"),
        "messenger" => Some("Messenger"),
        "teams" | "microsoft teams" => Some("Teams"),
        "notion" => Some("Notion"),
        "obsidian" => Some("Obsidian"),
        "capcut" => Some("CapCut"),
        "steam" => Some("Steam"),
        "photoshop" => Some("Photoshop"),
        "word" => Some("Word"),
        "excel" => Some("Excel"),
        "powerpoint" => Some("PowerPoint"),
        "outlook" => Some("Outlook"),
        "paint" => Some("Paint"),
        "task manager" | "taskmgr" => Some("Task Manager"),
        "lien minh" | "lien minh huyen thoai" | "lol" | "league of legends" => {
            Some("League of Legends")
        }
        _ => None,
    }
}

/// Extract the original-cased tail after a Vietnamese/English prefix matched on normalized words.
fn strip_normalized_prefix(raw: &str, normalized_prefixes: &[&str]) -> Option<String> {
    let orig_words: Vec<&str> = raw.split_whitespace().collect();
    if orig_words.is_empty() {
        return None;
    }
    let norm_words: Vec<String> = orig_words.iter().map(|w| normalize_vn(w)).collect();
    for pref in normalized_prefixes {
        let p_words: Vec<&str> = pref.split_whitespace().collect();
        if p_words.is_empty() || norm_words.len() < p_words.len() {
            continue;
        }
        if p_words
            .iter()
            .enumerate()
            .all(|(i, pw)| norm_words[i] == *pw)
        {
            let tail = orig_words[p_words.len()..]
                .join(" ")
                .trim_matches(|c: char| matches!(c, ',' | '.' | ':' | ';' | '!' | '?' | '"' | '\''))
                .trim()
                .to_string();
            return Some(tail);
        }
    }
    None
}

/// Tier-1 On-Device Deterministic Intent Router (Siri App Intents / Google On-Device NLU style).
/// Resolves common single-action OS, media, browser tab, clock, and app commands in <1ms with 0 LLM tokens.
pub fn parse_fast_intent(raw_text: &str) -> Option<FastIntent> {
    let trimmed = raw_text.trim();
    if trimmed.is_empty() || trimmed.matches('-').count() >= 2 {
        return None;
    }
    let norm = normalize_vn(trimmed);
    if norm.is_empty() {
        return None;
    }

    // Strict safety rule: multi-clause / generative requests ALWAYS escalate to Tier-2 LLM
    const ESCALATE_MARKERS: &[&str] = &[
        " roi ",
        " sau do ",
        " va mo ",
        " va tat ",
        " viet code",
        " tao file",
        " doc file",
        " xoa file",
        " sua file",
        " tom tat",
        " dich ",
        " giai thich",
        " tai sao",
        " nhu the nao",
        " ke chuyen",
    ];
    let padded = format!(" {norm} ");
    if ESCALATE_MARKERS.iter().any(|m| {
        if *m == " roi " {
            padded.contains(m) && !norm.ends_with(" roi")
        } else {
            padded.contains(m)
        }
    }) {
        return None;
    }

    let word_count = norm.split_whitespace().count();

    // 1. Direct YouTube playback (preserves original Vietnamese/English song title!)
    if let Some(q) = strip_normalized_prefix(
        trimmed,
        &[
            "mo youtube bai",
            "phat youtube bai",
            "mo youtube",
            "phat youtube",
            "mo bai hat",
            "bat bai hat",
            "phat bai hat",
            "nghe bai hat",
            "mo bai",
            "bat bai",
            "phat bai",
            "nghe bai",
            "mo nhac",
            "bat nhac",
            "phat nhac",
            "nghe nhac",
        ],
    ) {
        if q.chars().count() >= 2 {
            // Strip trailing polite filler words if any
            let cleaned = q
                .trim_end_matches(" giúp tôi")
                .trim_end_matches(" giúp mình")
                .trim_end_matches(" giùm")
                .trim_end_matches(" đi")
                .trim_end_matches(" nhé")
                .trim()
                .to_string();
            if cleaned.chars().count() >= 2 {
                return Some(FastIntent::PlayYoutube { query: cleaned });
            }
        }
    }

    // Non-YouTube fast intents stay strictly short (<= 12 words)
    if word_count > 12 {
        return None;
    }

    // 2. Local clock & date
    if matches!(
        norm.as_str(),
        "may gio" | "may gio roi" | "gio may" | "bay gio may gio" | "hom nay thu may" | "hom nay ngay may"
    ) || norm.contains("may gio roi")
        || norm.contains("hom nay ngay may")
        || norm.contains("hom nay thu may")
    {
        return Some(FastIntent::TellTime);
    }

    // 3. System Volume
    if let Some(cap) = VOLUME_PCT_RX.captures(&norm) {
        if let Ok(lvl) = cap[1].parse::<u32>() {
            if lvl <= 100 {
                return Some(FastIntent::SetVolume {
                    action: "set".into(),
                    steps: 3,
                    level: Some(lvl),
                });
            }
        }
    }
    if (norm.contains("tat tieng") || norm == "im lang" || norm == "mute")
        && !norm.contains("tab")
        && !norm.contains("video")
    {
        return Some(FastIntent::SetVolume {
            action: "mute".into(),
            steps: 3,
            level: None,
        });
    }
    if norm.contains("tang am luong")
        || norm.contains("am luong to")
        || norm == "to len"
        || norm == "mo to"
        || norm == "volume up"
    {
        return Some(FastIntent::SetVolume {
            action: "up".into(),
            steps: 4,
            level: None,
        });
    }
    if norm.contains("giam am luong")
        || norm.contains("am luong nho")
        || norm == "nho xuong"
        || norm == "van nho"
        || norm == "volume down"
    {
        return Some(FastIntent::SetVolume {
            action: "down".into(),
            steps: 4,
            level: None,
        });
    }

    // 4. Media Control (YouTube / GSMTC)
    if norm.contains("next bai")
        || norm.contains("chuyen bai")
        || norm.contains("bai tiep")
        || norm.contains("bai sau")
        || norm.contains("qua bai")
        || norm == "skip"
        || norm == "next"
        || norm == "next track"
    {
        return Some(FastIntent::MediaControl {
            action: "next_track".into(),
        });
    }
    if norm.contains("bai truoc") || norm.contains("quay lai bai") || norm == "prev" || norm == "previous" {
        return Some(FastIntent::MediaControl {
            action: "prev_track".into(),
        });
    }
    if norm == "tam dung"
        || norm.contains("tam dung nhac")
        || norm.contains("dung nhac")
        || norm == "pause"
        || norm.contains("phat tiep")
        || norm.contains("tiep tuc phat")
        || norm == "resume"
    {
        return Some(FastIntent::MediaControl {
            action: "play_pause".into(),
        });
    }
    if norm.contains("tua toi") || norm.contains("tua nhanh") {
        return Some(FastIntent::MediaControl {
            action: "seek_forward".into(),
        });
    }
    if norm.contains("tua lui") || norm.contains("tua lai") {
        return Some(FastIntent::MediaControl {
            action: "seek_backward".into(),
        });
    }
    if norm.contains("toan man hinh") || norm == "fullscreen" {
        return Some(FastIntent::MediaControl {
            action: "fullscreen".into(),
        });
    }

    // 5. Browser Tabs (100% safe — NEVER closes whole window!)
    if matches!(
        norm.as_str(),
        "dong tab nay" | "tat tab nay" | "dong tab" | "tat tab" | "close tab" | "dong tab hien tai"
    ) {
        return Some(FastIntent::BrowserTab {
            action: "close_tab".into(),
            target: String::new(),
        });
    }
    if let Some(target) = strip_normalized_prefix(trimmed, &["dong tab", "tat tab", "close tab"]) {
        let t_norm = normalize_vn(&target);
        if !t_norm.is_empty() && t_norm != "nay" && t_norm != "hien tai" {
            return Some(FastIntent::BrowserTab {
                action: "close_tab".into(),
                target,
            });
        }
    }
    if matches!(norm.as_str(), "mo tab moi" | "tab moi" | "new tab") {
        return Some(FastIntent::BrowserTab {
            action: "new_tab".into(),
            target: String::new(),
        });
    }
    if let Some(target) = strip_normalized_prefix(trimmed, &["chuyen sang tab", "chuyen tab", "mo tab"]) {
        if normalize_vn(&target) != "moi" && !target.is_empty() {
            return Some(FastIntent::BrowserTab {
                action: "switch_tab".into(),
                target,
            });
        }
    }
    if matches!(norm.as_str(), "tai lai trang" | "tai lai" | "reload" | "f5") {
        return Some(FastIntent::BrowserTab {
            action: "reload".into(),
            target: String::new(),
        });
    }
    if matches!(norm.as_str(), "tab tiep theo" | "tab sau" | "next tab") {
        return Some(FastIntent::BrowserTab {
            action: "next_tab".into(),
            target: String::new(),
        });
    }
    if matches!(norm.as_str(), "tab truoc" | "prev tab") {
        return Some(FastIntent::BrowserTab {
            action: "prev_tab".into(),
            target: String::new(),
        });
    }
    if matches!(norm.as_str(), "quay lai trang truoc" | "quay lai trang" | "lui trang" | "browser back") {
        return Some(FastIntent::BrowserTab {
            action: "back".into(),
            target: String::new(),
        });
    }
    if matches!(norm.as_str(), "tien toi trang sau" | "trang sau" | "browser forward") {
        return Some(FastIntent::BrowserTab {
            action: "forward".into(),
            target: String::new(),
        });
    }

    // 5b. Direct popular websites (only exact "mở/vào <site>")
    if let Some((url, label)) = match norm.as_str() {
        "mo google" | "vao google" => Some(("https://www.google.com", "Google")),
        "mo youtube" | "vao youtube" => Some(("https://www.youtube.com", "YouTube")),
        "mo facebook" | "vao facebook" => Some(("https://www.facebook.com", "Facebook")),
        "mo gmail" | "vao gmail" => Some(("https://mail.google.com", "Gmail")),
        "mo github" | "vao github" => Some(("https://github.com", "GitHub")),
        "mo chatgpt" | "vao chatgpt" => Some(("https://chat.openai.com", "ChatGPT")),
        _ => None,
    } {
        return Some(FastIntent::OpenUrl {
            url: url.into(),
            label: label.into(),
        });
    }

    // 5c. System Power (lock, sleep, hibernate, shutdown, restart, sign_out, cancel_shutdown)
    if norm.contains("huy tat may")
        || norm.contains("huy hen gio tat may")
        || norm.contains("huy lich tat may")
        || norm.contains("khong tat may nua")
        || norm.contains("huy khoi dong lai")
        || norm == "cancel shutdown"
    {
        return Some(FastIntent::SystemPower {
            action: "cancel_shutdown".into(),
            delay_seconds: None,
        });
    }
    if matches!(
        norm.as_str(),
        "khoa man hinh" | "khoa may" | "khoa may tinh" | "lock screen" | "lock pc" | "lock"
    ) {
        return Some(FastIntent::SystemPower {
            action: "lock".into(),
            delay_seconds: None,
        });
    }
    if matches!(
        norm.as_str(),
        "ngu dong" | "che do ngu dong" | "bat ngu dong" | "dua may ve ngu dong" | "hibernate"
    ) {
        return Some(FastIntent::SystemPower {
            action: "hibernate".into(),
            delay_seconds: None,
        });
    }
    if matches!(
        norm.as_str(),
        "cho may ngu"
            | "che do ngu"
            | "dua may ve che do ngu"
            | "tat man hinh ngu"
            | "sleep"
    ) {
        return Some(FastIntent::SystemPower {
            action: "sleep".into(),
            delay_seconds: None,
        });
    }
    if matches!(
        norm.as_str(),
        "dang xuat" | "dang xuat windows" | "dang xuat may" | "sign out" | "log off"
    ) {
        return Some(FastIntent::SystemPower {
            action: "sign_out".into(),
            delay_seconds: None,
        });
    }
    if (norm.contains("khoi dong lai") || norm.contains("restart"))
        && !norm.contains("chrome")
        && !norm.contains("edge")
        && !norm.contains("trinh duyet")
        && !norm.contains("app")
        && !norm.contains("ung dung")
    {
        return Some(FastIntent::SystemPower {
            action: "restart".into(),
            delay_seconds: parse_power_delay_seconds(&norm),
        });
    }
    if (norm.contains("tat may") || norm.contains("shutdown")) && !norm.contains("tat tieng") {
        return Some(FastIntent::SystemPower {
            action: "shutdown".into(),
            delay_seconds: parse_power_delay_seconds(&norm),
        });
    }

    // 6. Direct App / Folder Launch
    if let Some(app_tail) = strip_normalized_prefix(trimmed, &["mo ung dung", "khoi dong", "mo", "bat"]) {
        let cleaned_app = app_tail
            .trim_end_matches(" giúp tôi")
            .trim_end_matches(" giúp mình")
            .trim_end_matches(" đi")
            .trim_end_matches(" nhé");
        if let Some(canonical) = map_known_app(&normalize_vn(cleaned_app)) {
            return Some(FastIntent::OpenApp {
                app_name: canonical.to_string(),
            });
        }
    }

    // 6b. Window Management (maximize / minimize / snap / switch / close non-tab windows)
    if norm.contains("chia doi man hinh trai")
        || norm.contains("chia cua so sang trai")
        || norm == "snap left"
    {
        return Some(FastIntent::WindowControl {
            action: "snap_left".into(),
            target: String::new(),
        });
    }
    if norm.contains("chia doi man hinh phai")
        || norm.contains("chia cua so sang phai")
        || norm == "snap right"
    {
        return Some(FastIntent::WindowControl {
            action: "snap_right".into(),
            target: String::new(),
        });
    }
    if let Some(target) = strip_normalized_prefix(trimmed, &["phong to cua so", "phong to"]) {
        let t_norm = normalize_vn(&target);
        let resolved = if matches!(t_norm.as_str(), "" | "nay" | "hien tai" | "man hinh") {
            String::new()
        } else {
            target
        };
        return Some(FastIntent::WindowControl {
            action: "maximize".into(),
            target: resolved,
        });
    }
    if let Some(target) = strip_normalized_prefix(trimmed, &["thu nho cua so", "thu nho"]) {
        let t_norm = normalize_vn(&target);
        let resolved = if matches!(t_norm.as_str(), "" | "nay" | "hien tai") {
            String::new()
        } else {
            target
        };
        return Some(FastIntent::WindowControl {
            action: "minimize".into(),
            target: resolved,
        });
    }
    if let Some(target) = strip_normalized_prefix(trimmed, &["chuyen sang cua so", "chuyen sang app", "focus"]) {
        if !target.is_empty() {
            return Some(FastIntent::WindowControl {
                action: "focus".into(),
                target,
            });
        }
    } else if !norm.starts_with("chuyen sang tab") {
        if let Some(target) = strip_normalized_prefix(trimmed, &["chuyen sang"]) {
            if let Some(canonical) = map_known_app(&normalize_vn(&target)) {
                return Some(FastIntent::WindowControl {
                    action: "focus".into(),
                    target: canonical.into(),
                });
            }
        }
    }
    if let Some(target) = strip_normalized_prefix(trimmed, &["dong cua so", "tat ung dung", "dong ung dung"]) {
        let resolved = if matches!(normalize_vn(&target).as_str(), "" | "nay" | "hien tai") {
            String::new()
        } else {
            target
        };
        return Some(FastIntent::WindowControl {
            action: "close".into(),
            target: resolved,
        });
    }

    // 6c. Scroll & Common OS Shortcuts
    if matches!(norm.as_str(), "cuon xuong" | "keo xuong" | "luot xuong" | "scroll down") {
        return Some(FastIntent::MouseScroll { delta: -600 });
    }
    if matches!(norm.as_str(), "cuon len" | "keo len" | "luot len" | "scroll up") {
        return Some(FastIntent::MouseScroll { delta: 600 });
    }
    if let Some((keys, label_vi, label_zh)) = match norm.as_str() {
        "chuyen cua so" | "doi cua so" | "alt tab" => {
            Some(("alt+tab", "Đã chuyển sang cửa sổ khác.", "谨遵主命，已切换窗口。"))
        }
        "sao chep" | "copy" => Some(("ctrl+c", "Đã sao chép (Ctrl+C).", "已复制。")),
        "dan" | "paste" => Some(("ctrl+v", "Đã dán (Ctrl+V).", "已粘贴。")),
        "hoan tac" | "undo" => Some(("ctrl+z", "Đã hoàn tác (Ctrl+Z).", "已撤销。")),
        "chon tat ca" | "select all" => Some(("ctrl+a", "Đã chọn tất cả (Ctrl+A).", "已全选。")),
        "luu lai" | "luu file" => Some(("ctrl+s", "Đã lưu (Ctrl+S).", "已保存。")),
        "chup anh man hinh" | "chup man hinh" => Some((
            "win+shift+s",
            "Đã mở công cụ chụp ảnh màn hình.",
            "已开启截图工具。",
        )),
        _ => None,
    } {
        return Some(FastIntent::KeyboardShortcut {
            keys: keys.into(),
            label_vi: label_vi.into(),
            label_zh: label_zh.into(),
        });
    }

    // 7. Desktop / System Info
    if norm.contains("thu gon tat ca")
        || norm.contains("an het cua so")
        || norm.contains("ve man hinh chinh")
    {
        return Some(FastIntent::ShowDesktop);
    }
    if norm.contains("kiem tra ram")
        || norm.contains("kiem tra cpu")
        || norm.contains("thong tin he thong")
        || norm.contains("cau hinh may")
    {
        return Some(FastIntent::SystemInfo);
    }

    None
}

fn format_reply(cfg: &StoredConfig, zh: &str, vi: &str) -> (String, Option<String>) {
    match cfg.voice_style.as_str() {
        "guofeng_zh" => (zh.to_string(), Some(vi.to_string())),
        "guofeng_bilingual" => (format!("{zh} — {vi}"), Some(vi.to_string())),
        _ => (vi.to_string(), None),
    }
}

pub async fn try_execute_fast_intent(
    app: &AppHandle,
    tool_ctx: &Arc<ToolContext>,
    cfg: &StoredConfig,
    user_text: &str,
) -> Option<TextCommandFallbackResult> {
    let intent = parse_fast_intent(user_text)?;

    match intent {
        FastIntent::TellTime => {
            let now = Local::now();
            let weekday_vi = match now.weekday() {
                chrono::Weekday::Mon => "Thứ Hai",
                chrono::Weekday::Tue => "Thứ Ba",
                chrono::Weekday::Wed => "Thứ Tư",
                chrono::Weekday::Thu => "Thứ Năm",
                chrono::Weekday::Fri => "Thứ Sáu",
                chrono::Weekday::Sat => "Thứ Bảy",
                chrono::Weekday::Sun => "Chủ Nhật",
            };
            let vi = format!(
                "Bây giờ là {:02}:{:02}, {weekday_vi} ngày {:02}/{:02}/{}.",
                now.format("%H").to_string().parse::<u32>().unwrap_or(0),
                now.format("%M").to_string().parse::<u32>().unwrap_or(0),
                now.day(),
                now.month(),
                now.year()
            );
            let zh = format!(
                "禀主人，如今是{}点{}分，{}月{}日。",
                now.format("%H"),
                now.format("%M"),
                now.month(),
                now.day()
            );
            let (reply, vi_subtitle) = format_reply(cfg, &zh, &vi);
            Some(TextCommandFallbackResult {
                reply,
                vi_subtitle,
                tools_executed: vec!["local_clock".into()],
                emotion: Some("gentle".into()),
                already_spoken: false, needs_confirmation: false,
            })
        }

        FastIntent::SetVolume {
            action,
            steps,
            level,
        } => {
            let args = if let Some(l) = level {
                json!({ "action": action, "steps": steps, "level": l })
            } else {
                json!({ "action": action, "steps": steps })
            };
            let res = execute_tool(app, tool_ctx, cfg.confirm_sensitive_actions, "set_volume", &args).await;
            if !res.ok {
                return None;
            }
            let (zh, vi) = match action.as_str() {
                "up" => ("谨遵主命，已调高音量。", "Đã tăng âm lượng cho chủ nhân."),
                "down" => ("谨遵主命，已调低音量。", "Đã giảm âm lượng cho chủ nhân."),
                "mute" => ("谨遵主命，已静音。", "Đã tắt tiếng hệ thống."),
                _ => ("谨遵主命，已调好音量。", "Đã chỉnh mức âm lượng theo lệnh chủ nhân."),
            };
            let (reply, vi_subtitle) = format_reply(cfg, zh, &vi);
            Some(TextCommandFallbackResult {
                reply,
                vi_subtitle,
                tools_executed: vec!["set_volume".into()],
                emotion: Some("focused".into()),
                already_spoken: false, needs_confirmation: false,
            })
        }

        FastIntent::MediaControl { action } => {
            let args = json!({ "action": action });
            let res = execute_tool(app, tool_ctx, cfg.confirm_sensitive_actions, "media_control", &args).await;
            let data = res.data.unwrap_or(json!({}));
            let changed = data.get("changed").and_then(|v| v.as_bool()).unwrap_or(res.ok);
            let after_title = data
                .get("afterTitle")
                .or_else(|| data.pointer("/after/title"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let (zh, vi) = if !res.ok || (matches!(action.as_str(), "next_track" | "prev_track") && !changed) {
                (
                    "禀主人，未能切换曲目，请确认播放器正在运行。",
                    "Đã thử chuyển bài nhưng trình phát chưa đổi tiêu đề.",
                )
            } else if !after_title.is_empty() && matches!(action.as_str(), "next_track" | "prev_track") {
                return Some({
                    let (reply, vi_subtitle) = format_reply(
                        cfg,
                        "谨遵主命，已为切换曲目。",
                        &format!("Đã chuyển sang: {after_title}"),
                    );
                    TextCommandFallbackResult {
                        reply,
                        vi_subtitle,
                        tools_executed: vec!["media_control".into()],
                        emotion: Some("happy".into()),
                        already_spoken: false, needs_confirmation: false,
                    }
                });
            } else {
                match action.as_str() {
                    "next_track" => ("谨遵主命，已切换下一曲。", "Đã chuyển bài tiếp theo."),
                    "prev_track" => ("谨遵主命，已回到上一曲。", "Đã quay lại bài trước."),
                    "play_pause" => ("谨遵主命，已切换播放状态。", "Đã tạm dừng / phát tiếp."),
                    "seek_forward" => ("谨遵主命，已快进。", "Đã tua tới."),
                    "seek_backward" => ("谨遵主命，已后退。", "Đã tua lùi."),
                    "fullscreen" => ("谨遵主命，已切换全屏。", "Đã chuyển chế độ toàn màn hình."),
                    _ => ("谨遵主命，已执行完毕。", "Đã điều khiển trình phát."),
                }
            };
            let (reply, vi_subtitle) = format_reply(cfg, zh, &vi);
            Some(TextCommandFallbackResult {
                reply,
                vi_subtitle,
                tools_executed: vec!["media_control".into()],
                emotion: Some("focused".into()),
                already_spoken: false, needs_confirmation: false,
            })
        }

        FastIntent::BrowserTab { action, target } => {
            let args = if target.is_empty() {
                json!({ "action": action })
            } else {
                json!({ "action": action, "target": target })
            };
            let res =
                execute_tool(app, tool_ctx, cfg.confirm_sensitive_actions, "browser_tab_action", &args).await;
            let (zh, vi) = if !res.ok {
                let err = res.error.unwrap_or_else(|| "Không tìm thấy tab phù hợp.".into());
                return Some({
                    let (reply, vi_subtitle) =
                        format_reply(cfg, "禀主人，未找到对应标签页。", &err);
                    TextCommandFallbackResult {
                        reply,
                        vi_subtitle,
                        tools_executed: vec!["browser_tab_action".into()],
                        emotion: Some("curious".into()),
                        already_spoken: false, needs_confirmation: false,
                    }
                });
            } else {
                match action.as_str() {
                    "close_tab" => ("谨遵主命，已仅关闭该标签页。", "Đã đóng đúng tab (giữ nguyên cửa sổ).".to_string()),
                    "switch_tab" => ("谨遵主命，已切换标签页。", format!("Đã chuyển sang tab {target}.")),
                    "new_tab" => ("谨遵主命，已新开标签页。", "Đã mở tab mới.".to_string()),
                    "reload" => ("谨遵主命，已刷新页面。", "Đã tải lại trang.".to_string()),
                    "next_tab" => ("谨遵主命，已切至下一标签。", "Đã chuyển tab kế tiếp.".to_string()),
                    "prev_tab" => ("谨遵主命，已切至上一标签。", "Đã quay lại tab trước.".to_string()),
                    _ => ("谨遵主命，已执行完毕。", "Đã thao tác tab trình duyệt.".to_string()),
                }
            };
            let (reply, vi_subtitle) = format_reply(cfg, zh, &vi);
            Some(TextCommandFallbackResult {
                reply,
                vi_subtitle,
                tools_executed: vec!["browser_tab_action".into()],
                emotion: Some("proud".into()),
                already_spoken: false, needs_confirmation: false,
            })
        }

        FastIntent::PlayYoutube { query } => {
            let res = execute_tool(
                app,
                tool_ctx,
                cfg.confirm_sensitive_actions,
                "play_youtube",
                &json!({ "query": query, "index": 1 }),
            )
            .await;
            if !res.ok {
                return None;
            }
            let title = res
                .data
                .as_ref()
                .and_then(|d| d.get("title"))
                .and_then(|v| v.as_str())
                .unwrap_or(&query);
            let (reply, vi_subtitle) = format_reply(
                cfg,
                "谨遵主命，已为奏响此曲。",
                &format!("Đang phát trên YouTube: {title}"),
            );
            Some(TextCommandFallbackResult {
                reply,
                vi_subtitle,
                tools_executed: vec!["play_youtube".into()],
                emotion: Some("happy".into()),
                already_spoken: false, needs_confirmation: false,
            })
        }

        FastIntent::OpenApp { app_name } => {
            let res = execute_tool(
                app,
                tool_ctx,
                cfg.confirm_sensitive_actions,
                "open_application",
                &json!({ "app_name": app_name }),
            )
            .await;
            if !res.ok {
                return None;
            }
            let (reply, vi_subtitle) = format_reply(
                cfg,
                "谨遵主命，已为开启应用。",
                &format!("Đã mở {app_name}."),
            );
            Some(TextCommandFallbackResult {
                reply,
                vi_subtitle,
                tools_executed: vec!["open_application".into()],
                emotion: Some("happy".into()),
                already_spoken: false, needs_confirmation: false,
            })
        }

        FastIntent::OpenUrl { url, label } => {
            let res = execute_tool(
                app,
                tool_ctx,
                cfg.confirm_sensitive_actions,
                "browser_navigate",
                &json!({ "url": url, "new_tab": true }),
            )
            .await;
            if !res.ok {
                return None;
            }
            let (reply, vi_subtitle) = format_reply(
                cfg,
                "谨遵主命，已为您打开网页。",
                &format!("Đã mở {label}."),
            );
            Some(TextCommandFallbackResult {
                reply,
                vi_subtitle,
                tools_executed: vec!["browser_navigate".into()],
                emotion: Some("happy".into()),
                already_spoken: false, needs_confirmation: false,
            })
        }

        FastIntent::WindowControl { action, target } => {
            let args = json!({ "action": action, "target": target });
            let res = execute_tool(
                app,
                tool_ctx,
                cfg.confirm_sensitive_actions,
                "manage_window",
                &args,
            )
            .await;
            if !res.ok {
                let err = res.error.unwrap_or_else(|| "Không thao tác được cửa sổ.".into());
                let (reply, vi_subtitle) = format_reply(cfg, "禀主人，未能操作窗口。", &err);
                return Some(TextCommandFallbackResult {
                    reply,
                    vi_subtitle,
                    tools_executed: vec!["manage_window".into()],
                    emotion: Some("curious".into()),
                    already_spoken: false, needs_confirmation: false,
                });
            }
            let (zh, vi) = match action.as_str() {
                "maximize" => ("谨遵主命，已最大化窗口。", "Đã phóng to cửa sổ."),
                "minimize" => ("谨遵主命，已最小化窗口。", "Đã thu nhỏ cửa sổ."),
                "snap_left" => ("已将窗口贴靠左侧。", "Đã chia cửa sổ sang nửa trái."),
                "snap_right" => ("已将窗口贴靠右侧。", "Đã chia cửa sổ sang nửa phải."),
                "focus" => ("谨遵主命，已切换窗口。", "Đã chuyển sang cửa sổ yêu cầu."),
                "close" => ("谨遵主命，已关闭窗口。", "Đã đóng cửa sổ."),
                _ => ("谨遵主命，已执行完毕。", "Đã điều chỉnh cửa sổ."),
            };
            let (reply, vi_subtitle) = format_reply(cfg, zh, vi);
            Some(TextCommandFallbackResult {
                reply,
                vi_subtitle,
                tools_executed: vec!["manage_window".into()],
                emotion: Some("focused".into()),
                already_spoken: false, needs_confirmation: false,
            })
        }

        FastIntent::KeyboardShortcut {
            keys,
            label_vi,
            label_zh,
        } => {
            let res = execute_tool(
                app,
                tool_ctx,
                cfg.confirm_sensitive_actions,
                "keyboard_action",
                &json!({ "action": "press_keys", "keys": keys }),
            )
            .await;
            if !res.ok {
                return None;
            }
            let (reply, vi_subtitle) = format_reply(cfg, &label_zh, &label_vi);
            Some(TextCommandFallbackResult {
                reply,
                vi_subtitle,
                tools_executed: vec!["keyboard_action".into()],
                emotion: Some("focused".into()),
                already_spoken: false, needs_confirmation: false,
            })
        }

        FastIntent::MouseScroll { delta } => {
            let res = execute_tool(
                app,
                tool_ctx,
                cfg.confirm_sensitive_actions,
                "mouse_action",
                &json!({ "action": "scroll", "delta": delta }),
            )
            .await;
            if !res.ok {
                return None;
            }
            let (zh, vi) = if delta < 0 {
                ("已向下滚动。", "Đã cuộn xuống.")
            } else {
                ("已向上滚动。", "Đã cuộn lên.")
            };
            let (reply, vi_subtitle) = format_reply(cfg, zh, vi);
            Some(TextCommandFallbackResult {
                reply,
                vi_subtitle,
                tools_executed: vec!["mouse_action".into()],
                emotion: Some("focused".into()),
                already_spoken: false, needs_confirmation: false,
            })
        }

        FastIntent::SystemPower {
            action,
            delay_seconds,
        } => {
            let mut args = json!({ "action": action });
            if let Some(d) = delay_seconds {
                args["delay_seconds"] = json!(d);
            }
            let res = execute_tool(
                app,
                tool_ctx,
                cfg.confirm_sensitive_actions,
                "system_power",
                &args,
            )
            .await;
            if !res.ok {
                if res.error.as_deref() == Some("AWAITING_VOICE_CONFIRMATION") {
                    if let Some(pending) = tool_ctx.safety.peek_pending_voice_action() {
                        return Some(crate::llm::build_pending_confirm_result(
                            cfg,
                            &pending,
                            Vec::new(),
                        ));
                    }
                }
                let err = res
                    .error
                    .unwrap_or_else(|| "Không thực hiện được lệnh nguồn máy tính.".into());
                let (reply, vi_subtitle) =
                    format_reply(cfg, "禀主人，已依令取消或中止电源操作。", &err);
                return Some(TextCommandFallbackResult {
                    reply,
                    vi_subtitle,
                    tools_executed: vec!["system_power".into()],
                    emotion: Some("gentle".into()),
                    already_spoken: false, needs_confirmation: false,
                });
            }
            let msg_vi = res
                .data
                .as_ref()
                .and_then(|d| d.get("message"))
                .and_then(|v| v.as_str())
                .unwrap_or("Đã thực hiện lệnh nguồn hệ thống.")
                .to_string();
            let zh = match action.as_str() {
                "lock" => "谨遵主命，已锁屏护密。",
                "sleep" => "谨遵主命，灵机即刻小憩。",
                "hibernate" => "谨遵主命，已进入休眠。",
                "shutdown" => "谨遵主命，已依约定时关机。",
                "restart" => "谨遵主命，即将重启灵机。",
                "sign_out" => "谨遵主命，已注销当前会话。",
                "cancel_shutdown" => "谨遵主命，已取消关机计划。",
                _ => "谨遵主命，已执行完毕。",
            };
            let (reply, vi_subtitle) = format_reply(cfg, zh, &msg_vi);
            Some(TextCommandFallbackResult {
                reply,
                vi_subtitle,
                tools_executed: vec!["system_power".into()],
                emotion: Some("focused".into()),
                already_spoken: false, needs_confirmation: false,
            })
        }

        FastIntent::ShowDesktop => {
            let res = execute_tool(
                app,
                tool_ctx,
                cfg.confirm_sensitive_actions,
                "keyboard_action",
                &json!({ "action": "press_keys", "keys": "win+d" }),
            )
            .await;
            if !res.ok {
                return None;
            }
            let (reply, vi_subtitle) = format_reply(
                cfg,
                "已为主人收拢诸窗，清净桌面。",
                "Đã thu gọn tất cả cửa sổ về màn hình chính.",
            );
            Some(TextCommandFallbackResult {
                reply,
                vi_subtitle,
                tools_executed: vec!["keyboard_action".into()],
                emotion: Some("gentle".into()),
                already_spoken: false, needs_confirmation: false,
            })
        }

        FastIntent::SystemInfo => {
            let res = execute_tool(
                app,
                tool_ctx,
                cfg.confirm_sensitive_actions,
                "get_system_info",
                &json!({}),
            )
            .await;
            let d = res.data.unwrap_or(json!({}));
            let ram_free = d.get("ramFreeGb").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let ram_total = d.get("ramTotalGb").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let cpus = d.get("cpuThreads").and_then(|v| v.as_u64()).unwrap_or(0);
            let vi = format!("Máy có {cpus} luồng CPU, còn trống {ram_free:.1}/{ram_total:.1} GB RAM.");
            let (reply, vi_subtitle) = format_reply(cfg, "禀主人，灵机状况如下。", &vi);
            Some(TextCommandFallbackResult {
                reply,
                vi_subtitle,
                tools_executed: vec!["get_system_info".into()],
                emotion: Some("focused".into()),
                already_spoken: false, needs_confirmation: false,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fast_intent_routing_and_escalation() {
        assert_eq!(parse_fast_intent("Mấy giờ rồi"), Some(FastIntent::TellTime));
        assert_eq!(
            parse_fast_intent("Tăng âm lượng"),
            Some(FastIntent::SetVolume {
                action: "up".into(),
                steps: 4,
                level: None
            })
        );
        assert_eq!(
            parse_fast_intent("Đặt âm lượng 45"),
            Some(FastIntent::SetVolume {
                action: "set".into(),
                steps: 3,
                level: Some(45)
            })
        );
        assert_eq!(
            parse_fast_intent("Next bài tiếp theo"),
            Some(FastIntent::MediaControl {
                action: "next_track".into()
            })
        );
        assert_eq!(
            parse_fast_intent("Đóng tab YouTube"),
            Some(FastIntent::BrowserTab {
                action: "close_tab".into(),
                target: "YouTube".into()
            })
        );
        assert_eq!(
            parse_fast_intent("Tắt tab này"),
            Some(FastIntent::BrowserTab {
                action: "close_tab".into(),
                target: String::new()
            })
        );
        assert_eq!(
            parse_fast_intent("Mở bài Có Mình Và Ta remix"),
            Some(FastIntent::PlayYoutube {
                query: "Có Mình Và Ta remix".into()
            })
        );
        assert_eq!(
            parse_fast_intent("Mở Chrome"),
            Some(FastIntent::OpenApp {
                app_name: "Chrome".into()
            })
        );

        // Complex / conversational requests MUST escalate to Tier-2 LLM
        assert_eq!(parse_fast_intent("Tạo file báo cáo trên Desktop"), None);
        assert_eq!(parse_fast_intent("Mở Chrome rồi tìm thời tiết Hà Nội"), None);
        assert_eq!(parse_fast_intent("Hôm nay bạn thấy thế nào"), None);
        assert_eq!(parse_fast_intent("Tạm biệt"), None);
        assert_eq!(parse_fast_intent("Pa-ta-pa-ta-pă-mở"), None);
    }

    #[test]
    fn test_vietnamese_agent_eval_suite() {
        use crate::llm::prompt::{requires_tool_action, should_include_clipboard, should_use_vision};
        use crate::stt::{normalize_vn_tech_terms, sanitize_stt_text};

        // 1. TinyASR punctuated/capitalized outputs -> deterministic Tier-1 intents
        let tier1_cases = vec![
            ("Mở bài Có Mình Và Ta remix.", FastIntent::PlayYoutube { query: "Có Mình Và Ta remix".into() }),
            ("Mở nhạc Lạc Trôi giúp tôi.", FastIntent::PlayYoutube { query: "Lạc Trôi".into() }),
            ("Đóng tab YouTube.", FastIntent::BrowserTab { action: "close_tab".into(), target: "YouTube".into() }),
            ("Chuyển sang tab Google.", FastIntent::BrowserTab { action: "switch_tab".into(), target: "Google".into() }),
            ("Tăng âm lượng!", FastIntent::SetVolume { action: "up".into(), steps: 4, level: None }),
            ("Đặt âm lượng 60.", FastIntent::SetVolume { action: "set".into(), steps: 3, level: Some(60) }),
            ("Mấy giờ rồi?", FastIntent::TellTime),
            ("Hôm nay thứ mấy?", FastIntent::TellTime),
            ("Thu gọn tất cả cửa sổ.", FastIntent::ShowDesktop),
            ("Kiểm tra RAM.", FastIntent::SystemInfo),
            ("Mở Chrome.", FastIntent::OpenApp { app_name: "Chrome".into() }),
            ("Bật VS Code!", FastIntent::OpenApp { app_name: "VS Code".into() }),
            ("Mở Zalo", FastIntent::OpenApp { app_name: "Zalo".into() }),
            ("Mở thư mục tải xuống", FastIntent::OpenApp { app_name: "Downloads".into() }),
            ("Mở Google", FastIntent::OpenUrl { url: "https://www.google.com".into(), label: "Google".into() }),
            ("Phóng to cửa sổ này", FastIntent::WindowControl { action: "maximize".into(), target: String::new() }),
            ("Thu nhỏ trình duyệt", FastIntent::WindowControl { action: "minimize".into(), target: "trình duyệt".into() }),
            ("Chia đôi màn hình trái", FastIntent::WindowControl { action: "snap_left".into(), target: String::new() }),
            ("Chuyển sang VS Code", FastIntent::WindowControl { action: "focus".into(), target: "VS Code".into() }),
            ("Cuộn xuống", FastIntent::MouseScroll { delta: -600 }),
            ("Chụp ảnh màn hình", FastIntent::KeyboardShortcut {
                keys: "win+shift+s".into(),
                label_vi: "Đã mở công cụ chụp ảnh màn hình.".into(),
                label_zh: "已开启截图工具。".into(),
            }),
            ("Khóa màn hình", FastIntent::SystemPower {
                action: "lock".into(),
                delay_seconds: None,
            }),
            ("Cho máy ngủ", FastIntent::SystemPower {
                action: "sleep".into(),
                delay_seconds: None,
            }),
            ("Ngủ đông", FastIntent::SystemPower {
                action: "hibernate".into(),
                delay_seconds: None,
            }),
            ("Tắt máy", FastIntent::SystemPower {
                action: "shutdown".into(),
                delay_seconds: None,
            }),
            ("Khởi động lại máy", FastIntent::SystemPower {
                action: "restart".into(),
                delay_seconds: None,
            }),
            ("Hẹn 30 phút nữa tắt máy", FastIntent::SystemPower {
                action: "shutdown".into(),
                delay_seconds: Some(1800),
            }),
            ("Tắt máy sau 1 tiếng", FastIntent::SystemPower {
                action: "shutdown".into(),
                delay_seconds: Some(3600),
            }),
            ("Hủy tắt máy", FastIntent::SystemPower {
                action: "cancel_shutdown".into(),
                delay_seconds: None,
            }),
            ("Mở máy tính", FastIntent::OpenApp { app_name: "Calculator".into() }),
        ];
        for (utterance, expected) in tier1_cases {
            assert_eq!(parse_fast_intent(utterance), Some(expected), "Failed eval for: {utterance}");
        }

        // 2. Phonetic ASR slips healed then routed cleanly
        let healed_chrome = normalize_vn_tech_terms(&sanitize_stt_text("mở cờ rôm"));
        assert_eq!(
            parse_fast_intent(&healed_chrome),
            Some(FastIntent::OpenApp { app_name: "Chrome".into() })
        );
        let healed_next = normalize_vn_tech_terms(&sanitize_stt_text("nếch bài trên du túp"));
        assert_eq!(
            parse_fast_intent(&healed_next),
            Some(FastIntent::MediaControl { action: "next_track".into() })
        );
        let healed_vscode = normalize_vn_tech_terms(&sanitize_stt_text("mở vê ét cốt"));
        assert_eq!(
            parse_fast_intent(&healed_vscode),
            Some(FastIntent::OpenApp { app_name: "VS Code".into() })
        );

        // 3. Multi-clause / generative / visual / clipboard requests MUST escalate to Tier-2 LLM
        let escalate_cases = [
            "Mở Chrome rồi tra thời tiết Hà Nội.",
            "Tóm tắt đoạn vừa copy giúp tôi.",
            "Viết script Python dọn các file cũ trên Desktop.",
            "Nhìn xem trên màn hình đang mở gì.",
            "Bấm vào nút Đăng nhập trên trang web.",
            "Giải thích giúp tôi lỗi Rust này.",
        ];
        for q in escalate_cases {
            assert_eq!(parse_fast_intent(q), None, "Should escalate to Tier-2 LLM: {q}");
        }

        assert!(should_include_clipboard("Tóm tắt đoạn vừa copy giúp tôi."));
        assert!(should_use_vision("Bấm vào nút Đăng nhập trên trang web.", false, "auto"));
        assert!(!should_use_vision("Mở bài Lạc Trôi", false, "auto"));
        assert!(!requires_tool_action("Cảm ơn nhé."));
        assert!(!requires_tool_action("Tạm biệt."));
    }
}
