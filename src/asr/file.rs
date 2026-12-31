use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::common::Tier;
use symphonia::core::formats::{FormatOptions, TrackType, probe::Hint};
use symphonia::core::io::MediaSourceStream;
use symphonia_opus::OpusDecoder;
use tinyasr::{Event, Models};

use super::formatting::append_words;
use super::worker::speech_session;
use crate::audio::resample::Resampler16k;
use crate::storage::config::LanguageMode;
use tinyasr::Word;

fn language_mode_for(code: &str) -> LanguageMode {
    match code.to_ascii_lowercase().as_str() {
        "en" => LanguageMode::En,
        "fa" => LanguageMode::Fa,
        _ => LanguageMode::Auto,
    }
}

/// Output format for file transcription (CLI `--format`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OutputFormat {
    #[default]
    Txt,
    Srt,
    Vtt,
    Json,
}

impl OutputFormat {
    pub fn parse(code: &str) -> Option<Self> {
        match code.to_ascii_lowercase().as_str() {
            "txt" | "text" => Some(Self::Txt),
            "srt" => Some(Self::Srt),
            "vtt" => Some(Self::Vtt),
            "json" => Some(Self::Json),
            _ => None,
        }
    }
}

/// Transcribes `path` and returns committed words with timings, rendered in
/// `format`. `low_cpu`: mirror of the import worker (`Some` reuses its
/// default); `None` keeps the pre-fork behaviour of the worker's own default.
pub(crate) fn transcribe_with_words(
    models: &Models,
    path: &Path,
    lang: Option<&str>,
    format: OutputFormat,
    low_cpu: Option<bool>,
) -> Result<String, String> {
    let language = lang.map_or(LanguageMode::Auto, language_mode_for);
    let low_cpu = low_cpu.unwrap_or(models_low_cpu_default());
    let cancel = AtomicBool::new(false);
    let mut words: Vec<Word> = Vec::new();
    let words_out = transcribe_words(models, path, language, low_cpu, &cancel, &mut words)?;
    if words_out.is_none() {
        return Err("Recognition cancelled.".into());
    }
    Ok(match format {
        OutputFormat::Srt => format_srt(&words),
        OutputFormat::Vtt => format_vtt(&words),
        OutputFormat::Json => format_json(&words),
        OutputFormat::Txt => {
            let mut text = String::new();
            let mut has_any = false;
            append_words(&mut text, &mut has_any, &words);
            crate::asr::postprocess::apply_voice_commands(&text)
        }
    })
}

fn models_low_cpu_default() -> bool {
    // Same heuristic as the import worker: weak machines (<=4 cores) save CPU.
    super::engine::AsrCpuProfile::detect().low_cpu
}

/// Formats committed `tinyasr` words as SubRip (sequential 1-based cue numbers).
fn format_srt(words: &[Word]) -> String {
    fn stamp(t: f32) -> String {
        let ms = (t.max(0.0) * 1000.0).round() as u64;
        format!(
            "{:02}:{:02}:{:02},{:03}",
            ms / 3_600_000,
            ms / 60_000 % 60,
            ms / 1_000 % 60,
            ms % 1_000
        )
    }
    let mut out = String::new();
    for (i, w) in words.iter().enumerate() {
        // shortcut: cues can overlap on zero-length words; keep order, clamp end.
        let end = w.end.max(w.start + 0.04);
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            i + 1,
            stamp(w.start),
            stamp(end),
            w.text
        ));
    }
    out
}

fn stamp_vtt(t: f32) -> String {
    let ms = (t.max(0.0) * 1000.0).round() as u64;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1_000 % 60,
        ms % 1_000
    )
}

/// Formats committed words as WebVTT cues.
fn format_vtt(words: &[Word]) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for w in words {
        let end = w.end.max(w.start + 0.04);
        out.push_str(&format!(
            "{} --> {}\n{}\n\n",
            stamp_vtt(w.start),
            stamp_vtt(end),
            w.text
        ));
    }
    out
}

/// Formats committed words as JSON with per-word timings.
fn format_json(words: &[Word]) -> String {
    let items: Vec<serde_json::Value> = words
        .iter()
        .map(|w| {
            serde_json::json!({
                "text": w.text,
                "start": w.start,
                "end": w.end.max(w.start + 0.04),
            })
        })
        .collect();
    let mut text = String::new();
    let mut has_any = false;
    append_words(&mut text, &mut has_any, words);
    serde_json::json!({ "text": text, "words": items }).to_string()
}

fn transcribe_words(
    models: &Models,
    path: &Path,
    language: LanguageMode,
    low_cpu: bool,
    cancel: &AtomicBool,
    words: &mut Vec<Word>,
) -> Result<Option<String>, String> {
    transcribe_impl(models, path, language, low_cpu, cancel, |_| {}, Some(words))
}

pub(crate) fn transcribe(
    models: &Models,
    path: &Path,
    language: LanguageMode,
    low_cpu: bool,
    cancel: &AtomicBool,
    progress: impl Fn(u32),
) -> Result<Option<String>, String> {
    transcribe_impl(models, path, language, low_cpu, cancel, progress, None)
}

#[allow(clippy::too_many_arguments)]
fn transcribe_impl(
    models: &Models,
    path: &Path,
    language: LanguageMode,
    low_cpu: bool,
    cancel: &AtomicBool,
    progress: impl Fn(u32),
    mut words_out: Option<&mut Vec<Word>>,
) -> Result<Option<String>, String> {
    if cancel.load(Ordering::Acquire) {
        return Ok(None);
    }
    let file = File::open(path).map_err(|error| format!("Could not open file: {error}"))?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|ext| ext.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(&hint, stream, FormatOptions::default(), Default::default())
        .map_err(|error| format!("Audio file unsupported or damaged: {error}"))?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or("No audio track in this file.")?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .ok_or("Audio codec could not be determined.")?;
    let track_id = track.id;
    let start = track.start_ts.get();
    let duration = track
        .duration
        .map(|duration| duration.get())
        .filter(|&value| value > 0);
    let mut codecs = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut codecs);
    codecs.register_audio_decoder_at_tier::<OpusDecoder>(Tier::Fallback);
    let mut decoder = codecs
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|error| format!("Unsupported audio codec: {error}"))?;

    let mut session = speech_session(models, language, low_cpu);
    let mut result = String::new();
    let mut has_words = false;
    let mut accept = |events: Vec<Event>| {
        for event in events {
            if let Event::Commit(words) = event {
                append_words(&mut result, &mut has_words, &words);
                if let Some(out) = words_out.as_mut() {
                    out.extend(words);
                }
            }
        }
    };
    let mut next_notice = Instant::now();
    let mut samples = Vec::<f32>::new();
    let mut filter: Option<(u32, Resampler16k)> = None;
    while !cancel.load(Ordering::Acquire) {
        let Some(packet) = format
            .next_packet()
            .map_err(|error| format!("Could not read audio track: {error}"))?
        else {
            if let Some((_, resampler)) = &mut filter {
                progress(99);
                accept(session.push(&resampler.finish()));
                accept(session.finish());
            }
            return Ok((!cancel.load(Ordering::Acquire)).then_some(result));
        };
        if packet.track_id != track_id {
            continue;
        }
        let audio = decoder
            .decode(&packet)
            .map_err(|error| format!("Could not decode audio: {error}"))?;
        let rate = audio.spec().rate();
        let channels = audio.spec().channels().count();
        if !(1..=32).contains(&channels) || !(8_000..=384_000).contains(&rate) {
            return Err("Only 1-32 channels at 8-384 kHz are supported.".into());
        }
        if filter
            .as_ref()
            .is_some_and(|(previous, _)| *previous != rate)
            && let Some((_, mut previous)) = filter.take()
        {
            accept(session.push(&previous.finish()));
        }
        let (_, resampler) = filter.get_or_insert_with(|| (rate, Resampler16k::new(rate)));
        samples.clear();
        audio.copy_to_vec_interleaved(&mut samples);
        for sample in &mut samples {
            if !sample.is_finite() {
                *sample = 0.0;
            }
        }
        for chunk in samples.chunks((rate as usize / 25) * channels) {
            if cancel.load(Ordering::Acquire) {
                return Ok(None);
            }
            let (pcm, _) = resampler.push(chunk, channels);
            accept(session.push(&pcm));
        }

        if next_notice <= Instant::now()
            && let Some(duration) = duration
        {
            let processed = packet.pts.get().saturating_sub(start).max(0) as u64;
            let position = processed.saturating_add(packet.dur.get()).min(duration);
            progress((position.saturating_mul(99) / duration) as u32);
            next_notice = Instant::now() + Duration::from_millis(180);
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, start: f32, end: f32) -> Word {
        Word {
            text: text.into(),
            start,
            end,
            join: false,
        }
    }

    #[test]
    fn vtt_and_json_exports_carry_timings() {
        let words = [w("سلام", 0.0, 0.5), w("دنیا.", 0.5, 1.25)];
        let vtt = format_vtt(&words);
        assert!(vtt.starts_with("WEBVTT\n\n00:00:00.000 --> 00:00:00.500\nسلام"));
        assert!(vtt.contains("00:00:00.500 --> 00:00:01.250\nدنیا."));
        let json: serde_json::Value = serde_json::from_str(&format_json(&words)).unwrap();
        assert_eq!(json["text"], "سلام دنیا.");
        assert_eq!(json["words"][1]["start"], 0.5);
        assert_eq!(OutputFormat::parse("VTT"), Some(OutputFormat::Vtt));
        assert_eq!(OutputFormat::parse("docx"), None);
    }
}
