//! Skydive-like offline voice control (v0.3): whole-utterance Persian /
//! English commands that act on the computer instead of being typed.
//!
//! Safety model: a command only fires when the *entire* final utterance is
//! the command («کپی کن», "open chrome"). The same words inside a dictated
//! sentence are typed as text. Everything runs locally — the recognizer is
//! the embedded offline model and actions are plain OS input events; no
//! audio or text leaves the machine. Disable with `voice_control_enabled`
//! in the config file.

mod execute;
mod parse;
#[cfg(target_os = "windows")]
pub(crate) mod uia;

pub use execute::{execute, execute_with_options, list_controls};
pub use parse::{
    ControlCommand, contains_wake_word, is_stop_phrase, parse_command, parse_commands,
    strip_wake_and_stop,
};
