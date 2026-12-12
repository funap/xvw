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
/// Canonical locale tag for Brazilian Portuguese.
pub const LOCALE_PT_BR: &str = "pt-BR";
/// Canonical locale tag for Italian.
pub const LOCALE_IT: &str = "it";

/// All supported concrete UI locale tags.
#[cfg_attr(not(test), allow(dead_code))]
pub const SUPPORTED_LOCALES: &[&str] = &[LOCALE_EN, LOCALE_JA, LOCALE_ZH_CN, LOCALE_ES, LOCALE_FR, LOCALE_PT_BR, LOCALE_IT];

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
    /// Brazilian Portuguese (`pt-BR`).
    #[serde(rename = "pt-BR", alias = "pt-br", alias = "pt_BR", alias = "pt")]
    PtBr,
    /// Italian (`it`).
    It,
}

impl Language {
    /// All selectable language options in display order.
    pub const ALL: &'static [Self] = &[Self::System, Self::En, Self::Ja, Self::ZhCn, Self::Es, Self::Fr, Self::PtBr, Self::It];

    /// Returns the fixed locale tag if an explicit language is chosen, or `None` for `System`.
    pub const fn explicit_locale(self) -> Option<&'static str> {
        match self {
            Self::System => None,
            Self::En => Some(LOCALE_EN),
            Self::Ja => Some(LOCALE_JA),
            Self::ZhCn => Some(LOCALE_ZH_CN),
            Self::Es => Some(LOCALE_ES),
            Self::Fr => Some(LOCALE_FR),
            Self::PtBr => Some(LOCALE_PT_BR),
            Self::It => Some(LOCALE_IT),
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
            Self::PtBr => Some("Português (Brasil)"),
            Self::It => Some("Italiano"),
        }
    }
}

/// Maps an arbitrary BCP-47 / POSIX locale tag (e.g. `ja-JP`, `zh_CN.UTF-8`, `es-MX`, `fr_CA`, `pt_BR`, `it-IT`)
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
        "pt" => LOCALE_PT_BR,
        "it" => LOCALE_IT,
        "en" => LOCALE_EN,
        _ => LOCALE_EN,
    }
}

/// Returns `true` when the Command Palette should also index and display English command aliases
/// for the given locale tag.
///
/// Mirrors VS Code's `!Language.isDefaultVariant()` behavior: enabled for every supported
/// non-English locale (including both IME languages such as Japanese / Simplified Chinese and
/// non-IME languages such as Spanish / French / Brazilian Portuguese / Italian) so users can
/// always search by English command names from docs or without switching input methods.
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
        assert_eq!(match_supported_locale("pt"), LOCALE_PT_BR);
        assert_eq!(match_supported_locale("pt-BR"), LOCALE_PT_BR);
        assert_eq!(match_supported_locale("pt_BR.UTF-8"), LOCALE_PT_BR);
        assert_eq!(match_supported_locale("pt-PT"), LOCALE_PT_BR);
        assert_eq!(match_supported_locale("it"), LOCALE_IT);
        assert_eq!(match_supported_locale("it-IT"), LOCALE_IT);
        assert_eq!(match_supported_locale("it_CH.UTF-8"), LOCALE_IT);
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
        assert!(supports_english_command_alias(LOCALE_PT_BR));
        assert!(supports_english_command_alias("pt_BR.UTF-8"));
        assert!(supports_english_command_alias(LOCALE_IT));
        assert!(supports_english_command_alias("it-IT"));
    }

    #[test]
    fn resolve_locale_prefers_explicit_language_over_system() {
        assert_eq!(Language::System.resolve_locale(Some("ja-JP")), LOCALE_JA);
        assert_eq!(Language::System.resolve_locale(Some("pt-BR")), LOCALE_PT_BR);
        assert_eq!(Language::System.resolve_locale(Some("it-IT")), LOCALE_IT);
        assert_eq!(Language::System.resolve_locale(None), LOCALE_EN);
        assert_eq!(Language::Fr.resolve_locale(Some("ja-JP")), LOCALE_FR);
        assert_eq!(Language::ZhCn.resolve_locale(Some("en-US")), LOCALE_ZH_CN);
        assert_eq!(Language::PtBr.resolve_locale(Some("en-US")), LOCALE_PT_BR);
        assert_eq!(Language::It.resolve_locale(Some("en-US")), LOCALE_IT);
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

        // Verify legacy / lowercase aliases for pt-BR
        for alias in ["pt-BR", "pt-br", "pt_BR", "pt"] {
            let parsed: Wrapper = toml::from_str(&format!("language = \"{alias}\"")).expect("deserialize pt alias");
            assert_eq!(parsed.language, Language::PtBr);
        }
    }
}
