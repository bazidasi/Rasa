# Rasa: Offline Persian Speech-to-Text with Rust (تبدیل گفتار به متن فارسی آفلاین)

[![Rust](https://img.shields.io/badge/Made%20with-Rust-orange.svg)](#)
[![Engine: tinyasr](https://img.shields.io/badge/Model-tinyasr%20(Zipformer2%20en--fa)-blue.svg)](#model-and-stack)
[![VAD: Silero VAD](https://img.shields.io/badge/VAD-Silero%20VAD-green.svg)](#model-and-stack)
[![Platform: Windows x64](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D6.svg)](#download-and-run)
[![Latest Release](https://img.shields.io/github/v/release/Nassami1/rasa?label=Release&color=2563EB)](https://github.com/bazidasi/Rasa/releases/latest)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/License-GPL--3.0--or--later-brightgreen.svg)](LICENSE)

 <img width="2000" height="1828" alt="Collage" src="https://github.com/user-attachments/assets/d581e205-e19a-462a-aa06-522b60162040" />

# لینکهای مفید
[▶ تماشای ویدیوی معرفی و آموزشی](https://github.com/bazidasi/Rasa)

نسخهٔ مک این نرم‌افزار در دسترس است. برای دریافت فایل‌ها و راهنمای نصب، به بخش [Releases](https://github.com/bazidasi/Rasa/releases) مراجعه کنید.

## Screenshots

![Rasa demo: offline Persian dictation with English and punctuation](docs/screenshots/demo-dictation.png)

<sub>Demo still — the floating pill records while Right-Ctrl is held, then pastes the recognized text into the focused field.</sub>

![Rasa brand board](docs/screenshots/brand-board.png)


# Introduction

**Rasa** is a completely **offline Persian and English dictation app for Windows 10/11 x64**, written in pure Rust. Hold a key, speak, release the key, and the recognized text is pasted into any focused text field — Notepad, Telegram, web browsers, ChatGPT, Obsidian, terminals, and more. It does not require Python, Electron, FFmpeg, a local server, a GPU, network access, or administrator rights.

Rasa یک برنامه‌ی دیکته فارسی و انگلیسی کاملاً آفلاین برای ویندوز ۱۰/۱۱ نسخه ۶۴ بیتی است که با زبان Rust خالص نوشته شده است. یک کلید را نگه دارید، صحبت کنید، کلید را رها کنید و متن شناسایی شده در هر فیلد متنی متمرکز - Notepad، Telegram، مرورگرهای وب، ChatGPT، Obsidian، ترمینال‌ها و موارد دیگر - جایگذاری می‌شود. این برنامه نیازی به پایتون، Electron، FFmpeg، سرور محلی، GPU، دسترسی به شبکه یا حقوق مدیر ندارد.

مدل tinyasr (en-fa، Zipformer2، پارامترهای ۶۰M، int4) شامل علائم نگارشی و حروف بزرگ داخلی و Silero VAD در یک فایل اجرایی واحد با حجم تقریبی ۳۶ مگابایت تعبیه شده‌اند.

The **[tinyasr](https://github.com/dkaraush/tinyasr) (`en-fa`, Zipformer2, 60M parameters, `int4`)** model, including built-in punctuation and capitalization, and **Silero VAD** are embedded in a single executable of approximately 36 MB.

<p align="center">
  <sub>
    Latest release: <a href="https://github.com/bazidasi/Rasa/releases/latest"><img src="https://img.shields.io/github/v/release/Nassami1/rasa?display_name=tag&amp;label=latest&amp;color=2563EB" alt="Latest release" valign="middle" /></a> ·
    All files: <a href="https://github.com/bazidasi/Rasa/releases/latest">GitHub Releases</a> ·
    <a href="https://github.com/bazidasi/Rasa/releases/latest/download/SHA256SUMS.txt"><code>SHA256SUMS.txt</code></a>
  </sub>
</p>

---

## Download and run

- **Setup installer (recommended):** [`rasa-setup-0.4.6.exe`](https://github.com/bazidasi/Rasa/releases/latest/download/rasa-setup-0.4.6.exe) — installs per user into `%LOCALAPPDATA%\Programs\rasa`, **without administrator rights**. It creates a Start Menu shortcut, offers an optional Desktop shortcut and an optional autostart task. Because the build is unsigned, Windows SmartScreen may display a warning: choose **More info → Run anyway**.
- **Portable version:** [`rasa.exe`](https://github.com/bazidasi/Rasa/releases/latest/download/rasa.exe) — no installation, no DLL files, just run it. A mirror is available in this repository at [`dist/rasa.exe`](dist/rasa.exe).
- **macOS (Apple Silicon):** [`Rasa-macos-arm64.dmg`](https://github.com/bazidasi/Rasa/releases/latest/download/Rasa-macos-arm64.dmg) — ad-hoc signed, so on first launch use System Settings → Privacy & Security → Open Anyway, then grant Microphone and Accessibility.


نصب‌کننده‌ی ست‌آپ (توصیه‌شده):   rasa-setup-0.4.6.exe — برای هر کاربر در  بدون دسترسی مدیر، نصب می‌شود.
این برنامه یک میانبر در منوی استارت ایجاد می‌کند، یک میانبر دسکتاپ اختیاری و یک وظیفه‌ی شروع خودکار اختیاری ارائه می‌دهد. از آنجایی که این نسخه امضا نشده است، Windows SmartScreen ممکن است هشداری را نمایش دهد: اطلاعات بیشتر → به هر حال اجرا را انتخاب کنید.


برای دانلود، از این لینک استفاده کنید و اولین فایلِ فهرست را دانلود کنید:
https://github.com/bazidasi/Rasa/releases/latest/download/rasa-setup-0.4.6.exe

 

**Running the app:** after downloading, simply launch the executable. No dependencies need to be installed because the Windows build uses a static CRT and does not require `VCRUNTIME140.dll`. Settings and user data are stored in `%APPDATA%\TinyASR-FA`. If the legacy `TinyASR Desktop` folder exists, it is migrated automatically on first launch. The application does not write files next to the executable.

### Controls

| Action | Shortcut |
| :--- | :--- |
| Hold to talk, release to commit | **Hold Right-Ctrl** |
| Hands-free mode, toggled by a double tap | **Double-tap Left-Ctrl** |
| Fallback when Right-Ctrl is unavailable | **Ctrl+Win** |
| Cancel dictation | **Esc** |
| Dictate inside the app without a hotkey or tray icon | **Hold to Talk** button in the **DICTATE NOW** section of Settings |

Holding the key for less than 250 milliseconds is treated as an ordinary Ctrl tap and does not start dictation. While dictation is active, a floating pill appears near the cursor without taking focus. It shows a pulsing red dot, a live RMS waveform, an elapsed timer, the language, and partial live text. On release, the pill shows “Writing...” and the final beam-4 result is committed.

### Command line

```powershell
rasa transcribe <file> [--lang fa|en|auto] [--format txt|srt|vtt|json]
```

This transcribes an audio file offline to standard output. Supported input includes WAV, MP3, M4A, Opus, Ogg Vorbis, FLAC, AIFF, CAF, MP4, and WebM. Use `--format srt|vtt|json` for subtitle/word-timing output (`--srt` still works). The default recognition language in Settings is **Auto (FA+EN)**.

---

## Features

- **Offline Persian-first recognition:** the embedded `en-fa` Zipformer2 model supports Persian, English, and automatic FA+EN selection with punctuation and capitalization.
- **Global push-to-talk:** hold Right-Ctrl anywhere to dictate; release to finalize and paste. Double-tap Left-Ctrl for hands-free dictation with a 15-minute cap, use Ctrl+Win as a fallback, and press Esc to cancel.
- **In-app DICTATE NOW box:** hold the on-screen button to record, watch partial results stream into the transcript box, then copy the beam-4 final text with **Copy** or clear it with **Clear**. This path does not require the global hotkey or tray icon.
- **Floating pill:** a Direct2D overlay with a 2 Hz pulsing red dot, live RMS waveform, partial transcript, elapsed timer, language tag, and an `Eco` badge on low-core systems. It hides automatically 600 ms after a successful commit. No-speech and error states use an amber notification.
- **Safe paste and clipboard restore:** before pasting, the current clipboard contents are captured and restored afterward, including images, files, HTML, and RTF. If pasting fails, the text remains available for manual copying.
- **Crash-resistant recordings:** audio is checkpointed to WAV while recording. If a checkpoint or recording write fails, dictation continues and storage falls back to `%TEMP%` where possible.
- **Independent of the main window:** the global keyboard hook is tied to the application lifetime, not to window visibility. Minimizing Settings to the tray does not pause interception. The tray tooltip shows the active hotkey and armed/paused state.
- **Per-user single instance:** the mutex and controller window class include a hash of the current user's SID, avoiding collisions with the upstream application or another elevation/session. A second launch focuses the existing instance instead of opening another one.
- **File transcription:** transcribe supported audio files from the GUI or command line, concurrently with live dictation, with TXT, SRT, VTT, and JSON (word timings) output.
- **Persian voice commands:** say «ویرگول», «نقطه», «علامت سوال», «خط جدید» or «پاراگراف جدید» (or "comma", "new line", ...) and Rasa writes the punctuation instead of the words.
- **Voice control (new in 0.3):** say a whole command and Rasa acts instead of typing — «کروم رو باز کن» (open Chrome), «اسکرول کن», «کپی کن», «پیست کن», «پنجره رو ببند», «جمله رو حذف کن», or English "open telegram", "scroll down", "copy". Commands only fire when the entire utterance is the command, everything runs offline, and `"voice_control_enabled": false` in the config turns it off.
- **Button-activated session + more commands (0.4.0):** there is no wake-word/always-listening mode — capture starts only from the hotkey, the in-app button, or a bound mouse side button. In Advanced mode a hands-free start (toggle / double-tap Left Ctrl) keeps commands and dictation going until the button is pressed again, Esc, or «رسا تمام» / «رسا ایست». New: «دوباره», back/forward/refresh, tabs, horizontal scroll, media, screenshot, «جستجو کن X», open site/folder, numbered controls («شماره ۳ رو بزن»), chained commands with «و».
- **Simple / Advanced modes + per-feature switches (0.3.7):** Settings → Features. **Simple** is speech-to-text only. **Advanced** adds voice commands and UI Automation («ارسال رو بزن») after button activation. Every feature — voice commands, UI Automation, spoken punctuation, personal dictionary, English names in Persian sentences, history, live text, sound cues, autostart, update checks — has its own on/off switch.
- **Named controls via UI Automation (new in 0.3.5, Windows):** say «ارسال رو بزن» or "click send" and Rasa reads the foreground window's accessibility tree, finds the named button (Persian names match English UIs too), invokes it, verifies something changed, and falls back to a physical click when needed. Scrolling uses the real ScrollPattern with the same verify-and-fallback loop. No screenshots, nothing leaves the machine.
- **Live transcribe (0.4.5):** Settings → Features → **Live transcribe (system audio)**. Rasa listens to what your computer plays (YouTube, games, meetings) via WASAPI loopback and shows live subtitles at the bottom of the screen. Works in Simple mode too. Nothing is recorded to disk or sent anywhere.
- **Live translate EN→FA (0.4.5, Advanced):** English system audio becomes Persian subtitles, translated offline on your machine. Pick the translation model in Settings → Features: **Bergamot** (Mozilla Firefox Translations, MPL-2.0) is the light default — ~18 MB per direction, ~36 MB for both — or **OPUS** (OPUS-MT, Apache-2.0) for the larger quality model (~372 MB per direction). The chosen model downloads once on first use, is verified by SHA-256, and then works fully offline.
- **«ترجمه کن» command (0.4.5):** dictate, then say «ترجمه کن» — the translation is pasted where you are typing. Both directions: Persian speech → English text, English speech → Persian text. You can also speak the text in the same breath: «سلام دنیا ترجمه کن».
- **Separate play / pause (0.4.5):** «پخش کن» only plays and «مکث کن» only pauses (checked against the real playback state) — no more toggle guessing.
- **Personal dictionary:** add `"dictionary": [{"from": "رسا", "to": "Rasa"}]` to the config file and names/terms are always written your way.
- **Persian formatting (0.4.6):** half-spaces are filled in («می روم» → «می‌روم», «کتاب ها» → «کتاب‌ها») and spoken numbers become Persian digits («بیست و سه» → «۲۳»; a dictated phone number stays Latin digits). Own Settings switch.
- **Voice emoji (0.4.6):** say «ایموجی قلب» or "heart emoji" and Rasa writes ❤️. Own Settings switch.
- **Snippets (0.4.6):** add `"snippets": [{"from": "امضا", "to": "با احترام، فرامرز"}]` to the config file; saying the whole trigger expands it verbatim.
- **Optional local models (0.4.6, off by default):** point Rasa at a local Ollama model for punctuation/paragraph formatting (`"ollama": {"enabled": true, "model": "qwen2.5:3b"}` — 127.0.0.1 only, words are verified unchanged) or at a whisper.cpp CLI + model for the final transcription pass (`"whisper": {"enabled": true, "cli_path": "...", "model_path": "..."}`). Nothing is downloaded and nothing leaves the machine.
- **macOS (0.4.6):** the release now ships a macOS Apple Silicon build (`Rasa-macos-arm64.dmg` / `.zip`) alongside Windows. Android is not supported yet.
- **Customizable pill:** `overlay_scale_percent` (70–150) and `overlay_position` (`Cursor`, `BottomCenter`, `TopCenter`) in the config file.
- **Low-resource friendly:** decoder threads use `(cores - 1).clamp(1, 4)`, preserving at least one core for the operating system and audio capture. Systems with four or fewer logical cores use a lower-power mode while retaining full beam-4 finalization.

---

## Model and stack

| Component | Technology / model | Details |
| :--- | :--- | :--- |
| **Language and UI** | **Rust** + Win32 / Direct2D (Windows) | Native code only; no Electron, Node.js, Python, or third-party DLLs |
| **ASR engine** | **[`tinyasr`](https://github.com/dkaraush/tinyasr)** (`vendor/tinyasr/`, commit `074a3276`) | Pure Rust, zero dependencies, SIMD acceleration, streaming plus two-pass `beam = 4` finalization |
| **Acoustic model** | **`en-fa`** (`Zipformer2`, 60M parameters, `int4`) | About 28.7 MiB compressed; built-in punctuation and capitalization; trained primarily on YODAS v3 (`CC BY 3.0`) |
| **Voice activity detection** | **Silero VAD** (`silero_vad.onnx.gz`) | Removes silence and identifies utterance boundaries |
| **Audio capture** | **WASAPI** (`cpal`) + MMCSS `"Audio"` | Dedicated 16 kHz preprocessing thread and lock-free packet queue |
| **File decoding** | **Symphonia** + **`symphonia-opus`** | Pure Rust; no external FFmpeg installation required |

---

## Build from source

### Windows

Prerequisites: **Rust with the MSVC toolchain** and **Visual Studio Build Tools** including the Windows SDK. The `tinyasr` source and compressed models are already included in `assets/models/` and `vendor/tinyasr/`. To refresh them from upstream:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\fetch-models.ps1
cargo check --all-targets --locked --offline
cargo clippy --no-deps --all-targets --locked --offline -- -D warnings
cargo test --release --locked --offline
cargo build --release --locked --offline
```

The executable is produced at:

```text
target\release\rasa.exe
```

To build the Inno Setup installer after building the executable and staging `dist\` (`rasa.exe`, `LICENSE`, `NOTICE`, and `SHA256SUMS.txt`), install Inno Setup 6 and run:

```powershell
iscc installer\installer.iss
```

The generated installer is written to `installer\Output\`.

### macOS

This fork's release pipeline focuses on Windows. A macOS build can be produced from the upstream Apple Silicon source:

```bash
cargo clippy --no-deps --all-targets --locked -- -D warnings
cargo test --release --locked
bash scripts/build-macos-app.sh --package
```

### CI

`.github/workflows/windows.yml` runs on pushes to `master` and on `v*` tags. It verifies the models, runs checks and Clippy, builds the static-CRT release executable, performs a silent-transcribe CLI smoke test, and uploads the executable. A separate installer job builds the per-user Inno Setup package. Tagged releases publish `rasa.exe`, `rasa-setup-<version>.exe`, `SHA256SUMS.txt`, `LICENSE`, and `NOTICE`.

---

## License and attribution

This project is licensed under the **GNU General Public License v3.0 or later** (`GPL-3.0-or-later`). See [`LICENSE`](LICENSE), [`NOTICE`](NOTICE), and [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md).

| Component | License | Source |
| :--- | :--- | :--- |
| **tinyasr + `en-fa.tzf.gz` model** | `GPL-3.0-or-later` | [dkaraush/tinyasr](https://github.com/dkaraush/tinyasr) (commit `074a3276`); trained primarily on [ESPnet YODAS v3](https://huggingface.co/datasets/espnet/yodas3), `CC BY 3.0` |
| **Silero VAD (`silero_vad.onnx.gz`)** | `MIT` | [snakers4/silero-vad](https://github.com/snakers4/silero-vad) |
| **Symphonia / symphonia-opus** | `MPL-2.0` | [pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) |
| **cpal, windows-rs, crossbeam-channel, serde, flate2, and others** | `Apache-2.0` / `MIT` / `BSD` / `ISC` / `Zlib` / `Unlicense` | Full inventory and license texts in [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md); exact versions are locked in `Cargo.lock` |
