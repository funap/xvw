//! Legend chips and descriptions for each visual map color mode.

use crate::core::visual_map::{VisualMapByteCategory, VisualMapColorMode as ColorMode};
use crate::ui::i18n::labels::visual_map_byte_category_short_label;
use gpui_kit::component::{StyledExt, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;

pub trait VisualMapByteCategoryExt {
    fn color(self, theme: &gpui_kit::component::Theme) -> Hsla;
}

impl VisualMapByteCategoryExt for VisualMapByteCategory {
    fn color(self, theme: &gpui_kit::component::Theme) -> Hsla {
        match self {
            VisualMapByteCategory::Null => theme.muted_foreground,
            VisualMapByteCategory::Control => theme.red,
            VisualMapByteCategory::Space => theme.blue,
            VisualMapByteCategory::Ascii => theme.green,
            VisualMapByteCategory::Extended => theme.magenta,
        }
    }
}

fn legend_chip(color: Hsla, label: impl Into<SharedString>, border: bool, theme: &gpui_kit::component::Theme) -> AnyElement {
    let mut swatch = div().w_2().h_2().rounded_sm().bg(color);
    if border {
        swatch = swatch.border_1().border_color(theme.border);
    }
    h_flex()
        .gap_1()
        .items_center()
        .child(swatch)
        .child(div().text_color(theme.muted_foreground).child(label.into()))
        .into_any_element()
}

fn cga_chips(theme: &gpui_kit::component::Theme) -> Vec<AnyElement> {
    let lut = crate::core::visual_map::cga_16_bgra_lut();
    (0..16)
        .map(|i| {
            let [b, g, r, _] = lut[i];
            div()
                .w_2p5()
                .h_2p5()
                .rounded_sm()
                .bg(rgb(u32::from_be_bytes([0, r, g, b])))
                .border_1()
                .border_color(theme.border)
                .into_any_element()
        })
        .collect()
}

/// Renders the color palette legend bar at the bottom of the visual map panel.
pub fn render_legend(color_mode: ColorMode, theme: &gpui_kit::component::Theme) -> Option<AnyElement> {
    let muted_color = theme.muted_foreground;
    let mut row = h_flex()
        .flex_wrap()
        .gap_2()
        .px_3()
        .py_1()
        .border_t_1()
        .border_color(theme.border)
        .bg(theme.muted)
        .text_xs()
        .items_center();

    match color_mode {
        ColorMode::DataCategory => {
            row = row
                .child(legend_chip(
                    VisualMapByteCategory::Null.color(theme),
                    visual_map_byte_category_short_label(VisualMapByteCategory::Null),
                    false,
                    theme,
                ))
                .child(legend_chip(
                    VisualMapByteCategory::Control.color(theme),
                    visual_map_byte_category_short_label(VisualMapByteCategory::Control),
                    false,
                    theme,
                ))
                .child(legend_chip(
                    VisualMapByteCategory::Space.color(theme),
                    visual_map_byte_category_short_label(VisualMapByteCategory::Space),
                    false,
                    theme,
                ))
                .child(legend_chip(
                    VisualMapByteCategory::Ascii.color(theme),
                    visual_map_byte_category_short_label(VisualMapByteCategory::Ascii),
                    false,
                    theme,
                ))
                .child(legend_chip(
                    VisualMapByteCategory::Extended.color(theme),
                    visual_map_byte_category_short_label(VisualMapByteCategory::Extended),
                    false,
                    theme,
                ));
        }
        ColorMode::Entropy => {
            let color_chip = |norm: f32| {
                let idx = crate::core::entropy::normalized_to_lut_index(norm);
                let [r, g, b, _] = crate::core::entropy::entropy_lut()[idx];
                rgb(u32::from_be_bytes([0, r, g, b]))
            };
            row = row
                .child(legend_chip(
                    color_chip(0.0).into(),
                    t!("panel.visual_map.legend_uniform").into_owned(),
                    false,
                    theme,
                ))
                .child(legend_chip(
                    color_chip(0.35).into(),
                    t!("panel.visual_map.legend_low").into_owned(),
                    false,
                    theme,
                ))
                .child(legend_chip(
                    color_chip(0.60).into(),
                    t!("panel.visual_map.legend_text_code").into_owned(),
                    false,
                    theme,
                ))
                .child(legend_chip(
                    color_chip(0.80).into(),
                    t!("panel.visual_map.legend_high").into_owned(),
                    false,
                    theme,
                ))
                .child(legend_chip(
                    color_chip(1.0).into(),
                    t!("panel.visual_map.legend_packed").into_owned(),
                    false,
                    theme,
                ));
        }
        ColorMode::Mono1bpp => {
            row = row
                .child(legend_chip(
                    rgb(0x000000).into(),
                    t!("panel.visual_map.legend_mono_0").into_owned(),
                    true,
                    theme,
                ))
                .child(legend_chip(
                    rgb(0xFFFFFF).into(),
                    t!("panel.visual_map.legend_mono_1").into_owned(),
                    true,
                    theme,
                ))
                .child(div().text_color(muted_color).child(t!("panel.visual_map.legend_mono_note").into_owned()));
        }
        ColorMode::Indexed2bpp => {
            row = row
                .child(legend_chip(
                    rgb(0x000000).into(),
                    t!("panel.visual_map.legend_2bpp_00").into_owned(),
                    true,
                    theme,
                ))
                .child(legend_chip(
                    rgb(0x555555).into(),
                    t!("panel.visual_map.legend_2bpp_01").into_owned(),
                    true,
                    theme,
                ))
                .child(legend_chip(
                    rgb(0xAAAAAA).into(),
                    t!("panel.visual_map.legend_2bpp_10").into_owned(),
                    true,
                    theme,
                ))
                .child(legend_chip(
                    rgb(0xFFFFFF).into(),
                    t!("panel.visual_map.legend_2bpp_11").into_owned(),
                    true,
                    theme,
                ))
                .child(div().text_color(muted_color).child(t!("panel.visual_map.legend_2bpp_note").into_owned()));
        }
        ColorMode::Indexed4bpp => {
            row = row
                .child(
                    div()
                        .text_color(muted_color)
                        .font_medium()
                        .child(t!("panel.visual_map.legend_4bpp_title").into_owned()),
                )
                .children(cga_chips(theme))
                .child(div().text_color(muted_color).child(t!("panel.visual_map.legend_4bpp_range").into_owned()));
        }
        ColorMode::Planar4bpp => {
            row = row
                .child(
                    div()
                        .text_color(muted_color)
                        .font_medium()
                        .child(t!("panel.visual_map.legend_planar_title").into_owned()),
                )
                .children(cga_chips(theme))
                .child(div().text_color(muted_color).child(t!("panel.visual_map.legend_4bpp_range").into_owned()));
        }
        ColorMode::Vga256 => {
            row = row
                .child(
                    div()
                        .text_color(muted_color)
                        .font_medium()
                        .child(t!("panel.visual_map.legend_vga_title").into_owned()),
                )
                .child(div().text_color(muted_color).child(t!("panel.visual_map.legend_vga_desc").into_owned()));
        }
        ColorMode::Rgb565 => {
            row = row
                .child(legend_chip(rgb(0xFF0000).into(), "R: 5b [11..15]", false, theme))
                .child(legend_chip(rgb(0x00FF00).into(), "G: 6b [5..10]", false, theme))
                .child(legend_chip(rgb(0x0000FF).into(), "B: 5b [0..4]", false, theme));
        }
        ColorMode::Rgb555 => {
            let x_col = theme.muted_foreground;
            row = row
                .child(legend_chip(x_col, "X: 1b [15]", false, theme))
                .child(legend_chip(rgb(0xFF0000).into(), "R: 5b [10..14]", false, theme))
                .child(legend_chip(rgb(0x00FF00).into(), "G: 5b [5..9]", false, theme))
                .child(legend_chip(rgb(0x0000FF).into(), "B: 5b [0..4]", false, theme));
        }
        ColorMode::Rgb888 => {
            row = row
                .child(legend_chip(rgb(0xFF0000).into(), "R: 8b [0]", false, theme))
                .child(legend_chip(rgb(0x00FF00).into(), "G: 8b [1]", false, theme))
                .child(legend_chip(rgb(0x0000FF).into(), "B: 8b [2]", false, theme));
        }
        ColorMode::Bgr888 => {
            row = row
                .child(legend_chip(rgb(0x0000FF).into(), "B: 8b [0]", false, theme))
                .child(legend_chip(rgb(0x00FF00).into(), "G: 8b [1]", false, theme))
                .child(legend_chip(rgb(0xFF0000).into(), "R: 8b [2]", false, theme));
        }
        ColorMode::Rgba => {
            let a_col = theme.muted_foreground;
            row = row
                .child(legend_chip(rgb(0xFF0000).into(), "R: 8b [0]", false, theme))
                .child(legend_chip(rgb(0x00FF00).into(), "G: 8b [1]", false, theme))
                .child(legend_chip(rgb(0x0000FF).into(), "B: 8b [2]", false, theme))
                .child(legend_chip(a_col, "A: 8b [3]", false, theme));
        }
        ColorMode::Argb => {
            let a_col = theme.muted_foreground;
            row = row
                .child(legend_chip(a_col, "A: 8b [0]", false, theme))
                .child(legend_chip(rgb(0xFF0000).into(), "R: 8b [1]", false, theme))
                .child(legend_chip(rgb(0x00FF00).into(), "G: 8b [2]", false, theme))
                .child(legend_chip(rgb(0x0000FF).into(), "B: 8b [3]", false, theme));
        }
        ColorMode::Bgra => {
            let a_col = theme.muted_foreground;
            row = row
                .child(legend_chip(rgb(0x0000FF).into(), "B: 8b [0]", false, theme))
                .child(legend_chip(rgb(0x00FF00).into(), "G: 8b [1]", false, theme))
                .child(legend_chip(rgb(0xFF0000).into(), "R: 8b [2]", false, theme))
                .child(legend_chip(a_col, "A: 8b [3]", false, theme));
        }
        _ => return None,
    }

    Some(row.into_any_element())
}

#[cfg(test)]
mod tests {
    use super::VisualMapByteCategoryExt;
    use crate::assets::Assets;
    use crate::core::visual_map::VisualMapByteCategory;
    use crate::settings::{DEFAULT_DARK_THEME, DEFAULT_LIGHT_THEME};
    use crate::theme::load_themes_from_assets;
    use crate::ui::panels::visual_map_panel::element::category_palette_from_theme;

    #[test]
    fn test_extended_byte_category_uses_magenta_and_matches_element_palette() {
        let registry = load_themes_from_assets(&Assets);
        for name in [DEFAULT_LIGHT_THEME, DEFAULT_DARK_THEME] {
            let config = registry.themes().get(name).expect("default theme should exist");
            let mut theme = gpui_kit::component::Theme::default();
            theme.apply_config(config);

            let extended = VisualMapByteCategory::Extended.color(&theme);
            assert_eq!(extended, theme.magenta);
            assert_ne!(extended, theme.accent);

            let palette = category_palette_from_theme(&theme);
            let rgb = extended.to_rgb();
            let expected_bgra = [
                (rgb.b * 255.0).clamp(0.0, 255.0) as u8,
                (rgb.g * 255.0).clamp(0.0, 255.0) as u8,
                (rgb.r * 255.0).clamp(0.0, 255.0) as u8,
                (rgb.a * 255.0).clamp(0.0, 255.0) as u8,
            ];
            assert_eq!(palette.extended, expected_bgra);
        }
    }
}
