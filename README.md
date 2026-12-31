# TianJi (天机) v2.6

A native Windows personal AI assistant, interactive Guofeng companion, and computer-use agent inspired by **JARVIS**, **OpenAI Skydive**, **AIRI**, and **Open Interpreter**, built on a **Tauri v2 + Rust** stack and styled in **Guofeng Thủy Mặc (国风水墨 — Chinese Ink Wash Painting)**. Designed to run smoothly on **any Windows 10/11 PC** (Intel iGPU, AMD, CPU-only, or NVIDIA GPU) and work with **any LLM model** (OpenAI, Anthropic Claude, Gemini, OpenRouter, DeepSeek, Groq, Ollama, LM Studio, vLLM, reasoning models, compact local models, and text-only models).

---

## Architecture (Production Golden Stack)

```
┌────────────────────────────────────────────────────────────────────────────┐
│  Tauri v2 + WebView2 Desktop Shell  (~15 MB installer · ~55–80 MB RAM)    │
│  • Guofeng 3D Armillary Sphere (Three.js) & Xuan-Paper Scroll Drawer      │
│  • Off-main-thread AudioWorkletNode PCM16 capture + ZCR-assisted VAD      │
│  • 30 ms native Win32 GetCursorPos click-through hit-testing              │
│  • System Tray, Alt+Space wake toggle, Alt+X emergency kill switch        │
└──────────────────────────┬─────────────────────────────────────────────────┘
                           │ Tauri IPC (invoke / events)
┌──────────────────────────▼─────────────────────────────────────────────────┐
│  Native Rust Core (src-tauri/src/)                                         │
│  • win_native/    — Win32 SendInput, COM IUIAutomation BFS, GDI BitBlt    │
│                     + pure-Rust Set-of-Mark [1]..[60] JPEG renderer       │
│  • db.rs          — Embedded SQLite (WAL): memories, routines, telemetry  │
│  • ext_bridge.rs  — Local WebSocket server (127.0.0.1:18179, Origin-checked)│
│                     for Chrome MV3 Extension (+ CDP :9222 fallback)        │
│  • tts.rs         — Native Edge Neural TTS (Sec-MS-GEC WSS, Xiaoxiao)     │
│  • hardware.rs    — Auto-detects CPU/RAM/GPU/VRAM for universal PC tuning   │
│  • stt.rs         — Pure-Rust TinyASR INT4 Vietnamese (`tinyasr_vi`, ~37MB) │
│                     + Zipformer/CUDA Whisper fallback & anti-loop guard     │
│  • llm/           — Universal LLM adapter (OpenAI-Compatible, Anthropic     │
│                     Claude, Gemini, Ollama) with HTTP 400 auto-degrade &    │
│                     prompt-based `<tool_call>` fallback for text-only LLMs  │
│  • tools/         — Modular 25+ Windows/browser tool schemas & executors    │
│  • safety.rs      — Tiered command filter, kill switch & hijack guard     │
└──────────────────────────┬─────────────────────────────────────────────────┘
                           │ ws://127.0.0.1:18179
┌──────────────────────────▼─────────────────────────────────────────────────┐
│  Chrome / Edge MV3 Extension (browser-extension/)                          │
│  • Controls your real logged-in Chrome/Edge tabs & DOM ([data-tj-id])     │
│  • Focus-free YouTube HTML5 <video> / .ytp-next-button playback control   │
└────────────────────────────────────────────────────────────────────────────┘
```

---

## Key Features

- **Ultra-Lightweight Native Desktop Shell** — Migrated from Electron to **Tauri v2 (Rust + WebView2)** with full transparent click-through overlay, global shortcuts (`Alt+Space`, `Alt+X`, `Ctrl+Shift+X`), single-instance lock, and Windows autostart.
- **Native Windows Actuation (Zero PowerShell Daemon)** — Pure-Rust Win32 `SendInput` (full Vietnamese/Chinese Unicode typing), `EnumWindows` / `SetForegroundWindow`, Win32 Unicode clipboard, Start Menu / Desktop `.lnk` app launcher, GDI `BitBlt` screen capture, and COM `IUIAutomation` Set-of-Mark (`[1]`–`[60]`) annotation.
- **Real Browser Automation (Chrome/Edge MV3 Extension)** — Connects directly to your logged-in browser via `ws://127.0.0.1:18179` for reliable YouTube playback control (`next_track`, `play_pause`, `mute_video`, `seek_forward`, `seek_backward`, `fullscreen`), tab management, and React/Vue-safe DOM clicking & typing.
- **Embedded SQLite Persistence** — Stores long-term memories, multi-step routines (`work_mode`, `relax_mode`, `clean_desktop`), latency telemetry, and tool audit logs in `%APPDATA%\TianJi\tianji.db` (WAL mode). Auto-migrates legacy `memory.json` and remains 100% compatible with `config.json`.
- **Siri / Copilot / Google Assistant Architecture**:
  - **Tier-1 On-Device Intent Router (`intents.rs`)** — Resolves clock/date, volume, YouTube playback, media transport, browser tabs, app launching, show desktop, and system info in `<1ms` with zero LLM tokens and zero hallucination.
  - **One-Shot Wake Commands** — Say `"Tiểu Cơ, mở bài Có Mình Và Ta remix"` or `"Tiểu Linh ơi đóng tab YouTube"` in a single breath to execute instantly without waiting for a greeting.
  - **Auto Media Ducking** — Pauses playing YouTube/music via WinRT GSMTC while listening for commands and resumes automatically afterward if the command wasn't a new media action.
  - **Copilot Context Grounding & ASR Self-Healing** — Auto-attaches clipboard previews when referenced and heals minor Vietnamese phonetic slips (`"cờ rôm"` → `Chrome`, `"du túp"` → `YouTube`, `"vê ét cốt"` → `VS Code`).
- **Hardware-Adaptive Free Offline Voice (`sttModel: "tinyasr_vi"`)**:
  - Uses **TinyASR INT4 Vietnamese** (`tinyasr` pure-Rust crate + `TelegramMessenger/TinyASR` `vi.tzf` ~37 MB + `silero_vad.onnx`, verified by SHA-256) as the primary offline STT engine with zero external server processes and automatic punctuation.
  - Supports **Legacy Zipformer-30M**, **CUDA `whisper-server.exe`**, **PhoWhisper**, and **Gemini 3.5 Flash Lite** fallbacks, with hardened anti-loop decoding and repetition filters.
  - Wake phrases (`"Tiểu Cơ"`, `"Tiểu Linh"`, customizable) via native Rust WASAPI `cpal` + RNNoise + pure-Rust Silero VAD.
  - Native Rust **Microsoft Edge Neural TTS** defaulting to **Xiaoxiao (Natural) (Mainland)** (`zh-CN-XiaoxiaoNeural`, female voices only) with strict Pure Chinese (`guofeng_zh`) audio lock and `||VI||` subtitle separation.
- **Universal LLM Compatibility** — Supports **Anthropic Claude** (native Messages API), **OpenAI-Compatible** with 1-click presets (**OpenAI, OpenRouter, DeepSeek, Groq, LM Studio, Ollama, vLLM**), **Local PC (Ollama)**, and **Google Gemini** (configurable model + 404 fallback). Automatically handles reasoning models (`o1`/`o3`/`DeepSeek-R1`/`QwQ`), prunes toolsets to 12 core tools for compact `≤4B` models, degrades gracefully on HTTP 400/422 (`temperature`, `tool_choice`, `stream`, `vision`), and falls back to **universal prompt-based `<tool_call>` JSON execution** for models without native function calling.

---

## Project Structure

```
tianji/
├── src-tauri/              # Tauri v2 + Rust backend
│   ├── src/
│   │   ├── audio_dsp.rs    # Pure-Rust RNNoise + Silero VAD segmenter
│   │   ├── config.rs       # DPAPI-encrypted config.json & voice allowlist
│   │   ├── db.rs           # Embedded SQLite WAL (memories, routines, telemetry)
│   │   ├── ext_bridge.rs   # Origin-checked Chrome MV3 WS (:18179) + CDP
│   │   ├── intents.rs      # Tier-1 <1ms deterministic Vietnamese intent router
│   │   ├── interpreter.rs  # Default-Confirm run_code & protected file_ops
│   │   ├── llm/            # Modular LLM adapters (openai, anthropic, gemini, prompt)
│   │   ├── safety.rs       # Command classifier, kill switch & confirm broker
│   │   ├── stt.rs          # Pure-Rust TinyASR + Zipformer/Whisper/Gemini STT
│   │   ├── tools/          # Tool schemas & Windows/browser implementations
│   │   ├── tts.rs          # Native Edge Neural TTS (Sec-MS-GEC + WSS)
│   │   ├── util.rs         # Shared HTTP pool & UTF-8 safe truncation
│   │   ├── win_native/     # Win32 input, GDI Set-of-Mark capture & UIA
│   │   └── youtube.rs      # Direct YouTube search HTML parser
│   └── tauri.conf.json
├── browser-extension/      # Chrome / Edge Manifest V3 bridge
├── src/
│   ├── renderer/           # Guofeng 3D UI, settingsController, transcriptView, orbInteraction
│   └── shared/             # Shared TypeScript utilities & types
└── tests/core.test.mjs     # Shared JS unit tests
```

---

## Setup & Development

### Prerequisites
- Windows 10/11 with WebView2 Runtime
- Rust (`stable-x86_64-pc-windows-msvc` + MSVC Build Tools, or `stable-x86_64-pc-windows-gnu` with MinGW64)
- Node.js 20+

### Commands

```powershell
# Install frontend & Tauri CLI dependencies
npm.cmd install

# Type-check & run shared JS unit tests
npm.cmd run typecheck
npm.cmd run test:shared

# Run Rust unit tests
npm.cmd run test:rust

# Run in development mode
npm.cmd run dev

# Build production NSIS installer (~15 MB)
npm.cmd run build
```

The installer is output to:
`src-tauri\target\release\bundle\nsis\TianJi_2.0.0_x64-setup.exe`

### Chrome / Edge Extension Setup (Recommended)
1. Open `chrome://extensions` (or `edge://extensions`).
2. Enable **Developer mode**.
3. Click **Load unpacked** and select the `browser-extension/` folder (also accessible via **Linh Thạch → Cài Extension Chrome** inside TianJi).

---

## Shortcuts

| Shortcut | Action |
|---|---|
| `Alt + Space` | Toggle listening / wake assistant |
| `Alt + X` / `Ctrl + Shift + X` | Emergency Kill Switch (*Phong Ấn*) |

---

## Safety Model
- **Three-tier command classification**: `safe` (auto-run read-only queries), `confirm` (requires approval via the *Ấn Thẩm Duyệt* modal), and `blocked` (destructive disk/registry/credential commands refused).
- **Physical cursor hijack guard**: Automatically trips the kill switch if the user moves the mouse significantly during automated clicks.
- **Zero key exposure**: API keys are encrypted at rest via Windows DPAPI (`CryptProtectData`) in `%APPDATA%\TianJi\config.json`, protected from `file_ops` / `run_code` reads, and masked in all UI views.

---

## License
Private / Personal Project.
