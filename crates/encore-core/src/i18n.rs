//! The launcher's words in the player's language. The strings are Fluent files: `locales/en-US/*.ftl` is the source (written here),
//! every other `locales/<locale>/` comes back from Crowdin (crowdin.yml) and is compiled in (build.rs). A message missing in a
//! translation falls back to English; one missing everywhere shows its id, which the tests rule out for the ids the launcher uses.

use std::collections::BTreeMap;

/// A variable's value in a message (tr_args).
pub use fluent_bundle::FluentValue;
use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource};
use unic_langid::LanguageIdentifier;

include!(concat!(env!("OUT_DIR"), "/locales.rs"));

pub const SOURCE: &str = "en-US";

type Bundle = FluentBundle<FluentResource>;

fn bundle(locale: &str) -> Option<Bundle> {
    let id: LanguageIdentifier = locale.parse().ok()?;
    let mut b = Bundle::new_concurrent(vec![id]);
    // egui draws the bidi isolation marks Fluent puts around placeables as boxes; the launcher's layouts are left to right
    b.set_use_isolating(false);
    let mut any = false;
    for (l, name, text) in LOCALES.iter().filter(|(l, ..)| *l == locale) {
        match FluentResource::try_new(text.to_string()) {
            Ok(r) => {
                let _ = b.add_resource(r);
                any = true;
            }
            Err((r, errs)) => {
                tracing::warn!(target: "i18n", locale = l, file = name, errors = errs.len(), "i18n.parse_errors");
                let _ = b.add_resource(r);
                any = true;
            }
        }
    }
    any.then_some(b)
}

/// The locales the launcher has (`en-US` first). A locale with no translated message yet (Crowdin exports an empty file for every
/// target language) is left out, so it is neither offered nor picked.
pub fn available() -> Vec<&'static str> {
    let mut v: Vec<&str> = LOCALES.iter().map(|(l, ..)| *l).filter(|l| *l == SOURCE || !ids(l).is_empty()).collect();
    v.sort_by_key(|l| (*l != SOURCE, *l));
    v.dedup();
    v
}

/// The best of the available locales for `wanted` (`de-AT` -> `de-DE` when only that exists, `pt` -> `pt-BR`), else en-US.
pub fn pick(wanted: &str) -> &'static str {
    let wanted = wanted.replace('_', "-");
    let wanted = wanted.split('.').next().unwrap_or("");
    let avail = available();
    if let Some(l) = avail.iter().find(|l| l.eq_ignore_ascii_case(wanted)) {
        return l;
    }
    let lang = wanted.split('-').next().unwrap_or("").to_lowercase();
    avail
        .into_iter()
        .find(|l| !lang.is_empty() && l.split('-').next().is_some_and(|x| x.eq_ignore_ascii_case(&lang)))
        .unwrap_or(SOURCE)
}

/// The locale the launcher shows for the Language setting `setting` ("" = the system's language).
pub fn locale_for(setting: &str) -> &'static str {
    if setting.is_empty() { pick(&system_locale()) } else { pick(setting) }
}

/// The language's own name for `locale`, as the Language setting lists it (every Crowdin target language of the project; the code for
/// any other).
pub fn name(locale: &str) -> &str {
    match locale {
        "en-US" => "English (United States)",
        "en-GB" => "English (United Kingdom)",
        "ar-SA" => "العربية",
        "cs-CZ" => "Čeština",
        "de-DE" => "Deutsch",
        "es-ES" => "Español (España)",
        "es-419" => "Español (Latinoamérica)",
        "fr-FR" => "Français",
        "he-IL" => "עברית",
        "hu-HU" => "Magyar",
        "it-IT" => "Italiano",
        "ja-JP" => "日本語",
        "ko-KR" => "한국어",
        "nl-NL" => "Nederlands",
        "pl-PL" => "Polski",
        "pt-BR" => "Português (Brasil)",
        "ru-RU" => "Русский",
        "uk-UA" => "Українська",
        "zh-CN" => "简体中文",
        "zh-TW" => "繁體中文",
        other => other,
    }
}

/// The system's language: Windows' user locale, else LC_ALL / LC_MESSAGES / LANG.
pub fn system_locale() -> String {
    #[cfg(windows)]
    {
        let mut buf = [0u16; 85];
        // SAFETY: the buffer is LOCALE_NAME_MAX_LENGTH wide.
        let n = unsafe { windows_sys::Win32::Globalization::GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
        if n > 1 {
            return String::from_utf16_lossy(&buf[..n as usize - 1]);
        }
    }
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty() && v != "C" && v != "POSIX"))
        .unwrap_or_default()
}

/// The words of one language, with English behind it.
pub struct Strings {
    pub locale: &'static str,
    main: Option<Bundle>,
    english: Bundle,
}

impl Strings {
    /// `setting` is the player's choice ("" = the system's language).
    pub fn new(setting: &str) -> Strings {
        let locale = locale_for(setting);
        let english = bundle(SOURCE).expect("the English strings are compiled in");
        Strings {
            locale,
            main: if locale == SOURCE { None } else { bundle(locale) },
            english,
        }
    }

    fn format(b: &Bundle, id: &str, args: Option<&FluentArgs>) -> Option<String> {
        let pattern = b.get_message(id)?.value()?;
        let mut errors = vec![];
        let s = b.format_pattern(pattern, args, &mut errors).into_owned();
        errors.is_empty().then_some(s)
    }

    /// The message `id`.
    pub fn tr(&self, id: &str) -> String {
        self.tr_args(id, &[])
    }

    /// The message `id` with its variables.
    pub fn tr_args(&self, id: &str, args: &[(&str, FluentValue)]) -> String {
        let mut a = FluentArgs::new();
        for (k, v) in args {
            a.set(*k, v.clone());
        }
        let a = (!args.is_empty()).then_some(&a);
        self.main
            .as_ref()
            .and_then(|b| Self::format(b, id, a))
            .or_else(|| Self::format(&self.english, id, a))
            .unwrap_or_else(|| id.to_string())
    }
}

/// Every message id in a locale (for the checks below and in CI).
pub fn ids(locale: &str) -> BTreeMap<String, ()> {
    let mut out = BTreeMap::new();
    for (_, _, text) in LOCALES.iter().filter(|(l, ..)| *l == locale) {
        let res = FluentResource::try_new(text.to_string()).unwrap_or_else(|(r, _)| r);
        for entry in res.entries() {
            if let fluent_syntax::ast::Entry::Message(m) = entry {
                out.insert(m.id.name.to_string(), ());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_parses_cleanly_and_formats() {
        for (l, name, text) in LOCALES {
            assert!(FluentResource::try_new(text.to_string()).is_ok(), "{l}/{name} has syntax errors");
        }
        let s = Strings::new("en-US");
        assert_eq!(s.tr("tile-play-game"), "Play Game");
        assert_eq!(s.tr_args("friends-online", &[("count", 3.into())]), "3 online");
        assert_eq!(s.tr("no-such-message"), "no-such-message");
    }

    #[test]
    fn every_translation_only_has_messages_english_has() {
        let english = ids(SOURCE);
        for l in available() {
            for id in ids(l).keys() {
                assert!(english.contains_key(id), "{l} has {id}, which English does not");
            }
        }
    }

    #[test]
    fn locale_choice() {
        assert_eq!(pick("en_US.UTF-8"), "en-US");
        assert_eq!(pick("xx-YY"), "en-US");
        assert_eq!(pick(""), "en-US");
        assert!(available()[0] == SOURCE);
        assert_eq!(pick("ja"), "ja-JP");
        assert_eq!(pick("ru_RU.UTF-8"), "ru-RU");
        assert_eq!(pick("uk"), "uk-UA");
        assert_eq!(pick("zh-Hans-CN"), "zh-CN");
        assert_eq!(locale_for("ja-JP"), "ja-JP");
    }

    #[test]
    fn translations_format() {
        assert_eq!(Strings::new("ja-JP").tr("page-home"), "ホーム");
        assert_eq!(Strings::new("ru-RU").tr("tile-exit"), "Выход");
        assert_eq!(Strings::new("uk-UA").tr_args("friends-online", &[("count", 3.into())]), "3 онлайн");
        assert_eq!(Strings::new("zh-CN").tr("page-settings"), "设置");
    }

    /// Crowdin's files are partial (2026-11-19: 15 locales with a few messages each): every message a locale lacks is the English one,
    /// never its id or nothing.
    #[test]
    fn a_message_a_translation_lacks_is_english() {
        let english = Strings::new(SOURCE);
        let all = ids(SOURCE);
        for l in available() {
            let s = Strings::new(l);
            assert_eq!(s.locale, l);
            let own = ids(l);
            for id in all.keys().filter(|id| !own.contains_key(*id)) {
                assert_eq!(s.tr(id), english.tr(id), "{l}: {id}");
            }
        }
        // a Crowdin locale of 2026-11-19 with a few messages: its own where it has one, English where not
        let de = Strings::new("de-DE");
        assert_eq!(de.tr("page-home"), "Startseite");
        assert!(!ids("de-DE").contains_key("update-title"));
        assert_eq!(de.tr("update-title"), "Encore Update");
    }

    #[test]
    fn every_language_offered_has_its_own_name() {
        for l in available() {
            assert_ne!(name(l), l, "{l} has no name in i18n::name");
        }
    }
}
