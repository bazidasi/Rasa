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
    /// Persian half-spaces (نیم‌فاصله) + spoken numbers as Persian digits.
    pub persian_formatting: bool,
    /// «ایموجی قلب» / "heart emoji" -> ❤️.
    pub voice_emoji: bool,
}

impl Default for PostprocessOptions {
    fn default() -> Self {
        Self {
            punctuation_commands: true,
            personal_dictionary: true,
            mixed_language_names: true,
            persian_formatting: true,
            voice_emoji: true,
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
    if options.voice_emoji {
        out = apply_voice_emoji(&out);
    }
    if options.persian_formatting {
        out = apply_persian_formatting(&out);
    }
    out
}

/// Snippet expansion: when the *whole* utterance matches a snippet
/// trigger, it expands to the snippet text verbatim (no formatting).
pub fn apply_snippet(text: &str, snippets: &[DictionaryEntry]) -> Option<String> {
    let heard: Vec<String> = text.split_whitespace().map(normalize_token).collect();
    if heard.is_empty() {
        return None;
    }
    snippets
        .iter()
        .find(|e| {
            !e.from.trim().is_empty()
                && e.from.split_whitespace().map(normalize_token).collect::<Vec<_>>() == heard
        })
        .map(|e| e.to.clone())
}

// ---------------------------------------------------------------------
// Voice emoji (clean-room list; «ایموجی قلب» / "heart emoji" -> ❤️)

const EMOJI: &[(&[&str], &str)] = &[
    (&["قلب"], "❤️"), (&["heart"], "❤️"),
    (&["خنده"], "😂"), (&["laugh"], "😂"), (&["laughing"], "😂"),
    (&["لبخند"], "😊"), (&["smile"], "😊"),
    (&["گریه"], "😢"), (&["cry"], "😢"), (&["crying"], "😢"),
    (&["عصبانی"], "😠"), (&["angry"], "😠"),
    (&["تعجب"], "😮"), (&["surprised"], "😮"),
    (&["خواب"], "😴"), (&["sleepy"], "😴"),
    (&["چشمک"], "😉"), (&["wink"], "😉"),
    (&["بوس"], "😘"), (&["kiss"], "😘"),
    (&["آتش"], "🔥"), (&["fire"], "🔥"),
    (&["ستاره"], "⭐"), (&["star"], "⭐"),
    (&["گل"], "🌹"), (&["flower"], "🌹"), (&["rose"], "🌹"),
    (&["کیک"], "🎂"), (&["cake"], "🎂"),
    (&["قهوه"], "☕"), (&["coffee"], "☕"),
    (&["چای"], "🍵"), (&["tea"], "🍵"),
    (&["گربه"], "🐱"), (&["cat"], "🐱"),
    (&["سگ"], "🐶"), (&["dog"], "🐶"),
    (&["خورشید"], "☀️"), (&["sun"], "☀️"),
    (&["ماه"], "🌙"), (&["moon"], "🌙"),
    (&["باران"], "🌧️"), (&["rain"], "🌧️"),
    (&["برف"], "❄️"), (&["snow"], "❄️"),
    (&["موسیقی"], "🎵"), (&["music"], "🎵"),
    (&["کتاب"], "📚"), (&["book"], "📚"),
    (&["پول"], "💰"), (&["money"], "💰"),
    (&["ماشین"], "🚗"), (&["car"], "🚗"),
    (&["هواپیما"], "✈️"), (&["plane"], "✈️"),
    (&["دست"], "👋"), (&["wave"], "👋"),
    (&["لایک"], "👍"), (&["like"], "👍"), (&["thumbs", "up"], "👍"),
    (&["دیسلایک"], "👎"), (&["thumbs", "down"], "👎"),
    (&["دعا"], "🙏"), (&["pray"], "🙏"),
    (&["دست", "زدن"], "👏"), (&["clap"], "👏"),
    (&["فکر"], "🤔"), (&["thinking"], "🤔"),
    (&["چشم"], "👀"), (&["eyes"], "👀"),
    (&["مغز"], "🧠"), (&["brain"], "🧠"),
    (&["راکت"], "🚀"), (&["rocket"], "🚀"),
    (&["چراغ"], "💡"), (&["idea"], "💡"),
    (&["تیک"], "✅"), (&["check"], "✅"),
    (&["ضربدر"], "❌"), (&["cross"], "❌"),
    (&["ساعت"], "⏰"), (&["clock"], "⏰"),
    (&["تلفن"], "📞"), (&["phone"], "📞"),
    (&["نامه"], "✉️"), (&["mail"], "✉️"),
    (&["هدیه"], "🎁"), (&["gift"], "🎁"),
    (&["جشن"], "🎉"), (&["party"], "🎉"),
];

/// «ایموجی قلب» / «قلب ایموجی» / "heart emoji" / "emoji heart" -> ❤️.
pub fn apply_voice_emoji(text: &str) -> String {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let norm = |t: &str| normalize_token(t);
        let marker = |t: &str| matches!(norm(t).as_str(), "ایموجی" | "emoji");
        // Marker before or after the emoji name.
        let mut matched: Option<(usize, &str)> = None;
        if marker(tokens[i]) && i + 1 < tokens.len() {
            for (words, glyph) in EMOJI {
                if i + 1 + words.len() <= tokens.len()
                    && words.iter().enumerate().all(|(j, w)| norm(tokens[i + 1 + j]) == *w)
                {
                    matched = Some((1 + words.len(), glyph));
                    break;
                }
            }
        }
        if matched.is_none() {
            for (words, glyph) in EMOJI {
                let end = i + words.len();
                if end < tokens.len()
                    && marker(tokens[end])
                    && words.iter().enumerate().all(|(j, w)| norm(tokens[i + j]) == *w)
                {
                    matched = Some((words.len() + 1, glyph));
                    break;
                }
            }
        }
        if let Some((len, glyph)) = matched {
            let last = tokens[i + len - 1];
            let word = core(last);
            let start = last.find(word).unwrap_or(0);
            out.push(format!("{}{}", glyph, &last[start + word.len()..]));
            i += len;
        } else {
            out.push(tokens[i].to_string());
            i += 1;
        }
    }
    out.join(" ")
}

// ---------------------------------------------------------------------
// Persian formatting: half-spaces + spoken numbers as Persian digits.

const ZWNJ: char = '\u{200c}';

fn is_persian_word(w: &str) -> bool {
    w.chars().any(|c| ('\u{0600}'..='\u{06ff}').contains(&c))
}

/// Joins «می روم» -> «می‌روم», «کتاب ها» -> «کتاب‌ها», «بزرگ تر» ->
/// «بزرگ‌تر» and similar common forms with a half-space (ZWNJ).
pub fn apply_half_spaces(text: &str) -> String {
    const PREFIXES: &[&str] = &["می", "نمی"];
    const SUFFIXES: &[&str] = &[
        "ها", "های", "هایی", "تر", "ترین", "ام", "ای", "ایم", "اید", "اند",
    ];
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let cur = normalize_token(tokens[i]);
        // Prefix + verb: می روم / نمی دانم (also already-joined می‌روم).
        if PREFIXES.contains(&cur.as_str())
            && i + 1 < tokens.len()
            && is_persian_word(tokens[i + 1])
            && !SUFFIXES.contains(&normalize_token(tokens[i + 1]).as_str())
        {
            out.push(format!("{}{}{}", tokens[i], ZWNJ, tokens[i + 1]));
            i += 2;
            continue;
        }
        // Word + suffix: کتاب ها / بزرگ تر. Only after a Persian word,
        // and never for a lone suffix at the start.
        if SUFFIXES.contains(&cur.as_str())
            && let Some(prev) = out.last_mut()
            && is_persian_word(prev)
            && !prev.ends_with(ZWNJ)
            && prev.chars().last().is_some_and(|c| c.is_alphabetic())
        {
            prev.push(ZWNJ);
            prev.push_str(tokens[i]);
            i += 1;
            continue;
        }
        out.push(tokens[i].to_string());
        i += 1;
    }
    out.join(" ")
}

fn persian_number_word(w: &str) -> Option<(i64, u8)> {
    // (value, rank): 0 unit/teen, 1 ten, 2 hundred, 3 thousand, 4 million.
    Some(match w {
        "صفر" => (0, 0),
        "یک" => (1, 0), "دو" => (2, 0), "سه" => (3, 0), "چهار" => (4, 0),
        "پنج" => (5, 0), "شش" => (6, 0), "هفت" => (7, 0), "هشت" => (8, 0),
        "نه" => (9, 0), "ده" => (10, 0), "یازده" => (11, 0), "دوازده" => (12, 0),
        "سیزده" => (13, 0), "چهارده" => (14, 0), "پانزده" => (15, 0),
        "شانزده" => (16, 0), "هفده" => (17, 0), "هجده" => (18, 0),
        "نوزده" => (19, 0),
        "بیست" => (20, 1), "سی" => (30, 1), "چهل" => (40, 1),
        "پنجاه" => (50, 1), "شصت" => (60, 1), "هفتاد" => (70, 1),
        "هشتاد" => (80, 1), "نود" => (90, 1),
        "صد" => (100, 2), "یکصد" => (100, 2), "دویست" => (200, 2),
        "سیصد" => (300, 2), "چهارصد" => (400, 2), "پانصد" => (500, 2),
        "ششصد" => (600, 2), "هفتصد" => (700, 2), "هشتصد" => (800, 2),
        "نهصد" => (900, 2),
        "هزار" => (1_000, 3),
        "میلیون" => (1_000_000, 4),
        _ => return None,
    })
}

fn to_persian_digits(n: i64) -> String {
    n.to_string()
        .chars()
        .map(|c| match c {
            '0'..='9' => char::from_u32('۰' as u32 + (c as u32 - '0' as u32)).unwrap(),
            c => c,
        })
        .collect()
}

/// «بیست و سه» -> «۲۳», «دو هزار و پانصد» -> «۲۵۰۰». A lone «یک» stays a
/// word («یک کتاب»), and a run of single digits («صفر نه یک دو» — a
/// phone number) stays Latin digits without spaces.
pub fn apply_persian_numbers(text: &str) -> String {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        // Collect a maximal number phrase: word (و word)*.
        let mut j = i;
        let mut parts: Vec<(i64, u8)> = Vec::new();
        while j < tokens.len() {
            let w = normalize_token(tokens[j]);
            if let Some(v) = persian_number_word(&w) {
                parts.push(v);
                j += 1;
                // Optional «و» between number words.
                if j + 1 < tokens.len()
                    && normalize_token(tokens[j]) == "و"
                    && persian_number_word(&normalize_token(tokens[j + 1])).is_some()
                {
                    j += 1;
                } else if j < tokens.len()
                    && persian_number_word(&normalize_token(tokens[j])).is_some()
                {
                    // Adjacent without «و»: «دو هزار», «بیست سه».
                    continue;
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        if parts.is_empty() {
            out.push(tokens[i].to_string());
            i += 1;
            continue;
        }
        // Phone-like: 4+ single digits in a row -> Latin, no spaces.
        if parts.len() >= 4 && parts.iter().all(|(v, r)| *r == 0 && *v < 10) {
            let digits: String = parts.iter().map(|(v, _)| v.to_string()).collect();
            out.push(digits);
            i = j;
            continue;
        }
        // Lone «یک» is usually the article, not the number 1.
        if parts.len() == 1 && parts[0].0 == 1 {
            out.push(tokens[i].to_string());
            i += 1;
            continue;
        }
        // Compose: هزار/میلیون multiply the group before them.
        let mut total: i64 = 0;
        let mut group: i64 = 0;
        for (value, rank) in &parts {
            match rank {
                3 | 4 => {
                    total += if group == 0 { *value } else { group * value };
                    group = 0;
                }
                _ => group += value,
            }
        }
        total += group;
        // Preserve punctuation attached to the last number token.
        let last = tokens[j - 1];
        let word = core(last);
        let start = last.find(word).unwrap_or(0);
        out.push(format!(
            "{}{}",
            to_persian_digits(total),
            &last[start + word.len()..]
        ));
        i = j;
    }
    out.join(" ")
}

/// Half-spaces first (so «می روم» joins), then spoken numbers.
pub fn apply_persian_formatting(text: &str) -> String {
    if !is_persian_word(text) {
        return text.to_string();
    }
    apply_persian_numbers(&apply_half_spaces(text))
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
    fn half_spaces_join_prefixes_and_suffixes() {
        assert_eq!(apply_half_spaces("می روم و کتاب ها را می خوانم"), "می‌روم و کتاب‌ها را می‌خوانم");
        assert_eq!(apply_half_spaces("بزرگ تر و نمی دانم"), "بزرگ‌تر و نمی‌دانم");
        assert_eq!(apply_half_spaces("hello world"), "hello world");
    }

    #[test]
    fn spoken_numbers_become_persian_digits() {
        assert_eq!(apply_persian_numbers("بیست و سه نفر"), "۲۳ نفر");
        assert_eq!(apply_persian_numbers("دو هزار و پانصد تومان"), "۲۵۰۰ تومان");
        assert_eq!(apply_persian_numbers("یک کتاب و دو دفتر"), "یک کتاب و ۲ دفتر");
        assert_eq!(apply_persian_numbers("صفر نه یک دو سه"), "09123");
    }

    #[test]
    fn voice_emoji_both_orders_and_languages() {
        assert_eq!(apply_voice_emoji("ایموجی قلب"), "❤️");
        assert_eq!(apply_voice_emoji("قلب ایموجی"), "❤️");
        assert_eq!(apply_voice_emoji("heart emoji"), "❤️");
        assert_eq!(apply_voice_emoji("سلام ایموجی خنده"), "سلام 😂");
        assert_eq!(apply_voice_emoji("قلب من"), "قلب من");
    }

    #[test]
    fn snippet_expands_only_on_whole_utterance() {
        let snips = vec![DictionaryEntry {
            from: "امضا".into(),
            to: "با احترام، فرامرز".into(),
        }];
        assert_eq!(apply_snippet("امضا", &snips).as_deref(), Some("با احترام، فرامرز"));
        assert_eq!(apply_snippet("امضا کن", &snips), None);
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
