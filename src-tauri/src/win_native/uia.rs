use super::capture::build_interactive_uia_condition;
use super::desktop::{
    focus_hwnd, get_foreground_window_title, is_browser_window_title, list_windows,
    mouse_action_screen_px, press_key_combo, strip_invisible_chars, tab_title_matches,
};
use super::{MarkedElement, WindowInfo};
use serde::{Deserialize, Serialize};

#[cfg(windows)]
use windows::core::{BSTR, VARIANT};
#[cfg(windows)]
use windows::Win32::Foundation::HWND;
#[cfg(windows)]
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
#[cfg(windows)]
use windows::Win32::UI::Accessibility::{
    CUIAutomation, ExpandCollapseState_Expanded, IUIAutomation,
    IUIAutomationExpandCollapsePattern, IUIAutomationInvokePattern,
    IUIAutomationSelectionItemPattern, IUIAutomationTogglePattern, IUIAutomationValuePattern,
    TreeScope_Descendants, UIA_ButtonControlTypeId, UIA_ControlTypePropertyId,
    UIA_ExpandCollapsePatternId, UIA_InvokePatternId, UIA_SelectionItemPatternId,
    UIA_TabItemControlTypeId, UIA_TogglePatternId, UIA_ValuePatternId,
};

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

/// Vercel agent-desktop style headless background execution using Windows UIA Control Patterns
/// (`Invoke`, `Toggle`, `SelectionItem`, `ExpandCollapse`, `Value`). Returns `Err("pattern_unavailable")`
/// when the target control requires a headed physical click/keyboard fallback.
pub fn uia_interact_element(
    el_meta: &MarkedElement,
    op: &str,
    value: Option<&str>,
) -> Result<String, String> {
    #[cfg(windows)]
    {
        if el_meta.hwnd == 0 {
            return Err("pattern_unavailable".into());
        }
        unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            let did_init = hr.is_ok();
            let outcome = (|| -> Result<String, String> {
                let auto: IUIAutomation =
                    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                        .map_err(|_| "pattern_unavailable".to_string())?;
                let root = auto
                    .ElementFromHandle(HWND(el_meta.hwnd as *mut _))
                    .map_err(|_| "pattern_unavailable".to_string())?;
                let cond = build_interactive_uia_condition(&auto)
                    .map_err(|_| "pattern_unavailable".to_string())?;
                let found = root
                    .FindAll(TreeScope_Descendants, &cond)
                    .map_err(|_| "pattern_unavailable".to_string())?;
                let len = found.Length().unwrap_or(0).min(260);

                let mut best: Option<(i64, windows::Win32::UI::Accessibility::IUIAutomationElement)> =
                    None;
                for i in 0..len {
                    let Ok(candidate) = found.GetElement(i) else {
                        continue;
                    };
                    let Ok(rect) = candidate.CurrentBoundingRectangle() else {
                        continue;
                    };
                    let cx = rect.left + (rect.right - rect.left) / 2;
                    let cy = rect.top + (rect.bottom - rect.top) / 2;
                    let dx = (cx - el_meta.screen_x) as i64;
                    let dy = (cy - el_meta.screen_y) as i64;
                    let dist2 = dx * dx + dy * dy;

                    let cand_auto = candidate
                        .CurrentAutomationId()
                        .map(|b: BSTR| strip_invisible_chars(&b.to_string()))
                        .unwrap_or_default();
                    let cand_name = candidate
                        .CurrentName()
                        .map(|b: BSTR| strip_invisible_chars(&b.to_string()))
                        .unwrap_or_default();

                    let id_match =
                        !el_meta.automation_id.is_empty() && cand_auto.trim() == el_meta.automation_id;
                    let name_match = !el_meta.name.is_empty() && cand_name.trim() == el_meta.name;

                    if dist2 <= 900 || id_match || (name_match && dist2 <= 10_000) {
                        let penalty = if id_match {
                            dist2 / 4
                        } else if name_match {
                            dist2 / 2
                        } else {
                            dist2 + 400
                        };
                        if best.as_ref().map(|(b, _)| penalty < *b).unwrap_or(true) {
                            best = Some((penalty, candidate));
                        }
                    }
                }

                let Some((_, target)) = best else {
                    return Err("pattern_unavailable".into());
                };

                if op == "set_value" {
                    let val = value.unwrap_or("");
                    if let Ok(vp) = target.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) {
                        if vp.SetValue(&BSTR::from(val)).is_ok() {
                            return Ok("uia_set_value".into());
                        }
                    }
                    return Err("pattern_unavailable".into());
                }

                if let Ok(inv) =
                    target.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                {
                    if inv.Invoke().is_ok() {
                        return Ok("uia_invoke".into());
                    }
                }
                if let Ok(tog) =
                    target.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                {
                    if tog.Toggle().is_ok() {
                        return Ok("uia_toggle".into());
                    }
                }
                if let Ok(sel) = target.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                    UIA_SelectionItemPatternId,
                ) {
                    if sel.Select().is_ok() {
                        return Ok("uia_select".into());
                    }
                }
                if let Ok(exp) = target.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                    UIA_ExpandCollapsePatternId,
                ) {
                    let expanded = exp
                        .CurrentExpandCollapseState()
                        .map(|s| s == ExpandCollapseState_Expanded)
                        .unwrap_or(false);
                    let res = if expanded { exp.Collapse() } else { exp.Expand() };
                    if res.is_ok() {
                        return Ok("uia_expand".into());
                    }
                }
                Err("pattern_unavailable".into())
            })();
            if did_init {
                CoUninitialize();
            }
            outcome
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (el_meta, op, value);
        Err("pattern_unavailable".into())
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
        if !q.is_empty()
            && q != "microsoft edge"
            && q != "google chrome"
            && q != "edge"
            && q != "chrome"
        {
            let tabs = uia_list_browser_tabs();
            if let Some(hit) = tabs.into_iter().find(|t| tab_title_matches(&t.title, target)) {
                focus_hwnd(HWND(hit.hwnd as *mut _));
                std::thread::sleep(std::time::Duration::from_millis(90));
                let _ = mouse_action_screen_px("click", hit.cx, hit.cy, "left", 0)?;
                std::thread::sleep(std::time::Duration::from_millis(100));
                press_key_combo("ctrl+w")?;
                return Ok(format!("Đã đóng tab [{}] {}", hit.browser, hit.title));
            }
            if let Some(bw) = list_windows()
                .into_iter()
                .find(|w| is_browser_window_title(&w.title) && tab_title_matches(&w.title, target))
            {
                focus_hwnd(HWND(bw.hwnd as *mut _));
                std::thread::sleep(std::time::Duration::from_millis(90));
                press_key_combo("ctrl+w")?;
                return Ok(format!(
                    "Đã đóng tab đang hoạt động '{}' (Ctrl+W, không đóng cả cửa sổ).",
                    bw.title
                ));
            }
            return Err(format!("Không tìm thấy tab trình duyệt nào khớp với '{target}'."));
        }
        if let Some(bw) = list_windows()
            .into_iter()
            .find(|w| is_browser_window_title(&w.title))
        {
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
                                if nl.starts_with("next")
                                    || nl.contains("next (shift+n)")
                                    || nl.starts_with("tiếp theo")
                                    || nl.contains("video tiếp theo")
                                {
                                    if let Ok(rect) = el.CurrentBoundingRectangle() {
                                        let w = rect.right - rect.left;
                                        let h = rect.bottom - rect.top;
                                        if w >= 12 && h >= 12 {
                                            let _ = mouse_action_screen_px(
                                                "click",
                                                rect.left + w / 2,
                                                rect.top + h / 2,
                                                "left",
                                                0,
                                            );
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

/// Compact <180-token Windows desktop state snapshot injected into every LLM turn.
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
            if m.title.is_empty() {
                "(không rõ)"
            } else {
                &m.title
            },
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
        if wins.is_empty() {
            "  (trống)".into()
        } else {
            wins.join("\n")
        },
        tabs_section,
        media_line,
        if ext_connected {
            "ĐÃ KẾT NỐI"
        } else {
            "CHƯA CÀI (dùng Windows UIA native để đóng/chuyển tab!)"
        }
    )
}
