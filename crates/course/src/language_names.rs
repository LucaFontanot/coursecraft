//! Languages by their own names, for the learner's language picker.

/// Tags with their own names. A tag with a script or region comes before its
/// base language, so the more exact name wins.
const OWN_NAMES: &[(&str, &str)] = &[
    ("af", "Afrikaans"),
    ("sq", "Shqip"),
    ("am", "አማርኛ"),
    ("ar", "العربية"),
    ("hy", "Հայերեն"),
    ("az", "Azərbaycanca"),
    ("eu", "Euskara"),
    ("be", "Беларуская"),
    ("bn", "বাংলা"),
    ("bs", "Bosanski"),
    ("bg", "Български"),
    ("my", "မြန်မာ"),
    ("ca", "Català"),
    ("zh-Hant", "繁體中文"),
    ("zh-TW", "繁體中文（台灣）"),
    ("zh-HK", "繁體中文（香港）"),
    ("zh-Hans", "简体中文"),
    ("zh", "简体中文"),
    ("hr", "Hrvatski"),
    ("cs", "Čeština"),
    ("da", "Dansk"),
    ("nl-BE", "Nederlands (België)"),
    ("nl", "Nederlands"),
    ("en-GB", "English (UK)"),
    ("en-US", "English (US)"),
    ("en-AU", "English (Australia)"),
    ("en-CA", "English (Canada)"),
    ("en", "English"),
    ("et", "Eesti"),
    ("fil", "Filipino"),
    ("fi", "Suomi"),
    ("fr-CA", "Français (Canada)"),
    ("fr-BE", "Français (Belgique)"),
    ("fr-CH", "Français (Suisse)"),
    ("fr", "Français"),
    ("gl", "Galego"),
    ("ka", "ქართული"),
    ("de-AT", "Deutsch (Österreich)"),
    ("de-CH", "Deutsch (Schweiz)"),
    ("de", "Deutsch"),
    ("el", "Ελληνικά"),
    ("gu", "ગુજરાતી"),
    ("he", "עברית"),
    ("hi", "हिन्दी"),
    ("hu", "Magyar"),
    ("is", "Íslenska"),
    ("id", "Bahasa Indonesia"),
    ("ga", "Gaeilge"),
    ("it-CH", "Italiano (Svizzera)"),
    ("it", "Italiano"),
    ("ja", "日本語"),
    ("kn", "ಕನ್ನಡ"),
    ("kk", "Қазақ тілі"),
    ("km", "ខ្មែរ"),
    ("ko", "한국어"),
    ("lo", "ລາວ"),
    ("lv", "Latviešu"),
    ("lt", "Lietuvių"),
    ("mk", "Македонски"),
    ("ms", "Bahasa Melayu"),
    ("ml", "മലയാളം"),
    ("mt", "Malti"),
    ("mr", "मराठी"),
    ("ne", "नेपाली"),
    ("nb", "Norsk bokmål"),
    ("nn", "Norsk nynorsk"),
    ("no", "Norsk"),
    ("or", "ଓଡ଼ିଆ"),
    ("fa", "فارسی"),
    ("pl", "Polski"),
    ("pt-BR", "Português (Brasil)"),
    ("pt-PT", "Português (Portugal)"),
    ("pt", "Português"),
    ("pa", "ਪੰਜਾਬੀ"),
    ("ro", "Română"),
    ("ru", "Русский"),
    ("sr-Latn", "Srpski"),
    ("sr", "Српски"),
    ("si", "සිංහල"),
    ("sk", "Slovenčina"),
    ("sl", "Slovenščina"),
    ("es-MX", "Español (México)"),
    ("es-419", "Español (Latinoamérica)"),
    ("es", "Español"),
    ("sw", "Kiswahili"),
    ("sv", "Svenska"),
    ("ta", "தமிழ்"),
    ("te", "తెలుగు"),
    ("th", "ไทย"),
    ("tr", "Türkçe"),
    ("uk", "Українська"),
    ("ur", "اردو"),
    ("uz", "Oʻzbekcha"),
    ("vi", "Tiếng Việt"),
    ("cy", "Cymraeg"),
    ("zu", "isiZulu"),
];

/// The name of a language in that language: the longest listed tag that
/// starts `tag`. `None` for a language that is not listed.
#[must_use]
pub fn language_own_name(tag: &str) -> Option<&'static str> {
    if tag.len() > crate::MAX_LANGUAGE_TAG_BYTES {
        return None;
    }
    let parts: Vec<&str> = tag.trim().split(['-', '_']).collect();
    OWN_NAMES
        .iter()
        .filter(|(listed, _)| {
            let mut own = parts.iter();
            listed
                .split('-')
                .all(|part| own.next().is_some_and(|p| p.eq_ignore_ascii_case(part)))
        })
        .max_by_key(|(listed, _)| listed.split('-').count())
        .map(|(_, name)| *name)
}

/// The listed tags with their own names, for a list to add a language from.
pub fn known_languages() -> impl Iterator<Item = (&'static str, &'static str)> {
    OWN_NAMES.iter().copied()
}
