use super::super::layout::hex_grid_x;
use super::super::types::*;
use super::color::{UnsavedChangeColors, pixel_midpoint};
use crate::core::changes::{ChangeKind, UnsavedChanges};
use crate::core::radix::{ByteGroupSize, DisplayRadix};
use gpui_kit::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HexRowChangeMarkers {
    /// `(x, width, kind)` for 2px byte/group underlines.
    pub underlines: Vec<(Pixels, Pixels, ChangeKind)>,
    /// `x` positions for deletion boundary ticks.
    pub deletions: Vec<Pixels>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AsciiRowChangeMarkers {
    /// `(x, width, kind)` for 2px byte cell underlines.
    pub underlines: Vec<(Pixels, Pixels, ChangeKind)>,
    /// `x` positions for deletion boundary ticks.
    pub deletions: Vec<Pixels>,
}

/// Computes the left-gutter bar bounds inside the 8px left margin for a row's aggregate change kind.
#[inline]
pub fn gutter_bar_bounds(row_bounds: Bounds<Pixels>, row_height: f32, kind: ChangeKind) -> Bounds<Pixels> {
    match kind {
        ChangeKind::Modified | ChangeKind::Inserted => Bounds::new(point(row_bounds.left() + px(2.0), row_bounds.top()), size(px(3.0), px(row_height))),
        ChangeKind::Deleted => {
            let h = 8.0_f32.min(row_height);
            let y_off = ((row_height - h) * 0.5).max(0.0);
            Bounds::new(point(row_bounds.left() + px(1.5), row_bounds.top() + px(y_off)), size(px(4.0), px(h)))
        }
    }
}

#[inline]
fn visual_byte_slot(group: HexGroupInfo, byte_index: usize, group_size: ByteGroupSize, is_big_endian: bool) -> usize {
    let group_len = group.chunk_end.saturating_sub(group.chunk_start);
    let expected = group_size.byte_count();
    if group.start_slot == 0 && group_len == expected {
        if !is_big_endian && group_len > 1 {
            group_len.saturating_sub(byte_index + 1)
        } else {
            byte_index
        }
    } else {
        group.start_slot + byte_index
    }
}

/// Computes Hex-column byte/group underlines and deletion boundary markers for a single row.
#[allow(clippy::too_many_arguments)]
pub fn compute_hex_row_change_markers(
    changes: &UnsavedChanges,
    groups: &[HexGroupInfo],
    row_offset: usize,
    row_next_offset: usize,
    include_end_deletion: bool,
    radix: DisplayRadix,
    group_size: ByteGroupSize,
    is_big_endian: bool,
    text_origin_x: Pixels,
    hex_cell_width: Pixels,
) -> HexRowChangeMarkers {
    let mut out = HexRowChangeMarkers::default();
    let row_hunks = changes.hunks_for_range(row_offset, row_next_offset, include_end_deletion);
    if row_hunks.is_empty() {
        return out;
    }

    if radix == DisplayRadix::Hexadecimal {
        let byte_w = hex_grid_x(2, hex_cell_width);
        for &group in groups {
            let group_len = group.chunk_end.saturating_sub(group.chunk_start);
            for byte_index in 0..group_len {
                let abs_offset = row_offset + group.chunk_start + byte_index;
                if let Some(kind) = changes.byte_change_kind(abs_offset)
                    && matches!(kind, ChangeKind::Modified | ChangeKind::Inserted)
                {
                    let visual_byte = visual_byte_slot(group, byte_index, group_size, is_big_endian);
                    let byte_char_start = group.text_start + visual_byte * 2;
                    let byte_x = text_origin_x + hex_grid_x(byte_char_start, hex_cell_width);
                    out.underlines.push((byte_x, byte_w, kind));
                }
            }
        }
    } else {
        for &group in groups {
            let mut has_modified = false;
            let mut has_inserted = false;
            for local_pos in group.chunk_start..group.chunk_end {
                match changes.byte_change_kind(row_offset + local_pos) {
                    Some(ChangeKind::Modified) => {
                        has_modified = true;
                        break;
                    }
                    Some(ChangeKind::Inserted) => has_inserted = true,
                    Some(ChangeKind::Deleted) | None => {}
                }
            }
            let kind = if has_modified {
                Some(ChangeKind::Modified)
            } else if has_inserted {
                Some(ChangeKind::Inserted)
            } else {
                None
            };
            if let Some(kind) = kind {
                let start_x = text_origin_x + hex_grid_x(group.text_start, hex_cell_width);
                let end_x = text_origin_x + hex_grid_x(group.text_end, hex_cell_width);
                out.underlines.push((start_x, end_x - start_x, kind));
            }
        }
    }

    for hunk in row_hunks {
        if hunk.kind != ChangeKind::Deleted {
            continue;
        }
        let d_off = hunk.offset;
        let x = if groups.is_empty() || d_off <= row_offset {
            text_origin_x
        } else if d_off >= row_next_offset {
            let last = *groups.last().expect("non-empty groups checked above");
            text_origin_x + hex_grid_x(last.text_end, hex_cell_width) + px(1.0)
        } else {
            let rel = d_off - row_offset;
            if let Some(gi) = groups.iter().position(|g| g.chunk_start <= rel && rel < g.chunk_end) {
                let group = groups[gi];
                if rel == group.chunk_start && gi > 0 {
                    let prev = groups[gi - 1];
                    let prev_end = text_origin_x + hex_grid_x(prev.text_end, hex_cell_width);
                    let cur_start = text_origin_x + hex_grid_x(group.text_start, hex_cell_width);
                    pixel_midpoint(prev_end, cur_start)
                } else if radix == DisplayRadix::Hexadecimal {
                    let byte_in_group = rel - group.chunk_start;
                    let group_len = group.chunk_end.saturating_sub(group.chunk_start);
                    let is_full_le = group.start_slot == 0 && group_len == group_size.byte_count() && !is_big_endian && group_len > 1;
                    let boundary_char = if is_full_le {
                        let visual_byte = group_len.saturating_sub(byte_in_group + 1);
                        group.text_start + (visual_byte + 1) * 2
                    } else {
                        group.text_start + (group.start_slot + byte_in_group) * 2
                    };
                    text_origin_x + hex_grid_x(boundary_char, hex_cell_width)
                } else {
                    text_origin_x + hex_grid_x(group.text_start, hex_cell_width)
                }
            } else {
                let last = *groups.last().expect("non-empty groups checked above");
                text_origin_x + hex_grid_x(last.text_end, hex_cell_width) + px(1.0)
            }
        };
        out.deletions.push(x);
    }

    out
}

/// Computes ASCII-column coalesced byte underlines and deletion boundary markers for a single row.
pub fn compute_ascii_row_change_markers(
    changes: &UnsavedChanges,
    row_offset: usize,
    row_next_offset: usize,
    include_end_deletion: bool,
    ascii_content_start_x: Pixels,
    ascii_cell_width: f32,
) -> AsciiRowChangeMarkers {
    let mut out = AsciiRowChangeMarkers::default();
    let row_hunks = changes.hunks_for_range(row_offset, row_next_offset, include_end_deletion);
    if row_hunks.is_empty() {
        return out;
    }

    let chunk_len = row_next_offset.saturating_sub(row_offset);
    let mut active_span: Option<(usize, usize, ChangeKind)> = None;
    for j in 0..chunk_len {
        let kind = changes.byte_change_kind(row_offset + j).filter(|&k| k != ChangeKind::Deleted);
        match (active_span, kind) {
            (Some((start, _, prev_kind)), Some(k)) if prev_kind == k => {
                active_span = Some((start, j, prev_kind));
            }
            (Some((start, end, prev_kind)), next) => {
                let x = ascii_content_start_x + px(start as f32 * ascii_cell_width);
                let w = px((end - start + 1) as f32 * ascii_cell_width);
                out.underlines.push((x, w, prev_kind));
                active_span = next.map(|k| (j, j, k));
            }
            (None, Some(k)) => {
                active_span = Some((j, j, k));
            }
            (None, None) => {}
        }
    }
    if let Some((start, end, kind)) = active_span {
        let x = ascii_content_start_x + px(start as f32 * ascii_cell_width);
        let w = px((end - start + 1) as f32 * ascii_cell_width);
        out.underlines.push((x, w, kind));
    }

    for hunk in row_hunks {
        if hunk.kind != ChangeKind::Deleted {
            continue;
        }
        let rel = hunk.offset.saturating_sub(row_offset).min(chunk_len);
        out.deletions.push(ascii_content_start_x + px(rel as f32 * ascii_cell_width));
    }

    out
}

pub(super) fn paint_unsaved_gutter_bar(row_bounds: Bounds<Pixels>, row_height: f32, kind: ChangeKind, colors: UnsavedChangeColors, window: &mut Window) {
    let bounds = gutter_bar_bounds(row_bounds, row_height, kind);
    window.paint_quad(fill(bounds, colors.color_for(kind)));
}

#[inline]
pub(super) fn paint_byte_underline(window: &mut Window, x: Pixels, width: Pixels, row_top: Pixels, row_height: f32, color: Hsla) {
    if width <= px(0.0) {
        return;
    }
    let underline_bounds = Bounds::new(point(x, row_top + px(row_height - 2.0)), size(width, px(2.0)));
    window.paint_quad(fill(underline_bounds, color));
}

#[inline]
pub(super) fn paint_hex_deletion_marker(window: &mut Window, x: Pixels, content_origin_x: Pixels, row_top: Pixels, row_height: f32, color: Hsla) {
    let stem_h = px((row_height - 4.0).max(4.0));
    let stem_x = (x - px(1.0)).max(content_origin_x);
    window.paint_quad(fill(Bounds::new(point(stem_x, row_top + px(2.0)), size(px(2.0), stem_h)), color));
    let foot_x = (x - px(3.0)).max(content_origin_x);
    window.paint_quad(fill(Bounds::new(point(foot_x, row_top + px(row_height - 2.0)), size(px(6.0), px(2.0))), color));
}

#[inline]
pub(super) fn paint_ascii_deletion_marker(window: &mut Window, x: Pixels, content_origin_x: Pixels, row_top: Pixels, row_height: f32, color: Hsla) {
    let stem_h = px((row_height - 4.0).max(4.0));
    let stem_x = (x - px(1.0)).max(content_origin_x);
    window.paint_quad(fill(Bounds::new(point(stem_x, row_top + px(2.0)), size(px(2.0), stem_h)), color));
    let foot_x = (x - px(2.0)).max(content_origin_x);
    window.paint_quad(fill(Bounds::new(point(foot_x, row_top + px(row_height - 2.0)), size(px(4.0), px(2.0))), color));
}
