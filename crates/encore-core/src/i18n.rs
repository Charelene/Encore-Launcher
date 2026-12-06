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
    // the files are compiled in: read once (each look parsed every locale's files)
    static AVAILABLE: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    AVAILABLE
        .get_or_init(|| {
            let mut v: Vec<&str> = LOCALES.iter().map(|(l, ..)| *l).collect();
            v.sort_by_key(|l| (*l != SOURCE, *l));
            v.dedup();
            v.retain(|l| *l == SOURCE || !ids(l).is_empty());
            v
        })
        .clone()
}

/// The best of the available locales for `wanted` (`de-AT` -> `de-DE` when only that exists, `pt` -> `pt-BR`), else en-US.
pub fn pick(wanted: &str) -> &'static str {
    pick_from(wanted, &available())
}

/// `pick` among `avail`. Chinese goes by its script: Traditional (`zh-Hant`, and Taiwan's, Hong Kong's and Macau's) to zh-TW, the rest to
/// zh-CN, rather than to whichever Chinese sorts first.
fn pick_from(wanted: &str, avail: &[&'static str]) -> &'static str {
    let wanted = wanted.replace('_', "-");
    let wanted = wanted.split('.').next().unwrap_or("");
    if let Some(l) = avail.iter().find(|l| l.eq_ignore_ascii_case(wanted)) {
        return l;
    }
    let parts: Vec<String> = wanted.split('-').map(str::to_lowercase).collect();
    let lang = parts.first().cloned().unwrap_or_default();
    if lang == "zh" {
        let traditional = parts.iter().skip(1).any(|p| ["hant", "tw", "hk", "mo"].contains(&p.as_str()));
        let want = if traditional { "zh-TW" } else { "zh-CN" };
        if let Some(l) = avail.iter().find(|l| **l == want) {
            return l;
        }
    }
    avail
        .iter()
        .find(|l| !lang.is_empty() && l.split('-').next().is_some_and(|x| x.eq_ignore_ascii_case(&lang)))
        .copied()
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
        // Chinese by its script, whatever sorts first (Hong Kong's and Taiwan's got Simplified Chinese)
        let both = ["en-US", "zh-CN", "zh-TW"];
        for (wanted, want) in [
            ("zh-Hant-TW", "zh-TW"),
            ("zh-HK", "zh-TW"),
            ("zh_MO", "zh-TW"),
            ("zh-Hant", "zh-TW"),
            ("zh-SG", "zh-CN"),
            ("zh", "zh-CN"),
        ] {
            assert_eq!(pick_from(wanted, &both), want, "{wanted}");
        }
        assert_eq!(pick_from("zh-HK", &["en-US", "zh-CN"]), "zh-CN", "no Traditional yet: Chinese still");
    }

    /// Every message a translation has formats as its own words. Nothing here names a translation's words:
    /// a translator changing one on Crowdin never fails the Crowdin pull request.
    #[test]
    fn translations_format() {
        let english = Strings::new(SOURCE);
        for l in available().into_iter().filter(|l| *l != SOURCE) {
            let s = Strings::new(l);
            let main = s.main.as_ref().expect("an available locale has its bundle");
            for id in ids(l).keys() {
                // the messages English shows without variables: the translation shows its own words
                if english.tr(id) != *id {
                    assert!(
                        Strings::format(main, id, None).is_some_and(|w| !w.is_empty()),
                        "{l}: {id} does not format"
                    );
                }
            }
            if ids(l).contains_key("friends-online") {
                assert!(
                    s.tr_args("friends-online", &[("count", 3.into())]).contains('3'),
                    "{l}: friends-online lost its count"
                );
            }
        }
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
        // a translation of a few messages, made here (not Crowdin's, whose files change): its own where it has one, English where not
        let id: unic_langid::LanguageIdentifier = "de-DE".parse().unwrap();
        let mut b = Bundle::new_concurrent(vec![id]);
        b.set_use_isolating(false);
        b.add_resource(FluentResource::try_new("page-home = Startseite\n".to_string()).unwrap())
            .unwrap();
        let de = Strings {
            locale: "de-DE",
            main: Some(b),
            english: bundle(SOURCE).unwrap(),
        };
        assert_eq!(de.tr("page-home"), "Startseite");
        assert_eq!(de.tr("update-title"), english.tr("update-title"));
        assert_ne!(english.tr("update-title"), "update-title");
    }

    #[test]
    fn every_language_offered_has_its_own_name() {
        for l in available() {
            assert_ne!(name(l), l, "{l} has no name in i18n::name");
        }
    }
}
