mod audio_dsp;
mod config;
mod db;
mod ext_bridge;
mod hardware;
mod intents;
mod interpreter;
mod llm;
mod media_session;
mod native_audio;
mod safety;
mod stt;
mod tools;
mod tts;
mod util;
mod win_native;
mod youtube;

use config::{
    female_voice_catalog, load_config, save_config, StoredConfig, TianjiConfig, TianjiConfigUpdate,
    VoiceCatalogItem,
};
use db::{Database, MemoryOverview, TelemetrySummary};
use ext_bridge::ExtensionBridge;
use hardware::{detect_hardware_profile, HardwareProfile};
use media_session::MediaSessionInfo;
use native_audio::{list_audio_inputs, AudioInputDevice, NativeAudioController};
use llm::{
    create_live_session, get_local_ollama_status, pull_local_ollama_model, run_text_turn,
    test_anthropic_connection, test_gemini_connection, test_openai_connection,
    translate_to_vietnamese, LiveSessionCredentials, LocalOllamaStatus, LlmState,
    OpenAITestResult, TextCommandFallbackResult, OLLAMA_OPENAI_BASE_URL,
};
use safety::{SafetyController, SafetyStatus};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use stt::{install_universal_cpu_stt, LocalSttStatus, SttManager};
use tauri::menu::{MenuBuilder, MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, RunEvent, State};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tools::{execute_tool, ToolContext, ToolExecutionResult};
use tts::{synthesize_edge_speech, SpeechSynthesisResult};

#[derive(Debug, Clone, Deserialize)]
pub struct InteractiveRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Default)]
pub struct HitTestState {
    pub rects: Vec<InteractiveRect>,
    pub force_capture: bool,
    pub currently_ignoring: bool,
}

pub struct AppState {
    pub config: Arc<Mutex<StoredConfig>>,
    pub db: Arc<Database>,
    pub safety: Arc<SafetyController>,
    pub ext: Arc<ExtensionBridge>,
    pub stt: Arc<SttManager>,
    pub native_audio: Arc<NativeAudioController>,
    pub llm: Arc<LlmState>,
    pub tool_ctx: Arc<ToolContext>,
    pub hit_test: Arc<Mutex<HitTestState>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenFrameDto {
    pub base64: String,
    pub byte_length: usize,
    pub width: u32,
    pub height: u32,
    pub hash: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoundsDto {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SimpleResult {
    pub ok: bool,
    pub message: String,
}

#[tauri::command]
fn get_config(state: State<'_, AppState>) -> TianjiConfig {
    state.config.lock().map(|g| g.to_public()).unwrap_or_else(|_| StoredConfig::default().to_public())
}

#[tauri::command]
fn save_config_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    update: TianjiConfigUpdate,
) -> Result<TianjiConfig, String> {
    let public = {
        let mut g = state.config.lock().map_err(|_| "Config lock poisoned")?;
        let auto_launch_update = update.auto_launch;
        let neural_update = update.neural_audio_filter;
        g.apply_update(update);
        if let Some(enabled) = neural_update {
            state.native_audio.set_neural_filter(enabled);
        }
        save_config(&g)?;
        if let Some(enable) = auto_launch_update {
            let mgr = app.autolaunch();
            if enable {
                let _ = mgr.enable();
            } else {
                let _ = mgr.disable();
            }
        }
        g.to_public()
    };
    let _ = app.emit("config:updated", &public);
    Ok(public)
}

#[tauri::command]
async fn create_live_session_cmd(state: State<'_, AppState>) -> Result<LiveSessionCredentials, String> {
    let cfg = state.config.lock().map(|g| g.clone()).map_err(|_| "Config lock poisoned")?;
    create_live_session(&cfg).await
}

#[tauri::command]
fn list_voices() -> Vec<VoiceCatalogItem> {
    female_voice_catalog()
}

#[tauri::command]
async fn synthesize_speech_cmd(
    state: State<'_, AppState>,
    text: String,
    voice_override: Option<String>,
    voice_style_override: Option<String>,
) -> Result<SpeechSynthesisResult, String> {
    let (cfg_voice, cfg_voice_style) = state
        .config
        .lock()
        .map(|g| (g.voice.clone(), g.voice_style.clone()))
        .unwrap_or_else(|_| (config::DEFAULT_VOICE.into(), "guofeng_zh".into()));
    let voice = voice_override.unwrap_or(cfg_voice);
    let voice_style = voice_style_override.unwrap_or(cfg_voice_style);
    synthesize_edge_speech(&text, &voice, &voice_style).await
}

#[tauri::command]
async fn send_text_turn_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    text: String,
    include_screen: Option<bool>,
) -> Result<TextCommandFallbackResult, String> {
    let cfg = state.config.lock().map(|g| g.clone()).map_err(|_| "Config lock poisoned")?;
    run_text_turn(
        &app,
        &state.llm,
        &state.tool_ctx,
        &cfg,
        &text,
        include_screen.unwrap_or(false),
    )
    .await
}

#[tauri::command]
async fn translate_to_vietnamese_cmd(
    state: State<'_, AppState>,
    zh_text: String,
) -> Result<String, String> {
    let cfg = state.config.lock().map(|g| g.clone()).map_err(|_| "Config lock poisoned")?;
    translate_to_vietnamese(&cfg, &zh_text).await
}

#[tauri::command]
async fn test_gemini_connection_cmd(state: State<'_, AppState>) -> Result<OpenAITestResult, String> {
    let cfg = state.config.lock().map(|g| g.clone()).map_err(|_| "Config lock poisoned")?;
    Ok(test_gemini_connection(&cfg.effective_gemini_key(), &cfg.gemini_model).await)
}

#[tauri::command]
async fn test_openai_connection_cmd(state: State<'_, AppState>) -> Result<OpenAITestResult, String> {
    let cfg = state.config.lock().map(|g| g.clone()).map_err(|_| "Config lock poisoned")?;
    Ok(test_openai_connection(
        &cfg.openai_base_url,
        &cfg.effective_openai_key(),
        &cfg.openai_model,
    )
    .await)
}

#[tauri::command]
async fn test_anthropic_connection_cmd(
    state: State<'_, AppState>,
) -> Result<OpenAITestResult, String> {
    let cfg = state.config.lock().map(|g| g.clone()).map_err(|_| "Config lock poisoned")?;
    Ok(test_anthropic_connection(
        &cfg.anthropic_base_url,
        &cfg.effective_anthropic_key(),
        &cfg.anthropic_model,
    )
    .await)
}

#[tauri::command]
fn get_hardware_profile_cmd() -> HardwareProfile {
    detect_hardware_profile()
}

#[tauri::command]
async fn install_universal_stt_cmd(app: AppHandle) -> Result<SimpleResult, String> {
    match install_universal_cpu_stt(&app).await {
        Ok(msg) => Ok(SimpleResult { ok: true, message: msg }),
        Err(e) => Ok(SimpleResult { ok: false, message: e }),
    }
}

#[tauri::command]
async fn get_local_ollama_status_cmd(state: State<'_, AppState>) -> Result<LocalOllamaStatus, String> {
    let model = state
        .config
        .lock()
        .map(|g| g.local_model.clone())
        .unwrap_or_else(|_| config::DEFAULT_LOCAL_MODEL.into());
    Ok(get_local_ollama_status(&model).await)
}

#[tauri::command]
async fn pull_local_ollama_model_cmd(app: AppHandle, model: String) -> Result<SimpleResult, String> {
    match pull_local_ollama_model(&app, &model).await {
        Ok(message) => Ok(SimpleResult { ok: true, message }),
        Err(message) => Ok(SimpleResult { ok: false, message }),
    }
}

#[tauri::command]
async fn test_local_ollama_connection_cmd(
    state: State<'_, AppState>,
) -> Result<OpenAITestResult, String> {
    let model = state
        .config
        .lock()
        .map(|g| g.local_model.clone())
        .unwrap_or_else(|_| config::DEFAULT_LOCAL_MODEL.into());
    Ok(test_openai_connection(OLLAMA_OPENAI_BASE_URL, "", &model).await)
}

#[tauri::command]
fn get_local_stt_status_cmd(state: State<'_, AppState>) -> LocalSttStatus {
    let cfg = state.config.lock().map(|g| g.clone()).unwrap_or_default();
    state.stt.get_status(&cfg)
}

#[tauri::command]
fn list_audio_inputs_cmd() -> Vec<AudioInputDevice> {
    list_audio_inputs()
}

#[tauri::command]
fn start_native_audio_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    mode: String,
    device_name: Option<String>,
) -> Result<(), String> {
    let (dev, neural) = {
        let g = state.config.lock().map_err(|_| "Config lock poisoned")?;
        (
            device_name.unwrap_or_else(|| g.mic_device_id.clone()),
            g.neural_audio_filter,
        )
    };
    state.native_audio.start(
        app,
        &dev,
        &mode,
        neural,
        state.config.clone(),
        state.stt.clone(),
        state.db.clone(),
    )
}

#[tauri::command]
fn stop_native_audio_cmd(state: State<'_, AppState>) {
    state.native_audio.stop();
}

#[tauri::command]
fn set_audio_mode_cmd(state: State<'_, AppState>, mode: String) {
    state.native_audio.set_mode(&mode);
}

#[tauri::command]
fn set_tts_speaking_cmd(state: State<'_, AppState>, speaking: bool) {
    state.native_audio.set_tts_speaking(speaking);
}

#[tauri::command]
fn get_now_playing_cmd() -> Option<MediaSessionInfo> {
    media_session::get_now_playing()
}

#[tauri::command]
async fn duck_media_cmd() -> bool {
    tokio::task::spawn_blocking(media_session::duck_media_for_listening)
        .await
        .unwrap_or(false)
}

#[tauri::command]
async fn restore_media_cmd(resume: bool) {
    let _ = tokio::task::spawn_blocking(move || {
        media_session::restore_media_after_listening(resume);
    })
    .await;
}

#[tauri::command]
fn get_telemetry_summary_cmd(state: State<'_, AppState>) -> TelemetrySummary {
    state.db.get_telemetry_summary()
}

#[tauri::command]
async fn get_memory_overview_cmd(state: State<'_, AppState>) -> Result<MemoryOverview, String> {
    let fact_count = state.db.list_memories(200).map(|v| v.len()).unwrap_or(0);
    let routine_names = state
        .db
        .list_routines()
        .map(|v| v.into_iter().map(|r| r.name).collect())
        .unwrap_or_default();
    let cdp_url = ext_bridge::check_cdp_available().await;
    Ok(MemoryOverview {
        fact_count,
        routine_names,
        cdp_connected: cdp_url.is_some(),
        cdp_url,
        extension_connected: state.ext.is_connected(),
    })
}

#[tauri::command]
fn launch_debug_browser_cmd() -> SimpleResult {
    match ext_bridge::launch_debug_browser() {
        Ok(msg) => SimpleResult { ok: true, message: msg },
        Err(e) => SimpleResult { ok: false, message: e },
    }
}

#[tauri::command]
fn open_extension_folder_cmd() -> SimpleResult {
    match ext_bridge::open_extension_folder() {
        Ok(p) => SimpleResult {
            ok: true,
            message: format!("Đã mở thư mục extension: {p}"),
        },
        Err(e) => SimpleResult { ok: false, message: e },
    }
}

#[tauri::command]
fn reset_chat_history_cmd(state: State<'_, AppState>) {
    state.llm.reset_history();
}

#[tauri::command]
async fn capture_screen_frame_cmd() -> Result<ScreenFrameDto, String> {
    let res = tokio::task::spawn_blocking(|| win_native::capture_screen_context(false))
        .await
        .map_err(|e| e.to_string())??;
    Ok(ScreenFrameDto {
        base64: res.base64,
        byte_length: res.byte_length,
        width: res.width,
        height: res.height,
        hash: res.hash,
    })
}

#[tauri::command]
async fn execute_tool_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    args: Value,
) -> Result<ToolExecutionResult, String> {
    let confirm = state
        .config
        .lock()
        .map(|g| g.confirm_sensitive_actions)
        .unwrap_or(true);
    Ok(execute_tool(&app, &state.tool_ctx, confirm, &name, &args).await)
}

#[tauri::command]
fn set_ignore_mouse_events_cmd(app: AppHandle, state: State<'_, AppState>, ignore: bool) {
    if let Ok(mut ht) = state.hit_test.lock() {
        ht.force_capture = !ignore;
        ht.currently_ignoring = ignore;
    }
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_ignore_cursor_events(ignore);
    }
}

#[tauri::command]
fn update_interactive_rects(state: State<'_, AppState>, rects: Vec<InteractiveRect>) {
    if let Ok(mut ht) = state.hit_test.lock() {
        ht.rects = rects;
    }
}

#[tauri::command]
fn respond_confirmation_cmd(state: State<'_, AppState>, id: String, approved: bool) {
    state.safety.resolve_confirm(&id, approved);
}

#[tauri::command]
fn reset_safety_cmd(state: State<'_, AppState>) -> SafetyStatus {
    state.safety.reset()
}

#[tauri::command]
fn trip_kill_switch_cmd(app: AppHandle, state: State<'_, AppState>, reason: String) -> SafetyStatus {
    let st = state.safety.trip(&reason);
    let _ = app.emit("safety:killed", &st);
    st
}

#[tauri::command]
fn get_screen_bounds_cmd() -> BoundsDto {
    let (x, y, width, height) = win_native::get_screen_bounds();
    BoundsDto { x, y, width, height }
}

#[tauri::command]
fn hide_overlay_cmd(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
}

#[tauri::command]
fn show_overlay_cmd(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
    }
}

#[tauri::command]
fn quit_app_cmd(app: AppHandle, state: State<'_, AppState>) {
    state.native_audio.stop();
    state.stt.shutdown();
    app.exit(0);
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let show_item = MenuItemBuilder::with_id("open_drawer", "Mở / Thu bảng điều khiển").build(app)?;
    let listen_item = MenuItemBuilder::with_id("toggle_listen", "Đánh thức / Tạm nghỉ (Alt+Space)").build(app)?;
    let prov_local = MenuItemBuilder::with_id("prov_local", "PC Cục bộ (Ollama · 0đ)").build(app)?;
    let prov_gemini = MenuItemBuilder::with_id("prov_gemini", "Gemini API (Live + Flash)").build(app)?;
    let prov_openai = MenuItemBuilder::with_id("prov_openai", "OpenAI-Compatible (Custom)").build(app)?;
    let prov_anthropic = MenuItemBuilder::with_id("prov_anthropic", "Anthropic Claude (Messages API)").build(app)?;
    let provider_menu = SubmenuBuilder::new(app, "Nguồn trí tuệ AI")
        .item(&prov_local)
        .item(&prov_gemini)
        .item(&prov_openai)
        .item(&prov_anthropic)
        .build()?;
    let ext_item = MenuItemBuilder::with_id("open_ext", "Mở thư mục Extension Chrome").build(app)?;
    let kill_item = MenuItemBuilder::with_id("kill_switch", "Phong Ấn Khẩn Cấp (Alt+X)").build(app)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItemBuilder::with_id("quit", "Thoát TianJi").build(app)?;

    let menu = MenuBuilder::new(app)
        .item(&show_item)
        .item(&listen_item)
        .item(&provider_menu)
        .item(&ext_item)
        .item(&sep)
        .item(&kill_item)
        .item(&quit_item)
        .build()?;

    let mut tray = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("TianJi (天机) — Alt+Space")
        .on_menu_event(|app, ev| match ev.id().as_ref() {
            "open_drawer" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                }
                let _ = app.emit("overlay:open-drawer", json!({}));
            }
            "toggle_listen" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                }
                let _ = app.emit("shortcut:toggle-listen", json!({}));
            }
            "prov_local" | "prov_gemini" | "prov_openai" | "prov_anthropic" => {
                let target = match ev.id().as_ref() {
                    "prov_local" => "local_pc",
                    "prov_openai" => "openai_compatible",
                    "prov_anthropic" => "anthropic",
                    _ => "gemini",
                };
                if let Some(state) = app.try_state::<AppState>() {
                    if let Ok(mut g) = state.config.lock() {
                        g.llm_provider = target.to_string();
                        let _ = save_config(&g);
                        let _ = app.emit("config:updated", g.to_public());
                    }
                }
            }
            "open_ext" => {
                let _ = ext_bridge::open_extension_folder();
            }
            "kill_switch" => {
                if let Some(state) = app.try_state::<AppState>() {
                    let st = state.safety.trip("Chủ nhân nhấn Phong Ấn từ khay hệ thống");
                    let _ = app.emit("safety:killed", &st);
                }
            }
            "quit" => {
                if let Some(state) = app.try_state::<AppState>() {
                    state.native_audio.stop();
                    state.stt.shutdown();
                }
                app.exit(0);
            }
            _ => {}
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        tray = tray.icon(icon);
    }
    let _ = tray.build(app)?;
    Ok(())
}

fn spawn_hit_test_loop(app: AppHandle, hit_test: Arc<Mutex<HitTestState>>) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(30));
        let Some(win) = app.get_webview_window("main") else {
            continue;
        };
        if !win.is_visible().unwrap_or(false) {
            continue;
        }
        let (cx, cy) = win_native::get_cursor_pos();
        let outer = win.outer_position().unwrap_or(PhysicalPosition::new(0, 0));
        let rx = (cx - outer.x) as f64;
        let ry = (cy - outer.y) as f64;

        let change = if let Ok(mut ht) = hit_test.lock() {
            let over_rect = ht.rects.iter().any(|r| {
                rx >= r.x && rx <= r.x + r.w && ry >= r.y && ry <= r.y + r.h
            });
            let should_ignore = !(over_rect || ht.force_capture);
            if should_ignore != ht.currently_ignoring {
                ht.currently_ignoring = should_ignore;
                Some(should_ignore)
            } else {
                None
            }
        } else {
            None
        };

        if let Some(ignore) = change {
            let _ = win.set_ignore_cursor_events(ignore);
        }
    });
}

fn spawn_double_esc_watcher(app: AppHandle, safety: Arc<SafetyController>) {
    #[cfg(windows)]
    std::thread::spawn(move || {
        use std::time::Instant;
        use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        let mut was_down = false;
        let mut last_press: Option<Instant> = None;
        loop {
            std::thread::sleep(Duration::from_millis(25));
            let is_down = unsafe { (GetAsyncKeyState(0x1B) as u16 & 0x8000) != 0 };
            if is_down && !was_down {
                let now = Instant::now();
                let is_double = last_press
                    .map(|prev| now.duration_since(prev) <= Duration::from_millis(550))
                    .unwrap_or(false);
                last_press = Some(now);
                if is_double && safety.is_recently_acting() && !safety.is_killed() {
                    let st = safety.trip("Chủ nhân nhấn Esc 2 lần (Skydive dừng khẩn cấp)");
                    let _ = app.emit("safety:killed", &st);
                    last_press = None;
                }
            }
            was_down = is_down;
        }
    });
    #[cfg(not(windows))]
    let _ = (app, safety);
}

pub fn run() {
    win_native::init_dpi_awareness();
    let cfg = load_config();
    let config_arc = Arc::new(Mutex::new(cfg.clone()));
    let db = Arc::new(Database::open_default().expect("Failed to open SQLite DB"));
    let safety = Arc::new(SafetyController::new());
    let ext = Arc::new(ExtensionBridge::new());
    let stt = Arc::new(SttManager::default());
    let native_audio = Arc::new(NativeAudioController::default());
    let llm = Arc::new(LlmState::default());
    let tool_ctx = Arc::new(ToolContext {
        config: config_arc.clone(),
        db: db.clone(),
        safety: safety.clone(),
        ext: ext.clone(),
        last_snapshot_id: Mutex::new(String::new()),
        last_elements: Mutex::new(Vec::new()),
    });
    let hit_test = Arc::new(Mutex::new(HitTestState {
        rects: Vec::new(),
        force_capture: false,
        currently_ignoring: true,
    }));

    let state = AppState {
        config: config_arc,
        db,
        safety: safety.clone(),
        ext: ext.clone(),
        stt: stt.clone(),
        native_audio,
        llm,
        tool_ctx,
        hit_test: hit_test.clone(),
    };

    let bg_boot = std::env::args().any(|a| a == "--background");

    let app = tauri::Builder::default()
        .manage(state)
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.show();
            }
            let _ = app.emit("overlay:open-drawer", json!({}));
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--background"]),
        ))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state != ShortcutState::Pressed {
                        return;
                    }
                    let key_str = shortcut.to_string().to_lowercase();
                    if key_str.contains("space") {
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.show();
                        }
                        let _ = app.emit("shortcut:toggle-listen", json!({}));
                    } else if key_str.contains('x') {
                        if let Some(state) = app.try_state::<AppState>() {
                            let st = state.safety.trip("Chủ nhân nhấn phím tắt Phong Ấn");
                            let _ = app.emit("safety:killed", &st);
                        }
                    }
                })
                .build(),
        )
        .setup(move |app| {
            let handle = app.handle().clone();
            // Position transparent overlay across full primary monitor
            if let Some(win) = app.get_webview_window("main") {
                let (bx, by, bw, bh) = win_native::get_screen_bounds();
                let _ = win.set_position(PhysicalPosition::new(bx, by));
                let _ = win.set_size(PhysicalSize::new(bw as u32, bh as u32));
                let _ = win.set_ignore_cursor_events(true);
                if bg_boot && cfg.start_hidden {
                    let _ = win.hide();
                } else {
                    let _ = win.show();
                }
            }

            // Global hotkeys
            let _ = app.global_shortcut().register("Alt+Space");
            let _ = app.global_shortcut().register("Alt+X");
            let _ = app.global_shortcut().register("Ctrl+Shift+X");

            // System tray
            let _ = setup_tray(&handle);

            // Start Chrome/Edge MV3 Extension WebSocket bridge (127.0.0.1:18179)
            let ext_clone = ext.clone();
            tauri::async_runtime::spawn(async move {
                ext_clone.start_server().await;
            });

            // Start 30ms Win32 click-through hit-test loop & 25ms Skydive Double-Esc watcher
            spawn_hit_test_loop(handle.clone(), hit_test.clone());
            spawn_double_esc_watcher(handle.clone(), safety.clone());

            if bg_boot {
                let _ = handle.emit("app:background-boot", true);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config_cmd,
            create_live_session_cmd,
            list_voices,
            synthesize_speech_cmd,
            send_text_turn_cmd,
            translate_to_vietnamese_cmd,
            test_gemini_connection_cmd,
            test_openai_connection_cmd,
            test_anthropic_connection_cmd,
            get_hardware_profile_cmd,
            install_universal_stt_cmd,
            get_local_ollama_status_cmd,
            pull_local_ollama_model_cmd,
            test_local_ollama_connection_cmd,
            get_local_stt_status_cmd,
            list_audio_inputs_cmd,
            start_native_audio_cmd,
            stop_native_audio_cmd,
            set_audio_mode_cmd,
            set_tts_speaking_cmd,
            get_now_playing_cmd,
            duck_media_cmd,
            restore_media_cmd,
            get_telemetry_summary_cmd,
            get_memory_overview_cmd,
            launch_debug_browser_cmd,
            open_extension_folder_cmd,
            reset_chat_history_cmd,
            capture_screen_frame_cmd,
            execute_tool_cmd,
            set_ignore_mouse_events_cmd,
            update_interactive_rects,
            respond_confirmation_cmd,
            reset_safety_cmd,
            trip_kill_switch_cmd,
            get_screen_bounds_cmd,
            hide_overlay_cmd,
            show_overlay_cmd,
            quit_app_cmd,
        ])
        .build(tauri::generate_context!())
        .expect("Failed to build TianJi v2.0 Tauri app");

    app.run(move |app_handle, event| {
        if let RunEvent::Exit = event {
            if let Some(st) = app_handle.try_state::<AppState>() {
                st.native_audio.stop();
                st.stt.shutdown();
            }
        }
    });
}
