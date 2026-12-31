use std::ops::Range;

use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::{h_flex, theme::Theme};
use gpui_kit::prelude::*;
use gpui_kit::*;

/// Standard width in pixels for top-level palettes (Command Palette, Quick Open).
pub const PALETTE_WIDTH: f32 = 580.0;

/// Standard fixed height in pixels for the scrollable results list in top-level palettes.
pub const PALETTE_LIST_HEIGHT: f32 = 320.0;

/// Standard single-line row height in rem units for top-level palettes (36px at 16px rem).
pub const PALETTE_SINGLE_LINE_ROW_REM: f32 = 2.25;

/// Standard vertical/horizontal list inset padding in rem units (`p_1()`, 4px at 16px rem).
pub const PALETTE_LIST_PADDING_REM: f32 = 0.25;

/// Snaps a logical pixel value to the nearest device pixel for `scale_factor`.
pub(crate) fn snap_to_device_pixel(value: f32, scale_factor: f32) -> f32 {
    if scale_factor <= 0.0 || !scale_factor.is_finite() {
        return value.round();
    }
    (value * scale_factor).round() / scale_factor
}

/// Computes the list container height capped at [`PALETTE_LIST_HEIGHT`], including snapped top/bottom padding.
pub(crate) fn compute_palette_list_height(row_heights: &[f32], rem_size: f32, scale_factor: f32) -> f32 {
    let pad = snap_to_device_pixel(rem_size * PALETTE_LIST_PADDING_REM, scale_factor);
    let total = row_heights.iter().sum::<f32>() + pad * 2.0;
    total.min(PALETTE_LIST_HEIGHT)
}

/// Steps through selectable indices by `step`, wrapping around `0..len` and skipping non-selectable items.
pub(crate) fn step_selectable_index(len: usize, current: Option<usize>, step: isize, is_selectable: impl Fn(usize) -> bool) -> Option<usize> {
    if len == 0 || step == 0 {
        return None;
    }

    let mut idx = current.unwrap_or_else(|| if step >= 0 { len.saturating_sub(1) } else { 0 }).min(len - 1);
    for _ in 0..len {
        idx = (idx as isize + step).rem_euclid(len as isize) as usize;
        if is_selectable(idx) {
            return Some(idx);
        }
    }
    None
}

/// Moves selection by one `viewport_height` span using actual per-row heights, skipping non-selectable items and clamping at the ends.
pub(crate) fn page_selectable_index(
    row_heights: &[f32],
    current: Option<usize>,
    viewport_height: f32,
    direction: isize,
    is_selectable: impl Fn(usize) -> bool,
) -> Option<usize> {
    let len = row_heights.len();
    if len == 0 || direction == 0 {
        return None;
    }

    let start = match current {
        Some(idx) if idx < len => idx,
        _ => {
            return if direction > 0 {
                (0..len).find(|&i| is_selectable(i))
            } else {
                (0..len).rev().find(|&i| is_selectable(i))
            };
        }
    };

    let target_distance = viewport_height.max(0.0);
    let mut distance = 0.0;
    let mut candidate = start;

    if direction > 0 {
        let mut cursor = start;
        while cursor + 1 < len {
            cursor += 1;
            distance += row_heights.get(cursor).copied().unwrap_or(0.0);
            if is_selectable(cursor) {
                candidate = cursor;
            }
            if distance >= target_distance {
                break;
            }
        }
        if candidate == start || !is_selectable(candidate) {
            candidate = (start + 1..len).find(|&i| is_selectable(i)).unwrap_or(start);
        }
    } else {
        let mut cursor = start;
        while cursor > 0 {
            cursor -= 1;
            distance += row_heights.get(cursor).copied().unwrap_or(0.0);
            if is_selectable(cursor) {
                candidate = cursor;
            }
            if distance >= target_distance {
                break;
            }
        }
        if candidate == start || !is_selectable(candidate) {
            candidate = (0..start).rev().find(|&i| is_selectable(i)).unwrap_or(start);
        }
    }

    is_selectable(candidate).then_some(candidate)
}

#[cfg(test)]
pub(crate) fn nearest_scroll_offset(row_heights: &[f32], target: usize, current_scroll_y: f32, viewport_height: f32) -> f32 {
    if target >= row_heights.len() {
        return current_scroll_y;
    }

    let mut top = 0.0;
    for &h in &row_heights[..target] {
        top += h;
    }
    let bottom = top + row_heights[target];
    let total: f32 = row_heights.iter().sum();

    let mut scroll_y = current_scroll_y;
    if top + scroll_y < 0.0 {
        scroll_y = -top;
    } else if bottom + scroll_y > viewport_height {
        scroll_y = viewport_height - bottom;
    }

    let min_scroll = (viewport_height - total).min(0.0);
    scroll_y.clamp(min_scroll, 0.0)
}

/// Creates a standardized empty message centered in the fixed-height palette list area.
pub fn render_palette_empty_message(message: &str, theme: &Theme) -> AnyElement {
    div()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .p_4()
        .text_xs()
        .text_color(theme.muted_foreground)
        .child(message.to_string())
        .into_any_element()
}

/// Coalesces sorted UTF-8 byte offsets of matched character starts into minimal non-overlapping byte ranges.
///
/// Out-of-bounds, non-char-boundary, duplicate, and out-of-order offsets are safely skipped.
pub fn build_highlight_ranges(text: &str, matches: &[usize]) -> Vec<Range<usize>> {
    if text.is_empty() || matches.is_empty() {
        return Vec::new();
    }

    let mut ranges: Vec<Range<usize>> = Vec::new();
    for &byte_offset in matches {
        if byte_offset >= text.len() || !text.is_char_boundary(byte_offset) {
            continue;
        }
        let Some(ch) = text[byte_offset..].chars().next() else {
            continue;
        };
        let end = byte_offset + ch.len_utf8();

        if let Some(last) = ranges.last_mut() {
            if byte_offset < last.start {
                continue;
            }
            if byte_offset <= last.end {
                last.end = last.end.max(end);
                continue;
            }
        }
        ranges.push(byte_offset..end);
    }

    ranges
}

/// Builds a `StyledText` element with fuzzy-matched character ranges highlighted in bold `highlight_color`.
///
/// Callers should apply the base text color and weight on the parent element so inherited styles
/// remain accurate for `TextStyle::highlight` blending and truncation measurement.
pub fn highlighted_styled_text(text: &str, matches: &[usize], highlight_color: Hsla) -> StyledText {
    let ranges = build_highlight_ranges(text, matches);
    let styled = StyledText::new(text.to_string());
    if ranges.is_empty() {
        return styled;
    }

    let style = HighlightStyle {
        color: Some(highlight_color),
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    };
    styled.with_highlights(ranges.into_iter().map(|range| (range, style)))
}

fn current_os() -> gpui_kit::OperatingSystem {
    #[cfg(target_os = "macos")]
    {
        gpui_kit::OperatingSystem::Mac
    }
    #[cfg(target_os = "windows")]
    {
        gpui_kit::OperatingSystem::Windows
    }
    #[cfg(target_os = "linux")]
    {
        gpui_kit::OperatingSystem::Linux
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        gpui_kit::OperatingSystem::Unknown
    }
}

/// Parses a display shortcut string (e.g. "⌘S", "Ctrl+S", "⇧⌘P", "Ctrl+Shift+P", "Enter", "Esc", "cmd-s") into a `Keystroke`.
pub fn parse_shortcut_to_keystroke(s: &str) -> Option<Keystroke> {
    if s.is_empty() {
        return None;
    }

    // Direct GPUI parse if formatted with hyphens like "cmd-s" or "ctrl-shift-p"
    if s.contains('-')
        && !s.contains('+')
        && !s.starts_with(['⌃', '⌥', '⇧', '⌘'])
        && let Ok(stroke) = Keystroke::parse_with_os(s, current_os())
    {
        return Some(stroke);
    }

    let mut control = false;
    let mut alt = false;
    let mut shift = false;
    let mut platform = false;

    // Check for macOS modifier symbols: ⌃, ⌥, ⇧, ⌘
    let mut rest = s;
    while let Some(ch) = rest.chars().next() {
        match ch {
            '⌃' => {
                control = true;
                rest = &rest[ch.len_utf8()..];
            }
            '⌥' => {
                alt = true;
                rest = &rest[ch.len_utf8()..];
            }
            '⇧' => {
                shift = true;
                rest = &rest[ch.len_utf8()..];
            }
            '⌘' => {
                platform = true;
                rest = &rest[ch.len_utf8()..];
            }
            _ => break,
        }
    }

    if rest != s {
        let key = normalize_key_name(rest);
        return Some(Keystroke {
            modifiers: Modifiers {
                control,
                alt,
                shift,
                platform,
                function: false,
            },
            key,
            key_char: None,
        });
    }

    // Check for plus-separated modifiers: e.g. "Ctrl+Shift+P", "Alt+Ctrl+D", "Ctrl++"
    if s.len() > 1 && s.contains('+') {
        let (modifiers_str, last) = if let Some(prefix) = s.strip_suffix("++") {
            (prefix, "+")
        } else if let Some((prefix, key)) = s.rsplit_once('+') {
            (prefix, key)
        } else {
            ("", s)
        };
        if !modifiers_str.is_empty() && !last.is_empty() {
            for m in modifiers_str.split('+') {
                if m.eq_ignore_ascii_case("ctrl") || m.eq_ignore_ascii_case("control") {
                    control = true;
                } else if m.eq_ignore_ascii_case("alt") {
                    alt = true;
                } else if m.eq_ignore_ascii_case("shift") {
                    shift = true;
                } else if m.eq_ignore_ascii_case("win") || m.eq_ignore_ascii_case("cmd") {
                    platform = true;
                }
            }
            let key = normalize_key_name(last);
            return Some(Keystroke {
                modifiers: Modifiers {
                    control,
                    alt,
                    shift,
                    platform,
                    function: false,
                },
                key,
                key_char: None,
            });
        }
    }

    // Standalone key: "Enter", "Esc", "Insert", "F3", etc.
    let key = normalize_key_name(s);
    Some(Keystroke {
        modifiers: Modifiers::none(),
        key,
        key_char: None,
    })
}

fn normalize_key_name(key: &str) -> String {
    let lower = key.to_lowercase();
    match lower.as_str() {
        "esc" | "escape" | "⎋" => "escape".to_string(),
        "enter" | "return" | "↵" => "enter".to_string(),
        "tab" | "⇥" => "tab".to_string(),
        "backspace" | "⌫" => "backspace".to_string(),
        "delete" | "del" | "⌦" => "delete".to_string(),
        "insert" | "ins" => "insert".to_string(),
        "home" => "home".to_string(),
        "end" => "end".to_string(),
        "pageup" => "pageup".to_string(),
        "pagedown" => "pagedown".to_string(),
        "left" | "←" => "left".to_string(),
        "right" | "→" => "right".to_string(),
        "up" | "↑" => "up".to_string(),
        "down" | "↓" => "down".to_string(),
        _ => lower,
    }
}

/// Renders a keybinding shortcut badge using `gpui_kit::component::kbd::Kbd`.
pub fn render_shortcut_badge(shortcut: &str) -> AnyElement {
    if shortcut == "↑↓" {
        let up = Keystroke {
            modifiers: Modifiers::none(),
            key: "up".into(),
            key_char: None,
        };
        let down = Keystroke {
            modifiers: Modifiers::none(),
            key: "down".into(),
            key_char: None,
        };
        return h_flex().items_center().gap_0p5().child(Kbd::new(up)).child(Kbd::new(down)).into_any_element();
    }

    if let Some(stroke) = parse_shortcut_to_keystroke(shortcut) {
        Kbd::new(stroke).into_any_element()
    } else {
        div()
            .text_xs()
            .py_0p5()
            .px_1()
            .min_w_5()
            .text_center()
            .rounded_sm()
            .line_height(relative(1.))
            .flex_shrink_0()
            .child(shortcut.to_string())
            .into_any_element()
    }
}

/// Renders a keyboard hint item (key badge + description) for modal footers.
pub fn render_keyboard_hint(key: &str, label: &str) -> AnyElement {
    h_flex()
        .items_center()
        .gap_1p5()
        .child(render_shortcut_badge(key))
        .child(div().child(label.to_string()))
        .into_any_element()
}

/// Renders standard modal footer keyboard hints (↑↓ Navigate, ↵ Select, Esc Dismiss).
pub fn render_palette_footer_hints() -> AnyElement {
    h_flex()
        .items_center()
        .gap_3()
        .child(render_keyboard_hint("↑↓", &rust_i18n::t!("dialog.common.navigate")))
        .child(render_keyboard_hint("enter", &rust_i18n::t!("dialog.common.select")))
        .child(render_keyboard_hint("escape", &rust_i18n::t!("dialog.common.dismiss")))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{build_highlight_ranges, parse_shortcut_to_keystroke};

    #[test]
    fn test_build_highlight_ranges_empty() {
        assert!(build_highlight_ranges("", &[]).is_empty());
        assert!(build_highlight_ranges("", &[0, 1]).is_empty());
        assert!(build_highlight_ranges("hello", &[]).is_empty());
    }

    #[test]
    fn test_build_highlight_ranges_ascii_coalesced_and_disjoint() {
        assert_eq!(build_highlight_ranges("abcdef", &[0, 1, 2, 4, 5]), vec![0..3, 4..6]);
        assert_eq!(build_highlight_ranges("abcdef", &[1, 3, 5]), vec![1..2, 3..4, 5..6]);
    }

    #[test]
    fn test_build_highlight_ranges_multibyte_utf8() {
        let text = "日本語🦀test";
        // '日': 0..3, '本': 3..6, '語': 6..9, '🦀': 9..13, 't': 13..14, 'e': 14..15
        assert_eq!(build_highlight_ranges(text, &[0, 3, 9, 13]), vec![0..6, 9..14]);
        // Non-char-boundary offsets inside multi-byte chars are skipped safely.
        assert_eq!(build_highlight_ranges(text, &[1, 2, 6, 10, 14]), vec![6..9, 14..15]);
    }

    #[test]
    fn test_build_highlight_ranges_duplicates_oob_and_unsorted() {
        let text = "abcd";
        assert_eq!(build_highlight_ranges(text, &[0, 0, 2, 1, 2, 4, 99]), vec![0..1, 2..3]);
    }

    #[test]
    fn test_parse_shortcut_to_keystroke() {
        let stroke = parse_shortcut_to_keystroke("⌘S").unwrap();
        assert!(stroke.modifiers.platform);
        assert_eq!(stroke.key, "s");

        let stroke = parse_shortcut_to_keystroke("Ctrl+S").unwrap();
        assert!(stroke.modifiers.control);
        assert_eq!(stroke.key, "s");

        let stroke = parse_shortcut_to_keystroke("⇧⌘C").unwrap();
        assert!(stroke.modifiers.shift);
        assert!(stroke.modifiers.platform);
        assert_eq!(stroke.key, "c");

        let stroke = parse_shortcut_to_keystroke("Ctrl+Shift+C").unwrap();
        assert!(stroke.modifiers.control);
        assert!(stroke.modifiers.shift);
        assert_eq!(stroke.key, "c");

        let stroke = parse_shortcut_to_keystroke("⌥⌘D").unwrap();
        assert!(stroke.modifiers.alt);
        assert!(stroke.modifiers.platform);
        assert_eq!(stroke.key, "d");

        let stroke = parse_shortcut_to_keystroke("Alt+Ctrl+D").unwrap();
        assert!(stroke.modifiers.alt);
        assert!(stroke.modifiers.control);
        assert_eq!(stroke.key, "d");

        let stroke = parse_shortcut_to_keystroke("Esc").unwrap();
        assert_eq!(stroke.key, "escape");

        let stroke = parse_shortcut_to_keystroke("Enter").unwrap();
        assert_eq!(stroke.key, "enter");

        let stroke = parse_shortcut_to_keystroke("F3").unwrap();
        assert_eq!(stroke.key, "f3");

        let stroke = parse_shortcut_to_keystroke("⇧F3").unwrap();
        assert!(stroke.modifiers.shift);
        assert_eq!(stroke.key, "f3");

        let stroke = parse_shortcut_to_keystroke("Shift+F3").unwrap();
        assert!(stroke.modifiers.shift);
        assert_eq!(stroke.key, "f3");

        let stroke = parse_shortcut_to_keystroke("Ctrl++").unwrap();
        assert!(stroke.modifiers.control);
        assert_eq!(stroke.key, "+");

        let stroke = parse_shortcut_to_keystroke("Ctrl+Shift++").unwrap();
        assert!(stroke.modifiers.control);
        assert!(stroke.modifiers.shift);
        assert_eq!(stroke.key, "+");

        let stroke = parse_shortcut_to_keystroke("Ctrl+-").unwrap();
        assert!(stroke.modifiers.control);
        assert_eq!(stroke.key, "-");

        let stroke = parse_shortcut_to_keystroke("⌘+").unwrap();
        assert!(stroke.modifiers.platform);
        assert_eq!(stroke.key, "+");

        let stroke = parse_shortcut_to_keystroke("⌘-").unwrap();
        assert!(stroke.modifiers.platform);
        assert_eq!(stroke.key, "-");

        let stroke = parse_shortcut_to_keystroke("ctrl-s").unwrap();
        assert!(stroke.modifiers.control);
        assert_eq!(stroke.key, "s");

        let stroke = parse_shortcut_to_keystroke("+").unwrap();
        assert!(!stroke.modifiers.control && !stroke.modifiers.platform && !stroke.modifiers.shift && !stroke.modifiers.alt);
        assert_eq!(stroke.key, "+");

        assert!(parse_shortcut_to_keystroke("").is_none());
    }
}
