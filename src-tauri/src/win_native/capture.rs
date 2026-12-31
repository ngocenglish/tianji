use super::desktop::{get_foreground_window_title, get_screen_bounds, strip_invisible_chars};
use super::MarkedElement;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use image::codecs::jpeg::JpegEncoder;
use image::{imageops::FilterType, Rgb, RgbImage};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;

#[cfg(windows)]
use windows::core::BSTR;
#[cfg(windows)]
use windows::Win32::Foundation::HWND;
#[cfg(windows)]
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
};
#[cfg(windows)]
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
#[cfg(windows)]
use windows::Win32::System::SystemInformation::{
    GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
#[cfg(windows)]
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, TreeScope_Descendants,
    UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId, UIA_ComboBoxControlTypeId,
    UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_HyperlinkControlTypeId,
    UIA_ListItemControlTypeId, UIA_MenuItemControlTypeId, UIA_RadioButtonControlTypeId,
    UIA_TabItemControlTypeId, UIA_TreeItemControlTypeId,
};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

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
                                if w >= 12
                                    && h >= 10
                                    && rect.left < sw
                                    && rect.top < sh
                                    && rect.right > 0
                                    && rect.bottom > 0
                                {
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
                biHeight: -sh,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0u8; (sw * sh * 4) as usize];
        GetDIBits(
            hdc_mem,
            hbm,
            0,
            sh as u32,
            Some(bgra.as_mut_ptr() as *mut _),
            &mut bi,
            DIB_RGB_COLORS,
        );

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
