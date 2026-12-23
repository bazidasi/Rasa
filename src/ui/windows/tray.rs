use crate::clipboard::paste::copy_text_to_clipboard;
use crate::storage::history::HistoryItem;
use super::WM_APP_TRAY_CALLBACK;
use crate::storage::logger::{LogLevel, log_event};
use crate::ui::icon::{IconState, create_status_icon, create_status_icon_with_badge};
use crate::update::UpdateStatus;
use windows::Win32::Foundation::{GetLastError, HWND, POINT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_GUID, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CopyIcon, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, HICON, HMENU,
    IsWindow, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, PostMessageW,
    SetForegroundWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TrackPopupMenu, WM_NULL,
};
use windows::core::{GUID, PCWSTR};

/// Stable tray identity (brief fix order §5): Win11 prefers NIF_GUID lookups.
const TRAY_GUID: GUID = GUID::from_u128(0x8f3a_2c4d_6e1b_4a9f_b3c7_5d2e_8a4f_1b6c);
const TRAY_UID: u32 = 1;
const NIM_ADD_ATTEMPTS: u32 = 4;

pub const CMD_OPEN_SETTINGS: usize = 1001;
pub const CMD_TOGGLE_PAUSE: usize = 1002;
pub const CMD_EXIT: usize = 1003;
const CMD_OPEN_RECORDINGS: usize = 1004;
const CMD_RECOVER_RECORDING: usize = 1005;
const CMD_IMPORT_AUDIO: usize = 1006;
const CMD_TRIGGER_UPDATE: usize = 1007;
const CMD_SHOW_PILL_TEST: usize = 1008;
const CMD_ABOUT: usize = 1009;
pub const CMD_HISTORY_BASE: usize = 2000;

pub enum TrayAction {
    OpenSettings,
    TogglePause,
    CopyHistory(usize),
    OpenRecordings,
    RecoverRecording,
    ImportAudio,
    TriggerUpdate,
    ShowPillTest,
    About,
    Exit,
}

pub struct TrayController {
    hwnd: HWND,
    icon_idle: HICON,
    icon_idle_update: HICON,
    icon_listening: HICON,
    icon_paused: HICON,
    current_state: IconState,
    update_status: UpdateStatus,
    notified_tag: Option<String>,
    installed: bool,
}

fn copy_wide_slice(dst: &mut [u16], text: &str) {
    dst.fill(0);
    for (i, unit) in text
        .encode_utf16()
        .take(dst.len().saturating_sub(1))
        .enumerate()
    {
        dst[i] = unit;
    }
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn truncate_preview(s: &str, max_chars: usize) -> String {
    let clean = s.replace(['\r', '\n'], " ");
    let mut chars = clean.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}...")
    } else {
        collected
    }
}

impl TrayController {
    pub fn install(hwnd: HWND) -> Result<Self, String> {
        let icon_idle = unsafe {
            GetModuleHandleW(None)
                .and_then(|instance| CopyIcon(crate::ui::icon::app_icon(instance.into())))
        }
        .ok()
        .map_or_else(|| create_status_icon(IconState::Idle), Ok)?;
        let icon_idle_update = create_status_icon_with_badge(IconState::Idle, true)?;
        let icon_listening = create_status_icon(IconState::Listening)?;
        let icon_paused = create_status_icon(IconState::Paused)?;

        let is_window = unsafe { IsWindow(Some(hwnd)).as_bool() };
        log_event(
            LogLevel::Info,
            "tray",
            format!(
                "install start hwnd={:p} is_window={is_window} icon_idle={:p} icon_update={:p} icon_listening={:p} icon_paused={:p}",
                hwnd.0,
                icon_idle.0,
                icon_idle_update.0,
                icon_listening.0,
                icon_paused.0
            ),
        );

        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_GUID,
            uCallbackMessage: WM_APP_TRAY_CALLBACK,
            hIcon: icon_idle,
            guidItem: TRAY_GUID,
            ..Default::default()
        };
        copy_wide_slice(&mut nid.szTip, "Rasa — Ready to dictate");

        // Clear any stale entry for this identity first (e.g. a crashed
        // previous instance or the old dictor.exe tray-resident), then retry
        // NIM_ADD: Explorer transiently rejects adds right after boot/shell
        // restart. Every attempt is logged with GetLastError.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
        let mut last_error = 0u32;
        let mut added = false;
        for attempt in 1..=NIM_ADD_ATTEMPTS {
            let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &nid).as_bool() };
            last_error = unsafe { GetLastError().0 };
            log_event(
                if ok {
                    LogLevel::Info
                } else {
                    LogLevel::Warn
                },
                "tray",
                format!("NIM_ADD attempt {attempt}/{NIM_ADD_ATTEMPTS} ok={ok} last_error={last_error}"),
            );
            if ok {
                added = true;
                break;
            }
            if attempt < NIM_ADD_ATTEMPTS {
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        }
        if !added {
            log_event(
                LogLevel::Error,
                "tray",
                format!(
                    "NIM_ADD failed after {NIM_ADD_ATTEMPTS} attempts (last_error={last_error}, is_window={is_window})"
                ),
            );
            unsafe {
                let _ = DestroyIcon(icon_idle);
                let _ = DestroyIcon(icon_idle_update);
                let _ = DestroyIcon(icon_listening);
                let _ = DestroyIcon(icon_paused);
            }
            return Err(format!(
                "Could not add tray icon (error {last_error})"
            ));
        }

        Ok(Self {
            hwnd,
            icon_idle,
            icon_idle_update,
            icon_listening,
            icon_paused,
            current_state: IconState::Idle,
            update_status: UpdateStatus::Idle,
            notified_tag: None,
            installed: true,
        })
    }

    /// Tray-less fallback: all operations become no-ops (`installed=false`).
    pub fn uninstalled(hwnd: HWND) -> Self {
        Self {
            hwnd,
            icon_idle: HICON::default(),
            icon_idle_update: HICON::default(),
            icon_listening: HICON::default(),
            icon_paused: HICON::default(),
            current_state: IconState::Idle,
            update_status: UpdateStatus::Idle,
            notified_tag: None,
            installed: false,
        }
    }

    pub fn set_state(&mut self, state: IconState, hotkey_label: &str) {
        if !self.installed {
            return;
        }
        self.current_state = state;
        let (hicon, tip) = match state {
            IconState::Idle => {
                if self.update_status.has_tray_badge() {
                    let tip = match self.update_status.available_target() {
                        Some(target) => format!("Rasa — Update {} available", target.tag),
                        None => "Rasa — Updating...".to_string(),
                    };
                    (self.icon_idle_update, tip)
                } else {
                    // Tooltip shows the armed hotkey + state so minimized-to-
                    // tray users can verify the hook is live (task §5).
                    (
                        self.icon_idle,
                        format!("Rasa — Hold {hotkey_label} to dictate (armed)"),
                    )
                }
            }
            IconState::Listening => (
                self.icon_listening,
                format!("Rasa — Recording... (hold {hotkey_label})"),
            ),
            IconState::Paused => (
                self.icon_paused,
                "Rasa — Hotkey paused (right-click tray to resume)".to_string(),
            ),
        };
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_UID,
            uFlags: NIF_ICON | NIF_TIP | NIF_GUID,
            hIcon: hicon,
            guidItem: TRAY_GUID,
            ..Default::default()
        };
        copy_wide_slice(&mut nid.szTip, &tip);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn set_update_status(&mut self, status: &UpdateStatus, hotkey_label: &str) {
        self.update_status = status.clone();
        self.set_state(self.current_state, hotkey_label);

        if !self.installed {
            return;
        }
        if let UpdateStatus::Available(target) = status
            && self.notified_tag.as_deref() != Some(target.tag.as_str())
        {
            self.notified_tag = Some(target.tag.clone());
            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: TRAY_UID,
                uFlags: NIF_INFO | NIF_GUID,
                dwInfoFlags: NIIF_INFO,
                guidItem: TRAY_GUID,
                ..Default::default()
            };
            copy_wide_slice(&mut nid.szInfoTitle, "Rasa — Update available");
            let body = format!(
                "Version {} is out. Right-click the tray icon to update in one click.",
                target.tag
            );
            copy_wide_slice(&mut nid.szInfo, &body);
            unsafe {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
            }
        }
    }

    pub fn show_context_menu(&self, paused: bool, history: &[HistoryItem]) -> Option<TrayAction> {
        unsafe {
            let menu: HMENU = CreatePopupMenu().ok()?;
            let sub_history: HMENU = CreatePopupMenu().ok()?;

            if history.is_empty() {
                let empty_w = wide_null("(Nothing yet)");
                let _ = AppendMenuW(
                    sub_history,
                    MF_STRING | MF_GRAYED,
                    0,
                    PCWSTR(empty_w.as_ptr()),
                );
            } else {
                for (idx, item) in history.iter().enumerate().take(10) {
                    let preview = truncate_preview(&item.text, 52);
                    let label_w = wide_null(&preview);
                    let _ = AppendMenuW(
                        sub_history,
                        MF_STRING,
                        CMD_HISTORY_BASE + idx,
                        PCWSTR(label_w.as_ptr()),
                    );
                }
            }

            let open_w = wide_null("Settings...");
            let import_w = wide_null("Transcribe file...");
            let hist_w = wide_null("Recent phrases (copy)");
            let recordings_w = wide_null("Open recordings folder");
            let recovery_w = wide_null("Transcribe last unfinished recording");
            let pause_w = wide_null("Pause hotkey");
            let pill_w = wide_null("Show pill test");
            let about_w = wide_null("About");
            let exit_w = wide_null("Quit");

            if let Some(update_label) = self.update_status.tray_menu_label() {
                let upd_w = wide_null(&update_label);
                let _ = AppendMenuW(menu, MF_STRING, CMD_TRIGGER_UPDATE, PCWSTR(upd_w.as_ptr()));
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            }

            let _ = AppendMenuW(menu, MF_STRING, CMD_SHOW_PILL_TEST, PCWSTR(pill_w.as_ptr()));
            let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN_SETTINGS, PCWSTR(open_w.as_ptr()));
            let _ = AppendMenuW(menu, MF_STRING, CMD_IMPORT_AUDIO, PCWSTR(import_w.as_ptr()));
            let _ = AppendMenuW(
                menu,
                MF_POPUP,
                sub_history.0 as usize,
                PCWSTR(hist_w.as_ptr()),
            );
            let pause_flag = if paused { MF_CHECKED } else { MF_UNCHECKED };
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_OPEN_RECORDINGS,
                PCWSTR(recordings_w.as_ptr()),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_RECOVER_RECORDING,
                PCWSTR(recovery_w.as_ptr()),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING | pause_flag,
                CMD_TOGGLE_PAUSE,
                PCWSTR(pause_w.as_ptr()),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, CMD_ABOUT, PCWSTR(about_w.as_ptr()));
            let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, PCWSTR(exit_w.as_ptr()));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);

            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
                pt.x,
                pt.y,
                Some(0),
                self.hwnd,
                None,
            );
            let _ = PostMessageW(
                Some(self.hwnd),
                WM_NULL,
                Default::default(),
                Default::default(),
            );
            let _ = DestroyMenu(menu);

            let chosen = cmd.0 as usize;
            match chosen {
                CMD_TRIGGER_UPDATE => Some(TrayAction::TriggerUpdate),
                CMD_SHOW_PILL_TEST => Some(TrayAction::ShowPillTest),
                CMD_ABOUT => Some(TrayAction::About),
                CMD_OPEN_SETTINGS => Some(TrayAction::OpenSettings),
                CMD_IMPORT_AUDIO => Some(TrayAction::ImportAudio),
                CMD_TOGGLE_PAUSE => Some(TrayAction::TogglePause),
                CMD_OPEN_RECORDINGS => Some(TrayAction::OpenRecordings),
                CMD_RECOVER_RECORDING => Some(TrayAction::RecoverRecording),
                CMD_EXIT => Some(TrayAction::Exit),
                id if id >= CMD_HISTORY_BASE && id < CMD_HISTORY_BASE + history.len() => {
                    let idx = id - CMD_HISTORY_BASE;
                    if let Some(item) = history.get(idx) {
                        let _ = copy_text_to_clipboard(&item.text);
                    }
                    Some(TrayAction::CopyHistory(idx))
                }
                _ => None,
            }
        }
    }
}

impl Drop for TrayController {
    fn drop(&mut self) {
        if self.installed {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: TRAY_UID,
                uFlags: NIF_GUID,
                guidItem: TRAY_GUID,
                ..Default::default()
            };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
        }
        unsafe {
            let _ = DestroyIcon(self.icon_idle);
            let _ = DestroyIcon(self.icon_idle_update);
            let _ = DestroyIcon(self.icon_listening);
            let _ = DestroyIcon(self.icon_paused);
        }
    }
}
