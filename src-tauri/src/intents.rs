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
    SystemInfo,
    ShowDesktop,
}

fn map_known_app(norm: &str) -> Option<&'static str> {
    match norm.trim() {
        "chrome" | "google chrome" | "trinh duyet" => Some("Chrome"),
        "edge" | "microsoft edge" => Some("Edge"),
        "notepad" | "ghi chu" => Some("Notepad"),
        "vscode" | "vs code" | "code" | "visual studio code" => Some("VS Code"),
        "calc" | "calculator" | "may tinh" => Some("Calculator"),
        "explorer" | "file explorer" | "my computer" | "thu muc" => Some("Explorer"),
        "settings" | "cai dat" => Some("Settings"),
        "spotify" => Some("Spotify"),
        "discord" => Some("Discord"),
        "zalo" => Some("Zalo"),
        "capcut" => Some("CapCut"),
        "word" => Some("Word"),
        "excel" => Some("Excel"),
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

    // 6. Direct App Launch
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
                already_spoken: false,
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
                already_spoken: false,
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
                        already_spoken: false,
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
                already_spoken: false,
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
                        already_spoken: false,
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
                already_spoken: false,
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
                already_spoken: false,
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
                already_spoken: false,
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
                already_spoken: false,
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
                already_spoken: false,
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
