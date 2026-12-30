use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static MEDIA_DUCKED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MediaSessionInfo {
    pub app_id: String,
    pub title: String,
    pub artist: String,
    pub status: String,
    pub is_playing: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaControlOutcome {
    pub ok: bool,
    pub action: String,
    pub changed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<MediaSessionInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<MediaSessionInfo>,
    pub detail: String,
}

#[cfg(windows)]
fn read_session_info(
    session: &windows::Media::Control::GlobalSystemMediaTransportControlsSession,
) -> Option<MediaSessionInfo> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
    let app_id = session
        .SourceAppUserModelId()
        .map(|h| h.to_string())
        .unwrap_or_default();
    let playback_status = session
        .GetPlaybackInfo()
        .ok()
        .and_then(|info| info.PlaybackStatus().ok())
        .unwrap_or(Status::Closed);
    let (status, is_playing) = match playback_status {
        Status::Playing => ("playing", true),
        Status::Paused => ("paused", false),
        Status::Stopped => ("stopped", false),
        Status::Changing => ("changing", false),
        Status::Opened => ("opened", false),
        _ => ("closed", false),
    };
    let (title, artist) = session
        .TryGetMediaPropertiesAsync()
        .ok()
        .and_then(|op| op.get().ok())
        .map(|props| {
            let t = props.Title().map(|h| h.to_string()).unwrap_or_default();
            let a = props.Artist().map(|h| h.to_string()).unwrap_or_default();
            (t, a)
        })
        .unwrap_or_default();

    Some(MediaSessionInfo {
        app_id,
        title: title.trim().to_string(),
        artist: artist.trim().to_string(),
        status: status.to_string(),
        is_playing,
    })
}

#[cfg(windows)]
fn pick_best_session(
    mgr: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager,
) -> Option<windows::Media::Control::GlobalSystemMediaTransportControlsSession> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
    if let Ok(sessions) = mgr.GetSessions() {
        // Prefer any actively Playing session first
        if let Ok(count) = sessions.Size() {
            for i in 0..count {
                if let Ok(s) = sessions.GetAt(i) {
                    if let Ok(info) = s.GetPlaybackInfo() {
                        if info.PlaybackStatus().ok() == Some(Status::Playing) {
                            return Some(s);
                        }
                    }
                }
            }
        }
    }
    mgr.GetCurrentSession().ok()
}

pub fn get_now_playing() -> Option<MediaSessionInfo> {
    #[cfg(windows)]
    {
        use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager;
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
        unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            let did_init = hr.is_ok();
            let out = (|| {
                let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                    .ok()?
                    .get()
                    .ok()?;
                let session = pick_best_session(&mgr)?;
                read_session_info(&session)
            })();
            if did_init {
                CoUninitialize();
            }
            out
        }
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn is_media_playing() -> bool {
    get_now_playing().map(|m| m.is_playing).unwrap_or(false)
}

#[cfg(windows)]
fn control_media_quick(pause: bool) -> bool {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let did_init = hr.is_ok();
        let ok = (|| -> Option<bool> {
            let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .ok()?
                .get()
                .ok()?;
            let session = pick_best_session(&mgr)?;
            if pause {
                session.TryPauseAsync().ok()?.get().ok()
            } else {
                session.TryPlayAsync().ok()?.get().ok()
            }
        })()
        .unwrap_or(false);
        if did_init {
            CoUninitialize();
        }
        ok
    }
}

/// Siri / Google Assistant style auto media ducking:
/// pauses playing YouTube/music while listening for a voice command so speaker audio never bleeds into the mic.
pub fn duck_media_for_listening() -> bool {
    #[cfg(windows)]
    {
        if is_media_playing() && control_media_quick(true) {
            MEDIA_DUCKED.store(true, Ordering::SeqCst);
            return true;
        }
        false
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn restore_media_after_listening(should_resume: bool) {
    let was_ducked = MEDIA_DUCKED.swap(false, Ordering::SeqCst);
    #[cfg(windows)]
    {
        if was_ducked && should_resume {
            let _ = control_media_quick(false);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (was_ducked, should_resume);
    }
}

pub fn control_media(action: &str) -> Result<MediaControlOutcome, String> {
    #[cfg(windows)]
    {
        use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager;
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

        let act = action.to_lowercase();
        let before = get_now_playing();
        let invoked = unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            let did_init = hr.is_ok();
            let res = (|| -> Result<bool, String> {
                let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                    .map_err(|e| format!("GSMTC RequestAsync failed: {e}"))?
                    .get()
                    .map_err(|e| format!("GSMTC get failed: {e}"))?;
                let session = pick_best_session(&mgr)
                    .ok_or_else(|| "Không có phiên phát nhạc/video nào đang mở trên Windows.".to_string())?;
                let ok = match act.as_str() {
                    "play_pause" => session
                        .TryTogglePlayPauseAsync()
                        .map_err(|e| e.to_string())?
                        .get()
                        .unwrap_or(false),
                    "play" => session
                        .TryPlayAsync()
                        .map_err(|e| e.to_string())?
                        .get()
                        .unwrap_or(false),
                    "pause" => session
                        .TryPauseAsync()
                        .map_err(|e| e.to_string())?
                        .get()
                        .unwrap_or(false),
                    "next_track" | "next" => session
                        .TrySkipNextAsync()
                        .map_err(|e| e.to_string())?
                        .get()
                        .unwrap_or(false),
                    "prev_track" | "prev" | "previous" => session
                        .TrySkipPreviousAsync()
                        .map_err(|e| e.to_string())?
                        .get()
                        .unwrap_or(false),
                    _ => return Err(format!("Unsupported GSMTC action: {act}")),
                };
                Ok(ok)
            })();
            if did_init {
                CoUninitialize();
            }
            res
        }?;

        std::thread::sleep(Duration::from_millis(420));
        let after = get_now_playing();
        let changed = match (&before, &after) {
            (Some(b), Some(a)) => b.title != a.title || b.status != a.status,
            (None, Some(_)) | (Some(_), None) => true,
            (None, None) => false,
        };
        let detail = if changed {
            let title = after
                .as_ref()
                .map(|a| format!("{} [{}]", a.title, a.status))
                .unwrap_or_default();
            format!("Đã xác nhận thay đổi trạng thái phát: {title}")
        } else {
            format!("Đã gửi lệnh '{act}' (invoked={invoked}) nhưng tiêu đề/trạng thái chưa đổi.")
        };

        Ok(MediaControlOutcome {
            ok: invoked || changed,
            action: act,
            changed,
            before,
            after,
            detail,
        })
    }
    #[cfg(not(windows))]
    {
        let _ = action;
        Err("Windows only".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn live_test_gsmtc_read() {
        let info = get_now_playing();
        println!("GSMTC now playing: {:?}", info);
    }
}
