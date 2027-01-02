use super::VisualMapPanelEvent;
use super::footer::entropy_badge_text_color;
use crate::assets::Assets;
use crate::core::entropy::entropy_lut;
use crate::settings::{DEFAULT_DARK_THEME, DEFAULT_LIGHT_THEME};
use crate::theme::load_themes_from_assets;
use crate::ui::views::hex_view::blend_opaque;
use gpui_kit::component::theme::Theme;
use gpui_kit::{Hsla, Rgba};

fn rel_luminance(color: Hsla) -> f32 {
    fn channel_to_linear(v: f32) -> f32 {
        let v = v.clamp(0.0, 1.0);
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    }
    let rgba = Rgba::from(color);
    0.2126 * channel_to_linear(rgba.r) + 0.7152 * channel_to_linear(rgba.g) + 0.0722 * channel_to_linear(rgba.b)
}

fn contrast_ratio(c1: Hsla, c2: Hsla) -> f32 {
    let l1 = rel_luminance(c1);
    let l2 = rel_luminance(c2);
    let (lighter, darker) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
    (lighter + 0.05) / (darker + 0.05)
}

#[test]
fn test_visual_map_panel_event_navigate_to() {
    let event = VisualMapPanelEvent::NavigateTo { offset: 0x1234 };
    assert_eq!(event, VisualMapPanelEvent::NavigateTo { offset: 0x1234 });
    match event {
        VisualMapPanelEvent::NavigateTo { offset } => assert_eq!(offset, 0x1234),
    }
}

#[test]
fn test_entropy_badge_text_color_meets_wcag_aa_on_light_and_dark_themes() {
    let registry = load_themes_from_assets(&Assets);
    for name in [DEFAULT_LIGHT_THEME, DEFAULT_DARK_THEME] {
        let config = registry.themes().get(name).expect("default theme should exist");
        let mut theme = Theme::default();
        theme.apply_config(config);
        let secondary_bg = if theme.secondary.a >= 1.0 {
            theme.secondary
        } else {
            blend_opaque(theme.background, theme.secondary, theme.secondary.a)
        };
        for (idx, &lut_rgba) in entropy_lut().iter().enumerate() {
            let fg = entropy_badge_text_color(lut_rgba, &theme);
            let ratio = contrast_ratio(fg, secondary_bg);
            assert!(ratio >= 4.5, "{name} entropy LUT[{idx}] contrast {ratio:.2}:1 is below WCAG AA (4.5:1)");
        }
    }
}

#[test]
fn test_physical_dimensions_bounded_by_max_visible_cols() {
    let (w, h) = super::element::compute_physical_dimensions(4096, 40, 100, 16, 16);
    assert_eq!((w, h), (40 * 16, 100 * 16));
}

#[test]
fn test_cache_key_differs_on_data_category_palette_change() {
    use super::cache::VisualMapCacheKey;
    use crate::core::visual_map::VisualMapColorMode as ColorMode;

    let k1 = VisualMapCacheKey::new(64, 2, 0, ColorMode::DataCategory, 256, 1024, 1, 200.0, 400.0, 2.0, false, 0, Some(111));
    let k2 = VisualMapCacheKey::new(64, 2, 0, ColorMode::DataCategory, 256, 1024, 1, 200.0, 400.0, 2.0, false, 0, Some(222));
    assert_ne!(k1, k2);
}

#[test]
fn test_scroll_offset_does_not_overflow_past_i32_max() {
    let total_rows = 3_000_000_000usize;
    let next = super::compute_scrolled_offset(100, total_rows, 50, 10);
    assert_eq!(next, 110);
    let prev = super::compute_scrolled_offset(100, total_rows, 50, -25);
    assert_eq!(prev, 75);
    let clamped = super::compute_scrolled_offset(total_rows, total_rows, 50, 100);
    assert_eq!(clamped, total_rows - 50);
}

#[test]
fn test_clamp_header_offset_for_smaller_buffer() {
    assert_eq!(super::clamp_header_offset_for_buffer(100, 32), 31);
    assert_eq!(super::clamp_header_offset_for_buffer(100, 0), 0);
    assert_eq!(super::clamp_header_offset_for_buffer(8, 32), 8);
}
