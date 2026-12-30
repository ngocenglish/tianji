use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use image::codecs::jpeg::JpegEncoder;
use image::{imageops::FilterType, Rgb, RgbImage};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
use windows::core::{BSTR, PCWSTR, VARIANT};
#[cfg(windows)]
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, WPARAM};
#[cfg(windows)]
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
};
#[cfg(windows)]
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED,
};
#[cfg(windows)]
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
#[cfg(windows)]
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
#[cfg(windows)]
use windows::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
#[cfg(windows)]
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
#[cfg(windows)]
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, TreeScope_Descendants,
    UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId, UIA_ComboBoxControlTypeId,
    UIA_ControlTypePropertyId, UIA_DocumentControlTypeId, UIA_EditControlTypeId,
    UIA_HyperlinkControlTypeId, UIA_ListItemControlTypeId, UIA_MenuItemControlTypeId,
    UIA_RadioButtonControlTypeId, UIA_TabItemControlTypeId, UIA_TreeItemControlTypeId,
};
#[cfg(windows)]
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSEEVENTF_ABSOLUTE,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
    MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK,
    MOUSEEVENTF_WHEEL, MOUSEINPUT, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END,
    VK_ESCAPE, VK_F1, VK_F10, VK_F11, VK_F12, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8,
    VK_F9, VK_HOME, VK_LEFT, VK_LWIN, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE,
    VK_MEDIA_PREV_TRACK, VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE,
    VK_TAB, VK_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
};
#[cfg(windows)]
use windows::Win32::UI::Shell::ShellExecuteW;
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, EnumWindows, GetCursorPos, GetForegroundWindow, GetSystemMetrics,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
    SetForegroundWindow, SetWindowPos, ShowWindow, ASFW_ANY, HWND_TOP, SM_CXSCREEN,
    SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SWP_SHOWWINDOW, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, WM_CLOSE,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkedElement {
    pub id: usize,
    pub name: String,
    pub control_type: String,
    pub x: i32, // normalized 0..1000
    pub y: i32, // normalized 0..1000
    pub screen_x: i32,
    pub screen_y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenContextResult {
    pub base64: String,
    pub byte_length: usize,
    pub width: u32,
    pub height: u32,
    pub hash: String,
    pub active_window: String,
    pub elements: Vec<MarkedElement>,
}

pub fn init_dpi_awareness() {
    #[cfg(windows)]
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

pub fn get_screen_bounds() -> (i32, i32, i32, i32) {
    #[cfg(windows)]
    unsafe {
        let w = GetSystemMetrics(SM_CXSCREEN).max(800);
        let h = GetSystemMetrics(SM_CYSCREEN).max(600);
        (0, 0, w, h)
    }
    #[cfg(not(windows))]
    {
        (0, 0, 1920, 1080)
    }
}

pub fn get_cursor_pos() -> (i32, i32) {
    #[cfg(windows)]
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_ok() {
            return (pt.x, pt.y);
        }
    }
    (0, 0)
}

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

/// Strip invisible Unicode formatting/zero-width chars (e.g. Microsoft Edge's `Microsoft\u{200B} Edge`!).
pub fn strip_invisible_chars(s: &str) -> String {
    s.chars()
        .filter(|c| {
            !matches!(
                *c,
                '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}' | '\u{200E}' | '\u{200F}' | '\u{00AD}'
            )
        })
        .collect()
}

pub fn get_foreground_window_title() -> String {
    #[cfg(windows)]
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return String::new();
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut buf);
        strip_invisible_chars(&String::from_utf16_lossy(&buf[..copied as usize]))
    }
    #[cfg(not(windows))]
    {
        String::new()
    }
}

pub fn list_windows() -> Vec<WindowInfo> {
    #[cfg(windows)]
    unsafe {
        let list: std::sync::Arc<Mutex<Vec<WindowInfo>>> =
            std::sync::Arc::new(Mutex::new(Vec::new()));
        let ptr = &list as *const _ as isize;
        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 {
                return BOOL(1);
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let copied = GetWindowTextW(hwnd, &mut buf);
            let title = strip_invisible_chars(&String::from_utf16_lossy(&buf[..copied as usize]))
                .trim()
                .to_string();
            if !title.is_empty() && title != "TianJi" && title != "Program Manager" {
                let list_ref = &*(lparam.0 as *const std::sync::Arc<Mutex<Vec<WindowInfo>>>);
                if let Ok(mut g) = list_ref.lock() {
                    g.push(WindowInfo {
                        hwnd: hwnd.0 as isize,
                        title,
                    });
                }
            }
            BOOL(1)
        }
        let _ = EnumWindows(Some(enum_proc), LPARAM(ptr));
        let out = list.lock().map(|g| g.clone()).unwrap_or_default();
        out
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

#[cfg(windows)]
fn focus_hwnd(hwnd: HWND) {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let fg = GetForegroundWindow();
        let fg_tid = GetWindowThreadProcessId(fg, None);
        let cur_tid = GetCurrentThreadId();
        let attached = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        let _ = ShowWindow(hwnd, SW_RESTORE);
        let _ = SetForegroundWindow(hwnd);
        if attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
    }
}

pub fn is_browser_window_title(title: &str) -> bool {
    let l = strip_invisible_chars(title).to_lowercase();
    l.contains("microsoft edge")
        || l.ends_with("- edge")
        || l.contains("google chrome")
        || l.ends_with("- chrome")
        || l.contains("brave")
        || l.contains("mozilla firefox")
        || l.contains("firefox")
        || l.contains("cốc cốc")
        || l.contains("opera")
}

pub fn focus_any_browser_window() -> bool {
    let fg = get_foreground_window_title();
    if is_browser_window_title(&fg) {
        return true;
    }
    if let Some(bw) = list_windows()
        .into_iter()
        .find(|w| is_browser_window_title(&w.title))
    {
        #[cfg(windows)]
        {
            focus_hwnd(HWND(bw.hwnd as *mut _));
            std::thread::sleep(std::time::Duration::from_millis(90));
        }
        return true;
    }
    false
}

fn tab_title_matches(title: &str, raw_query: &str) -> bool {
    let t_norm = crate::db::normalize_vn(&strip_invisible_chars(title));
    let q_norm = crate::db::normalize_vn(&strip_invisible_chars(raw_query));
    if q_norm.is_empty() {
        return false;
    }
    if t_norm.contains(&q_norm) {
        return true;
    }
    let tokens: Vec<&str> = q_norm
        .split_whitespace()
        .filter(|w| w.chars().count() >= 2)
        .collect();
    if tokens.is_empty() {
        return false;
    }
    let hits = tokens.iter().filter(|tok| t_norm.contains(**tok)).count();
    hits * 100 >= tokens.len() * 60
}

#[allow(dead_code)]
pub fn manage_window(action: &str, target: &str) -> Result<serde_json::Value, String> {
    manage_window_with_force(action, target, false)
}

pub fn manage_window_with_force(
    action: &str,
    target: &str,
    force_close_window: bool,
) -> Result<serde_json::Value, String> {
    let act = action.to_lowercase();
    if act == "list" {
        let wins = list_windows();
        return Ok(serde_json::json!({ "windows": wins }));
    }
    #[cfg(windows)]
    {
        let wins = list_windows();
        let q = crate::db::normalize_vn(target);
        let matched = if q.is_empty() {
            unsafe {
                let fg = GetForegroundWindow();
                if fg.0.is_null() {
                    None
                } else {
                    Some(WindowInfo {
                        hwnd: fg.0 as isize,
                        title: get_foreground_window_title(),
                    })
                }
            }
        } else {
            wins.into_iter()
                .find(|w| crate::db::normalize_vn(&w.title).contains(&q))
        };
        let Some(win) = matched else {
            return Err(format!("Không tìm thấy cửa sổ khớp với '{target}'."));
        };
        // Safety guard: NEVER kill a multi-tab browser window when closing a tab!
        if act == "close" && !force_close_window && is_browser_window_title(&win.title) {
            let tab_msg = uia_close_browser_tab(target);
            return match tab_msg {
                Ok(msg) => Ok(serde_json::json!({
                    "ok": true,
                    "action": "close_tab_redirect",
                    "message": msg,
                    "note": "Đã chuyển sang đóng ĐÚNG 1 TAB thay vì đóng cả cửa sổ trình duyệt!"
                })),
                Err(_) => Err("Không đóng cả cửa sổ trình duyệt để tránh mất các tab khác. Hãy dùng browser_tab_action(action='close_tab', target=...) hoặc force_close_window=true nếu thực sự muốn thoát cả trình duyệt.".into()),
            };
        }
        let hwnd = HWND(win.hwnd as *mut _);
        let (_, _, sw, sh) = get_screen_bounds();
        unsafe {
            match act.as_str() {
                "focus" | "restore" => focus_hwnd(hwnd),
                "minimize" => {
                    let _ = ShowWindow(hwnd, SW_MINIMIZE);
                }
                "maximize" => {
                    focus_hwnd(hwnd);
                    let _ = ShowWindow(hwnd, SW_MAXIMIZE);
                }
                "close" => {
                    let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                "snap_left" => {
                    focus_hwnd(hwnd);
                    let _ = SetWindowPos(hwnd, HWND_TOP, 0, 0, sw / 2, sh - 40, SWP_SHOWWINDOW);
                }
                "snap_right" => {
                    focus_hwnd(hwnd);
                    let _ = SetWindowPos(hwnd, HWND_TOP, sw / 2, 0, sw / 2, sh - 40, SWP_SHOWWINDOW);
                }
                _ => return Err(format!("Hành động cửa sổ không hợp lệ: {action}")),
            }
        }
        Ok(serde_json::json!({ "ok": true, "action": act, "title": win.title }))
    }
    #[cfg(not(windows))]
    {
        let _ = force_close_window;
        Err("Chỉ hỗ trợ trên Windows.".into())
    }
}

pub fn focus_youtube_window() -> bool {
    let wins = list_windows();
    let hit = wins.iter().find(|w| {
        let l = w.title.to_lowercase();
        l.contains("youtube") && (l.contains("chrome") || l.contains("edge") || l.contains("brave") || l.contains("firefox"))
    }).or_else(|| {
        wins.iter().find(|w| w.title.to_lowercase().contains("youtube"))
    });
    if let Some(w) = hit {
        #[cfg(windows)]
        focus_hwnd(HWND(w.hwnd as *mut _));
        return true;
    }
    false
}

#[cfg(windows)]
fn send_mouse_input(flags: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: u32) {
    unsafe {
        let inp = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: data,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let _ = SendInput(&[inp], std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn move_mouse_screen(x: i32, y: i32) {
    #[cfg(windows)]
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
        let nx = (((x - vx) as f64 * 65535.0) / ((vw - 1).max(1) as f64)).round() as i32;
        let ny = (((y - vy) as f64 * 65535.0) / ((vh - 1).max(1) as f64)).round() as i32;
        send_mouse_input(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, nx, ny, 0);
    }
}

pub fn mouse_action(
    action: &str,
    nx: Option<f64>,
    ny: Option<f64>,
    button: &str,
    delta: i32,
) -> Result<(i32, i32), String> {
    let (bx, by, bw, bh) = get_screen_bounds();
    let (tx, ty) = match (nx, ny) {
        (Some(x), Some(y)) => (
            bx + ((x.clamp(0.0, 1000.0) / 1000.0) * bw as f64).round() as i32,
            by + ((y.clamp(0.0, 1000.0) / 1000.0) * bh as f64).round() as i32,
        ),
        _ => get_cursor_pos(),
    };
    mouse_action_screen_px(action, tx, ty, button, delta)
}

pub fn mouse_action_screen_px(
    action: &str,
    tx: i32,
    ty: i32,
    button: &str,
    delta: i32,
) -> Result<(i32, i32), String> {
    #[cfg(windows)]
    {
        move_mouse_screen(tx, ty);
        std::thread::sleep(std::time::Duration::from_millis(25));
        let act = action.to_lowercase();
        let (down_f, up_f) = match button.to_lowercase().as_str() {
            "right" => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            "middle" => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
            _ => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        };
        match act.as_str() {
            "move" => {}
            "click" => {
                send_mouse_input(down_f, 0, 0, 0);
                std::thread::sleep(std::time::Duration::from_millis(20));
                send_mouse_input(up_f, 0, 0, 0);
            }
            "double_click" => {
                for _ in 0..2 {
                    send_mouse_input(down_f, 0, 0, 0);
                    std::thread::sleep(std::time::Duration::from_millis(18));
                    send_mouse_input(up_f, 0, 0, 0);
                    std::thread::sleep(std::time::Duration::from_millis(55));
                }
            }
            "right_click" => {
                send_mouse_input(MOUSEEVENTF_RIGHTDOWN, 0, 0, 0);
                std::thread::sleep(std::time::Duration::from_millis(20));
                send_mouse_input(MOUSEEVENTF_RIGHTUP, 0, 0, 0);
            }
            "scroll" => {
                let d = if delta == 0 { -360 } else { delta };
                send_mouse_input(MOUSEEVENTF_WHEEL, 0, 0, d as u32);
            }
            _ => return Err(format!("Unknown mouse action: {action}")),
        }
        Ok((tx, ty))
    }
    #[cfg(not(windows))]
    {
        let _ = (action, tx, ty, button, delta);
        Err("Windows only".into())
    }
}

#[cfg(windows)]
fn send_vk(vk: VIRTUAL_KEY, key_up: bool, extended: bool) {
    unsafe {
        let mut flags = KEYBD_EVENT_FLAGS(0);
        if key_up {
            flags |= KEYEVENTF_KEYUP;
        }
        if extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        let inp = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let _ = SendInput(&[inp], std::mem::size_of::<INPUT>() as i32);
    }
}

#[cfg(windows)]
fn parse_vk(token: &str) -> Option<(VIRTUAL_KEY, bool)> {
    match token.trim().to_lowercase().as_str() {
        "ctrl" | "control" => Some((VK_CONTROL, false)),
        "alt" | "menu" => Some((VK_MENU, false)),
        "shift" => Some((VK_SHIFT, false)),
        "win" | "windows" | "meta" | "super" => Some((VK_LWIN, true)),
        "enter" | "return" => Some((VK_RETURN, false)),
        "esc" | "escape" => Some((VK_ESCAPE, false)),
        "tab" => Some((VK_TAB, false)),
        "space" => Some((VK_SPACE, false)),
        "backspace" | "back" => Some((VK_BACK, false)),
        "delete" | "del" => Some((VK_DELETE, true)),
        "home" => Some((VK_HOME, true)),
        "end" => Some((VK_END, true)),
        "pgup" | "pageup" => Some((VK_PRIOR, true)),
        "pgdn" | "pagedown" => Some((VK_NEXT, true)),
        "up" => Some((VK_UP, true)),
        "down" => Some((VK_DOWN, true)),
        "left" => Some((VK_LEFT, true)),
        "right" => Some((VK_RIGHT, true)),
        "f1" => Some((VK_F1, false)),
        "f2" => Some((VK_F2, false)),
        "f3" => Some((VK_F3, false)),
        "f4" => Some((VK_F4, false)),
        "f5" => Some((VK_F5, false)),
        "f6" => Some((VK_F6, false)),
        "f7" => Some((VK_F7, false)),
        "f8" => Some((VK_F8, false)),
        "f9" => Some((VK_F9, false)),
        "f10" => Some((VK_F10, false)),
        "f11" => Some((VK_F11, false)),
        "f12" => Some((VK_F12, false)),
        "media_play_pause" => Some((VK_MEDIA_PLAY_PAUSE, true)),
        "media_next" => Some((VK_MEDIA_NEXT_TRACK, true)),
        "media_prev" => Some((VK_MEDIA_PREV_TRACK, true)),
        "volume_mute" => Some((VK_VOLUME_MUTE, true)),
        "volume_up" => Some((VK_VOLUME_UP, true)),
        "volume_down" => Some((VK_VOLUME_DOWN, true)),
        s if s.len() == 1 => {
            let b = s.as_bytes()[0].to_ascii_uppercase();
            if b.is_ascii_alphanumeric() {
                Some((VIRTUAL_KEY(b as u16), false))
            } else {
                None
            }
        }
        _ => None,
    }
}

pub fn press_key_combo(combo: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        let parts: Vec<&str> = combo.split('+').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        if parts.is_empty() {
            return Err("Thiếu phím cần nhấn.".into());
        }
        let mut vks = Vec::new();
        for p in &parts {
            let vk = parse_vk(p).ok_or_else(|| format!("Phím không hợp lệ: {p}"))?;
            vks.push(vk);
        }
        for (vk, ext) in &vks {
            send_vk(*vk, false, *ext);
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
        for (vk, ext) in vks.iter().rev() {
            send_vk(*vk, true, *ext);
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = combo;
        Err("Windows only".into())
    }
}

pub fn type_unicode_text(text: &str) -> Result<(), String> {
    #[cfg(windows)]
    unsafe {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        for unit in utf16 {
            let down = INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0),
                        wScan: unit,
                        dwFlags: KEYEVENTF_UNICODE,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            };
            let up = INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0),
                        wScan: unit,
                        dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            };
            let _ = SendInput(&[down, up], std::mem::size_of::<INPUT>() as i32);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        Err("Windows only".into())
    }
}

pub fn set_volume(action: &str, steps: u32, level: Option<u32>) -> Result<serde_json::Value, String> {
    #[cfg(windows)]
    {
        let act = action.to_lowercase();
        let n = steps.clamp(1, 25);
        match act.as_str() {
            "mute" => {
                send_vk(VK_VOLUME_MUTE, false, true);
                send_vk(VK_VOLUME_MUTE, true, true);
            }
            "up" => {
                for _ in 0..n {
                    send_vk(VK_VOLUME_UP, false, true);
                    send_vk(VK_VOLUME_UP, true, true);
                    std::thread::sleep(std::time::Duration::from_millis(12));
                }
            }
            "down" => {
                for _ in 0..n {
                    send_vk(VK_VOLUME_DOWN, false, true);
                    send_vk(VK_VOLUME_DOWN, true, true);
                    std::thread::sleep(std::time::Duration::from_millis(12));
                }
            }
            "set" => {
                let target = level.unwrap_or(50).min(100);
                // Reset to 0 (50 * 2% steps), then step up
                for _ in 0..50 {
                    send_vk(VK_VOLUME_DOWN, false, true);
                    send_vk(VK_VOLUME_DOWN, true, true);
                }
                let up_steps = (target + 1) / 2;
                for _ in 0..up_steps {
                    send_vk(VK_VOLUME_UP, false, true);
                    send_vk(VK_VOLUME_UP, true, true);
                }
            }
            _ => return Err(format!("Unknown volume action: {action}")),
        }
        Ok(serde_json::json!({ "ok": true, "action": act, "steps": n, "level": level }))
    }
    #[cfg(not(windows))]
    {
        let _ = (action, steps, level);
        Err("Windows only".into())
    }
}

pub fn media_key(action: &str) -> Result<(), String> {
    match action.to_lowercase().as_str() {
        "play_pause" | "pause" | "play" => press_key_combo("media_play_pause"),
        "next" | "next_track" => press_key_combo("media_next"),
        "prev" | "prev_track" | "previous" => press_key_combo("media_prev"),
        "mute" | "mute_video" => press_key_combo("volume_mute"),
        "volume_up" => press_key_combo("volume_up"),
        "volume_down" => press_key_combo("volume_down"),
        _ => Err(format!("Unknown media key: {action}")),
    }
}

pub fn clipboard_read() -> Result<String, String> {
    #[cfg(windows)]
    unsafe {
        if OpenClipboard(HWND(std::ptr::null_mut())).is_err() {
            return Err("Không mở được clipboard.".into());
        }
        let result = (|| {
            let handle = GetClipboardData(13u32) // CF_UNICODETEXT
                .map_err(|_| "Clipboard không có văn bản.".to_string())?;
            let hmem = windows::Win32::Foundation::HGLOBAL(handle.0);
            let ptr = GlobalLock(hmem) as *const u16;
            if ptr.is_null() {
                return Err("GlobalLock failed".into());
            }
            let mut len = 0usize;
            while *ptr.add(len) != 0 {
                len += 1;
                if len > 200_000 {
                    break;
                }
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let text = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(hmem);
            Ok(text)
        })();
        let _ = CloseClipboard();
        result
    }
    #[cfg(not(windows))]
    {
        Err("Windows only".into())
    }
}

pub fn clipboard_write(text: &str) -> Result<(), String> {
    #[cfg(windows)]
    unsafe {
        let wide = to_wide(text);
        let bytes = wide.len() * 2;
        if OpenClipboard(HWND(std::ptr::null_mut())).is_err() {
            return Err("Không mở được clipboard.".into());
        }
        let _ = EmptyClipboard();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes).map_err(|e| {
            let _ = CloseClipboard();
            e.to_string()
        })?;
        let ptr = GlobalLock(hmem) as *mut u16;
        if ptr.is_null() {
            let _ = CloseClipboard();
            return Err("GlobalLock failed".into());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        let _ = GlobalUnlock(hmem);
        let handle = windows::Win32::Foundation::HANDLE(hmem.0);
        let res = SetClipboardData(13u32, handle);
        let _ = CloseClipboard();
        res.map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        Err("Windows only".into())
    }
}

pub fn shell_open(target: &str, args: &str) -> Result<(), String> {
    #[cfg(windows)]
    unsafe {
        let op = to_wide("open");
        let file = to_wide(target);
        let params = to_wide(args);
        let h = ShellExecuteW(
            HWND(std::ptr::null_mut()),
            PCWSTR(op.as_ptr()),
            PCWSTR(file.as_ptr()),
            if args.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(params.as_ptr())
            },
            PCWSTR::null(),
            SW_SHOW,
        );
        if (h.0 as isize) <= 32 {
            return Err(format!("ShellExecuteW failed ({}) for '{}'", h.0 as isize, target));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (target, args);
        Err("Windows only".into())
    }
}

fn find_shortcut_in_dir(dir: &Path, tokens: &[String], depth: usize) -> Option<PathBuf> {
    if depth > 4 || !dir.exists() {
        return None;
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if let Some(hit) = find_shortcut_in_dir(&p, tokens, depth + 1) {
                return Some(hit);
            }
        } else if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
            if ext.eq_ignore_ascii_case("lnk") || ext.eq_ignore_ascii_case("url") {
                let stem = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                let norm = crate::db::normalize_vn(&stem);
                if tokens.iter().all(|t| norm.contains(t)) {
                    return Some(p);
                }
            }
        }
    }
    None
}

pub fn open_application(raw_name: &str, args: &str) -> Result<String, String> {
    let q = crate::db::normalize_vn(raw_name);
    let alias = match q.as_str() {
        "chrome" | "google chrome" | "trinh duyet" => Some("chrome.exe"),
        "edge" | "microsoft edge" => Some("msedge.exe"),
        "notepad" | "ghi chu" => Some("notepad.exe"),
        "calc" | "calculator" | "may tinh" => Some("calc.exe"),
        "explorer" | "file explorer" | "my computer" => Some("explorer.exe"),
        "cmd" | "command prompt" => Some("cmd.exe"),
        "powershell" => Some("powershell.exe"),
        "vscode" | "vs code" | "code" | "visual studio code" => Some("code.cmd"),
        "taskmgr" | "task manager" => Some("taskmgr.exe"),
        "paint" | "mspaint" => Some("mspaint.exe"),
        "settings" | "cai dat" => Some("ms-settings:"),
        "word" => Some("winword.exe"),
        "excel" => Some("excel.exe"),
        "spotify" => Some("spotify:"),
        "discord" => Some("discord:"),
        _ => None,
    };
    if let Some(target) = alias {
        if shell_open(target, args).is_ok() {
            return Ok(format!("Đã mở {target}"));
        }
    }
    // Search Start Menu & Desktop shortcuts natively in <5ms
    let search_q = if q.contains("lien minh") || q.contains("lol") {
        "league of legends".to_string()
    } else {
        q.clone()
    };
    let tokens: Vec<String> = search_q
        .split_whitespace()
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if !tokens.is_empty() {
        let mut roots = Vec::new();
        if let Ok(pd) = std::env::var("PROGRAMDATA") {
            roots.push(PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"));
        }
        if let Ok(ad) = std::env::var("APPDATA") {
            roots.push(PathBuf::from(ad).join(r"Microsoft\Windows\Start Menu\Programs"));
        }
        if let Some(desk) = dirs::desktop_dir() {
            roots.push(desk);
        }
        roots.push(PathBuf::from(r"C:\Users\Public\Desktop"));
        for r in roots {
            if let Some(lnk) = find_shortcut_in_dir(&r, &tokens, 0) {
                shell_open(&lnk.to_string_lossy(), args)?;
                return Ok(format!("Đã mở {}", lnk.file_stem().and_then(|s| s.to_str()).unwrap_or(raw_name)));
            }
        }
    }
    // Try direct ShellExecute
    if shell_open(raw_name, args).is_ok() {
        return Ok(format!("Đã mở {raw_name}"));
    }
    // Final fallback: Get-StartApps UWP lookup
    #[cfg(windows)]
    {
        let esc = raw_name.replace('\'', "''");
        let ps = format!(
            "$ProgressPreference='SilentlyContinue'; $a = Get-StartApps | Where-Object {{ $_.Name -like '*{esc}*' }} | Select-Object -First 1; if ($a) {{ Start-Process \"shell:AppsFolder\\$($a.AppID)\"; Write-Output $a.Name }} else {{ exit 1 }}"
        );
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps]);
        cmd.creation_flags(0x0800_0000);
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return Ok(format!("Đã mở {}", if name.is_empty() { raw_name } else { &name }));
            }
        }
    }
    Err(format!("Không tìm thấy ứng dụng '{raw_name}'."))
}

pub fn get_system_info() -> serde_json::Value {
    let cpus = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(0);
    let active_win = get_foreground_window_title();
    let (_, _, sw, sh) = get_screen_bounds();
    #[cfg(windows)]
    unsafe {
        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let _ = GlobalMemoryStatusEx(&mut mem);
        let total_gb = (mem.ullTotalPhys as f64 / 1_073_741_824.0 * 10.0).round() / 10.0;
        let avail_gb = (mem.ullAvailPhys as f64 / 1_073_741_824.0 * 10.0).round() / 10.0;
        let uptime_min = GetTickCount64() / 60_000;
        serde_json::json!({
            "os": "Windows",
            "cpuThreads": cpus,
            "ramTotalGb": total_gb,
            "ramFreeGb": avail_gb,
            "ramLoadPercent": mem.dwMemoryLoad,
            "uptimeMinutes": uptime_min,
            "screen": format!("{sw}x{sh}"),
            "activeWindow": active_win
        })
    }
    #[cfg(not(windows))]
    {
        serde_json::json!({ "cpuThreads": cpus, "activeWindow": active_win })
    }
}

pub fn search_files(query: &str, root: Option<&str>, max_results: usize) -> Vec<String> {
    let q = query.to_lowercase();
    let limit = max_results.clamp(1, 30);
    let roots: Vec<PathBuf> = if let Some(r) = root.filter(|s| !s.trim().is_empty()) {
        vec![PathBuf::from(r)]
    } else {
        let mut v = Vec::new();
        if let Some(d) = dirs::desktop_dir() {
            v.push(d);
        }
        if let Some(d) = dirs::document_dir() {
            v.push(d);
        }
        if let Some(d) = dirs::download_dir() {
            v.push(d);
        }
        v
    };
    let mut hits = Vec::new();
    let mut queue: VecDeque<(PathBuf, usize)> = roots.into_iter().map(|p| (p, 0)).collect();
    while let Some((dir, depth)) = queue.pop_front() {
        if hits.len() >= limit || depth > 4 {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            if hits.len() >= limit {
                break;
            }
            let p = e.path();
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let nl = name.to_lowercase();
            if nl.contains(&q) {
                hits.push(p.to_string_lossy().to_string());
            }
            if p.is_dir()
                && !matches!(
                    nl.as_str(),
                    "node_modules" | ".git" | "target" | "appdata" | "$recycle.bin"
                )
            {
                queue.push_back((p, depth + 1));
            }
        }
    }
    hits
}

// Tiny 3x5 bitmap font for pure-Rust Set-of-Mark [1]..[60] digits
fn digit_bitmap(ch: char) -> [u8; 5] {
    match ch {
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b001, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        _ => [0, 0, 0, 0, 0],
    }
}

fn draw_som_badge(img: &mut RgbImage, x: i32, y: i32, id: usize) {
    let label = id.to_string();
    let scale = 2i32;
    let char_w = 4 * scale;
    let badge_w = label.len() as i32 * char_w + 6;
    let badge_h = 5 * scale + 6;
    let iw = img.width() as i32;
    let ih = img.height() as i32;
    let bx = x.clamp(0, (iw - badge_w).max(0));
    let by = y.clamp(0, (ih - badge_h).max(0));
    let red = Rgb([200, 50, 40]);
    let white = Rgb([255, 248, 236]);
    for py in by..(by + badge_h).min(ih) {
        for px in bx..(bx + badge_w).min(iw) {
            img.put_pixel(px as u32, py as u32, red);
        }
    }
    let mut cx = bx + 3;
    for ch in label.chars() {
        let rows = digit_bitmap(ch);
        for (ry, bits) in rows.iter().enumerate() {
            for rx in 0..3 {
                if (bits >> (2 - rx)) & 1 == 1 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = cx + rx * scale + sx;
                            let py = by + 3 + ry as i32 * scale + sy;
                            if px >= 0 && px < iw && py >= 0 && py < ih {
                                img.put_pixel(px as u32, py as u32, white);
                            }
                        }
                    }
                }
            }
        }
        cx += char_w;
    }
}

#[cfg(windows)]
fn collect_uia_elements(sw: i32, sh: i32) -> Vec<MarkedElement> {
    let mut out = Vec::new();
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let init_ok = hr.is_ok();
        let res = (|| -> windows::core::Result<()> {
            let fg = GetForegroundWindow();
            if fg.0.is_null() {
                return Ok(());
            }
            let auto: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let root: IUIAutomationElement = auto.ElementFromHandle(fg)?;
            let cond = auto.CreateTrueCondition()?;
            let mut id_counter = 1usize;

            // Use TreeScope_Descendants so deep Electron/Chrome/Edge DOM controls (depth 6..12) are captured!
            if let Ok(found) = root.FindAll(TreeScope_Descendants, &cond) {
                if let Ok(len) = found.Length() {
                    let scan_limit = len.min(260);
                    for i in 0..scan_limit {
                        if id_counter > 60 {
                            break;
                        }
                        let Ok(el) = found.GetElement(i) else {
                            continue;
                        };
                        let Ok(ctype) = el.CurrentControlType() else {
                            continue;
                        };
                        let type_name = if ctype == UIA_ButtonControlTypeId {
                            Some("Button")
                        } else if ctype == UIA_EditControlTypeId {
                            Some("Edit")
                        } else if ctype == UIA_MenuItemControlTypeId {
                            Some("MenuItem")
                        } else if ctype == UIA_ListItemControlTypeId {
                            Some("ListItem")
                        } else if ctype == UIA_TabItemControlTypeId {
                            Some("TabItem")
                        } else if ctype == UIA_HyperlinkControlTypeId {
                            Some("Hyperlink")
                        } else if ctype == UIA_CheckBoxControlTypeId {
                            Some("CheckBox")
                        } else if ctype == UIA_RadioButtonControlTypeId {
                            Some("RadioButton")
                        } else if ctype == UIA_ComboBoxControlTypeId {
                            Some("ComboBox")
                        } else if ctype == UIA_TreeItemControlTypeId {
                            Some("TreeItem")
                        } else if ctype == UIA_DocumentControlTypeId {
                            Some("Document")
                        } else {
                            None
                        };
                        if let Some(tn) = type_name {
                            if let Ok(rect) = el.CurrentBoundingRectangle() {
                                let w = rect.right - rect.left;
                                let h = rect.bottom - rect.top;
                                if w >= 12 && h >= 10 && rect.left < sw && rect.top < sh && rect.right > 0 && rect.bottom > 0 {
                                    let name: String = el
                                        .CurrentName()
                                        .map(|b: BSTR| strip_invisible_chars(&b.to_string()))
                                        .unwrap_or_default()
                                        .trim()
                                        .chars()
                                        .take(60)
                                        .collect();
                                    let cx = rect.left + w / 2;
                                    let cy = rect.top + h / 2;
                                    let nx = ((cx as f64 / sw.max(1) as f64) * 1000.0).round() as i32;
                                    let ny = ((cy as f64 / sh.max(1) as f64) * 1000.0).round() as i32;
                                    if !name.is_empty() || tn == "Edit" {
                                        out.push(MarkedElement {
                                            id: id_counter,
                                            name,
                                            control_type: tn.to_string(),
                                            x: nx.clamp(0, 1000),
                                            y: ny.clamp(0, 1000),
                                            screen_x: cx,
                                            screen_y: cy,
                                            w,
                                            h,
                                        });
                                        id_counter += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Ok(())
        })();
        let _ = res;
        if init_ok {
            CoUninitialize();
        }
    }
    out
}

pub fn capture_screen_context(include_som: bool) -> Result<ScreenContextResult, String> {
    #[cfg(windows)]
    unsafe {
        let (_, _, sw, sh) = get_screen_bounds();
        let hdc_screen = GetDC(HWND(std::ptr::null_mut()));
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        let hbm = CreateCompatibleBitmap(hdc_screen, sw, sh);
        let old = SelectObject(hdc_mem, hbm);
        let _ = BitBlt(hdc_mem, 0, 0, sw, sh, hdc_screen, 0, 0, SRCCOPY);

        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: sw,
                biHeight: -sh, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0u8; (sw * sh * 4) as usize];
        GetDIBits(hdc_mem, hbm, 0, sh as u32, Some(bgra.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);

        SelectObject(hdc_mem, old);
        let _ = DeleteObject(hbm);
        let _ = DeleteDC(hdc_mem);
        ReleaseDC(HWND(std::ptr::null_mut()), hdc_screen);

        let mut rgb = RgbImage::new(sw as u32, sh as u32);
        for (i, pixel) in rgb.pixels_mut().enumerate() {
            let off = i * 4;
            *pixel = Rgb([bgra[off + 2], bgra[off + 1], bgra[off]]);
        }

        let target_w = 1280u32.min(sw as u32);
        let target_h = ((sh as u64 * target_w as u64) / sw.max(1) as u64) as u32;
        let mut resized = image::imageops::resize(&rgb, target_w, target_h, FilterType::Triangle);

        let active_window = get_foreground_window_title();
        let elements = if include_som {
            let els = collect_uia_elements(sw, sh);
            for el in &els {
                let bx = ((el.screen_x as f64 / sw.max(1) as f64) * target_w as f64).round() as i32;
                let by = ((el.screen_y as f64 / sh.max(1) as f64) * target_h as f64).round() as i32;
                draw_som_badge(&mut resized, bx - 10, by - 10, el.id);
            }
            els
        } else {
            Vec::new()
        };

        let mut jpeg_bytes = Vec::with_capacity(64 * 1024);
        let mut enc = JpegEncoder::new_with_quality(&mut jpeg_bytes, 72);
        enc.encode_image(&resized)
            .map_err(|e| format!("JPEG encode failed: {e}"))?;

        let mut hash_acc: u64 = 14695981039346656037;
        for b in jpeg_bytes.iter().step_by(64) {
            hash_acc ^= *b as u64;
            hash_acc = hash_acc.wrapping_mul(1099511628211);
        }

        Ok(ScreenContextResult {
            byte_length: jpeg_bytes.len(),
            base64: BASE64.encode(&jpeg_bytes),
            width: target_w,
            height: target_h,
            hash: format!("{hash_acc:016x}"),
            active_window,
            elements,
        })
    }
    #[cfg(not(windows))]
    {
        let _ = include_som;
        Err("Windows only".into())
    }
}

pub fn format_elements_table(elements: &[MarkedElement]) -> String {
    if elements.is_empty() {
        return "Không tìm thấy phần tử UIA nào.".into();
    }
    elements
        .iter()
        .map(|e| format!("[{}] {}: \"{}\" @ ({},{})", e.id, e.control_type, e.name, e.x, e.y))
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserTabInfo {
    pub hwnd: isize,
    pub browser: String,
    pub title: String,
    pub cx: i32,
    pub cy: i32,
}

#[cfg(windows)]
fn collect_uia_browser_tabs_raw() -> Vec<BrowserTabInfo> {
    let mut tabs = Vec::new();
    let browser_wins: Vec<WindowInfo> = list_windows()
        .into_iter()
        .filter(|w| is_browser_window_title(&w.title))
        .collect();
    if browser_wins.is_empty() {
        return tabs;
    }
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let did_init = hr.is_ok();
        let _ = (|| -> windows::core::Result<()> {
            let auto: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let cond = auto.CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &VARIANT::from(UIA_TabItemControlTypeId.0 as i32),
            )?;
            for bw in browser_wins {
                let browser_name = if bw.title.to_lowercase().contains("edge") {
                    "Edge"
                } else if bw.title.to_lowercase().contains("chrome") {
                    "Chrome"
                } else if bw.title.to_lowercase().contains("brave") {
                    "Brave"
                } else {
                    "Browser"
                };
                if let Ok(root) = auto.ElementFromHandle(HWND(bw.hwnd as *mut _)) {
                    if let Ok(found) = root.FindAll(TreeScope_Descendants, &cond) {
                        if let Ok(len) = found.Length() {
                            for i in 0..len.min(30) {
                                if let Ok(el) = found.GetElement(i) {
                                    let name = el
                                        .CurrentName()
                                        .map(|b: BSTR| b.to_string())
                                        .unwrap_or_default()
                                        .trim()
                                        .to_string();
                                    if name.is_empty() {
                                        continue;
                                    }
                                    if let Ok(rect) = el.CurrentBoundingRectangle() {
                                        let w = rect.right - rect.left;
                                        let h = rect.bottom - rect.top;
                                        if w >= 16 && h >= 12 {
                                            tabs.push(BrowserTabInfo {
                                                hwnd: bw.hwnd,
                                                browser: browser_name.to_string(),
                                                title: name,
                                                cx: rect.left + w / 2,
                                                cy: rect.top + h / 2,
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Ok(())
        })();
        if did_init {
            CoUninitialize();
        }
    }
    tabs
}

pub fn uia_list_browser_tabs() -> Vec<BrowserTabInfo> {
    #[cfg(windows)]
    {
        collect_uia_browser_tabs_raw()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

pub fn uia_switch_browser_tab(target: &str) -> Result<String, String> {
    #[cfg(windows)]
    {
        let q = crate::db::normalize_vn(target);
        if q.is_empty() {
            return Err("Thiếu tên tab cần chuyển.".into());
        }
        let tabs = uia_list_browser_tabs();
        let hit = tabs
            .into_iter()
            .find(|t| tab_title_matches(&t.title, target))
            .ok_or_else(|| format!("Không tìm thấy tab khớp với '{target}'."))?;
        focus_hwnd(HWND(hit.hwnd as *mut _));
        std::thread::sleep(std::time::Duration::from_millis(80));
        let _ = mouse_action_screen_px("click", hit.cx, hit.cy, "left", 0)?;
        Ok(format!("Đã chuyển sang tab [{}] {}", hit.browser, hit.title))
    }
    #[cfg(not(windows))]
    {
        let _ = target;
        Err("Windows only".into())
    }
}

pub fn uia_close_browser_tab(target: &str) -> Result<String, String> {
    #[cfg(windows)]
    {
        let q = crate::db::normalize_vn(target);
        if !q.is_empty() && q != "microsoft edge" && q != "google chrome" && q != "edge" && q != "chrome" {
            let tabs = uia_list_browser_tabs();
            if let Some(hit) = tabs.into_iter().find(|t| tab_title_matches(&t.title, target)) {
                focus_hwnd(HWND(hit.hwnd as *mut _));
                std::thread::sleep(std::time::Duration::from_millis(90));
                let _ = mouse_action_screen_px("click", hit.cx, hit.cy, "left", 0)?;
                std::thread::sleep(std::time::Duration::from_millis(100));
                press_key_combo("ctrl+w")?;
                return Ok(format!("Đã đóng tab [{}] {}", hit.browser, hit.title));
            }
            // Fallback: if the matching tab is currently the active tab of a browser window, focus + Ctrl+W!
            if let Some(bw) = list_windows()
                .into_iter()
                .find(|w| is_browser_window_title(&w.title) && tab_title_matches(&w.title, target))
            {
                focus_hwnd(HWND(bw.hwnd as *mut _));
                std::thread::sleep(std::time::Duration::from_millis(90));
                press_key_combo("ctrl+w")?;
                return Ok(format!("Đã đóng tab đang hoạt động '{}' (Ctrl+W, không đóng cả cửa sổ).", bw.title));
            }
            return Err(format!("Không tìm thấy tab trình duyệt nào khớp với '{target}'."));
        }
        // No specific tab keyword -> focus active browser window and close ONLY current tab (Ctrl+W)
        if let Some(bw) = list_windows().into_iter().find(|w| is_browser_window_title(&w.title)) {
            focus_hwnd(HWND(bw.hwnd as *mut _));
            std::thread::sleep(std::time::Duration::from_millis(80));
        }
        press_key_combo("ctrl+w")?;
        Ok("Đã gửi Ctrl+W để đóng tab hiện tại (không đóng cả cửa sổ).".into())
    }
    #[cfg(not(windows))]
    {
        let _ = target;
        Err("Windows only".into())
    }
}

pub fn uia_click_youtube_next() -> Result<String, String> {
    #[cfg(windows)]
    {
        let yt = list_windows()
            .into_iter()
            .find(|w| w.title.to_lowercase().contains("youtube") && is_browser_window_title(&w.title))
            .ok_or_else(|| "Không tìm thấy cửa sổ YouTube.".to_string())?;
        focus_hwnd(HWND(yt.hwnd as *mut _));
        std::thread::sleep(std::time::Duration::from_millis(120));
        unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            let did_init = hr.is_ok();
            let mut clicked: Option<String> = None;
            let _ = (|| -> windows::core::Result<()> {
                let auto: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
                let root = auto.ElementFromHandle(HWND(yt.hwnd as *mut _))?;
                let cond = auto.CreatePropertyCondition(
                    UIA_ControlTypePropertyId,
                    &VARIANT::from(UIA_ButtonControlTypeId.0 as i32),
                )?;
                if let Ok(found) = root.FindAll(TreeScope_Descendants, &cond) {
                    if let Ok(len) = found.Length() {
                        for i in 0..len.min(180) {
                            if let Ok(el) = found.GetElement(i) {
                                let name = el
                                    .CurrentName()
                                    .map(|b: BSTR| b.to_string())
                                    .unwrap_or_default();
                                let nl = name.to_lowercase();
                                if nl.starts_with("next") || nl.contains("next (shift+n)") || nl.starts_with("tiếp theo") || nl.contains("video tiếp theo") {
                                    if let Ok(rect) = el.CurrentBoundingRectangle() {
                                        let w = rect.right - rect.left;
                                        let h = rect.bottom - rect.top;
                                        if w >= 12 && h >= 12 {
                                            let _ = mouse_action_screen_px("click", rect.left + w / 2, rect.top + h / 2, "left", 0);
                                            clicked = Some(name);
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                Ok(())
            })();
            if did_init {
                CoUninitialize();
            }
            if let Some(label) = clicked {
                return Ok(format!("Đã bấm nút UIA '{label}' trên YouTube."));
            }
        }
        press_key_combo("shift+n")?;
        Ok("Không tìm thấy nút UIA Next; đã gửi phím Shift+N.".into())
    }
    #[cfg(not(windows))]
    {
        Err("Windows only".into())
    }
}

/// Compact <180-token Windows desktop state snapshot injected into every LLM turn (inspired by microsoft/UFO).
pub fn build_desktop_snapshot(ext_connected: bool) -> String {
    let fg = get_foreground_window_title();
    let wins: Vec<String> = list_windows()
        .into_iter()
        .take(7)
        .enumerate()
        .map(|(i, w)| {
            let t: String = w.title.chars().take(72).collect();
            format!("  {}. {t}", i + 1)
        })
        .collect();
    let media_line = match crate::media_session::get_now_playing() {
        Some(m) if !m.title.is_empty() || m.is_playing => format!(
            "{} — {} [{} · {}]",
            if m.title.is_empty() { "(không rõ)" } else { &m.title },
            m.artist,
            m.status,
            m.app_id
        ),
        _ => "Không có bài nhạc/video nào đang phát".to_string(),
    };
    let tabs_lines: Vec<String> = uia_list_browser_tabs()
        .into_iter()
        .take(10)
        .map(|t| {
            let clean: String = strip_invisible_chars(&t.title).chars().take(55).collect();
            format!("  - [{}] {clean}", t.browser)
        })
        .collect();
    let tabs_section = if tabs_lines.is_empty() {
        "  (không có tab trình duyệt)".to_string()
    } else {
        tabs_lines.join("\n")
    };
    format!(
        "[DESKTOP SNAPSHOT]\n\
         - Cửa sổ đang focus: {}\n\
         - Các cửa sổ đang mở:\n{}\n\
         - Các tab trình duyệt đang mở (UIA):\n{}\n\
         - Media đang phát (Windows GSMTC): {}\n\
         - Browser Extension (:18179): {}",
        if fg.is_empty() { "(trống)" } else { &fg },
        if wins.is_empty() { "  (trống)".into() } else { wins.join("\n") },
        tabs_section,
        media_line,
        if ext_connected { "ĐÃ KẾT NỐI" } else { "CHƯA CÀI (dùng Windows UIA native để đóng/chuyển tab!)" }
    )
}

#[cfg(test)]
mod tests {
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
        assert!(tab_title_matches("Có Mình Và Ta Remix - YouTube", "Có Mình Và Ta"));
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
