# TianJi (天机)

**TianJi** is a Windows desktop AI assistant and computer-use agent inspired by JARVIS and OpenAI Skydive, crafted in a **Guofeng Ink-Wash (水墨)** aesthetic — Xuan rice paper, pine-soot ink, antique bronze, celadon jade, and cinnabar seals.

It runs silently in the background via the Windows System Tray, combines real-time voice interaction with multi-step screen and browser automation, and supports **zero-API-key local PC execution (Ollama + Whisper.cpp)** alongside **OpenAI-Compatible endpoints** and **Google Gemini API**.

---

## Key Features

### Visual Identity & 3D Overlay
- **3D WebGL Armillary Sphere (`Hồn Thiên Nghi`):** Built with Three.js — rotating bronze Bagua rings, celadon jade orbits, central cinnabar `天机` seal, and reactive ink/gold/incense particles that respond to voice amplitude and pointer tilt. Automatically pauses rendering when hidden to the tray.
- **3D Unfurling Xuan-Paper Scroll (`TianJi Quyển`):** Perspective-tilted control drawer with rosewood/bronze scroll rollers, swaying cinnabar silk tassel, subtle ink-wash mountain backdrop, and ink-bleed button ripples.
- **Typography Pairing:** `Ma Shan Zheng` brush calligraphy for cinnabar seals (`天机`, `卷`, `印`, `水墨`, `封`), `Noto Serif` + `Noto Serif SC` for editorial headings and classical Chinese replies, `Be Vietnam Pro` for crisp Vietnamese UI controls, and `Cascadia Mono` / `Consolas` for commands.
- **Click-Through Screen Overlays:** Fullscreen transparent canvas projecting 3D-tilted Spirit Array highlights onto screen targets and stamping a crimson `封` seal when the emergency kill-switch is triggered.

### Hybrid AI Providers
Switch providers at any time from **Linh Thạch (Settings)** or the **System Tray → AI Provider** menu:
- **Local PC (Ollama · Zero API Key):** Auto-starts `ollama serve` in the background, scans installed models, supports Function Calling, strips `<think>...</think>` reasoning blocks, and pairs `qwen2.5:3b` (fast tool routing) with `qwen2.5vl:3b` (local Vision fallback).
- **OpenAI-Compatible / Self-Hosted Server:** Connects to any `/v1/chat/completions` endpoint (LM Studio, vLLM, llama.cpp, LiteLLM, DeepSeek, OpenAI, or private servers) with optional Vision (`image_url`) and SSE streaming (`stream: true`).
- **Google Gemini API:** Supports **Gemini Live (`gemini-live-1`, `v1beta` WebRTC)** via main-process ephemeral tokens (API key never exposed to the renderer) and **Gemini 3.5 Flash / 3.5 Flash Lite** for Vision turns, translation, and fast speech recognition.

### Voice Pipeline (Vietnamese In · Classical Chinese Out)
- **Offline Wake-Word Detection:** Hands-free detection for **`"Tiểu Cơ"`** and **`"Tiểu Linh"`** (customizable up to 12 phrases with diacritic-insensitive phonetic matching) while idle.
- **Flexible Speech-to-Text (`STT`):**
  - **Gemini 3.5 Flash Lite (`gemini_flash`):** Fast, high-accuracy Vietnamese + mixed English transcription for awakened commands (idle wake listening stays 100% offline).
  - **Native `whisper-server.exe` (OpenBLAS CPU):** Switchable between `ggml-small-q5_1.bin` (fast ~1.5–1.9s), `ggml-large-v3-turbo-q5_0.bin` (highest accuracy), and `ggml-PhoWhisper-small.bin` (Vietnamese-specialized).
  - **Browser WASM Fallback:** Automatically falls back to `@huggingface/transformers` if native STT binaries are absent.
  - **Audio & Hallucination Guard:** Linear-interpolation resampling to 16 kHz, DC-offset removal, silence trimming, peak normalization, and n-gram repetition-loop filtering.
- **Streaming Neural TTS (Female Voices Only):** Defaults to Microsoft **`Xiaoxiao (Natural) (Mainland)`** (`zh-CN-XiaoxiaoNeural`) in **`guofeng_zh`** mode — TianJi replies in classical Chinese spoken by Xiaoxiao while displaying a Vietnamese subtitle (`Dịch: ...`) beneath the message. SSE streaming emits sentences before `||VI||` so speech starts immediately without reading the subtitle.
- **Barge-In Interruption:** Speaking loudly while TianJi is talking immediately stops TTS playback and switches back to listening.

### Skydive Computer-Use Engine
- **Persistent DPI-Aware Automation Daemon (`winAgent.ts`):** Keeps a single `PER_MONITOR_AWARE_V2` PowerShell/C# process alive for 1:1 physical pixel accuracy across display scaling (125% / 150%) and ~9–85 ms execution latency.
- **Set-of-Mark (`[1]..[60]`):** Walks visible interactive UI Automation controls via BFS, draws numbered crimson badges directly onto a compressed JPEG screenshot, and enables reliable `click_element` / `type_into_element` actions instead of blind pixel guessing.
- **10-Step `Observe → Act → Verify` Loop:** Re-captures annotated screenshots after every GUI action so the Vision agent can verify state changes and recover automatically, streaming step progress to the drawer.
- **Chrome DevTools Protocol (CDP) Browser Automation:** Zero-dependency native `WebSocket` client (`127.0.0.1:9222`) for direct DOM reading, clicking, typing, and navigation inside an isolated debug Chrome/Edge profile.
- **Direct YouTube Playback:** `play_youtube` resolves and opens the top matching `watch?v=...` video directly (and `open_url` auto-redirects `youtube.com/results?search_query=...` URLs into direct playback).

### Long-Term Memory, Fast-Path Routines & Observability
- **Persistent Memory (`%APPDATA%\TianJi\memory.json`):** Stores user preferences, habits, and project facts injected into system prompts automatically.
- **Zero-Latency Routines:** Preloaded macros execute instantaneously without waiting for an LLM round-trip:
  - *"vào chế độ làm việc"* — Opens VS Code, Chrome, and plays focus music.
  - *"vào chế độ thư giãn"* — Lowers volume slightly and plays calming classical music.
  - *"dọn gọn màn hình"* — Minimizes all windows (`Win+D`).
- **Telemetry (`%APPDATA%\TianJi\metrics.jsonl`):** Records per-turn `sttMs`, `llmMs`, `toolCount`, and `totalMs`, displayed in a compact live strip inside the chat panel.

---

## Tool Reference (24 Built-in Tools)

| Category | Tools |
| :--- | :--- |
| **System & Files** | `get_system_info`, `open_application`, `open_url`, `manage_window`, `set_volume`, `clipboard_tool`, `search_files`, `run_safe_command` |
| **Media & YouTube** | `play_youtube`, `media_control` |
| **Skydive GUI & Vision** | `capture_screen_context`, `click_element`, `type_into_element`, `highlight_screen_region`, `mouse_action`, `keyboard_action` |
| **Web Browser (CDP)** | `browser_navigate`, `browser_read_page`, `browser_click`, `browser_type` |
| **Memory & Routines** | `remember_fact`, `recall_memory`, `save_routine`, `run_routine` |

---

## Safety Controls & Shortcuts

| Shortcut / Mechanism | Behavior |
| :--- | :--- |
| `Alt+Space` | Awaken or rest TianJi (also accessible via System Tray click) |
| `Alt+X` / `Ctrl+Shift+X` | **Emergency Kill-Switch** — halts all active mouse/keyboard automation immediately |
| **Physical Mouse-Hijack Guard** | Automatically pauses automation if the user moves the physical mouse |
| **Command Classification** | Tiered PowerShell execution: `safe` (read-only), `confirm` (requires approval seal modal), and `blocked` (destructive/credential access denied) |
| **Audit Logging** | Tool executions and errors are logged to `%APPDATA%\TianJi\actions.log` |

---

## Project Structure

```text
tianji/
├── build/                      # Generated Windows app icons (icon.png, icon.ico)
├── scripts/                    # Electron launcher, icon generator, ORT WASM asset copier
├── src/
│   ├── main/                   # Electron main process, tray, IPC, winAgent, CDP, STT, LLM clients
│   ├── preload/                # Context-isolated IPC bridge (window.tianji)
│   ├── renderer/               # Three.js 3D orb, scroll drawer UI, TTS player, wake listener
│   └── shared/                 # Pure TS types, wake matcher, reply parser, STT filter, router
├── tests/                      # Node unit test suite (tests/core.test.mjs)
├── package.json
├── tsconfig.json
└── vite.config.ts
```

---

## Installation (Windows Release)

1. Run the packaged NSIS installer:
   ```text
   release\TianJi Setup 0.1.0.exe
   ```
   *(If updating an existing installation, quit **TianJi** from the System Tray first.)*
2. Launch **TianJi** from the Desktop or Start Menu shortcut. It stays tucked in the System Tray with optional auto-start on Windows login.
3. Click `卷` (or press `Alt+Space`) to open **TianJi Quyển** and configure your preferred AI provider, Skydive mode, STT model, and wake phrases under **Linh Thạch**.

### Local Runtime Data Paths
- **Config:** `%APPDATA%\TianJi\config.json`
- **Memory & Routines:** `%APPDATA%\TianJi\memory.json`
- **Native STT Binaries & Models:** `%APPDATA%\TianJi\stt\`
- **Telemetry & Audit Logs:** `%APPDATA%\TianJi\metrics.jsonl`, `%APPDATA%\TianJi\actions.log`
- **Isolated CDP Browser Profile:** `%APPDATA%\TianJi\chrome-profile\`

---

## Development & Build

> **Windows PowerShell note:** If PowerShell execution policy blocks `.ps1` shims, use `npm.cmd` and `npx.cmd`.

### Prerequisites
- Windows 10/11 (x64)
- Node.js 22+ (tested on Node v24)
- Optional: [Ollama](https://ollama.com/) for local LLM/Vision (`qwen2.5:3b`, `qwen2.5vl:3b`)
- Optional: `whisper-server.exe` + GGML models in `%APPDATA%\TianJi\stt\` for native offline STT

### Commands
```powershell
npm.cmd install        # Install dependencies
npm.cmd start          # Build and launch TianJi in dev mode
npm.cmd run typecheck  # TypeScript static type check
npm.cmd test           # Bundle modules and run unit tests (node --test)
npm.cmd run build      # Build main, preload, and renderer bundles
npm.cmd run release    # Generate icons, build bundles, and package NSIS installer
```

### Environment Variables (Optional)
- `GEMINI_API_KEY`: Alternative to saving a Gemini API key in **Linh Thạch**.
- `OPENAI_API_KEY`: Alternative to saving an OpenAI-Compatible API key in **Linh Thạch**.

---

## License

Private project.
