use serde::{Deserialize, Serialize};

/// Canonical locale tag for English (default fallback).
pub const LOCALE_EN: &str = "en";
/// Canonical locale tag for Japanese.
pub const LOCALE_JA: &str = "ja";
/// Canonical locale tag for Simplified Chinese.
pub const LOCALE_ZH_CN: &str = "zh-CN";
/// Canonical locale tag for Spanish.
pub const LOCALE_ES: &str = "es";
/// Canonical locale tag for French.
pub const LOCALE_FR: &str = "fr";

/// All supported concrete UI locale tags.
#[cfg_attr(not(test), allow(dead_code))]
pub const SUPPORTED_LOCALES: &[&str] = &[LOCALE_EN, LOCALE_JA, LOCALE_ZH_CN, LOCALE_ES, LOCALE_FR];

/// User-selectable application UI language.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Language {
    /// Follow the operating system's locale, falling back to English.
    #[default]
    System,
    /// English (`en`).
    En,
    /// Japanese (`ja`).
    Ja,
    /// Simplified Chinese (`zh-CN`).
    #[serde(rename = "zh-CN", alias = "zh-cn", alias = "zh_CN", alias = "zh")]
    ZhCn,
    /// Spanish (`es`).
    Es,
    /// French (`fr`).
    Fr,
}

impl Language {
    /// All selectable language options in display order.
    pub const ALL: &'static [Self] = &[Self::System, Self::En, Self::Ja, Self::ZhCn, Self::Es, Self::Fr];

    /// Returns the fixed locale tag if an explicit language is chosen, or `None` for `System`.
    pub const fn explicit_locale(self) -> Option<&'static str> {
        match self {
            Self::System => None,
            Self::En => Some(LOCALE_EN),
            Self::Ja => Some(LOCALE_JA),
            Self::ZhCn => Some(LOCALE_ZH_CN),
            Self::Es => Some(LOCALE_ES),
            Self::Fr => Some(LOCALE_FR),
        }
    }

    /// Resolves this language setting to a supported `rust-i18n` locale tag using the optional OS locale tag.
    pub fn resolve_locale(self, system_locale: Option<&str>) -> &'static str {
        match self.explicit_locale() {
            Some(locale) => locale,
            None => system_locale.map(match_supported_locale).unwrap_or(LOCALE_EN),
        }
    }

    /// Returns the native endonym for explicit languages, or `None` for `System` (which is translated in UI).
    pub const fn native_name(self) -> Option<&'static str> {
        match self {
            Self::System => None,
            Self::En => Some("English"),
            Self::Ja => Some("日本語"),
            Self::ZhCn => Some("简体中文"),
            Self::Es => Some("Español"),
            Self::Fr => Some("Français"),
        }
    }
}

/// Maps an arbitrary BCP-47 / POSIX locale tag (e.g. `ja-JP`, `zh_CN.UTF-8`, `es-MX`, `fr_CA`)
/// to one of the supported application locales, falling back to English (`"en"`).
pub fn match_supported_locale(tag: &str) -> &'static str {
    let trimmed = tag.trim();
    if trimmed.is_empty() {
        return LOCALE_EN;
    }

    // Strip POSIX encoding/modifier suffixes such as ".UTF-8" or "@euro".
    let without_modifier = trimmed.split(['.', '@']).next().unwrap_or("");
    let normalized = without_modifier.replace('_', "-").to_ascii_lowercase();
    let primary = normalized.split('-').next().unwrap_or("");

    match primary {
        "ja" => LOCALE_JA,
        "zh" => LOCALE_ZH_CN,
        "es" => LOCALE_ES,
        "fr" => LOCALE_FR,
        "en" => LOCALE_EN,
        _ => LOCALE_EN,
    }
}

/// Returns `true` when the Command Palette should also index and display English command aliases
/// for the given locale tag.
///
/// Mirrors VS Code's `!Language.isDefaultVariant()` behavior: enabled for every supported
/// non-English locale (including both IME languages such as Japanese / Simplified Chinese and
/// non-IME languages such as Spanish / French) so users can always search by English command
/// names from docs or without switching input methods.
pub fn supports_english_command_alias(locale: &str) -> bool {
    match_supported_locale(locale) != LOCALE_EN
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_supported_locale_handles_bcp47_and_posix_tags() {
        assert_eq!(match_supported_locale("ja"), LOCALE_JA);
        assert_eq!(match_supported_locale("ja-JP"), LOCALE_JA);
        assert_eq!(match_supported_locale("ja_JP.UTF-8"), LOCALE_JA);
        assert_eq!(match_supported_locale("zh"), LOCALE_ZH_CN);
        assert_eq!(match_supported_locale("zh-CN"), LOCALE_ZH_CN);
        assert_eq!(match_supported_locale("zh_CN.UTF-8"), LOCALE_ZH_CN);
        assert_eq!(match_supported_locale("zh-Hans-CN"), LOCALE_ZH_CN);
        assert_eq!(match_supported_locale("es"), LOCALE_ES);
        assert_eq!(match_supported_locale("es-ES"), LOCALE_ES);
        assert_eq!(match_supported_locale("es-MX"), LOCALE_ES);
        assert_eq!(match_supported_locale("fr"), LOCALE_FR);
        assert_eq!(match_supported_locale("fr-FR"), LOCALE_FR);
        assert_eq!(match_supported_locale("fr_CA@euro"), LOCALE_FR);
        assert_eq!(match_supported_locale("en-US"), LOCALE_EN);
        assert_eq!(match_supported_locale("de-DE"), LOCALE_EN);
        assert_eq!(match_supported_locale("C"), LOCALE_EN);
        assert_eq!(match_supported_locale(""), LOCALE_EN);
    }

    #[test]
    fn supports_english_command_alias_covers_all_supported_non_english_locales() {
        assert!(!supports_english_command_alias(LOCALE_EN));
        assert!(!supports_english_command_alias("en-US"));
        assert!(!supports_english_command_alias(""));
        assert!(!supports_english_command_alias("de-DE")); // falls back to English UI

        assert!(supports_english_command_alias(LOCALE_JA));
        assert!(supports_english_command_alias("ja-JP"));
        assert!(supports_english_command_alias(LOCALE_ZH_CN));
        assert!(supports_english_command_alias("zh_CN.UTF-8"));
        assert!(supports_english_command_alias(LOCALE_ES));
        assert!(supports_english_command_alias("es-MX"));
        assert!(supports_english_command_alias(LOCALE_FR));
        assert!(supports_english_command_alias("fr-FR"));
    }

    #[test]
    fn resolve_locale_prefers_explicit_language_over_system() {
        assert_eq!(Language::System.resolve_locale(Some("ja-JP")), LOCALE_JA);
        assert_eq!(Language::System.resolve_locale(None), LOCALE_EN);
        assert_eq!(Language::Fr.resolve_locale(Some("ja-JP")), LOCALE_FR);
        assert_eq!(Language::ZhCn.resolve_locale(Some("en-US")), LOCALE_ZH_CN);
    }

    #[test]
    fn language_serde_round_trip() {
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        struct Wrapper {
            language: Language,
        }

        for lang in Language::ALL {
            let serialized = toml::to_string(&Wrapper { language: *lang }).expect("serialize language");
            let parsed: Wrapper = toml::from_str(&serialized).expect("deserialize language");
            assert_eq!(parsed.language, *lang);
        }

        // Verify legacy / lowercase aliases for zh-CN
        for alias in ["zh-CN", "zh-cn", "zh_CN", "zh"] {
            let parsed: Wrapper = toml::from_str(&format!("language = \"{alias}\"")).expect("deserialize zh alias");
            assert_eq!(parsed.language, Language::ZhCn);
        }
    }
}
