pub mod capture;
pub mod desktop;
pub mod uia;

pub use capture::{capture_screen_context, format_elements_table, get_system_info, search_files};
pub use desktop::{
    clipboard_read, clipboard_write, focus_any_browser_window, focus_youtube_window,
    get_cursor_pos, get_foreground_window_title, get_screen_bounds, is_browser_window_title,
    list_windows, manage_window_with_force, media_key, mouse_action, mouse_action_screen_px,
    open_application, press_key_combo, set_volume, shell_open, type_unicode_text, WindowInfo,
};
pub use uia::{
    build_desktop_snapshot, uia_click_youtube_next, uia_close_browser_tab, uia_list_browser_tabs,
    uia_switch_browser_tab,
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
    pub name: String,
    pub control_type: String,
    pub x: i32,
    pub y: i32,
    pub screen_x: i32,
    pub screen_y: i32,
    pub w: i32,
    pub h: i32,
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
    #[ignore]
    fn live_test_uia_list_tabs() {
        let tabs = uia_list_browser_tabs();
        println!("UIA browser tabs ({}):", tabs.len());
        for t in &tabs {
            println!("  [{}] {} @ ({},{})", t.browser, t.title, t.cx, t.cy);
        }
    }
}
