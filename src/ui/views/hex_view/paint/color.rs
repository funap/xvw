use super::super::types::*;
use crate::core::radix::{byte_category, group_category};
use gpui_kit::*;
use std::ops::Range;

/// Priority tier for viewport pattern matching highlights (below bookmarks and search overlays).
pub const HIGHLIGHT_PRIORITY_PATTERN: u8 = 0;
/// Priority tier for manual user bookmarks (above patterns, below temporary search/diff overlays).
pub const HIGHLIGHT_PRIORITY_BOOKMARK: u8 = 1;
/// Priority tier for temporary search, find, and diff overlays (highest highlight tier below selection/cursor).
pub const HIGHLIGHT_PRIORITY_OVERLAY: u8 = 2;

/// Styled highlight applied to a byte range, supporting independent background fill,
/// explicit foreground text color, and deterministic layer precedence.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HighlightStyle {
    pub bg: Option<Hsla>,
    pub fg: Option<Hsla>,
    pub priority: u8,
}

impl HighlightStyle {
    #[inline]
    pub const fn bg(color: Hsla, priority: u8) -> Self {
        Self {
            bg: Some(color),
            fg: None,
            priority,
        }
    }

    #[inline]
    pub const fn pattern(bg: Option<Hsla>, fg: Option<Hsla>) -> Self {
        Self {
            bg,
            fg,
            priority: HIGHLIGHT_PRIORITY_PATTERN,
        }
    }
}

/// Return the winning highlight style for `[item_start, item_end)`.
/// Higher `priority` always wins (`Overlay > Bookmark > Pattern`); within the same priority,
/// the smallest covering range wins (`<=` tie-breaking matches existing nested bookmark behavior).
#[inline]
pub fn highlight_style_for_range(item_start: usize, item_end: usize, active_highlights: &[(Range<usize>, HighlightStyle)]) -> Option<HighlightStyle> {
    let mut best_priority = 0u8;
    let mut smallest_len = usize::MAX;
    let mut best: Option<HighlightStyle> = None;

    for &(ref range, style) in active_highlights {
        if range.start < item_end && range.end > item_start {
            let len = range.end.saturating_sub(range.start);
            let wins = match best {
                None => true,
                Some(_) if style.priority > best_priority => true,
                Some(_) if style.priority == best_priority && len <= smallest_len => true,
                _ => false,
            };
            if wins {
                best_priority = style.priority;
                smallest_len = len;
                best = Some(style);
            }
        }
    }
    best
}

/// Return the smallest matching highlight for the specified range.
#[cfg(test)]
#[inline]
pub fn highlight_color_for_range(item_start: usize, item_end: usize, active_highlights: &[(Range<usize>, Hsla)]) -> Option<Hsla> {
    let mut smallest_len = usize::MAX;
    let mut color = None;
    for (range, highlight_color) in active_highlights {
        if range.start < item_end && range.end > item_start {
            let len = range.end.saturating_sub(range.start);
            if len <= smallest_len {
                smallest_len = len;
                color = Some(*highlight_color);
            }
        }
    }
    color
}

#[inline]
pub fn pixel_midpoint(left: Pixels, right: Pixels) -> Pixels {
    px((f32::from(left) + f32::from(right)) * 0.5)
}

#[inline]
pub fn darken_cursor_color(color: Hsla) -> Hsla {
    Hsla {
        l: (color.l * 0.72).clamp(0.0, 1.0),
        a: color.a.max(0.9),
        ..color
    }
}

/// Computes the selection background color for focused and unfocused states.
/// Uses the theme's selection color as-is when focused, and dims it with `opacity(0.5)` when unfocused.
#[inline]
pub fn selection_background_color(selection_color: Hsla, is_focused: bool) -> Hsla {
    crate::theme::selection_background(selection_color, is_focused)
}

/// Git-diff-style colors for modified (orange), inserted (green), and deleted (red) unsaved markers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnsavedChangeColors {
    pub modified: Hsla,
    pub inserted: Hsla,
    pub deleted: Hsla,
}

impl UnsavedChangeColors {
    pub fn from_theme(theme: &gpui_kit::component::theme::Theme) -> Self {
        let bg = theme.background;
        let is_dark = theme.mode.is_dark();
        let orange_base = if is_dark {
            hsla(28.0 / 360.0, 0.92, 0.58, 1.0)
        } else {
            hsla(26.0 / 360.0, 0.90, 0.44, 1.0)
        };
        Self {
            modified: ensure_contrast(orange_base, bg, 3.0),
            inserted: ensure_contrast(theme.green, bg, 3.0),
            deleted: ensure_contrast(theme.red, bg, 3.0),
        }
    }

    #[inline]
    pub fn color_for(self, kind: crate::core::changes::ChangeKind) -> Hsla {
        match kind {
            crate::core::changes::ChangeKind::Modified => self.modified,
            crate::core::changes::ChangeKind::Inserted => self.inserted,
            crate::core::changes::ChangeKind::Deleted => self.deleted,
        }
    }
}

/// Blends `fg` over opaque `bg` at `alpha` and returns an opaque `Hsla` (`a = 1.0`).
#[inline]
pub fn blend_opaque(bg: Hsla, fg: Hsla, alpha: f32) -> Hsla {
    let a = alpha.clamp(0.0, 1.0);
    let bg_rgba = Rgba::from(bg);
    let fg_rgba = Rgba::from(fg);
    Hsla::from(Rgba {
        r: bg_rgba.r * (1.0 - a) + fg_rgba.r * a,
        g: bg_rgba.g * (1.0 - a) + fg_rgba.g * a,
        b: bg_rgba.b * (1.0 - a) + fg_rgba.b * a,
        a: 1.0,
    })
}

#[inline]
fn opaque_over_bg(bg: Hsla, c: Hsla) -> Hsla {
    if c.a >= 1.0 { c } else { blend_opaque(bg, c, c.a) }
}

/// Theme-adaptive Warning (yellow/amber) palette for binary search highlights and scrollbar overview ticks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SearchHighlightColors {
    pub match_passive: Hsla,
    pub match_active: Hsla,
    pub scrollbar_mark: Hsla,
    pub scrollbar_active_mark: Hsla,
}

impl SearchHighlightColors {
    pub fn from_theme(theme: &gpui_kit::component::theme::Theme) -> Self {
        let bg = theme.background;
        let is_dark = rel_luminance(bg) < 0.2;
        let warning = opaque_over_bg(bg, theme.warning);

        let wh = warning.h.rem_euclid(1.0) * 360.0;
        let warning_usable = warning.s >= 0.30 && (20.0..=65.0).contains(&wh);

        let base = if warning_usable {
            warning
        } else if is_dark {
            hsla(45.0 / 360.0, 0.90, 0.55, 1.0)
        } else {
            hsla(42.0 / 360.0, 0.88, 0.42, 1.0)
        };

        let match_active = ensure_contrast(base, bg, 3.0);
        let match_passive = blend_opaque(bg, match_active, 0.35);

        let sb_base = Hsla {
            l: if is_dark { base.l.clamp(0.54, 0.70) } else { base.l.clamp(0.40, 0.56) },
            s: base.s.max(0.55),
            a: 1.0,
            ..base
        };
        let scrollbar_mark = ensure_contrast(sb_base, bg, 3.0);

        let active_sb_candidate = Hsla {
            l: if is_dark {
                (scrollbar_mark.l + 0.18).min(0.92)
            } else {
                (scrollbar_mark.l - 0.16).max(0.22)
            },
            s: (scrollbar_mark.s + 0.08).min(1.0),
            a: 1.0,
            ..scrollbar_mark
        };
        let scrollbar_active_mark = ensure_contrast(active_sb_candidate, bg, 4.5);

        Self {
            match_passive,
            match_active,
            scrollbar_mark,
            scrollbar_active_mark,
        }
    }
}

/// Computes the text color for a hex group item using a supplied contrast resolver.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn hex_item_text_color_with(
    is_cursor_focused: bool,
    is_selected: bool,
    hl_bg_color: Option<Hsla>,
    hl_fg_color: Option<Hsla>,
    item_slice: &[u8],
    palette: &ByteCategoryPalette,
    fg_color: Hsla,
    resolve_contrast: impl FnOnce(Hsla, Hsla) -> Hsla,
) -> Hsla {
    if let Some(custom_fg) = hl_fg_color {
        custom_fg
    } else if let Some(hl_bg) = hl_bg_color {
        resolve_contrast(fg_color, hl_bg)
    } else if is_cursor_focused || is_selected {
        fg_color
    } else {
        palette.color_for(group_category(item_slice))
    }
}

/// Computes the text color for a hex group item taking into account cursor focus,
/// active selection, highlights, and category palette.
/// When a highlight background is present, `ensure_contrast` guarantees legibility.
#[cfg(test)]
#[inline]
pub fn hex_item_text_color(
    is_cursor_focused: bool,
    is_selected: bool,
    hl_color: Option<Hsla>,
    item_slice: &[u8],
    palette: &ByteCategoryPalette,
    fg_color: Hsla,
) -> Hsla {
    hex_item_text_color_with(is_cursor_focused, is_selected, hl_color, None, item_slice, palette, fg_color, |fg, bg| {
        ensure_contrast(fg, bg, 4.5)
    })
}

/// Computes the text color for an ASCII character cell using a supplied contrast resolver.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn ascii_item_text_color_with(
    in_selected_group: bool,
    hl_bg_color: Option<Hsla>,
    hl_fg_color: Option<Hsla>,
    byte: u8,
    is_printable: bool,
    palette: &ByteCategoryPalette,
    fg_color: Hsla,
    muted_color: Hsla,
    resolve_contrast: impl FnOnce(Hsla, Hsla) -> Hsla,
) -> Hsla {
    if let Some(custom_fg) = hl_fg_color {
        custom_fg
    } else if let Some(hl_bg) = hl_bg_color {
        let base = if !is_printable { muted_color } else { fg_color };
        resolve_contrast(base, hl_bg)
    } else if in_selected_group {
        if !is_printable { muted_color } else { fg_color }
    } else {
        let cat = byte_category(byte);
        let color = palette.color_for(Some(cat));
        if is_printable {
            color
        } else if color == fg_color || color == muted_color {
            muted_color
        } else {
            color
        }
    }
}

/// Computes the text color for an ASCII character cell taking into account selection,
/// highlights, printable status, and category palette.
/// When a highlight background is present, `ensure_contrast` guarantees legibility.
#[cfg(test)]
#[inline]
pub fn ascii_item_text_color(
    in_selected_group: bool,
    hl_color: Option<Hsla>,
    byte: u8,
    is_printable: bool,
    palette: &ByteCategoryPalette,
    fg_color: Hsla,
    muted_color: Hsla,
) -> Hsla {
    ascii_item_text_color_with(
        in_selected_group,
        hl_color,
        None,
        byte,
        is_printable,
        palette,
        fg_color,
        muted_color,
        |fg, bg| ensure_contrast(fg, bg, 4.5),
    )
}

#[inline]
fn channel_to_linear(c: f32) -> f32 {
    if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// Calculates relative luminance according to WCAG 2.1 specs.
#[inline]
pub fn rel_luminance(c: Hsla) -> f32 {
    let rgba = Rgba::from(c);
    0.2126 * channel_to_linear(rgba.r) + 0.7152 * channel_to_linear(rgba.g) + 0.0722 * channel_to_linear(rgba.b)
}

/// Calculates contrast ratio between two precomputed relative luminances according to WCAG 2.1 specs.
#[inline]
fn contrast_from_luminances(l1: f32, l2: f32) -> f32 {
    let (lighter, darker) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
    (lighter + 0.05) / (darker + 0.05)
}

/// Calculates contrast ratio between two colors according to WCAG 2.1 specs.
#[cfg(test)]
#[inline]
pub fn contrast_ratio(c1: Hsla, c2: Hsla) -> f32 {
    contrast_from_luminances(rel_luminance(c1), rel_luminance(c2))
}

/// Adjusts color lightness if necessary to guarantee a minimum WCAG contrast ratio against `background`.
pub fn ensure_contrast(color: Hsla, background: Hsla, min_ratio: f32) -> Hsla {
    let mut solid_color = color;
    solid_color.a = 1.0;
    let bg_lum = rel_luminance(background);
    if contrast_from_luminances(rel_luminance(solid_color), bg_lum) >= min_ratio {
        return solid_color;
    }
    let is_dark_bg = bg_lum < 0.2;

    for _ in 0..25 {
        if is_dark_bg {
            solid_color.l = (solid_color.l + 0.03).min(1.0);
        } else {
            solid_color.l = (solid_color.l - 0.03).max(0.0);
        }
        if contrast_from_luminances(rel_luminance(solid_color), bg_lum) >= min_ratio {
            break;
        }
    }
    solid_color
}
