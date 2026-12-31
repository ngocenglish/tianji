#[cfg(windows)]
use std::ffi::OsStr;
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, WPARAM};
#[cfg(windows)]
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
#[cfg(windows)]
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
#[cfg(windows)]
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSEEVENTF_ABSOLUTE,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
    MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK,
    MOUSEEVENTF_WHEEL, MOUSEINPUT, VIRTUAL_KEY, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_DELETE,
    VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F10, VK_F11, VK_F12, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6,
    VK_F7, VK_F8, VK_F9, VK_HOME, VK_INSERT, VK_LEFT, VK_LWIN, VK_MEDIA_NEXT_TRACK,
    VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_MENU, VK_NEXT, VK_OEM_1, VK_OEM_2, VK_OEM_4,
    VK_OEM_5, VK_OEM_6, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS, VK_PRIOR,
    VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SNAPSHOT, VK_SPACE, VK_TAB, VK_UP, VK_VOLUME_DOWN,
    VK_VOLUME_MUTE, VK_VOLUME_UP,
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

use super::uia::uia_close_browser_tab;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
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

/// Strip invisible Unicode formatting/zero-width chars (e.g. Microsoft Edge's `Microsoft\u{200B} Edge`).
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
pub(crate) fn focus_hwnd(hwnd: HWND) {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let fg = GetForegroundWindow();
        let fg_tid = GetWindowThreadProcessId(fg, None);
        let cur_tid = GetCurrentThreadId();
        let attached =
            fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        let _ = ShowWindow(hwnd, SW_RESTORE);
        let _ = SetForegroundWindow(hwnd);
        if attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
    }
}

pub fn focus_window_hwnd(hwnd_val: isize) -> bool {
    if hwnd_val == 0 {
        return false;
    }
    #[cfg(windows)]
    {
        focus_hwnd(HWND(hwnd_val as *mut _));
        true
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn get_foreground_non_tianji_window() -> Option<WindowInfo> {
    #[cfg(windows)]
    {
        unsafe {
            let fg = GetForegroundWindow();
            if !fg.0.is_null() {
                let mut pid = 0u32;
                let _ = GetWindowThreadProcessId(fg, Some(&mut pid));
                let title = get_foreground_window_title();
                if pid != std::process::id() && !title.is_empty() && title != "TianJi" {
                    return Some(WindowInfo {
                        hwnd: fg.0 as isize,
                        title,
                    });
                }
            }
        }
        list_windows().into_iter().next()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn expand_window_query_aliases(raw: &str) -> Vec<String> {
    let q = crate::db::normalize_vn(raw);
    if q.is_empty() {
        return Vec::new();
    }
    let mut out = vec![q.clone()];
    match q.as_str() {
        "trinh duyet" | "browser" => {
            out.extend(["microsoft edge", "google chrome", "brave", "firefox", "cốc cốc"].map(String::from));
        }
        "vs code" | "vscode" | "code" => {
            out.push("visual studio code".to_string());
        }
        "ghi chu" => out.push("notepad".to_string()),
        "may tinh" => out.push("calculator".to_string()),
        "thu muc" | "file explorer" | "explorer" => {
            out.extend(["file explorer", "explorer"].map(String::from));
        }
        _ => {}
    }
    out
}

pub fn find_window_by_query(target: &str) -> Option<WindowInfo> {
    let q = crate::db::normalize_vn(target);
    if q.is_empty()
        || matches!(
            q.as_str(),
            "hien tai" | "nay" | "cua so nay" | "cua so hien tai" | "dang mo" | "current"
        )
    {
        return get_foreground_non_tianji_window();
    }
    let wins = list_windows();
    if q == "trinh duyet" || q == "browser" {
        if let Some(bw) = wins.iter().find(|w| is_browser_window_title(&w.title)) {
            return Some(bw.clone());
        }
    }
    let candidates = expand_window_query_aliases(target);
    for cand in &candidates {
        if let Some(hit) = wins
            .iter()
            .find(|w| crate::db::normalize_vn(&w.title).contains(cand.as_str()))
        {
            return Some(hit.clone());
        }
    }
    wins.into_iter()
        .find(|w| tab_title_matches(&w.title, target))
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

pub(crate) fn tab_title_matches(title: &str, raw_query: &str) -> bool {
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
        let Some(win) = find_window_by_query(target) else {
            return Err(format!("Không tìm thấy cửa sổ khớp với '{target}'."));
        };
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
    let hit = wins
        .iter()
        .find(|w| {
            let l = w.title.to_lowercase();
            l.contains("youtube")
                && (l.contains("chrome")
                    || l.contains("edge")
                    || l.contains("brave")
                    || l.contains("firefox"))
        })
        .or_else(|| {
            wins.iter()
                .find(|w| w.title.to_lowercase().contains("youtube"))
        });
    if let Some(w) = hit {
        #[cfg(windows)]
        focus_hwnd(HWND(w.hwnd as *mut _));
        return true;
    }
    false
}

#[cfg(windows)]
fn send_mouse_input(
    flags: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS,
    dx: i32,
    dy: i32,
    data: u32,
) {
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
        send_mouse_input(
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
            nx,
            ny,
            0,
        );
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

pub fn mouse_drag_normalized(
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    button: &str,
) -> Result<(i32, i32), String> {
    #[cfg(windows)]
    {
        let (bx, by, bw, bh) = get_screen_bounds();
        let sx = bx + ((x1.clamp(0.0, 1000.0) / 1000.0) * bw as f64).round() as i32;
        let sy = by + ((y1.clamp(0.0, 1000.0) / 1000.0) * bh as f64).round() as i32;
        let ex = bx + ((x2.clamp(0.0, 1000.0) / 1000.0) * bw as f64).round() as i32;
        let ey = by + ((y2.clamp(0.0, 1000.0) / 1000.0) * bh as f64).round() as i32;
        let (down_f, up_f) = match button.to_lowercase().as_str() {
            "right" => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            "middle" => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
            _ => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        };
        move_mouse_screen(sx, sy);
        std::thread::sleep(std::time::Duration::from_millis(30));
        send_mouse_input(down_f, 0, 0, 0);
        let steps = 10;
        for step in 1..=steps {
            let t = step as f64 / steps as f64;
            let cx = sx + ((ex - sx) as f64 * t).round() as i32;
            let cy = sy + ((ey - sy) as f64 * t).round() as i32;
            move_mouse_screen(cx, cy);
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        send_mouse_input(up_f, 0, 0, 0);
        Ok((ex, ey))
    }
    #[cfg(not(windows))]
    {
        let _ = (x1, y1, x2, y2, button);
        Err("Windows only".into())
    }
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
        "insert" | "ins" => Some((VK_INSERT, true)),
        "home" => Some((VK_HOME, true)),
        "end" => Some((VK_END, true)),
        "pgup" | "pageup" => Some((VK_PRIOR, true)),
        "pgdn" | "pagedown" => Some((VK_NEXT, true)),
        "up" => Some((VK_UP, true)),
        "down" => Some((VK_DOWN, true)),
        "left" => Some((VK_LEFT, true)),
        "right" => Some((VK_RIGHT, true)),
        "printscreen" | "prtsc" | "snapshot" => Some((VK_SNAPSHOT, true)),
        "capslock" | "caps" => Some((VK_CAPITAL, false)),
        "minus" | "-" => Some((VK_OEM_MINUS, false)),
        "plus" | "equal" | "=" => Some((VK_OEM_PLUS, false)),
        "comma" | "," => Some((VK_OEM_COMMA, false)),
        "period" | "." => Some((VK_OEM_PERIOD, false)),
        "slash" | "/" => Some((VK_OEM_2, false)),
        "backslash" | "\\" => Some((VK_OEM_5, false)),
        "semicolon" | ";" => Some((VK_OEM_1, false)),
        "[" => Some((VK_OEM_4, false)),
        "]" => Some((VK_OEM_6, false)),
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

#[cfg(all(test, windows))]
pub fn is_valid_key_combo(combo: &str) -> bool {
    let parts: Vec<&str> = combo
        .split('+')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    !parts.is_empty() && parts.iter().all(|p| parse_vk(p).is_some())
}

pub fn press_key_combo(combo: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        let parts: Vec<&str> = combo
            .split('+')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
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
                for _ in 0..50 {
                    send_vk(VK_VOLUME_DOWN, false, true);
                    send_vk(VK_VOLUME_DOWN, true, true);
                    std::thread::sleep(std::time::Duration::from_millis(3));
                }
                let up_steps = (target + 1) / 2;
                for _ in 0..up_steps {
                    send_vk(VK_VOLUME_UP, false, true);
                    send_vk(VK_VOLUME_UP, true, true);
                    std::thread::sleep(std::time::Duration::from_millis(3));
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
            let handle = GetClipboardData(13u32)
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
            return Err(format!(
                "ShellExecuteW failed ({}) for '{}'",
                h.0 as isize, target
            ));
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
    let special_dir = match q.as_str() {
        "downloads" | "tai xuong" | "thu muc tai xuong" => dirs::download_dir(),
        "desktop" | "man hinh chinh" => dirs::desktop_dir(),
        "documents" | "tai lieu" | "thu muc tai lieu" => dirs::document_dir(),
        _ => None,
    };
    if let Some(dir) = special_dir {
        if dir.exists() {
            shell_open(&dir.to_string_lossy(), args)?;
            return Ok(format!("Đã mở thư mục {}", dir.display()));
        }
    }

    // Focus already-running single-instance desktop apps immediately
    if matches!(
        q.as_str(),
        "zalo" | "telegram" | "discord" | "spotify" | "steam" | "teams" | "microsoft teams"
    ) {
        if let Some(win) = find_window_by_query(&q) {
            focus_window_hwnd(win.hwnd);
            return Ok(format!("Đã đưa {} ra phía trước.", win.title));
        }
    }

    let alias = match q.as_str() {
        "chrome" | "google chrome" | "trinh duyet" => Some("chrome.exe"),
        "edge" | "microsoft edge" => Some("msedge.exe"),
        "notepad" | "ghi chu" => Some("notepad.exe"),
        "calc" | "calculator" | "may tinh" => Some("calc.exe"),
        "explorer" | "file explorer" | "my computer" | "thu muc" => Some("explorer.exe"),
        "cmd" | "command prompt" => Some("cmd.exe"),
        "powershell" => Some("powershell.exe"),
        "terminal" | "windows terminal" | "wt" => Some("wt.exe"),
        "vscode" | "vs code" | "code" | "visual studio code" => Some("code.cmd"),
        "cursor" => Some("cursor.cmd"),
        "taskmgr" | "task manager" => Some("taskmgr.exe"),
        "paint" | "mspaint" => Some("mspaint.exe"),
        "settings" | "cai dat" => Some("ms-settings:"),
        "control panel" | "bang dieu khien" => Some("control.exe"),
        "snipping tool" | "cong cu chup man hinh" => Some("ms-screenclip:"),
        "microsoft store" | "store" => Some("ms-windows-store:"),
        "word" => Some("winword.exe"),
        "excel" => Some("excel.exe"),
        "powerpoint" => Some("powerpnt.exe"),
        "outlook" => Some("outlook.exe"),
        "spotify" => Some("spotify:"),
        "discord" => Some("discord:"),
        "telegram" => Some("tg:"),
        "steam" => Some("steam://open/main"),
        "teams" | "microsoft teams" => Some("msteams:"),
        "notion" => Some("notion:"),
        "obsidian" => Some("obsidian:"),
        _ => None,
    };
    if let Some(target) = alias {
        if shell_open(target, args).is_ok() {
            return Ok(format!("Đã mở {target}"));
        }
    }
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
                return Ok(format!(
                    "Đã mở {}",
                    lnk.file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or(raw_name)
                ));
            }
        }
    }
    if shell_open(raw_name, args).is_ok() {
        return Ok(format!("Đã mở {raw_name}"));
    }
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
                return Ok(format!(
                    "Đã mở {}",
                    if name.is_empty() { raw_name } else { &name }
                ));
            }
        }
    }
    Err(format!("Không tìm thấy ứng dụng '{raw_name}'."))
}

pub fn system_power(action: &str, delay_seconds: Option<u32>) -> Result<serde_json::Value, String> {
    #[cfg(windows)]
    {
        let act = action.trim().to_lowercase();
        let hidden_run = |exe: &str, args: &[&str]| -> Result<std::process::Output, String> {
            let mut cmd = Command::new(exe);
            cmd.args(args);
            cmd.creation_flags(0x0800_0000);
            cmd.output().map_err(|e| format!("Không chạy được {exe}: {e}"))
        };
        match act.as_str() {
            "lock" => {
                let out = hidden_run("rundll32.exe", &["user32.dll,LockWorkStation"])?;
                if !out.status.success() {
                    return Err("Không thể khóa màn hình Windows.".into());
                }
                Ok(serde_json::json!({
                    "ok": true,
                    "action": "lock",
                    "message": "Đã khóa màn hình Windows."
                }))
            }
            "sleep" => {
                let ps = "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.Application]::SetSuspendState([System.Windows.Forms.PowerState]::Suspend, $false, $false)";
                let out = hidden_run("powershell.exe", &["-NoProfile", "-WindowStyle", "Hidden", "-Command", ps])?;
                if !out.status.success() {
                    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    return Err(if err.is_empty() {
                        "Không thể đưa máy vào chế độ ngủ.".into()
                    } else {
                        err
                    });
                }
                Ok(serde_json::json!({
                    "ok": true,
                    "action": "sleep",
                    "message": "Đã đưa máy vào chế độ ngủ (Sleep)."
                }))
            }
            "hibernate" => {
                let out = hidden_run("shutdown.exe", &["/h"])?;
                if !out.status.success() {
                    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    return Err(if err.is_empty() {
                        "Không thể đưa máy vào chế độ ngủ đông (có thể máy chưa bật Hibernate).".into()
                    } else {
                        err
                    });
                }
                Ok(serde_json::json!({
                    "ok": true,
                    "action": "hibernate",
                    "message": "Đã đưa máy vào chế độ ngủ đông (Hibernate)."
                }))
            }
            "shutdown" => {
                let delay = delay_seconds.unwrap_or(15).min(86_400);
                let t_str = delay.to_string();
                let out = hidden_run("shutdown.exe", &["/s", "/t", &t_str])?;
                if !out.status.success() {
                    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    return Err(if err.is_empty() {
                        "Không thể lên lịch tắt máy.".into()
                    } else {
                        err
                    });
                }
                Ok(serde_json::json!({
                    "ok": true,
                    "action": "shutdown",
                    "delaySeconds": delay,
                    "message": format!("Đã lên lịch tắt máy sau {delay} giây.")
                }))
            }
            "restart" => {
                let delay = delay_seconds.unwrap_or(15).min(86_400);
                let t_str = delay.to_string();
                let out = hidden_run("shutdown.exe", &["/r", "/t", &t_str])?;
                if !out.status.success() {
                    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    return Err(if err.is_empty() {
                        "Không thể lên lịch khởi động lại máy.".into()
                    } else {
                        err
                    });
                }
                Ok(serde_json::json!({
                    "ok": true,
                    "action": "restart",
                    "delaySeconds": delay,
                    "message": format!("Đã lên lịch khởi động lại máy sau {delay} giây.")
                }))
            }
            "sign_out" | "logoff" => {
                let out = hidden_run("shutdown.exe", &["/l"])?;
                if !out.status.success() {
                    return Err("Không thể đăng xuất Windows.".into());
                }
                Ok(serde_json::json!({
                    "ok": true,
                    "action": "sign_out",
                    "message": "Đã gửi lệnh đăng xuất Windows."
                }))
            }
            "cancel_shutdown" => {
                let out = hidden_run("shutdown.exe", &["/a"])?;
                let code = out.status.code().unwrap_or(-1);
                if out.status.success() {
                    Ok(serde_json::json!({
                        "ok": true,
                        "action": "cancel_shutdown",
                        "hadPending": true,
                        "message": "Đã hủy lịch tắt máy / khởi động lại."
                    }))
                } else if code == 1116 {
                    Ok(serde_json::json!({
                        "ok": true,
                        "action": "cancel_shutdown",
                        "hadPending": false,
                        "message": "Hiện không có lịch tắt máy nào đang chờ."
                    }))
                } else {
                    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    Err(if err.is_empty() {
                        format!("Không thể hủy lịch tắt máy (mã lỗi {code}).")
                    } else {
                        err
                    })
                }
            }
            _ => Err(format!("Lệnh nguồn hệ thống không hợp lệ: {action}")),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (action, delay_seconds);
        Err("Windows only".into())
    }
}
