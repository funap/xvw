use crate::assets::Assets;
use crate::core::diff_export::{DiffHtmlPalette, DiffHtmlTheme};
use crate::settings::{DEFAULT_DARK_THEME, DEFAULT_LIGHT_THEME, Settings};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::theme::{Theme, ThemeConfig, ThemeMode, ThemeRegistry};
use gpui_kit::{Anchor, App, AssetSource, Hsla, Rgba, SharedString, Window, px};
use std::collections::HashMap;
use std::rc::Rc;

/// Loads all theme definition files found under `themes/` in the given asset source into a `ThemeRegistry`.
pub fn load_themes_from_assets(assets: &impl AssetSource) -> ThemeRegistry {
    let mut registry = ThemeRegistry::default();
    load_themes_into_registry(&mut registry, assets);
    registry
}

/// Loads all theme definition files found under `themes/` in the given asset source into an existing `ThemeRegistry`.
pub fn load_themes_into_registry(registry: &mut ThemeRegistry, assets: &impl AssetSource) {
    if let Ok(paths) = assets.list("themes/") {
        for path in paths {
            if path.ends_with(".json")
                && let Ok(Some(bytes)) = assets.load(&path)
                && let Ok(content) = std::str::from_utf8(&bytes)
                && let Err(err) = registry.load_themes_from_str(content)
            {
                eprintln!("Failed to parse embedded theme file '{path}': {err}");
            }
        }
    }
}

/// Returns a list of all available theme names, grouping Light themes first followed by Dark themes.
/// Within each group, the default theme comes first, followed by alphabetical order.
pub fn theme_names(themes: &HashMap<SharedString, Rc<ThemeConfig>>) -> Vec<SharedString> {
    let mut light_names: Vec<_> = Vec::new();
    let mut dark_names: Vec<_> = Vec::new();

    for (name, config) in themes {
        if name.as_ref() == DEFAULT_LIGHT_THEME || name.as_ref() == DEFAULT_DARK_THEME {
            continue;
        }
        if config.mode.is_dark() {
            dark_names.push(name.clone());
        } else {
            light_names.push(name.clone());
        }
    }

    light_names.sort();
    dark_names.sort();

    let mut result = Vec::with_capacity(themes.len());
    if themes.contains_key(DEFAULT_LIGHT_THEME) {
        result.push(SharedString::from(DEFAULT_LIGHT_THEME));
    }
    result.extend(light_names);

    if themes.contains_key(DEFAULT_DARK_THEME) {
        result.push(SharedString::from(DEFAULT_DARK_THEME));
    }
    result.extend(dark_names);

    result
}

/// Initializes embedded themes and registers them directly into the global `ThemeRegistry`.
pub fn init(cx: &mut App) {
    load_themes_into_registry(ThemeRegistry::global_mut(cx), &Assets);
    let default_light = ThemeRegistry::global(cx).themes().get(DEFAULT_LIGHT_THEME).cloned();
    let default_dark = ThemeRegistry::global(cx).themes().get(DEFAULT_DARK_THEME).cloned();

    Theme::update(cx, |theme| {
        if let Some(light_theme) = default_light {
            theme.light_theme = light_theme;
        }
        if let Some(dark_theme) = default_dark {
            theme.dark_theme = dark_theme;
        }
        theme.notification.placement = Anchor::BottomRight;
        theme.notification.margins.bottom = px(32.0);
    });
}

/// Applies the theme pair and mode configured in application settings.
pub fn apply_settings(settings: &Settings, window: Option<&mut Window>, cx: &mut App) {
    set_theme_pair(&settings.light_theme, &settings.dark_theme, settings.theme_mode, window, cx);
}

/// Sets the active light/dark theme pair and applies the active mode.
pub fn set_theme_pair(light_name: &str, dark_name: &str, mode: ThemeMode, window: Option<&mut Window>, cx: &mut App) {
    let registry = ThemeRegistry::global(cx);
    let light_theme = registry
        .themes()
        .get(light_name)
        .cloned()
        .or_else(|| registry.themes().get(DEFAULT_LIGHT_THEME).cloned());
    let dark_theme = registry
        .themes()
        .get(dark_name)
        .cloned()
        .or_else(|| registry.themes().get(DEFAULT_DARK_THEME).cloned());

    Theme::update(cx, |theme| {
        if let Some(light_theme) = light_theme {
            theme.light_theme = light_theme;
        }
        if let Some(dark_theme) = dark_theme {
            theme.dark_theme = dark_theme;
        }
        theme.mode = mode;
        theme.notification.placement = Anchor::BottomRight;
        theme.notification.margins.bottom = px(32.0);
    });

    Theme::change(mode, window, cx);
}

/// Applies an individual theme by name, activating the corresponding light or dark slot and mode.
pub fn apply_theme_by_name(name: &str, window: Option<&mut Window>, cx: &mut App) {
    let Some(theme_config) = ThemeRegistry::global(cx).themes().get(name).cloned() else {
        return;
    };

    let mode = theme_config.mode;
    Theme::update(cx, |theme| {
        if mode.is_dark() {
            theme.dark_theme = theme_config;
        } else {
            theme.light_theme = theme_config;
        }
        theme.mode = mode;
        theme.notification.placement = Anchor::BottomRight;
        theme.notification.margins.bottom = px(32.0);
    });

    Theme::change(mode, window, cx);
}

/// Returns a list of all available theme names, grouping Light themes first followed by Dark themes.
pub fn all_theme_names(cx: &App) -> Vec<SharedString> {
    theme_names(ThemeRegistry::global(cx).themes())
}

/// Returns the unified selection background color for focused and unfocused states.
/// Uses the theme's selection color as-is when focused, and dims it with `opacity(0.5)` when unfocused.
#[inline]
pub fn selection_background(selection_color: Hsla, is_focused: bool) -> Hsla {
    if is_focused { selection_color } else { selection_color.opacity(0.5) }
}

pub const FOLLOW_APP_THEME_OPTION: &str = "Follow App Theme";

/// Typed select item pairing a [`DiffHtmlTheme`] value with a localized display label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffHtmlThemeOption {
    pub theme: DiffHtmlTheme,
    pub label: SharedString,
}

impl gpui_kit::component::select::SelectItem for DiffHtmlThemeOption {
    type Value = DiffHtmlTheme;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.theme
    }
}

/// Returns dropdown options for Diff HTML theme selection: `FollowApp` (with caller-provided localized label)
/// followed by all `xvw` theme names.
pub fn diff_html_theme_items(theme_names: &[SharedString], follow_app_label: impl Into<SharedString>) -> Vec<DiffHtmlThemeOption> {
    let mut options = Vec::with_capacity(theme_names.len() + 1);
    options.push(DiffHtmlThemeOption {
        theme: DiffHtmlTheme::FollowApp,
        label: follow_app_label.into(),
    });
    options.extend(theme_names.iter().cloned().map(|name| DiffHtmlThemeOption {
        theme: DiffHtmlTheme::Custom(name.to_string()),
        label: name,
    }));
    options
}

/// Resolves a theme name query (`"light"`, `"dark"`, or any embedded `xvw` theme name, case-insensitively).
pub fn resolve_embedded_theme_name(query: &str) -> Option<String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.eq_ignore_ascii_case("light") {
        return Some(DEFAULT_LIGHT_THEME.to_string());
    }
    if trimmed.eq_ignore_ascii_case("dark") {
        return Some(DEFAULT_DARK_THEME.to_string());
    }

    let registry = load_themes_from_assets(&Assets);
    if registry.themes().contains_key(trimmed) {
        return Some(trimmed.to_string());
    }
    registry
        .themes()
        .keys()
        .find(|name| name.eq_ignore_ascii_case(trimmed))
        .map(ToString::to_string)
}

fn blend_rgba(bg: Rgba, fg: Rgba, alpha: f32) -> Rgba {
    let a = alpha.clamp(0.0, 1.0);
    Rgba {
        r: (bg.r * (1.0 - a) + fg.r * a).clamp(0.0, 1.0),
        g: (bg.g * (1.0 - a) + fg.g * a).clamp(0.0, 1.0),
        b: (bg.b * (1.0 - a) + fg.b * a).clamp(0.0, 1.0),
        a: 1.0,
    }
}

fn opaque_over(bg: Rgba, fg: Hsla) -> Rgba {
    let c = Rgba::from(fg);
    blend_rgba(bg, c, c.a)
}

fn rel_luminance_rgba(c: Rgba) -> f32 {
    fn channel_to_linear(v: f32) -> f32 {
        let v = v.clamp(0.0, 1.0);
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    }
    0.2126 * channel_to_linear(c.r) + 0.7152 * channel_to_linear(c.g) + 0.0722 * channel_to_linear(c.b)
}

fn contrast_ratio_rgba(c1: Rgba, c2: Rgba) -> f32 {
    let l1 = rel_luminance_rgba(c1);
    let l2 = rel_luminance_rgba(c2);
    let (lighter, darker) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
    (lighter + 0.05) / (darker + 0.05)
}

fn best_contrast_pole(bg: Rgba) -> Rgba {
    let white = Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    let black = Rgba {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    if contrast_ratio_rgba(white, bg) >= contrast_ratio_rgba(black, bg) {
        white
    } else {
        black
    }
}

fn ensure_contrast(color: Rgba, bg: Rgba, preferred_target: Rgba, min_ratio: f32) -> Rgba {
    if contrast_ratio_rgba(color, bg) >= min_ratio {
        return color;
    }

    let target = if contrast_ratio_rgba(preferred_target, bg) >= min_ratio {
        preferred_target
    } else {
        best_contrast_pole(bg)
    };

    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    for _ in 0..24 {
        let mid = (lo + hi) * 0.5;
        let candidate = blend_rgba(color, target, mid);
        if contrast_ratio_rgba(candidate, bg) >= min_ratio {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    blend_rgba(color, target, hi)
}

fn rgba_to_hex(c: Rgba) -> String {
    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn rgba_to_css_alpha(c: Rgba, alpha: f32) -> String {
    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    let a = alpha.clamp(0.0, 1.0);
    format!("rgba({r}, {g}, {b}, {a:.2})")
}

/// Converts a resolved GPUI [`Theme`] into a self-contained [`DiffHtmlPalette`].
pub fn palette_from_gpui_theme(theme: &Theme) -> DiffHtmlPalette {
    let is_dark = theme.mode.is_dark();
    let fallback_base = if is_dark {
        Rgba {
            r: 0.05,
            g: 0.07,
            b: 0.09,
            a: 1.0,
        }
    } else {
        Rgba {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        }
    };

    let bg = opaque_over(fallback_base, theme.background);
    let surface = blend_rgba(bg, opaque_over(bg, theme.muted), 0.55);
    let surface_2 = blend_rgba(bg, opaque_over(bg, theme.secondary), 0.65);
    let border = opaque_over(bg, theme.border);

    let pole = best_contrast_pole(bg);
    let mut fg = ensure_contrast(opaque_over(bg, theme.foreground), bg, pole, 4.5);
    fg = ensure_contrast(fg, surface, best_contrast_pole(surface), 4.5);
    fg = ensure_contrast(fg, surface_2, best_contrast_pole(surface_2), 4.5);

    let mut muted = ensure_contrast(opaque_over(bg, theme.muted_foreground), bg, fg, 4.5);
    muted = ensure_contrast(muted, surface, fg, 4.5);
    muted = ensure_contrast(muted, surface_2, fg, 4.5);

    let blue = opaque_over(bg, theme.blue);
    let accent_raw = if contrast_ratio_rgba(blue, bg) >= 2.0 {
        blue
    } else {
        opaque_over(bg, theme.info)
    };
    let mut accent = ensure_contrast(accent_raw, bg, fg, 4.5);
    accent = ensure_contrast(accent, surface, fg, 4.5);

    let yellow = opaque_over(bg, theme.yellow);
    let mod_bg = blend_rgba(bg, yellow, if is_dark { 0.24 } else { 0.26 });
    let mod_bd = opaque_over(bg, theme.yellow);
    let mod_fg = ensure_contrast(opaque_over(mod_bg, theme.yellow), mod_bg, best_contrast_pole(mod_bg), 4.5);

    let danger = opaque_over(bg, theme.danger);
    let rem_bg = blend_rgba(bg, danger, 0.22);
    let rem_bd = opaque_over(bg, theme.danger);
    let rem_fg = ensure_contrast(opaque_over(rem_bg, theme.danger), rem_bg, best_contrast_pole(rem_bg), 4.5);

    let success = opaque_over(bg, theme.success);
    let add_bg = blend_rgba(bg, success, 0.22);
    let add_bd = opaque_over(bg, theme.success);
    let add_fg = ensure_contrast(opaque_over(add_bg, theme.success), add_bg, best_contrast_pole(add_bg), 4.5);

    let warning = opaque_over(bg, theme.warning);
    let warn_bg = blend_rgba(bg, warning, 0.20);
    let warn_bd = opaque_over(bg, theme.warning);
    let warn_fg = ensure_contrast(opaque_over(warn_bg, theme.warning), warn_bg, best_contrast_pole(warn_bg), 4.5);

    let btn_bg = opaque_over(surface, theme.button);
    let btn_fg = ensure_contrast(opaque_over(btn_bg, theme.button_foreground), btn_bg, best_contrast_pole(btn_bg), 4.5);
    let mut btn_hover_bg = opaque_over(surface, theme.button_hover);
    if rgba_to_hex(btn_hover_bg) == rgba_to_hex(btn_bg) {
        btn_hover_bg = opaque_over(surface, theme.secondary_hover);
    }
    if rgba_to_hex(btn_hover_bg) == rgba_to_hex(btn_bg) {
        btn_hover_bg = blend_rgba(btn_bg, fg, 0.08);
    }
    let btn_hover_fg = ensure_contrast(btn_fg, btn_hover_bg, best_contrast_pole(btn_hover_bg), 4.5);

    let btn_active_bg = opaque_over(surface, theme.button_primary);
    let btn_active_fg = ensure_contrast(
        opaque_over(btn_active_bg, theme.button_primary_foreground),
        btn_active_bg,
        best_contrast_pole(btn_active_bg),
        4.5,
    );
    let mut btn_active_hover_bg = opaque_over(surface, theme.button_primary_hover);
    if rgba_to_hex(btn_active_hover_bg) == rgba_to_hex(btn_active_bg) {
        btn_active_hover_bg = blend_rgba(btn_active_bg, bg, 0.14);
    }
    let btn_active_hover_fg = ensure_contrast(btn_active_fg, btn_active_hover_bg, best_contrast_pole(btn_active_hover_bg), 4.5);

    let row_diff_bg = rgba_to_css_alpha(yellow, if is_dark { 0.08 } else { 0.14 });
    let hover_bg = rgba_to_css_alpha(accent, if is_dark { 0.24 } else { 0.16 });

    DiffHtmlPalette {
        is_dark,
        bg: rgba_to_hex(bg),
        surface: rgba_to_hex(surface),
        surface_2: rgba_to_hex(surface_2),
        border: rgba_to_hex(border),
        fg: rgba_to_hex(fg),
        muted: rgba_to_hex(muted),
        accent: rgba_to_hex(accent),
        btn_bg: rgba_to_hex(btn_bg),
        btn_fg: rgba_to_hex(btn_fg),
        btn_hover_bg: rgba_to_hex(btn_hover_bg),
        btn_hover_fg: rgba_to_hex(btn_hover_fg),
        btn_active_bg: rgba_to_hex(btn_active_bg),
        btn_active_fg: rgba_to_hex(btn_active_fg),
        btn_active_hover_bg: rgba_to_hex(btn_active_hover_bg),
        btn_active_hover_fg: rgba_to_hex(btn_active_hover_fg),
        ok_bg: rgba_to_hex(add_bg),
        ok_fg: rgba_to_hex(add_fg),
        mod_bg: rgba_to_hex(mod_bg),
        mod_fg: rgba_to_hex(mod_fg),
        mod_bd: rgba_to_hex(mod_bd),
        rem_bg: rgba_to_hex(rem_bg),
        rem_fg: rgba_to_hex(rem_fg),
        rem_bd: rgba_to_hex(rem_bd),
        add_bg: rgba_to_hex(add_bg),
        add_fg: rgba_to_hex(add_fg),
        add_bd: rgba_to_hex(add_bd),
        warn_bg: rgba_to_hex(warn_bg),
        warn_fg: rgba_to_hex(warn_fg),
        warn_bd: rgba_to_hex(warn_bd),
        row_diff_bg,
        hover_bg,
        active_chunk_bd: rgba_to_hex(accent),
    }
}

fn find_theme_config_by_name<'a>(registry: &'a ThemeRegistry, name: &str) -> Option<&'a Rc<ThemeConfig>> {
    let trimmed = name.trim();
    if let Some(exact) = registry.themes().get(trimmed) {
        return Some(exact);
    }
    registry.themes().iter().find(|(k, _)| k.eq_ignore_ascii_case(trimmed)).map(|(_, v)| v)
}

fn palette_from_theme_config(config: &Rc<ThemeConfig>) -> DiffHtmlPalette {
    let mut theme = Theme::default();
    theme.apply_config(config);
    palette_from_gpui_theme(&theme)
}

/// Resolves the CSS palette for GUI HTML export using live `ThemeRegistry` and active `Theme`.
pub fn resolve_diff_html_palette_for_app(choice: &DiffHtmlTheme, cx: &App) -> DiffHtmlPalette {
    if let Some(name) = choice.custom_name() {
        if let Some(cfg) = find_theme_config_by_name(ThemeRegistry::global(cx), name) {
            return palette_from_theme_config(cfg);
        }
        let embedded = load_themes_from_assets(&Assets);
        if let Some(cfg) = find_theme_config_by_name(&embedded, name) {
            return palette_from_theme_config(cfg);
        }
    }
    palette_from_gpui_theme(cx.theme())
}

/// Resolves the CSS palette for headless CLI HTML export without requiring a GPUI `App`.
pub fn resolve_diff_html_palette_headless(choice: &DiffHtmlTheme, settings: &Settings) -> DiffHtmlPalette {
    let registry = load_themes_from_assets(&Assets);

    if let Some(name) = choice.custom_name()
        && let Some(cfg) = find_theme_config_by_name(&registry, name)
    {
        return palette_from_theme_config(cfg);
    }

    let app_theme_name = if settings.theme_mode.is_dark() {
        settings.dark_theme.as_str()
    } else {
        settings.light_theme.as_str()
    };

    if let Some(cfg) = find_theme_config_by_name(&registry, app_theme_name) {
        return palette_from_theme_config(cfg);
    }

    let fallback_name = if settings.theme_mode.is_dark() {
        DEFAULT_DARK_THEME
    } else {
        DEFAULT_LIGHT_THEME
    };
    if let Some(cfg) = find_theme_config_by_name(&registry, fallback_name) {
        return palette_from_theme_config(cfg);
    }

    if settings.theme_mode.is_dark() {
        DiffHtmlPalette::default_dark()
    } else {
        DiffHtmlPalette::default_light()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::Assets;

    #[test]
    fn test_embedded_themes_load_all_presets() {
        let registry = load_themes_from_assets(&Assets);

        // Verify Default themes
        assert!(registry.themes().get("Default Light").is_some());
        assert!(registry.themes().get("Default Dark").is_some());

        // Verify Ayu themes
        assert!(registry.themes().get("Ayu Light").is_some());
        assert!(registry.themes().get("Ayu Dark").is_some());

        // Verify Catppuccin themes
        assert!(registry.themes().get("Catppuccin Latte").is_some());
        assert!(registry.themes().get("Catppuccin Frappe").is_some());
        assert!(registry.themes().get("Catppuccin Macchiato").is_some());
        assert!(registry.themes().get("Catppuccin Mocha").is_some());

        // Verify Tokyo Night themes
        assert!(registry.themes().get("Tokyo Night").is_some());
        assert!(registry.themes().get("Tokyo Storm").is_some());
        assert!(registry.themes().get("Tokyo Moon").is_some());

        // Verify Gruvbox themes
        assert!(registry.themes().get("Gruvbox Light").is_some());
        assert!(registry.themes().get("Gruvbox Dark").is_some());

        // Verify Solarized themes
        assert!(registry.themes().get("Solarized Light").is_some());
        assert!(registry.themes().get("Solarized Dark").is_some());

        // Verify Adventure themes
        assert!(registry.themes().get("Adventure").is_some());
        assert!(registry.themes().get("Adventure Time").is_some());

        // Verify Alduin and Asciinema
        assert!(registry.themes().get("Alduin").is_some());
        assert!(registry.themes().get("Asciinema").is_some());

        // Verify Aurora
        assert!(registry.themes().get("Aurora Light").is_some());

        // Verify Everforest themes
        assert!(registry.themes().get("Everforest Light").is_some());
        assert!(registry.themes().get("Everforest Dark").is_some());

        // Verify Fahrenheit
        assert!(registry.themes().get("Fahrenheit").is_some());

        // Verify Flexoki themes
        assert!(registry.themes().get("Flexoki Light").is_some());
        assert!(registry.themes().get("Flexoki Dark").is_some());

        // Verify Harper, Hybrid, Jellybeans, Kibble
        assert!(registry.themes().get("Harper").is_some());
        assert!(registry.themes().get("Hybrid Light").is_some());
        assert!(registry.themes().get("Hybrid Dark").is_some());
        assert!(registry.themes().get("Jellybeans").is_some());
        assert!(registry.themes().get("Kibble").is_some());

        // Verify macOS Classic themes
        assert!(registry.themes().get("macOS Classic Light").is_some());
        assert!(registry.themes().get("macOS Classic Dark").is_some());

        // Verify Mellifluous themes
        assert!(registry.themes().get("Mellifluous Light").is_some());
        assert!(registry.themes().get("Mellifluous Dark").is_some());

        // Verify Molokai themes
        assert!(registry.themes().get("Molokai Light").is_some());
        assert!(registry.themes().get("Molokai Dark").is_some());

        // Verify Spaceduck and Twilight
        assert!(registry.themes().get("Spaceduck").is_some());
        assert!(registry.themes().get("Twilight").is_some());

        assert_eq!(theme_names(registry.themes()).len(), 38);
    }

    #[test]
    fn test_embedded_themes_names_sorted() {
        let registry = load_themes_from_assets(&Assets);
        let names = theme_names(registry.themes());
        assert_eq!(names.len(), 38);

        // First theme must be Default Light
        assert_eq!(names[0], SharedString::from("Default Light"));

        // Find the boundary where dark themes start
        let dark_index = names
            .iter()
            .position(|name| registry.themes().get(name).unwrap().mode.is_dark())
            .expect("must contain dark themes");

        // First dark theme must be Default Dark
        assert_eq!(names[dark_index], SharedString::from("Default Dark"));

        // All themes before dark_index must be light
        for name in &names[..dark_index] {
            assert!(
                !registry.themes().get(name).unwrap().mode.is_dark(),
                "theme {name} in light section should not be dark"
            );
        }

        // All themes from dark_index onward must be dark
        for name in &names[dark_index..] {
            assert!(
                registry.themes().get(name).unwrap().mode.is_dark(),
                "theme {name} in dark section should be dark"
            );
        }

        // Light themes after Default Light must be sorted alphabetically
        assert!(names[1..dark_index].windows(2).all(|w| w[0] <= w[1]));

        // Dark themes after Default Dark must be sorted alphabetically
        assert!(names[dark_index + 1..].windows(2).all(|w| w[0] <= w[1]));

        assert!(names.contains(&SharedString::from("Adventure")));
        assert!(names.contains(&SharedString::from("Ayu Light")));
        assert!(names.contains(&SharedString::from("Catppuccin Mocha")));
        assert!(names.contains(&SharedString::from("Default Light")));
        assert!(names.contains(&SharedString::from("Everforest Dark")));
        assert!(names.contains(&SharedString::from("Gruvbox Dark")));
        assert!(names.contains(&SharedString::from("macOS Classic Light")));
        assert!(names.contains(&SharedString::from("Solarized Light")));
        assert!(names.contains(&SharedString::from("Tokyo Night")));
        assert!(names.contains(&SharedString::from("Twilight")));
    }

    fn contrast_ratio(c1: gpui_kit::Hsla, c2: gpui_kit::Hsla) -> f32 {
        fn channel_to_linear(c: f32) -> f32 {
            if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        }
        fn rel_luminance(c: gpui_kit::Hsla) -> f32 {
            let rgba = gpui_kit::Rgba::from(c);
            0.2126 * channel_to_linear(rgba.r) + 0.7152 * channel_to_linear(rgba.g) + 0.0722 * channel_to_linear(rgba.b)
        }
        let l1 = rel_luminance(c1);
        let l2 = rel_luminance(c2);
        let (lighter, darker) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
        (lighter + 0.05) / (darker + 0.05)
    }

    #[test]
    fn test_default_themes_semantic_badge_and_surface_contrast() {
        let registry = load_themes_from_assets(&Assets);
        for name in [DEFAULT_LIGHT_THEME, DEFAULT_DARK_THEME] {
            let config = registry.themes().get(name).expect("default theme should exist");
            let mut theme = Theme::default();
            theme.apply_config(config);

            // Semantic badge pairs must meet WCAG AA normal text contrast (>= 4.5:1)
            for (label, bg, fg) in [
                ("danger", theme.danger, theme.danger_foreground),
                ("info", theme.info, theme.info_foreground),
                ("success", theme.success, theme.success_foreground),
                ("warning", theme.warning, theme.warning_foreground),
            ] {
                let ratio = contrast_ratio(bg, fg);
                assert!(ratio >= 4.5, "{name} {label} badge contrast {ratio:.2}:1 is below 4.5:1");
            }

            // Table header foreground must meet WCAG AA (>= 4.5:1) against table background
            let head_ratio = contrast_ratio(theme.table_head_foreground, theme.table);
            assert!(head_ratio >= 4.5, "{name} table.head.foreground contrast {head_ratio:.2}:1 is below 4.5:1");

            // Sidebar surface must be visually distinct from main editor background
            assert_ne!(
                theme.sidebar, theme.background,
                "{name} sidebar background should be subtly elevated from editor background"
            );

            // Scrollbar thumb hover must differ from idle thumb color
            assert_ne!(
                theme.scrollbar_thumb_hover, theme.scrollbar_thumb,
                "{name} scrollbar thumb hover should be distinct from idle thumb"
            );
        }
    }

    #[test]
    fn test_embedded_themes_selection_background_is_translucent() {
        let registry = load_themes_from_assets(&Assets);
        for (name, config) in registry.themes() {
            let mut theme = Theme::default();
            theme.apply_config(config);
            assert!(
                theme.selection.a > 0.0 && theme.selection.a <= 0.35,
                "theme '{name}' selection alpha {:.3} should remain translucent (<= 0.35)",
                theme.selection.a
            );
        }
    }

    #[test]
    fn test_selection_background_focused_and_unfocused() {
        let base = gpui_kit::hsla(0.58, 0.85, 0.55, 0.30);
        assert_eq!(selection_background(base, true), base);
        assert_eq!(selection_background(base, false), base.opacity(0.5));
    }

    fn parse_css_hex(hex: &str) -> Rgba {
        let stripped = hex.strip_prefix('#').expect("hex color must start with #");
        assert_eq!(stripped.len(), 6, "expected 6-digit hex color, got {hex}");
        let r = u8::from_str_radix(&stripped[0..2], 16).expect("hex r") as f32 / 255.0;
        let g = u8::from_str_radix(&stripped[2..4], 16).expect("hex g") as f32 / 255.0;
        let b = u8::from_str_radix(&stripped[4..6], 16).expect("hex b") as f32 / 255.0;
        Rgba { r, g, b, a: 1.0 }
    }

    #[test]
    fn test_diff_html_palette_contrast_across_all_embedded_themes() {
        let registry = load_themes_from_assets(&Assets);
        let names = theme_names(registry.themes());
        assert_eq!(names.len(), 38);

        for name in names {
            let config = registry.themes().get(&name).unwrap();
            let palette = palette_from_theme_config(config);
            assert_eq!(palette.is_dark, config.mode.is_dark(), "mode mismatch for {name}");

            let bg = parse_css_hex(&palette.bg);
            let surface = parse_css_hex(&palette.surface);
            let fg = parse_css_hex(&palette.fg);
            let muted = parse_css_hex(&palette.muted);
            let mod_bg = parse_css_hex(&palette.mod_bg);
            let mod_fg = parse_css_hex(&palette.mod_fg);
            let rem_bg = parse_css_hex(&palette.rem_bg);
            let rem_fg = parse_css_hex(&palette.rem_fg);
            let add_bg = parse_css_hex(&palette.add_bg);
            let add_fg = parse_css_hex(&palette.add_fg);
            let ok_bg = parse_css_hex(&palette.ok_bg);
            let ok_fg = parse_css_hex(&palette.ok_fg);
            let warn_bg = parse_css_hex(&palette.warn_bg);
            let warn_fg = parse_css_hex(&palette.warn_fg);
            let btn_bg = parse_css_hex(&palette.btn_bg);
            let btn_fg = parse_css_hex(&palette.btn_fg);
            let btn_hover_bg = parse_css_hex(&palette.btn_hover_bg);
            let btn_hover_fg = parse_css_hex(&palette.btn_hover_fg);
            let btn_active_bg = parse_css_hex(&palette.btn_active_bg);
            let btn_active_fg = parse_css_hex(&palette.btn_active_fg);
            let btn_active_hover_bg = parse_css_hex(&palette.btn_active_hover_bg);
            let btn_active_hover_fg = parse_css_hex(&palette.btn_active_hover_fg);

            assert_ne!(palette.btn_hover_bg, palette.btn_bg, "Theme '{name}' btn_hover_bg matches btn_bg");
            assert_ne!(
                palette.btn_active_hover_bg, palette.btn_active_bg,
                "Theme '{name}' btn_active_hover_bg matches btn_active_bg"
            );

            for (pair, c1, c2) in [
                ("fg/bg", fg, bg),
                ("fg/surface", fg, surface),
                ("muted/bg", muted, bg),
                ("muted/surface", muted, surface),
                ("mod_fg/mod_bg", mod_fg, mod_bg),
                ("rem_fg/rem_bg", rem_fg, rem_bg),
                ("add_fg/add_bg", add_fg, add_bg),
                ("ok_fg/ok_bg", ok_fg, ok_bg),
                ("warn_fg/warn_bg", warn_fg, warn_bg),
                ("btn_fg/btn_bg", btn_fg, btn_bg),
                ("btn_hover_fg/btn_hover_bg", btn_hover_fg, btn_hover_bg),
                ("btn_active_fg/btn_active_bg", btn_active_fg, btn_active_bg),
                ("btn_active_hover_fg/btn_active_hover_bg", btn_active_hover_fg, btn_active_hover_bg),
            ] {
                let ratio = contrast_ratio_rgba(c1, c2);
                assert!(ratio >= 4.4, "Theme '{name}' pair '{pair}' contrast {ratio:.2}:1 is below WCAG AA");
            }
        }
    }

    #[test]
    fn test_resolve_diff_html_palette_headless_follow_app_and_custom() {
        let mut settings = Settings {
            light_theme: "Default Light".to_string(),
            dark_theme: "Tokyo Night".to_string(),
            theme_mode: ThemeMode::Dark,
            ..Default::default()
        };

        let follow_dark = resolve_diff_html_palette_headless(&DiffHtmlTheme::FollowApp, &settings);
        let explicit_tokyo = resolve_diff_html_palette_headless(&DiffHtmlTheme::Custom("Tokyo Night".into()), &settings);
        assert!(follow_dark.is_dark);
        assert_eq!(follow_dark, explicit_tokyo);

        settings.theme_mode = ThemeMode::Light;
        let follow_light = resolve_diff_html_palette_headless(&DiffHtmlTheme::FollowApp, &settings);
        assert!(!follow_light.is_dark);
        assert_ne!(follow_light.bg, explicit_tokyo.bg);

        // Unknown custom theme falls back gracefully to app theme
        let fallback = resolve_diff_html_palette_headless(&DiffHtmlTheme::Custom("Nonexistent Theme".into()), &settings);
        assert_eq!(fallback, follow_light);
    }

    #[test]
    fn test_diff_html_theme_options_and_resolve_embedded_theme_name() {
        use gpui_kit::component::select::SelectItem as _;

        let registry = load_themes_from_assets(&Assets);
        let names = theme_names(registry.themes());
        let options = diff_html_theme_items(&names, FOLLOW_APP_THEME_OPTION);
        assert_eq!(options[0].title().as_ref(), FOLLOW_APP_THEME_OPTION);
        assert_eq!(options[0].value(), &DiffHtmlTheme::FollowApp);
        assert_eq!(options.len(), names.len() + 1);

        let ja_options = diff_html_theme_items(&names, "アプリのテーマに従う");
        assert_eq!(ja_options[0].title().as_ref(), "アプリのテーマに従う");
        assert_eq!(ja_options[0].value(), &DiffHtmlTheme::FollowApp);

        let tokyo = options.iter().find(|opt| opt.title().as_ref() == "Tokyo Night").expect("Tokyo Night option");
        assert_eq!(tokyo.value(), &DiffHtmlTheme::Custom("Tokyo Night".into()));

        assert_eq!(resolve_embedded_theme_name("light").as_deref(), Some("Default Light"));
        assert_eq!(resolve_embedded_theme_name("dark").as_deref(), Some("Default Dark"));
        assert_eq!(resolve_embedded_theme_name("tokyo night").as_deref(), Some("Tokyo Night"));
        assert_eq!(resolve_embedded_theme_name("catppuccin mocha").as_deref(), Some("Catppuccin Mocha"));
        assert_eq!(resolve_embedded_theme_name("no-such-theme"), None);
    }
}
