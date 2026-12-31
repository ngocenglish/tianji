pub mod capture;
pub mod desktop;
pub mod uia;

pub use capture::{
    capture_desktop_snapshot_only, capture_screen_context, capture_screen_context_for_window,
    format_elements_table, get_system_info, quick_screen_hash, search_files,
};
pub use desktop::{
    clipboard_read, clipboard_write, focus_any_browser_window, focus_window_hwnd,
    focus_youtube_window, get_cursor_pos, get_foreground_window_title, get_screen_bounds,
    is_browser_window_title, list_windows, manage_window_with_force, media_key, mouse_action,
    mouse_action_screen_px, mouse_drag_normalized, open_application, press_key_combo, set_volume,
    shell_open, system_power, type_unicode_text, WindowInfo,
};
pub use uia::{
    build_desktop_snapshot, uia_click_youtube_next, uia_close_browser_tab, uia_interact_element,
    uia_list_browser_tabs, uia_switch_browser_tab,
};

use serde::{Deserialize, Serialize};
#[cfg(windows)]
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkedElement {
    pub id: usize,
    #[serde(default)]
    pub ref_id: String,
    pub name: String,
    pub control_type: String,
    #[serde(default)]
    pub automation_id: String,
    #[serde(default)]
    pub value_preview: String,
    #[serde(default)]
    pub actions: Vec<String>,
    #[serde(default)]
    pub enabled: bool,
    pub x: i32,
    pub y: i32,
    pub screen_x: i32,
    pub screen_y: i32,
    pub w: i32,
    pub h: i32,
    #[serde(default)]
    pub hwnd: isize,
}

/// Parses Vercel agent-desktop style refs (`@s12:e4`, `e4`, `4`) into `(Option<snapshot_id>, id)`.
pub fn parse_element_ref(ref_str: &str) -> Option<(Option<String>, usize)> {
    let trimmed = ref_str.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('@') {
        let (snap, elem) = rest.split_once(':')?;
        let snap_clean = snap.trim();
        let num_str = elem.trim().strip_prefix('e').unwrap_or(elem.trim());
        let id = num_str.parse::<usize>().ok()?;
        if snap_clean.is_empty() || id == 0 {
            return None;
        }
        return Some((Some(snap_clean.to_string()), id));
    }
    let num_str = trimmed.strip_prefix('e').unwrap_or(trimmed);
    let id = num_str.parse::<usize>().ok()?;
    if id == 0 {
        None
    } else {
        Some((None, id))
    }
}

pub fn init_dpi_awareness() {
    #[cfg(windows)]
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

#[cfg(test)]
mod tests {
    use super::desktop::{strip_invisible_chars, tab_title_matches};
    use super::*;

    #[test]
    fn test_invisible_chars_and_edge_detection() {
        let edge_title = "CÓ MÌNH VÀ TA ChaChaCha Remix - YouTube and 5 more pages - Personal - Microsoft\u{200B} Edge";
        assert_eq!(
            strip_invisible_chars("Microsoft\u{200B} Edge"),
            "Microsoft Edge"
        );
        assert!(is_browser_window_title(edge_title));
        assert!(is_browser_window_title("Google Chrome"));
        assert!(is_browser_window_title("New tab - Edge"));
        assert!(!is_browser_window_title("apikeyqwen.txt - Notepad"));
        assert!(tab_title_matches(
            "Có Mình Và Ta Remix - YouTube",
            "Có Mình Và Ta"
        ));
    }

    #[test]
    fn test_window_query_aliases_and_vk_parsing() {
        let vs_win = desktop::expand_window_query_aliases("vs code");
        assert!(vs_win.contains(&"visual studio code".to_string()));
        let br_win = desktop::expand_window_query_aliases("trình duyệt");
        assert!(br_win.contains(&"microsoft edge".to_string()));
        assert!(desktop::is_valid_key_combo("win+shift+s"));
        assert!(desktop::is_valid_key_combo("ctrl+alt+printscreen"));
        assert!(desktop::is_valid_key_combo("ctrl+plus"));
        assert!(!desktop::is_valid_key_combo("not_a_real_key"));

        assert_eq!(parse_element_ref("@s12:e4"), Some((Some("s12".into()), 4)));
        assert_eq!(parse_element_ref("e7"), Some((None, 7)));
        assert_eq!(parse_element_ref("3"), Some((None, 3)));
        assert_eq!(parse_element_ref("@:e1"), None);
        assert_eq!(parse_element_ref("0"), None);
    }

    #[test]
    #[ignore]
    fn live_test_uia_list_tabs() {
        let tabs = uia_list_browser_tabs();
        println!("UIA browser tabs ({}):", tabs.len());
        for t in &tabs {
            println!("  [{}] {} @ ({},{})", t.browser, t.title, t.cx, t.cy);
        }
    }
}
