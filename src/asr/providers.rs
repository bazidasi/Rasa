//! Optional local model providers (0.4.6), inspired by the same idea as
//! TinyWhis but implemented independently: nothing here runs unless the
//! user opts in in the config file, and both providers are local-only.
//!
//! - Ollama: punctuation/paragraph formatting via a local Ollama server
//!   (127.0.0.1 only — a remote host is refused so dictation text can
//!   never leave the machine through this path).
//! - Whisper: final-pass transcription by a user-installed
//!   `whisper.cpp` CLI (`whisper-cli`) with a user-downloaded model.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::storage::config::LanguageMode;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OllamaConfig {
    pub enabled: bool,
    /// Local model name, e.g. "qwen2.5:3b". Empty = disabled in effect.
    pub model: String,
    /// Port of the local Ollama server (host is always 127.0.0.1).
    pub port: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WhisperConfig {
    pub enabled: bool,
    /// Path to a whisper.cpp `whisper-cli` executable.
    pub cli_path: String,
    /// Path to a ggml Whisper model file.
    pub model_path: String,
}

impl OllamaConfig {
    pub fn active(&self) -> bool {
        self.enabled && !self.model.trim().is_empty()
    }
    fn port(&self) -> u16 {
        if self.port == 0 { 11434 } else { self.port }
    }
}

impl WhisperConfig {
    pub fn active(&self) -> bool {
        self.enabled
            && !self.cli_path.trim().is_empty()
            && !self.model_path.trim().is_empty()
            && Path::new(&self.cli_path).is_file()
            && Path::new(&self.model_path).is_file()
    }
}

/// Words of `text` with punctuation stripped, for the preservation check.
fn bare_words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\u{200c}')
                .to_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

/// Asks local Ollama to add punctuation/paragraph breaks. Returns the
/// formatted text only if every original word survives in order;
/// otherwise `None` and the caller keeps the built-in formatting.
pub fn ollama_format(cfg: &OllamaConfig, text: &str) -> Option<String> {
    if !cfg.active() || text.trim().is_empty() {
        return None;
    }
    let prompt = format!(
        "Add punctuation and paragraph breaks to this dictated text. \
         Do not change, add, remove, or translate any word. \
         Reply with the formatted text only.\n\n{text}"
    );
    let body = serde_json::json!({
        "model": cfg.model,
        "prompt": prompt,
        "stream": false,
        "options": { "temperature": 0 }
    })
    .to_string();
    let mut stream = TcpStream::connect(("127.0.0.1", cfg.port())).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .ok()?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .ok()?;
    let request = format!(
        "POST /api/generate HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    stream.write_all(request.as_bytes()).ok()?;
    let mut raw = String::new();
    stream.read_to_string(&mut raw).ok()?;
    let json_start = raw.find('{')?;
    let value: serde_json::Value = serde_json::from_str(&raw[json_start..]).ok()?;
    let formatted = value.get("response")?.as_str()?.trim().to_string();
    if formatted.is_empty() {
        return None;
    }
    // Preservation check: same words, same order (punctuation may differ).
    if bare_words(&formatted) != bare_words(text) {
        return None;
    }
    Some(formatted)
}

/// Runs the user's whisper.cpp CLI on the recorded WAV and returns its
/// transcript. Any failure returns `None`; the tinyasr result stands.
pub fn whisper_transcribe(
    cfg: &WhisperConfig,
    wav: &Path,
    language: LanguageMode,
) -> Option<String> {
    if !cfg.active() || !wav.is_file() {
        return None;
    }
    let lang = match language {
        LanguageMode::Fa => "fa",
        LanguageMode::En => "en",
        LanguageMode::Auto => "auto",
    };
    let output = Command::new(PathBuf::from(&cfg.cli_path))
        .args([
            "-m",
            &cfg.model_path,
            "-f",
            &wav.to_string_lossy(),
            "-l",
            lang,
            "-nt",
            "-np",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() { None } else { Some(text) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn providers_are_off_by_default() {
        assert!(!OllamaConfig::default().active());
        assert!(!WhisperConfig::default().active());
        assert_eq!(
            ollama_format(&OllamaConfig::default(), "سلام دنیا"),
            None
        );
    }

    #[test]
    fn bare_words_ignore_punctuation() {
        assert_eq!(bare_words("سلام، دنیا!"), vec!["سلام", "دنیا"]);
        assert_eq!(bare_words("hello, world."), vec!["hello", "world"]);
    }
}
