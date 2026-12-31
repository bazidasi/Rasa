//! Post-processing of final dictation text: Persian/English voice commands
//! («ویرگول», "new line", ...) and the user's personal dictionary replacements.
//!
//! Applied to the *final* text only, never to live partials, so the overlay
//! keeps showing what was actually heard.

use serde::{Deserialize, Serialize};

/// One personal-dictionary rule: heard `from` is written as `to`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DictionaryEntry {
    pub from: String,
    pub to: String,
}

/// Spoken punctuation / layout commands, longest first so multi-word
/// commands win over their first word.
const COMMANDS: &[(&[&str], &str)] = &[
    (&["پاراگراف", "جدید"], "\n\n"),
    (&["خط", "جدید"], "\n"),
    (&["علامت", "سوال"], "؟"),
    (&["علامت", "تعجب"], "!"),
    (&["نقطه", "ویرگول"], "؛"),
    (&["دو", "نقطه"], ":"),
    (&["پرانتز", "باز"], " ("),
    (&["پرانتز", "بسته"], ")"),
    (&["ویرگول"], "،"),
    (&["نقطه"], "."),
    (&["new", "paragraph"], "\n\n"),
    (&["new", "line"], "\n"),
    (&["question", "mark"], "?"),
    (&["exclamation", "mark"], "!"),
    (&["full", "stop"], "."),
    (&["semicolon"], ";"),
    (&["comma"], ","),
    (&["period"], "."),
    (&["colon"], ":"),
];

/// Strips punctuation the recognizer may have attached to a spoken command
/// word («ویرگول،» / "comma.") so the command itself can match.
fn core(token: &str) -> &str {
    token.trim_matches(|c: char| {
        matches!(
            c,
            '.' | ',' | '،' | '؛' | ';' | ':' | '?' | '؟' | '!' | '…' | '"' | '«' | '»' | '(' | ')'
        )
    })
}

/// Replaces spoken commands with the punctuation/layout they name.
/// Punctuation attaches to the previous word; a command at the very start
/// (nothing before it) is kept as plain text instead of emitting a stray mark.
pub fn apply_voice_commands(text: &str) -> String {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < tokens.len() {
        let matched = COMMANDS.iter().find(|(words, _)| {
            i + words.len() <= tokens.len()
                && words
                    .iter()
                    .enumerate()
                    .all(|(j, w)| core(tokens[i + j]).eq_ignore_ascii_case(w))
        });
        if let Some((words, mark)) = matched {
            if out.trim().is_empty() && !mark.starts_with('\n') {
                // Nothing to attach punctuation to: keep the spoken words.
                for w in &tokens[i..i + words.len()] {
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    out.push_str(w);
                }
            } else if mark.starts_with('\n') || *mark == ")" || *mark == " (" {
                out.push_str(mark);
            } else {
                // Attach to the previous word, replacing a trailing mark the
                // recognizer already wrote («سلام. ویرگول» -> «سلام،»).
                let trimmed = out.trim_end_matches(['.', ',', '،', '؛', ';', ':', '?', '؟', '!']);
                out.truncate(trimmed.len());
                out.push_str(mark);
            }
            i += words.len();
            continue;
        }
        if !out.is_empty() && !out.ends_with(['\n', '(']) {
            out.push(' ');
        }
        out.push_str(tokens[i]);
        i += 1;
    }
    out.trim().to_string()
}

/// Applies personal-dictionary replacements to whole tokens (punctuation
/// attached to a token is preserved). Case-insensitive for Latin text.
pub fn apply_dictionary(text: &str, dictionary: &[DictionaryEntry]) -> String {
    if dictionary.is_empty() {
        return text.to_string();
    }
    text.split_whitespace()
        .map(|token| {
            let word = core(token);
            match dictionary
                .iter()
                .find(|e| !e.from.is_empty() && word.eq_ignore_ascii_case(e.from.trim()))
            {
                Some(entry) => {
                    // Keep leading/trailing punctuation around the replacement.
                    let start = token.find(word).unwrap_or(0);
                    format!(
                        "{}{}{}",
                        &token[..start],
                        entry.to,
                        &token[start + word.len()..]
                    )
                }
                None => token.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Full final-text pipeline: voice commands first, then dictionary, so a
/// dictionary rule can still fix a name next to spoken punctuation.
pub fn postprocess(text: &str, dictionary: &[DictionaryEntry]) -> String {
    apply_dictionary(&apply_voice_commands(text), dictionary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persian_voice_commands_become_punctuation() {
        assert_eq!(
            apply_voice_commands("سلام ویرگول چطوری علامت سوال"),
            "سلام، چطوری؟"
        );
        assert_eq!(
            apply_voice_commands("خط اول خط جدید خط دوم نقطه"),
            "خط اول\nخط دوم."
        );
        assert_eq!(apply_voice_commands("یک پاراگراف جدید دو"), "یک\n\nدو");
    }

    #[test]
    fn english_voice_commands_become_punctuation() {
        assert_eq!(
            apply_voice_commands("hello comma how are you question mark"),
            "hello, how are you?"
        );
        assert_eq!(apply_voice_commands("one new line two"), "one\ntwo");
    }

    #[test]
    fn command_words_inside_other_words_are_untouched() {
        assert_eq!(apply_voice_commands("نقطه‌چین قشنگه"), "نقطه‌چین قشنگه");
        assert_eq!(apply_voice_commands("the periodical"), "the periodical");
    }

    #[test]
    fn leading_command_is_kept_as_text() {
        assert_eq!(apply_voice_commands("ویرگول یعنی چی"), "ویرگول یعنی چی");
    }

    #[test]
    fn dictionary_replaces_whole_tokens_keeping_punctuation() {
        let dict = vec![DictionaryEntry {
            from: "فرامرز".into(),
            to: "Faramarz".into(),
        }];
        assert_eq!(
            apply_dictionary("سلام فرامرز، خوبی؟", &dict),
            "سلام Faramarz، خوبی؟"
        );
        assert_eq!(apply_dictionary("فرامرزی", &dict), "فرامرزی");
    }

    #[test]
    fn postprocess_runs_commands_then_dictionary() {
        let dict = vec![DictionaryEntry {
            from: "رسا".into(),
            to: "Rasa".into(),
        }];
        assert_eq!(
            postprocess("رسا ویرگول تایپ صوتی", &dict),
            "Rasa، تایپ صوتی"
        );
    }
}
