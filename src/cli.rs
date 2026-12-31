//! `transcribe <file> [--lang fa|en|auto] [--srt]` — offline file transcription.
//!
//! Runs before any GUI/single-instance logic so the CLI works headless and
//! stays usable while a GUI instance is already running.

use std::path::PathBuf;

use crate::asr::engine::AsrEngine;
use crate::asr::file::OutputFormat;

/// `--version` / `-V` / `version`: print `dictor-fa <version>` and exit 0
/// (brief §9 build loop). Checked before single-instance/GUI logic.
pub fn parse_version_args(argv: &[String]) -> bool {
    matches!(
        argv.get(1).map(String::as_str),
        Some("--version" | "-V" | "version")
    )
}

pub fn print_version() {
    println!("dictor-fa {}", crate::update::current_version());
}

pub struct TranscribeArgs {
    pub path: PathBuf,
    pub lang: Option<String>,
    pub format: OutputFormat,
}

/// Parses `transcribe <file> [--lang <code>] [--srt]`; `None` = not a CLI call.
pub fn parse_transcribe_args(argv: &[String]) -> Option<Result<TranscribeArgs, String>> {
    if argv.get(1).is_none_or(|s| s != "transcribe") {
        return None;
    }
    let mut path: Option<PathBuf> = None;
    let mut lang: Option<String> = None;
    let mut format = OutputFormat::Txt;
    let rest: Vec<&String> = argv.iter().skip(2).collect();
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--srt" => {
                format = OutputFormat::Srt;
                i += 1;
            }
            "--format" => {
                i += 1;
                let Some(code) = rest.get(i) else {
                    return Some(Err(
                        "transcribe: --format needs a value (txt|srt|vtt|json)".into()
                    ));
                };
                let Some(parsed) = OutputFormat::parse(code) else {
                    return Some(Err(
                        "transcribe: --format must be txt, srt, vtt or json".into()
                    ));
                };
                format = parsed;
                i += 1;
            }
            "--lang" => {
                i += 1;
                let Some(code) = rest.get(i) else {
                    return Some(Err("transcribe: --lang needs a value (fa|en|auto)".into()));
                };
                lang = Some((*code).clone());
                i += 1;
            }
            other if other.starts_with("--") => {
                return Some(Err(format!("transcribe: unknown flag {other}")));
            }
            other => {
                if path.is_some() {
                    return Some(Err("transcribe: only one input file".into()));
                }
                path = Some(PathBuf::from(other));
                i += 1;
            }
        }
    }
    let Some(path) = path else {
        return Some(Err(
            "usage: rasa transcribe <file> [--lang fa|en|auto] [--format txt|srt|vtt|json]".into(),
        ));
    };
    if let Some(l) = lang.as_deref()
        && !matches!(l.to_ascii_lowercase().as_str(), "fa" | "en" | "auto")
    {
        return Some(Err("transcribe: --lang must be fa, en or auto".into()));
    }
    Some(Ok(TranscribeArgs { path, lang, format }))
}

/// Loads the embedded models, transcribes, prints to stdout. Returns exit code.
pub fn run_transcribe(args: TranscribeArgs) -> i32 {
    let engine = match AsrEngine::load_embedded() {
        Ok(e) => e,
        Err(err) => {
            eprintln!("transcribe: {err}");
            return 1;
        }
    };
    match crate::asr::transcribe_with_words(
        engine.models(),
        &args.path,
        args.lang.as_deref(),
        args.format,
        None,
    ) {
        Ok(text) => {
            // Write without panicking on a closed pipe (EPIPE): a downstream
            // `head`/closed pwsh pipe must not crash the CLI (CI caught this).
            use std::io::Write;
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(text.as_bytes());
            if args.format == OutputFormat::Txt && !text.ends_with('\n') {
                let _ = out.write_all(b"\n");
            }
            0
        }
        Err(err) => {
            eprintln!("transcribe: {err}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn non_transcribe_argv_is_not_a_cli_call() {
        assert!(parse_transcribe_args(&argv(&["dictor"])).is_none());
        assert!(parse_transcribe_args(&argv(&["dictor", "--apply-update"])).is_none());
    }

    #[test]
    fn parses_file_lang_and_srt() {
        let args = parse_transcribe_args(&argv(&[
            "dictor",
            "transcribe",
            "sample.m4a",
            "--lang",
            "fa",
            "--srt",
        ]))
        .expect("cli call")
        .expect("valid args");
        assert_eq!(args.path, PathBuf::from("sample.m4a"));
        assert_eq!(args.lang.as_deref(), Some("fa"));
        assert_eq!(args.format, OutputFormat::Srt);
    }

    #[test]
    fn rejects_missing_file_and_bad_lang() {
        assert!(
            parse_transcribe_args(&argv(&["dictor", "transcribe"]))
                .expect("cli call")
                .is_err()
        );
        assert!(
            parse_transcribe_args(&argv(&["dictor", "transcribe", "a.wav", "--lang", "ru"]))
                .expect("cli call")
                .is_err()
        );
    }
}
