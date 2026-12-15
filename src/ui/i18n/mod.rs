pub mod errors;
pub mod labels;

use std::sync::Once;

use crate::settings::Settings;
use crate::settings::language::Language;
use gpui_kit::{App, SharedString};

static EXTEND_ONCE: Once = Once::new();

/// Registers the application's `gpui_component` locale overrides with `gpui-component`.
///
/// Must be called once at startup before `gpui_kit::init(cx)`.
pub fn extend_gpui_component() {
    EXTEND_ONCE.call_once(|| {
        use gpui_kit::component as gpui_component;
        rust_i18n::extend!(gpui_component);
    });
}

/// Detects the operating system's current locale tag, if available.
pub fn detect_system_locale() -> Option<String> {
    sys_locale::get_locale()
}

/// Resolves a [`Language`] setting to one of the supported concrete locale tags.
pub fn resolve_active_locale(language: Language) -> &'static str {
    let sys = if language == Language::System { detect_system_locale() } else { None };
    language.resolve_locale(sys.as_deref())
}

/// Applies the configured language to the global `rust-i18n` / `gpui-component` locale store.
pub fn apply_language(language: Language) {
    let locale = resolve_active_locale(language);
    gpui_kit::component::set_locale(locale);
}

/// Initializes internationalization at startup before `gpui_kit::init(cx)`.
pub fn init(settings: &Settings) {
    extend_gpui_component();
    apply_language(settings.language);
}

/// Updates the active UI language, rebuilds application menus, refreshes all windows,
/// and persists the setting.
pub fn set_language(language: Language, cx: &mut App) {
    apply_language(language);
    cx.set_global(language);
    crate::ui::menus::update_application_menus(cx);
    cx.refresh_windows();
    crate::settings::save_current(cx);
}

/// Returns the display label for a [`Language`] option.
///
/// Concrete languages always display their native endonym so users can always recognize
/// and switch back to their preferred language regardless of the active locale.
pub fn language_label(language: Language) -> SharedString {
    match language.native_name() {
        Some(name) => SharedString::from(name),
        None => SharedString::from(rust_i18n::t!("language.system").into_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::language::SUPPORTED_LOCALES;
    use std::collections::{BTreeMap, BTreeSet};

    fn flatten_yaml_strings(prefix: &str, value: &serde_yaml::Value, out: &mut BTreeMap<String, String>) {
        match value {
            serde_yaml::Value::Mapping(map) => {
                for (k, v) in map {
                    let key_str = k.as_str().expect("locale YAML keys must be strings");
                    let next = if prefix.is_empty() {
                        key_str.to_string()
                    } else {
                        format!("{prefix}.{key_str}")
                    };
                    flatten_yaml_strings(&next, v, out);
                }
            }
            serde_yaml::Value::String(s) => {
                out.insert(prefix.to_string(), s.clone());
            }
            other => panic!("Unexpected non-string YAML value at key '{prefix}': {other:?}"),
        }
    }

    fn extract_placeholders(template: &str) -> BTreeSet<String> {
        let mut vars = BTreeSet::new();
        let bytes = template.as_bytes();
        let mut i = 0;
        while i + 2 < bytes.len() {
            if bytes[i] == b'%'
                && bytes[i + 1] == b'{'
                && let Some(rel_end) = template[i + 2..].find('}')
            {
                let name = &template[i + 2..i + 2 + rel_end];
                vars.insert(name.to_string());
                i += 2 + rel_end + 1;
                continue;
            }
            i += 1;
        }
        vars
    }

    fn load_locale_map(yaml: &str) -> BTreeMap<String, String> {
        let value: serde_yaml::Value = serde_yaml::from_str(yaml).expect("valid locale YAML");
        let mut map = BTreeMap::new();
        flatten_yaml_strings("", &value, &mut map);
        map
    }

    #[test]
    fn all_supported_locales_are_registered_and_have_identical_keys_and_placeholders() {
        let available = rust_i18n::available_locales!();
        for locale in SUPPORTED_LOCALES {
            assert!(
                available.iter().any(|l| l.as_ref() == *locale),
                "locale '{locale}' missing from available_locales!(): {available:?}"
            );
        }

        let en = load_locale_map(include_str!("../../../locales/en.yml"));
        let others = [
            ("ja", load_locale_map(include_str!("../../../locales/ja.yml"))),
            ("zh-CN", load_locale_map(include_str!("../../../locales/zh-CN.yml"))),
            ("es", load_locale_map(include_str!("../../../locales/es.yml"))),
            ("fr", load_locale_map(include_str!("../../../locales/fr.yml"))),
            ("pt-BR", load_locale_map(include_str!("../../../locales/pt-BR.yml"))),
            ("it", load_locale_map(include_str!("../../../locales/it.yml"))),
        ];

        assert_eq!(others.len() + 1, SUPPORTED_LOCALES.len(), "all SUPPORTED_LOCALES must be validated");
        assert!(!en.is_empty(), "English locale file must not be empty");

        for (locale, map) in &others {
            for (key, en_val) in &en {
                let Some(val) = map.get(key) else {
                    panic!("Missing key '{key}' in locale '{locale}'");
                };
                assert!(!val.trim().is_empty(), "Empty translation for key '{key}' in locale '{locale}'");
                let en_vars = extract_placeholders(en_val);
                let loc_vars = extract_placeholders(val);
                assert_eq!(
                    en_vars, loc_vars,
                    "Placeholder mismatch for key '{key}' in locale '{locale}': en={en_vars:?}, {locale}={loc_vars:?}"
                );
            }
            for key in map.keys() {
                assert!(en.contains_key(key), "Extra key '{key}' in locale '{locale}' not present in en.yml");
            }
        }
    }

    #[test]
    fn gpui_component_extensions_translate_for_all_supported_locales() {
        extend_gpui_component();

        // Test lookups directly against our application backend for gpui_component overrides
        assert_eq!(rust_i18n::t!("gpui_component.Dialog.cancel", locale = "es"), "Cancelar");
        assert_eq!(rust_i18n::t!("gpui_component.Dialog.cancel", locale = "fr"), "Annuler");
        assert_eq!(rust_i18n::t!("gpui_component.Dialog.cancel", locale = "pt-BR"), "Cancelar");
        assert_eq!(rust_i18n::t!("gpui_component.Dialog.cancel", locale = "it"), "Annulla");
        assert_eq!(
            rust_i18n::t!("gpui_component.Table.SortPriority", locale = "ja", column = "Name", priority = 1),
            "Name で並べ替え（優先度 1）"
        );
        assert_eq!(
            rust_i18n::t!("gpui_component.Table.SortPriority", locale = "pt-BR", column = "Name", priority = 1),
            "Ordenar por Name, prioridade 1"
        );
        assert_eq!(
            rust_i18n::t!("gpui_component.Table.SortPriority", locale = "it", column = "Name", priority = 1),
            "Ordina per Name, priorità 1"
        );
        // Ensure basic app key works in all supported locales
        assert_eq!(rust_i18n::t!("language.system", locale = "en"), "Follow System");
        assert_eq!(rust_i18n::t!("language.system", locale = "ja"), "システム設定に従う");
        assert_eq!(rust_i18n::t!("language.system", locale = "zh-CN"), "跟随系统");
        assert_eq!(rust_i18n::t!("language.system", locale = "es"), "Seguir al sistema");
        assert_eq!(rust_i18n::t!("language.system", locale = "fr"), "Suivre le système");
        assert_eq!(rust_i18n::t!("language.system", locale = "pt-BR"), "Seguir o sistema");
        assert_eq!(rust_i18n::t!("language.system", locale = "it"), "Segui il sistema");
    }
}
