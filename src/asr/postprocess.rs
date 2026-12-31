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
    // Longest `from` phrase first, so «لوکال سنت» can map to LocalSend.
    let mut rules: Vec<(Vec<String>, &str)> = dictionary
        .iter()
        .filter(|e| !e.from.trim().is_empty())
        .map(|e| {
            (
                e.from.split_whitespace().map(normalize_token).collect(),
                e.to.as_str(),
            )
        })
        .collect();
    rules.sort_by_key(|(words, _)| std::cmp::Reverse(words.len()));
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let matched = rules.iter().find(|(words, _)| {
            !words.is_empty()
                && i + words.len() <= tokens.len()
                && words
                    .iter()
                    .enumerate()
                    .all(|(j, w)| &normalize_token(tokens[i + j]) == w)
        });
        if let Some((words, replacement)) = matched {
            let last = tokens[i + words.len() - 1];
            let word = core(last);
            let start = last.find(word).unwrap_or(0);
            out.push(format!("{}{}", replacement, &last[start + word.len()..]));
            i += words.len();
        } else {
            out.push(tokens[i].to_string());
            i += 1;
        }
    }
    out.join(" ")
}

/// English names/terms the recognizer hears inside Persian sentences and
/// writes as garbled Persian transliteration. Written back in English.
/// Persian-ized everyday words (تلگرام، اینستاگرام) are deliberately absent.
const MIXED_NAMES: &[(&[&str], &str)] = &[
    (&["لوکال", "سنت"], "LocalSend"),
    (&["لوکال", "سند"], "LocalSend"),
    (&["لوکالسند"], "LocalSend"),
    (&["چت", "جی", "پی", "تی"], "ChatGPT"),
    (&["چتجیپیتی"], "ChatGPT"),
    (&["گیت", "هاب"], "GitHub"),
    (&["گیتهاب"], "GitHub"),
    (&["وی", "اس", "کد"], "VS Code"),
    (&["ویژوال", "استودیو"], "Visual Studio"),
    (&["اندروید", "استودیو"], "Android Studio"),
    (&["مایکروسافت"], "Microsoft"),
    (&["گوگل"], "Google"),
    (&["اپل"], "Apple"),
    (&["ویندوز"], "Windows"),
    (&["لینوکس"], "Linux"),
    (&["اندروید"], "Android"),
    (&["کروم"], "Chrome"),
    (&["فایرفاکس"], "Firefox"),
    (&["یوتیوب"], "YouTube"),
    (&["توییتر"], "Twitter"),
    (&["لینکدین"], "LinkedIn"),
    (&["دیسکورد"], "Discord"),
    (&["اسپاتیفای"], "Spotify"),
    (&["نتفلیکس"], "Netflix"),
    (&["آمازون"], "Amazon"),
    (&["تسلا"], "Tesla"),
    (&["اوپن", "ای", "آی"], "OpenAI"),
    (&["کلود"], "Claude"),
    (&["جمنای"], "Gemini"),
    (&["پایتون"], "Python"),
    (&["جاوا", "اسکریپت"], "JavaScript"),
    (&["تایپ", "اسکریپت"], "TypeScript"),
    (&["ری‌اکت"], "React"),
    (&["ریاکت"], "React"),
    (&["داکر"], "Docker"),
    (&["کوبرنتیز"], "Kubernetes"),
    (&["فیگما"], "Figma"),
    (&["نوشن"], "Notion"),
    (&["اسلک"], "Slack"),
    (&["زوم"], "Zoom"),
    (&["فتوشاپ"], "Photoshop"),
    (&["بلندر"], "Blender"),
    (&["استیم"], "Steam"),
    // Already-Latin but mis-cased by the recognizer.
    (&["github"], "GitHub"),
    (&["chatgpt"], "ChatGPT"),
    (&["localsend"], "LocalSend"),
    (&["youtube"], "YouTube"),
    (&["linkedin"], "LinkedIn"),
    (&["openai"], "OpenAI"),
    (&["javascript"], "JavaScript"),
    (&["typescript"], "TypeScript"),
    (&["vscode"], "VS Code"),
];

fn normalize_token(token: &str) -> String {
    core(token)
        .chars()
        .map(|c| match c {
            'ي' => 'ی',
            'ك' => 'ک',
            c => c,
        })
        .collect::<String>()
        .to_lowercase()
}

/// Rewrites known English names inside (mostly Persian) text to their
/// English spelling, longest phrase first, keeping attached punctuation.
pub fn apply_mixed_names(text: &str) -> String {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let matched = MIXED_NAMES
            .iter()
            .filter(|(words, _)| i + words.len() <= tokens.len())
            .filter(|(words, _)| {
                words
                    .iter()
                    .enumerate()
                    .all(|(j, w)| normalize_token(tokens[i + j]) == normalize_token(w))
            })
            .max_by_key(|(words, _)| words.len());
        if let Some((words, replacement)) = matched {
            // Preserve punctuation attached to the last matched token.
            let last = tokens[i + words.len() - 1];
            let word = core(last);
            let start = last.find(word).unwrap_or(0);
            out.push(format!(
                "{}{}{}",
                &tokens[i][..tokens[i].find(core(tokens[i])).unwrap_or(0)],
                replacement,
                &last[start + word.len()..]
            ));
            i += words.len();
        } else {
            out.push(tokens[i].to_string());
            i += 1;
        }
    }
    out.join(" ")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PostprocessOptions {
    pub punctuation_commands: bool,
    pub personal_dictionary: bool,
    pub mixed_language_names: bool,
}

impl Default for PostprocessOptions {
    fn default() -> Self {
        Self {
            punctuation_commands: true,
            personal_dictionary: true,
            mixed_language_names: true,
        }
    }
}

/// Full final-text pipeline: voice commands, personal dictionary (so a user
/// rule wins), then built-in English-name restoration for mixed dictation.
/// Each stage is individually switchable in Settings.
pub fn postprocess_with_options(
    text: &str,
    dictionary: &[DictionaryEntry],
    options: PostprocessOptions,
) -> String {
    let mut out = if options.punctuation_commands {
        apply_voice_commands(text)
    } else {
        text.to_string()
    };
    if options.personal_dictionary {
        out = apply_dictionary(&out, dictionary);
    }
    if options.mixed_language_names {
        out = apply_mixed_names(&out);
    }
    out
}

pub fn postprocess(text: &str, dictionary: &[DictionaryEntry]) -> String {
    postprocess_with_options(text, dictionary, PostprocessOptions::default())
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
    fn english_names_inside_persian_become_english() {
        assert_eq!(
            postprocess("فایل رو با لوکال سنت فرستادم", &[]),
            "فایل رو با LocalSend فرستادم"
        );
        assert_eq!(
            postprocess("کد رو توی گیت هاب گذاشتم و با چت جی پی تی چک کردم", &[]),
            "کد رو توی GitHub گذاشتم و با ChatGPT چک کردم"
        );
        assert_eq!(postprocess("github رو باز کن", &[]), "GitHub رو باز کن");
        assert_eq!(postprocess("سلام چطوری", &[]), "سلام چطوری");
    }

    #[test]
    fn dictionary_supports_multi_word_phrases() {
        let dict = vec![DictionaryEntry {
            from: "اسم خاص من".into(),
            to: "MyName".into(),
        }];
        assert_eq!(
            apply_dictionary("این اسم خاص من هست", &dict),
            "این MyName هست"
        );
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
