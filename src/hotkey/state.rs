use std::collections::BTreeSet;

use crate::hotkey::binding::{
    HotkeyBinding, ModifierKey, TriggerMode, VK_ESCAPE, VK_LCONTROL, VK_LWIN, VK_RWIN,
};

/// Double-tap window for the Left-Ctrl hands-free toggle.
pub const DOUBLE_TAP_WINDOW_MS: u64 = 400;
/// Fallback binding when Right Ctrl is unavailable: Ctrl + Win (the classic
/// Wispr-Flow combo; Start-menu suppression is built into the machine).
pub fn fallback_binding() -> HotkeyBinding {
    HotkeyBinding {
        modifiers: vec![ModifierKey::Ctrl, ModifierKey::Win],
        key: None,
    }
    .normalized()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DictationPhase {
    Idle,
    RecordingHoldPending { started_at_ms: u64 },
    RecordingPushToTalk,
    RecordingHandsFree { waiting_all_released: bool },
    Finalizing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyCommand {
    StartRecording,
    StopAndFinalize,
    CancelRecording,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookOutcome {
    pub suppress_key: bool,
    pub mask_win_start_menu: bool,
    pub command: Option<HotkeyCommand>,
}

impl HookOutcome {
    fn pass() -> Self {
        Self {
            suppress_key: false,
            mask_win_start_menu: false,
            command: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct KeyInputEvent {
    pub vk: u32,
    pub is_down: bool,
    pub is_injected: bool,
    pub now_ms: u64,
}

/// Pure deterministic hotkey state machine (no Win32 dependencies).
pub struct HotkeyStateMachine {
    binding: HotkeyBinding,
    mode: TriggerMode,
    hold_threshold_ms: u64,
    paused: bool,
    capturing: bool,
    phase: DictationPhase,
    pressed_vks: BTreeSet<u32>,
    suppressed_vks: BTreeSet<u32>,
    wait_release_after_cancel: bool,
    last_lctrl_tap_ms: Option<u64>,
    /// Key that completed the combo (set when entering HoldPending).
    pending_trigger_vk: Option<u32>,
}

impl HotkeyStateMachine {
    pub fn new(binding: HotkeyBinding, mode: TriggerMode, hold_threshold_ms: u32) -> Self {
        Self {
            binding: binding.normalized(),
            mode,
            hold_threshold_ms: hold_threshold_ms.clamp(100, 1000) as u64,
            paused: false,
            capturing: false,
            phase: DictationPhase::Idle,
            pressed_vks: BTreeSet::new(),
            suppressed_vks: BTreeSet::new(),
            wait_release_after_cancel: false,
            last_lctrl_tap_ms: None,
            pending_trigger_vk: None,
        }
    }

    pub fn phase(&self) -> DictationPhase {
        self.phase
    }

    pub fn set_config(
        &mut self,
        binding: HotkeyBinding,
        mode: TriggerMode,
        hold_threshold_ms: u32,
    ) {
        self.binding = binding.normalized();
        self.mode = mode;
        self.hold_threshold_ms = hold_threshold_ms.clamp(100, 1000) as u64;
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn set_capturing(&mut self, capturing: bool) {
        self.capturing = capturing;
    }

    /// True when `vk` is the bound trigger or a capture is in progress, so
    /// the mouse hook can swallow side-button clicks (no browser back/fwd).
    pub fn wants_suppress(&self, vk: u32) -> bool {
        self.capturing || self.binding.key == Some(vk)
    }

    pub fn mark_finalization_done(&mut self) {
        if self.phase == DictationPhase::Finalizing {
            self.phase = DictationPhase::Idle;
        }
    }

    pub fn hold_finalization(&mut self) {
        self.phase = DictationPhase::Finalizing;
    }

    pub fn abort_recording(&mut self) {
        self.pending_trigger_vk = None;
        self.phase = DictationPhase::Idle;
        self.wait_release_after_cancel = self.any_binding_key_pressed();
    }

    /// Periodic timer tick: moves `RecordingHoldPending` -> `RecordingPushToTalk`
    /// when the hold threshold is reached (250 ms by default), even if the key is still held.
    /// Returns a start-record command when the threshold is crossed (tap below threshold starts nothing).
    pub fn on_tick(&mut self, now_ms: u64) -> Option<HotkeyCommand> {
        if let DictationPhase::RecordingHoldPending { started_at_ms } = self.phase
            && now_ms.saturating_sub(started_at_ms) >= self.hold_threshold_ms
        {
            self.phase = DictationPhase::RecordingPushToTalk;
            // Suppress the completing key from now on ("don't swallow
            // Right-Ctrl except while held for dictation").
            self.suppress_completing_key();
            return Some(HotkeyCommand::StartRecording);
        }
        None
    }

    /// Record the completing key (the one that satisfied the combo) as
    /// suppressed from now on. Other held modifiers (e.g. Ctrl in Ctrl+Win)
    /// still pass through, including their releases.
    fn suppress_completing_key(&mut self) {
        if let Some(vk) = self.pending_trigger_vk {
            self.suppressed_vks.insert(vk);
            self.pending_trigger_vk = None;
        }
    }

    /// Non-mutating Start-menu mask check (Hybrid pending path): true when a
    /// Win modifier went down before the completing key.
    fn would_mask_win_start_menu(&self) -> bool {
        [VK_LWIN, VK_RWIN].into_iter().any(|vk| {
            self.pressed_vks.contains(&vk)
                && self
                    .binding
                    .modifiers
                    .iter()
                    .any(|key| key.matches_vk(vk))
        })
    }

    pub fn reset_pressed_keys(&mut self) {
        self.pressed_vks.clear();
        self.suppressed_vks.clear();
        self.wait_release_after_cancel = false;
    }

    pub fn sync_stale_idle_keys(&mut self, is_down: impl Fn(u32) -> bool) {
        if self.phase != DictationPhase::Idle {
            return;
        }
        self.pressed_vks
            .retain(|vk| self.suppressed_vks.contains(vk) || is_down(*vk));
        if self.wait_release_after_cancel && !self.any_binding_key_pressed() {
            self.wait_release_after_cancel = false;
        }
    }

    pub fn on_key(&mut self, ev: KeyInputEvent) -> HookOutcome {
        if ev.is_injected {
            return HookOutcome::pass();
        }

        let was_active = self.is_combo_active();
        if ev.is_down {
            if !self.pressed_vks.insert(ev.vk) {
                return HookOutcome {
                    suppress_key: self.suppressed_vks.contains(&ev.vk),
                    ..HookOutcome::pass()
                };
            }
        } else {
            self.pressed_vks.remove(&ev.vk);
        }

        if self.wait_release_after_cancel && !self.any_binding_key_pressed() {
            self.wait_release_after_cancel = false;
        }
        if !ev.is_down {
            // Left-Ctrl hands-free toggle (brief §3): a quick double-tap while
            // idle arms hands-free; a double-tap while hands-free stops it.
            // A single tap passes through untouched (never suppressed).
            if ev.vk == VK_LCONTROL && !self.capturing && !self.paused {
                let is_primary_lctrl = self
                    .binding
                    .modifiers
                    .iter()
                    .any(|m| m.matches_vk(VK_LCONTROL));
                if !is_primary_lctrl {
                    let cmd = match self.phase {
                        DictationPhase::Idle => {
                            let double = self.last_lctrl_tap_ms.is_some_and(|last| {
                                ev.now_ms.saturating_sub(last) <= DOUBLE_TAP_WINDOW_MS
                            });
                            self.last_lctrl_tap_ms = Some(ev.now_ms);
                            if double {
                                self.phase = DictationPhase::RecordingHandsFree {
                                    waiting_all_released: false,
                                };
                                self.last_lctrl_tap_ms = None;
                                Some(HotkeyCommand::StartRecording)
                            } else {
                                None
                            }
                        }
                        DictationPhase::RecordingHandsFree {
                            waiting_all_released: false,
                        } => {
                            let double = self.last_lctrl_tap_ms.is_some_and(|last| {
                                ev.now_ms.saturating_sub(last) <= DOUBLE_TAP_WINDOW_MS
                            });
                            self.last_lctrl_tap_ms = Some(ev.now_ms);
                            if double {
                                self.phase = DictationPhase::Finalizing;
                                self.last_lctrl_tap_ms = None;
                                Some(HotkeyCommand::StopAndFinalize)
                            } else {
                                None
                            }
                        }
                        _ => None,
                    };
                    if cmd.is_some() {
                        return HookOutcome {
                            suppress_key: false,
                            mask_win_start_menu: false,
                            command: cmd,
                        };
                    }
                }
            }
            return HookOutcome {
                suppress_key: self.suppressed_vks.remove(&ev.vk),
                mask_win_start_menu: false,
                command: self.handle_release_state_transitions(),
            };
        }

        if self.capturing {
            self.suppressed_vks.insert(ev.vk);
            return HookOutcome {
                suppress_key: true,
                ..HookOutcome::pass()
            };
        }

        // Esc cancels active dictation in any recording state.
        if ev.vk == VK_ESCAPE
            && matches!(
                self.phase,
                DictationPhase::RecordingHoldPending { .. }
                    | DictationPhase::RecordingPushToTalk
                    | DictationPhase::RecordingHandsFree { .. }
                    | DictationPhase::Finalizing
            )
        {
            if self.phase != DictationPhase::Finalizing {
                self.abort_recording();
            }
            self.suppressed_vks.insert(VK_ESCAPE);
            return HookOutcome {
                suppress_key: true,
                mask_win_start_menu: false,
                command: Some(HotkeyCommand::CancelRecording),
            };
        }

        // Key press: check whether it matches the target combination.
        if self.paused || self.wait_release_after_cancel {
            return HookOutcome::pass();
        }

        if was_active || !self.is_combo_active() {
            return HookOutcome::pass();
        }

        // Key-repeat while already recording is swallowed when needed.
        match self.phase {
            DictationPhase::Idle => match self.mode {
                // Hybrid: do NOT start yet. Wait for the hold threshold; a
                // release before it is a plain tap that passes through
                // untouched (nothing suppressed, no pill, no audio).
                TriggerMode::Hybrid => {
                    self.pending_trigger_vk = Some(ev.vk);
                    self.phase = DictationPhase::RecordingHoldPending {
                        started_at_ms: ev.now_ms,
                    };
                    // Non-mutating mask check: nothing is suppressed yet, so a
                    // tap still passes through cleanly on release.
                    HookOutcome {
                        suppress_key: false,
                        mask_win_start_menu: self.would_mask_win_start_menu(),
                        command: None,
                    }
                }
                TriggerMode::PushToTalk => {
                    self.phase = DictationPhase::RecordingPushToTalk;
                    let (suppress, mask_win) = self.decide_win_suppression(ev.vk);
                    HookOutcome {
                        suppress_key: suppress,
                        mask_win_start_menu: mask_win,
                        command: Some(HotkeyCommand::StartRecording),
                    }
                }
                TriggerMode::Toggle => {
                    self.phase = DictationPhase::RecordingHandsFree {
                        waiting_all_released: true,
                    };
                    let (suppress, mask_win) = self.decide_win_suppression(ev.vk);
                    HookOutcome {
                        suppress_key: suppress,
                        mask_win_start_menu: mask_win,
                        command: Some(HotkeyCommand::StartRecording),
                    }
                }
            },
            DictationPhase::RecordingHandsFree {
                waiting_all_released: false,
            } => {
                self.phase = DictationPhase::Finalizing;
                let (suppress, mask_win) = self.decide_win_suppression(ev.vk);
                HookOutcome {
                    suppress_key: suppress,
                    mask_win_start_menu: mask_win,
                    command: Some(HotkeyCommand::StopAndFinalize),
                }
            }
            DictationPhase::RecordingHoldPending { .. }
            | DictationPhase::RecordingPushToTalk
            | DictationPhase::RecordingHandsFree {
                waiting_all_released: true,
            }
            | DictationPhase::Finalizing => {
                let (suppress_key, mask_win_start_menu) = self.decide_win_suppression(ev.vk);
                HookOutcome {
                    suppress_key,
                    mask_win_start_menu,
                    command: None,
                }
            }
        }
    }

    fn handle_release_state_transitions(&mut self) -> Option<HotkeyCommand> {
        match self.phase {
            DictationPhase::RecordingHoldPending { .. } => {
                // Released before the hold threshold: plain tap — cancel the
                // pending start, emit nothing, suppress nothing. (Hands-free
                // is still available via double-tap Left Ctrl.)
                if !self.is_combo_active() {
                    self.pending_trigger_vk = None;
                    self.phase = DictationPhase::Idle;
                }
                None
            }
            DictationPhase::RecordingPushToTalk => {
                if !self.is_combo_active() {
                    self.phase = DictationPhase::Finalizing;
                    Some(HotkeyCommand::StopAndFinalize)
                } else {
                    None
                }
            }
            DictationPhase::RecordingHandsFree {
                waiting_all_released: true,
            } => {
                if !self.any_binding_key_pressed() {
                    self.phase = DictationPhase::RecordingHandsFree {
                        waiting_all_released: false,
                    };
                }
                None
            }
            _ => None,
        }
    }

    /// Checks whether the full hotkey combination is currently satisfied by pressed keys.
    fn is_combo_active(&self) -> bool {
        self.combo_active_for(&self.binding) || self.combo_active_for(&fallback_binding())
    }

    fn combo_active_for(&self, binding: &HotkeyBinding) -> bool {
        if !binding.is_valid() {
            return false;
        }
        let mods_ok = binding
            .modifiers
            .iter()
            .all(|req| self.pressed_vks.iter().any(|&vk| req.matches_vk(vk)));
        let key_ok = match binding.key {
            Some(k) => self.pressed_vks.contains(&k),
            None => true,
        };
        mods_ok && key_ok
    }

    fn any_binding_key_pressed(&self) -> bool {
        let fb = fallback_binding();
        let any_mod = self.pressed_vks.iter().any(|&vk| {
            self.binding.modifiers.iter().any(|key| key.matches_vk(vk))
                || fb.modifiers.iter().any(|key| key.matches_vk(vk))
        });
        let key = self.binding.key.is_some_and(|k| self.pressed_vks.contains(&k))
            || (fb.key.is_some_and(|k| self.pressed_vks.contains(&k)));
        any_mod || key
    }

    /// Logic for suppressing the Start menu and unwanted main-key input.
    fn decide_win_suppression(&mut self, trigger_vk: u32) -> (bool, bool) {
        let is_win_vk = matches!(trigger_vk, VK_LWIN | VK_RWIN);

        if is_win_vk {
            self.suppressed_vks.insert(trigger_vk);
            return (true, false);
        }

        // If a non-Win key triggered it (e.g. Ctrl while Win is already held),
        // Win_Down already reached the system — a masking signal is needed to prevent Start menu opening.
        let win_already_down = [VK_LWIN, VK_RWIN].into_iter().any(|vk| {
            self.pressed_vks.contains(&vk)
                && self.binding.modifiers.iter().any(|key| key.matches_vk(vk))
        });

        // If a main (non-modifier) key is assigned, e.g. Space or F9, suppress its input to the window.
        if self.binding.key == Some(trigger_vk) || fallback_binding().key == Some(trigger_vk) {
            self.suppressed_vks.insert(trigger_vk);
            return (true, win_already_down);
        }

        (false, win_already_down)
    }
}

/// Convenience wrapper that calls `on_tick(ev.now_ms)` before handling key release in `on_key`.
impl HotkeyStateMachine {
    pub fn handle(&mut self, ev: KeyInputEvent) -> HookOutcome {
        let is_down = ev.is_down;
        let mut outcome = HookOutcome::pass();
        if !ev.is_injected {
            // Threshold crossing while still held (or just before release):
            // start recording now. A release arriving after the threshold
            // still finalizes via the normal release transition below.
            if let Some(cmd) = self.on_tick(ev.now_ms) {
                outcome = HookOutcome {
                    suppress_key: false,
                    mask_win_start_menu: false,
                    command: Some(cmd),
                };
            }
        }
        let key_outcome = self.on_key(ev);
        if key_outcome.command.is_none() && outcome.command.is_some() {
            key_outcome
        } else if outcome.command.is_some()
            && key_outcome.command.is_some()
            && !is_down
        {
            // Released exactly at/after threshold: tick already started the
            // session; the release must finalize it in the same event.
            HookOutcome {
                suppress_key: key_outcome.suppress_key,
                mask_win_start_menu: key_outcome.mask_win_start_menu,
                command: key_outcome.command,
            }
        } else {
            key_outcome
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hotkey::binding::{ModifierKey, VK_LCONTROL, VK_LMENU, VK_RCONTROL, VK_RMENU, VK_SPACE};

    fn key(vk: u32, is_down: bool, now_ms: u64) -> KeyInputEvent {
        KeyInputEvent {
            vk,
            is_down,
            is_injected: false,
            now_ms,
        }
    }

    fn ctrl_win_binding() -> HotkeyBinding {
        HotkeyBinding {
            modifiers: vec![ModifierKey::LCtrl, ModifierKey::LWin],
            key: None,
        }
    }

    #[test]
    fn hybrid_hold_starts_only_after_threshold_then_release_finalizes() {
        let mut sm = HotkeyStateMachine::new(ctrl_win_binding(), TriggerMode::Hybrid, 250);

        let o1 = sm.handle(key(VK_LCONTROL, true, 100));
        assert!(!o1.suppress_key);
        assert_eq!(o1.command, None);

        // Press completes the combo, but Hybrid must NOT start yet (tap guard).
        let o2 = sm.handle(key(VK_LWIN, true, 120));
        assert!(!o2.suppress_key);
        assert_eq!(o2.command, None);
        assert_eq!(
            sm.phase(),
            DictationPhase::RecordingHoldPending { started_at_ms: 120 }
        );

        // Tick before the threshold: still pending.
        assert_eq!(sm.on_tick(300), None);

        // Tick at/after the threshold: start now, held keys become suppressed.
        let started = sm.on_tick(380);
        assert_eq!(started, Some(HotkeyCommand::StartRecording));
        assert_eq!(sm.phase(), DictationPhase::RecordingPushToTalk);

        // Release Win after threshold finalizes; Win key was suppressed.
        let o3 = sm.handle(key(VK_LWIN, false, 500));
        assert!(o3.suppress_key);
        assert_eq!(o3.command, Some(HotkeyCommand::StopAndFinalize));
        assert_eq!(sm.phase(), DictationPhase::Finalizing);

        let o4 = sm.handle(key(VK_LCONTROL, false, 520));
        assert!(!o4.suppress_key);
        sm.mark_finalization_done();
        assert_eq!(sm.phase(), DictationPhase::Idle);
    }

    #[test]
    fn hybrid_short_tap_is_plain_pass_through() {
        let mut sm = HotkeyStateMachine::new(ctrl_win_binding(), TriggerMode::Hybrid, 250);

        sm.handle(key(VK_LCONTROL, true, 100));
        let press = sm.handle(key(VK_LWIN, true, 110));
        assert_eq!(press.command, None);
        assert!(!press.suppress_key);

        // Release after 90ms (< 250ms threshold): nothing started, nothing swallowed.
        let up_win = sm.handle(key(VK_LWIN, false, 200));
        assert!(!up_win.suppress_key);
        assert_eq!(up_win.command, None);
        let up_ctrl = sm.handle(key(VK_LCONTROL, false, 220));
        assert!(!up_ctrl.suppress_key);
        assert_eq!(up_ctrl.command, None);
        assert_eq!(sm.phase(), DictationPhase::Idle);
    }

    #[test]
    fn win_first_masks_start_menu_and_single_win_passes_through() {
        let mut sm = HotkeyStateMachine::new(ctrl_win_binding(), TriggerMode::Hybrid, 250);

        // A lone Win key must pass through to Windows
        let solo_down = sm.handle(key(VK_LWIN, true, 10));
        let solo_up = sm.handle(key(VK_LWIN, false, 60));
        assert!(!solo_down.suppress_key);
        assert!(!solo_up.suppress_key);
        assert_eq!(solo_down.command, None);

        // Win pressed 15 ms before Ctrl -> enable mask_win_start_menu
        // (Hybrid: recording starts only after the hold threshold).
        let win_down = sm.handle(key(VK_LWIN, true, 100));
        assert!(!win_down.suppress_key);
        let ctrl_down = sm.handle(key(VK_LCONTROL, true, 115));
        assert!(ctrl_down.mask_win_start_menu);
        assert_eq!(ctrl_down.command, None);
        assert_eq!(sm.on_tick(400), Some(HotkeyCommand::StartRecording));
    }

    #[test]
    fn default_hotkey_only_uses_left_modifiers() {
        // Primary is LCtrl+LWin (left-only): right-side variants must NOT
        // trigger it. (The Ctrl+Win *fallback* accepts either Ctrl with
        // LWin, so RCtrl+LWin enters HoldPending with mask=true, no command.)
        let mut sm = HotkeyStateMachine::new(ctrl_win_binding(), TriggerMode::Hybrid, 250);
        sm.handle(key(VK_RCONTROL, true, 10));
        let fb = sm.handle(key(VK_LWIN, true, 20));
        assert_eq!(fb.command, None);
        assert!(!fb.suppress_key);
        assert!(fb.mask_win_start_menu); // fallback engaged, Win went down first
        sm.handle(key(VK_LWIN, false, 30));
        sm.handle(key(VK_RCONTROL, false, 40));
        assert_eq!(sm.phase(), DictationPhase::Idle);

        // LCtrl + RWin must not trigger the left-only primary; the fallback
        // also requires LWin specifically via `Win` matching both sides, so
        // LCtrl+RWin DOES satisfy fallback Ctrl+Win... assert pending only.
        sm.handle(key(VK_LCONTROL, true, 50));
        let fb2 = sm.handle(key(VK_RWIN, true, 60));
        assert_eq!(fb2.command, None);
        assert!(!fb2.suppress_key);
        assert_eq!(
            sm.phase(),
            DictationPhase::RecordingHoldPending { started_at_ms: 60 }
        );
        // Tap-release cancels cleanly back to Idle.
        sm.handle(key(VK_RWIN, false, 120));
        sm.handle(key(VK_LCONTROL, false, 140));
        assert_eq!(sm.phase(), DictationPhase::Idle);
    }

    #[test]
    fn macos_option_command_hybrid_and_left_only() {
        let binding = HotkeyBinding {
            modifiers: vec![ModifierKey::LAlt, ModifierKey::LWin],
            key: None,
        }
        .normalized();
        let mut sm = HotkeyStateMachine::new(binding, TriggerMode::Hybrid, 250);

        // Right Option does not activate Left Option + Command
        sm.handle(key(VK_RMENU, true, 10));
        assert_eq!(sm.handle(key(VK_LWIN, true, 20)), HookOutcome::pass());
        sm.handle(key(VK_LWIN, false, 30));
        sm.handle(key(VK_RMENU, false, 40));

        // Left Option + Left Command: Hybrid waits for threshold, then starts; release finalizes.
        assert_eq!(sm.handle(key(VK_LMENU, true, 100)).command, None);
        assert_eq!(sm.handle(key(VK_LWIN, true, 120)).command, None);
        assert_eq!(sm.on_tick(400), Some(HotkeyCommand::StartRecording));
        assert_eq!(
            sm.handle(key(VK_LWIN, false, 500)).command,
            Some(HotkeyCommand::StopAndFinalize)
        );
    }

    #[test]
    fn esc_cancels_recording_and_suppresses_esc() {
        let mut sm = HotkeyStateMachine::new(ctrl_win_binding(), TriggerMode::Toggle, 300);

        sm.handle(key(VK_LCONTROL, true, 10));
        sm.handle(key(VK_LWIN, true, 20));
        sm.handle(key(VK_LWIN, false, 50));
        sm.handle(key(VK_LCONTROL, false, 60));

        let esc = sm.handle(key(VK_ESCAPE, true, 200));
        assert!(esc.suppress_key);
        assert_eq!(esc.command, Some(HotkeyCommand::CancelRecording));
        assert_eq!(sm.phase(), DictationPhase::Idle);
    }

    #[test]
    fn space_combo_suppresses_space_and_ignores_injected() {
        let binding = HotkeyBinding {
            modifiers: vec![ModifierKey::Ctrl],
            key: Some(VK_SPACE),
        };
        let mut sm = HotkeyStateMachine::new(binding, TriggerMode::PushToTalk, 300);

        let inj = sm.handle(KeyInputEvent {
            vk: VK_SPACE,
            is_down: true,
            is_injected: true,
            now_ms: 10,
        });
        assert!(!inj.suppress_key);
        assert_eq!(inj.command, None);

        sm.handle(key(VK_LCONTROL, true, 20));
        let sp = sm.handle(key(VK_SPACE, true, 30));
        assert!(sp.suppress_key);
        assert_eq!(sp.command, Some(HotkeyCommand::StartRecording));
    }

    #[test]
    fn double_tap_left_ctrl_toggles_hands_free() {
        // Primary is Right-Ctrl hold; double-tap Left Ctrl toggles hands-free.
        let binding = HotkeyBinding {
            modifiers: vec![ModifierKey::RCtrl],
            key: None,
        };
        let mut sm = HotkeyStateMachine::new(binding, TriggerMode::Hybrid, 250);

        // Single LCtrl tap passes through, no command.
        sm.handle(key(VK_LCONTROL, true, 100));
        let tap1 = sm.handle(key(VK_LCONTROL, false, 150));
        assert_eq!(tap1.command, None);
        assert!(!tap1.suppress_key);

        // Second quick tap (within window) starts hands-free.
        sm.handle(key(VK_LCONTROL, true, 300));
        let tap2 = sm.handle(key(VK_LCONTROL, false, 340));
        assert_eq!(tap2.command, Some(HotkeyCommand::StartRecording));
        assert_eq!(
            sm.phase(),
            DictationPhase::RecordingHandsFree {
                waiting_all_released: false
            }
        );

        // Double-tap again stops.
        sm.handle(key(VK_LCONTROL, true, 2000));
        let tap3 = sm.handle(key(VK_LCONTROL, false, 2040));
        assert_eq!(tap3.command, None);
        sm.handle(key(VK_LCONTROL, true, 2200));
        let tap4 = sm.handle(key(VK_LCONTROL, false, 2240));
        assert_eq!(tap4.command, Some(HotkeyCommand::StopAndFinalize));
    }

    #[test]
    fn single_lctrl_tap_outside_window_does_not_toggle() {
        let binding = HotkeyBinding {
            modifiers: vec![ModifierKey::RCtrl],
            key: None,
        };
        let mut sm = HotkeyStateMachine::new(binding, TriggerMode::Hybrid, 250);
        sm.handle(key(VK_LCONTROL, true, 100));
        sm.handle(key(VK_LCONTROL, false, 150));
        // 600ms later: outside the 400ms double-tap window.
        sm.handle(key(VK_LCONTROL, true, 700));
        let out = sm.handle(key(VK_LCONTROL, false, 750));
        assert_eq!(out.command, None);
        assert_eq!(sm.phase(), DictationPhase::Idle);
    }

    #[test]
    fn ctrl_win_fallback_starts_push_to_talk_when_primary_is_rctrl() {
        // Primary = Right-Ctrl; fallback = Ctrl+Win must still work.
        let binding = HotkeyBinding {
            modifiers: vec![ModifierKey::RCtrl],
            key: None,
        };
        let mut sm = HotkeyStateMachine::new(binding, TriggerMode::PushToTalk, 250);

        sm.handle(key(VK_LCONTROL, true, 100));
        let win = sm.handle(key(VK_LWIN, true, 120));
        assert!(win.suppress_key);
        assert_eq!(win.command, Some(HotkeyCommand::StartRecording));

        // Release of Win stops (release transition sees combo inactive).
        let up = sm.handle(key(VK_LWIN, false, 400));
        assert!(up.suppress_key);
        assert_eq!(up.command, Some(HotkeyCommand::StopAndFinalize));
    }

    #[test]
    fn hybrid_rctrl_tap_passes_through_hold_starts() {
        // Default primary: hold Right Ctrl. Tap (<250ms) = plain Ctrl tap.
        let binding = HotkeyBinding {
            modifiers: vec![ModifierKey::RCtrl],
            key: None,
        };
        let mut sm = HotkeyStateMachine::new(binding, TriggerMode::Hybrid, 250);

        // Tap: down/up within 100ms — never suppressed, never starts.
        let down = sm.handle(key(VK_RCONTROL, true, 1000));
        assert!(!down.suppress_key);
        assert_eq!(down.command, None);
        let up = sm.handle(key(VK_RCONTROL, false, 1100));
        assert!(!up.suppress_key);
        assert_eq!(up.command, None);
        assert_eq!(sm.phase(), DictationPhase::Idle);

        // Hold: threshold crossing starts; held key suppressed; release finalizes.
        sm.handle(key(VK_RCONTROL, true, 2000));
        assert_eq!(sm.on_tick(2200), None);
        assert_eq!(sm.on_tick(2300), Some(HotkeyCommand::StartRecording));
        let rel = sm.handle(key(VK_RCONTROL, false, 2600));
        assert!(rel.suppress_key);
        assert_eq!(rel.command, Some(HotkeyCommand::StopAndFinalize));
    }
}
