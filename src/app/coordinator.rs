use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
use crossbeam_channel::unbounded;
use crossbeam_channel::{Receiver, Sender};

use crate::app::single_instance::SingleInstanceGuard;
use crate::asr::engine::AsrEngine;
use crate::asr::worker::{AsrCommand, AsrUiEvent, AsrWorkerHandle};
use crate::audio::capture::{AudioCaptureHandle, CaptureOutcome};
use crate::audio::chime;
use crate::clipboard::paste::{PasteOutcome, WindowTarget, current_target, paste_text_and_restore};
use crate::control::{
    ControlCommand, execute_with_options as execute_control, is_stop_phrase, list_controls,
    parse_commands, strip_stop_phrase,
};
use crate::hotkey::PlatformKeyboardHook;
use crate::live::{LiveEvent, LiveHandle};
use crate::hotkey::state::HotkeyCommand;
use crate::storage::autostart::sync_autostart;
use crate::storage::config::UserConfig;
use crate::storage::draft::DraftSession;
use crate::storage::history::HistoryStore;
use crate::storage::logger::{LogLevel, log_event};
use crate::storage::paths;
use crate::storage::recordings::{self, Recording};
use crate::ui::icon::IconState;
use crate::ui::{
    HOTKEY_CAPTURE_RX, ImportAction, ImportWindow, OverlayModel, OverlayPhase, OverlayWindow,
    SettingsAction, SettingsWindow, TrayAction, TrayController,
};
use crate::update::apply::{ApplyLaunchOutcome, prepare_and_launch_apply};
use crate::update::transport::open_url_in_browser;
use crate::update::{
    REPO_URL, ReleaseTarget, StagedUpdate, UpdateCommand, UpdateHandle, UpdateStatus,
    UpdateUiEvent, build_release_target, is_check_due,
};

const HANDS_FREE_LIMIT: Duration = Duration::from_secs(15 * 60);

#[cfg(target_os = "windows")]
#[derive(Clone, Copy)]
struct WakeHandle(isize);

#[cfg(target_os = "windows")]
impl WakeHandle {
    fn post(self) {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.0 as *mut _)),
                crate::ui::WM_APP_COORDINATOR_WAKE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

#[cfg(target_os = "macos")]
use crate::ui::macos::WakeHandle;

fn spawn_wake_bridge<T: Send + 'static>(
    name: &str,
    rx: Receiver<T>,
    ev_tx: Sender<InternalEvent>,
    wake: WakeHandle,
    map: impl Fn(T) -> InternalEvent + Send + 'static,
) -> Result<(), String> {
    thread::Builder::new()
        .name(name.to_string())
        .spawn(move || {
            while let Ok(item) = rx.recv() {
                let _ = ev_tx.send(map(item));
                wake.post();
            }
        })
        .map(|_| ())
        .map_err(|e| format!("spawn {name}: {e}"))
}

enum InternalEvent {
    Hotkey(HotkeyCommand),
    Asr(AsrUiEvent),
    Settings(SettingsAction),
    Import(ImportAction),
    Update(UpdateUiEvent),
    #[cfg(target_os = "macos")]
    Tray(TrayAction),
    PasteFinished {
        session_id: u64,
        outcome: PasteOutcome,
    },
    Live(LiveEvent),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DictationState {
    Idle,
    Capturing,
    Stopping {
        cancelled: bool,
        paste_target: Option<WindowTarget>,
    },
    Recognizing {
        paste_target: Option<WindowTarget>,
    },
    Pasting,
}

pub fn run_application(
    engine: AsrEngine,
    instance_guard: &SingleInstanceGuard,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let _ = instance_guard;
        win32_runner::run(engine)
    }

    #[cfg(target_os = "macos")]
    {
        crate::ui::macos::run_macos_application(engine, instance_guard)
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (engine, instance_guard);
        Err("Unsupported platform".into())
    }
}

pub(crate) struct AppCoordinator {
    #[cfg(target_os = "windows")]
    hwnd: windows::Win32::Foundation::HWND,
    #[cfg(target_os = "macos")]
    mtm: objc2::MainThreadMarker,
    wake: WakeHandle,

    config: UserConfig,
    history: HistoryStore,
    paused: bool,

    tray: TrayController,
    overlay: OverlayWindow,
    settings: SettingsWindow,
    import: ImportWindow,
    import_cancel: Option<Arc<AtomicBool>>,
    _hook: PlatformKeyboardHook,

    asr: AsrWorkerHandle,
    models: Arc<tinyasr::Models>,
    low_cpu: bool,
    live: Option<LiveHandle>,
    updater: UpdateHandle,
    active_audio: Option<AudioCaptureHandle>,
    mic_test_audio: Option<AudioCaptureHandle>,
    paste_worker: Option<thread::JoinHandle<()>>,

    event_tx: Sender<InternalEvent>,
    event_rx: Receiver<InternalEvent>,

    active_session_id: u64,
    active_cancel_flag: Option<Arc<AtomicBool>>,
    active_recording: Option<Arc<Recording>>,
    /// True while the in-app DICTATE NOW box owns the current session:
    /// no paste target, works while paused, results go to the Settings box.
    box_session: bool,
    /// Button-activated hands-free session (Advanced): after the hotkey /
    /// mouse side button / double-tap starts capture, commands and
    /// dictation continue utterance after utterance until the button is
    /// pressed again, Esc, or «رسا تمام» / «رسا ایست». There is no
    /// wake-word or always-listening mode.
    continuous_listening: bool,
    /// Last executed command chain, for «دوباره» / «بیشتر».
    last_commands: Vec<ControlCommand>,
    /// Last dictated (non-command) text, for «ترجمه کن» alone.
    last_dictated: String,
    /// Last live partial + when it last changed (continuous auto-finalize).
    last_partial: (String, Option<Instant>),
    /// A continuous utterance flush is in flight (capture stays live).
    continuous_flush: bool,
    /// Restarting capture inside continuous listening: no chime/flicker.
    seamless_restart: bool,
    capture_started_at: Option<Instant>,
    capture_target: Option<WindowTarget>,
    draft_path: Option<PathBuf>,
    recovered_draft: bool,
    state: DictationState,
    asr_failed: bool,
    session_status: Option<OverlayPhase>,
    overlay_model: OverlayModel,
    error_hide_ticks: u32,
    /// Last error shown in the pill; identical repeats are suppressed
    /// for a few minutes so a periodic fault cannot flash the box.
    last_error_shown: Option<(String, Instant)>,
    /// After a successful paste, keep the Writing pill ~600ms, then hide.
    success_hide_at: Option<Instant>,
    update_status: UpdateStatus,
    pending_apply: Option<StagedUpdate>,
    last_auto_check_tick: Instant,
}

impl AppCoordinator {
    fn init_storage() -> (UserConfig, HistoryStore, Option<PathBuf>, bool) {
        // Ensure the data dir exists before any load/save below (fresh machines).
        let _ = paths::ensure_app_data_dir();
        let config = UserConfig::load_default_location();
        // Task §3: log the loaded binding so a silent mismatch (RCtrl vs
        // RCtrl+VK vs Ctrl+Win) is visible instead of a dead background trigger.
        log_event(
            LogLevel::Info,
            "hotkey",
            format!(
                "active binding={} mode={:?} threshold={}ms lang={:?}",
                config.hotkey.display_label(),
                config.trigger_mode,
                config.hold_threshold_ms,
                config.language_mode
            ),
        );
        let mut history = if config.persist_history {
            HistoryStore::load_default_location()
        } else {
            HistoryStore::default()
        };
        let mut recovered_draft = false;
        let draft_path = if config.persist_history {
            paths::draft_file_path().ok().filter(|path| {
                match DraftSession::recover(path, &mut history, HistoryStore::save_default_location)
                {
                    Ok(recovered) => {
                        recovered_draft = recovered;
                        if recovered {
                            log_event(
                                LogLevel::Info,
                                "draft",
                                "Recovered a saved checkpoint into history",
                            );
                        }
                        true
                    }
                    Err(_) => {
                        log_event(
                            LogLevel::Warn,
                            "draft",
                            "Existing checkpoint preserved after failed recovery",
                        );
                        false
                    }
                }
            })
        } else {
            None
        };
        (config, history, draft_path, recovered_draft)
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn new_macos(
        engine: AsrEngine,
        mtm: objc2::MainThreadMarker,
    ) -> Result<Self, String> {
        let (config, history, draft_path, recovered_draft) = Self::init_storage();
        let (event_tx, event_rx) = unbounded::<InternalEvent>();
        let wake = WakeHandle;

        let (hk_tx, hk_rx) = unbounded::<HotkeyCommand>();
        spawn_wake_bridge(
            "hk-bridge",
            hk_rx,
            event_tx.clone(),
            wake,
            InternalEvent::Hotkey,
        )?;

        let hook = PlatformKeyboardHook::install(
            config.hotkey.clone(),
            config.trigger_mode,
            config.hold_threshold_ms,
            hk_tx,
        )?;

        let models = engine.models().clone();
        let low_cpu = engine.cpu_profile().low_cpu;
        let ev_tx_asr = event_tx.clone();
        let asr = AsrWorkerHandle::spawn(
            engine,
            Box::new(move |ev| {
                let _ = ev_tx_asr.send(InternalEvent::Asr(ev));
                wake.post();
            }),
        );

        let ev_tx_upd = event_tx.clone();
        let updater = UpdateHandle::spawn(Box::new(move |ev| {
            let _ = ev_tx_upd.send(InternalEvent::Update(ev));
            wake.post();
        }));

        let (set_tx, set_rx) = unbounded::<SettingsAction>();
        spawn_wake_bridge(
            "settings-bridge",
            set_rx,
            event_tx.clone(),
            wake,
            InternalEvent::Settings,
        )?;

        let (tray_tx, tray_rx) = unbounded::<TrayAction>();
        spawn_wake_bridge(
            "tray-bridge",
            tray_rx,
            event_tx.clone(),
            wake,
            InternalEvent::Tray,
        )?;

        let mut tray = TrayController::install(tray_tx, wake, mtm)?;
        tray.set_state(IconState::Idle, &config.hotkey.display_label());
        tray.set_history(&history.items);

        let overlay = OverlayWindow::create(mtm)?;
        let settings = SettingsWindow::create(config.clone(), set_tx, wake, mtm)?;
        let (import_tx, import_rx) = unbounded();
        spawn_wake_bridge(
            "import-bridge",
            import_rx,
            event_tx.clone(),
            wake,
            InternalEvent::Import,
        )?;
        let import = ImportWindow::create(import_tx, wake, mtm)?;

        Ok(Self {
            mtm,
            wake,
            overlay_model: OverlayModel {
                show_live_text: config.show_live_text,
                ..Default::default()
            },
            config,
            history,
            paused: false,
            tray,
            overlay,
            settings,
            import,
            import_cancel: None,
            _hook: hook,
            asr,
            models,
            low_cpu,
            live: None,
            updater,
            active_audio: None,
            mic_test_audio: None,
            paste_worker: None,
            event_tx,
            event_rx,
            active_session_id: 0,
            active_cancel_flag: None,
            active_recording: None,
            box_session: false,
            continuous_listening: false,
            last_commands: Vec::new(),
            last_dictated: String::new(),
            last_partial: (String::new(), None),
            continuous_flush: false,
            seamless_restart: false,
            capture_started_at: None,
            capture_target: None,
            draft_path,
            recovered_draft,
            state: DictationState::Idle,
            asr_failed: false,
            session_status: None,
            error_hide_ticks: 0,
            last_error_shown: None,
            success_hide_at: None,
            update_status: UpdateStatus::Idle,
            pending_apply: None,
            last_auto_check_tick: Instant::now(),
        })
    }

    pub(crate) fn on_startup(&mut self) {
        if self.recovered_draft {
            self.show_status(OverlayPhase::Notice(
                "Draft restored to tray history.".into(),
            ));
        }
        #[cfg(target_os = "macos")]
        let needs_ax = !crate::hotkey::macos_tap::MacosEventTap::is_trusted_cached();
        #[cfg(not(target_os = "macos"))]
        let needs_ax = false;

        if !self.config.first_run_completed || needs_ax {
            self.settings.show(&self.config);
        }

        self.sync_update_ui();
        if is_check_due(
            self.config.auto_check_updates,
            self.config.last_update_check_unix_ms,
            paths::unix_time_ms(),
        ) {
            self.start_update_check(false);
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn sync_macos_dock(&self) {
        let any_open = self.settings.is_visible() || self.import.is_visible();
        crate::ui::macos::sync_dock_visibility(any_open, self.mtm);
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn show_settings_from_ipc(&mut self) {
        self.settings.show(&self.config);
        self.sync_macos_dock();
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn drain_and_sync(&mut self) {
        self.drain_events();
        self.sync_macos_dock();
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn on_tick_macos(&mut self, check_ax: bool) {
        self.on_ui_tick();
        if check_ax && self.settings.is_visible() {
            self.settings.refresh_accessibility_status();
        }
        self.sync_macos_dock();
    }

    fn on_ui_tick(&mut self) {
        self.drain_events();
        // Button-activated session: each finished utterance is followed
        // by a fresh capture until the button / Esc / «رسا تمام» ends it.
        // Capture never starts on its own while idle.
        if self.continuous_listening
            && self.state == DictationState::Idle
            && self.config.is_advanced()
            && !self.paused
            && self.mic_test_audio.is_none()
        {
            self.success_hide_at = None;
            self.error_hide_ticks = 0;
            self.seamless_restart = true;
            self.start_dictation(true);
            if self.state != DictationState::Capturing {
                self.continuous_listening = false;
            }
        }
        // Continuous dictation auto-finalize: partial unchanged for a
        // beat and the mic is quiet -> commit this utterance, then the
        // restart above keeps listening for the next one.
        if self.continuous_listening
            && self.state == DictationState::Capturing
            && !self.last_partial.0.trim().is_empty()
            && self
                .last_partial
                .1
                .is_some_and(|at| at.elapsed() >= Duration::from_millis(1400))
            && self.overlay_model.level_rms < 0.02
            && !self.continuous_flush
        {
            self.continuous_flush = true;
            self.last_partial = (String::new(), None);
            self.asr.send(AsrCommand::ResetSession {
                session_id: self.active_session_id,
                flush: true,
            });
        }
        self.drain_audio();
        if let Ok(mut rx_guard) = HOTKEY_CAPTURE_RX.try_lock()
            && rx_guard.is_some()
        {
            self.settings.poll_hotkey_capture(&mut rx_guard);
        }
        if self.state == DictationState::Capturing {
            // Keep the pill's elapsed timer ticking while listening (brief §4).
            if let Some(start) = self.capture_started_at {
                self.overlay_model.elapsed = start.elapsed();
            }
            self.overlay.update(self.overlay_model.clone());
        } else if self
            .success_hide_at
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.success_hide_at = None;
            if self.state == DictationState::Idle {
                self.overlay.hide();
            }
        } else if self.error_hide_ticks > 0 {
            self.error_hide_ticks -= 1;
            if self.error_hide_ticks == 0 && self.state == DictationState::Idle {
                self.overlay.hide();
            }
        }
        #[cfg(target_os = "windows")]
        self.overlay.maintain_z_order();

        if self.last_auto_check_tick.elapsed() >= Duration::from_secs(600) {
            self.last_auto_check_tick = Instant::now();
            if !self.update_status.is_busy()
                && self.pending_apply.is_none()
                && is_check_due(
                    self.config.auto_check_updates,
                    self.config.last_update_check_unix_ms,
                    paths::unix_time_ms(),
                )
            {
                self.start_update_check(false);
            }
        }
    }

    fn drain_events(&mut self) {
        while let Ok(ev) = self.event_rx.try_recv() {
            match ev {
                InternalEvent::Hotkey(cmd) => self.on_hotkey_command(cmd),
                InternalEvent::Asr(asrev) => self.on_asr_event(asrev),
                InternalEvent::Settings(sact) => self.on_settings_action(sact),
                InternalEvent::Import(action) => self.on_import_action(action),
                InternalEvent::Update(uev) => self.on_update_event(uev),
                InternalEvent::Live(ev) => self.on_live_event(ev),
                #[cfg(target_os = "macos")]
                InternalEvent::Tray(act) => self.on_tray_action(act),
                InternalEvent::PasteFinished {
                    session_id,
                    outcome,
                } => self.on_paste_finished(session_id, outcome),
            }
        }
    }

    fn on_tray_action(&mut self, act: TrayAction) {
        match act {
            TrayAction::OpenSettings => self.settings.show(&self.config),
            TrayAction::ImportAudio => self.import.show(self.config.language_mode),
            TrayAction::TogglePause => self.toggle_pause(),
            TrayAction::CopyHistory(_) => {}
            TrayAction::OpenRecordings => self.open_recordings(),
            TrayAction::RecoverRecording => self.recover_recording(),
            TrayAction::TriggerUpdate => {
                if let Some(target) = self.update_status.available_target().cloned()
                    && !matches!(self.update_status, UpdateStatus::WaitingForIdle(_))
                {
                    self.start_update_download(target);
                } else {
                    self.settings.show(&self.config);
                }
            }
            TrayAction::ShowPillTest => self.show_pill_test(),
            TrayAction::About => {
                #[cfg(target_os = "windows")]
                {
                    use windows::Win32::UI::WindowsAndMessaging::{
                        MB_ICONINFORMATION, MB_OK, MessageBoxW,
                    };
                    use windows::core::PCWSTR;
                    let title: Vec<u16> = "Rasa - About"
                        .encode_utf16()
                        .chain(std::iter::once(0))
                        .collect();
                    let body: Vec<u16> = format!(
                        "Rasa {}\nOffline speech-to-text (tinyasr en-fa + Silero VAD).\nHold {} to dictate (FA/EN), double-tap Left Ctrl for hands-free.\nData: %APPDATA%\\TinyASR-FA\nSource: {REPO_URL}\nGPL-3.0-or-later.",
                        crate::update::current_version(),
                        self.config.hotkey.display_label()
                    )
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                    unsafe {
                        let _ = MessageBoxW(
                            None,
                            PCWSTR(body.as_ptr()),
                            PCWSTR(title.as_ptr()),
                            MB_OK | MB_ICONINFORMATION,
                        );
                    }
                }
            }
            TrayAction::Exit => self.request_exit(),
        }
    }

    /// Tray "Show pill test" (brief §7): flashes the pill in Listening state.
    fn show_pill_test(&mut self) {
        self.overlay_model = OverlayModel {
            phase: OverlayPhase::Listening,
            level_rms: 0.35,
            live_text: String::new(),
            show_live_text: true,
            lang_tag: "FA".to_string(),
            elapsed: Duration::ZERO,
            eco: crate::asr::engine::AsrCpuProfile::detect().low_cpu,
            shown_at: Some(Instant::now()),
            scale: self.config.overlay_scale_percent as f32 / 100.0,
            position: self.config.overlay_position,
            subtitle_original: String::new(),
            subtitle_translated: String::new(),
        };
        self.overlay.update(self.overlay_model.clone());
        self.error_hide_ticks = 110;
    }

    fn request_exit(&self) {
        #[cfg(target_os = "windows")]
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
        }
        #[cfg(target_os = "macos")]
        crate::ui::macos::request_quit();
    }

    fn drain_audio(&mut self) {
        if let Some(capture) = self.active_audio.as_ref() {
            if self.state == DictationState::Capturing {
                self.overlay_model.level_rms = capture.level();
                if self.overlay_model.phase == OverlayPhase::Starting && capture.has_started() {
                    self.capture_started_at = Some(Instant::now());
                    self.overlay_model.phase = OverlayPhase::Listening;
                    chime::play_start(self.config.sound_cues);
                }
            }
            if let Some(outcome) = capture.finished() {
                self.on_capture_finished(outcome);
            }
        }
        if self.state == DictationState::Capturing
            && self
                .capture_started_at
                .is_some_and(|start| start.elapsed() >= HANDS_FREE_LIMIT)
            && (PlatformKeyboardHook::is_hands_free() || self.continuous_listening)
        {
            log_event(
                LogLevel::Info,
                "audio",
                "Hands-free capture reached the 15 minute limit",
            );
            self.session_status = Some(OverlayPhase::Notice(
                "15 minutes of recording saved.".into(),
            ));
            self.continuous_listening = false;
            self.stop_capture(self.original_target(), false);
            chime::play_stop(self.config.sound_cues);
        }
        if let Some(test) = self.mic_test_audio.as_ref() {
            self.settings.set_mic_level(test.level());
            if let Some(outcome) = test.finished() {
                self.stop_mic_test();
                if let Some(error) = outcome.failure {
                    self.show_status(OverlayPhase::Error(error));
                }
            }
        }
    }

    fn set_tray_state(&mut self) {
        let icon = if self.state == DictationState::Capturing {
            IconState::Listening
        } else if self.paused {
            IconState::Paused
        } else {
            IconState::Idle
        };
        self.tray
            .set_state(icon, &self.config.hotkey.display_label());
    }

    fn sync_tray_history(&mut self) {
        #[cfg(target_os = "macos")]
        self.tray.set_history(&self.history.items);
    }

    fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        PlatformKeyboardHook::set_paused(self.paused);
        if self.paused {
            self.continuous_listening = false;
            if self.state == DictationState::Capturing {
                self.cancel_dictation();
            }
        }
        self.set_tray_state();
    }

    /// DICTATE NOW box: button down. Works while paused, without tray/hook,
    /// without any foreground-window requirement (task §3).
    fn start_dictation_box(&mut self) {
        if self.state != DictationState::Idle {
            return;
        }
        log_event(LogLevel::Info, "dictate-box", "hold started (button)");
        self.stop_mic_test();
        self.continuous_listening = false;
        self.box_session = true;
        self.start_dictation(true);
        // Box mode never pastes into another app: drop the capture target.
        self.capture_target = None;
    }

    /// DICTATE NOW box: button up. Finalize into the box (no paste).
    fn stop_dictation_box(&mut self) {
        log_event(LogLevel::Info, "dictate-box", "hold released (button)");
        if self.state == DictationState::Capturing {
            self.stop_capture(None, false);
            chime::play_stop(self.config.sound_cues);
        }
    }

    fn on_hotkey_command(&mut self, cmd: HotkeyCommand) {
        // Activation is button-only: hotkey, bound mouse side button, or
        // double-tap Left Ctrl. Hands-free starts in Advanced mode keep
        // the session open for commands + dictation until toggled off.
        match cmd {
            HotkeyCommand::StartRecording if !self.paused && self.state == DictationState::Idle => {
                self.stop_mic_test();
                let hands_free = PlatformKeyboardHook::is_hands_free();
                self.start_dictation(true);
                self.continuous_listening = hands_free
                    && self.config.is_advanced()
                    && self.state == DictationState::Capturing;
            }
            HotkeyCommand::StopAndFinalize if self.state == DictationState::Capturing => {
                self.continuous_listening = false;
                let target = current_target();
                let was_listening = self.overlay_model.phase == OverlayPhase::Listening;
                self.stop_capture(target, false);
                chime::play_stop(self.config.sound_cues && was_listening);
            }
            HotkeyCommand::CancelRecording => {
                self.continuous_listening = false;
                self.cancel_dictation();
            }
            _ => {}
        }
    }

    /// Expand «دوباره» to the last chain; `None` when there is nothing
    /// to repeat. Stop/show-controls are handled by the caller.
    fn resolve_commands(&self, commands: Vec<ControlCommand>) -> Option<Vec<ControlCommand>> {
        let mut out = Vec::new();
        for command in commands {
            if command == ControlCommand::RepeatLast {
                if self.last_commands.is_empty() {
                    return None;
                }
                out.extend(self.last_commands.iter().cloned());
            } else {
                out.push(command);
            }
        }
        Some(out)
    }

    fn show_guide_notice(&mut self) {
        self.session_status = Some(OverlayPhase::Notice(
            "بگو: کروم رو باز کن | اسکرول کن پایین | ارسال رو بزن | صفحه رو ترجمه کن | زوم کن | راست‌کلیک کن | قفل کن | پخش کن | مکث کن | ترجمه کن | تنظیمات رسا | دوباره"
                .into(),
        ));
    }

    fn show_controls_notice(&mut self) {
        match list_controls() {
            Ok(labels) => {
                self.session_status = Some(OverlayPhase::Notice(
                    labels.into_iter().take(10).collect::<Vec<_>>().join(" | "),
                ));
            }
            Err(error) => {
                self.session_status = Some(OverlayPhase::Error(error));
            }
        }
    }

    fn begin_asr(&mut self, recording: Arc<Recording>) {
        self.active_session_id = self.active_session_id.wrapping_add(1);
        let cancel_flag = Arc::new(AtomicBool::new(false));
        self.active_cancel_flag = Some(cancel_flag.clone());
        self.active_recording = Some(recording.clone());
        self.asr_failed = false;
        self.session_status = None;
        self.error_hide_ticks = 0;
        self.asr.send(AsrCommand::StartSession {
            session_id: self.active_session_id,
            language_mode: self.config.language_mode,
            cancel_flag,
            recording,
            draft_path: self.draft_path.clone(),
            dictionary: self.config.dictionary.clone(),
            snippets: if self.config.personal_dictionary_enabled {
                self.config.snippets.clone()
            } else {
                Vec::new()
            },
            ollama: self.config.ollama.clone(),
            whisper: self.config.whisper.clone(),
            postprocess: crate::asr::postprocess::PostprocessOptions {
                punctuation_commands: self.config.punctuation_commands_enabled,
                personal_dictionary: self.config.personal_dictionary_enabled,
                mixed_language_names: self.config.mixed_language_names_enabled,
                persian_formatting: self.config.persian_formatting_enabled,
                voice_emoji: self.config.voice_emoji_enabled,
            },
        });
    }

    fn start_dictation(&mut self, show_overlay: bool) {
        // %TEMP% fallback (task §6): storage trouble must not abort dictation.
        let (folder, used_temp_fallback) = recordings::folder_with_fallback();
        if used_temp_fallback {
            log_event(
                LogLevel::Warn,
                "recordings",
                format!(
                    "Recordings folder unavailable; using TEMP {}",
                    folder.display()
                ),
            );
            if self.box_session {
                self.settings.set_dictate_status(&format!(
                    "Recordings folder unavailable — using {}",
                    folder.display()
                ));
            }
        }
        let result = Ok::<_, String>(folder).and_then(|folder| {
            let recording = Recording::new(&folder);
            let audio = AudioCaptureHandle::start(
                self.config.input_device_id.clone(),
                Some(recording.clone()),
            )?;
            Ok((recording, audio))
        });
        let (recording, audio) = match result {
            Ok(session) => session,
            Err(error) => {
                PlatformKeyboardHook::abort_recording();
                self.show_status(OverlayPhase::Error(error));
                return;
            }
        };
        self.active_audio = Some(audio);
        self.capture_started_at = None;
        self.capture_target = current_target();
        self.begin_asr(recording);
        self.state = DictationState::Capturing;
        self.set_tray_state();
        let seamless = std::mem::take(&mut self.seamless_restart);
        if seamless {
            self.capture_started_at = Some(Instant::now());
            self.overlay_model.phase = OverlayPhase::Listening;
            self.overlay_model.live_text.clear();
            if show_overlay {
                self.overlay.update(self.overlay_model.clone());
            }
            return;
        }
        self.overlay_model = OverlayModel {
            phase: OverlayPhase::Starting,
            level_rms: 0.0,
            live_text: String::new(),
            show_live_text: self.config.show_live_text,
            lang_tag: match self.config.language_mode {
                crate::storage::config::LanguageMode::Auto => "FA+EN".to_string(),
                crate::storage::config::LanguageMode::Fa => "FA".to_string(),
                crate::storage::config::LanguageMode::En => "EN".to_string(),
            },
            elapsed: Duration::ZERO,
            eco: crate::asr::engine::AsrCpuProfile::detect().low_cpu,
            shown_at: Some(Instant::now()),
            scale: self.config.overlay_scale_percent as f32 / 100.0,
            position: self.config.overlay_position,
            subtitle_original: String::new(),
            subtitle_translated: String::new(),
        };
        if show_overlay {
            self.overlay.update(self.overlay_model.clone());
        } else {
            self.overlay.hide();
        }
    }

    fn stop_capture(&mut self, paste_target: Option<WindowTarget>, cancelled: bool) {
        self.state = DictationState::Stopping {
            cancelled,
            paste_target,
        };
        PlatformKeyboardHook::hold_finalization();
        if let Some(capture) = self.active_audio.as_mut() {
            capture.request_stop();
        }
        self.set_tray_state();
        if cancelled {
            self.overlay.hide();
        } else {
            self.overlay_model.phase = OverlayPhase::Finalizing;
            self.overlay_model.level_rms = 0.0;
            self.overlay.update(self.overlay_model.clone());
        }
    }

    fn cancel_dictation(&mut self) {
        if matches!(self.state, DictationState::Idle | DictationState::Pasting) {
            return;
        }
        if let Some(flag) = self.active_cancel_flag.take() {
            flag.store(true, Ordering::Release);
        }
        self.asr.send(AsrCommand::CancelSession {
            session_id: self.active_session_id,
            draft_path: self.draft_path.clone(),
        });
        if self.active_audio.is_some() {
            self.stop_capture(None, true);
        } else {
            self.end_session();
        }
    }

    fn on_capture_finished(&mut self, outcome: CaptureOutcome) {
        drop(self.active_audio.take());
        let (cancelled, target) = match self.state {
            DictationState::Capturing => (false, self.original_target()),
            DictationState::Stopping {
                cancelled,
                paste_target,
            } => (cancelled, paste_target),
            _ => return,
        };
        if self.session_status.is_none()
            && !cancelled
            && let Some(mut warning) = outcome.warning()
        {
            if self
                .active_recording
                .as_ref()
                .is_some_and(|recording| recording.has_audio())
            {
                warning.push_str("  Captured audio saved in the recordings folder.");
            }
            self.session_status = Some(OverlayPhase::Error(warning));
        }
        if cancelled || self.asr_failed {
            self.end_session();
            return;
        }
        let paste_target = if outcome.failure.is_some() {
            self.original_target()
                .filter(|window| target == Some(*window))
        } else {
            target
        };
        self.begin_finalization(paste_target);
    }

    fn original_target(&self) -> Option<WindowTarget> {
        self.capture_target
            .filter(|&target| current_target() == Some(target))
    }

    fn begin_finalization(&mut self, paste_target: Option<WindowTarget>) {
        self.state = DictationState::Recognizing { paste_target };
        PlatformKeyboardHook::hold_finalization();
        self.set_tray_state();
        self.overlay_model.phase = OverlayPhase::Finalizing;
        self.overlay_model.level_rms = 0.0;
        self.overlay.update(self.overlay_model.clone());
        self.asr.send(AsrCommand::FinishSession {
            session_id: self.active_session_id,
        });
    }

    fn recover_recording(&mut self) {
        if self.state != DictationState::Idle {
            return;
        }
        match recordings::latest_unfinished() {
            Ok(Some(recording)) => {
                self.begin_asr(recording);
                self.overlay_model.live_text.clear();
                self.session_status = Some(OverlayPhase::Notice(
                    "Recording transcribed. Text is in the recordings folder.".into(),
                ));
                self.begin_finalization(None);
            }
            Ok(None) => self.show_status(OverlayPhase::Notice("No unfinished recordings".into())),
            Err(error) => self.show_status(OverlayPhase::Error(format!(
                "Could not open saved recording: {error}"
            ))),
        }
    }

    fn open_recordings(&mut self) {
        let path = recordings::folder().and_then(|folder| {
            fs::create_dir_all(&folder)?;
            Ok(folder)
        });
        match path {
            Ok(folder) => {
                #[cfg(target_os = "windows")]
                {
                    use std::os::windows::ffi::OsStrExt;
                    use windows::Win32::UI::Shell::ShellExecuteW;
                    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
                    use windows::core::{PCWSTR, w};

                    let wide: Vec<u16> = folder
                        .as_os_str()
                        .encode_wide()
                        .chain(std::iter::once(0))
                        .collect();
                    let result = unsafe {
                        ShellExecuteW(
                            Some(self.hwnd),
                            w!("open"),
                            PCWSTR(wide.as_ptr()),
                            PCWSTR::null(),
                            PCWSTR::null(),
                            SW_SHOWNORMAL,
                        )
                    };
                    if result.0 as isize <= 32 {
                        self.show_status(OverlayPhase::Error(
                            "Could not open recordings folder".into(),
                        ));
                    }
                }
                #[cfg(target_os = "macos")]
                {
                    if std::process::Command::new("open")
                        .arg(&folder)
                        .spawn()
                        .is_err()
                    {
                        self.show_status(OverlayPhase::Error(
                            "Could not open recordings folder".into(),
                        ));
                    }
                }
            }
            Err(error) => self.show_status(OverlayPhase::Error(error.to_string())),
        }
    }

    fn on_asr_event(&mut self, event: AsrUiEvent) {
        match event {
            AsrUiEvent::FileProgress(percent) => self.import.progress(percent),
            AsrUiEvent::FileFinished(result) => {
                self.import_cancel = None;
                self.import.finish(result);
                self.try_apply_pending_update();
            }
            AsrUiEvent::Partial { session_id, text } => {
                if session_id == self.active_session_id
                    && matches!(
                        self.state,
                        DictationState::Capturing | DictationState::Recognizing { .. }
                    )
                {
                    if self.box_session {
                        self.settings.set_dictate_partial(&text);
                    }
                    if self.last_partial.0 != text {
                        self.last_partial = (text.clone(), Some(Instant::now()));
                    }
                    // Stop phrase ends the button-activated session
                    // («رسا تمام» / «رسا ایست») without touching the key.
                    if self.state == DictationState::Capturing && is_stop_phrase(&text) {
                        self.continuous_listening = false;
                        let target = self.original_target();
                        self.stop_capture(target, false);
                        chime::play_stop(self.config.sound_cues);
                        return;
                    }
                    self.overlay_model.live_text = text;
                    self.overlay.update(self.overlay_model.clone());
                }
            }
            AsrUiEvent::Completed {
                session_id,
                text,
                language,
            } => {
                if session_id != self.active_session_id {
                    return;
                }
                // Continuous flush: capture is still live (state stays
                // Capturing); the utterance is handled in place and
                // listening continues seamlessly.
                let flushed = self.continuous_flush && self.state == DictationState::Capturing;
                if flushed {
                    self.continuous_flush = false;
                }
                let paste_target = match self.state {
                    DictationState::Recognizing { paste_target } => paste_target,
                    DictationState::Capturing if flushed => current_target(),
                    _ => return,
                };
                // Final-text stop check: partials may never show the full
                // «رسا تمام» before auto-finalize, so the completed text
                // must end continuous listening too (else it restarts).
                if is_stop_phrase(&text) {
                    self.continuous_listening = false;
                    if flushed {
                        PlatformKeyboardHook::abort_recording();
                        self.cancel_dictation();
                        chime::play_stop(self.config.sound_cues);
                        return;
                    }
                }
                let text = strip_stop_phrase(&text);
                let transcript_saved = self.active_recording.as_ref().is_some_and(|recording| {
                    recording.has_audio() && recording.save_text(&text).is_ok()
                });
                if !transcript_saved && !text.trim().is_empty() {
                    self.session_status = Some(OverlayPhase::Error(
                        "Could not write TXT. The WAV can be re-transcribed.".into(),
                    ));
                    log_event(
                        LogLevel::Error,
                        "storage",
                        "Could not save final transcript",
                    );
                }
                if text.trim().is_empty() {
                    if matches!(self.session_status, Some(OverlayPhase::Notice(_))) {
                        self.session_status =
                            Some(OverlayPhase::Notice("No speech — try again".into()));
                    }
                    if self.box_session {
                        self.settings.set_dictate_status("No speech — try again");
                    }
                    if flushed {
                        self.session_status = None;
                        self.overlay_model.phase = OverlayPhase::Listening;
                        self.overlay_model.live_text.clear();
                        self.overlay.update(self.overlay_model.clone());
                    } else {
                        self.end_session();
                    }
                    return;
                }
                self.history.push_phrase(&text, language);
                self.sync_tray_history();
                let history_saved =
                    !self.config.persist_history || self.history.save_default_location().is_ok();
                if transcript_saved
                    && history_saved
                    && let Some(path) = &self.draft_path
                {
                    let _ = DraftSession::clear(path);
                }

                // DICTATE NOW box: final text goes to the box, never pasted.
                if self.box_session {
                    self.settings.set_dictate_final(&text);
                    self.end_session();
                    return;
                }

                // Commands must execute even with no paste target
                // (focus moved / app switch) — parse before target check.
                let commands = if self.config.voice_commands_active() {
                    let parsed = parse_commands(&text);
                    let parsed = if parsed.is_empty() {
                        // User custom commands from config («دستور سفارشی»).
                        let norm = crate::control::normalize(&text);
                        self.config
                            .custom_commands
                            .iter()
                            .find(|e| crate::control::normalize(&e.from) == norm)
                            .map(|e| vec![ControlCommand::Custom(e.to.clone())])
                            .unwrap_or_default()
                    } else {
                        parsed
                    };
                    self.resolve_commands(parsed).filter(|c| !c.is_empty())
                } else {
                    None
                };
                if commands.is_none() {
                    self.last_dictated = text.clone();
                }
                if let Some(commands) = &commands {
                    if commands.contains(&ControlCommand::StopListening) {
                        self.continuous_listening = false;
                    }
                    self.overlay_model.live_text = commands
                        .iter()
                        .map(|c| c.label())
                        .collect::<Vec<_>>()
                        .join(" ← ");
                    self.overlay.update(self.overlay_model.clone());
                    if *commands != [ControlCommand::ShowControls] {
                        self.last_commands = commands.clone();
                    }
                }
                if commands.as_deref() == Some(&[ControlCommand::OpenRasaSettings]) {
                    self.settings.show(&self.config);
                    self.end_session();
                    return;
                }
                if commands.as_deref() == Some(&[ControlCommand::TranslateScreen]) {
                    if self.config.screen_translate_enabled {
                        let model = self.config.translation_model;
                        let opacity = self.config.overlay_opacity_percent;
                        let font = self.config.subtitle_font_size;
                        let secs = self.config.screen_overlay_seconds;
                        thread::spawn(move || {
                            if let Err(e) =
                                crate::live::screen::translate_screen(model, opacity, font, secs)
                            {
                                log_event(LogLevel::Warn, "screen-translate", format_args!("{e}"));
                            }
                        });
                    }
                    self.end_session();
                    return;
                }
                if commands.as_deref() == Some(&[ControlCommand::ShowGuide])
                    || commands.as_deref() == Some(&[ControlCommand::ShowControls])
                {
                    if commands.as_deref() == Some(&[ControlCommand::ShowGuide]) {
                        self.show_guide_notice();
                    } else {
                        self.show_controls_notice();
                    }
                    if flushed {
                        if let Some(OverlayPhase::Notice(msg)) = self.session_status.take() {
                            self.overlay_model.live_text = msg;
                        }
                        self.overlay_model.phase = OverlayPhase::Listening;
                        self.overlay.update(self.overlay_model.clone());
                    } else {
                        self.end_session();
                    }
                    return;
                }
                if flushed
                    && commands
                        .as_ref()
                        .is_some_and(|c| c.contains(&ControlCommand::StopListening))
                {
                    PlatformKeyboardHook::abort_recording();
                    self.cancel_dictation();
                    chime::play_stop(self.config.sound_cues);
                    return;
                }
                let target = match paste_target {
                    Some(target) => target,
                    None if commands.is_some() => WindowTarget::default(),
                    None => {
                        if flushed {
                            self.overlay_model.phase = OverlayPhase::Listening;
                            self.overlay_model.live_text.clear();
                            self.overlay.update(self.overlay_model.clone());
                        } else {
                            self.end_session();
                        }
                        return;
                    }
                };
                if !flushed {
                    self.overlay_model.phase = OverlayPhase::Finalizing;
                    self.overlay.update(self.overlay_model.clone());
                    self.state = DictationState::Pasting;
                }
                let command = commands.map(|cmds| {
                    cmds.into_iter()
                        .filter(|c| *c != ControlCommand::StopListening)
                        .collect::<Vec<_>>()
                }).filter(|cmds| !cmds.is_empty());
                if flushed {
                    self.overlay_model.phase = OverlayPhase::Listening;
                    self.overlay.update(self.overlay_model.clone());
                    self.capture_target = current_target();
                }
                let tx = self.event_tx.clone();
                let wake = self.wake;
                let uia = self.config.ui_automation_active();
                let translation_model = self.config.translation_model;
                let last_dictated = self.last_dictated.clone();
                match thread::Builder::new()
                    .name("clipboard-paste".into())
                    .spawn(move || {
                        let outcome = match &command {
                            Some(commands) => {
                                let mut result = Ok(());
                                for (i, cmd) in commands.iter().enumerate() {
                                    if i > 0 {
                                        thread::sleep(Duration::from_millis(400));
                                    }
                                    result = match cmd {
                                        ControlCommand::TranslateText(spoken) => {
                                            let source = if spoken.trim().is_empty() {
                                                last_dictated.clone()
                                            } else {
                                                spoken.clone()
                                            };
                                            if source.trim().is_empty() {
                                                Err("Nothing to translate yet — dictate first".into())
                                            } else {
                                                let cancel = AtomicBool::new(false);
                                                crate::live::translate_text_auto(
                                                    translation_model,
                                                    &source,
                                                    &cancel,
                                                    |_, _| {},
                                                )
                                                .and_then(|translated| {
                                                    match paste_text_and_restore(
                                                        &translated,
                                                        target,
                                                    ) {
                                                        PasteOutcome::PastedRestored
                                                        | PasteOutcome::EmptySkipped => Ok(()),
                                                        PasteOutcome::ClipboardLocked(e) => {
                                                            Err(e)
                                                        }
                                                    }
                                                })
                                            }
                                        }
                                        other => execute_control(other, uia),
                                    };
                                    if result.is_err() {
                                        break;
                                    }
                                }
                                match result {
                                    Ok(()) => PasteOutcome::PastedRestored,
                                    Err(error) => PasteOutcome::ClipboardLocked(error),
                                }
                            }
                            None => paste_text_and_restore(&text, target),
                        };
                        if !flushed {
                            let _ = tx.send(InternalEvent::PasteFinished {
                                session_id,
                                outcome,
                            });
                            wake.post();
                        }
                    }) {
                    Ok(worker) => self.paste_worker = Some(worker),
                    Err(error) => self.on_paste_finished(
                        session_id,
                        PasteOutcome::ClipboardLocked(error.to_string()),
                    ),
                }
            }
            AsrUiEvent::Failed { session_id, error } if session_id == self.active_session_id => {
                self.asr_failed = true;
                if self.box_session {
                    self.settings.set_dictate_status(&format!("Error: {error}"));
                }
                let status =
                    OverlayPhase::Error(format!("{error}. Audio saved in the recordings folder."));
                self.session_status = Some(status.clone());
                if self.active_audio.is_none() {
                    self.end_session();
                } else {
                    self.show_status(status);
                }
            }
            _ => {}
        }
    }

    fn on_paste_finished(&mut self, session_id: u64, outcome: PasteOutcome) {
        if session_id != self.active_session_id {
            return;
        }
        self.join_paste_worker();
        let pasted_ok = matches!(
            outcome,
            PasteOutcome::PastedRestored | PasteOutcome::EmptySkipped
        );
        if let PasteOutcome::ClipboardLocked(error) = outcome {
            log_event(
                LogLevel::Warn,
                "clipboard",
                "Automatic paste or clipboard restore did not complete",
            );
            // Brief §6 fallback: keep the text visible for manual Ctrl+C.
            let text = self.overlay_model.live_text.trim().to_string();
            let fallback = if text.is_empty() {
                error
            } else {
                format!("Paste failed — Ctrl+C to copy: {text}")
            };
            self.session_status = Some(OverlayPhase::Error(fallback));
        }
        self.end_session();
        if pasted_ok {
            // Success: no toast; keep "Writing..." ~600ms then auto-hide.
            self.success_hide_at = Some(Instant::now() + Duration::from_millis(600));
        }
    }

    fn end_session(&mut self) {
        self.box_session = false;
        self.active_cancel_flag = None;
        self.active_recording = None;
        self.capture_started_at = None;
        self.capture_target = None;
        self.state = DictationState::Idle;
        self.set_tray_state();
        PlatformKeyboardHook::mark_finalization_done();
        // On the success path the pill stays up briefly (success_hide_at);
        // end_session only hides immediately when an error status follows.
        if !self.continuous_listening
            && (self.session_status.is_some() || self.success_hide_at.is_none())
        {
            self.overlay.hide();
        }
        if let Some(status) = self.session_status.take() {
            self.show_status(status);
        }
        self.try_apply_pending_update();
    }

    fn join_paste_worker(&mut self) {
        if let Some(worker) = self.paste_worker.take() {
            let _ = worker.join();
        }
    }

    fn show_status(&mut self, phase: OverlayPhase) {
        if let OverlayPhase::Error(message) = &phase {
            if self.last_error_shown.as_ref().is_some_and(|(last, at)| {
                last == message && at.elapsed() < Duration::from_secs(300)
            }) {
                return;
            }
            self.last_error_shown = Some((message.clone(), Instant::now()));
        }
        self.overlay_model = OverlayModel {
            phase,
            level_rms: 0.0,
            live_text: String::new(),
            show_live_text: true,
            lang_tag: "FA".to_string(),
            elapsed: Duration::ZERO,
            eco: false,
            shown_at: Some(Instant::now()),
            scale: self.config.overlay_scale_percent as f32 / 100.0,
            position: self.config.overlay_position,
            subtitle_original: String::new(),
            subtitle_translated: String::new(),
        };
        self.overlay.update(self.overlay_model.clone());
        self.error_hide_ticks = 150;
    }

    /// Start/stop live transcribe/translate to match config. Translate
    /// is Advanced-only; transcribe works in both modes.
    fn sync_live(&mut self) {
        let want = self.config.live_subtitles_active();
        let want_translate = self.config.live_translate_active();
        let running = self.live.as_ref().map(|l| (l.translate, l.model));
        if want && running == Some((want_translate, self.config.translation_model)) {
            return;
        }
        self.live = None;
        self.overlay_model.subtitle_original.clear();
        self.overlay_model.subtitle_translated.clear();
        if !want {
            if self.state == DictationState::Idle {
                self.overlay.hide();
            }
            return;
        }
        let ev_tx = self.event_tx.clone();
        let wake = self.wake;
        self.live = Some(LiveHandle::start(
            self.models.clone(),
            self.low_cpu,
            self.config.language_mode,
            want_translate,
            self.config.translation_model,
            Box::new(move |ev| {
                let _ = ev_tx.send(InternalEvent::Live(ev));
                wake.post();
            }),
        ));
    }

    fn on_live_event(&mut self, ev: LiveEvent) {
        // Dictation owns the pill while capturing.
        if self.state != DictationState::Idle {
            return;
        }
        match ev {
            LiveEvent::Subtitle {
                original,
                translated,
            } => {
                if original.is_empty() && translated.is_empty() {
                    self.overlay_model.subtitle_original.clear();
                    self.overlay_model.subtitle_translated.clear();
                    self.overlay.hide();
                    return;
                }
                self.overlay_model.phase = OverlayPhase::Listening;
                self.overlay_model.show_live_text = true;
                self.overlay_model.subtitle_original = original;
                self.overlay_model.subtitle_translated = translated;
                self.overlay_model.position =
                    crate::storage::config::OverlayPosition::BottomCenter;
                self.overlay.update(self.overlay_model.clone());
            }
            LiveEvent::Status(msg) => {
                self.overlay_model.phase = OverlayPhase::Notice(msg);
                self.overlay_model.subtitle_original.clear();
                self.overlay_model.subtitle_translated.clear();
                self.overlay.update(self.overlay_model.clone());
            }
            LiveEvent::Error(msg) => {
                self.live = None;
                self.show_status(OverlayPhase::Error(msg));
            }
        }
    }

    fn on_settings_action(&mut self, action: SettingsAction) {
        match action {
            SettingsAction::OpenImport => self.import.show(self.config.language_mode),
            SettingsAction::DroppedAudio(path) => {
                self.import.show(self.config.language_mode);
                self.on_import_action(ImportAction::Drop(path));
            }
            SettingsAction::ConfigUpdated(new_cfg) => {
                let autostart_changed = new_cfg.autostart != self.config.autostart;
                let device_changed = new_cfg.input_device_id != self.config.input_device_id;
                let hotkey_changed = new_cfg.hotkey != self.config.hotkey
                    || new_cfg.trigger_mode != self.config.trigger_mode
                    || new_cfg.hold_threshold_ms != self.config.hold_threshold_ms;
                if hotkey_changed && self.state == DictationState::Capturing {
                    self.cancel_dictation();
                }
                let prev_last_check = self.config.last_update_check_unix_ms;
                let auto_updates_enabled_now =
                    !self.config.auto_check_updates && new_cfg.auto_check_updates;
                self.config = new_cfg.sanitized();
                if !self.config.is_advanced() {
                    // Simple mode: no button-session continuation either.
                    self.continuous_listening = false;
                }
                self.config.last_update_check_unix_ms =
                    self.config.last_update_check_unix_ms.max(prev_last_check);
                let _ = self.config.save_default_location();

                PlatformKeyboardHook::update_config(
                    self.config.hotkey.clone(),
                    self.config.trigger_mode,
                    self.config.hold_threshold_ms,
                );
                self.overlay_model.show_live_text = self.config.show_live_text;
                self.sync_live();

                self.set_tray_state();

                if autostart_changed && let Err(error) = sync_autostart(self.config.autostart) {
                    self.show_status(OverlayPhase::Error(format!(
                        "Could not configure autostart. {error}"
                    )));
                }
                if device_changed && self.mic_test_audio.is_some() {
                    self.start_mic_test();
                }
                if auto_updates_enabled_now
                    && is_check_due(
                        self.config.auto_check_updates,
                        self.config.last_update_check_unix_ms,
                        paths::unix_time_ms(),
                    )
                {
                    self.start_update_check(false);
                }
            }
            SettingsAction::CheckUpdates => self.start_update_check(true),
            SettingsAction::InstallUpdate => {
                if let Some(target) = self.update_status.available_target().cloned() {
                    self.start_update_download(target);
                }
            }
            SettingsAction::OpenReleaseNotes => {
                let url = self
                    .update_status
                    .available_target()
                    .map(|t| t.release_page_url.clone())
                    .unwrap_or_else(|| format!("{REPO_URL}/releases/latest"));
                if let Err(err) = open_url_in_browser(&url) {
                    self.show_status(OverlayPhase::Error(err));
                }
            }
            SettingsAction::ToggleMicTest(enable) => {
                if enable {
                    self.start_mic_test();
                } else {
                    self.stop_mic_test();
                }
            }
            SettingsAction::DictateHold(true) => self.start_dictation_box(),
            SettingsAction::DictateHold(false) => self.stop_dictation_box(),
            SettingsAction::DictateCopy => {
                let text = self.settings.dictate_text();
                if !text.trim().is_empty() {
                    match crate::clipboard::paste::copy_text_to_clipboard(&text) {
                        Ok(()) => self.settings.set_dictate_status("Copied"),
                        Err(error) => self.settings.set_dictate_status(&error),
                    }
                }
            }
            SettingsAction::MinimizedToTray => {
                self.stop_mic_test();
                if !self.config.first_run_completed {
                    self.config.first_run_completed = true;
                    let _ = self.config.save_default_location();
                }
                self.settings.hide();
                // Minimize must NOT pause the hook (task §2): refresh the
                // tray tooltip so "armed + hotkey" is visible while hidden,
                // and assert the state stays Idle (not Paused).
                log_event(
                    LogLevel::Info,
                    "hotkey",
                    format!(
                        "minimized to tray; hook remains armed paused={} binding={}",
                        self.paused,
                        self.config.hotkey.display_label()
                    ),
                );
                self.set_tray_state();
            }
            SettingsAction::ExitRequested => {
                self.stop_mic_test();
                if !self.config.first_run_completed {
                    self.config.first_run_completed = true;
                    let _ = self.config.save_default_location();
                }
                self.request_exit();
            }
        }
    }

    fn on_import_action(&mut self, action: ImportAction) {
        match action {
            ImportAction::Choose => match self.import.choose() {
                Ok(Some(path)) => self.start_file_import(path),
                Ok(None) => {}
                Err(error) => self.import.report(&error),
            },
            ImportAction::Drop(Ok(path)) => self.start_file_import(path),
            ImportAction::Drop(Err(error)) => self.import.report(&error),
            ImportAction::Cancel => {
                if let Some(flag) = &self.import_cancel {
                    flag.store(true, Ordering::Release);
                    self.import.report("Cancelling recognition...");
                }
            }
            ImportAction::Copy => match self.import.copy() {
                Ok(()) => self.import.report("Text copied."),
                Err(error) => self.import.report(&error),
            },
            ImportAction::Save => match self.import.save() {
                Ok(true) => self.import.report("Text saved to TXT."),
                Ok(false) => {}
                Err(error) => self.import.report(&error),
            },
            #[cfg(target_os = "macos")]
            ImportAction::VisibilityChanged => self.sync_macos_dock(),
        }
    }

    fn start_file_import(&mut self, path: PathBuf) {
        if self.import_cancel.is_some() {
            self.import
                .report("A file is already being processed. Wait for the result or cancel.");
            return;
        }

        let cancel = Arc::new(AtomicBool::new(false));
        self.import_cancel = Some(cancel.clone());
        self.import.progress(0);
        self.import.set_busy(true);
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy();
        self.import.report(&format!("Transcribing {name}..."));
        self.asr.send(AsrCommand::TranscribeFile {
            path,
            language: self.import.language(),
            cancel,
        });
    }

    fn start_mic_test(&mut self) {
        drop(self.mic_test_audio.take());
        if self.state != DictationState::Idle {
            self.settings.set_mic_test_stopped();
            return;
        }
        match AudioCaptureHandle::start(self.config.input_device_id.clone(), None) {
            Ok(h) => self.mic_test_audio = Some(h),
            Err(error) => {
                self.settings.set_mic_test_stopped();
                self.show_status(OverlayPhase::Error(error));
            }
        }
    }

    fn stop_mic_test(&mut self) {
        drop(self.mic_test_audio.take());
        self.settings.set_mic_test_stopped();
    }

    fn sync_update_ui(&mut self) {
        let hotkey_label = self.config.hotkey.display_label();
        self.tray
            .set_update_status(&self.update_status, &hotkey_label);
        self.settings.set_update_status(&self.update_status);
    }

    fn start_update_check(&mut self, manual: bool) {
        if self.update_status.is_busy() || self.pending_apply.is_some() {
            return;
        }
        self.update_status = UpdateStatus::Checking { manual };
        self.sync_update_ui();
        self.updater.send(UpdateCommand::CheckLatest { manual });
    }

    fn start_update_download(&mut self, target: ReleaseTarget) {
        if matches!(
            self.update_status,
            UpdateStatus::Downloading { .. }
                | UpdateStatus::WaitingForIdle(_)
                | UpdateStatus::Applying { .. }
        ) || self.pending_apply.is_some()
        {
            return;
        }
        self.update_status = UpdateStatus::Downloading {
            version: target.version.to_string(),
            received_bytes: 0,
            total_bytes: None,
        };
        self.sync_update_ui();
        self.updater.send(UpdateCommand::DownloadAndVerify(target));
    }

    fn on_update_event(&mut self, event: UpdateUiEvent) {
        match event {
            UpdateUiEvent::CheckFinished {
                manual,
                checked_at_unix_ms,
                result,
            } => {
                match result {
                    Ok(Some(target)) => {
                        self.config.last_update_check_unix_ms = checked_at_unix_ms;
                        let _ = self.config.save_default_location();
                        self.update_status = UpdateStatus::Available(target);
                    }
                    Ok(None) => {
                        self.config.last_update_check_unix_ms = checked_at_unix_ms;
                        let _ = self.config.save_default_location();
                        self.update_status = if manual {
                            UpdateStatus::UpToDate {
                                current_version: crate::update::current_version().to_string(),
                            }
                        } else {
                            UpdateStatus::Idle
                        };
                    }
                    Err(message) => {
                        self.update_status = if manual {
                            UpdateStatus::Error {
                                message,
                                manual: true,
                            }
                        } else {
                            UpdateStatus::Idle
                        };
                    }
                }
                self.sync_update_ui();
            }
            UpdateUiEvent::DownloadProgress {
                version,
                received_bytes,
                total_bytes,
            } => {
                self.update_status = UpdateStatus::Downloading {
                    version,
                    received_bytes,
                    total_bytes,
                };
                self.sync_update_ui();
            }
            UpdateUiEvent::DownloadReady(Ok(staged)) => {
                self.pending_apply = Some(staged);
                self.try_apply_pending_update();
            }
            UpdateUiEvent::DownloadReady(Err(message)) => {
                self.update_status = UpdateStatus::Error {
                    message,
                    manual: true,
                };
                self.sync_update_ui();
            }
        }
    }

    fn try_apply_pending_update(&mut self) {
        let Some(staged) = self.pending_apply.as_ref() else {
            return;
        };
        if self.state != DictationState::Idle || self.import_cancel.is_some() {
            let target = build_release_target(staged.tag.clone(), staged.version);
            self.update_status = UpdateStatus::WaitingForIdle(target);
            self.sync_update_ui();
            return;
        }
        let Some(staged) = self.pending_apply.take() else {
            return;
        };
        self.update_status = UpdateStatus::Applying {
            version: staged.version.to_string(),
        };
        self.sync_update_ui();
        self.stop_mic_test();

        match prepare_and_launch_apply(&staged, self.config.autostart) {
            Ok(ApplyLaunchOutcome::TrampolineStarted) => {
                self.request_exit();
            }
            Ok(ApplyLaunchOutcome::SavedToDownloads(path)) => {
                self.update_status = UpdateStatus::SavedToDownloads {
                    version: staged.version.to_string(),
                    path,
                };
                self.sync_update_ui();
            }
            Ok(ApplyLaunchOutcome::CancelledByUser) => {
                self.update_status =
                    UpdateStatus::Available(build_release_target(staged.tag, staged.version));
                self.sync_update_ui();
            }
            Err(message) => {
                let _ = fs::remove_dir_all(&staged.staging_dir);
                self.update_status = UpdateStatus::Error {
                    message,
                    manual: true,
                };
                self.sync_update_ui();
            }
        }
    }
}

impl Drop for AppCoordinator {
    fn drop(&mut self) {
        if let Some(flag) = self.import_cancel.take() {
            flag.store(true, Ordering::Release);
        }
        if let Some(flag) = self.active_cancel_flag.take() {
            flag.store(true, Ordering::Release);
        }
        if let Some(audio) = self.active_audio.take() {
            audio.wait();
        }
        self.join_paste_worker();
    }
}

#[cfg(target_os = "windows")]
mod win32_runner {
    use std::time::Instant;

    use crossbeam_channel::unbounded;
    use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        IsDialogMessageW, MSG, PostMessageW, PostQuitMessage, RegisterClassExW, SetTimer,
        TranslateMessage, WM_DESTROY, WM_LBUTTONUP, WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW,
    };
    use windows::core::{PCWSTR, w};

    use super::{AppCoordinator, DictationState, InternalEvent, WakeHandle, spawn_wake_bridge};
    use crate::app::single_instance::controller_window_class;
    use crate::asr::engine::AsrEngine;
    use crate::asr::worker::AsrWorkerHandle;
    use crate::hotkey::PlatformKeyboardHook;
use crate::hotkey::state::HotkeyCommand;
    use crate::ui::icon::IconState;
    use crate::ui::{
        ImportWindow, OverlayModel, OverlayWindow, SettingsAction, SettingsWindow, TrayController,
        WM_APP_COORDINATOR_WAKE, WM_APP_SHOW_SETTINGS, WM_APP_SHOW_SETTINGS_POSTED,
        WM_APP_TRAY_CALLBACK, WM_APP_TRAY_POSTED,
    };
    use crate::update::{UpdateHandle, UpdateStatus};

    const TIMER_UI_TICK_ID: usize = 1;

    fn wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn run(engine: AsrEngine) -> Result<(), String> {
        unsafe {
            let hinst: HMODULE =
                GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW failed: {e}"))?;
            let class_w = wide_null(&controller_window_class());
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(controller_wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(class_w.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let hwnd = CreateWindowExW(
                Default::default(),
                PCWSTR(class_w.as_ptr()),
                w!("Dictor Controller"),
                Default::default(),
                0,
                0,
                0,
                0,
                None,
                None,
                Some(hinst.into()),
                None,
            )
            .map_err(|e| format!("CreateWindowExW controller failed: {e}"))?;

            let _ = SetTimer(Some(hwnd), TIMER_UI_TICK_ID, 33, None);

            let mut app = new_windows_coordinator(hwnd, engine)?;
            app.on_startup();

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                if handle_win32_message(&mut app, &msg) {
                    continue;
                }
                if IsDialogMessageW(app.settings.hwnd(), &msg).as_bool()
                    || IsDialogMessageW(app.import.hwnd(), &msg).as_bool()
                {
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            drop(app);
            let _ = DestroyWindow(hwnd);
        }
        Ok(())
    }

    fn new_windows_coordinator(hwnd: HWND, engine: AsrEngine) -> Result<AppCoordinator, String> {
        let (config, history, draft_path, recovered_draft) = AppCoordinator::init_storage();
        let (event_tx, event_rx) = unbounded::<InternalEvent>();
        let wake = WakeHandle(hwnd.0 as isize);

        let (hk_tx, hk_rx) = unbounded::<HotkeyCommand>();
        spawn_wake_bridge(
            "hk-bridge",
            hk_rx,
            event_tx.clone(),
            wake,
            InternalEvent::Hotkey,
        )?;

        let hook = PlatformKeyboardHook::install(
            config.hotkey.clone(),
            config.trigger_mode,
            config.hold_threshold_ms,
            hk_tx,
        )?;

        let models = engine.models().clone();
        let low_cpu = engine.cpu_profile().low_cpu;
        let ev_tx_asr = event_tx.clone();
        let asr = AsrWorkerHandle::spawn(
            engine,
            Box::new(move |ev| {
                let _ = ev_tx_asr.send(InternalEvent::Asr(ev));
                wake.post();
            }),
        );

        let ev_tx_upd = event_tx.clone();
        let updater = UpdateHandle::spawn(Box::new(move |ev| {
            let _ = ev_tx_upd.send(InternalEvent::Update(ev));
            wake.post();
        }));

        let (set_tx, set_rx) = unbounded::<SettingsAction>();
        spawn_wake_bridge(
            "settings-bridge",
            set_rx,
            event_tx.clone(),
            wake,
            InternalEvent::Settings,
        )?;

        // Tray is important but not fatal (brief fix §5): if Explorer keeps
        // rejecting the icon, run tray-less (dictation + first-run Settings
        // still work) instead of exiting with an error dialog.
        let mut tray = match TrayController::install(hwnd) {
            Ok(tray) => tray,
            Err(error) => {
                crate::storage::logger::log_event(
                    crate::storage::logger::LogLevel::Error,
                    "tray",
                    format!("tray unavailable, continuing without it: {error}"),
                );
                TrayController::uninstalled(hwnd)
            }
        };
        tray.set_state(IconState::Idle, &config.hotkey.display_label());

        let overlay = OverlayWindow::create()?;
        let settings = SettingsWindow::create(config.clone(), set_tx)?;
        let (import_tx, import_rx) = unbounded();
        spawn_wake_bridge(
            "import-bridge",
            import_rx,
            event_tx.clone(),
            wake,
            InternalEvent::Import,
        )?;
        let import = ImportWindow::create(import_tx)?;

        Ok(AppCoordinator {
            hwnd,
            wake,
            overlay_model: OverlayModel {
                show_live_text: config.show_live_text,
                ..Default::default()
            },
            config,
            history,
            paused: false,
            tray,
            overlay,
            settings,
            import,
            import_cancel: None,
            _hook: hook,
            asr,
            models,
            low_cpu,
            live: None,
            updater,
            active_audio: None,
            mic_test_audio: None,
            paste_worker: None,
            event_tx,
            event_rx,
            active_session_id: 0,
            active_cancel_flag: None,
            active_recording: None,
            box_session: false,
            continuous_listening: false,
            last_commands: Vec::new(),
            last_dictated: String::new(),
            last_partial: (String::new(), None),
            continuous_flush: false,
            seamless_restart: false,
            capture_started_at: None,
            capture_target: None,
            draft_path,
            recovered_draft,
            state: DictationState::Idle,
            asr_failed: false,
            session_status: None,
            error_hide_ticks: 0,
            last_error_shown: None,
            success_hide_at: None,
            update_status: UpdateStatus::Idle,
            pending_apply: None,
            last_auto_check_tick: Instant::now(),
        })
    }

    fn handle_win32_message(app: &mut AppCoordinator, msg: &MSG) -> bool {
        if msg.hwnd != app.hwnd {
            return false;
        }
        match msg.message {
            WM_APP_COORDINATOR_WAKE => {
                app.drain_events();
                true
            }
            WM_APP_SHOW_SETTINGS | WM_APP_SHOW_SETTINGS_POSTED => {
                app.settings.show(&app.config);
                true
            }
            WM_APP_TRAY_CALLBACK | WM_APP_TRAY_POSTED => {
                let mouse_msg = msg.lParam.0 as u32;
                if mouse_msg == WM_LBUTTONUP {
                    app.settings.show(&app.config);
                } else if mouse_msg == WM_RBUTTONUP
                    && let Some(act) = app.tray.show_context_menu(app.paused, &app.history.items)
                {
                    app.on_tray_action(act);
                }
                true
            }
            WM_TIMER if msg.wParam.0 == TIMER_UI_TICK_ID => {
                app.on_ui_tick();
                true
            }
            _ => false,
        }
    }

    unsafe extern "system" fn controller_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        unsafe {
            match msg {
                WM_APP_TRAY_CALLBACK => {
                    let _ = PostMessageW(Some(hwnd), WM_APP_TRAY_POSTED, wparam, lparam);
                    LRESULT(0)
                }
                WM_APP_SHOW_SETTINGS => {
                    let _ = PostMessageW(Some(hwnd), WM_APP_SHOW_SETTINGS_POSTED, wparam, lparam);
                    LRESULT(0)
                }
                WM_DESTROY => {
                    PostQuitMessage(0);
                    LRESULT(0)
                }
                _ => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
    }
}
