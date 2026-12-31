//! Pure parser: final dictation text -> optional control command.
//! No OS calls here, so every phrase is unit-testable on any platform.

/// One executable voice-control action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControlCommand {
    /// Launch an app by spoken name (resolved to a known executable when
    /// possible, otherwise passed through if it looks like a program name).
    OpenApp(String),
    /// Click/invoke a named on-screen control («ارسال رو بزن»). Resolved
    /// against the foreground window's UI Automation tree on Windows.
    ClickControl(String),
    ScrollDown,
    ScrollUp,
    PageDown,
    PageUp,
    Copy,
    Paste,
    Cut,
    SelectAll,
    Undo,
    Redo,
    Save,
    Find,
    DeleteWord,
    DeleteSentence,
    Enter,
    Escape,
    Tab,
    CloseWindow,
    MinimizeWindow,
    MaximizeWindow,
    NextWindow,
    ShowDesktop,
    VolumeUp,
    VolumeDown,
    Mute,
}

impl ControlCommand {
    /// Short human label for the overlay / history.
    pub fn label(&self) -> String {
        match self {
            ControlCommand::OpenApp(app) => format!("▶ {app}"),
            ControlCommand::ClickControl(name) => format!("🖱 {name}"),
            ControlCommand::ScrollDown => "⬇ اسکرول".into(),
            ControlCommand::ScrollUp => "⬆ اسکرول".into(),
            ControlCommand::PageDown => "⬇ صفحه".into(),
            ControlCommand::PageUp => "⬆ صفحه".into(),
            ControlCommand::Copy => "⧉ کپی".into(),
            ControlCommand::Paste => "⧉ پیست".into(),
            ControlCommand::Cut => "✂ کات".into(),
            ControlCommand::SelectAll => "☰ انتخاب همه".into(),
            ControlCommand::Undo => "↩ برگردون".into(),
            ControlCommand::Redo => "↪ دوباره".into(),
            ControlCommand::Save => "💾 ذخیره".into(),
            ControlCommand::Find => "🔍 جستجو".into(),
            ControlCommand::DeleteWord => "⌫ حذف کلمه".into(),
            ControlCommand::DeleteSentence => "⌫ حذف جمله".into(),
            ControlCommand::Enter => "⏎ اینتر".into(),
            ControlCommand::Escape => "⎋ اسکیپ".into(),
            ControlCommand::Tab => "⇥ تب".into(),
            ControlCommand::CloseWindow => "✕ بستن پنجره".into(),
            ControlCommand::MinimizeWindow => "— کوچیک کردن پنجره".into(),
            ControlCommand::MaximizeWindow => "▢ بزرگ کردن پنجره".into(),
            ControlCommand::NextWindow => "⇄ پنجره بعدی".into(),
            ControlCommand::ShowDesktop => "🖥 دسکتاپ".into(),
            ControlCommand::VolumeUp => "🔊 صدا بیشتر".into(),
            ControlCommand::VolumeDown => "🔉 صدا کمتر".into(),
            ControlCommand::Mute => "🔇 بی‌صدا".into(),
        }
    }
}

/// Normalizes recognizer output for command matching: Arabic-script variants
/// fold to Persian, ZWNJ becomes a space, punctuation is dropped, Latin is
/// lower-cased.
pub(crate) fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            'ي' => out.push('ی'),
            'ك' => out.push('ک'),
            'ة' => out.push('ه'),
            '\u{200c}' | '\u{200d}' => out.push(' '),
            '.' | ',' | '،' | '؛' | ';' | ':' | '?' | '؟' | '!' | '…' | '"' | '«' | '»' | '('
            | ')' => {}
            _ => out.extend(c.to_lowercase()),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Spoken app names (Persian + English) -> canonical launch target.
/// The executor maps the canonical name per-OS (exe name / macOS app name).
const KNOWN_APPS: &[(&[&str], &str)] = &[
    (&["مرورگر", "browser"], "browser"),
    (&["کروم", "chrome", "گوگل کروم"], "chrome"),
    (&["فایرفاکس", "firefox"], "firefox"),
    (&["اج", "edge", "مایکروسافت اج"], "edge"),
    (&["ماشین حساب", "calculator"], "calculator"),
    (&["نوت پد", "notepad", "دفترچه"], "notepad"),
    (
        &["فایل اکسپلورر", "explorer", "اکسپلورر", "فایل ها"],
        "explorer",
    ),
    (&["تنظیمات", "settings"], "settings"),
    (&["تلگرام", "telegram"], "telegram"),
    (&["واتساپ", "whatsapp"], "whatsapp"),
    (
        &["وی اس کد", "vs code", "vscode", "ویژوال استودیو کد"],
        "vscode",
    ),
    (&["ورد", "word"], "word"),
    (&["اکسل", "excel"], "excel"),
    (&["پاورپوینت", "powerpoint"], "powerpoint"),
    (&["پینت", "paint"], "paint"),
    (
        &["ترمینال", "terminal", "cmd", "پاورشل", "powershell"],
        "terminal",
    ),
    (&["اسپاتیفای", "spotify"], "spotify"),
    (&["پخش کننده", "media player"], "mediaplayer"),
    (&["تسک منیجر", "task manager"], "taskmanager"),
    // Two-part / compound names: recognizer often splits them or hears the
    // Persian pronunciation («لوکال سنت» for LocalSend).
    (
        &[
            "localsend",
            "local send",
            "لوکال سند",
            "لوکال سنت",
            "لوکال‌ سند",
        ],
        "localsend",
    ),
    (&["visual studio", "ویژوال استودیو"], "visualstudio"),
    (
        &["microsoft teams", "teams", "مایکروسافت تیمز", "تیمز"],
        "teams",
    ),
    (&["google drive", "گوگل درایو"], "googledrive"),
    (&["google docs", "گوگل داکس"], "googledocs"),
    (&["android studio", "اندروید استودیو"], "androidstudio"),
    (&["obs studio", "obs", "او بی اس"], "obs"),
    (&["vlc", "وی ال سی"], "vlc"),
    (&["winrar", "وین رر", "وینرر"], "winrar"),
    (&["7 zip", "7zip", "سون زیپ"], "7zip"),
    (&["discord", "دیسکورد"], "discord"),
    (&["slack", "اسلک"], "slack"),
    (&["zoom", "زوم"], "zoom"),
    (&["notion", "نوشن"], "notion"),
    (&["figma", "فیگما"], "figma"),
    (&["photoshop", "فتوشاپ"], "photoshop"),
    (&["illustrator", "ایلاستریتور"], "illustrator"),
    (&["premiere", "پریمیر"], "premiere"),
    (
        &["after effects", "افتر افکتس", "افتر افکت"],
        "aftereffects",
    ),
    (&["blender", "بلندر"], "blender"),
    (&["steam", "استیم"], "steam"),
    (&["spotify", "اسپاتیفای"], "spotify"),
    (&["signal", "سیگنال"], "signal"),
    (&["skype", "اسکایپ"], "skype"),
    (&["outlook", "اوتلوک"], "outlook"),
    (&["onenote", "one note", "وان نوت"], "onenote"),
    (&["power toys", "powertoys", "پاور تویز"], "powertoys"),
    (&["windows terminal", "ویندوز ترمینال"], "terminal"),
    (&["control panel", "کنترل پنل"], "controlpanel"),
    (&["snipping tool", "اسنیپینگ تول"], "snippingtool"),
];

fn resolve_app(spoken: &str) -> Option<String> {
    // Space-insensitive: «local send», «localsend» and «لوکال‌سند» all match.
    let squashed: String = spoken.chars().filter(|c| *c != ' ').collect();
    for (names, canonical) in KNOWN_APPS {
        if names.iter().any(|n| {
            let n = normalize(n);
            n == spoken || n.replace(' ', "") == squashed
        }) {
            return Some((*canonical).to_string());
        }
    }
    // Unknown app: only pass through a plain program name (no paths, no
    // shell metacharacters) so a misheard sentence can never run a command.
    let plain = !spoken.is_empty()
        && spoken.len() <= 40
        && spoken
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'));
    plain.then(|| spoken.replace(' ', ""))
}

/// Exact whole-utterance phrases. Order does not matter (exact match), but
/// longer variants are listed beside their short forms for readability.
const PHRASES: &[(&[&str], ControlCommand)] = &[
    (
        &[
            "اسکرول کن",
            "اسکرول",
            "اسکرول کن پایین",
            "اسکرول پایین",
            "پایین اسکرول کن",
            "اسکرول بزن",
            "اسکرولش کن",
            "برو پایین",
            "پایین برو",
            "scroll down",
            "scroll",
        ],
        ControlCommand::ScrollDown,
    ),
    (
        &[
            "بالا برو",
            "برو بالا",
            "اسکرول بالا",
            "اسکرول کن بالا",
            "بالا اسکرول کن",
            "scroll up",
        ],
        ControlCommand::ScrollUp,
    ),
    (&["صفحه پایین", "page down"], ControlCommand::PageDown),
    (&["صفحه بالا", "page up"], ControlCommand::PageUp),
    (&["کپی کن", "کپی", "copy"], ControlCommand::Copy),
    (&["پیست کن", "بچسبون", "paste"], ControlCommand::Paste),
    (&["کات کن", "برش بزن", "cut"], ControlCommand::Cut),
    (
        &[
            "همه رو انتخاب کن",
            "همه را انتخاب کن",
            "انتخاب همه",
            "select all",
        ],
        ControlCommand::SelectAll,
    ),
    (&["برگردون", "واگرد", "undo"], ControlCommand::Undo),
    (&["دوباره انجام بده", "redo"], ControlCommand::Redo),
    (&["ذخیره کن", "save"], ControlCommand::Save),
    (
        &["جستجو کن", "پیدا کن", "find", "search"],
        ControlCommand::Find,
    ),
    (
        &["کلمه قبلی رو حذف کن", "کلمه رو حذف کن", "delete word"],
        ControlCommand::DeleteWord,
    ),
    (
        &[
            "جمله رو حذف کن",
            "جمله را حذف کن",
            "delete sentence",
            "delete the sentence",
        ],
        ControlCommand::DeleteSentence,
    ),
    (
        &["اینتر بزن", "اینتر", "enter", "press enter"],
        ControlCommand::Enter,
    ),
    (&["اسکیپ", "escape", "press escape"], ControlCommand::Escape),
    (&["تب بزن", "tab", "press tab"], ControlCommand::Tab),
    (
        &[
            "پنجره رو ببند",
            "پنجره را ببند",
            "ببندش",
            "close window",
            "close",
        ],
        ControlCommand::CloseWindow,
    ),
    (
        &[
            "پنجره رو کوچیک کن",
            "پنجره رو کوچک کن",
            "minimize",
            "minimize window",
        ],
        ControlCommand::MinimizeWindow,
    ),
    (
        &[
            "پنجره رو بزرگ کن",
            "maximize",
            "maximize window",
            "تمام صفحه",
        ],
        ControlCommand::MaximizeWindow,
    ),
    (
        &["پنجره بعدی", "برنامه بعدی", "next window", "switch window"],
        ControlCommand::NextWindow,
    ),
    (
        &["دسکتاپ رو نشون بده", "دسکتاپ", "show desktop"],
        ControlCommand::ShowDesktop,
    ),
    (
        &["صدا رو زیاد کن", "صدا بیشتر", "volume up"],
        ControlCommand::VolumeUp,
    ),
    (
        &["صدا رو کم کن", "صدا کمتر", "volume down"],
        ControlCommand::VolumeDown,
    ),
    (
        &["بی صدا کن", "صدا رو قطع کن", "mute"],
        ControlCommand::Mute,
    ),
];

/// Spoken Persian control names -> names English UIs actually expose via
/// UI Automation, so «ارسال رو بزن» finds a "Send" button.
const CONTROL_ALIASES: &[(&str, &[&str])] = &[
    ("ارسال", &["send", "submit", "post"]),
    ("ذخیره", &["save"]),
    ("لغو", &["cancel", "discard"]),
    ("بستن", &["close", "dismiss"]),
    ("بعدی", &["next", "continue"]),
    ("قبلی", &["previous", "back"]),
    ("بازگشت", &["back", "return"]),
    ("جستجو", &["search", "find"]),
    ("ورود", &["sign in", "log in", "login"]),
    ("ثبت", &["submit", "register", "sign up", "save"]),
    ("تایید", &["ok", "confirm", "apply", "yes"]),
    ("حذف", &["delete", "remove", "trash"]),
    ("دانلود", &["download"]),
    ("آپلود", &["upload"]),
    ("پخش", &["play"]),
    ("توقف", &["pause", "stop"]),
    ("تنظیمات", &["settings", "options", "preferences"]),
    ("جدید", &["new", "create", "add"]),
    ("ویرایش", &["edit"]),
    ("کپی", &["copy"]),
    ("اشتراک", &["share"]),
    ("پسندیدم", &["like"]),
    ("دنبال کردن", &["follow"]),
    ("خرید", &["buy", "purchase", "checkout"]),
    ("پرداخت", &["pay", "checkout"]),
    ("شروع", &["start", "begin", "get started"]),
    ("ادامه", &["continue", "resume"]),
    ("بله", &["yes", "ok"]),
    ("نه", &["no"]),
    ("خانه", &["home"]),
    ("پروفایل", &["profile", "account"]),
    ("پیام", &["message", "messages", "chat"]),
    ("اعلان", &["notifications", "alerts"]),
    ("منو", &["menu"]),
    ("بیشتر", &["more", "show more", "see more"]),
    ("کمتر", &["less", "show less"]),
    ("باز کردن", &["open"]),
    ("افزودن", &["add", "insert"]),
    ("چاپ", &["print"]),
    ("خروج", &["exit", "quit", "sign out", "log out"]),
    ("بروزرسانی", &["update", "refresh", "reload"]),
    ("به روزرسانی", &["update", "refresh", "reload"]),
];

/// How well a spoken control name matches a UI Automation element name.
/// `None` = no plausible match. Higher is better; exact name beats alias,
/// alias beats substring, substring beats shared tokens. Pure/testable.
pub(crate) fn control_name_score(spoken: &str, candidate: &str) -> Option<u32> {
    let spoken = normalize(spoken);
    let candidate = normalize(candidate);
    if spoken.is_empty() || candidate.is_empty() {
        return None;
    }
    if spoken == candidate {
        return Some(100);
    }
    // Persian spoken name against an English UI (and vice versa).
    for (fa, english) in CONTROL_ALIASES {
        if spoken == *fa && english.contains(&candidate.as_str()) {
            return Some(90);
        }
        if candidate == *fa && english.contains(&spoken.as_str()) {
            return Some(90);
        }
    }
    // «ارسال پیام» spoken, element named just «ارسال» (or the reverse).
    if candidate.starts_with(&spoken) || spoken.starts_with(&candidate) {
        return Some(70);
    }
    if candidate.contains(&spoken) || spoken.contains(&candidate) {
        return Some(60);
    }
    for (fa, english) in CONTROL_ALIASES {
        if spoken == *fa
            && english
                .iter()
                .any(|e| candidate.split_whitespace().any(|tok| tok == *e))
        {
            // «ارسال» -> "Send message" (chat icon button aria-label).
            return Some(80);
        }
        if spoken == *fa && english.iter().any(|e| candidate.contains(e)) {
            return Some(55);
        }
    }
    let spoken_tokens: Vec<&str> = spoken.split_whitespace().collect();
    let shared = spoken_tokens
        .iter()
        .filter(|t| candidate.split_whitespace().any(|c| c == **t))
        .count();
    if shared > 0 && shared * 2 >= spoken_tokens.len() {
        return Some(30 + shared as u32);
    }
    None
}

/// «[دکمه] X رو بزن» / «روی X کلیک کن» / "click X" -> named control.
/// The name is 1-4 words; pronouns and bare filler never click anything.
fn parse_click(norm: &str) -> Option<ControlCommand> {
    let name = [
        " رو کلیک کن",
        " را کلیک کن",
        " کلیک کن",
        " رو فشار بده",
        " را فشار بده",
        " فشار بده",
        " رو بزن",
        " را بزن",
        " رو انتخاب کن",
        " را انتخاب کن",
    ]
    .iter()
    .find_map(|suffix| norm.strip_suffix(suffix))
    .or_else(|| norm.strip_prefix("click "))
    .or_else(|| norm.strip_prefix("press "))?;
    let mut name = name.trim();
    for prefix in [
        "روی ",
        "دکمه ی ",
        "دکمه ",
        "گزینه ",
        "لینک ",
        "the ",
        "button ",
    ] {
        if let Some(rest) = name.strip_prefix(prefix) {
            name = rest.trim();
        }
    }
    let words = name.split_whitespace().count();
    if words == 0
        || words > 4
        || matches!(
            name,
            "این"
                | "اون"
                | "آن"
                | "اینجا"
                | "اونجا"
                | "دکمه"
                | "همه"
                | "it"
                | "this"
                | "that"
        )
    {
        return None;
    }
    Some(ControlCommand::ClickControl(name.to_string()))
}

/// Parses a final utterance. `Some` only when the whole utterance is a
/// command; anything else returns `None` and is typed as dictation.
pub fn parse_command(text: &str) -> Option<ControlCommand> {
    let norm = normalize(text);
    if norm.is_empty() {
        return None;
    }
    for (phrases, command) in PHRASES {
        if phrases.contains(&norm.as_str()) {
            return Some(command.clone());
        }
    }
    // Tolerant scroll patterns: word order / extra filler («صفحه رو اسکرول
    // کن پایین», «یه کم اسکرول کن») still counts when اسکرول is present.
    if norm.contains("اسکرول") || norm.contains("scroll") {
        if norm.contains("بالا") || norm.contains("up") {
            return Some(ControlCommand::ScrollUp);
        }
        return Some(ControlCommand::ScrollDown);
    }
    // «[برنامه] X رو باز کن» / «X را باز کن» / "open X"
    if let Some(app) = norm
        .strip_suffix(" رو باز کن")
        .or_else(|| norm.strip_suffix(" را باز کن"))
        .or_else(|| norm.strip_suffix(" باز کن"))
    {
        let app = app.strip_prefix("برنامه ").unwrap_or(app).trim();
        if let Some(target) = resolve_app(app) {
            return Some(ControlCommand::OpenApp(target));
        }
    }
    if let Some(app) = norm.strip_prefix("open ")
        && let Some(target) = resolve_app(app.trim())
    {
        return Some(ControlCommand::OpenApp(target));
    }
    parse_click(&norm)
}

/// Wake word «رسا» as a whole token anywhere in a partial.
pub fn contains_wake_word(text: &str) -> bool {
    normalize(text)
        .split_whitespace()
        .any(|t| t == "رسا" || t == "rasa")
}

/// Stop phrases ending a hands-free / wake-activated session.
pub fn is_stop_phrase(text: &str) -> bool {
    let norm = normalize(text);
    ["رسا تمام", "تمام شد رسا", "رسا پایان", "پایان رسا"]
        .iter()
        .any(|p| norm == *p || norm.ends_with(&format!(" {p}")))
}

/// Removes the wake word (and anything before it) and a trailing stop
/// phrase from final text, so only the dictated content is typed.
pub fn strip_wake_and_stop(text: &str) -> String {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let start = tokens
        .iter()
        .position(|t| normalize(t) == "رسا" || normalize(t) == "rasa")
        .map(|i| i + 1)
        .unwrap_or(0);
    let mut kept: Vec<&str> = tokens[start..].to_vec();
    // Trailing stop phrase: «رسا تمام» / «تمام شد» at the very end.
    let norm_tail: Vec<String> = kept.iter().map(|t| normalize(t)).collect();
    for phrase in [
        &["رسا", "تمام"][..],
        &["تمام", "شد"][..],
        &["رسا", "پایان"][..],
    ] {
        if norm_tail.len() >= phrase.len()
            && norm_tail[norm_tail.len() - phrase.len()..]
                .iter()
                .map(String::as_str)
                .eq(phrase.iter().copied())
        {
            kept.truncate(kept.len() - phrase.len());
            break;
        }
    }
    kept.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persian_commands_parse() {
        assert_eq!(parse_command("کپی کن"), Some(ControlCommand::Copy));
        assert_eq!(parse_command("پیست کن."), Some(ControlCommand::Paste));
        assert_eq!(parse_command("اسکرول کن"), Some(ControlCommand::ScrollDown));
        assert_eq!(parse_command("بالا برو"), Some(ControlCommand::ScrollUp));
        assert_eq!(
            parse_command("پنجره رو ببند"),
            Some(ControlCommand::CloseWindow)
        );
        assert_eq!(
            parse_command("جمله رو حذف کن"),
            Some(ControlCommand::DeleteSentence)
        );
        assert_eq!(
            parse_command("همه رو انتخاب کن"),
            Some(ControlCommand::SelectAll)
        );
    }

    #[test]
    fn arabic_script_and_zwnj_variants_parse() {
        assert_eq!(parse_command("كپي كن"), Some(ControlCommand::Copy));
        assert_eq!(parse_command("بی‌صدا کن"), Some(ControlCommand::Mute));
    }

    #[test]
    fn english_commands_parse() {
        assert_eq!(parse_command("Copy"), Some(ControlCommand::Copy));
        assert_eq!(
            parse_command("scroll down"),
            Some(ControlCommand::ScrollDown)
        );
        assert_eq!(
            parse_command("close window"),
            Some(ControlCommand::CloseWindow)
        );
    }

    #[test]
    fn open_app_persian_and_english() {
        assert_eq!(
            parse_command("برنامه کروم رو باز کن"),
            Some(ControlCommand::OpenApp("chrome".into()))
        );
        assert_eq!(
            parse_command("ماشین حساب رو باز کن"),
            Some(ControlCommand::OpenApp("calculator".into()))
        );
        assert_eq!(
            parse_command("open telegram"),
            Some(ControlCommand::OpenApp("telegram".into()))
        );
        assert_eq!(
            parse_command("open notepad++"),
            None,
            "shell-ish names never launch"
        );
    }

    #[test]
    fn two_part_app_names_parse() {
        for phrase in [
            "لوکال سنت رو باز کن",
            "لوکال سند رو باز کن",
            "برنامه لوکال‌سند رو باز کن",
            "open local send",
            "open localsend",
            "ویژوال استودیو رو باز کن",
        ] {
            assert!(
                matches!(parse_command(phrase), Some(ControlCommand::OpenApp(_))),
                "{phrase}"
            );
        }
        assert_eq!(
            parse_command("لوکال سنت رو باز کن"),
            Some(ControlCommand::OpenApp("localsend".into()))
        );
    }

    #[test]
    fn scroll_variants_parse() {
        for phrase in [
            "اسکرول کن پایین",
            "اسکرول پایین",
            "صفحه رو اسکرول کن",
            "اسکرول",
        ] {
            assert_eq!(
                parse_command(phrase),
                Some(ControlCommand::ScrollDown),
                "{phrase}"
            );
        }
        assert_eq!(
            parse_command("اسکرول کن بالا"),
            Some(ControlCommand::ScrollUp)
        );
    }

    #[test]
    fn wake_and_stop_words() {
        assert!(contains_wake_word("رسا سلام"));
        assert!(contains_wake_word("هی رسا، کپی کن"));
        assert!(!contains_wake_word("رسانه"));
        assert!(is_stop_phrase("سلام دنیا رسا تمام"));
        assert_eq!(strip_wake_and_stop("رسا سلام دنیا رسا تمام"), "سلام دنیا");
        assert_eq!(strip_wake_and_stop("سلام دنیا"), "سلام دنیا");
    }

    #[test]
    fn click_named_control_parses() {
        for (phrase, name) in [
            ("ارسال رو بزن", "ارسال"),
            ("دکمه ارسال رو بزن", "ارسال"),
            ("روی ذخیره کلیک کن", "ذخیره"),
            ("گزینه تنظیمات رو انتخاب کن", "تنظیمات"),
            ("click send", "send"),
            ("press the save button", "save button"),
        ] {
            assert_eq!(
                parse_command(phrase),
                Some(ControlCommand::ClickControl(name.into())),
                "{phrase}"
            );
        }
        // Pronouns / bare filler / dictation never click.
        assert_eq!(parse_command("اینو بزن"), None);
        assert_eq!(parse_command("حرف بزن"), None);
        assert_eq!(parse_command("گفتم ارسال رو بزن ولی نزد"), None);
    }

    #[test]
    fn control_name_scoring() {
        assert_eq!(control_name_score("ارسال", "ارسال"), Some(100));
        assert_eq!(control_name_score("ارسال", "Send"), Some(90));
        assert_eq!(control_name_score("send", "ارسال"), Some(90));
        assert_eq!(control_name_score("ارسال", "Send message"), Some(80));
        assert_eq!(control_name_score("ذخیره", "Save changes"), Some(80));
        assert!(control_name_score("ارسال", "Cancel").is_none());
        assert!(
            control_name_score("ارسال", "ارسال").unwrap()
                > control_name_score("ارسال", "ارسال پیام").unwrap()
        );
    }

    #[test]
    fn commands_inside_sentences_are_dictation() {
        assert_eq!(parse_command("گفتم کپی کن ولی نکرد"), None);
        assert_eq!(
            parse_command("امروز کروم رو باز کن و بعد ایمیل رو چک کن"),
            None
        );
        assert_eq!(parse_command("سلام چطوری"), None);
        assert_eq!(parse_command(""), None);
    }
}
