use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::asr::postprocess::DictionaryEntry;
use crate::asr::providers::{OllamaConfig, WhisperConfig};
use crate::hotkey::binding::{HotkeyBinding, TriggerMode};
use crate::storage::paths;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LanguageMode {
    #[serde(alias = "AutoAll", alias = "Uk")]
    Auto,
    #[serde(alias = "Ru")]
    Fa,
    En,
}

impl LanguageMode {
    /// Language codes passed to `tinyasr::Session::new`.
    pub fn tinyasr_langs(self) -> &'static [&'static str] {
        match self {
            LanguageMode::Auto => &["fa", "en"],
            LanguageMode::Fa => &["fa"],
            LanguageMode::En => &["en"],
        }
    }

    pub fn start_lang(self) -> &'static str {
        match self {
            LanguageMode::Auto | LanguageMode::Fa => "fa",
            LanguageMode::En => "en",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            LanguageMode::Auto => "Auto (FA + EN)",
            LanguageMode::Fa => "Persian (FA)",
            LanguageMode::En => "English (EN)",
        }
    }

    pub fn all() -> [LanguageMode; 3] {
        [LanguageMode::Auto, LanguageMode::Fa, LanguageMode::En]
    }
}

/// Simple = speech-to-text only. Advanced = voice commands and UI
/// Automation on top of button-activated dictation (each still
/// individually switchable in Settings). There is no wake-word /
/// always-listening mode: capture starts only from the hotkey, the
/// in-app button, or a bound mouse side button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppMode {
    Simple,
    #[default]
    Advanced,
}

impl AppMode {
    pub fn all() -> [AppMode; 2] {
        [AppMode::Simple, AppMode::Advanced]
    }
    pub fn label_en(self) -> &'static str {
        match self {
            AppMode::Simple => "Simple (STT only)",
            AppMode::Advanced => "Advanced",
        }
    }
}

/// Offline Persian <-> English translation engine, chosen by the user
/// in Settings. Bergamot is the light default; OPUS is the larger
/// quality option. HPLT was evaluated but needs a CTranslate2 engine
/// Rasa does not ship, so it is not offered as a broken choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TranslationModel {
    #[default]
    Bergamot,
    Opus,
}

impl TranslationModel {
    pub fn all() -> [TranslationModel; 2] {
        [TranslationModel::Bergamot, TranslationModel::Opus]
    }
    pub fn label_en(self) -> &'static str {
        match self {
            TranslationModel::Bergamot => "Bergamot · 36 MB",
            TranslationModel::Opus => "OPUS · 372 MB",
        }
    }
    /// Approximate one-direction download size, for status text.
    pub fn download_mb(self) -> u64 {
        match self {
            TranslationModel::Bergamot => 18,
            TranslationModel::Opus => 372,
        }
    }
}

/// Where the dictation pill appears.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverlayPosition {
    Cursor,
    #[default]
    BottomCenter,
    TopCenter,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserConfig {
    pub version: u32,
    pub first_run_completed: bool,
    pub hotkey: HotkeyBinding,
    pub trigger_mode: TriggerMode,
    pub hold_threshold_ms: u32,
    pub input_device_id: Option<String>,
    pub language_mode: LanguageMode,
    pub show_live_text: bool,
    pub sound_cues: bool,
    pub autostart: bool,
    pub persist_history: bool,
    pub auto_check_updates: bool,
    pub last_update_check_unix_ms: u64,
    /// Personal dictionary: heard word -> written word (config-file editable).
    pub dictionary: Vec<DictionaryEntry>,
    /// Snippets: saying the whole trigger expands to the text verbatim.
    pub snippets: Vec<DictionaryEntry>,
    /// Dictation pill size, percent of the default (70..=150).
    pub overlay_scale_percent: u32,
    pub overlay_position: OverlayPosition,
    /// Whole-utterance voice control («کپی کن», «کروم رو باز کن», ...).
    /// On by default; set false to always type commands as dictation.
    pub voice_control_enabled: bool,
    pub app_mode: AppMode,
    /// Named controls («ارسال رو بزن») + verified scroll via Windows
    /// UI Automation.
    pub ui_automation_enabled: bool,
    /// Spoken punctuation («ویرگول», "new line", ...).
    pub punctuation_commands_enabled: bool,
    pub personal_dictionary_enabled: bool,
    /// Restore English names inside Persian sentences (LocalSend, ...).
    pub mixed_language_names_enabled: bool,
    /// Live transcribe: system audio -> bottom subtitles.
    pub live_transcribe_enabled: bool,
    /// Live translate: English system audio -> Persian subtitles
    /// (Advanced; implies live transcribe).
    pub live_translate_enabled: bool,
    /// Which offline translation model to download/use.
    pub translation_model: TranslationModel,
    /// Persian half-spaces + spoken numbers as Persian digits (0.4.6).
    pub persian_formatting_enabled: bool,
    /// «ایموجی قلب» / "heart emoji" -> ❤️ (0.4.6).
    pub voice_emoji_enabled: bool,
    /// Optional local Ollama punctuation/paragraph formatting (0.4.6).
    pub ollama: OllamaConfig,
    /// Optional local whisper.cpp final pass (0.4.6).
    pub whisper: WhisperConfig,
    /// «صفحه رو ترجمه کن» OCR screen translation (0.5.0).
    pub screen_translate_enabled: bool,
    /// User custom voice commands: spoken phrase -> action
    /// ("ctrl+shift+s" chord or "open:chrome"), config-file editable.
    pub custom_commands: Vec<DictionaryEntry>,
    /// Overlay/subtitle customization (0.5.0): opacity percent.
    pub overlay_opacity_percent: u32,
    /// Live subtitle + screen-translation font size (pt).
    pub subtitle_font_size: u32,
    /// Seconds the screen-translation overlay stays up.
    pub screen_overlay_seconds: u32,
}

impl Default for UserConfig {
    fn default() -> Self {
        Self {
            version: 1,
            first_run_completed: false,
            hotkey: HotkeyBinding::default(),
            trigger_mode: TriggerMode::Hybrid,
            hold_threshold_ms: 250,
            input_device_id: None,
            language_mode: LanguageMode::Auto,
            show_live_text: true,
            sound_cues: true,
            autostart: false,
            persist_history: true,
            auto_check_updates: true,
            last_update_check_unix_ms: 0,
            dictionary: Vec::new(),
            snippets: Vec::new(),
            overlay_scale_percent: 100,
            overlay_position: OverlayPosition::BottomCenter,
            voice_control_enabled: true,
            app_mode: AppMode::Advanced,
            ui_automation_enabled: true,
            punctuation_commands_enabled: true,
            personal_dictionary_enabled: true,
            mixed_language_names_enabled: true,
            live_transcribe_enabled: false,
            live_translate_enabled: false,
            translation_model: TranslationModel::Bergamot,
            persian_formatting_enabled: true,
            voice_emoji_enabled: true,
            ollama: OllamaConfig::default(),
            whisper: WhisperConfig::default(),
            screen_translate_enabled: true,
            custom_commands: Vec::new(),
            overlay_opacity_percent: 92,
            subtitle_font_size: 20,
            screen_overlay_seconds: 12,
        }
    }
}

impl UserConfig {
    pub fn sanitized(mut self) -> Self {
        self.version = 1;
        self.hold_threshold_ms = self.hold_threshold_ms.clamp(100, 1000);
        self.overlay_scale_percent = self.overlay_scale_percent.clamp(70, 150);
        self.overlay_opacity_percent = self.overlay_opacity_percent.clamp(40, 100);
        self.subtitle_font_size = self.subtitle_font_size.clamp(12, 40);
        self.screen_overlay_seconds = self.screen_overlay_seconds.clamp(3, 60);
        self.custom_commands
            .retain(|e| !e.from.trim().is_empty() && !e.to.trim().is_empty());
        // Pill sits bottom-center, not on the mouse (user request);
        // migrate configs saved with the old Cursor default.
        if self.overlay_position == OverlayPosition::Cursor {
            self.overlay_position = OverlayPosition::BottomCenter;
        }
        self.dictionary
            .retain(|e| !e.from.trim().is_empty() && !e.to.is_empty());
        self.snippets
            .retain(|e| !e.from.trim().is_empty() && !e.to.is_empty());
        self.hotkey = self.hotkey.normalized();
        if !self.hotkey.is_valid() {
            self.hotkey = HotkeyBinding::default();
        }
        self
    }

    pub fn is_advanced(&self) -> bool {
        self.app_mode == AppMode::Advanced
    }
    /// Effective feature gates: Simple mode is pure speech-to-text, so
    /// commands/UIA stay off whatever their toggles say.
    pub fn voice_commands_active(&self) -> bool {
        self.is_advanced() && self.voice_control_enabled
    }
    pub fn ui_automation_active(&self) -> bool {
        self.voice_commands_active() && self.ui_automation_enabled
    }
    /// Live subtitles run in both modes; translation is Advanced.
    pub fn live_subtitles_active(&self) -> bool {
        self.live_transcribe_enabled || self.live_translate_active()
    }
    pub fn live_translate_active(&self) -> bool {
        self.is_advanced() && self.live_translate_enabled
    }

    pub fn load_default_location() -> Self {
        match paths::config_file_path() {
            Ok(path) => Self::load_from(&path),
            Err(_) => Self::default(),
        }
    }

    pub fn save_default_location(&self) -> io::Result<()> {
        let path = paths::config_file_path()?;
        self.save_to(&path)
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str::<Self>(&raw)
            .map(Self::sanitized)
            .unwrap_or_default()
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        let sanitized = self.clone().sanitized();
        let json = serde_json::to_vec_pretty(&sanitized)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        paths::atomic_write(path, &json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(name: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir()
            .join(format!("tinyasr_test_{nanos}"))
            .join(name)
    }

    #[test]
    fn defaults_and_sanitization() {
        let cfg = UserConfig {
            hold_threshold_ms: 20,
            hotkey: HotkeyBinding {
                modifiers: vec![],
                key: None,
            },
            ..Default::default()
        };
        let s = cfg.sanitized();
        assert_eq!(s.hold_threshold_ms, 100);
        assert_eq!(s.hotkey, HotkeyBinding::default());
        assert_eq!(s.trigger_mode, TriggerMode::Hybrid);
    }

    #[test]
    fn roundtrip_save_and_load() {
        let path = temp_path("config.json");
        let mut cfg = UserConfig {
            first_run_completed: true,
            language_mode: LanguageMode::Fa,
            sound_cues: false,
            ..Default::default()
        };
        cfg.save_to(&path).expect("save config");
        cfg.language_mode = LanguageMode::En;
        cfg.save_to(&path).expect("replace config");

        let loaded = UserConfig::load_from(&path);
        assert_eq!(loaded, cfg);

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn older_language_preferences_keep_the_other_settings() {
        for language in ["Uk", "AutoAll"] {
            let json = format!(
                r#"{{"language_mode":"{language}","sound_cues":false,"first_run_completed":true}}"#
            );
            let config: UserConfig = serde_json::from_str(&json).unwrap();
            assert_eq!(config.language_mode, LanguageMode::Auto);
            assert!(!config.sound_cues);
            assert!(config.first_run_completed);
        }
        assert_eq!(LanguageMode::Auto.tinyasr_langs(), &["fa", "en"]);
        assert_eq!(LanguageMode::Fa.tinyasr_langs(), &["fa"]);
        assert_eq!(LanguageMode::En.tinyasr_langs(), &["en"]);
    }

    #[test]
    fn older_config_without_update_fields_defaults_safely() {
        let json = r#"{"first_run_completed":true,"sound_cues":false}"#;
        let config: UserConfig = serde_json::from_str(json).expect("deserialize old config");
        assert!(config.auto_check_updates);
        assert_eq!(config.last_update_check_unix_ms, 0);
        assert!(config.first_run_completed);
        assert!(!config.sound_cues);
    }

    #[test]
    fn dictionary_and_overlay_settings_roundtrip_and_clamp() {
        let json = r#"{"dictionary":[{"from":"رسا","to":"Rasa"},{"from":"","to":"x"}],
            "overlay_scale_percent":400,"overlay_position":"BottomCenter"}"#;
        let config: UserConfig = serde_json::from_str::<UserConfig>(json)
            .unwrap()
            .sanitized();
        assert_eq!(config.dictionary.len(), 1);
        assert_eq!(config.dictionary[0].to, "Rasa");
        assert_eq!(config.overlay_scale_percent, 150);
        assert_eq!(config.overlay_position, OverlayPosition::BottomCenter);
        let old: UserConfig = serde_json::from_str(r#"{"first_run_completed":true}"#).unwrap();
        assert_eq!(old.app_mode, AppMode::Advanced);
        // Old configs may still carry removed wake-word / instant-command
        // fields; they are ignored on load and never re-saved.
        let legacy: UserConfig = serde_json::from_str(
            r#"{"wake_word_enabled":true,"instant_commands_enabled":true}"#,
        )
        .unwrap();
        let saved = serde_json::to_string(&legacy).unwrap();
        assert!(!saved.contains("wake_word"));
        assert!(!saved.contains("instant_commands"));
        let simple = UserConfig {
            app_mode: AppMode::Simple,
            ..Default::default()
        };
        assert!(!simple.voice_commands_active());
        assert!(!simple.ui_automation_active());
        assert!(old.dictionary.is_empty());
        assert_eq!(old.overlay_scale_percent, 100);
        assert_eq!(old.overlay_position, OverlayPosition::BottomCenter);
    }
}
