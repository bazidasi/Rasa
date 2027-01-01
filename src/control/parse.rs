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
    // 0.4.0 priority 1+2
    RepeatLast,
    Back,
    Forward,
    Refresh,
    NewTab,
    CloseTab,
    NextTab,
    PrevTab,
    ReopenTab,
    StopListening,
    ScrollLeft,
    ScrollRight,
    ScrollTop,
    ScrollBottom,
    MediaPlay,
    MediaPause,
    MediaNext,
    MediaPrev,
    MediaStop,
    Screenshot,
    SearchWeb(String),
    OpenSite(String),
    OpenFolder(String),
    ShowControls,
    ClickNumbered(u32),
    ReplaceText { from: String, to: String },
    Correction(String),
    ShowGuide,
    /// «ترجمه کن»: translate dictated text (empty = last dictation)
    /// and paste the translation. Handled by the coordinator.
    TranslateText(String),
    // 0.5.0
    ZoomIn,
    ZoomOut,
    ZoomReset,
    RightClick,
    DoubleClick,
    LockScreen,
    BrightnessUp,
    BrightnessDown,
    WifiOff,
    WifiOn,
    TaskView,
    SnapLeft,
    SnapRight,
    NextDesktop,
    PrevDesktop,
    CloseApp(String),
    /// «صفحه رو ترجمه کن»: OCR + overlay. Coordinator-handled.
    TranslateScreen,
    /// «تنظیمات رسا رو باز کن». Coordinator-handled.
    OpenRasaSettings,
    /// «متن رو بخون»: read selection aloud (SAPI on Windows).
    ReadSelection,
    /// User custom command action from config (key chord or app name).
    Custom(String),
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
            ControlCommand::RepeatLast => "↻ دوباره".into(),
            ControlCommand::Back => "⬅ برگرد".into(),
            ControlCommand::Forward => "➡ جلو".into(),
            ControlCommand::Refresh => "⟳ رفرش".into(),
            ControlCommand::NewTab => "＋ تب جدید".into(),
            ControlCommand::CloseTab => "✕ بستن تب".into(),
            ControlCommand::NextTab => "⇥ تب بعدی".into(),
            ControlCommand::PrevTab => "⇤ تب قبلی".into(),
            ControlCommand::ReopenTab => "↩ تب بسته".into(),
            ControlCommand::StopListening => "⏸ رسا ایست".into(),
            ControlCommand::ScrollLeft => "⬅ اسکرول".into(),
            ControlCommand::ScrollRight => "➡ اسکرول".into(),
            ControlCommand::ScrollTop => "⤒ ابتدای صفحه".into(),
            ControlCommand::ScrollBottom => "⤓ انتهای صفحه".into(),
            ControlCommand::MediaPlay => "▶ پخش".into(),
            ControlCommand::MediaPause => "⏸ مکث".into(),
            ControlCommand::MediaNext => "⏭ بعدی".into(),
            ControlCommand::MediaPrev => "⏮ قبلی".into(),
            ControlCommand::MediaStop => "⏹ توقف پخش".into(),
            ControlCommand::Screenshot => "📸 اسکرین‌شات".into(),
            ControlCommand::SearchWeb(q) => format!("🔍 {q}"),
            ControlCommand::OpenSite(s) => format!("🌐 {s}"),
            ControlCommand::OpenFolder(f) => format!("📁 {f}"),
            ControlCommand::ShowControls => "🔢 کنترل‌ها".into(),
            ControlCommand::ClickNumbered(n) => format!("🖱 شماره {n}"),
            ControlCommand::ReplaceText { from, to } => format!("🔁 {from} ← {to}"),
            ControlCommand::Correction(text) => format!("✏️ {text}"),
            ControlCommand::ShowGuide => "❓ راهنما".into(),
            ControlCommand::TranslateText(_) => "🌐 ترجمه".into(),
            ControlCommand::ZoomIn => "🔍 زوم".into(),
            ControlCommand::ZoomOut => "🔍 زوم کمتر".into(),
            ControlCommand::ZoomReset => "🔍 زوم عادی".into(),
            ControlCommand::RightClick => "🖱 راست‌کلیک".into(),
            ControlCommand::DoubleClick => "🖱 دابل‌کلیک".into(),
            ControlCommand::LockScreen => "🔒 قفل".into(),
            ControlCommand::BrightnessUp => "☀ روشنایی بیشتر".into(),
            ControlCommand::BrightnessDown => "☀ روشنایی کمتر".into(),
            ControlCommand::WifiOff => "📶 وای‌فای قطع".into(),
            ControlCommand::WifiOn => "📶 وای‌فای وصل".into(),
            ControlCommand::TaskView => "🗂 همه پنجره‌ها".into(),
            ControlCommand::SnapLeft => "◧ نیمه چپ".into(),
            ControlCommand::SnapRight => "◨ نیمه راست".into(),
            ControlCommand::NextDesktop => "🖥 دسکتاپ بعدی".into(),
            ControlCommand::PrevDesktop => "🖥 دسکتاپ قبلی".into(),
            ControlCommand::CloseApp(app) => format!("✕ بستن {app}"),
            ControlCommand::TranslateScreen => "🌐 ترجمه صفحه".into(),
            ControlCommand::OpenRasaSettings => "⚙ تنظیمات رسا".into(),
            ControlCommand::ReadSelection => "🔊 خواندن متن".into(),
            ControlCommand::Custom(a) => format!("⚡ {a}"),
        }
    }
}

/// Normalizes recognizer output for command matching: Arabic-script variants
/// fold to Persian, ZWNJ becomes a space, punctuation is dropped, Latin is
/// lower-cased.
pub fn normalize(text: &str) -> String {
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
    (
        &["دوباره", "بیشتر", "تکرار کن", "یه بار دیگه", "again", "more", "repeat"],
        ControlCommand::RepeatLast,
    ),
    (
        &["برگرد", "برگرد عقب", "عقب", "صفحه قبلی", "back", "go back"],
        ControlCommand::Back,
    ),
    (
        &["برو جلو", "جلو", "صفحه بعدی", "forward", "go forward"],
        ControlCommand::Forward,
    ),
    (
        &["رفرش کن", "رفرش", "تازه کن", "بارگذاری مجدد", "refresh", "reload"],
        ControlCommand::Refresh,
    ),
    (
        &["تب جدید", "تب جدید باز کن", "new tab"],
        ControlCommand::NewTab,
    ),
    (
        &["تب رو ببند", "این تب رو ببند", "بستن تب", "close tab"],
        ControlCommand::CloseTab,
    ),
    (
        &["تب بعدی", "next tab"],
        ControlCommand::NextTab,
    ),
    (
        &["تب قبلی", "previous tab", "prev tab"],
        ControlCommand::PrevTab,
    ),
    (
        &["تب بسته رو برگردون", "تب رو برگردون", "reopen tab"],
        ControlCommand::ReopenTab,
    ),
    (
        &["رسا ایست", "ایست رسا", "رسا وایسا", "رسا توقف", "رسا تمام", "تمام رسا", "رسا تموم", "رسا پایان", "پایان رسا", "رسا خاموش", "stop rasa"],
        ControlCommand::StopListening,
    ),
    (
        &["اسکرول چپ", "اسکرول کن چپ", "چپ اسکرول کن", "scroll left"],
        ControlCommand::ScrollLeft,
    ),
    (
        &["اسکرول راست", "اسکرول کن راست", "راست اسکرول کن", "scroll right"],
        ControlCommand::ScrollRight,
    ),
    (
        &["ابتدای صفحه", "اول صفحه", "برو اول صفحه", "scroll to top", "top"],
        ControlCommand::ScrollTop,
    ),
    (
        &["انتهای صفحه", "آخر صفحه", "برو آخر صفحه", "scroll to bottom", "bottom"],
        ControlCommand::ScrollBottom,
    ),
    (
        &["پخش کن", "پخش", "ادامه بده", "play", "resume"],
        ControlCommand::MediaPlay,
    ),
    (
        &["مکث کن", "مکث", "توقف پخش", "نگهش دار", "pause"],
        ControlCommand::MediaPause,
    ),
    (
        &["آهنگ بعدی", "ترک بعدی", "next track", "next song"],
        ControlCommand::MediaNext,
    ),
    (
        &["آهنگ قبلی", "ترک قبلی", "previous track", "prev song"],
        ControlCommand::MediaPrev,
    ),
    (
        &["پخش رو قطع کن", "stop media", "media stop"],
        ControlCommand::MediaStop,
    ),
    (
        &["اسکرین شات بگیر", "اسکرین شات", "عکس صفحه بگیر", "screenshot", "take screenshot"],
        ControlCommand::Screenshot,
    ),
    (
        &["کنترل ها رو نشون بده", "کنترلها رو نشون بده", "شماره ها رو نشون بده", "show controls", "show numbers"],
        ControlCommand::ShowControls,
    ),
    (
        &["چی میتونم بگم", "چی می تونم بگم", "چه فرمان هایی داری", "راهنما", "کمک", "help", "what can i say"],
        ControlCommand::ShowGuide,
    ),
    (&["زوم کن", "بزرگتر کن", "zoom in"], ControlCommand::ZoomIn),
    (&["زوم کمتر", "کوچیکتر کن", "zoom out"], ControlCommand::ZoomOut),
    (&["زوم عادی", "زوم رو برگردون", "zoom reset"], ControlCommand::ZoomReset),
    (&["راست کلیک کن", "راست کلیک", "right click"], ControlCommand::RightClick),
    (&["دابل کلیک کن", "دابل کلیک", "دو بار کلیک کن", "double click"], ControlCommand::DoubleClick),
    (&["قفل کن", "صفحه رو قفل کن", "lock", "lock screen"], ControlCommand::LockScreen),
    (&["روشنایی رو زیاد کن", "روشنایی بیشتر", "brightness up"], ControlCommand::BrightnessUp),
    (&["روشنایی رو کم کن", "روشنایی کمتر", "brightness down"], ControlCommand::BrightnessDown),
    (&["وای فای رو قطع کن", "وایفای رو قطع کن", "wifi off", "wi fi off"], ControlCommand::WifiOff),
    (&["وای فای رو وصل کن", "وایفای رو وصل کن", "wifi on", "wi fi on"], ControlCommand::WifiOn),
    (&["همه پنجره ها رو نشون بده", "همه پنجره ها", "task view", "show all windows"], ControlCommand::TaskView),
    (&["پنجره رو نصف کن چپ", "نیمه چپ", "snap left"], ControlCommand::SnapLeft),
    (&["پنجره رو نصف کن راست", "نیمه راست", "snap right"], ControlCommand::SnapRight),
    (&["دسکتاپ بعدی", "next desktop"], ControlCommand::NextDesktop),
    (&["دسکتاپ قبلی", "previous desktop"], ControlCommand::PrevDesktop),
    (&["صفحه رو ترجمه کن", "متن صفحه رو ترجمه کن", "translate screen", "translate the screen"], ControlCommand::TranslateScreen),
    (&["تنظیمات رسا رو باز کن", "تنظیمات رسا", "open rasa settings"], ControlCommand::OpenRasaSettings),
    (&["متن رو بخون", "اینو بخون", "بلند بخون", "read selection", "read this"], ControlCommand::ReadSelection),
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

/// Free word order + synonyms + pronouns/filler: «لطفا کپی بگیر»,
/// «پایین اسکرولش کن», «تب رو جدید باز کن», «صدا رو بیشتر کن».
/// Token-set matching; only fires on short utterances so dictation
/// sentences containing these words stay text.
fn parse_flexible(norm: &str) -> Option<ControlCommand> {
    let filler = ["لطفا", "لطفاً", "میشه", "می‌شه", "خواهشا", "رفیق", "رو", "را", "ش", "کن", "بکن", "please"];
    let tokens: Vec<&str> = norm
        .split_whitespace()
        .filter(|tok| !filler.contains(tok))
        .collect();
    if tokens.is_empty() || tokens.len() > 5 {
        return None;
    }
    let has = |words: &[&str]| tokens.iter().any(|tok| words.contains(tok));
    let all_known = |words: &[&str]| tokens.iter().all(|tok| words.contains(tok));
    use ControlCommand::*;
    // Tabs / media first (object + action in any order).
    if has(&["تب", "tab"]) {
        if has(&["جدید", "new", "باز"]) { return Some(NewTab); }
        if has(&["ببند", "بستن", "close"]) { return Some(CloseTab); }
        if has(&["بعدی", "next"]) { return Some(NextTab); }
        if has(&["قبلی", "previous", "prev"]) { return Some(PrevTab); }
        if has(&["برگردون", "reopen"]) { return Some(ReopenTab); }
    }
    if has(&["آهنگ", "ترک", "موزیک", "song", "track"]) {
        if has(&["بعدی", "next"]) { return Some(MediaNext); }
        if has(&["قبلی", "previous", "prev"]) { return Some(MediaPrev); }
    }
    if has(&["اسکرول", "scroll"]) || (has(&["برو", "go"]) && has(&["پایین", "بالا", "چپ", "راست"])) {
        if has(&["چپ", "left"]) { return Some(ScrollLeft); }
        if has(&["راست", "right"]) { return Some(ScrollRight); }
        if has(&["بالا", "up"]) { return Some(ScrollUp); }
        return Some(ScrollDown);
    }
    if has(&["صدا", "volume"]) {
        if has(&["قطع", "بی", "mute"]) { return Some(Mute); }
        if has(&["کم", "کمتر", "down", "lower"]) { return Some(VolumeDown); }
        if has(&["زیاد", "بیشتر", "up", "higher"]) { return Some(VolumeUp); }
    }
    if has(&["پنجره", "window"]) {
        if has(&["ببند", "بستن", "close"]) { return Some(CloseWindow); }
        if has(&["کوچیک", "کوچک", "minimize"]) { return Some(MinimizeWindow); }
        if has(&["بزرگ", "maximize"]) { return Some(MaximizeWindow); }
        if has(&["بعدی", "next"]) { return Some(NextWindow); }
    }
    if has(&["حذف", "delete"]) {
        if has(&["جمله", "sentence"]) { return Some(DeleteSentence); }
        if has(&["کلمه", "word"]) { return Some(DeleteWord); }
    }
    if has(&["انتخاب", "select"]) && has(&["همه", "all"]) { return Some(SelectAll); }
    if has(&["دوباره", "redo"]) && has(&["انجام", "redo"]) { return Some(Redo); }
    // Single-verb commands with any filler around them.
    let verb_map: &[(&[&str], ControlCommand)] = &[
        (&["کپی", "copy"], Copy),
        (&["پیست", "بچسبون", "paste"], Paste),
        (&["کات", "cut"], Cut),
        (&["ذخیره", "save"], Save),
        (&["برگردون", "واگرد", "undo"], Undo),
        (&["رفرش", "تازه", "refresh", "reload"], Refresh),
        (&["اینتر", "enter"], Enter),
        (&["اسکیپ", "escape"], Escape),
        (&["پخش", "play"], MediaPlay),
        (&["مکث", "pause"], MediaPause),
    ];
    for (words, command) in verb_map {
        if has(words) && all_known(&[words, &["بگیر", "بزن", "بده", "ش", "it", "this"][..]].concat()) {
            return Some(command.clone());
        }
    }
    if has(&["اسکرین", "screenshot"]) { return Some(Screenshot); }
    None
}

/// «X رو با Y عوض کن» / «X با Y عوض کن» / "replace X with Y".
fn parse_replace(norm: &str) -> Option<ControlCommand> {
    if let Some(rest) = norm.strip_prefix("replace ") {
        let (from, to) = rest.split_once(" with ")?;
        let (from, to) = (from.trim(), to.trim());
        if !from.is_empty() && !to.is_empty() {
            return Some(ControlCommand::ReplaceText {
                from: from.to_string(),
                to: to.to_string(),
            });
        }
        return None;
    }
    let body = norm
        .strip_suffix(" عوض کن")
        .or_else(|| norm.strip_suffix(" جایگزین کن"))?;
    let (from, to) = body.split_once(" با ")?;
    let from = from
        .strip_suffix(" رو")
        .or_else(|| from.strip_suffix(" را"))
        .unwrap_or(from)
        .trim();
    let to = to.trim();
    if from.is_empty() || to.is_empty() || from.split_whitespace().count() > 6 {
        return None;
    }
    Some(ControlCommand::ReplaceText {
        from: from.to_string(),
        to: to.to_string(),
    })
}

/// «نه منظورم Y بود» / «منظورم Y بود» / "I meant Y".
fn parse_correction(norm: &str) -> Option<ControlCommand> {
    let rest = norm
        .strip_prefix("نه منظورم ")
        .or_else(|| norm.strip_prefix("منظورم "))
        .or_else(|| norm.strip_prefix("i meant "))?;
    let text = rest
        .strip_suffix(" بود")
        .or_else(|| rest.strip_suffix(" هست"))
        .unwrap_or(rest)
        .trim();
    (!text.is_empty()).then(|| ControlCommand::Correction(text.to_string()))
}

/// Parses a final utterance. `Some` only when the whole utterance is a
/// command; anything else returns `None` and is typed as dictation.
/// «ترجمه کن» alone (translate last dictation), «<متن> ترجمه کن» and
/// «ترجمه کن <متن>» / "translate <text>".
fn parse_translate(text: &str, norm: &str) -> Option<ControlCommand> {
    // «صفحه رو ترجمه کن» is screen translation, not dictation translation.
    if norm.starts_with("صفحه") || norm.starts_with("متن صفحه") || norm.contains("translate screen") {
        return None;
    }
    for trigger in ["ترجمه کن", "ترجمه اش کن", "ترجمهش کن", "translate this", "translate it"] {
        if norm == trigger {
            return Some(ControlCommand::TranslateText(String::new()));
        }
    }
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let norm_tokens: Vec<String> = tokens.iter().map(|t| normalize(t)).collect();
    for trigger in ["ترجمه کن", "translate"] {
        let tw: Vec<&str> = trigger.split_whitespace().collect();
        if norm_tokens.len() > tw.len() {
            if norm_tokens[..tw.len()] == tw {
                return Some(ControlCommand::TranslateText(
                    tokens[tw.len()..].join(" "),
                ));
            }
            if norm_tokens[norm_tokens.len() - tw.len()..] == tw {
                return Some(ControlCommand::TranslateText(
                    tokens[..tokens.len() - tw.len()].join(" "),
                ));
            }
        }
    }
    None
}

pub fn parse_command(text: &str) -> Option<ControlCommand> {
    let norm = normalize(text);
    if let Some(cmd) = parse_translate(text, &norm) {
        return Some(cmd);
    }
    if norm.is_empty() {
        return None;
    }
    for (phrases, command) in PHRASES {
        if phrases.contains(&norm.as_str()) {
            return Some(command.clone());
        }
    }
    if let Some(cmd) = parse_correction(&norm) {
        return Some(cmd);
    }
    if let Some(cmd) = parse_replace(&norm) {
        return Some(cmd);
    }
    if let Some(cmd) = parse_flexible(&norm) {
        return Some(cmd);
    }
    // Tolerant scroll patterns: word order / extra filler («صفحه رو اسکرول
    // کن پایین», «یه کم اسکرول کن») still counts when اسکرول is present.
    if norm.contains("اسکرول") || norm.contains("scroll") {
        if norm.contains("چپ") || norm.contains("left") {
            return Some(ControlCommand::ScrollLeft);
        }
        if norm.contains("راست") || norm.contains("right") {
            return Some(ControlCommand::ScrollRight);
        }
        if norm.contains("بالا") || norm.contains("up") {
            return Some(ControlCommand::ScrollUp);
        }
        return Some(ControlCommand::ScrollDown);
    }
    // «شماره ۳ رو بزن» / "click number 3" (Persian digits normalized below)
    if let Some(cmd) = parse_numbered(&norm) {
        return Some(cmd);
    }
    // «جستجو کن X» / «سرچ کن X» / "search for X" -> web search.
    for prefix in ["جستجو کن ", "سرچ کن ", "گوگل کن ", "search for ", "search ", "google "] {
        if let Some(query) = norm.strip_prefix(prefix) {
            let query = query.trim();
            if !query.is_empty() && query.split_whitespace().count() <= 12 {
                return Some(ControlCommand::SearchWeb(query.to_string()));
            }
        }
    }
    // «سایت X رو باز کن» / «برو به X» / "open site X" -> browser.
    if let Some(site) = norm
        .strip_prefix("سایت ")
        .and_then(|s| s.strip_suffix(" رو باز کن").or_else(|| s.strip_suffix(" را باز کن")).or(Some(s)))
        .or_else(|| norm.strip_prefix("برو به "))
        .or_else(|| norm.strip_prefix("open site "))
        .or_else(|| norm.strip_prefix("go to "))
        && let Some(site) = resolve_site(site.trim())
    {
        return Some(ControlCommand::OpenSite(site));
    }
    // «پوشه دانلود رو باز کن» / "open downloads folder"
    if let Some(folder) = parse_folder(&norm) {
        return Some(ControlCommand::OpenFolder(folder));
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
    if let Some(app) = norm
        .strip_prefix("باز کن ")
        .or_else(|| norm.strip_prefix("بازش کن "))
    {
        let app = app
            .strip_suffix(" رو")
            .or_else(|| app.strip_suffix(" را"))
            .unwrap_or(app)
            .trim();
        if let Some(target) = resolve_app(app) {
            return Some(ControlCommand::OpenApp(target));
        }
    }
    // «بزن ارسال رو» free word order click.
    if let Some(name) = norm.strip_prefix("بزن ").or_else(|| norm.strip_prefix("کلیک کن روی ")) {
        let name = name
            .strip_suffix(" رو")
            .or_else(|| name.strip_suffix(" را"))
            .unwrap_or(name)
            .trim();
        if !name.is_empty() && name.split_whitespace().count() <= 4 {
            return Some(ControlCommand::ClickControl(name.to_string()));
        }
    }
    // «[برنامه] X رو ببند» / "close X" -> close named app (known apps only,
    // so a misheard sentence can never kill an arbitrary process).
    if let Some(app) = norm
        .strip_suffix(" رو ببند")
        .or_else(|| norm.strip_suffix(" را ببند"))
        .or_else(|| norm.strip_prefix("close "))
    {
        let app = app.strip_prefix("برنامه ").unwrap_or(app).trim();
        if KNOWN_APPS.iter().any(|(names, _)| names.iter().any(|n| normalize(n) == app))
            && let Some(target) = resolve_app(app)
        {
            return Some(ControlCommand::CloseApp(target));
        }
    }
    parse_click(&norm)
}

fn fa_digit(c: char) -> Option<u32> {
    match c {
        '۰'..='۹' => Some(c as u32 - '۰' as u32),
        '٠'..='٩' => Some(c as u32 - '٠' as u32),
        '0'..='9' => Some(c as u32 - '0' as u32),
        _ => None,
    }
}

const FA_NUMBERS: &[(&str, u32)] = &[
    ("یک", 1), ("دو", 2), ("سه", 3), ("چهار", 4), ("پنج", 5),
    ("شش", 6), ("هفت", 7), ("هشت", 8), ("نه", 9), ("ده", 10),
    ("یازده", 11), ("دوازده", 12), ("سیزده", 13), ("چهارده", 14),
    ("پانزده", 15), ("شانزده", 16), ("هفده", 17), ("هجده", 18),
    ("نوزده", 19), ("بیست", 20),
];

fn parse_numbered(norm: &str) -> Option<ControlCommand> {
    let rest = norm
        .strip_prefix("شماره ")
        .or_else(|| norm.strip_prefix("گزینه شماره "))
        .or_else(|| norm.strip_prefix("click number "))
        .or_else(|| norm.strip_prefix("number "))?;
    let rest = rest
        .strip_suffix(" رو بزن")
        .or_else(|| rest.strip_suffix(" را بزن"))
        .or_else(|| rest.strip_suffix(" رو انتخاب کن"))
        .unwrap_or(rest)
        .trim();
    if let Some((_, n)) = FA_NUMBERS.iter().find(|(w, _)| *w == rest) {
        return Some(ControlCommand::ClickNumbered(*n));
    }
    let mut value: u32 = 0;
    let mut any = false;
    for c in rest.chars() {
        value = value.checked_mul(10)?.checked_add(fa_digit(c)?)?;
        any = true;
    }
    (any && (1..=50).contains(&value)).then_some(ControlCommand::ClickNumbered(value))
}

/// Spoken site -> URL. Known names map to domains; a dotted plain name is
/// taken as a domain. Anything shell-like is rejected.
fn resolve_site(spoken: &str) -> Option<String> {
    let known: &[(&[&str], &str)] = &[
        (&["یوتیوب", "youtube"], "https://www.youtube.com"),
        (&["گوگل", "google"], "https://www.google.com"),
        (&["گیت هاب", "github"], "https://github.com"),
        (&["ایکس", "توییتر", "twitter", "x"], "https://x.com"),
        (&["تلگرام", "telegram"], "https://web.telegram.org"),
        (&["اینستاگرام", "instagram"], "https://www.instagram.com"),
        (&["آپارات", "aparat"], "https://www.aparat.com"),
        (&["چت جی پی تی", "chatgpt"], "https://chatgpt.com"),
        (&["ویکی پدیا", "wikipedia"], "https://fa.wikipedia.org"),
        (&["جی میل", "gmail"], "https://mail.google.com"),
    ];
    for (names, url) in known {
        if names.contains(&spoken) {
            return Some((*url).to_string());
        }
    }
    let domain = spoken.replace(' ', "");
    let plain = domain.contains('.')
        && domain.len() <= 80
        && domain
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '/'));
    plain.then(|| format!("https://{domain}"))
}

fn parse_folder(norm: &str) -> Option<String> {
    let name = norm
        .strip_prefix("پوشه ")
        .and_then(|s| {
            s.strip_suffix(" رو باز کن")
                .or_else(|| s.strip_suffix(" را باز کن"))
                .or_else(|| s.strip_suffix(" باز کن"))
                .or(Some(s))
        })
        .or_else(|| norm.strip_prefix("open ").and_then(|s| s.strip_suffix(" folder")))
        .or_else(|| norm.strip_suffix(" folder"))?;
    let name = name.trim();
    let known: &[(&[&str], &str)] = &[
        (&["دانلود", "دانلودها", "downloads", "download"], "Downloads"),
        (&["اسناد", "داکیومنت", "documents", "document"], "Documents"),
        (&["دسکتاپ", "desktop"], "Desktop"),
        (&["عکس ها", "عکسها", "تصاویر", "pictures", "photos"], "Pictures"),
        (&["موسیقی", "موزیک", "music"], "Music"),
        (&["ویدیوها", "ویدیو", "videos", "video"], "Videos"),
        (&["خانه", "هوم", "home"], ""),
    ];
    for (names, folder) in known {
        if names.contains(&name) {
            return Some((*folder).to_string());
        }
    }
    // Plain ASCII folder name under the user home only.
    let plain = !name.is_empty()
        && name.len() <= 40
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'));
    plain.then(|| name.to_string())
}

/// Chained commands joined with «و» / "and": «کروم رو باز کن و اسکرول کن
/// پایین». Every segment must parse as a command on its own; otherwise
/// the whole utterance is dictation (returns empty).
pub fn parse_commands(text: &str) -> Vec<ControlCommand> {
    if let Some(single) = parse_command(text) {
        return vec![single];
    }
    let norm = normalize(text);
    for sep in [" و ", " and "] {
        if norm.contains(sep) {
            let parts: Vec<&str> = norm.split(sep).collect();
            if parts.len() >= 2 && parts.len() <= 4 {
                let commands: Vec<ControlCommand> =
                    parts.iter().filter_map(|p| parse_command(p)).collect();
                if commands.len() == parts.len() {
                    return commands;
                }
            }
        }
    }
    Vec::new()
}

/// Stop phrases ending a button-activated hands-free session.
pub fn is_stop_phrase(text: &str) -> bool {
    let norm = normalize(text);
    [
        "رسا تمام", "تمام رسا", "رسا تموم", "تموم رسا", "رسا تمام شد",
        "تمام شد رسا", "رسا تموم شد", "رسا پایان", "پایان رسا",
        "رسا ایست", "ایست رسا", "رسا وایسا", "وایسا رسا", "رسا توقف",
        "رسا خاموش", "خاموش شو رسا", "رسا بس کن", "بس کن رسا",
        "تمام شد", "تموم شد",
    ]
    .iter()
    .any(|p| norm == *p || norm.ends_with(&format!(" {p}")))
}

/// Removes only a trailing stop phrase from final text. «رسا» itself is
/// ordinary dictated text now — it never activates anything.
pub fn strip_stop_phrase(text: &str) -> String {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut kept: Vec<&str> = tokens.to_vec();
    // Trailing stop phrase: «رسا تمام» / «تمام شد» at the very end.
    let norm_tail: Vec<String> = kept.iter().map(|t| normalize(t)).collect();
    for phrase in [
        &["رسا", "تمام", "شد"][..],
        &["رسا", "تموم", "شد"][..],
        &["رسا", "تمام"][..],
        &["رسا", "تموم"][..],
        &["رسا", "ایست"][..],
        &["رسا", "وایسا"][..],
        &["رسا", "توقف"][..],
        &["رسا", "خاموش"][..],
        &["تمام", "شد"][..],
        &["تموم", "شد"][..],
        &["رسا", "پایان"][..],
        &["پایان", "رسا"][..],
        &["تمام", "رسا"][..],
        &["ایست", "رسا"][..],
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
    fn stop_words_do_not_activate() {
        // «رسا» is plain dictation now; only a trailing stop phrase is cut.
        assert!(is_stop_phrase("سلام دنیا رسا تمام"));
        assert_eq!(strip_stop_phrase("رسا سلام دنیا رسا تمام"), "رسا سلام دنیا");
        assert_eq!(strip_stop_phrase("سلام دنیا"), "سلام دنیا");
        assert_eq!(parse_command("رسا"), None);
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
    fn priority_commands_parse() {
        assert_eq!(parse_command("دوباره"), Some(ControlCommand::RepeatLast));
        assert_eq!(parse_command("بیشتر"), Some(ControlCommand::RepeatLast));
        assert_eq!(parse_command("برگرد"), Some(ControlCommand::Back));
        assert_eq!(parse_command("برو جلو"), Some(ControlCommand::Forward));
        assert_eq!(parse_command("رفرش کن"), Some(ControlCommand::Refresh));
        assert_eq!(parse_command("تب جدید"), Some(ControlCommand::NewTab));
        assert_eq!(parse_command("تب رو ببند"), Some(ControlCommand::CloseTab));
        assert_eq!(parse_command("تب بعدی"), Some(ControlCommand::NextTab));
        assert_eq!(parse_command("تب قبلی"), Some(ControlCommand::PrevTab));
        assert_eq!(parse_command("رسا ایست"), Some(ControlCommand::StopListening));
        assert!(is_stop_phrase("رسا ایست"));
        assert!(is_stop_phrase("رسا تموم"));
        assert!(is_stop_phrase("تمام رسا"));
        assert_eq!(strip_stop_phrase("رسا تمام"), "");
        assert_eq!(strip_stop_phrase("رسا ایست"), "");
        assert_eq!(parse_command("رسا تمام"), Some(ControlCommand::StopListening));
        assert_eq!(parse_command("اسکرول چپ"), Some(ControlCommand::ScrollLeft));
        assert_eq!(parse_command("اسکرول راست"), Some(ControlCommand::ScrollRight));
        assert_eq!(parse_command("انتهای صفحه"), Some(ControlCommand::ScrollBottom));
        assert_eq!(parse_command("پخش کن"), Some(ControlCommand::MediaPlay));
        assert_eq!(parse_command("مکث کن"), Some(ControlCommand::MediaPause));
        assert_eq!(parse_command("pause"), Some(ControlCommand::MediaPause));
        assert_eq!(
            parse_command("ترجمه کن"),
            Some(ControlCommand::TranslateText(String::new()))
        );
        assert_eq!(
            parse_command("سلام دنیا ترجمه کن"),
            Some(ControlCommand::TranslateText("سلام دنیا".into()))
        );
        assert_eq!(parse_command("آهنگ بعدی"), Some(ControlCommand::MediaNext));
        assert_eq!(parse_command("اسکرین شات بگیر"), Some(ControlCommand::Screenshot));
        assert_eq!(
            parse_command("جستجو کن رسا تایپ صوتی"),
            Some(ControlCommand::SearchWeb("رسا تایپ صوتی".into()))
        );
        assert_eq!(
            parse_command("سایت یوتیوب رو باز کن"),
            Some(ControlCommand::OpenSite("https://www.youtube.com".into()))
        );
        assert_eq!(
            parse_command("پوشه دانلود رو باز کن"),
            Some(ControlCommand::OpenFolder("Downloads".into()))
        );
        assert_eq!(parse_command("کنترل ها رو نشون بده"), Some(ControlCommand::ShowControls));
        assert_eq!(parse_command("شماره ۳ رو بزن"), Some(ControlCommand::ClickNumbered(3)));
        assert_eq!(parse_command("شماره سه رو بزن"), Some(ControlCommand::ClickNumbered(3)));
        assert_eq!(
            parse_commands("کروم رو باز کن و اسکرول کن پایین"),
            vec![ControlCommand::OpenApp("chrome".into()), ControlCommand::ScrollDown]
        );
        assert_eq!(
            parse_commands("کپی کن و پیست کن"),
            vec![ControlCommand::Copy, ControlCommand::Paste]
        );
        // A dictated sentence with «و» is not a chain.
        assert!(parse_commands("سلام و خداحافظ").is_empty());
    }

    #[test]
    fn variant_phrasings_parse() {
        assert_eq!(parse_command("لطفا کپی بگیر"), Some(ControlCommand::Copy));
        assert_eq!(parse_command("پایین اسکرولش کن"), Some(ControlCommand::ScrollDown));
        assert_eq!(parse_command("تب رو جدید باز کن"), Some(ControlCommand::NewTab));
        assert_eq!(parse_command("صدا رو بیشتر کن"), Some(ControlCommand::VolumeUp));
        assert_eq!(parse_command("پنجره رو ببند لطفا"), Some(ControlCommand::CloseWindow));
        assert_eq!(parse_command("باز کن کروم رو"), Some(ControlCommand::OpenApp("chrome".into())));
        assert_eq!(parse_command("بزن ارسال رو"), Some(ControlCommand::ClickControl("ارسال".into())));
        assert_eq!(
            parse_command("سلام رو با خداحافظ عوض کن"),
            Some(ControlCommand::ReplaceText { from: "سلام".into(), to: "خداحافظ".into() })
        );
        assert_eq!(
            parse_command("نه منظورم فردا بود"),
            Some(ControlCommand::Correction("فردا".into()))
        );
        assert_eq!(parse_command("چی میتونم بگم"), Some(ControlCommand::ShowGuide));
        // Long dictation containing command words stays text.
        assert_eq!(parse_command("امروز کپی گرفتن از فایل ها رو یاد گرفتم و خیلی خوشحال شدم"), None);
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
