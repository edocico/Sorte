//! The interface language: the language preference, or with "System" the OS's preferred
//! language, read once at startup.

use sorte_store::Language;

/// A language the interface is shown in, by Slint's bundle and by the pickers' own texts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiLanguage {
    /// English: the language of the `@tr` sources, and the one shown when the OS prefers no
    /// supported language.
    #[default]
    En,
    /// Italian.
    It,
}

impl UiLanguage {
    /// The name `slint::select_bundled_translation` takes: the folder under `translations/`
    /// that holds this language's catalogue. English is the source language and has none.
    pub const fn bundle_name(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::It => "it",
        }
    }

    /// This language for the texts a picker carries itself: its name and its settings.
    pub const fn picker_language(self) -> sorte_pickers::Language {
        match self {
            Self::En => sorte_pickers::Language::English,
            Self::It => sorte_pickers::Language::Italian,
        }
    }
}

/// The first supported language in `locales`, the OS's preferred languages from most to least
/// preferred (BCP 47 tags or POSIX locale names), or English when none is supported.
///
/// Only the primary language subtag counts, trimmed and in any case: `it`, `it-IT`,
/// `it_CH.UTF-8` and `it_IT@euro` are Italian. `C` and `POSIX`, gettext's untranslated
/// locale, are English, so `LC_ALL=C` wins over a later `LANG=it_IT.UTF-8`.
pub fn language_from_locales<I>(locales: I) -> UiLanguage
where
    I: IntoIterator,
    I::Item: AsRef<str>,
{
    locales.into_iter().find_map(|locale| supported_language(locale.as_ref())).unwrap_or_default()
}

/// The interface language that `locale` names, if there is one.
fn supported_language(locale: &str) -> Option<UiLanguage> {
    let locale = locale.trim();
    let primary = locale.find(['-', '_', '.', '@']).map_or(locale, |end| &locale[..end]);
    match primary.to_ascii_lowercase().as_str() {
        "it" => Some(UiLanguage::It),
        "en" | "c" | "posix" => Some(UiLanguage::En),
        _ => None,
    }
}

/// The interface language for the preference `pref`: [`Language::System`] follows `os`, the
/// OS's language; the other choices are fixed.
pub const fn resolve_language(pref: Language, os: UiLanguage) -> UiLanguage {
    match pref {
        Language::System => os,
        Language::It => UiLanguage::It,
        Language::En => UiLanguage::En,
    }
}

/// The OS's interface language, read now from its preferred-language list: `LANGUAGE`'s
/// entries, then `LC_ALL`, `LC_MESSAGES` and `LANG` on Linux and the BSDs; the user's
/// preferred UI languages on Windows; the preferred languages on macOS.
///
/// The app reads it once, at startup: a change of OS language while it is open is not followed.
pub fn os_language() -> UiLanguage {
    language_from_locales(sys_locale::get_locales())
}

/// Formats a UTC timestamp in `tz` for the draw-history panel.
pub fn history_time_label<Tz>(at: chrono::DateTime<chrono::Utc>, tz: &Tz) -> String
where
    Tz: chrono::TimeZone,
    Tz::Offset: std::fmt::Display,
{
    at.with_timezone(tz).format("%Y-%m-%d %H:%M").to_string()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use chrono::{FixedOffset, TimeZone, Utc};

    use super::*;

    #[test]
    fn italian_locale_forms_select_italian() {
        for locale in ["it", "it-IT", "it_CH.UTF-8", "IT", "it_IT@euro", " it-CH "] {
            assert_eq!(language_from_locales([locale]), UiLanguage::It, "{locale:?}");
        }
    }

    #[test]
    fn first_supported_locale_wins() {
        assert_eq!(language_from_locales(["fr-FR", "it-IT", "en-US"]), UiLanguage::It);
        assert_eq!(language_from_locales(["en-GB", "it-IT"]), UiLanguage::En);
        assert_eq!(language_from_locales(["de_DE.UTF-8", "it"]), UiLanguage::It);
        assert_eq!(language_from_locales(["zh-Hans-CN", "pt-BR", "it"]), UiLanguage::It);
    }

    #[test]
    fn c_locale_and_unsupported_lists_mean_english() {
        assert_eq!(language_from_locales(Vec::<&str>::new()), UiLanguage::En);
        for locales in [&["de-DE"][..], &["C"], &["POSIX"], &["C", "it-IT"], &[""], &["ita"]] {
            assert_eq!(language_from_locales(locales), UiLanguage::En, "{locales:?}");
        }
    }

    #[test]
    fn preference_overrides_the_os_language() {
        assert_eq!(resolve_language(Language::System, UiLanguage::It), UiLanguage::It);
        assert_eq!(resolve_language(Language::System, UiLanguage::En), UiLanguage::En);
        assert_eq!(resolve_language(Language::It, UiLanguage::En), UiLanguage::It);
        assert_eq!(resolve_language(Language::En, UiLanguage::It), UiLanguage::En);
    }

    #[test]
    fn bundle_names_match_the_translation_folders() {
        assert_eq!(UiLanguage::En.bundle_name(), "en");
        assert_eq!(UiLanguage::It.bundle_name(), "it");
        let catalogue = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("translations")
            .join(UiLanguage::It.bundle_name())
            .join("LC_MESSAGES/sorte-app.po");
        assert!(catalogue.is_file(), "{} is missing", catalogue.display());
        assert_eq!(UiLanguage::It.picker_language(), sorte_pickers::Language::Italian);
        assert_eq!(UiLanguage::En.picker_language(), sorte_pickers::Language::English);
        assert_eq!(UiLanguage::default(), UiLanguage::En);
    }

    #[test]
    fn history_time_label_uses_the_given_time_zone() {
        let at = Utc.with_ymd_and_hms(2026, 12, 5, 14, 30, 0).unwrap();
        assert_eq!(history_time_label(at, &FixedOffset::east_opt(3600).unwrap()), "2026-12-05 15:30");
        assert_eq!(history_time_label(at, &Utc), "2026-12-05 14:30");
        assert_eq!(history_time_label(at, &FixedOffset::west_opt(5 * 3600).unwrap()), "2026-12-05 09:30");

        let rollover = Utc.with_ymd_and_hms(2026, 12, 31, 20, 0, 0).unwrap();
        assert_eq!(history_time_label(rollover, &FixedOffset::east_opt(10 * 3600).unwrap()), "2027-01-01 06:00");
    }
}
