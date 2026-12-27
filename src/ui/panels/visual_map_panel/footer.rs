//! Status footer rendering for hovered pixel details, address offsets, and buffer stats.

use super::legend::VisualMapByteCategoryExt;
use crate::core::editor::Editor;
use crate::core::entropy::EntropyLevel;
use crate::core::format::HexCase;
use crate::core::visual_map::{CgaColor, HoveredPixel, VisualMapByteCategory, VisualMapColorMode as ColorMode};
use crate::settings::appearance::Appearance;
use crate::ui::i18n::labels::{cga_color_label, entropy_level_label, visual_map_byte_category_label, visual_map_color_mode_label};
use crate::ui::views::hex_view::{blend_opaque, ensure_contrast};
use gpui_kit::component::{StyledExt, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;

/// Fixed footer height (two compact lines) so hovering pixels never resizes the canvas above.
const FOOTER_HEIGHT: f32 = 48.0;

/// Resolves an entropy LUT RGBA entry into a WCAG AA legible text color over `theme.secondary`.
pub(crate) fn entropy_badge_text_color(lut_rgba: [u8; 4], theme: &gpui_kit::component::Theme) -> Hsla {
    let raw: Hsla = rgb(u32::from_be_bytes([0, lut_rgba[0], lut_rgba[1], lut_rgba[2]])).into();
    let secondary_bg = if theme.secondary.a >= 1.0 {
        theme.secondary
    } else {
        blend_opaque(theme.background, theme.secondary, theme.secondary.a)
    };
    ensure_contrast(raw, secondary_bg, 4.5)
}

/// Renders the footer bar showing hovered cell information or general buffer stats.
#[allow(clippy::too_many_arguments)]
pub fn render_footer(
    hovered_info: Option<HoveredPixel>,
    editor: Option<&Entity<Editor>>,
    buffer_len: usize,
    total_rows: usize,
    cols: usize,
    pixel_size: usize,
    header_offset: usize,
    color_mode: ColorMode,
    is_big_endian: bool,
    entropy_window: usize,
    theme: &gpui_kit::component::Theme,
    cx: &App,
) -> AnyElement {
    let border_color = theme.border;
    let muted_color = theme.muted_foreground;
    let font_family = cx.global::<Appearance>().font_family.clone();
    let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();

    let (left, right): (AnyElement, AnyElement) = match hovered_info {
        Some(HoveredPixel::SubByte {
            offset,
            sub_idx,
            bit_val,
            mode,
        }) => {
            let display_addr = editor.map(|ed| ed.read(cx).offset_to_address(offset)).unwrap_or(offset);
            let (swatch_color, val_desc, bit_pos_str, mode_name) = match mode {
                ColorMode::Mono1bpp => {
                    let col = if bit_val == 1 { rgb(0xFFFFFF) } else { rgb(0x000000) };
                    let name = if bit_val == 1 {
                        t!("panel.visual_map.footer_mono_white").into_owned()
                    } else {
                        t!("panel.visual_map.footer_mono_black").into_owned()
                    };
                    (
                        col,
                        name,
                        t!("panel.visual_map.footer_bit", bit = 7 - sub_idx).into_owned(),
                        visual_map_color_mode_label(ColorMode::Mono1bpp),
                    )
                }
                ColorMode::Indexed2bpp => {
                    let shade = bit_val * 85;
                    let col = rgb(u32::from_be_bytes([0, shade, shade, shade]));
                    let shade_name = match bit_val {
                        0 => t!("panel.visual_map.footer_shade_black").into_owned(),
                        1 => t!("panel.visual_map.footer_shade_dark").into_owned(),
                        2 => t!("panel.visual_map.footer_shade_light").into_owned(),
                        3 => t!("panel.visual_map.footer_shade_white").into_owned(),
                        _ => String::new(),
                    };
                    (
                        col,
                        format!("{}/3 ({})", bit_val, shade_name),
                        t!("panel.visual_map.footer_bits_range", start = 6 - sub_idx * 2, end = 7 - sub_idx * 2).into_owned(),
                        visual_map_color_mode_label(ColorMode::Indexed2bpp),
                    )
                }
                ColorMode::Indexed4bpp => {
                    let [b, g, r, _] = crate::core::visual_map::cga_16_bgra_lut()[(bit_val & 0x0F) as usize];
                    let col = rgb(u32::from_be_bytes([0, r, g, b]));
                    let name = cga_color_label(CgaColor::from_index(bit_val));
                    let nibble = if sub_idx == 0 {
                        t!("panel.visual_map.footer_high_nibble").into_owned()
                    } else {
                        t!("panel.visual_map.footer_low_nibble").into_owned()
                    };
                    (
                        col,
                        format!("{}/15 ({})", bit_val, name),
                        nibble,
                        visual_map_color_mode_label(ColorMode::Indexed4bpp),
                    )
                }
                _ => (rgb(0x000000), String::new(), String::new(), String::new()),
            };

            let byte_val = editor
                .and_then(|ed| {
                    let doc = ed.read(cx).document.read().ok()?;
                    doc.buffer().get_range(offset, 1).first().copied()
                })
                .unwrap_or(0);

            let left = h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .font_family(font_family.clone())
                        .text_color(theme.foreground)
                        .child(hex_case.format_prefixed_pad(display_addr, 8)),
                )
                .child(div().text_color(muted_color).child("|"))
                .child(
                    div()
                        .font_family(font_family.clone())
                        .text_color(theme.foreground)
                        .child(hex_case.format_prefixed_pad(byte_val as usize, 2)),
                )
                .child(
                    div()
                        .px_1()
                        .py_0p5()
                        .rounded_sm()
                        .bg(theme.muted)
                        .font_family(font_family.clone())
                        .text_color(theme.foreground)
                        .child(bit_pos_str),
                )
                .into_any_element();

            let right = h_flex()
                .gap_1p5()
                .items_center()
                .child(div().w_3().h_3().rounded_sm().bg(swatch_color).border_1().border_color(theme.border))
                .child(div().font_family(font_family).text_color(theme.foreground).child(val_desc))
                .child(
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded_sm()
                        .bg(theme.secondary)
                        .text_color(theme.secondary_foreground)
                        .font_medium()
                        .child(mode_name),
                )
                .into_any_element();

            (left, right)
        }
        Some(HoveredPixel::PlanarTile {
            offset,
            tile_idx,
            in_tile_x,
            in_tile_y,
            color_idx,
            bp0,
            bp1,
            bp2,
            bp3,
        }) => {
            let display_addr = editor.map(|ed| ed.read(cx).offset_to_address(offset)).unwrap_or(offset);
            let [b, g, r, _] = crate::core::visual_map::cga_16_bgra_lut()[(color_idx & 0x0F) as usize];
            let swatch_color = rgb(u32::from_be_bytes([0, r, g, b]));
            let name = cga_color_label(CgaColor::from_index(color_idx));

            let left = h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .font_family(font_family.clone())
                        .text_color(theme.foreground)
                        .child(hex_case.format_prefixed_pad(display_addr, 8)),
                )
                .child(div().text_color(muted_color).child("|"))
                .child(
                    div()
                        .font_family(font_family.clone())
                        .text_color(theme.foreground)
                        .child(t!("panel.visual_map.footer_tile", tile = tile_idx, x = in_tile_x, y = in_tile_y).into_owned()),
                )
                .child(
                    div()
                        .px_1()
                        .py_0p5()
                        .rounded_sm()
                        .bg(theme.muted)
                        .font_family(font_family.clone())
                        .text_color(theme.foreground)
                        .child(format!(
                            "BP:[{} {} {} {}]",
                            hex_case.format_byte(bp0),
                            hex_case.format_byte(bp1),
                            hex_case.format_byte(bp2),
                            hex_case.format_byte(bp3)
                        )),
                )
                .into_any_element();

            let right = h_flex()
                .gap_1p5()
                .items_center()
                .child(div().w_3().h_3().rounded_sm().bg(swatch_color).border_1().border_color(theme.border))
                .child(
                    div()
                        .font_family(font_family)
                        .text_color(theme.foreground)
                        .child(format!("{color_idx}/15 ({name})")),
                )
                .child(
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded_sm()
                        .bg(theme.secondary)
                        .text_color(theme.secondary_foreground)
                        .font_medium()
                        .child(visual_map_color_mode_label(ColorMode::Planar4bpp)),
                )
                .into_any_element();

            (left, right)
        }
        Some(HoveredPixel::Rgb16 { offset, raw_val, b0, b1, mode }) => {
            let display_addr = editor.map(|ed| ed.read(cx).offset_to_address(offset)).unwrap_or(offset);
            let (r, g, b, r_bits, g_bits, b_bits, mode_name) = match mode {
                ColorMode::Rgb565 => {
                    let (r8, g8, b8) = crate::core::visual_map::rgb565_to_rgb888(raw_val);
                    let r5 = (raw_val >> 11) & 0x1F;
                    let g6 = (raw_val >> 5) & 0x3F;
                    let b5 = raw_val & 0x1F;
                    (r8, g8, b8, r5, g6, b5, "RGB 565")
                }
                ColorMode::Rgb555 => {
                    let (r8, g8, b8) = crate::core::visual_map::rgb555_to_rgb888(raw_val);
                    let r5 = (raw_val >> 10) & 0x1F;
                    let g5 = (raw_val >> 5) & 0x1F;
                    let b5 = raw_val & 0x1F;
                    (r8, g8, b8, r5, g5, b5, "RGB 555")
                }
                _ => (0, 0, 0, 0, 0, 0, "RGB"),
            };
            let swatch_color = rgb(u32::from_be_bytes([0, r, g, b]));

            let left = h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .font_family(font_family.clone())
                        .text_color(theme.foreground)
                        .child(hex_case.format_prefixed_pad(display_addr, 8)),
                )
                .child(div().text_color(muted_color).child("|"))
                .child(
                    div()
                        .font_family(font_family.clone())
                        .text_color(theme.foreground)
                        .child(hex_case.format_prefixed_pad(raw_val as usize, 4)),
                )
                .child(
                    div()
                        .px_1()
                        .py_0p5()
                        .rounded_sm()
                        .bg(theme.muted)
                        .font_family(font_family.clone())
                        .text_color(theme.foreground)
                        .child(format!("[{} {}]", hex_case.format_byte(b0), hex_case.format_byte(b1))),
                )
                .into_any_element();

            let right = h_flex()
                .gap_1p5()
                .items_center()
                .child(div().w_3().h_3().rounded_sm().bg(swatch_color).border_1().border_color(theme.border))
                .child(
                    div()
                        .font_family(font_family)
                        .text_color(theme.foreground)
                        .child(format!("RGB({}, {}, {})", r, g, b)),
                )
                .child(
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded_sm()
                        .bg(theme.muted)
                        .text_color(muted_color)
                        .child(format!("R:{} G:{} B:{}", r_bits, g_bits, b_bits)),
                )
                .child(
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded_sm()
                        .bg(theme.secondary)
                        .text_color(theme.secondary_foreground)
                        .font_medium()
                        .child(mode_name),
                )
                .into_any_element();

            (left, right)
        }
        Some(HoveredPixel::Rgb24 { offset, b0, b1, b2, mode }) => {
            let display_addr = editor.map(|ed| ed.read(cx).offset_to_address(offset)).unwrap_or(offset);
            let (r, g, b, mode_name) = match mode {
                ColorMode::Rgb888 => (b0, b1, b2, "RGB 888"),
                ColorMode::Bgr888 => (b2, b1, b0, "BGR 888"),
                _ => (0, 0, 0, "RGB 24"),
            };
            let swatch_color = rgb(u32::from_be_bytes([0, r, g, b]));
            let raw_val = u32::from_be_bytes([0, b0, b1, b2]);

            let left = h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .font_family(font_family.clone())
                        .text_color(theme.foreground)
                        .child(hex_case.format_prefixed_pad(display_addr, 8)),
                )
                .child(div().text_color(muted_color).child("|"))
                .child(
                    div()
                        .font_family(font_family.clone())
                        .text_color(theme.foreground)
                        .child(hex_case.format_prefixed_pad(raw_val as usize, 6)),
                )
                .child(
                    div()
                        .px_1()
                        .py_0p5()
                        .rounded_sm()
                        .bg(theme.muted)
                        .font_family(font_family.clone())
                        .text_color(theme.foreground)
                        .child(format!(
                            "[{} {} {}]",
                            hex_case.format_byte(b0),
                            hex_case.format_byte(b1),
                            hex_case.format_byte(b2)
                        )),
                )
                .into_any_element();

            let right = h_flex()
                .gap_1p5()
                .items_center()
                .child(div().w_3().h_3().rounded_sm().bg(swatch_color).border_1().border_color(theme.border))
                .child(
                    div()
                        .font_family(font_family)
                        .text_color(theme.foreground)
                        .child(format!("RGB({}, {}, {})", r, g, b)),
                )
                .child(
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded_sm()
                        .bg(theme.secondary)
                        .text_color(theme.secondary_foreground)
                        .font_medium()
                        .child(mode_name),
                )
                .into_any_element();

            (left, right)
        }
        Some(HoveredPixel::Rgb32 { offset, b0, b1, b2, b3, mode }) => {
            let display_addr = editor.map(|ed| ed.read(cx).offset_to_address(offset)).unwrap_or(offset);
            let (r, g, b, a, mode_name) = match mode {
                ColorMode::Rgba => (b0, b1, b2, b3, "RGBA"),
                ColorMode::Argb => (b1, b2, b3, b0, "ARGB"),
                ColorMode::Bgra => (b2, b1, b0, b3, "BGRA"),
                _ => (0, 0, 0, 255, "RGBA 32"),
            };
            let swatch_color = rgba(u32::from_be_bytes([r, g, b, a]));
            let raw_val = u32::from_be_bytes([b0, b1, b2, b3]);

            let left = h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .font_family(font_family.clone())
                        .text_color(theme.foreground)
                        .child(hex_case.format_prefixed_pad(display_addr, 8)),
                )
                .child(div().text_color(muted_color).child("|"))
                .child(
                    div()
                        .font_family(font_family.clone())
                        .text_color(theme.foreground)
                        .child(hex_case.format_prefixed_pad(raw_val as usize, 8)),
                )
                .child(
                    div()
                        .px_1()
                        .py_0p5()
                        .rounded_sm()
                        .bg(theme.muted)
                        .font_family(font_family.clone())
                        .text_color(theme.foreground)
                        .child(format!(
                            "[{} {} {} {}]",
                            hex_case.format_byte(b0),
                            hex_case.format_byte(b1),
                            hex_case.format_byte(b2),
                            hex_case.format_byte(b3)
                        )),
                )
                .into_any_element();

            let right = h_flex()
                .gap_1p5()
                .items_center()
                .child(div().w_3().h_3().rounded_sm().bg(swatch_color).border_1().border_color(theme.border))
                .child(
                    div()
                        .font_family(font_family)
                        .text_color(theme.foreground)
                        .child(format!("RGBA({}, {}, {}, {})", r, g, b, a)),
                )
                .child(
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded_sm()
                        .bg(theme.secondary)
                        .text_color(theme.secondary_foreground)
                        .font_medium()
                        .child(mode_name),
                )
                .into_any_element();

            (left, right)
        }
        Some(HoveredPixel::Byte(offset, byte)) => {
            let display_addr = editor.map(|ed| ed.read(cx).offset_to_address(offset)).unwrap_or(offset);

            let left = h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .font_family(font_family.clone())
                        .text_color(theme.foreground)
                        .child(hex_case.format_prefixed_pad(display_addr, 8)),
                )
                .child(div().text_color(muted_color).child("|"))
                .child(div().font_family(font_family.clone()).text_color(theme.foreground).child(format!(
                    "{} ({})",
                    hex_case.format_prefixed_pad(byte as usize, 2),
                    byte
                )))
                .child(
                    div()
                        .px_1()
                        .py_0p5()
                        .rounded_sm()
                        .bg(theme.muted)
                        .font_family(font_family.clone())
                        .text_color(theme.foreground)
                        .child(if color_mode == ColorMode::Vga256 {
                            t!("panel.visual_map.footer_color_idx", idx = byte).into_owned()
                        } else if (32..=126).contains(&byte) {
                            format!("'{}'", byte as char)
                        } else if byte == 0 {
                            "NUL".to_string()
                        } else {
                            hex_case.format_prefixed_pad(byte as usize, 2)
                        }),
                )
                .into_any_element();

            let right = if color_mode == ColorMode::Vga256 {
                let [b, g, r, _] = crate::core::visual_map::vga256_bgra_lut()[byte as usize];
                let swatch_color = rgb(u32::from_be_bytes([0, r, g, b]));
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .child(div().w_3().h_3().rounded_sm().bg(swatch_color).border_1().border_color(theme.border))
                    .child(
                        div()
                            .font_family(font_family)
                            .text_color(theme.foreground)
                            .child(format!("RGB({}, {}, {})", r, g, b)),
                    )
                    .child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_sm()
                            .bg(theme.secondary)
                            .text_color(theme.secondary_foreground)
                            .font_medium()
                            .child(visual_map_color_mode_label(ColorMode::Vga256)),
                    )
                    .into_any_element()
            } else {
                let cat = VisualMapByteCategory::of(byte);
                let entropy_info = editor.and_then(|ed| {
                    let doc = ed.read(cx).document.read().ok()?;
                    let h = crate::core::entropy::shannon_entropy_at(doc.buffer().data(), offset, entropy_window);
                    let norm = (h / 8.0) as f32;
                    let idx = crate::core::entropy::normalized_to_lut_index(norm);
                    let lut_rgba = crate::core::entropy::entropy_lut()[idx];
                    let color = entropy_badge_text_color(lut_rgba, theme);
                    Some((h, norm, color))
                });

                h_flex()
                    .gap_1p5()
                    .items_center()
                    .children(entropy_info.map(|(h, norm, color)| {
                        let label = entropy_level_label(EntropyLevel::from_bits(h));
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_sm()
                            .bg(theme.secondary)
                            .text_color(color)
                            .font_medium()
                            .child(format!("H: {:.2} ({:.0}%) {}", h, norm * 100.0, label))
                    }))
                    .child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_sm()
                            .bg(theme.secondary)
                            .text_color(cat.color(theme))
                            .font_medium()
                            .child(visual_map_byte_category_label(cat)),
                    )
                    .into_any_element()
            };

            (left, right)
        }
        None => {
            let cursor_str = editor.map(|ed| {
                let cur = ed.read(cx).cursor_address();
                t!("panel.visual_map.footer_cursor", addr = hex_case.format_prefixed_pad(cur, 8)).into_owned()
            });

            let extra_spec = if color_mode == ColorMode::Entropy {
                format!(" | {}", t!("panel.visual_map.footer_win", size = entropy_window))
            } else if color_mode.is_rgb_16() {
                format!(" | {}", if is_big_endian { "BE" } else { "LE" })
            } else {
                String::new()
            };

            let left = h_flex()
                .gap_2()
                .items_center()
                .text_color(muted_color)
                .child(crate::core::format::format_size_friendly(buffer_len))
                .child("|")
                .child(t!("panel.visual_map.footer_rows", rows = crate::core::format::format_with_commas(total_rows)).into_owned())
                .when_some(cursor_str, |el, c| el.child("|").child(div().font_family(font_family.clone()).child(c)))
                .into_any_element();

            let offset_spec = if header_offset > 0 {
                format!(" | +{}B", header_offset)
            } else {
                String::new()
            };

            let right = div()
                .text_color(muted_color)
                .child(format!(
                    "{}{}{}",
                    t!("panel.visual_map.footer_cols", cols = cols, scale = pixel_size),
                    extra_spec,
                    offset_spec
                ))
                .into_any_element();

            (left, right)
        }
    };

    v_flex()
        .w_full()
        .h(px(FOOTER_HEIGHT))
        .flex_shrink_0()
        .justify_center()
        .gap_1()
        .px_2()
        .py_1()
        .border_t_1()
        .border_color(border_color)
        .text_xs()
        .overflow_hidden()
        .child(div().w_full().min_w_0().overflow_hidden().whitespace_nowrap().child(left))
        .child(div().w_full().min_w_0().overflow_hidden().whitespace_nowrap().child(right))
        .into_any_element()
}
