//! Live transcribe + live translate: system audio (WASAPI loopback)
//! -> tinyasr streaming -> bottom subtitle overlay, with optional
//! offline English -> Persian translation under the original line.

pub mod bergamot;
pub mod screen;
pub mod loopback;
pub mod translate;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tinyasr::{Event, Models, Options, Session};

use crate::asr::formatting::{append_words, compose_with_prefix};
use crate::storage::config::{LanguageMode, TranslationModel};

#[derive(Clone, Debug)]
pub enum LiveEvent {
    /// Subtitle lines: original (top), Persian translation (bottom, may
    /// be empty while translating or when translate is off).
    Subtitle { original: String, translated: String },
    Status(String),
    Error(String),
}

pub struct LiveHandle {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
    pub translate: bool,
    pub model: TranslationModel,
}

impl LiveHandle {
    pub fn start(
        models: Arc<Models>,
        low_cpu: bool,
        language: LanguageMode,
        translate: bool,
        model: TranslationModel,
        emit: Box<dyn Fn(LiveEvent) + Send + Sync>,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_t = stop.clone();
        let join = std::thread::Builder::new()
            .name("rasa-live".into())
            .spawn(move || run(models, low_cpu, language, translate, model, stop_t, emit))
            .ok();
        Self {
            stop,
            join,
            translate,
            model,
        }
    }
}

impl Drop for LiveHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Split a growing transcript into the last complete sentence + tail.
/// Returns (complete_sentence_to_translate, is_final_boundary).
pub fn last_sentence(text: &str) -> &str {
    let text = text.trim();
    let mut start = 0;
    for (i, c) in text.char_indices() {
        if matches!(c, '.' | '!' | '?' | '؟' | '۔') && i + c.len_utf8() < text.len() {
            start = i + c.len_utf8();
        }
    }
    text[start..].trim()
}

pub fn looks_english(text: &str) -> bool {
    let latin = text.chars().filter(|c| c.is_ascii_alphabetic()).count();
    let arabic = text
        .chars()
        .filter(|c| ('\u{0600}'..='\u{06FF}').contains(c))
        .count();
    latin >= 3 && latin > arabic
}

fn run(
    models: Arc<Models>,
    low_cpu: bool,
    language: LanguageMode,
    translate: bool,
    model: TranslationModel,
    stop: Arc<AtomicBool>,
    emit: Box<dyn Fn(LiveEvent) + Send + Sync>,
) {
    let capture = match loopback::LoopbackHandle::start() {
        Ok(c) => c,
        Err(e) => {
            emit(LiveEvent::Error(e));
            return;
        }
    };

    // Translation model: download once (progress in the subtitle box),
    // then fully offline.
    let mut translator: Option<translate::Translator> = None;
    if translate {
        if !translate::model_ready_for(model, translate::Direction::EnFa) {
            emit(LiveEvent::Status(format!(
                "Downloading offline translation model ({} MB, one time)…",
                model.download_mb()
            )));
            let emit_ref = &emit;
            let result = translate::ensure_model_for(
                model,
                translate::Direction::EnFa,
                &stop,
                |done, total| {
                let pct = if total > 0 { done * 100 / total } else { 0 };
                    emit_ref(LiveEvent::Status(format!(
                        "Downloading offline translation model… {pct}%"
                    )));
                },
            );
            if let Err(e) = result {
                if !stop.load(Ordering::Acquire) {
                    emit(LiveEvent::Error(format!("Translation model: {e}")));
                }
                return;
            }
        }
        match translate::Translator::load_for(model, translate::Direction::EnFa) {
            Ok(t) => translator = Some(t),
            Err(e) => {
                emit(LiveEvent::Error(format!("Translation model: {e}")));
                return;
            }
        }
    }
    if stop.load(Ordering::Acquire) {
        return;
    }
    emit(LiveEvent::Status(if translate {
        "Live translate on — play a video or game".into()
    } else {
        "Live transcribe on — play a video or game".into()
    }));

    let lang = if translate {
        LanguageMode::En
    } else {
        language
    };
    let started = Instant::now();
    let mut session = Session::new(
        &models,
        lang.tinyasr_langs(),
        Options {
            start_lang: lang.start_lang().to_string(),
            clock: Some(Box::new(move || started.elapsed().as_secs_f64())),
            decode_rtf: 0.1,
            beam: tinyasr::DEFAULT_BEAM,
            low_cpu,
        },
    );
    let mut committed = String::new();
    let mut has_committed = false;
    let mut open: Vec<tinyasr::Word> = Vec::new();
    let mut tail: Vec<tinyasr::Word> = Vec::new();
    let mut last_original = String::new();
    let mut last_translated_for = String::new();
    let mut translated = String::new();
    let mut last_translate_at = Instant::now() - Duration::from_secs(2);
    let mut last_voice_at = Instant::now();

    while !stop.load(Ordering::Acquire) {
        let samples = match capture.samples.recv_timeout(Duration::from_millis(120)) {
            Ok(s) => s,
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => Vec::new(),
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
        };
        let mut changed = false;
        if !samples.is_empty() {
            if capture.level() > 0.03 {
                last_voice_at = Instant::now();
            }
            for ev in session.push(&samples) {
                match ev {
                    Event::Commit(words) => {
                        append_words(&mut committed, &mut has_committed, &words);
                        open.clear();
                        tail.clear();
                        changed = true;
                    }
                    Event::Partial { open: o, tail: t } => {
                        open = o;
                        tail = t;
                        changed = true;
                    }
                    _ => {}
                }
            }
        }
        // Long silence: finish the utterance so the next one starts clean
        // and the subtitle does not grow forever.
        if last_voice_at.elapsed() > Duration::from_secs(4) && !committed.is_empty() {
            for ev in session.finish() {
                if let Event::Commit(words) = ev {
                    append_words(&mut committed, &mut has_committed, &words);
                }
            }
            committed.clear();
            has_committed = false;
            open.clear();
            tail.clear();
            last_original.clear();
            last_translated_for.clear();
            translated.clear();
            let started = Instant::now();
            session = Session::new(
                &models,
                lang.tinyasr_langs(),
                Options {
                    start_lang: lang.start_lang().to_string(),
                    clock: Some(Box::new(move || started.elapsed().as_secs_f64())),
                    decode_rtf: 0.1,
                    beam: tinyasr::DEFAULT_BEAM,
                    low_cpu,
                },
            );
            last_voice_at = Instant::now();
            emit(LiveEvent::Subtitle {
                original: String::new(),
                translated: String::new(),
            });
            continue;
        }
        if !changed {
            continue;
        }
        let full = compose_with_prefix(&committed, has_committed, &open, &tail);
        let original = last_sentence(&full).to_string();
        if original.is_empty() || original == last_original {
            continue;
        }
        last_original = original.clone();

        // Live translation of the current sentence, throttled; the final
        // wording re-translates because the sentence text changes.
        if let Some(tr) = translator.as_mut()
            && looks_english(&original)
            && original.split_whitespace().count() >= 2
            && original != last_translated_for
            && last_translate_at.elapsed() >= Duration::from_millis(700)
        {
            last_translate_at = Instant::now();
            match tr.translate(&original) {
                Ok(fa) if !fa.is_empty() => {
                    translated = fa;
                    last_translated_for = original.clone();
                }
                Ok(_) => {}
                Err(e) => {
                    emit(LiveEvent::Error(format!("Translate: {e}")));
                    translator = None;
                }
            }
        }
        emit(LiveEvent::Subtitle {
            original,
            translated: translated.clone(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_sentence_picks_current() {
        assert_eq!(last_sentence("Hello world. How are"), "How are");
        assert_eq!(last_sentence("One sentence"), "One sentence");
        assert_eq!(last_sentence("Done! Next one here."), "Next one here.");
    }

    #[test]
    fn english_detection() {
        assert!(looks_english("the children are reading"));
        assert!(!looks_english("بچه ها کتاب می خوانند"));
        assert!(!looks_english("ok"));
    }
}

/// One-shot translation for the «ترجمه کن» command: Persian speech ->
/// English text, English speech -> Persian text. Downloads the needed
/// offline model pack on first use.
pub fn translate_text_auto(
    model: TranslationModel,
    text: &str,
    cancel: &AtomicBool,
    progress: impl FnMut(u64, u64),
) -> Result<String, String> {
    let direction = if looks_english(text) {
        translate::Direction::EnFa
    } else {
        translate::Direction::FaEn
    };
    translate::ensure_model_for(model, direction, cancel, progress)?;
    let mut tr = translate::Translator::load_for(model, direction)?;
    tr.translate(text)
}
