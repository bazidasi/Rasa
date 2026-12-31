//! Stage 1 "eyes" for voice control: Windows UI Automation.
//!
//! Instead of guessing coordinates, Rasa reads the foreground window's
//! accessibility tree (control names, roles, patterns), invokes the named
//! control («ارسال رو بزن» -> the Send button), scrolls through the real
//! ScrollPattern, and *verifies* the result. When UIA cannot act or the
//! state does not change, it falls back to a physical SendInput click /
//! wheel at the control (or window) center. Everything is local COM; no
//! screenshot, no network.

use std::mem::size_of;
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationExpandCollapsePattern,
    IUIAutomationInvokePattern, IUIAutomationLegacyIAccessiblePattern, IUIAutomationScrollPattern,
    IUIAutomationSelectionItemPattern, IUIAutomationTogglePattern, IUIAutomationTreeWalker,
    ScrollAmount_LargeDecrement, ScrollAmount_LargeIncrement, ScrollAmount_NoAmount,
    ScrollAmount_SmallDecrement, ScrollAmount_SmallIncrement, UIA_ExpandCollapsePatternId,
    UIA_InvokePatternId, UIA_LegacyIAccessiblePatternId, UIA_ScrollPatternId,
    UIA_SelectionItemPatternId, UIA_TogglePatternId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput, VK_CONTROL,
    VK_LWIN, VK_MENU, VK_RETURN, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect, SetCursorPos};

use super::parse::control_name_score;

/// COM apartment for the calling (worker) thread; uninitializes on drop
/// only when this call actually initialized it.
struct ComGuard(bool);

impl ComGuard {
    fn new() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        ComGuard(hr.is_ok())
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn automation() -> Result<IUIAutomation, String> {
    unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
        .map_err(|_| "UI Automation unavailable".to_string())
}

fn foreground() -> Result<HWND, String> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        Err("No active window".into())
    } else {
        Ok(hwnd)
    }
}

fn wait_for_modifiers() {
    let deadline = Instant::now() + Duration::from_millis(750);
    while [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN]
        .iter()
        .any(|k| unsafe { GetAsyncKeyState(i32::from(k.0)) } < 0)
        && Instant::now() < deadline
    {
        thread::sleep(Duration::from_millis(8));
    }
}

fn send_mouse(
    flags: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS,
    data: u32,
) -> Result<(), String> {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                mouseData: data,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let sent = unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
    if sent == 1 {
        Ok(())
    } else {
        Err("Windows rejected the mouse input".into())
    }
}

/// Physical click at a point — the fallback when a control exposes no
/// Invoke/Toggle/Selection pattern, or invoking changed nothing observable.
fn physical_click(x: i32, y: i32) -> Result<(), String> {
    wait_for_modifiers();
    let _ = unsafe { SetCursorPos(x, y) };
    thread::sleep(Duration::from_millis(40));
    send_mouse(MOUSEEVENTF_LEFTDOWN, 0)?;
    thread::sleep(Duration::from_millis(40));
    send_mouse(MOUSEEVENTF_LEFTUP, 0)
}

/// Wheel over the foreground window's center, so scroll lands on the app
/// the user is looking at even when the cursor sits elsewhere.
pub fn wheel_at_window_center(notches: i32) -> Result<(), String> {
    wait_for_modifiers();
    let hwnd = foreground()?;
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
        let _ = unsafe { SetCursorPos((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2) };
        thread::sleep(Duration::from_millis(40));
    }
    for _ in 0..notches.unsigned_abs() {
        send_mouse(MOUSEEVENTF_WHEEL, (notches.signum() * 120) as u32)?;
        thread::sleep(Duration::from_millis(30));
    }
    Ok(())
}

struct Candidate {
    element: IUIAutomationElement,
    name: String,
    control_type: i32,
    rect: RECT,
    actionable: bool,
    enabled: bool,
}

/// Walks the foreground window's control-view tree (bounded), collecting
/// enabled, on-screen elements with a name or automation id.
fn collect(
    automation: &IUIAutomation,
    root: &IUIAutomationElement,
    include_unnamed: bool,
) -> Vec<Candidate> {
    // Raw view: web content (browser chat UIs) hides icon buttons like
    // Send from the control view; raw view exposes the full DOM tree.
    let walker = unsafe { automation.RawViewWalker() }
        .or_else(|_| unsafe { automation.ControlViewWalker() });
    let Ok(walker) = walker else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut stack: Vec<(IUIAutomationElement, usize)> = vec![(root.clone(), 0)];
    let mut visited = 0usize;
    while let Some((element, depth)) = stack.pop() {
        visited += 1;
        if visited > 15000 {
            break;
        }
        if depth > 0 {
            let enabled = unsafe { element.CurrentIsEnabled() }
                .map(|b| b.as_bool())
                .unwrap_or(false);
            let offscreen = unsafe { element.CurrentIsOffscreen() }
                .map(|b| b.as_bool())
                .unwrap_or(true);
            let name = unsafe { element.CurrentName() }
                .map(|b| b.to_string())
                .unwrap_or_default();
            let automation_id = unsafe { element.CurrentAutomationId() }
                .map(|b| b.to_string())
                .unwrap_or_default();
            // Disabled controls stay candidates: a chat Send button is
            // disabled until text lands, and filtering it out made
            // «ارسال رو بزن» find nothing. Scoring penalizes disabled.
            if !offscreen
                && (include_unnamed || !name.trim().is_empty() || !automation_id.trim().is_empty())
            {
                let rect = unsafe { element.CurrentBoundingRectangle() }.unwrap_or_default();
                let actionable = has_action_pattern(&element);
                if actionable || (rect.right > rect.left && rect.bottom > rect.top) {
                    out.push(Candidate {
                        control_type: unsafe { element.CurrentControlType() }
                            .map(|t| t.0)
                            .unwrap_or(0),
                        name: if name.trim().is_empty() {
                            if automation_id.trim().is_empty() {
                                unsafe { element.CurrentHelpText() }
                                    .map(|b| b.to_string())
                                    .unwrap_or_default()
                            } else {
                                automation_id
                            }
                        } else {
                            name
                        },
                        element: element.clone(),
                        rect,
                        actionable,
                        enabled,
                    });
                }
            }
        }
        if depth < 24 {
            push_children(&walker, &element, depth + 1, &mut stack);
        }
    }
    out
}

fn push_children(
    walker: &IUIAutomationTreeWalker,
    parent: &IUIAutomationElement,
    depth: usize,
    stack: &mut Vec<(IUIAutomationElement, usize)>,
) {
    let mut child = unsafe { walker.GetFirstChildElement(parent) }.ok();
    while let Some(element) = child {
        let next = unsafe { walker.GetNextSiblingElement(&element) }.ok();
        stack.push((element, depth));
        child = next;
    }
}

fn has_action_pattern(element: &IUIAutomationElement) -> bool {
    unsafe {
        element
            .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            .is_ok()
            || element
                .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                .is_ok()
            || element
                .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                    UIA_SelectionItemPatternId,
                )
                .is_ok()
            || element
                .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                    UIA_ExpandCollapsePatternId,
                )
                .is_ok()
            || element
                .GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                    UIA_LegacyIAccessiblePatternId,
                )
                .is_ok()
    }
}

/// Observable state used to verify an action actually did something.
#[derive(PartialEq)]
struct Observed {
    foreground: isize,
    name: Option<String>,
    enabled: Option<bool>,
    offscreen: Option<bool>,
    toggle: Option<i32>,
    selected: Option<bool>,
    expanded: Option<i32>,
    focused_name: Option<String>,
}

fn observe(automation: &IUIAutomation, element: &IUIAutomationElement) -> Observed {
    Observed {
        foreground: unsafe { GetForegroundWindow() }.0 as isize,
        name: unsafe { element.CurrentName() }.ok().map(|b| b.to_string()),
        enabled: unsafe { element.CurrentIsEnabled() }
            .ok()
            .map(|b| b.as_bool()),
        offscreen: unsafe { element.CurrentIsOffscreen() }
            .ok()
            .map(|b| b.as_bool()),
        toggle: unsafe {
            element
                .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                .and_then(|p| p.CurrentToggleState())
        }
        .ok()
        .map(|s| s.0),
        selected: unsafe {
            element
                .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                    UIA_SelectionItemPatternId,
                )
                .and_then(|p| p.CurrentIsSelected())
        }
        .ok()
        .map(|b| b.as_bool()),
        expanded: unsafe {
            element
                .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                    UIA_ExpandCollapsePatternId,
                )
                .and_then(|p| p.CurrentExpandCollapseState())
        }
        .ok()
        .map(|s| s.0),
        focused_name: unsafe { automation.GetFocusedElement() }
            .and_then(|e| unsafe { e.CurrentName() })
            .ok()
            .map(|b| b.to_string()),
    }
}

/// Tries the element's UIA patterns in order. `Ok(true)` = a pattern ran.
fn invoke_patterns(element: &IUIAutomationElement) -> bool {
    unsafe {
        if let Ok(p) =
            element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            && p.Invoke().is_ok()
        {
            return true;
        }
        if let Ok(p) =
            element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
            && p.Toggle().is_ok()
        {
            return true;
        }
        if let Ok(p) = element
            .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
            && p.Select().is_ok()
        {
            return true;
        }
        if let Ok(p) = element
            .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
            && p.Expand().is_ok()
        {
            return true;
        }
        if let Ok(p) = element.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
            UIA_LegacyIAccessiblePatternId,
        ) && p.DoDefaultAction().is_ok()
        {
            return true;
        }
    }
    false
}

fn is_send_name(spoken: &str) -> bool {
    matches!(
        spoken.trim(),
        "ارسال" | "بفرست" | "send" | "submit" | "post"
    )
}

/// Enter-key fallback for chat UIs whose Send button UIA cannot reach.
fn press_enter() -> Result<(), String> {
    wait_for_modifiers();
    for flags in [Default::default(), KEYEVENTF_KEYUP] {
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_RETURN,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        if unsafe { SendInput(&[input], size_of::<INPUT>() as i32) } != 1 {
            return Err("Windows rejected the Enter key".into());
        }
        thread::sleep(Duration::from_millis(30));
    }
    Ok(())
}

/// «ارسال رو بزن»: find the named control in the foreground window, invoke
/// it, verify something changed, and fall back to a physical click at its
/// center when invoking was impossible or visibly did nothing.
pub fn click_control(spoken: &str) -> Result<(), String> {
    let _com = ComGuard::new();
    let automation = automation()?;
    let root = unsafe { automation.ElementFromHandle(foreground()?) }
        .map_err(|_| "UI Automation could not read the active window".to_string())?;

    // Button-like roles get a bonus; huge containers a small penalty, so a
    // real "Send" button beats a pane whose name merely contains the word.
    let best = collect(&automation, &root, false)
        .into_iter()
        .filter_map(|c| {
            let base = control_name_score(spoken, &c.name)?;
            if base < 55 {
                return None;
            }
            let role_bonus = match c.control_type {
                50000 | 50031 => 15,                 // Button, SplitButton
                50005 | 50011 | 50019 | 50007 => 10, // Hyperlink, MenuItem, TabItem, ListItem
                50002 | 50013 => 8,                  // CheckBox, RadioButton
                _ => 0,
            };
            let area = ((c.rect.right - c.rect.left).max(0) as i64)
                * ((c.rect.bottom - c.rect.top).max(0) as i64);
            let score = base as i64 + role_bonus + if c.actionable { 10 } else { 0 }
                - if c.enabled { 0 } else { 20 }
                - (area / 200_000).min(15);
            Some((score, c))
        })
        .max_by_key(|(score, _)| *score)
        .map(|(_, c)| c);
    let Some(best) = best else {
        // No Send button exposed at all (some web chats): Enter sends.
        if is_send_name(spoken) {
            return press_enter();
        }
        return Err(format!("دکمه «{spoken}» پیدا نشد"));
    };
    // Send starts disabled until the dictated text lands; wait briefly
    // for it to enable instead of clicking a dead button.
    if !best.enabled {
        let deadline = Instant::now() + Duration::from_millis(2000);
        while Instant::now() < deadline
            && !unsafe { best.element.CurrentIsEnabled() }
                .map(|b| b.as_bool())
                .unwrap_or(false)
        {
            thread::sleep(Duration::from_millis(100));
        }
        if !unsafe { best.element.CurrentIsEnabled() }
            .map(|b| b.as_bool())
            .unwrap_or(false)
            && is_send_name(spoken)
        {
            return press_enter();
        }
    }

    let before = observe(&automation, &best.element);
    if invoke_patterns(&best.element) {
        thread::sleep(Duration::from_millis(250));
        if observe(&automation, &best.element) != before {
            return Ok(());
        }
        // Invoked but nothing observable changed (some buttons, e.g. Copy,
        // legitimately look unchanged) — one physical click as the retry,
        // then accept: both actions were delivered.
        if best.rect.right > best.rect.left && best.rect.bottom > best.rect.top {
            let _ = physical_click(
                (best.rect.left + best.rect.right) / 2,
                (best.rect.top + best.rect.bottom) / 2,
            );
        }
        return Ok(());
    }
    // No pattern at all: physical click at the control's center.
    if best.rect.right > best.rect.left && best.rect.bottom > best.rect.top {
        return physical_click(
            (best.rect.left + best.rect.right) / 2,
            (best.rect.top + best.rect.bottom) / 2,
        );
    }
    Err(format!("دکمه «{spoken}» قابل کلیک نیست"))
}

enum ScrollOutcome {
    Verified,
    AtLimit,
    Failed,
}

fn try_scroll_pattern(
    pattern: &IUIAutomationScrollPattern,
    down: bool,
    large: bool,
    repeats: u32,
) -> ScrollOutcome {
    let scrollable = unsafe { pattern.CurrentVerticallyScrollable() }
        .map(|b| b.as_bool())
        .unwrap_or(false);
    if !scrollable {
        return ScrollOutcome::Failed;
    }
    let before = unsafe { pattern.CurrentVerticalScrollPercent() }.unwrap_or(-1.0);
    if before >= 0.0 && ((down && before >= 99.9) || (!down && before <= 0.1)) {
        return ScrollOutcome::AtLimit;
    }
    let amount = match (down, large) {
        (true, true) => ScrollAmount_LargeIncrement,
        (true, false) => ScrollAmount_SmallIncrement,
        (false, true) => ScrollAmount_LargeDecrement,
        (false, false) => ScrollAmount_SmallDecrement,
    };
    for _ in 0..repeats {
        if unsafe { pattern.Scroll(ScrollAmount_NoAmount, amount) }.is_err() {
            break;
        }
    }
    thread::sleep(Duration::from_millis(120));
    let after = unsafe { pattern.CurrentVerticalScrollPercent() }.unwrap_or(-1.0);
    if before >= 0.0 && after >= 0.0 && (after - before).abs() > 0.1 {
        return ScrollOutcome::Verified;
    }
    // Retry once by setting the percent directly.
    if before >= 0.0 {
        let view = unsafe { pattern.CurrentVerticalViewSize() }.unwrap_or(10.0);
        let step = if large {
            view.max(10.0)
        } else {
            (view / 3.0).max(5.0)
        };
        let target = if down {
            (before + step).min(100.0)
        } else {
            (before - step).max(0.0)
        };
        if unsafe { pattern.SetScrollPercent(-1.0, target) }.is_ok() {
            thread::sleep(Duration::from_millis(120));
            let after = unsafe { pattern.CurrentVerticalScrollPercent() }.unwrap_or(-1.0);
            if after >= 0.0 && (after - before).abs() > 0.1 {
                return ScrollOutcome::Verified;
            }
        }
    }
    ScrollOutcome::Failed
}

/// Scrolls via UIA: focused element's ancestors first (the pane the user is
/// in), then the largest scrollable element in the foreground window.
/// Returns `true` when the scroll position verifiably moved (or was already
/// at the limit); `false` tells the caller to fall back to the wheel.
pub fn scroll_uia(notches: i32, large: bool) -> bool {
    let _com = ComGuard::new();
    let Ok(automation) = automation() else {
        return false;
    };
    let down = notches < 0;
    let repeats = if large { 1 } else { notches.unsigned_abs() };

    // 1) Focused element and its ancestors.
    if let (Ok(focused), Ok(walker)) = (unsafe { automation.GetFocusedElement() }, unsafe {
        automation.ControlViewWalker()
    }) {
        let mut current = Some(focused);
        for _ in 0..12 {
            let Some(element) = current else { break };
            if let Ok(pattern) = unsafe {
                element.GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)
            } {
                match try_scroll_pattern(&pattern, down, large, repeats) {
                    ScrollOutcome::Verified | ScrollOutcome::AtLimit => return true,
                    ScrollOutcome::Failed => {}
                }
            }
            current = unsafe { walker.GetParentElement(&element) }.ok();
        }
    }

    // 2) Largest scrollable element in the foreground window.
    let Ok(hwnd) = foreground() else { return false };
    let Ok(root) = (unsafe { automation.ElementFromHandle(hwnd) }) else {
        return false;
    };
    let mut scrollables: Vec<(i64, IUIAutomationScrollPattern)> = collect(&automation, &root, true)
        .into_iter()
        .filter_map(|c| {
            let pattern = unsafe {
                c.element
                    .GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)
            }
            .ok()?;
            let area = ((c.rect.right - c.rect.left).max(0) as i64)
                * ((c.rect.bottom - c.rect.top).max(0) as i64);
            Some((area, pattern))
        })
        .collect();
    scrollables.sort_by_key(|(area, _)| std::cmp::Reverse(*area));
    for (_, pattern) in scrollables.iter().take(3) {
        match try_scroll_pattern(pattern, down, large, repeats) {
            ScrollOutcome::Verified | ScrollOutcome::AtLimit => return true,
            ScrollOutcome::Failed => {}
        }
    }
    false
}

/// Horizontal wheel over the foreground window center («اسکرول راست/چپ»).
pub fn wheel_horizontal(notches: i32) -> Result<(), String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_HWHEEL;
    wait_for_modifiers();
    let hwnd = foreground()?;
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
        let _ = unsafe { SetCursorPos((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2) };
        thread::sleep(Duration::from_millis(40));
    }
    for _ in 0..notches.unsigned_abs() {
        send_mouse(MOUSEEVENTF_HWHEEL, (notches.signum() * 120) as u32)?;
        thread::sleep(Duration::from_millis(30));
    }
    Ok(())
}

/// Snapshot for numbered controls: (name, center x, center y) in the order
/// shown to the user, so «شماره N رو بزن» clicks what was listed.
static NUMBERED_SNAPSHOT: std::sync::Mutex<Vec<(String, i32, i32)>> =
    std::sync::Mutex::new(Vec::new());

fn numbered_candidates() -> Result<Vec<(String, i32, i32)>, String> {
    let _com = ComGuard::new();
    let automation = automation()?;
    let root = unsafe { automation.ElementFromHandle(foreground()?) }
        .map_err(|_| "UI Automation could not read the active window".to_string())?;
    let mut items: Vec<(i32, i32, String, i32, i32)> = collect(&automation, &root, false)
        .into_iter()
        .filter(|c| {
            c.enabled
                && c.actionable
                && !c.name.trim().is_empty()
                && c.rect.right > c.rect.left
                && c.rect.bottom > c.rect.top
                // Skip huge containers; numbered controls are buttons/links.
                && (c.rect.right - c.rect.left) < 900
                && (c.rect.bottom - c.rect.top) < 300
        })
        .map(|c| {
            (
                c.rect.top,
                c.rect.left,
                c.name.trim().chars().take(40).collect::<String>(),
                (c.rect.left + c.rect.right) / 2,
                (c.rect.top + c.rect.bottom) / 2,
            )
        })
        .collect();
    items.sort_by_key(|(top, left, _, _, _)| (*top, *left));
    let mut seen = std::collections::HashSet::new();
    items.retain(|(_, _, name, x, y)| seen.insert((name.clone(), *x, *y)));
    Ok(items
        .into_iter()
        .take(20)
        .map(|(_, _, name, x, y)| (name, x, y))
        .collect())
}

/// «کنترل‌ها رو نشون بده»: numbered actionable controls, top-to-bottom.
pub fn list_controls() -> Result<Vec<String>, String> {
    let items = numbered_candidates()?;
    if items.is_empty() {
        return Err("کنترلی پیدا نشد".into());
    }
    let labels: Vec<String> = items
        .iter()
        .enumerate()
        .map(|(i, (name, _, _))| format!("{}: {}", i + 1, name))
        .collect();
    if let Ok(mut snap) = NUMBERED_SNAPSHOT.lock() {
        *snap = items;
    }
    Ok(labels)
}

/// «شماره N رو بزن»: click the Nth control from the last listing
/// (re-listing first when there is no snapshot yet).
pub fn click_numbered(n: u32) -> Result<(), String> {
    let snapshot = NUMBERED_SNAPSHOT
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    let items = if snapshot.is_empty() {
        let fresh = numbered_candidates()?;
        if let Ok(mut snap) = NUMBERED_SNAPSHOT.lock() {
            *snap = fresh.clone();
        }
        fresh
    } else {
        snapshot
    };
    let (_, x, y) = items
        .get((n as usize).saturating_sub(1))
        .ok_or_else(|| format!("شماره {n} وجود نداره"))?;
    physical_click(*x, *y)
}
