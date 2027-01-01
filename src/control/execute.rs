//! Executes a parsed [`ControlCommand`] with plain OS input events.
//! Windows: `SendInput` + `ShellExecuteW`. macOS: `CGEvent` + `open -a`.
//! Other platforms return an error (the app itself is Windows/macOS only).

use super::parse::ControlCommand;

/// A key in a chord, platform-mapped by each backend.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))] // Down/Up/Left: macOS scroll
enum Key {
    Primary, // Ctrl on Windows, Cmd on macOS
    Alt,     // Alt / Option
    Shift,
    Meta, // Win key / (macOS: Cmd, already Primary)
    Char(char),
    Enter,
    Escape,
    Tab,
    Backspace,
    PageDown,
    PageUp,
    F4,
    VolumeUp,
    VolumeDown,
    Mute,
    Down,
    Up,
    Left,
    Right,
    Home,
    End,
    F5,
    MediaPlayPause,
    MediaNext,
    MediaPrev,
    MediaStop,
}

/// The chord for commands that are pure keyboard shortcuts. `None` for
/// commands needing the mouse wheel, window APIs, or app launching.
fn chord(command: &ControlCommand) -> Option<&'static [Key]> {
    use Key::*;
    Some(match command {
        ControlCommand::Copy => &[Primary, Char('c')],
        ControlCommand::Paste => &[Primary, Char('v')],
        ControlCommand::Cut => &[Primary, Char('x')],
        ControlCommand::SelectAll => &[Primary, Char('a')],
        ControlCommand::Undo => &[Primary, Char('z')],
        ControlCommand::Redo => &[Primary, Shift, Char('z')],
        ControlCommand::Save => &[Primary, Char('s')],
        ControlCommand::Find => &[Primary, Char('f')],
        ControlCommand::DeleteWord => &[Primary, Backspace],
        // Approximate sentence delete: select to line start, then delete.
        // Exact sentence boundaries need app cooperation we don't have.
        ControlCommand::Enter => &[Enter],
        ControlCommand::Escape => &[Escape],
        ControlCommand::Tab => &[Tab],
        ControlCommand::PageDown => &[PageDown],
        ControlCommand::PageUp => &[PageUp],
        ControlCommand::CloseWindow => &[Alt, F4],
        ControlCommand::NextWindow => &[Alt, Tab],
        ControlCommand::ShowDesktop => &[Meta, Char('d')],
        ControlCommand::VolumeUp => &[VolumeUp],
        ControlCommand::VolumeDown => &[VolumeDown],
        ControlCommand::Mute => &[Mute],
        ControlCommand::Back => &[Alt, Left],
        ControlCommand::Forward => &[Alt, Right],
        ControlCommand::Refresh => &[Primary, Char('r')],
        ControlCommand::NewTab => &[Primary, Char('t')],
        ControlCommand::CloseTab => &[Primary, Char('w')],
        ControlCommand::NextTab => &[Primary, Tab],
        ControlCommand::PrevTab => &[Primary, Shift, Tab],
        ControlCommand::ReopenTab => &[Primary, Shift, Char('t')],
        ControlCommand::ScrollTop => &[Primary, Home],
        ControlCommand::ScrollBottom => &[Primary, End],
        
        ControlCommand::MediaNext => &[MediaNext],
        ControlCommand::MediaPrev => &[MediaPrev],
        ControlCommand::MediaStop => &[MediaStop],
        ControlCommand::Screenshot => &[Meta, Shift, Char('s')],
        ControlCommand::ZoomIn => &[Primary, Char('+')],
        ControlCommand::ZoomOut => &[Primary, Char('-')],
        ControlCommand::ZoomReset => &[Primary, Char('0')],
        ControlCommand::LockScreen => &[Meta, Char('l')],
        ControlCommand::TaskView => &[Meta, Tab],
        ControlCommand::SnapLeft => &[Meta, Left],
        ControlCommand::SnapRight => &[Meta, Right],
        ControlCommand::NextDesktop => &[Meta, Primary, Right],
        ControlCommand::PrevDesktop => &[Meta, Primary, Left],
        _ => return None,
    })
}

/// Canonical app name -> (Windows launch target, macOS app name).
fn app_target(canonical: &str) -> (String, String) {
    let (win, mac) = match canonical {
        "browser" => ("https://", "Safari"),
        "chrome" => ("chrome", "Google Chrome"),
        "firefox" => ("firefox", "Firefox"),
        "edge" => ("msedge", "Microsoft Edge"),
        "calculator" => ("calc", "Calculator"),
        "notepad" => ("notepad", "TextEdit"),
        "explorer" => ("explorer", "Finder"),
        "settings" => ("ms-settings:", "System Settings"),
        "telegram" => ("telegram", "Telegram"),
        "whatsapp" => ("whatsapp", "WhatsApp"),
        "vscode" => ("code", "Visual Studio Code"),
        "word" => ("winword", "Microsoft Word"),
        "excel" => ("excel", "Microsoft Excel"),
        "powerpoint" => ("powerpnt", "Microsoft PowerPoint"),
        "paint" => ("mspaint", "Preview"),
        "terminal" => ("wt", "Terminal"),
        "spotify" => ("spotify", "Spotify"),
        "mediaplayer" => ("wmplayer", "Music"),
        "taskmanager" => ("taskmgr", "Activity Monitor"),
        "localsend" => ("localsend", "LocalSend"),
        "visualstudio" => ("devenv", "Visual Studio"),
        "teams" => ("ms-teams:", "Microsoft Teams"),
        "googledrive" => ("GoogleDriveFS", "Google Drive"),
        "androidstudio" => ("studio64", "Android Studio"),
        "obs" => ("obs64", "OBS"),
        "vlc" => ("vlc", "VLC"),
        "winrar" => ("winrar", "WinRAR"),
        "7zip" => ("7zFM", "7-Zip"),
        "discord" => ("discord", "Discord"),
        "slack" => ("slack", "Slack"),
        "zoom" => ("zoom", "zoom.us"),
        "notion" => ("notion", "Notion"),
        "figma" => ("figma", "Figma"),
        "photoshop" => ("photoshop", "Adobe Photoshop"),
        "illustrator" => ("illustrator", "Adobe Illustrator"),
        "premiere" => ("premiere", "Adobe Premiere Pro"),
        "aftereffects" => ("afterfx", "Adobe After Effects"),
        "blender" => ("blender", "Blender"),
        "steam" => ("steam", "Steam"),
        "signal" => ("signal", "Signal"),
        "skype" => ("skype", "Skype"),
        "outlook" => ("outlook", "Microsoft Outlook"),
        "onenote" => ("onenote", "Microsoft OneNote"),
        "powertoys" => ("powertoys", "PowerToys"),
        "controlpanel" => ("control", "System Settings"),
        "snippingtool" => ("snippingtool", "Screenshot"),
        other => (other, other),
    };
    (win.to_string(), mac.to_string())
}

fn percent_encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Numbered actionable controls in the foreground window (Windows UIA).
/// Also snapshots them so «شماره N رو بزن» clicks the same element.
pub fn list_controls() -> Result<Vec<String>, String> {
    imp::show_controls()
}

/// Custom command action from config: "open:<app>" or a key chord like
/// "ctrl+shift+s" / "alt+tab" / "win+d".
fn run_custom(
    action: &str,
    send_chord: fn(&[Key]) -> Result<(), String>,
    open_app: fn(&str) -> Result<(), String>,
) -> Result<(), String> {
    if let Some(app) = action.strip_prefix("open:") {
        return open_app(app.trim());
    }
    let mut keys = Vec::new();
    for part in action.split('+') {
        keys.push(match part.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "cmd" | "primary" => Key::Primary,
            "alt" | "option" => Key::Alt,
            "shift" => Key::Shift,
            "win" | "meta" | "super" => Key::Meta,
            "enter" => Key::Enter,
            "esc" | "escape" => Key::Escape,
            "tab" => Key::Tab,
            "space" => Key::Char(' '),
            other if other.chars().count() == 1 => Key::Char(other.chars().next().unwrap()),
            other => return Err(format!("Unknown custom key: {other}")),
        });
    }
    if keys.is_empty() {
        return Err("Empty custom command".into());
    }
    send_chord(&keys)
}

pub fn execute(command: &ControlCommand) -> Result<(), String> {
    execute_with_options(command, true)
}

/// `ui_automation` off: named controls refuse, scroll/page use plain
/// wheel/key fallbacks instead of UI Automation.
pub fn execute_with_options(command: &ControlCommand, ui_automation: bool) -> Result<(), String> {
    match command {
        ControlCommand::OpenApp(app) => imp::open_app(app),
        ControlCommand::ClickControl(name) => {
            if ui_automation {
                imp::click_control(name)
            } else {
                Err("UI Automation is off in Settings".into())
            }
        }
        ControlCommand::ScrollDown => imp::scroll(-3, ui_automation),
        ControlCommand::ScrollUp => imp::scroll(3, ui_automation),
        ControlCommand::PageDown => imp::page(true, ui_automation),
        ControlCommand::PageUp => imp::page(false, ui_automation),
        ControlCommand::ScrollLeft => imp::scroll_horizontal(-3),
        ControlCommand::ScrollRight => imp::scroll_horizontal(3),
        ControlCommand::SearchWeb(query) => imp::open_url(&format!(
            "https://www.google.com/search?q={}",
            percent_encode(query)
        )),
        ControlCommand::OpenSite(url) => imp::open_url(url),
        ControlCommand::OpenFolder(folder) => imp::open_folder(folder),
        ControlCommand::ShowControls => imp::show_controls().map(|_| ()),
        ControlCommand::ClickNumbered(n) => {
            if ui_automation {
                imp::click_numbered(*n)
            } else {
                Err("UI Automation is off in Settings".into())
            }
        }
        ControlCommand::ReplaceText { from, to } => imp::replace_text(from, to),
        ControlCommand::Correction(text) => imp::correction(text),
        ControlCommand::MediaPlay => imp::media_play(),
        ControlCommand::MediaPause => imp::media_pause(),
        ControlCommand::RightClick => imp::mouse_click(true, false),
        ControlCommand::DoubleClick => imp::mouse_click(false, true),
        ControlCommand::BrightnessUp => imp::brightness(true),
        ControlCommand::BrightnessDown => imp::brightness(false),
        ControlCommand::WifiOff => imp::wifi(false),
        ControlCommand::WifiOn => imp::wifi(true),
        ControlCommand::CloseApp(app) => imp::close_app(app),
        ControlCommand::ReadSelection => imp::read_selection(),
        ControlCommand::Custom(action) => imp::custom(action),
        ControlCommand::TranslateScreen | ControlCommand::OpenRasaSettings => {
            Err("Handled by the coordinator".into())
        }
        ControlCommand::TranslateText(_) => Err("Handled by the coordinator".into()),
        ControlCommand::ShowGuide => Err("Handled by the coordinator".into()),
        ControlCommand::RepeatLast | ControlCommand::StopListening => {
            Err("Handled by the coordinator".into())
        }
        ControlCommand::MinimizeWindow => imp::minimize(),
        ControlCommand::MaximizeWindow => imp::maximize(),
        ControlCommand::DeleteSentence => imp::delete_sentence(),
        other => match chord(other) {
            Some(keys) => imp::send_chord(keys),
            None => Err("Unsupported voice command".into()),
        },
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use std::mem::size_of;
    use std::thread;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput, VIRTUAL_KEY, VK_A, VK_BACK, VK_C, VK_CONTROL,
        VK_D, VK_DOWN, VK_ESCAPE, VK_F, VK_F4, VK_LEFT, VK_LWIN, VK_MENU, VK_NEXT, VK_PRIOR,
        VK_RETURN, VK_RWIN, VK_S, VK_SHIFT, VK_TAB, VK_UP, VK_V, VK_VOLUME_DOWN, VK_VOLUME_MUTE,
        VK_VOLUME_UP, VK_X, VK_Z,
    };
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, SW_MAXIMIZE, SW_MINIMIZE, SW_SHOWNORMAL, ShowWindow,
    };
    use windows::core::{HSTRING, PCWSTR};

    use super::{Key, app_target};

    fn vk(key: Key) -> VIRTUAL_KEY {
        match key {
            Key::Primary => VK_CONTROL,
            Key::Alt => VK_MENU,
            Key::Shift => VK_SHIFT,
            Key::Meta => VK_LWIN,
            Key::Enter => VK_RETURN,
            Key::Escape => VK_ESCAPE,
            Key::Tab => VK_TAB,
            Key::Backspace => VK_BACK,
            Key::PageDown => VK_NEXT,
            Key::PageUp => VK_PRIOR,
            Key::F4 => VK_F4,
            Key::VolumeUp => VK_VOLUME_UP,
            Key::VolumeDown => VK_VOLUME_DOWN,
            Key::Mute => VK_VOLUME_MUTE,
            Key::Down => VK_DOWN,
            Key::Up => VK_UP,
            Key::Left => VK_LEFT,
            Key::Right => VIRTUAL_KEY(0x27),
            Key::Home => VIRTUAL_KEY(0x24),
            Key::End => VIRTUAL_KEY(0x23),
            Key::F5 => VIRTUAL_KEY(0x74),
            Key::MediaPlayPause => VIRTUAL_KEY(0xB3),
            Key::MediaNext => VIRTUAL_KEY(0xB0),
            Key::MediaPrev => VIRTUAL_KEY(0xB1),
            Key::MediaStop => VIRTUAL_KEY(0xB2),
            Key::Char(c) => match c {
                'a' => VK_A,
                'c' => VK_C,
                'd' => VK_D,
                'f' => VK_F,
                'r' => VIRTUAL_KEY(0x52),
                's' => VK_S,
                't' => VIRTUAL_KEY(0x54),
                'w' => VIRTUAL_KEY(0x57),
                'v' => VK_V,
                'x' => VK_X,
                'z' => VK_Z,
                'l' => VIRTUAL_KEY(0x4C),
                '+' => VIRTUAL_KEY(0xBB),
                '-' => VIRTUAL_KEY(0xBD),
                '0' => VIRTUAL_KEY(0x30),
                _ => VK_DOWN,
            },
        }
    }

    fn key_input(key: VIRTUAL_KEY, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    wScan: unsafe { MapVirtualKeyW(u32::from(key.0), MAPVK_VK_TO_VSC) } as u16,
                    dwFlags: if up {
                        KEYEVENTF_KEYUP
                    } else {
                        Default::default()
                    },
                    ..Default::default()
                },
            },
        }
    }

    fn send(inputs: &[INPUT]) -> Result<(), String> {
        let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) } as usize;
        if sent == inputs.len() {
            Ok(())
        } else {
            Err("Windows rejected the voice command".into())
        }
    }

    fn wait_for_modifiers() {
        // The dictation hotkey (e.g. Right Ctrl) may still be held; a chord
        // sent on top of it would gain a stray modifier.
        let deadline = Instant::now() + Duration::from_millis(750);
        while [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN]
            .iter()
            .any(|k| unsafe { GetAsyncKeyState(i32::from(k.0)) } < 0)
            && Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(8));
        }
    }

    pub fn send_chord(keys: &[Key]) -> Result<(), String> {
        wait_for_modifiers();
        let mut inputs: Vec<INPUT> = keys.iter().map(|k| key_input(vk(*k), false)).collect();
        inputs.extend(keys.iter().rev().map(|k| key_input(vk(*k), true)));
        send(&inputs)
    }

    /// Separate play/pause (not a toggle): ask the Windows media
    /// session (GSMTC) to play or pause; only fall back to the toggle
    /// media key when no session reports its state.
    fn media_set(play: bool) -> Result<(), String> {
        use windows::Media::Control::{
            GlobalSystemMediaTransportControlsSessionManager as Manager,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
        };
        let session = Manager::RequestAsync()
            .and_then(|op| op.get())
            .and_then(|m| m.GetCurrentSession());
        if let Ok(session) = session {
            let status = session
                .GetPlaybackInfo()
                .and_then(|i| i.PlaybackStatus())
                .unwrap_or(Status::Closed);
            if play && status == Status::Playing {
                return Ok(());
            }
            if !play && status != Status::Playing {
                return Ok(());
            }
            let done = if play {
                session.TryPlayAsync().and_then(|op| op.get())
            } else {
                session.TryPauseAsync().and_then(|op| op.get())
            };
            if done.unwrap_or(false) {
                return Ok(());
            }
        }
        send_chord(&[Key::MediaPlayPause])
    }
    pub fn media_play() -> Result<(), String> {
        media_set(true)
    }
    pub fn media_pause() -> Result<(), String> {
        media_set(false)
    }

    pub fn scroll(notches: i32, ui_automation: bool) -> Result<(), String> {
        if !ui_automation {
            return crate::control::uia::wheel_at_window_center(notches);
        }
        // Stage 1: real ScrollPattern via UI Automation, verified by the
        // scroll percent actually moving; wheel at window center only as
        // the fallback (cursor position no longer decides the target).
        if crate::control::uia::scroll_uia(notches, false) {
            return Ok(());
        }
        crate::control::uia::wheel_at_window_center(notches)
    }

    pub fn page(down: bool, ui_automation: bool) -> Result<(), String> {
        if !ui_automation {
            return send_chord(&[if down { Key::PageDown } else { Key::PageUp }]);
        }
        let notches = if down { -1 } else { 1 };
        if crate::control::uia::scroll_uia(notches, true) {
            return Ok(());
        }
        send_chord(&[if down { Key::PageDown } else { Key::PageUp }])
    }

    pub fn click_control(name: &str) -> Result<(), String> {
        crate::control::uia::click_control(name)
    }

    pub fn scroll_horizontal(notches: i32) -> Result<(), String> {
        crate::control::uia::wheel_horizontal(notches)
    }

    pub fn open_url(url: &str) -> Result<(), String> {
        let file = HSTRING::from(url);
        let result = unsafe {
            ShellExecuteW(
                None,
                PCWSTR::null(),
                PCWSTR(file.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if result.0 as isize > 32 {
            Ok(())
        } else {
            Err(format!("Could not open {url}"))
        }
    }

    pub fn open_folder(folder: &str) -> Result<(), String> {
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        let path = if folder.is_empty() {
            home
        } else {
            format!("{home}\\{folder}")
        };
        open_url(&path)
    }

    pub fn show_controls() -> Result<Vec<String>, String> {
        crate::control::uia::list_controls()
    }

    pub fn click_numbered(n: u32) -> Result<(), String> {
        crate::control::uia::click_numbered(n)
    }

    pub fn replace_text(from: &str, to: &str) -> Result<(), String> {
        // Select all + copy, replace in the clipboard text, paste back.
        send_chord(&[Key::Primary, Key::Char('a')])?;
        send_chord(&[Key::Primary, Key::Char('c')])?;
        thread::sleep(Duration::from_millis(150));
        let text = crate::clipboard::paste::read_text_from_clipboard()?;
        if !text.contains(from) {
            return Err(format!("«{from}» پیدا نشد"));
        }
        crate::clipboard::paste::copy_text_to_clipboard(&text.replace(from, to))?;
        send_chord(&[Key::Primary, Key::Char('v')])
    }

    pub fn correction(text: &str) -> Result<(), String> {
        // Undo the last dictation paste, then paste the corrected text.
        send_chord(&[Key::Primary, Key::Char('z')])?;
        thread::sleep(Duration::from_millis(120));
        crate::clipboard::paste::copy_text_to_clipboard(text)?;
        send_chord(&[Key::Primary, Key::Char('v')])
    }

    pub fn delete_sentence() -> Result<(), String> {
        // Shift+Home selects back to the line start in most editors.
        wait_for_modifiers();
        let home = VIRTUAL_KEY(0x24); // VK_HOME
        send(&[
            key_input(VK_SHIFT, false),
            key_input(home, false),
            key_input(home, true),
            key_input(VK_SHIFT, true),
            key_input(VK_BACK, false),
            key_input(VK_BACK, true),
        ])
    }

    fn foreground() -> Result<HWND, String> {
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.is_invalid() {
            Err("No active window".into())
        } else {
            Ok(hwnd)
        }
    }

    pub fn minimize() -> Result<(), String> {
        let _ = unsafe { ShowWindow(foreground()?, SW_MINIMIZE) };
        Ok(())
    }

    pub fn maximize() -> Result<(), String> {
        let hwnd = foreground()?;
        let _ = unsafe { ShowWindow(hwnd, SW_MAXIMIZE) };
        let _ = SW_SHOWNORMAL;
        Ok(())
    }

    fn find_start_menu_shortcut(name: &str) -> Option<std::path::PathBuf> {
        // Installed apps (LocalSend etc.) often have no App Paths entry, so
        // ShellExecute("localsend") fails; their Start Menu .lnk works.
        let want: String = name
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
            .to_lowercase();
        let mut roots = Vec::new();
        if let Ok(appdata) = std::env::var("APPDATA") {
            roots.push(
                std::path::PathBuf::from(appdata).join("Microsoft\\Windows\\Start Menu\\Programs"),
            );
        }
        if let Ok(program_data) = std::env::var("ProgramData") {
            roots.push(
                std::path::PathBuf::from(program_data)
                    .join("Microsoft\\Windows\\Start Menu\\Programs"),
            );
        }
        fn walk(dir: &std::path::Path, want: &str, depth: usize) -> Option<std::path::PathBuf> {
            if depth > 4 {
                return None;
            }
            for entry in std::fs::read_dir(dir).ok()?.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if let Some(found) = walk(&path, want, depth + 1) {
                        return Some(found);
                    }
                } else if path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
                {
                    let stem: String = path
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .chars()
                        .filter(|c| c.is_alphanumeric())
                        .collect::<String>()
                        .to_lowercase();
                    if stem == want || stem.contains(want) {
                        return Some(path);
                    }
                }
            }
            None
        }
        roots.iter().find_map(|r| walk(r, &want, 0))
    }

    pub fn mouse_click(right: bool, double: bool) -> Result<(), String> {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_RIGHTDOWN,
            MOUSEEVENTF_RIGHTUP, MOUSEINPUT,
        };
        let (down, up) = if right {
            (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)
        } else {
            (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP)
        };
        let mk = |flags| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } },
        };
        let clicks = if double { 2 } else { 1 };
        for _ in 0..clicks {
            send(&[mk(down), mk(up)])?;
            thread::sleep(Duration::from_millis(60));
        }
        Ok(())
    }

    fn powershell(script: &str) -> Result<(), String> {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("PowerShell failed: {e}"))
    }

    pub fn brightness(up: bool) -> Result<(), String> {
        let delta = if up { 10 } else { -10 };
        powershell(&format!(
            "$m=Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods; $c=(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness).CurrentBrightness; $m.WmiSetBrightness(1,[Math]::Max(0,[Math]::Min(100,$c+({delta}))))"
        ))
    }

    pub fn wifi(on: bool) -> Result<(), String> {
        // Disconnect/connect the current WLAN profile; no admin needed.
        if on {
            powershell("netsh wlan connect name=(netsh wlan show profiles | Select-String 'All User Profile' | Select-Object -First 1 | ForEach-Object { ($_ -split ':')[1].Trim() })")
        } else {
            powershell("netsh wlan disconnect")
        }
    }

    pub fn close_app(canonical: &str) -> Result<(), String> {
        let (target, _) = app_target(canonical);
        if target.contains("://") || target.contains(':') {
            return Err("Cannot close that app by name".into());
        }
        let exe = if target.ends_with(".exe") { target } else { format!("{target}.exe") };
        powershell(&format!("taskkill /IM '{exe}'"))
    }

    pub fn read_selection() -> Result<(), String> {
        send_chord(&[Key::Primary, Key::Char('c')])?;
        thread::sleep(Duration::from_millis(150));
        let text = crate::clipboard::paste::read_text_from_clipboard()?;
        if text.trim().is_empty() {
            return Err("متنی انتخاب نشده".into());
        }
        crate::clipboard::paste::copy_text_to_clipboard(&text)?;
        powershell("Add-Type -AssemblyName System.Speech; $s=New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.Speak((Get-Clipboard -Raw))")
    }

    pub fn custom(action: &str) -> Result<(), String> {
        super::run_custom(action, send_chord, open_app)
    }

    pub fn open_app(canonical: &str) -> Result<(), String> {
        let (target, _) = app_target(canonical);
        let target = find_start_menu_shortcut(canonical)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or(target);
        let file = HSTRING::from(target.as_str());
        let result = unsafe {
            ShellExecuteW(
                None,
                PCWSTR::null(),
                PCWSTR(file.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if result.0 as isize > 32 {
            Ok(())
        } else {
            Err(format!("Could not open {canonical}"))
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::process::Command;
    use std::thread;
    use std::time::Duration;

    use objc2_core_graphics::{
        CGEvent, CGEventField, CGEventFlags, CGEventSource, CGEventSourceStateID,
        CGEventTapLocation,
    };

    use super::{Key, app_target};
    use crate::hotkey::macos_tap::{DICTOR_INJECTED_TAG, is_accessibility_trusted};

    const KVK_COMMAND: u16 = 0x37;
    const KVK_OPTION: u16 = 0x3A;
    const KVK_SHIFT: u16 = 0x38;

    fn keycode(key: Key) -> u16 {
        match key {
            Key::Primary | Key::Meta => KVK_COMMAND,
            Key::Alt => KVK_OPTION,
            Key::Shift => KVK_SHIFT,
            Key::Enter => 0x24,
            Key::Escape => 0x35,
            Key::Tab => 0x30,
            Key::Backspace => 0x33,
            Key::PageDown => 0x79,
            Key::PageUp => 0x74,
            Key::F4 => 0x76,
            // Volume keys are not plain keycodes; F-key fallbacks are wrong,
            // so map to the media-key codes used by CGEvent on macOS.
            Key::VolumeUp => 0x48,
            Key::VolumeDown => 0x49,
            Key::Mute => 0x4A,
            Key::Down => 0x7D,
            Key::Up => 0x7E,
            Key::Left => 0x7B,
            Key::Right => 0x7C,
            Key::Home => 0x73,
            Key::End => 0x77,
            Key::F5 => 0x60,
            Key::MediaPlayPause => 0x34,
            Key::MediaNext => 0x42,
            Key::MediaPrev => 0x4F,
            Key::MediaStop => 0x4C,
            Key::Char(c) => match c {
                'a' => 0x00,
                'c' => 0x08,
                'd' => 0x02,
                'f' => 0x03,
                'r' => 0x0F,
                's' => 0x01,
                't' => 0x11,
                'w' => 0x0D,
                'v' => 0x09,
                'x' => 0x07,
                'z' => 0x06,
                'm' => 0x2E,
                'l' => 0x25,
                '+' => 0x18,
                '-' => 0x1B,
                '0' => 0x1D,
                _ => 0x7D,
            },
        }
    }

    fn flags_for(keys: &[Key]) -> CGEventFlags {
        let mut flags = CGEventFlags::empty();
        for key in keys {
            match key {
                Key::Primary | Key::Meta => flags |= CGEventFlags::MaskCommand,
                Key::Alt => flags |= CGEventFlags::MaskAlternate,
                Key::Shift => flags |= CGEventFlags::MaskShift,
                _ => {}
            }
        }
        flags
    }

    pub fn send_chord(keys: &[Key]) -> Result<(), String> {
        if !is_accessibility_trusted() {
            return Err("No Accessibility permission".into());
        }
        let source = CGEventSource::new(CGEventSourceStateID::Private)
            .or_else(|| CGEventSource::new(CGEventSourceStateID::HIDSystemState));
        let flags = flags_for(keys);
        let mut events = Vec::new();
        for key in keys {
            events.push((keycode(*key), true));
        }
        for key in keys.iter().rev() {
            events.push((keycode(*key), false));
        }
        for (code, down) in events {
            let event = CGEvent::new_keyboard_event(source.as_deref(), code, down)
                .ok_or("Could not create keyboard event")?;
            CGEvent::set_flags(
                Some(&event),
                if down { flags } else { CGEventFlags::empty() },
            );
            CGEvent::set_integer_value_field(
                Some(&event),
                CGEventField::EventSourceUserData,
                DICTOR_INJECTED_TAG,
            );
            CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
            thread::sleep(Duration::from_millis(4));
        }
        Ok(())
    }

    pub fn media_play() -> Result<(), String> {
        send_chord(&[Key::MediaPlayPause])
    }
    pub fn media_pause() -> Result<(), String> {
        send_chord(&[Key::MediaPlayPause])
    }
    pub fn scroll(notches: i32, _ui_automation: bool) -> Result<(), String> {
        // Arrow keys: works in browsers/editors without scroll-wheel APIs.
        let key = if notches < 0 { Key::Down } else { Key::Up };
        for _ in 0..notches.unsigned_abs() * 3 {
            send_chord(&[key])?;
        }
        Ok(())
    }

    pub fn page(down: bool, _ui_automation: bool) -> Result<(), String> {
        send_chord(&[if down { Key::PageDown } else { Key::PageUp }])
    }

    pub fn click_control(_name: &str) -> Result<(), String> {
        // Named controls use Windows UI Automation (stage 1); macOS
        // Accessibility (AXUIElement) is a later stage.
        Err("Named controls need Windows for now".into())
    }

    pub fn scroll_horizontal(notches: i32) -> Result<(), String> {
        let key = if notches < 0 { Key::Left } else { Key::Right };
        for _ in 0..notches.unsigned_abs() * 3 {
            send_chord(&[key])?;
        }
        Ok(())
    }

    pub fn open_url(url: &str) -> Result<(), String> {
        let status = Command::new("open")
            .arg(url)
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("Could not open {url}"))
        }
    }

    pub fn open_folder(folder: &str) -> Result<(), String> {
        let home = std::env::var("HOME").unwrap_or_default();
        let path = if folder.is_empty() {
            home
        } else {
            format!("{home}/{folder}")
        };
        open_url(&path)
    }

    pub fn show_controls() -> Result<Vec<String>, String> {
        Err("Numbered controls need Windows for now".into())
    }

    pub fn click_numbered(_n: u32) -> Result<(), String> {
        Err("Numbered controls need Windows for now".into())
    }

    pub fn replace_text(from: &str, to: &str) -> Result<(), String> {
        send_chord(&[Key::Primary, Key::Char('a')])?;
        send_chord(&[Key::Primary, Key::Char('c')])?;
        thread::sleep(Duration::from_millis(150));
        let text = crate::clipboard::paste::read_text_from_clipboard()?;
        if !text.contains(from) {
            return Err(format!("«{from}» پیدا نشد"));
        }
        crate::clipboard::paste::copy_text_to_clipboard(&text.replace(from, to))?;
        send_chord(&[Key::Primary, Key::Char('v')])
    }

    pub fn correction(text: &str) -> Result<(), String> {
        send_chord(&[Key::Primary, Key::Char('z')])?;
        thread::sleep(Duration::from_millis(120));
        crate::clipboard::paste::copy_text_to_clipboard(text)?;
        send_chord(&[Key::Primary, Key::Char('v')])
    }

    pub fn delete_sentence() -> Result<(), String> {
        // Cmd+Shift+Left selects to line start, then Backspace.
        send_chord(&[Key::Primary, Key::Shift, Key::Left])?;
        send_chord(&[Key::Backspace])
    }

    pub fn mouse_click(_right: bool, _double: bool) -> Result<(), String> {
        Err("Mouse click commands need Windows for now".into())
    }
    pub fn brightness(_up: bool) -> Result<(), String> {
        Err("Brightness command needs Windows for now".into())
    }
    pub fn wifi(on: bool) -> Result<(), String> {
        let state = if on { "on" } else { "off" };
        Command::new("networksetup")
            .args(["-setairportpower", "en0", state])
            .status()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    pub fn close_app(canonical: &str) -> Result<(), String> {
        let (_, mac_name) = app_target(canonical);
        Command::new("osascript")
            .args(["-e", &format!("quit app \"{mac_name}\"")])
            .status()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    pub fn read_selection() -> Result<(), String> {
        send_chord(&[Key::Primary, Key::Char('c')])?;
        thread::sleep(Duration::from_millis(150));
        let text = crate::clipboard::paste::read_text_from_clipboard()?;
        if text.trim().is_empty() {
            return Err("متنی انتخاب نشده".into());
        }
        Command::new("say").arg(&text).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    pub fn custom(action: &str) -> Result<(), String> {
        super::run_custom(action, send_chord, open_app)
    }

    pub fn minimize() -> Result<(), String> {
        send_chord(&[Key::Primary, Key::Char('m')])
    }

    pub fn maximize() -> Result<(), String> {
        // Full-screen toggle: Ctrl+Cmd+F.
        if !is_accessibility_trusted() {
            return Err("No Accessibility permission".into());
        }
        let source = CGEventSource::new(CGEventSourceStateID::Private)
            .or_else(|| CGEventSource::new(CGEventSourceStateID::HIDSystemState));
        for (code, down) in [
            (0x3B, true),
            (KVK_COMMAND, true),
            (0x03, true),
            (0x03, false),
            (KVK_COMMAND, false),
            (0x3B, false),
        ] {
            let event = CGEvent::new_keyboard_event(source.as_deref(), code, down)
                .ok_or("Could not create keyboard event")?;
            CGEvent::set_flags(
                Some(&event),
                CGEventFlags::MaskCommand | CGEventFlags::MaskControl,
            );
            CGEvent::set_integer_value_field(
                Some(&event),
                CGEventField::EventSourceUserData,
                DICTOR_INJECTED_TAG,
            );
            CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
            thread::sleep(Duration::from_millis(4));
        }
        Ok(())
    }

    pub fn open_app(canonical: &str) -> Result<(), String> {
        let (_, mac_name) = app_target(canonical);
        let status = Command::new("open")
            .args(["-a", &mac_name])
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("Could not open {canonical}"))
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod imp {
    use super::Key;

    pub fn send_chord(_keys: &[Key]) -> Result<(), String> {
        Err("Voice control needs Windows or macOS".into())
    }
    pub fn media_play() -> Result<(), String> {
        Err("Voice control needs Windows or macOS".into())
    }
    pub fn media_pause() -> Result<(), String> {
        Err("Voice control needs Windows or macOS".into())
    }
    pub fn scroll(_notches: i32, _ui_automation: bool) -> Result<(), String> {
        Err("Voice control needs Windows or macOS".into())
    }
    pub fn page(_down: bool, _ui_automation: bool) -> Result<(), String> {
        Err("Voice control needs Windows or macOS".into())
    }
    pub fn click_control(_name: &str) -> Result<(), String> {
        Err("Voice control needs Windows or macOS".into())
    }
    pub fn delete_sentence() -> Result<(), String> {
        Err("Voice control needs Windows or macOS".into())
    }
    pub fn minimize() -> Result<(), String> {
        Err("Voice control needs Windows or macOS".into())
    }
    pub fn maximize() -> Result<(), String> {
        Err("Voice control needs Windows or macOS".into())
    }
    pub fn open_app(_canonical: &str) -> Result<(), String> {
        Err("Voice control needs Windows or macOS".into())
    }
    pub fn mouse_click(_r: bool, _d: bool) -> Result<(), String> { Err("Voice control needs Windows or macOS".into()) }
    pub fn brightness(_u: bool) -> Result<(), String> { Err("Voice control needs Windows or macOS".into()) }
    pub fn wifi(_o: bool) -> Result<(), String> { Err("Voice control needs Windows or macOS".into()) }
    pub fn close_app(_a: &str) -> Result<(), String> { Err("Voice control needs Windows or macOS".into()) }
    pub fn read_selection() -> Result<(), String> { Err("Voice control needs Windows or macOS".into()) }
    pub fn custom(_a: &str) -> Result<(), String> { Err("Voice control needs Windows or macOS".into()) }
    pub fn scroll_horizontal(_notches: i32) -> Result<(), String> {
        Err("Voice control needs Windows or macOS".into())
    }
    pub fn open_url(_url: &str) -> Result<(), String> {
        Err("Voice control needs Windows or macOS".into())
    }
    pub fn open_folder(_folder: &str) -> Result<(), String> {
        Err("Voice control needs Windows or macOS".into())
    }
    pub fn show_controls() -> Result<Vec<String>, String> {
        Err("Voice control needs Windows or macOS".into())
    }
    pub fn click_numbered(_n: u32) -> Result<(), String> {
        Err("Voice control needs Windows or macOS".into())
    }
    pub fn replace_text(_from: &str, _to: &str) -> Result<(), String> {
        Err("Voice control needs Windows or macOS".into())
    }
    pub fn correction(_text: &str) -> Result<(), String> {
        Err("Voice control needs Windows or macOS".into())
    }
}
