use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Mutex;

use crossbeam_channel::{Sender, unbounded};
use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U;
use windows::Win32::Graphics::Direct2D::ID2D1HwndRenderTarget;
use windows::Win32::Graphics::Gdi::{BeginPaint, ClientToScreen, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB};
use windows::Win32::UI::Shell::DragAcceptFiles;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CREATESTRUCTW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW, KillTimer, MF_CHECKED, MF_STRING,
    MF_UNCHECKED, RegisterClassExW, SW_HIDE, SWP_NOMOVE, SWP_NOZORDER,
    PostMessageW, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW,
    ShowWindow, SW_RESTORE,
    TPM_LEFTALIGN, TPM_RETURNCMD, TPM_TOPALIGN, TrackPopupMenu, WA_INACTIVE, WM_ACTIVATE, WM_APP,
    WM_CLOSE, WM_CREATE,
    WM_DPICHANGED, WM_DROPFILES, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_NCDESTROY, WM_PAINT, WM_SETTINGCHANGE, WM_SIZE, WM_TIMER, WNDCLASSEXW,
    WS_CAPTION, WS_EX_CONTROLPARENT, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
};
use windows::core::PCWSTR;

use super::canvas::{
    ButtonStyle, CanvasResources, IconKind, RectF, apply_dwm_window_theme, brush, d2d_color,
    detect_windows_theme, draw_button, draw_card, draw_focus_ring, draw_icon, draw_keycaps,
    draw_progress_bar, draw_segmented, draw_selector, draw_switch, draw_text, draw_vu_meter,
    request_mouse_leave, scaled_window_size, segmented_rects, wide_null,
};
use crate::audio::capture::{AudioInputDeviceInfo, list_input_devices};
use crate::hotkey::binding::{HotkeyBinding, ModifierKey, TriggerMode, VK_ESCAPE, is_modifier_vk};
use crate::hotkey::win32_hook::Win32KeyboardHook;
use crate::storage::config::{AppMode, LanguageMode, TranslationModel, UserConfig};
use crate::ui::theme::{
    CONTROL_RADIUS, SettingsLayoutMetrics, ThemePalette, hotkey_keycaps, language_segment_label,
    smooth_level, trigger_mode_segment_label,
};
use crate::update::UpdateStatus;

const SETTINGS_CLASS: &str = "TinyASRDesktopSettingsWnd";
const TIMER_ANIM_ID: usize = 77;
const WM_APP_MIC_MENU: u32 = WM_APP + 6;
const WM_APP_SET_PAGE: u32 = WM_APP + 7;

pub static HOTKEY_CAPTURE_RX: Mutex<Option<crossbeam_channel::Receiver<(u32, bool)>>> =
    Mutex::new(None);

#[derive(Clone, Debug)]
pub enum SettingsAction {
    ConfigUpdated(UserConfig),
    ToggleMicTest(bool),
    MinimizedToTray,
    ExitRequested,
    OpenImport,
    DroppedAudio(Result<std::path::PathBuf, String>),
    CheckUpdates,
    InstallUpdate,
    OpenReleaseNotes,
    /// In-app DICTATE NOW hold button: true = mouse-down (start), false = up (stop).
    DictateHold(bool),
    /// Copy the dictated text (coordinator uses copy_text_to_clipboard).
    DictateCopy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Home,
    Commands,
    Translate,
    Settings,
}

/// Feature-switch indices shown on each per-feature page (0.5.0):
/// Commands = voice control family, Translate = live/screen translation,
/// Settings (System) = everything else.
fn feature_visible(page: Page) -> &'static [usize] {
    match page {
        Page::Commands => &[0, 1, 2, 3, 4, 5, 8, 9],
        Page::Translate => &[6, 7, 10],
        _ => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
    }
}

impl Page {
    const fn title(self) -> &'static str {
        match self {
            Page::Home => "Home",
            Page::Commands => "Voice commands",
            Page::Translate => "Translation",
            Page::Settings => "System",
        }
    }

    const fn height(self) -> f32 {
        match self {
            Page::Home => 356.0,
            _ => 684.0,
        }
    }
}

const RAIL_W: f32 = 72.0;
const CONTENT_W: f32 = 460.0;
const WIN_W: f32 = RAIL_W + CONTENT_W;
const RAIL_ITEM_H: f32 = 64.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ControlId {
    NavHome,
    NavCommands,
    NavTranslate,
    NavSettings,
    FontSeg(usize),
    OpacitySeg(usize),
    DictateBtn,
    DictateCopyBtn,
    DictateClearBtn,
    HotkeyBtn,
    ModeSeg(usize),
    LangSeg(usize),
    MicSelector,
    MicTestBtn,
    AppModeSeg(usize),
    TranslationModelSeg(usize),
    SwitchVoiceCommands,
    SwitchUia,
    SwitchPunctuation,
    SwitchDictionary,
    SwitchMixedNames,
    SwitchHistory,
    SwitchLiveTranscribe,
    SwitchLiveTranslate,
    SwitchPersianFormatting,
    SwitchVoiceEmoji,
    SwitchScreenTranslate,
    SwitchLive,
    SwitchSound,
    SwitchAutostart,
    SwitchAutoUpdates,
    UpdateBtn,
    ReleaseNotesBtn,
    ImportBtn,
    ExitBtn,
    MinimizeBtn,
}

#[derive(Clone, Copy, Debug)]
struct SettingsLayout {
    rail_home: RectF,
    rail_commands: RectF,
    rail_translate: RectF,
    rail_settings: RectF,
    page_title: RectF,
    card_dictate: RectF,
    btn_dictate: RectF,
    dictate_box: RectF,
    dictate_status: RectF,
    btn_dictate_copy: RectF,
    btn_dictate_clear: RectF,
    card_dictation: RectF,
    keycaps_max_right: f32,
    keycaps_start_x: f32,
    keycaps_cy: f32,
    btn_hotkey: RectF,
    seg_mode: RectF,
    seg_lang: RectF,
    card_mic: RectF,
    mic_selector: RectF,
    vu_meter: RectF,
    btn_mic_test: RectF,
    card_features: RectF,
    seg_app_mode: RectF,
    seg_translation_model: RectF,
    seg_font: RectF,
    seg_opacity: RectF,
    feature_rows: [RectF; 11],
    feature_switches: [RectF; 11],
    card_system: RectF,
    switch_rows: [RectF; 4],
    switches: [RectF; 4],
    divider_y: f32,
    update_status: RectF,
    update_progress: RectF,
    paths_line: RectF,
    btn_update: RectF,
    btn_release_notes: RectF,
    btn_import: RectF,
    btn_exit: RectF,
    btn_minimize: RectF,
}

/// Extra vertical space consumed by the Dictate now card (task §1).
const DICTATE_SHIFT: f32 = 128.0;

fn compute_settings_layout(_page: Page) -> SettingsLayout {
    let pad = SettingsLayoutMetrics::PAD_X;
    let ox = RAIL_W;
    let cw = CONTENT_W - pad * 2.0; // 428.0
    let inner_x = ox + pad + 12.0;
    let inner_w = cw - 24.0; // 404.0
    let sh = DICTATE_SHIFT;

    SettingsLayout {
        rail_home: RectF::xywh(0.0, 16.0, RAIL_W, RAIL_ITEM_H),
        rail_commands: RectF::xywh(0.0, 16.0 + (RAIL_ITEM_H + 8.0), RAIL_W, RAIL_ITEM_H),
        rail_translate: RectF::xywh(0.0, 16.0 + (RAIL_ITEM_H + 8.0) * 2.0, RAIL_W, RAIL_ITEM_H),
        rail_settings: RectF::xywh(0.0, 16.0 + (RAIL_ITEM_H + 8.0) * 3.0, RAIL_W, RAIL_ITEM_H),
        page_title: RectF::xywh(ox + pad, 16.0, cw, 28.0),

        // Home: Dictate now card (top) and Dictation card.
        card_dictate: RectF::xywh(ox + pad, 56.0, cw, 120.0),
        btn_dictate: RectF::xywh(inner_x, 84.0, 150.0, 34.0),
        btn_dictate_copy: RectF::xywh(inner_x + inner_w - 168.0, 84.0, 80.0, 34.0),
        btn_dictate_clear: RectF::xywh(inner_x + inner_w - 80.0, 84.0, 80.0, 34.0),
        dictate_box: RectF::xywh(inner_x, 124.0, inner_w, 34.0),
        dictate_status: RectF::xywh(inner_x, 160.0, inner_w, 16.0),

        card_dictation: RectF::xywh(ox + pad, 58.0 + sh, cw, 148.0),
        keycaps_start_x: inner_x + 74.0,
        keycaps_cy: 102.0 + sh,
        keycaps_max_right: inner_x + inner_w - 104.0,
        btn_hotkey: RectF::xywh(inner_x + inner_w - 98.0, 88.0 + sh, 98.0, 28.0),
        seg_mode: RectF::xywh(inner_x + 74.0, 124.0 + sh, inner_w - 74.0, 30.0),
        seg_lang: RectF::xywh(inner_x + 74.0, 162.0 + sh, inner_w - 74.0, 30.0),

        // Settings: Microphone, System and updates, command bar.
        card_mic: RectF::xywh(ox + pad, 56.0, cw, 98.0),
        mic_selector: RectF::xywh(inner_x, 84.0, inner_w, 30.0),
        vu_meter: RectF::xywh(inner_x + 62.0, 127.0, inner_w - 166.0, 10.0),
        btn_mic_test: RectF::xywh(inner_x + inner_w - 96.0, 120.0, 96.0, 26.0),

        // Features: Simple (STT only) vs Advanced + one switch per feature,
        // two columns of four.
        card_features: RectF::xywh(ox + pad, 164.0, cw, 266.0),
        seg_app_mode: RectF::xywh(inner_x, 192.0, inner_w, 30.0),
        seg_translation_model: RectF::xywh(inner_x + 118.0, 388.0, inner_w - 118.0, 30.0),
        seg_font: RectF::xywh(inner_x + 118.0, 470.0, inner_w - 118.0, 30.0),
        seg_opacity: RectF::xywh(inner_x + 118.0, 510.0, inner_w - 118.0, 30.0),
        feature_rows: [
            RectF::xywh(inner_x, 230.0, inner_w / 2.0 - 6.0, 25.0),
            RectF::xywh(inner_x + inner_w / 2.0 + 6.0, 230.0, inner_w / 2.0 - 6.0, 25.0),
            RectF::xywh(inner_x, 255.0, inner_w / 2.0 - 6.0, 25.0),
            RectF::xywh(inner_x + inner_w / 2.0 + 6.0, 255.0, inner_w / 2.0 - 6.0, 25.0),
            RectF::xywh(inner_x, 280.0, inner_w / 2.0 - 6.0, 25.0),
            RectF::xywh(inner_x + inner_w / 2.0 + 6.0, 280.0, inner_w / 2.0 - 6.0, 25.0),
            RectF::xywh(inner_x, 305.0, inner_w / 2.0 - 6.0, 25.0),
            RectF::xywh(inner_x + inner_w / 2.0 + 6.0, 305.0, inner_w / 2.0 - 6.0, 25.0),
            RectF::xywh(inner_x, 330.0, inner_w / 2.0 - 6.0, 25.0),
            RectF::xywh(inner_x + inner_w / 2.0 + 6.0, 330.0, inner_w / 2.0 - 6.0, 25.0),
            RectF::xywh(inner_x, 355.0, inner_w / 2.0 - 6.0, 25.0),
        ],
        feature_switches: [
            RectF::xywh(inner_x + inner_w / 2.0 - 44.0, 232.5, 38.0, 20.0),
            RectF::xywh(inner_x + inner_w - 38.0, 232.5, 38.0, 20.0),
            RectF::xywh(inner_x + inner_w / 2.0 - 44.0, 257.5, 38.0, 20.0),
            RectF::xywh(inner_x + inner_w - 38.0, 257.5, 38.0, 20.0),
            RectF::xywh(inner_x + inner_w / 2.0 - 44.0, 282.5, 38.0, 20.0),
            RectF::xywh(inner_x + inner_w - 38.0, 282.5, 38.0, 20.0),
            RectF::xywh(inner_x + inner_w / 2.0 - 44.0, 307.5, 38.0, 20.0),
            RectF::xywh(inner_x + inner_w - 38.0, 307.5, 38.0, 20.0),
            RectF::xywh(inner_x + inner_w / 2.0 - 44.0, 332.5, 38.0, 20.0),
            RectF::xywh(inner_x + inner_w - 38.0, 332.5, 38.0, 20.0),
            RectF::xywh(inner_x + inner_w / 2.0 - 44.0, 357.5, 38.0, 20.0),
        ],

        card_system: RectF::xywh(ox + pad, 440.0, cw, 184.0),
        switch_rows: [
            RectF::xywh(inner_x, 470.0, inner_w, 25.0),
            RectF::xywh(inner_x, 495.0, inner_w, 25.0),
            RectF::xywh(inner_x, 520.0, inner_w, 25.0),
            RectF::xywh(inner_x, 545.0, inner_w, 25.0),
        ],
        switches: [
            RectF::xywh(inner_x + inner_w - 38.0, 472.5, 38.0, 20.0),
            RectF::xywh(inner_x + inner_w - 38.0, 497.5, 38.0, 20.0),
            RectF::xywh(inner_x + inner_w - 38.0, 522.5, 38.0, 20.0),
            RectF::xywh(inner_x + inner_w - 38.0, 547.5, 38.0, 20.0),
        ],
        divider_y: 574.0,
        update_status: RectF::xywh(inner_x, 579.0, 224.0, 20.0),
        update_progress: RectF::xywh(inner_x, 597.0, 224.0, 3.5),
        paths_line: RectF::xywh(inner_x, 603.0, inner_w, 16.0),
        btn_update: RectF::xywh(inner_x + inner_w - 172.0, 578.0, 90.0, 22.0),
        btn_release_notes: RectF::xywh(inner_x + inner_w - 78.0, 578.0, 78.0, 22.0),

        btn_import: RectF::xywh(ox + pad, 636.0, 168.0, 32.0),
        btn_exit: RectF::xywh(ox + CONTENT_W - pad - 208.0, 636.0, 92.0, 32.0),
        btn_minimize: RectF::xywh(ox + CONTENT_W - pad - 108.0, 636.0, 108.0, 32.0),
    }
}

fn hit_test_layout(layout: &SettingsLayout, page: Page, x: f32, y: f32) -> Option<ControlId> {
    if layout.rail_home.contains(x, y) {
        return Some(ControlId::NavHome);
    }
    if layout.rail_commands.contains(x, y) {
        return Some(ControlId::NavCommands);
    }
    if layout.rail_translate.contains(x, y) {
        return Some(ControlId::NavTranslate);
    }
    if layout.rail_settings.contains(x, y) {
        return Some(ControlId::NavSettings);
    }
    match page {
        Page::Home => {
            if layout.btn_dictate.contains(x, y) {
                return Some(ControlId::DictateBtn);
            }
            if layout.btn_dictate_copy.contains(x, y) {
                return Some(ControlId::DictateCopyBtn);
            }
            if layout.btn_dictate_clear.contains(x, y) {
                return Some(ControlId::DictateClearBtn);
            }
            if layout.btn_hotkey.contains(x, y) {
                return Some(ControlId::HotkeyBtn);
            }
            for (idx, seg) in segmented_rects(layout.seg_mode, 3).into_iter().enumerate() {
                if seg.contains(x, y) {
                    return Some(ControlId::ModeSeg(idx));
                }
            }
            for (idx, seg) in segmented_rects(layout.seg_lang, 3).into_iter().enumerate() {
                if seg.contains(x, y) {
                    return Some(ControlId::LangSeg(idx));
                }
            }
        }
        Page::Commands | Page::Translate | Page::Settings => {
            if layout.mic_selector.contains(x, y) {
                return Some(ControlId::MicSelector);
            }
            if layout.btn_mic_test.contains(x, y) {
                return Some(ControlId::MicTestBtn);
            }
            for (idx, seg) in segmented_rects(layout.seg_app_mode, 2).into_iter().enumerate() {
                if seg.contains(x, y) {
                    return Some(ControlId::AppModeSeg(idx));
                }
            }
            for (idx, seg) in segmented_rects(layout.seg_translation_model, 2)
                .into_iter()
                .enumerate()
            {
                if seg.contains(x, y) {
                    return Some(ControlId::TranslationModelSeg(idx));
                }
            }
            let feature_ids = [
                ControlId::SwitchVoiceCommands,
                ControlId::SwitchUia,
                ControlId::SwitchPunctuation,
                ControlId::SwitchDictionary,
                ControlId::SwitchMixedNames,
                ControlId::SwitchHistory,
                ControlId::SwitchLiveTranscribe,
                ControlId::SwitchLiveTranslate,
                ControlId::SwitchPersianFormatting,
                ControlId::SwitchVoiceEmoji,
                ControlId::SwitchScreenTranslate,
            ];
            for (slot, &i) in feature_visible(page).iter().enumerate() {
                if layout.feature_rows[slot].contains(x, y) {
                    return Some(feature_ids[i]);
                }
            }
            if page == Page::Translate {
                for (idx, seg) in segmented_rects(layout.seg_font, 4).into_iter().enumerate() {
                    if seg.contains(x, y) {
                        return Some(ControlId::FontSeg(idx));
                    }
                }
                for (idx, seg) in segmented_rects(layout.seg_opacity, 3).into_iter().enumerate() {
                    if seg.contains(x, y) {
                        return Some(ControlId::OpacitySeg(idx));
                    }
                }
            }
            let switch_ids = [
                ControlId::SwitchLive,
                ControlId::SwitchSound,
                ControlId::SwitchAutostart,
                ControlId::SwitchAutoUpdates,
            ];
            for (row, id) in layout.switch_rows.iter().zip(switch_ids) {
                if row.contains(x, y) {
                    return Some(id);
                }
            }
            if layout.btn_update.contains(x, y) {
                return Some(ControlId::UpdateBtn);
            }
            if layout.btn_release_notes.contains(x, y) {
                return Some(ControlId::ReleaseNotesBtn);
            }
            if layout.btn_import.contains(x, y) {
                return Some(ControlId::ImportBtn);
            }
            if layout.btn_exit.contains(x, y) {
                return Some(ControlId::ExitBtn);
            }
            if layout.btn_minimize.contains(x, y) {
                return Some(ControlId::MinimizeBtn);
            }
        }
    }
    None
}

const HOME_FOCUS_ORDER: [ControlId; 10] = [
    ControlId::NavHome,
    ControlId::NavCommands,
    ControlId::NavTranslate,
    ControlId::NavSettings,
    ControlId::DictateBtn,
    ControlId::DictateCopyBtn,
    ControlId::DictateClearBtn,
    ControlId::HotkeyBtn,
    ControlId::ModeSeg(0),
    ControlId::LangSeg(0),
];

const SETTINGS_FOCUS_ORDER: [ControlId; 26] = [
    ControlId::NavHome,
    ControlId::NavCommands,
    ControlId::NavTranslate,
    ControlId::NavSettings,
    ControlId::MicSelector,
    ControlId::MicTestBtn,
    ControlId::AppModeSeg(0),
    ControlId::SwitchVoiceCommands,
    ControlId::SwitchUia,
    ControlId::SwitchPunctuation,
    ControlId::SwitchDictionary,
    ControlId::SwitchMixedNames,
    ControlId::SwitchHistory,
    ControlId::SwitchLiveTranscribe,
    ControlId::SwitchLiveTranslate,
    ControlId::SwitchPersianFormatting,
    ControlId::SwitchVoiceEmoji,
    ControlId::SwitchScreenTranslate,
    ControlId::TranslationModelSeg(0),
    ControlId::SwitchLive,
    ControlId::SwitchSound,
    ControlId::SwitchAutostart,
    ControlId::SwitchAutoUpdates,
    ControlId::UpdateBtn,
    ControlId::ImportBtn,
    ControlId::MinimizeBtn,
];

pub struct SettingsWindow {
    hwnd: HWND,
    state: Rc<RefCell<SettingsState>>,
}

struct SettingsState {
    hwnd: HWND,
    dpi: u32,
    palette: ThemePalette,
    res: CanvasResources,
    rt: Option<ID2D1HwndRenderTarget>,
    page: Page,
    layout: SettingsLayout,

    config: UserConfig,
    devices: Vec<AudioInputDeviceInfo>,
    mic_testing: bool,
    mic_level_smooth: f32,
    capturing_hotkey: bool,
    capture_held_mods: BTreeSet<ModifierKey>,
    capture_peak_mods: BTreeSet<ModifierKey>,
    capture_any_key_down: bool,
    update_status: UpdateStatus,
    action_tx: Sender<SettingsAction>,

    // DICTATE NOW box state.
    dictate_text: String,
    dictate_status: String,
    dictate_holding: bool,

    hovered: Option<ControlId>,
    pressed: Option<ControlId>,
    focused: Option<ControlId>,
    tracking_mouse: bool,
    switch_anim: [f32; 15],
    anim_timer_active: bool,
}

impl SettingsState {
    fn switch_targets(&self) -> [f32; 15] {
        [
            if self.config.voice_control_enabled { 1.0 } else { 0.0 },
            if self.config.ui_automation_enabled { 1.0 } else { 0.0 },
            if self.config.punctuation_commands_enabled { 1.0 } else { 0.0 },
            if self.config.personal_dictionary_enabled { 1.0 } else { 0.0 },
            if self.config.mixed_language_names_enabled { 1.0 } else { 0.0 },
            if self.config.persist_history { 1.0 } else { 0.0 },
            if self.config.live_transcribe_enabled { 1.0 } else { 0.0 },
            if self.config.live_translate_enabled { 1.0 } else { 0.0 },
            if self.config.persian_formatting_enabled { 1.0 } else { 0.0 },
            if self.config.voice_emoji_enabled { 1.0 } else { 0.0 },
            if self.config.screen_translate_enabled { 1.0 } else { 0.0 },
            if self.config.show_live_text { 1.0 } else { 0.0 },
            if self.config.sound_cues { 1.0 } else { 0.0 },
            if self.config.autostart { 1.0 } else { 0.0 },
            if self.config.auto_check_updates { 1.0 } else { 0.0 },
        ]
    }

    fn needs_animation(&self) -> bool {
        if self.mic_testing && self.mic_level_smooth > 0.005 {
            return true;
        }
        let targets = self.switch_targets();
        self.switch_anim
            .iter()
            .zip(targets)
            .any(|(cur, tgt)| (cur - tgt).abs() > 0.01)
    }

    fn sync_anim_timer(&mut self) {
        let need = self.mic_testing || self.needs_animation();
        if need && !self.anim_timer_active && !self.hwnd.0.is_null() {
            unsafe {
                let _ = SetTimer(Some(self.hwnd), TIMER_ANIM_ID, 33, None);
            }
            self.anim_timer_active = true;
        } else if !need && self.anim_timer_active && !self.hwnd.0.is_null() {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_ANIM_ID);
            }
            self.anim_timer_active = false;
        }
    }

    fn invalidate(&self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), None, false);
            }
        }
    }

    fn selected_mic_label(&self) -> String {
        if let Some(id) = self.config.input_device_id.as_deref()
            && let Some(dev) = self.devices.iter().find(|d| d.id == id)
        {
            return dev.name.clone();
        }
        "System default".to_string()
    }

    fn update_btn_info(&self) -> (String, bool) {
        match &self.update_status {
            UpdateStatus::Available(target) => (format!("Update {}", target.tag), true),
            UpdateStatus::Checking { .. } => ("Checking...".to_string(), false),
            UpdateStatus::Downloading { .. } => ("Downloading...".to_string(), false),
            UpdateStatus::WaitingForIdle(_) => ("Waiting...".to_string(), false),
            UpdateStatus::Applying { .. } => ("Restarting...".to_string(), false),
            _ => ("Check".to_string(), true),
        }
    }

    fn refresh_theme(&mut self) {
        self.palette = ThemePalette::for_mode(detect_windows_theme());
        apply_dwm_window_theme(self.hwnd, &self.palette);
        self.invalidate();
    }

    fn focus_order(&self) -> &'static [ControlId] {
        match self.page {
            Page::Home => &HOME_FOCUS_ORDER,
            _ => &SETTINGS_FOCUS_ORDER,
        }
    }

}

impl SettingsWindow {
    pub fn create(
        initial_config: UserConfig,
        action_tx: Sender<SettingsAction>,
    ) -> Result<Self, String> {
        unsafe {
            let hinst = GetModuleHandleW(None)
                .map_err(|e| format!("GetModuleHandleW failed: {e}"))?;
            let class_w = wide_null(SETTINGS_CLASS);
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(settings_wnd_proc),
                hInstance: hinst.into(),
                hIcon: crate::ui::icon::app_icon(hinst.into()),
                lpszClassName: PCWSTR(class_w.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc);
    let _ = WM_SIZE;

            let res = CanvasResources::new()?;
            let palette = ThemePalette::for_mode(detect_windows_theme());
            let switch_anim = [
                if initial_config.voice_control_enabled { 1.0 } else { 0.0 },
                if initial_config.ui_automation_enabled { 1.0 } else { 0.0 },
                if initial_config.punctuation_commands_enabled { 1.0 } else { 0.0 },
                if initial_config.personal_dictionary_enabled { 1.0 } else { 0.0 },
                if initial_config.mixed_language_names_enabled { 1.0 } else { 0.0 },
                if initial_config.persist_history { 1.0 } else { 0.0 },
                if initial_config.live_transcribe_enabled { 1.0 } else { 0.0 },
                if initial_config.live_translate_enabled { 1.0 } else { 0.0 },
                if initial_config.persian_formatting_enabled { 1.0 } else { 0.0 },
                if initial_config.voice_emoji_enabled { 1.0 } else { 0.0 },
                if initial_config.screen_translate_enabled { 1.0 } else { 0.0 },
                if initial_config.show_live_text { 1.0 } else { 0.0 },
                if initial_config.sound_cues { 1.0 } else { 0.0 },
                if initial_config.autostart { 1.0 } else { 0.0 },
                if initial_config.auto_check_updates { 1.0 } else { 0.0 },
            ];

            let state = Rc::new(RefCell::new(SettingsState {
                hwnd: HWND::default(),
                dpi: 96,
                palette,
                res,
                rt: None,
                page: Page::Home,
                layout: compute_settings_layout(Page::Home),
                config: initial_config,
                devices: list_input_devices(),
                mic_testing: false,
                mic_level_smooth: 0.0,
                capturing_hotkey: false,
                capture_held_mods: BTreeSet::new(),
                capture_peak_mods: BTreeSet::new(),
                capture_any_key_down: false,
                update_status: UpdateStatus::Idle,
                action_tx,
                dictate_text: String::new(),
                dictate_status: String::new(),
                dictate_holding: false,
                hovered: None,
                pressed: None,
                focused: None,
                tracking_mouse: false,
                switch_anim,
                anim_timer_active: false,
            }));

            let title = wide_null("Rasa");
            let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
            let ex_style = WS_EX_CONTROLPARENT;
            let raw_ptr = Rc::into_raw(state.clone());
            let hwnd = CreateWindowExW(
                ex_style,
                PCWSTR(class_w.as_ptr()),
                PCWSTR(title.as_ptr()),
                style,
                220,
                140,
                480,
                580,
                None,
                None,
                Some(hinst.into()),
                Some(raw_ptr as *const _),
            )
            .map_err(|e| {
                let _ = Rc::from_raw(raw_ptr);
                format!("CreateWindowExW settings failed: {e}")
            })?;

            Ok(Self { hwnd, state })
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn show(&self, config: &UserConfig) {
        {
            let mut st = self.state.borrow_mut();
            st.config = config.clone();
            st.devices = list_input_devices();
            st.switch_anim = st.switch_targets();
            st.refresh_theme();
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    pub fn hide(&self) {
        self.stop_capture_and_test();
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    pub fn set_mic_level(&self, level: f32) {
        let mut st = self.state.borrow_mut();
        if st.mic_testing {
            st.mic_level_smooth = smooth_level(st.mic_level_smooth, level);
            st.invalidate();
        }
    }

    pub fn set_mic_test_stopped(&self) {
        let mut st = self.state.borrow_mut();
        st.mic_testing = false;
        st.mic_level_smooth = 0.0;
        st.sync_anim_timer();
        st.invalidate();
    }

    pub fn set_update_status(&self, status: &UpdateStatus) {
        let mut st = self.state.borrow_mut();
        st.update_status = status.clone();
        st.invalidate();
    }

    /// Live partial transcript into the DICTATE NOW box (task §4).
    pub fn set_dictate_partial(&self, text: &str) {
        let mut st = self.state.borrow_mut();
        st.dictate_text = text.to_string();
        st.dictate_status = "Listening...".to_string();
        st.invalidate();
    }

    /// Beam-4 final transcript replaces the partial (task §4).
    pub fn set_dictate_final(&self, text: &str) {
        let mut st = self.state.borrow_mut();
        st.dictate_text = text.to_string();
        st.dictate_status = "Writing... done".to_string();
        st.dictate_holding = false;
        st.invalidate();
    }

    pub fn set_dictate_status(&self, status: &str) {
        let mut st = self.state.borrow_mut();
        st.dictate_status = status.to_string();
        st.dictate_holding = false;
        st.invalidate();
    }

    pub fn dictate_text(&self) -> String {
        self.state.borrow().dictate_text.clone()
    }

    fn stop_capture_and_test(&self) {
        let mut st = self.state.borrow_mut();
        if st.capturing_hotkey {
            st.capturing_hotkey = false;
            Win32KeyboardHook::set_capture_channel(None);
            let _ = HOTKEY_CAPTURE_RX.lock().map(|mut g| *g = None);
        }
        if st.mic_testing {
            st.mic_testing = false;
            st.mic_level_smooth = 0.0;
            let _ = st.action_tx.send(SettingsAction::ToggleMicTest(false));
        }
        st.sync_anim_timer();
        st.invalidate();
    }

    /// Checks очередь захвата новой горячей клавиши (вызывается по тику таймера в UI-потоке).
    pub fn poll_hotkey_capture(&self, rx: &mut Option<crossbeam_channel::Receiver<(u32, bool)>>) {
        let Some(receiver) = rx.as_ref() else {
            return;
        };
        let mut finished = false;
        while let Ok((vk, is_down)) = receiver.try_recv() {
            let mut st = self.state.borrow_mut();
            if !st.capturing_hotkey {
                finished = true;
                break;
            }
            if is_down && vk == VK_ESCAPE {
                st.capturing_hotkey = false;
                st.invalidate();
                finished = true;
                break;
            }
            if let Some(m) = ModifierKey::from_vk(vk) {
                if is_down {
                    st.capture_held_mods.insert(m);
                    st.capture_peak_mods.insert(m);
                    st.capture_any_key_down = true;
                } else {
                    st.capture_held_mods.remove(&m);
                    if st.capture_held_mods.is_empty() && st.capture_any_key_down {
                        let new_binding = HotkeyBinding {
                            modifiers: st.capture_peak_mods.iter().copied().collect(),
                            key: None,
                        }
                        .normalized();
                        if new_binding.is_valid() {
                            st.config.hotkey = new_binding;
                            let _ = st
                                .action_tx
                                .send(SettingsAction::ConfigUpdated(st.config.clone()));
                        }
                        st.capturing_hotkey = false;
                        st.invalidate();
                        finished = true;
                        break;
                    }
                }
            } else if is_down && !is_modifier_vk(vk) {
                let new_binding = HotkeyBinding {
                    modifiers: st.capture_held_mods.iter().copied().collect(),
                    key: Some(vk),
                }
                .normalized();
                if new_binding.is_valid() {
                    st.config.hotkey = new_binding;
                    let _ = st
                        .action_tx
                        .send(SettingsAction::ConfigUpdated(st.config.clone()));
                }
                st.capturing_hotkey = false;
                st.invalidate();
                finished = true;
                break;
            }
        }
        if finished {
            Win32KeyboardHook::set_capture_channel(None);
            *rx = None;
        }
    }
}

impl Drop for SettingsWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn mic_menu_choice(cmd: i32, devices: &[AudioInputDeviceInfo]) -> Option<Option<String>> {
    if cmd == 1 {
        Some(None)
    } else if cmd >= 2 {
        devices
            .get((cmd - 2) as usize)
            .map(|dev| Some(dev.id.clone()))
    } else {
        None
    }
}

/// Shows the modal device menu with no `SettingsState` borrow held: the menu loop
/// re-enters `WM_PAINT`, which borrows the state mutably.
fn show_mic_popup_menu(
    hwnd: HWND,
    dpi: u32,
    selector: RectF,
    devices: &[AudioInputDeviceInfo],
    selected: Option<&str>,
) -> Option<Option<String>> {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return None;
        };
        let def_w = wide_null("System default");
        let def_flag = if selected.is_none() {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        };
        let _ = AppendMenuW(menu, def_flag, 1, PCWSTR(def_w.as_ptr()));
        for (idx, dev) in devices.iter().enumerate() {
            let w = wide_null(&dev.name);
            let flag = if selected == Some(dev.id.as_str()) {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            let _ = AppendMenuW(menu, flag, idx + 2, PCWSTR(w.as_ptr()));
        }

        let scale = dpi.max(96) as f32 / 96.0;
        let mut pt = POINT {
            x: (selector.left * scale).round() as i32,
            y: ((selector.bottom + 4.0) * scale).round() as i32,
        };
        let _ = ClientToScreen(hwnd, &mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD,
            pt.x,
            pt.y,
            Some(0),
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);

        mic_menu_choice(cmd.0, devices)
    }
}

fn activate_control(st: &mut SettingsState, id: ControlId) {
    match id {
        ControlId::NavHome | ControlId::NavCommands | ControlId::NavTranslate | ControlId::NavSettings => {
            let page = match id {
                ControlId::NavCommands => Page::Commands,
                ControlId::NavTranslate => Page::Translate,
                ControlId::NavSettings => Page::Settings,
                _ => Page::Home,
            };
            let _ = unsafe { PostMessageW(Some(st.hwnd), WM_APP_SET_PAGE, WPARAM(page as usize), LPARAM(0)) };
        }
        // Keyboard activation of Hold-to-Talk toggles a hold cycle.
        ControlId::DictateBtn => {
            if !st.dictate_holding {
                st.dictate_holding = true;
                st.dictate_status = "Listening...".to_string();
                let _ = st.action_tx.send(SettingsAction::DictateHold(true));
            } else {
                st.dictate_holding = false;
                st.dictate_status = "Writing...".to_string();
                let _ = st.action_tx.send(SettingsAction::DictateHold(false));
            }
            st.invalidate();
        }
        ControlId::DictateCopyBtn => {
            if !st.dictate_text.trim().is_empty() {
                let _ = st.action_tx.send(SettingsAction::DictateCopy);
            }
        }
        ControlId::DictateClearBtn => {
            st.dictate_text.clear();
            st.dictate_status.clear();
            st.invalidate();
        }
        ControlId::HotkeyBtn => {
            if !st.capturing_hotkey {
                st.capturing_hotkey = true;
                st.capture_held_mods.clear();
                st.capture_peak_mods.clear();
                st.capture_any_key_down = false;
                let (tx, rx) = unbounded();
                Win32KeyboardHook::set_capture_channel(Some(tx));
                let _ = HOTKEY_CAPTURE_RX.lock().map(|mut g| *g = Some(rx));
            } else {
                st.capturing_hotkey = false;
                Win32KeyboardHook::set_capture_channel(None);
                let _ = HOTKEY_CAPTURE_RX.lock().map(|mut g| *g = None);
            }
            st.invalidate();
        }
        ControlId::ModeSeg(idx) => {
            if let Some(&mode) = TriggerMode::all().get(idx)
                && st.config.trigger_mode != mode
            {
                st.config.trigger_mode = mode;
                let _ = st
                    .action_tx
                    .send(SettingsAction::ConfigUpdated(st.config.clone()));
                st.invalidate();
            }
        }
        ControlId::LangSeg(idx) => {
            if let Some(&lang) = LanguageMode::all().get(idx)
                && st.config.language_mode != lang
            {
                st.config.language_mode = lang;
                let _ = st
                    .action_tx
                    .send(SettingsAction::ConfigUpdated(st.config.clone()));
                st.invalidate();
            }
        }
        ControlId::MicSelector => {
            let _ = unsafe { PostMessageW(Some(st.hwnd), WM_APP_MIC_MENU, WPARAM(0), LPARAM(0)) };
        }
        ControlId::MicTestBtn => {
            st.mic_testing = !st.mic_testing;
            if !st.mic_testing {
                st.mic_level_smooth = 0.0;
            }
            let _ = st
                .action_tx
                .send(SettingsAction::ToggleMicTest(st.mic_testing));
            st.sync_anim_timer();
            st.invalidate();
        }
        ControlId::AppModeSeg(idx) => {
            if let Some(&mode) = AppMode::all().get(idx)
                && st.config.app_mode != mode
            {
                st.config.app_mode = mode;
                let _ = st
                    .action_tx
                    .send(SettingsAction::ConfigUpdated(st.config.clone()));
                st.invalidate();
            }
        }
        ControlId::TranslationModelSeg(idx) => {
            if let Some(&model) = TranslationModel::all().get(idx)
                && st.config.translation_model != model
            {
                st.config.translation_model = model;
                let _ = st
                    .action_tx
                    .send(SettingsAction::ConfigUpdated(st.config.clone()));
                st.invalidate();
            }
        }
        ControlId::SwitchVoiceCommands => {
            st.config.voice_control_enabled = !st.config.voice_control_enabled;
            let _ = st.action_tx.send(SettingsAction::ConfigUpdated(st.config.clone()));
            st.sync_anim_timer(); st.invalidate();
        }
        ControlId::SwitchUia => {
            st.config.ui_automation_enabled = !st.config.ui_automation_enabled;
            let _ = st.action_tx.send(SettingsAction::ConfigUpdated(st.config.clone()));
            st.sync_anim_timer(); st.invalidate();
        }
        ControlId::SwitchPunctuation => {
            st.config.punctuation_commands_enabled = !st.config.punctuation_commands_enabled;
            let _ = st.action_tx.send(SettingsAction::ConfigUpdated(st.config.clone()));
            st.sync_anim_timer(); st.invalidate();
        }
        ControlId::SwitchDictionary => {
            st.config.personal_dictionary_enabled = !st.config.personal_dictionary_enabled;
            let _ = st.action_tx.send(SettingsAction::ConfigUpdated(st.config.clone()));
            st.sync_anim_timer(); st.invalidate();
        }
        ControlId::SwitchMixedNames => {
            st.config.mixed_language_names_enabled = !st.config.mixed_language_names_enabled;
            let _ = st.action_tx.send(SettingsAction::ConfigUpdated(st.config.clone()));
            st.sync_anim_timer(); st.invalidate();
        }
        ControlId::SwitchHistory => {
            st.config.persist_history = !st.config.persist_history;
            let _ = st.action_tx.send(SettingsAction::ConfigUpdated(st.config.clone()));
            st.sync_anim_timer(); st.invalidate();
        }
        ControlId::SwitchLiveTranscribe => {
            st.config.live_transcribe_enabled = !st.config.live_transcribe_enabled;
            let _ = st.action_tx.send(SettingsAction::ConfigUpdated(st.config.clone()));
            st.sync_anim_timer(); st.invalidate();
        }
        ControlId::SwitchLiveTranslate => {
            st.config.live_translate_enabled = !st.config.live_translate_enabled;
            if st.config.live_translate_enabled {
                st.config.live_transcribe_enabled = true;
            }
            let _ = st.action_tx.send(SettingsAction::ConfigUpdated(st.config.clone()));
            st.sync_anim_timer(); st.invalidate();
        }
        ControlId::SwitchPersianFormatting => {
            st.config.persian_formatting_enabled = !st.config.persian_formatting_enabled;
            let _ = st.action_tx.send(SettingsAction::ConfigUpdated(st.config.clone()));
            st.sync_anim_timer(); st.invalidate();
        }
        ControlId::SwitchVoiceEmoji => {
            st.config.voice_emoji_enabled = !st.config.voice_emoji_enabled;
            let _ = st.action_tx.send(SettingsAction::ConfigUpdated(st.config.clone()));
            st.sync_anim_timer(); st.invalidate();
        }
        ControlId::SwitchScreenTranslate => {
            st.config.screen_translate_enabled = !st.config.screen_translate_enabled;
            let _ = st.action_tx.send(SettingsAction::ConfigUpdated(st.config.clone()));
            st.sync_anim_timer(); st.invalidate();
        }
        ControlId::FontSeg(idx) => {
            st.config.subtitle_font_size = [16, 20, 24, 28][idx.min(3)];
            let _ = st.action_tx.send(SettingsAction::ConfigUpdated(st.config.clone()));
            st.invalidate();
        }
        ControlId::OpacitySeg(idx) => {
            st.config.overlay_opacity_percent = [70, 85, 100][idx.min(2)];
            let _ = st.action_tx.send(SettingsAction::ConfigUpdated(st.config.clone()));
            st.invalidate();
        }
        ControlId::SwitchLive => {
            st.config.show_live_text = !st.config.show_live_text;
            let _ = st
                .action_tx
                .send(SettingsAction::ConfigUpdated(st.config.clone()));
            st.sync_anim_timer();
            st.invalidate();
        }
        ControlId::SwitchSound => {
            st.config.sound_cues = !st.config.sound_cues;
            let _ = st
                .action_tx
                .send(SettingsAction::ConfigUpdated(st.config.clone()));
            st.sync_anim_timer();
            st.invalidate();
        }
        ControlId::SwitchAutostart => {
            st.config.autostart = !st.config.autostart;
            let _ = st
                .action_tx
                .send(SettingsAction::ConfigUpdated(st.config.clone()));
            st.sync_anim_timer();
            st.invalidate();
        }
        ControlId::SwitchAutoUpdates => {
            st.config.auto_check_updates = !st.config.auto_check_updates;
            let _ = st
                .action_tx
                .send(SettingsAction::ConfigUpdated(st.config.clone()));
            st.sync_anim_timer();
            st.invalidate();
        }
        ControlId::UpdateBtn => {
            let (_, enabled) = st.update_btn_info();
            if enabled {
                let act = if st.update_status.available_target().is_some() {
                    SettingsAction::InstallUpdate
                } else {
                    SettingsAction::CheckUpdates
                };
                let _ = st.action_tx.send(act);
            }
        }
        ControlId::ReleaseNotesBtn => {
            let _ = st.action_tx.send(SettingsAction::OpenReleaseNotes);
        }
        ControlId::ImportBtn => {
            let _ = st.action_tx.send(SettingsAction::OpenImport);
        }
        ControlId::ExitBtn => {
            let _ = st.action_tx.send(SettingsAction::ExitRequested);
        }
        ControlId::MinimizeBtn => {
            let _ = st.action_tx.send(SettingsAction::MinimizedToTray);
        }
    }
}

struct NavVisual {
    active: bool,
    hovered: bool,
    focused: bool,
}

fn draw_nav_item(
    rt: &ID2D1HwndRenderTarget,
    res: &CanvasResources,
    rect: RectF,
    label: &str,
    icon: IconKind,
    visual: NavVisual,
    palette: &ThemePalette,
) {
    let col = if visual.active {
        palette.accent
    } else {
        palette.text_secondary
    };
    if visual.active {
        if let Some(b) = brush(rt, palette.accent) {
            let bar = RectF::xywh(rect.left, rect.top + 12.0, 3.0, rect.height() - 24.0);
            unsafe { rt.FillRoundedRectangle(&bar.rounded(1.5), &b) };
        }
    } else if visual.hovered && let Some(b) = brush(rt, palette.subtle_bg.with_alpha(0.65)) {
        unsafe { rt.FillRoundedRectangle(&rect.inset(4.0, 4.0).rounded(CONTROL_RADIUS), &b) };
    }
    let cx = (rect.left + rect.right) * 0.5;
    draw_icon(rt, res, icon, cx, rect.top + 22.0, 16.0, col);
    draw_text(
        rt,
        label,
        &res.fmt_caption_center,
        RectF::xywh(rect.left + 4.0, rect.top + 38.0, rect.width() - 8.0, 16.0),
        col,
    );
    if visual.focused {
        draw_focus_ring(rt, rect.inset(4.0, 4.0), CONTROL_RADIUS, palette);
    }
}

fn paint_settings(st: &mut SettingsState) {
    if st.rt.is_none() {
        let Ok(rt) = st.res.create_hwnd_target(st.hwnd, st.dpi as f32) else {
            return;
        };
        st.rt = Some(rt);
    }
    let Some(rt) = st.rt.as_ref() else {
        return;
    };

    let p = st.palette;
    let l = st.layout;
    let res = &st.res;

    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&d2d_color(p.window_bg)));

        // Left navigation rail (Fluent 2 / PC Manager shell).
        if let Some(rail_bg) = brush(rt, p.subtle_bg.with_alpha(0.35)) {
            rt.FillRectangle(
                &RectF::xywh(0.0, 0.0, RAIL_W, st.page.height()).to_d2d(),
                &rail_bg,
            );
        }
        draw_nav_item(
            rt, res, l.rail_home, "Home", IconKind::Home,
            NavVisual {
                active: st.page == Page::Home,
                hovered: st.hovered == Some(ControlId::NavHome),
                focused: st.focused == Some(ControlId::NavHome),
            },
            &p,
        );
        draw_nav_item(
            rt, res, l.rail_commands, "Commands", IconKind::Settings,
            NavVisual {
                active: st.page == Page::Commands,
                hovered: st.hovered == Some(ControlId::NavCommands),
                focused: st.focused == Some(ControlId::NavCommands),
            },
            &p,
        );
        draw_nav_item(
            rt, res, l.rail_translate, "Translate", IconKind::Settings,
            NavVisual {
                active: st.page == Page::Translate,
                hovered: st.hovered == Some(ControlId::NavTranslate),
                focused: st.focused == Some(ControlId::NavTranslate),
            },
            &p,
        );
        draw_nav_item(
            rt, res, l.rail_settings, "System", IconKind::Settings,
            NavVisual {
                active: st.page == Page::Settings,
                hovered: st.hovered == Some(ControlId::NavSettings),
                focused: st.focused == Some(ControlId::NavSettings),
            },
            &p,
        );
        draw_text(rt, st.page.title(), &res.fmt_title, l.page_title, p.text_primary);

        match st.page {
            Page::Home => {
        // Dictate now card (in-app dictation, bypasses hotkey/tray — task §1-2)
        draw_card(rt, l.card_dictate, SettingsLayoutMetrics::CARD_RADIUS, &p);
        let sec0 = RectF::xywh(l.card_dictate.left + 12.0, l.card_dictate.top + 8.0, 200.0, 16.0);
        draw_text(rt, "Dictate now", &res.fmt_section, sec0, p.text_secondary);

        draw_button(
            rt,
            res,
            l.btn_dictate,
            if st.dictate_holding { "Listening..." } else { "Hold to talk" },
            ButtonStyle::Primary,
            st.hovered == Some(ControlId::DictateBtn),
            st.pressed == Some(ControlId::DictateBtn),
            st.focused == Some(ControlId::DictateBtn),
            false,
            None,
            &p,
        );
        draw_button(
            rt,
            res,
            l.btn_dictate_copy,
            "Copy",
            ButtonStyle::Secondary,
            st.hovered == Some(ControlId::DictateCopyBtn),
            st.pressed == Some(ControlId::DictateCopyBtn),
            st.focused == Some(ControlId::DictateCopyBtn),
            st.dictate_text.trim().is_empty() || st.dictate_holding,
            None,
            &p,
        );
        draw_button(
            rt,
            res,
            l.btn_dictate_clear,
            "Clear",
            ButtonStyle::Secondary,
            st.hovered == Some(ControlId::DictateClearBtn),
            st.pressed == Some(ControlId::DictateClearBtn),
            st.focused == Some(ControlId::DictateClearBtn),
            false,
            None,
            &p,
        );

        // Transcript box (readonly display, wrapped text)
        if let Some(box_brush) = brush(rt, p.subtle_bg) {
            rt.FillRoundedRectangle(&l.dictate_box.rounded(CONTROL_RADIUS), &box_brush);
        }
        let box_text = if st.dictate_text.trim().is_empty() {
            "Hold the button and speak Persian...".to_string()
        } else {
            st.dictate_text.clone()
        };
        let box_col = if st.dictate_text.trim().is_empty() {
            p.text_muted
        } else {
            p.text_primary
        };
        draw_text(
            rt,
            &box_text,
            &res.fmt_body,
            RectF::xywh(l.dictate_box.left + 8.0, l.dictate_box.top + 4.0, l.dictate_box.width() - 16.0, l.dictate_box.height() - 8.0),
            box_col,
        );
        if !st.dictate_status.is_empty() {
            draw_text(rt, &st.dictate_status, &res.fmt_caption, l.dictate_status, p.text_secondary);
        }

        // Карточка 1: Dictation
        draw_card(rt, l.card_dictation, SettingsLayoutMetrics::CARD_RADIUS, &p);
        let sec1 = RectF::xywh(l.card_dictation.left + 12.0, l.card_dictation.top + 8.0, 200.0, 16.0);
        draw_text(rt, "Dictation", &res.fmt_section, sec1, p.text_secondary);

        draw_text(
            rt,
            "Hotkey",
            &res.fmt_body,
            RectF::xywh(l.card_dictation.left + 12.0, l.btn_hotkey.top, 70.0, l.btn_hotkey.height()),
            p.text_secondary,
        );
        let caps = hotkey_keycaps(&st.config.hotkey);
        draw_keycaps(
            rt,
            res,
            RectF::xywh(
                l.keycaps_start_x,
                l.keycaps_cy - 14.0,
                (l.keycaps_max_right - l.keycaps_start_x).max(60.0),
                28.0,
            ),
            &caps,
            st.capturing_hotkey,
            &p,
        );
        draw_button(
            rt,
            res,
            l.btn_hotkey,
            if st.capturing_hotkey { "Cancel (Esc)" } else { "Change..." },
            ButtonStyle::Secondary,
            st.hovered == Some(ControlId::HotkeyBtn),
            st.pressed == Some(ControlId::HotkeyBtn),
            st.focused == Some(ControlId::HotkeyBtn),
            false,
            None,
            &p,
        );

        draw_text(
            rt,
            "Mode",
            &res.fmt_body,
            RectF::xywh(l.card_dictation.left + 12.0, l.seg_mode.top, 70.0, l.seg_mode.height()),
            p.text_secondary,
        );
        let mode_labels = [
            trigger_mode_segment_label(TriggerMode::Hybrid),
            trigger_mode_segment_label(TriggerMode::PushToTalk),
            trigger_mode_segment_label(TriggerMode::Toggle),
        ];
        let mode_idx = TriggerMode::all()
            .iter()
            .position(|&m| m == st.config.trigger_mode)
            .unwrap_or(0);
        let hovered_mode = match st.hovered {
            Some(ControlId::ModeSeg(i)) => Some(i),
            _ => None,
        };
        draw_segmented(
            rt,
            res,
            l.seg_mode,
            &mode_labels,
            mode_idx,
            hovered_mode,
            matches!(st.focused, Some(ControlId::ModeSeg(_))),
            false,
            &p,
        );

        draw_text(
            rt,
            "Language",
            &res.fmt_body,
            RectF::xywh(l.card_dictation.left + 12.0, l.seg_lang.top, 70.0, l.seg_lang.height()),
            p.text_secondary,
        );
        let lang_labels = [
            language_segment_label(LanguageMode::Auto),
            language_segment_label(LanguageMode::Fa),
            language_segment_label(LanguageMode::En),
        ];
        let lang_idx = LanguageMode::all()
            .iter()
            .position(|&lang| lang == st.config.language_mode)
            .unwrap_or(0);
        let hovered_lang = match st.hovered {
            Some(ControlId::LangSeg(i)) => Some(i),
            _ => None,
        };
        draw_segmented(
            rt,
            res,
            l.seg_lang,
            &lang_labels,
            lang_idx,
            hovered_lang,
            matches!(st.focused, Some(ControlId::LangSeg(_))),
            false,
            &p,
        );

            }
            Page::Commands | Page::Translate | Page::Settings => {
        // Microphone card (System page only)
        if st.page == Page::Settings {
        draw_card(rt, l.card_mic, SettingsLayoutMetrics::CARD_RADIUS, &p);
        let sec2 = RectF::xywh(l.card_mic.left + 12.0, l.card_mic.top + 8.0, 200.0, 16.0);
        draw_text(rt, "Microphone", &res.fmt_section, sec2, p.text_secondary);

        let mic_name = st.selected_mic_label();
        draw_selector(
            rt,
            res,
            l.mic_selector,
            &mic_name,
            st.hovered == Some(ControlId::MicSelector),
            st.focused == Some(ControlId::MicSelector),
            &p,
        );

        draw_text(
            rt,
            "Level",
            &res.fmt_body,
            RectF::xywh(l.card_mic.left + 12.0, l.btn_mic_test.top, 58.0, l.btn_mic_test.height()),
            p.text_secondary,
        );
        draw_vu_meter(rt, l.vu_meter, st.mic_level_smooth, st.mic_testing, &p);
        draw_button(
            rt,
            res,
            l.btn_mic_test,
            if st.mic_testing { "Stop" } else { "Test" },
            if st.mic_testing {
                ButtonStyle::Primary
            } else {
                ButtonStyle::Secondary
            },
            st.hovered == Some(ControlId::MicTestBtn),
            st.pressed == Some(ControlId::MicTestBtn),
            st.focused == Some(ControlId::MicTestBtn),
            false,
            None,
            &p,
        );

        }
        // Features card: mode + per-feature switches (per-feature pages).
        draw_card(rt, l.card_features, SettingsLayoutMetrics::CARD_RADIUS, &p);
        let secf = RectF::xywh(l.card_features.left + 12.0, l.card_features.top + 8.0, 320.0, 16.0);
        draw_text(rt, "Features — Simple is speech-to-text only", &res.fmt_section, secf, p.text_secondary);
        let app_mode_labels = [AppMode::Simple.label_en(), AppMode::Advanced.label_en()];
        let app_mode_idx = AppMode::all().iter().position(|&m| m == st.config.app_mode).unwrap_or(1);
        let hovered_app_mode = match st.hovered {
            Some(ControlId::AppModeSeg(i)) => Some(i),
            _ => None,
        };
        draw_segmented(
            rt, res, l.seg_app_mode, &app_mode_labels, app_mode_idx, hovered_app_mode,
            matches!(st.focused, Some(ControlId::AppModeSeg(_))), false, &p,
        );
        let feature_labels = [
            "Voice commands",
            "UI Automation",
            "Punctuation «ویرگول»",
            "Dictionary + snippets",
            "English names (FA+EN)",
            "Save history",
            "Live transcribe (system audio)",
            "Live translate EN→FA",
            "Persian half-space + digits",
            "Voice emoji «ایموجی قلب»",
            "Screen translate «صفحه رو ترجمه کن»",
        ];
        let feature_ids = [
            ControlId::SwitchVoiceCommands,
            ControlId::SwitchUia,
            ControlId::SwitchPunctuation,
            ControlId::SwitchDictionary,
            ControlId::SwitchMixedNames,
            ControlId::SwitchHistory,
            ControlId::SwitchLiveTranscribe,
            ControlId::SwitchLiveTranslate,
            ControlId::SwitchPersianFormatting,
            ControlId::SwitchVoiceEmoji,
            ControlId::SwitchScreenTranslate,
        ];
        for (slot, &i) in feature_visible(st.page).iter().enumerate() {
            let row = l.feature_rows[slot];
            let label_r = RectF {
                left: row.left,
                top: row.top,
                right: l.feature_switches[slot].left - 8.0,
                bottom: row.bottom,
            };
            // In Simple mode the advanced-only switches are dimmed: their
            // saved state is kept but has no effect until Advanced.
            let dimmed = !st.config.is_advanced() && (i < 2 || i == 7);
            draw_text(
                rt, feature_labels[i], &res.fmt_body, label_r,
                if dimmed { p.text_muted } else { p.text_primary },
            );
            draw_switch(
                rt, l.feature_switches[slot], st.switch_anim[i],
                st.hovered == Some(feature_ids[i]),
                st.focused == Some(feature_ids[i]), &p,
            );
        }

        draw_text(
            rt,
            "Translation model",
            &res.fmt_body,
            RectF::xywh(l.card_features.left + 12.0, l.seg_translation_model.top, 112.0, 30.0),
            if st.config.is_advanced() { p.text_primary } else { p.text_muted },
        );
        let model_labels = [
            TranslationModel::Bergamot.label_en(),
            TranslationModel::Opus.label_en(),
        ];
        let model_idx = TranslationModel::all()
            .iter()
            .position(|&m| m == st.config.translation_model)
            .unwrap_or(0);
        let hovered_model = match st.hovered {
            Some(ControlId::TranslationModelSeg(i)) => Some(i),
            _ => None,
        };
        draw_segmented(
            rt, res, l.seg_translation_model, &model_labels, model_idx, hovered_model,
            matches!(st.focused, Some(ControlId::TranslationModelSeg(_))), false, &p,
        );

        if st.page == Page::Translate {
            draw_card(rt, l.card_system, SettingsLayoutMetrics::CARD_RADIUS, &p);
            draw_text(rt, "Subtitle / overlay customization", &res.fmt_section,
                RectF::xywh(l.card_system.left + 12.0, l.card_system.top + 8.0, 320.0, 16.0), p.text_secondary);
            draw_text(rt, "Font size", &res.fmt_body,
                RectF::xywh(l.card_system.left + 12.0, l.seg_font.top, 112.0, 30.0), p.text_primary);
            let font_idx = [16u32, 20, 24, 28].iter().position(|&v| v == st.config.subtitle_font_size).unwrap_or(1);
            draw_segmented(rt, res, l.seg_font, &["16", "20", "24", "28"], font_idx,
                match st.hovered { Some(ControlId::FontSeg(i)) => Some(i), _ => None },
                matches!(st.focused, Some(ControlId::FontSeg(_))), false, &p);
            draw_text(rt, "Overlay opacity", &res.fmt_body,
                RectF::xywh(l.card_system.left + 12.0, l.seg_opacity.top, 112.0, 30.0), p.text_primary);
            let op_idx = [70u32, 85, 100].iter().position(|&v| v == st.config.overlay_opacity_percent).unwrap_or(1);
            draw_segmented(rt, res, l.seg_opacity, &["70%", "85%", "100%"], op_idx,
                match st.hovered { Some(ControlId::OpacitySeg(i)) => Some(i), _ => None },
                matches!(st.focused, Some(ControlId::OpacitySeg(_))), false, &p);
            draw_text(rt, "Say «صفحه رو ترجمه کن» — Persian appears over the original text. Esc closes.",
                &res.fmt_caption, RectF::xywh(l.card_system.left + 12.0, 560.0, 400.0, 32.0), p.text_muted);
        }
        if st.page == Page::Settings {
        draw_card(rt, l.card_system, SettingsLayoutMetrics::CARD_RADIUS, &p);
        let sec3 = RectF::xywh(l.card_system.left + 12.0, l.card_system.top + 8.0, 240.0, 16.0);
        draw_text(rt, "System and updates", &res.fmt_section, sec3, p.text_secondary);

        let switch_labels = [
            "Live text in floating pill",
            "Start/stop sound cues",
            "Start with Windows",
            "Automatically check for updates",
        ];
        let switch_ids = [
            ControlId::SwitchLive,
            ControlId::SwitchSound,
            ControlId::SwitchAutostart,
            ControlId::SwitchAutoUpdates,
        ];
        for i in 0..4 {
            let row = l.switch_rows[i];
            let label_r = RectF {
                left: row.left,
                top: row.top,
                right: l.switches[i].left - 10.0,
                bottom: row.bottom,
            };
            let hovered = st.hovered == Some(switch_ids[i]);
            let focused = st.focused == Some(switch_ids[i]);
            draw_text(
                rt,
                switch_labels[i],
                &res.fmt_body,
                label_r,
                p.text_primary,
            );
            draw_switch(rt, l.switches[i], st.switch_anim[i + 11], hovered, focused, &p);
        }

        if let Some(div_b) = brush(rt, p.border) {
            let div_r = RectF::xywh(
                l.card_system.left + 12.0,
                l.divider_y,
                l.card_system.width() - 24.0,
                1.0,
            );
            rt.FillRectangle(&div_r.to_d2d(), &div_b);
        }

        let status_txt = st.update_status.settings_status_text();
        let status_col = match &st.update_status {
            UpdateStatus::Available(_) => p.accent,
            UpdateStatus::Error { .. } => p.danger,
            _ => p.text_secondary,
        };
        draw_text(rt, &status_txt, &res.fmt_caption, l.update_status, status_col);
        if let Some(pct) = st.update_status.download_percent() {
            draw_progress_bar(rt, l.update_progress, pct, &p);
        }

        // Real resolved data paths (small grey) — task: prove where files go.
        {
            let status = crate::storage::paths::app_data_dir_status();
            let paths_txt = if status.used_fallback {
                format!(
                    "Data: {} (TEMP fallback; primary {} failed)",
                    status.effective.display(),
                    status.primary.display()
                )
            } else {
                format!("Data: {}", status.effective.display())
            };
            draw_text(rt, &paths_txt, &res.fmt_caption, l.paths_line, p.text_muted);
        }

        let (upd_label, upd_enabled) = st.update_btn_info();
        let upd_style = if st.update_status.available_target().is_some() {
            ButtonStyle::Primary
        } else {
            ButtonStyle::Subtle
        };
        draw_button(
            rt,
            res,
            l.btn_update,
            &upd_label,
            upd_style,
            st.hovered == Some(ControlId::UpdateBtn),
            st.pressed == Some(ControlId::UpdateBtn),
            st.focused == Some(ControlId::UpdateBtn),
            !upd_enabled,
            None,
            &p,
        );
        draw_button(
            rt,
            res,
            l.btn_release_notes,
            "What's new",
            ButtonStyle::Subtle,
            st.hovered == Some(ControlId::ReleaseNotesBtn),
            st.pressed == Some(ControlId::ReleaseNotesBtn),
            st.focused == Some(ControlId::ReleaseNotesBtn),
            false,
            None,
            &p,
        );

        }
        // Command bar
        draw_button(
            rt,
            res,
            l.btn_import,
            "Transcribe audio...",
            ButtonStyle::Secondary,
            st.hovered == Some(ControlId::ImportBtn),
            st.pressed == Some(ControlId::ImportBtn),
            st.focused == Some(ControlId::ImportBtn),
            false,
            Some(IconKind::AudioFile),
            &p,
        );
        draw_button(
            rt,
            res,
            l.btn_exit,
            "Quit",
            ButtonStyle::GhostDanger,
            st.hovered == Some(ControlId::ExitBtn),
            st.pressed == Some(ControlId::ExitBtn),
            st.focused == Some(ControlId::ExitBtn),
            false,
            None,
            &p,
        );
        draw_button(
            rt,
            res,
            l.btn_minimize,
            "Minimize",
            ButtonStyle::Primary,
            st.hovered == Some(ControlId::MinimizeBtn),
            st.pressed == Some(ControlId::MinimizeBtn),
            st.focused == Some(ControlId::MinimizeBtn),
            false,
            None,
            &p,
        );
            }
        }

        let hr = rt.EndDraw(None, None);
        if hr == Err(D2DERR_RECREATE_TARGET.into()) {
            st.rt = None;
        }
    }
}

fn dip_coords(lparam: LPARAM, dpi: u32) -> (f32, f32) {
    let x_px = (lparam.0 & 0xFFFF) as i16 as f32;
    let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    let scale = dpi.max(96) as f32 / 96.0;
    (x_px / scale, y_px / scale)
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_CREATE => {
                let cs = &*(lparam.0 as *const CREATESTRUCTW);
                let state_ptr = cs.lpCreateParams as *const RefCell<SettingsState>;
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);

                let dpi = GetDpiForWindow(hwnd).max(96);
                let state_rc = Rc::from_raw(state_ptr);
                let state_clone = state_rc.clone();
                let _ = Rc::into_raw(state_rc);

                {
                    let mut st = state_clone.borrow_mut();
                    st.hwnd = hwnd;
                    st.dpi = dpi;
                    apply_dwm_window_theme(hwnd, &st.palette);
                    DragAcceptFiles(hwnd, true);
                }

                let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
                let (win_w, win_h) = scaled_window_size(
                    WIN_W,
                    Page::Home.height(),
                    style,
                    WS_EX_CONTROLPARENT,
                    dpi,
                );
                let _ = SetWindowPos(hwnd, None, 0, 0, win_w, win_h, SWP_NOMOVE | SWP_NOZORDER);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
                if let Some(rc) = ptr.as_ref() {
                    paint_settings(&mut rc.borrow_mut());
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_SIZE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
                if let Some(rc) = ptr.as_ref() {
                    let st = rc.borrow();
                    let w = (lparam.0 & 0xFFFF) as u32;
                    let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
                    if let Some(rt) = st.rt.as_ref()
                        && w > 0
                        && h > 0
                    {
                        let _ = rt.Resize(&D2D_SIZE_U {
                            width: w,
                            height: h,
                        });
                    }
                    st.invalidate();
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
                if let Some(rc) = ptr.as_ref() {
                    let mut st = rc.borrow_mut();
                    let new_dpi = (wparam.0 & 0xFFFF) as u32;
                    st.dpi = new_dpi.max(96);
                    if let Some(rt) = st.rt.as_ref() {
                        rt.SetDpi(st.dpi as f32, st.dpi as f32);
                    }
                    st.invalidate();
                }
                LRESULT(0)
            }
            WM_SETTINGCHANGE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
                if let Some(rc) = ptr.as_ref() {
                    rc.borrow_mut().refresh_theme();
                }
                LRESULT(0)
            }
            WM_APP_SET_PAGE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
                if let Some(rc) = ptr.as_ref() {
                    let target = match wparam.0 {
                        x if x == Page::Commands as usize => Page::Commands,
                        x if x == Page::Translate as usize => Page::Translate,
                        x if x == Page::Settings as usize => Page::Settings,
                        _ => Page::Home,
                    };
                    let (hwnd, dpi, current) = {
                        let st = rc.borrow();
                        (st.hwnd, st.dpi, st.page)
                    };
                    if current != target {
                        // Resize with no state borrow held: SetWindowPos sends WM_SIZE,
                        // which borrows the state.
                        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
                        let (w, h) = scaled_window_size(
                            WIN_W,
                            target.height(),
                            style,
                            WS_EX_CONTROLPARENT,
                            dpi,
                        );
                        let _ = SetWindowPos(
                            hwnd,
                            None,
                            0,
                            0,
                            w,
                            h,
                            SWP_NOMOVE | SWP_NOZORDER,
                        );
                        let title = wide_null("Rasa");
                        let _ = SetWindowTextW(hwnd, PCWSTR(title.as_ptr()));
                        if let Ok(mut st) = rc.try_borrow_mut() {
                            st.page = target;
                            st.layout = compute_settings_layout(target);
                            st.hovered = None;
                            st.pressed = None;
                            st.focused = None;
                            st.invalidate();
                        }
                    }
                }
                LRESULT(0)
            }
            WM_APP_MIC_MENU => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
                if let Some(rc) = ptr.as_ref() {
                    let (hwnd, dpi, selector, devices, selected, tx) = {
                        let st = rc.borrow();
                        (
                            st.hwnd,
                            st.dpi,
                            st.layout.mic_selector,
                            st.devices.clone(),
                            st.config.input_device_id.clone(),
                            st.action_tx.clone(),
                        )
                    };
                    if let Some(choice) =
                        show_mic_popup_menu(hwnd, dpi, selector, &devices, selected.as_deref())
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.config.input_device_id = choice;
                        let _ = tx.send(SettingsAction::ConfigUpdated(st.config.clone()));
                        st.invalidate();
                    }
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
                if let Some(rc) = ptr.as_ref() {
                    let mut st = rc.borrow_mut();
                    if !st.tracking_mouse {
                        request_mouse_leave(hwnd);
                        st.tracking_mouse = true;
                    }
                    let (x, y) = dip_coords(lparam, st.dpi);
                    let next = hit_test_layout(&st.layout, st.page, x, y);
                    if next != st.hovered {
                        st.hovered = next;
                        st.invalidate();
                    }
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
                if let Some(rc) = ptr.as_ref() {
                    let mut st = rc.borrow_mut();
                    st.tracking_mouse = false;
                    if st.hovered.is_some() || st.pressed.is_some() {
                        st.hovered = None;
                        st.pressed = None;
                        st.invalidate();
                    }
                    // Safety: leaving the window while holding stops dictation.
                    if st.dictate_holding {
                        st.dictate_holding = false;
                        st.dictate_status = "Writing...".to_string();
                        let _ = st.action_tx.send(SettingsAction::DictateHold(false));
                        st.invalidate();
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
                if let Some(rc) = ptr.as_ref() {
                    let mut st = rc.borrow_mut();
                    let (x, y) = dip_coords(lparam, st.dpi);
                    st.pressed = hit_test_layout(&st.layout, st.page, x, y);
                    st.focused = st.pressed;
                    // Hold-to-Talk: mouse-down starts immediately (task §2).
                    if st.pressed == Some(ControlId::DictateBtn) && !st.dictate_holding {
                        st.dictate_holding = true;
                        st.dictate_status = "Listening...".to_string();
                        let _ = st.action_tx.send(SettingsAction::DictateHold(true));
                    }
                    st.invalidate();
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
                if let Some(rc) = ptr.as_ref() {
                    let mut st = rc.borrow_mut();
                    let (x, y) = dip_coords(lparam, st.dpi);
                    let released = hit_test_layout(&st.layout, st.page, x, y);
                    let pressed = st.pressed.take();
                    // Hold-to-Talk: any mouse-up ends the hold (task §2).
                    if st.dictate_holding {
                        st.dictate_holding = false;
                        st.dictate_status = "Writing...".to_string();
                        let _ = st.action_tx.send(SettingsAction::DictateHold(false));
                        st.invalidate();
                        return LRESULT(0);
                    }
                    if let (Some(p_id), Some(r_id)) = (pressed, released)
                        && p_id == r_id
                    {
                        activate_control(&mut st, r_id);
                    }
                    st.invalidate();
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
                if let Some(rc) = ptr.as_ref() {
                    let mut st = rc.borrow_mut();
                    let vk = wparam.0 as u16;
                    if vk == VK_TAB.0 {
                        let shift = (GetKeyState(VK_SHIFT.0 as i32) & (0x8000u16 as i16)) != 0;
                        let order = st.focus_order();
                        let cur = st
                            .focused
                            .and_then(|f| order.iter().position(|x| std::mem::discriminant(x) == std::mem::discriminant(&f)));
                        let next_idx = match (cur, shift) {
                            (None, false) => 0,
                            (None, true) => order.len() - 1,
                            (Some(i), false) => (i + 1) % order.len(),
                            (Some(0), true) => order.len() - 1,
                            (Some(i), true) => i - 1,
                        };
                        st.focused = Some(order[next_idx]);
                        st.invalidate();
                        return LRESULT(0);
                    } else if vk == VK_SPACE.0 || vk == VK_RETURN.0 {
                        if let Some(fid) = st.focused {
                            activate_control(&mut st, fid);
                            return LRESULT(0);
                        }
                    } else if vk == VK_LEFT.0 || vk == VK_RIGHT.0 {
                        let delta: isize = if vk == VK_RIGHT.0 { 1 } else { -1 };
                        match st.focused {
                            Some(ControlId::ModeSeg(_)) => {
                                let cur = TriggerMode::all()
                                    .iter()
                                    .position(|&m| m == st.config.trigger_mode)
                                    .unwrap_or(0) as isize;
                                let next = (cur + delta).rem_euclid(3) as usize;
                                activate_control(&mut st, ControlId::ModeSeg(next));
                                return LRESULT(0);
                            }
                            Some(ControlId::LangSeg(_)) => {
                                let cur = LanguageMode::all()
                                    .iter()
                                    .position(|&l| l == st.config.language_mode)
                                    .unwrap_or(0) as isize;
                                let next = (cur + delta).rem_euclid(3) as usize;
                                activate_control(&mut st, ControlId::LangSeg(next));
                                return LRESULT(0);
                            }
                            _ => {}
                        }
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_TIMER if wparam.0 == TIMER_ANIM_ID => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
                if let Some(rc) = ptr.as_ref() {
                    let mut st = rc.borrow_mut();
                    let targets = st.switch_targets();
                    for (cur, tgt) in st.switch_anim.iter_mut().zip(targets) {
                        *cur += (tgt - *cur) * 0.36;
                        if (*cur - tgt).abs() < 0.01 {
                            *cur = tgt;
                        }
                    }
                    if !st.mic_testing && st.mic_level_smooth > 0.0 {
                        st.mic_level_smooth = smooth_level(st.mic_level_smooth, 0.0);
                        if st.mic_level_smooth < 0.005 {
                            st.mic_level_smooth = 0.0;
                        }
                    }
                    st.sync_anim_timer();
                    st.invalidate();
                }
                LRESULT(0)
            }
            WM_DROPFILES => {
                let path = super::import::dropped_file(wparam);
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
                if let Some(state) = ptr.as_ref() {
                    let _ = state
                        .borrow()
                        .action_tx
                        .send(SettingsAction::DroppedAudio(path));
                }
                LRESULT(0)
            }
            WM_ACTIVATE if (wparam.0 & 0xFFFF) == WA_INACTIVE as usize => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
                if let Some(state) = ptr.as_ref()
                    && let Ok(mut state) = state.try_borrow_mut()
                    && state.capturing_hotkey
                {
                    state.capturing_hotkey = false;
                    Win32KeyboardHook::set_capture_channel(None);
                    let _ = HOTKEY_CAPTURE_RX
                        .lock()
                        .map(|mut receiver| *receiver = None);
                    state.invalidate();
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CLOSE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
                if !ptr.is_null() {
                    let st = (&*ptr).borrow();
                    let _ = st.action_tx.send(SettingsAction::MinimizedToTray);
                }
                LRESULT(0)
            }
            WM_NCDESTROY => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
                if !ptr.is_null() {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    let rc = Rc::from_raw(ptr);
                    if rc.borrow().anim_timer_active {
                        let _ = KillTimer(Some(hwnd), TIMER_ANIM_ID);
                    }
                    drop(rc);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_and_settings_pages_fit_bounds_and_hit_tests_cleanly() {
        let l = compute_settings_layout(Page::Home);
        assert!(l.card_dictate.top >= l.page_title.bottom);
        assert!(l.card_dictation.bottom <= Page::Home.height());
        assert!(l.card_dictate.left >= RAIL_W);

        let hk_cx = (l.btn_hotkey.left + l.btn_hotkey.right) * 0.5;
        let hk_cy = (l.btn_hotkey.top + l.btn_hotkey.bottom) * 0.5;
        assert_eq!(
            hit_test_layout(&l, Page::Home, hk_cx, hk_cy),
            Some(ControlId::HotkeyBtn)
        );
        let mode_segs = segmented_rects(l.seg_mode, 3);
        assert_eq!(
            hit_test_layout(
                &l,
                Page::Home,
                (mode_segs[1].left + mode_segs[1].right) * 0.5,
                (mode_segs[1].top + mode_segs[1].bottom) * 0.5
            ),
            Some(ControlId::ModeSeg(1))
        );
        // Settings-only controls are not clickable on Home.
        assert_eq!(
            hit_test_layout(&l, Page::Home, l.btn_minimize.left + 10.0, l.btn_minimize.top + 10.0),
            None
        );

        let l = compute_settings_layout(Page::Settings);
        assert!(l.card_mic.top >= l.page_title.bottom);
        assert!(l.card_mic.bottom < l.card_system.top);
        assert!(l.card_system.bottom < l.btn_minimize.top);
        assert!(l.btn_minimize.bottom <= Page::Settings.height() - 10.0);
        let sw_row = l.switch_rows[2];
        assert_eq!(
            hit_test_layout(&l, Page::Settings, sw_row.left + 10.0, (sw_row.top + sw_row.bottom) * 0.5),
            Some(ControlId::SwitchAutostart)
        );
        // Home-only card heading is not clickable on Settings.
        assert_eq!(
            hit_test_layout(&l, Page::Settings, l.card_dictate.left + 20.0, l.card_dictate.top + 8.0),
            None
        );
        // Rail navigation is available on both pages.
        assert_eq!(
            hit_test_layout(&l, Page::Settings, l.rail_home.left + 10.0, l.rail_home.top + 10.0),
            Some(ControlId::NavHome)
        );
        assert_eq!(
            hit_test_layout(&l, Page::Home, l.rail_settings.left + 10.0, l.rail_settings.top + 10.0),
            Some(ControlId::NavSettings)
        );
        assert_eq!(hit_test_layout(&l, Page::Settings, 1.0, 1.0), None);
    }

    #[test]
    fn mic_menu_choice_maps_default_device_and_cancel() {
        let devices = vec![
            AudioInputDeviceInfo { id: "a".into(), name: "Mic A".into() },
            AudioInputDeviceInfo { id: "b".into(), name: "Mic B".into() },
        ];
        assert_eq!(mic_menu_choice(0, &devices), None);
        assert_eq!(mic_menu_choice(1, &devices), Some(None));
        assert_eq!(mic_menu_choice(2, &devices), Some(Some("a".into())));
        assert_eq!(mic_menu_choice(3, &devices), Some(Some("b".into())));
        assert_eq!(mic_menu_choice(4, &devices), None);
    }
}
