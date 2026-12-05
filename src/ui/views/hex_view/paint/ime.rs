use super::super::input_controller::{ImeComposition, utf16_range_to_utf8};
use super::super::types::VERTICAL_SCROLLBAR_WIDTH;
use gpui_kit::{App, BorderStyle, Bounds, Font, Hsla, Pixels, ShapedLine, SharedString, TextAlign, TextRun, Window, fill, hsla, outline, point, px, size};
use std::ops::Range;

/// Horizontal padding inside the inline IME preedit overlay box.
pub const IME_PREEDIT_PADDING_X: f32 = 3.0;

/// Computes the clamped left `x` coordinate for the inline IME preedit box so it stays
/// visible within `[viewport_left, viewport_right]` while anchored at `cursor_x`.
pub fn ime_preedit_box_origin_x(cursor_x: f32, box_width: f32, viewport_left: f32, viewport_right: f32) -> f32 {
    let available_right = viewport_right.max(viewport_left);
    let max_x = (available_right - box_width).max(viewport_left);
    cursor_x.clamp(viewport_left, max_x)
}

/// Shapes the active IME preedit text in the HexView font.
pub fn shape_ime_preedit(text: &str, font: &Font, font_size: Pixels, color: Hsla, window: &Window) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: font.clone(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window.text_system().shape_line(SharedString::from(text.to_string()), font_size, &[run], None)
}

/// Computes the window-space bounds of `range_utf16` inside an active IME preedit box.
pub fn ime_preedit_range_bounds(
    composition: &ImeComposition,
    range_utf16: Range<usize>,
    cursor_bounds: Bounds<Pixels>,
    list_bounds: Bounds<Pixels>,
    font: &Font,
    font_size: Pixels,
    window: &Window,
) -> Bounds<Pixels> {
    let shaped = shape_ime_preedit(&composition.text, font, font_size, hsla(0.0, 0.0, 0.0, 1.0), window);
    let text_width = f32::from(shaped.width);
    let box_width = text_width + IME_PREEDIT_PADDING_X * 2.0;
    let viewport_left = f32::from(list_bounds.left()) + 4.0;
    let viewport_right = f32::from(list_bounds.right()) - VERTICAL_SCROLLBAR_WIDTH - 4.0;
    let box_x = ime_preedit_box_origin_x(f32::from(cursor_bounds.origin.x), box_width, viewport_left, viewport_right);

    let utf8_range = utf16_range_to_utf8(&composition.text, range_utf16);
    let start_x = f32::from(shaped.x_for_index(utf8_range.start));
    let end_x = f32::from(shaped.x_for_index(utf8_range.end));
    let span_width = (end_x - start_x).max(1.0);

    Bounds::new(
        point(px(box_x + IME_PREEDIT_PADDING_X + start_x), cursor_bounds.origin.y),
        size(px(span_width), cursor_bounds.size.height),
    )
}

pub struct ImePreeditPaintParams<'a> {
    pub composition: &'a ImeComposition,
    pub cursor_bounds: Bounds<Pixels>,
    pub list_bounds: Bounds<Pixels>,
    pub font: &'a Font,
    pub font_size: Pixels,
    pub row_height: f32,
    pub bg_color: Hsla,
    pub fg_color: Hsla,
    pub caret_color: Hsla,
    pub selection_bg: Hsla,
}

/// Paints the uncommitted IME preedit text inline at the ASCII cursor with native-style
/// underlines, active conversion clause highlight, and caret indicator.
pub fn paint_ime_preedit(params: ImePreeditPaintParams<'_>, window: &mut Window, cx: &mut App) {
    if params.composition.text.is_empty() {
        return;
    }

    let shaped = shape_ime_preedit(&params.composition.text, params.font, params.font_size, params.fg_color, window);
    let text_width = f32::from(shaped.width).max(f32::from(params.cursor_bounds.size.width));
    let box_width = text_width + IME_PREEDIT_PADDING_X * 2.0;
    let viewport_left = f32::from(params.list_bounds.left()) + 4.0;
    let viewport_right = f32::from(params.list_bounds.right()) - VERTICAL_SCROLLBAR_WIDTH - 4.0;
    let box_x = ime_preedit_box_origin_x(f32::from(params.cursor_bounds.origin.x), box_width, viewport_left, viewport_right);
    let row_y = params.cursor_bounds.origin.y;
    let line_height = px(params.row_height);

    let box_bounds = Bounds::new(point(px(box_x), row_y), size(px(box_width), line_height));

    // Opaque surface backdrop + subtle border so preedit is always legible over underlying bytes
    window.paint_quad(fill(box_bounds, params.bg_color).corner_radii(px(2.0)));
    window.paint_quad(
        outline(box_bounds, params.caret_color.opacity(0.65), BorderStyle::Solid)
            .border_widths(px(1.0))
            .corner_radii(px(2.0)),
    );

    let text_origin_x = px(box_x + IME_PREEDIT_PADDING_X);
    let sel = &params.composition.selected_range;
    let sel_start_x = shaped.x_for_index(sel.start);
    let sel_end_x = shaped.x_for_index(sel.end);

    // Highlight active conversion clause when selection is non-empty
    if sel.start < sel.end && params.selection_bg.a > 0.0 {
        let clause_bounds = Bounds::new(
            point(text_origin_x + sel_start_x, row_y + px(1.0)),
            size((sel_end_x - sel_start_x).max(px(1.0)), px(params.row_height - 2.0)),
        );
        window.paint_quad(fill(clause_bounds, params.selection_bg));
    }

    // Paint preedit text
    let _ = shaped.paint(point(text_origin_x, row_y + px(2.0)), line_height, TextAlign::Left, None, window, cx);

    // Base thin underline across the entire marked text
    let base_ul_bounds = Bounds::new(
        point(text_origin_x, row_y + px(params.row_height - 2.0)),
        size(shaped.width.max(px(1.0)), px(1.0)),
    );
    window.paint_quad(fill(base_ul_bounds, params.fg_color.opacity(0.55)));

    if sel.start < sel.end {
        // Thick accent underline under the active conversion clause
        let active_ul_bounds = Bounds::new(
            point(text_origin_x + sel_start_x, row_y + px(params.row_height - 3.0)),
            size((sel_end_x - sel_start_x).max(px(1.0)), px(2.0)),
        );
        window.paint_quad(fill(active_ul_bounds, params.caret_color));
    } else {
        // Caret inside preedit when editing uncommitted kana
        let caret_height = (params.row_height * 0.80).max(1.0);
        let caret_top = row_y + px((params.row_height - caret_height) * 0.5);
        let caret_bounds = Bounds::new(point(text_origin_x + sel_start_x, caret_top), size(px(1.5), px(caret_height)));
        window.paint_quad(fill(caret_bounds, params.caret_color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ime_preedit_box_origin_x_clamps_to_viewport() {
        // Fits comfortably inside viewport
        assert!((ime_preedit_box_origin_x(200.0, 80.0, 10.0, 500.0) - 200.0).abs() < 0.01);
        // Near right edge: shifts left so full preedit stays visible
        assert!((ime_preedit_box_origin_x(460.0, 80.0, 10.0, 500.0) - 420.0).abs() < 0.01);
        // Box wider than viewport: aligns to viewport_left
        assert!((ime_preedit_box_origin_x(200.0, 600.0, 10.0, 500.0) - 10.0).abs() < 0.01);
        // Cursor left of viewport: clamps to viewport_left
        assert!((ime_preedit_box_origin_x(0.0, 80.0, 10.0, 500.0) - 10.0).abs() < 0.01);
    }
}
