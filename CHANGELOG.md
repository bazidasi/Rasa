# История изменений (Changelog)

## [0.4.6] - 2027-01-01

### Added
- **Persian formatting:** half-spaces (نیم‌فاصله) filled in common forms
  («می روم» → «می‌روم», «کتاب ها» → «کتاب‌ها», «بزرگ تر» → «بزرگ‌تر») and
  spoken numbers written as Persian digits («بیست و سه» → «۲۳»); a
  dictated phone number keeps Latin digits. Own Settings switch.
- **Voice emoji:** «ایموجی قلب» / «قلب ایموجی» / "heart emoji" → ❤️
  (about 40 common emoji, Persian and English names). Own switch.
- **Snippets:** config `snippets` — saying the whole trigger phrase
  expands to the saved text verbatim (shares the dictionary switch).
- **Optional local Ollama formatting** (off by default): punctuation
  and paragraph breaks from a local Ollama model; 127.0.0.1 only and
  the result is accepted only if every word survives unchanged.
- **Optional local Whisper final pass** (off by default): a
  user-installed whisper.cpp CLI + model re-transcribes the recording;
  any failure keeps the tinyasr result.
- **macOS release build:** Apple Silicon `.dmg`/`.zip` now ship with
  every release next to the Windows exe/installer. Android: not yet.

## [0.4.5] - 2026-12-31

### Added
- **Live transcribe:** WASAPI loopback system-audio capture (YouTube,
  games, meetings) streamed through tinyasr to a bottom subtitle
  overlay. Own Settings switch; works in Simple and Advanced.
- **Live translate (Advanced):** English system audio -> Persian
  subtitles (original above, translation below), translated offline.
  Translation model is user-selectable in Settings: Bergamot (Mozilla
  Firefox Translations, MPL-2.0) light default, ~18 MB per direction
  (~36 MB both), pure-Rust inference; or OPUS-MT ONNX int8 quality
  model (~372 MB per direction) plus ONNX Runtime. Chosen pack
  downloads once, SHA-256 verified; fully offline afterwards.
- **«ترجمه کن» command:** translate dictated speech (FA->EN or EN->FA,
  by script) and paste the translation; «<متن> ترجمه کن» in one
  utterance or «ترجمه کن» alone for the last dictation.
- **Separate play/pause:** «پخش کن» / «مکث کن» use the Windows media
  session (GSMTC TryPlay/TryPause) instead of the toggle media key.

## [0.4.0] - 2026-12-31

### Changed
- Advanced mode is now the headline release line: Simple mode is pure
  speech-to-text; Advanced adds voice commands and UI Automation
  named controls («ارسال رو بزن»), each with its own Settings switch.
  Same offline engine, no account, no network.
- **Instant commands removed:** commands run only on the finalized
  utterance, never from live partials; the Settings switch is gone.
- **Wake-word listening removed:** capture starts only from the hotkey,
  the in-app button, or a bound mouse side button — never on its own
  while idle. In Advanced mode a hands-free start keeps commands and
  dictation going until the button is pressed again, Esc, or
  «رسا تمام» / «رسا ایست». Dictated utterances auto-commit after a pause.
- New commands: «دوباره»/«بیشتر» (repeat last), «برگرد»/«برو جلو»,
  «رفرش کن», tabs («تب جدید», «تب رو ببند», «تب بعدی/قبلی»),
  «رسا ایست», scroll left/right/top/bottom, media play/pause/next/prev,
  «اسکرین شات بگیر», «جستجو کن X» (web search), «سایت یوتیوب رو باز کن»,
  «پوشه دانلود رو باز کن», numbered controls («کنترل ها رو نشون بده»,
  «شماره ۳ رو بزن»), and chained commands joined with «و»
  («کروم رو باز کن و اسکرول کن پایین»).
- Command variants: synonyms, free word order and pronouns/filler
  («لطفا کپی بگیر», «پایین اسکرولش کن», «باز کن کروم رو», «بزن ارسال رو»),
  text replacement («سلام رو با خداحافظ عوض کن»), correction
  («نه منظورم فردا بود» undoes the last paste and writes the fix), and
  a spoken guide («چی میتونم بگم»).

## [0.3.7] - 2026-12-31

### Added
- Settings → Features: **Simple** mode (speech-to-text only) vs
  **Advanced** mode (wake-word listening, voice commands, instant
  commands, UI Automation), with an individual on/off switch for every
  feature: listening («رسا»), voice commands, instant commands, UI
  Automation, spoken punctuation, personal dictionary, English names in
  Persian sentences, history, live text, sound cues, autostart and
  update checks. Simple mode keeps the saved switch states but only
  dictation runs.
- Release notes now list the commits included in each version.

### Fixed
- Listening pill sits bottom-center of the screen, not on the mouse.
- «ارسال رو بزن» finds disabled/icon-only web Send buttons ("Send
  message"), waits for them to enable, and falls back to Enter.
- The periodic yellow error box from wake-session rotation is gone:
  wake failures stay silent, repeated errors are suppressed, and errors
  keep the neutral acrylic surface.

## [0.3.6] - 2026-12-31

### Changed
- Listening overlay redesigned as a Windows 11 acrylic flyout: translucent
  tinted surface, 12px rounded corners, neutral 1px stroke (colored border
  gone), soft layered shadow, Segoe UI Variable semibold hint, system
  accent waveform, and automatic light/dark following the Windows app
  theme. (Backdrop blur is emulated with translucency; the layered window
  cannot use DWM system backdrop.)

## [0.3.5] - 2026-12-31

### Added
- Stage 1 "eyes" for voice control on Windows: UI Automation. «ارسال رو
  بزن» / "click send" finds the named control in the foreground window's
  accessibility tree (Persian spoken names match English UIs), invokes it
  (Invoke/Toggle/Selection/Expand/Legacy patterns), verifies an observable
  change, and retries with a physical click at the control center when
  invoking was impossible or changed nothing.
- Scroll/page commands now use the real ScrollPattern (focused element's
  ancestors, then the largest scrollable pane), verify the scroll percent
  moved, retry via SetScrollPercent, and only then fall back to a wheel
  over the foreground window's center — cursor position no longer decides
  whether scrolling works.

## [0.3.4] - 2026-12-31

### Fixed
- The Listening pill no longer stays on screen while idle: wake-word
  listening is fully hidden, and the pill only appears during active
  dictation (hotkey or after saying «رسا»). Success/status pills now
  finish and hide before the hidden wake session restarts.

## [0.3.3] - 2026-12-31

### Added
- Wake word «رسا»: always-listen (local only, rotating 30s session)
  activates hands-free dictation; «رسا تمام» ends it. Disable with
  `wake_word_enabled: false` in config.
- Instant voice commands execute from live partials (two identical
  consecutive partials) without waiting for key release.

## [0.3.2] - 2026-12-31

### Added
- Mixed Persian-English dictation: known English names heard inside Persian
  sentences («لوکال سنت», «گیت هاب», «چت جی پی تی») are written in English
  (LocalSend, GitHub, ChatGPT); mis-cased Latin names are fixed too.
- Personal dictionary now supports multi-word phrases.

## [0.3.1] - 2026-12-31

### Fixed
- Voice control: two-part app names («لوکال سنت» / "local send" -> LocalSend,
  Visual Studio, Teams, ...) now resolve space-insensitively, and installed
  apps launch via their Start Menu shortcut when no App Paths entry exists.
- Scroll commands: «اسکرول کن پایین» and other word orders parse; wheel
  events are sent notch by notch so apps don't ignore them.
- Mouse side buttons (XButton1/2) can be captured as the dictation hotkey
  in Settings and work as push-to-talk (browser back/forward suppressed).

## [0.3.0] - 2026-12-31

### Added
- Skydive-like offline voice control: whole-utterance Persian/English
  commands act instead of being typed — open apps («کروم رو باز کن»,
  "open telegram"), scroll/page, copy/paste/cut/select-all/undo/redo/
  save/find, delete word/sentence, Enter/Esc/Tab, close/minimize/maximize/
  switch window, show desktop, volume. Commands inside a dictated
  sentence stay text; `voice_control_enabled` config toggles it.

## [0.2.0] - 2026-12-31

### Added
- Persian/English voice commands («ویرگول», «خط جدید», "comma", "new line", ...).
- Personal dictionary replacements via config (`dictionary`).
- File transcription export formats: TXT, SRT, VTT, JSON with word timings (CLI `--format`).
- Customizable dictation pill size/position (`overlay_scale_percent`, `overlay_position`).

### Fixed
- Auto (FA+EN) mode: the final re-decode could flip a Persian sentence the
  live partials had right into garbled Latin. Language picking now has
  hysteresis (stronger on the final pass), and the final text keeps the
  Persian partial if the re-decode lost the script entirely.

## [0.3.1] - 2026-12-11

### Добавлено и улучшено
- **Полный визуальный паритет интерфейса macOS с Windows (`src/ui/macos/`, [spec.md](specs/008-macos-ui-parity/spec.md)):**
  - Заменены стандартные кнопки и селекторы AppKit на кастомные векторные компоненты (`DictorButtonView`, `DictorSelectorView` + нативное меню `NSMenu`, `DictorBadgeView`, `DictorTextBoxBgView`, `DictorDropZoneView`) с единой мятно-изумрудной палитрой и пиктограммами из `src/ui/theme.rs`.
  - Добавлено живое переключение светлой и тёмной темы через `viewDidChangeEffectiveAppearance` и принудительный вывод окон Настроек и Импорта на передний план (`orderFrontRegardless` + `activate`).
- **Постоянная подпись `Dictor.app` в CI/релизах (`.github/workflows/ci.yml`, `release.yml`, `scripts/ci-macos-signing.sh`, `scripts/build-macos-app.sh`):**
  - Добавлен опциональный импорт сертификата `.p12` из секретов GitHub (`MACOS_CERT_P12`, `MACOS_CERT_PASSWORD`, `MACOS_SIGN_IDENTITY`) во временную связку ключей с безопасным откатом на `ad-hoc` при отсутствии секретов.
  - Автоматическая синхронизация `CFBundleShortVersionString` в `Info.plist` из `Cargo.toml` при сборке бандла и инструкция по настройке постоянной подписи в [README.md](README.md).

### Исправлено
- **Надёжное отображение капсулы диктовки поверх окон на Windows (`src/ui/windows/overlay.rs`, `src/app/coordinator.rs`):** при показе и периодически во время видимости восстанавливается z-order (`SetWindowPos` с `HWND_TOPMOST` и `SWP_NOACTIVATE`), чтобы браузеры (включая Chrome) не перекрывали капсулу без перехвата фокуса клавиатуры.
- Пересобран портативный Windows-бинарник `dist/dictor.exe` под версию `0.3.1`.

## [0.3.0] - 2026-12-08

### Добавлено
- **Обновление в один клик (Windows и macOS)** без установщика и без новых внешних Cargo-крейтов (`src/update/`, [spec.md](specs/006-one-click-updater/spec.md)):
  - Тихая read-only проверка последнего стабильного релиза `vX.Y.Z` через редирект GitHub Releases (при старте и раз в 24 часа, с тумблером отключения в Настройках и нулём фоновых запросов при отключении).
  - Индикатор и пункт быстрого обновления в трее Windows (`TrayController` + однократный `NIF_INFO`) и меню-баре macOS (`NSStatusItem`), а также блок версии, прогресса загрузки, кнопки «Обновить» и ссылки «Что нового» в Настройках.
  - Нативный транспорт (`WinHTTP` + `BCrypt` на Windows, `curl` + `shasum` + `ditto` на macOS) со строгой проверкой `SHA256SUMS.txt`.
  - Отложенный перезапуск до окончания активной диктовки или импорта аудио, замена на месте через self-trampoline (`--apply-update` / `--cleanup-update`) с сохранением пользовательского имени файла и `.bak`-откатом при сбое, fallback в UAC / «Загрузки» (Windows) и предложение установки в `/Applications` + сброс устаревшего Accessibility TCC на macOS.
- Динамические ссылки и бейдж последнего релиза в [README.md](README.md) (кнопки и версия всегда указывают на `releases/latest`).
- Пересобран портативный Windows-бинарник `dist/dictor.exe` под версию `0.3.0`.

## [0.2.0] - 2026-12-06

### Добавлено
- Нативный порт **Dictor** для **macOS (Apple Silicon / `aarch64-apple-darwin`)** на чистом Rust + AppKit (`objc2`), `CGEventTap`, `CoreAudio` (`cpal`) и `NSPasteboard` (PR #1 от `dumatel42`).
- Параллельное выполнение живой диктовки и офлайн-распознавания аудиофайлов на двух отдельных ASR-потоках (`tinyasr-dictation` и фоновый `tinyasr-import` поверх общей модели `Arc<Models>`) для **Windows** и **macOS**.
- Автоматическая сборка и публикация релизов для **Windows x64** (`dictor.exe`) и **macOS Apple Silicon** (`Dictor-macos-arm64.dmg`, `Dictor-macos-arm64.zip`) через GitHub Actions (`.github/workflows/ci.yml`, `.github/workflows/release.yml`) и опция `--package` в `scripts/build-macos-app.sh`.

### Исправлено
- Восстановлен строгий белый список переносимых форматов при снимке буфера обмена Windows (`src/clipboard/paste.rs`).
- Добавлена немедленная отправка ошибки `AsrUiEvent::FileFinished(Err(...))` и сброс `import_busy` при сбое отправки команды в поток импорта (`src/asr/worker.rs`).
- Расширен тест параллельности в `tests/asr_smoke.rs` для проверки обоих порядков запуска (диктовка во время импорта и импорт во время открытой диктовки).
- Пересобран и обновлён портативный Windows-бинарник `dist/dictor.exe` под версию `0.2.0`.

## [0.1.0] - 2026-12-03

### Добавлено
- Первый публичный релиз **Dictor** для Windows 10/11 x64 (`dictor.exe`, `tinyasr` Zipformer2 `en-ru-uk`, Silero VAD, WASAPI, оверлей Direct2D, восстановление черновиков и офлайн-импорт аудиофайлов).
