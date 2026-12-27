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
