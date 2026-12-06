use super::color::UnsavedChangeColors;
use crate::core::changes::{ChangeKind, UnsavedChanges};
use crate::core::editor::{Editor, LineMap};
use crate::ui::components::scrollbar::ScrollbarMark;
use gpui_kit::Hsla;
use std::ops::Range;

#[inline]
fn merge_bucket_kind(existing: Option<ChangeKind>, incoming: ChangeKind) -> ChangeKind {
    match (existing, incoming) {
        (None, k) => k,
        (Some(ChangeKind::Modified), _) | (_, ChangeKind::Modified) => ChangeKind::Modified,
        (Some(ChangeKind::Inserted), ChangeKind::Deleted) | (Some(ChangeKind::Deleted), ChangeKind::Inserted) => ChangeKind::Modified,
        (Some(same), _) => same,
    }
}

/// Collects bucketed normalized overview marks for unsaved changes along the scrollbar track.
pub fn collect_unsaved_scrollbar_marks(
    changes: &UnsavedChanges,
    line_starts: &LineMap,
    total_rows: usize,
    colors: UnsavedChangeColors,
    track_height: f32,
) -> Vec<ScrollbarMark> {
    if changes.is_empty() || total_rows == 0 || track_height <= 0.0 {
        return Vec::new();
    }

    let bucket_count = (track_height / 2.0).ceil().clamp(1.0, 2048.0) as usize;
    let mut buckets: Vec<Option<ChangeKind>> = vec![None; bucket_count];
    let last_row = total_rows - 1;
    let row_to_bucket = |row: usize| -> usize {
        ((row as f64 / total_rows as f64) * bucket_count as f64)
            .floor()
            .clamp(0.0, (bucket_count - 1) as f64) as usize
    };

    for hunk in changes.hunks() {
        let start_row = Editor::find_line_index(hunk.offset, line_starts).min(last_row);
        let end_row = if hunk.len > 1 {
            Editor::find_line_index(hunk.end().saturating_sub(1), line_starts).min(last_row)
        } else {
            start_row
        };
        let b_start = row_to_bucket(start_row);
        let b_end = row_to_bucket(end_row).max(b_start);
        for slot in &mut buckets[b_start..=b_end] {
            *slot = Some(merge_bucket_kind(*slot, hunk.kind));
        }
    }

    let mut marks = Vec::new();
    for (b, slot) in buckets.into_iter().enumerate() {
        if let Some(kind) = slot {
            marks.push(ScrollbarMark {
                position: (b as f32 + 0.5) / bucket_count as f32,
                color: colors.color_for(kind),
            });
        }
    }
    marks
}

/// Collects bucketed normalized overview marks for unsaved changes and byte-range highlights
/// (such as diff markers) along the scrollbar track.
pub fn collect_scrollbar_marks(
    changes: Option<&UnsavedChanges>,
    unsaved_colors: UnsavedChangeColors,
    highlights: &[(Range<usize>, Hsla)],
    line_starts: &LineMap,
    total_rows: usize,
    track_height: f32,
) -> Vec<ScrollbarMark> {
    if total_rows == 0 || track_height <= 0.0 {
        return Vec::new();
    }
    let has_unsaved = changes.is_some_and(|c| !c.is_empty());
    if !has_unsaved && highlights.is_empty() {
        return Vec::new();
    }
    if highlights.is_empty() {
        return collect_unsaved_scrollbar_marks(changes.expect("has_unsaved checked"), line_starts, total_rows, unsaved_colors, track_height);
    }

    let bucket_count = (track_height / 2.0).ceil().clamp(1.0, 2048.0) as usize;
    let mut buckets: Vec<Option<Hsla>> = vec![None; bucket_count];
    let last_row = total_rows - 1;
    let row_to_bucket = |row: usize| -> usize {
        ((row as f64 / total_rows as f64) * bucket_count as f64)
            .floor()
            .clamp(0.0, (bucket_count - 1) as f64) as usize
    };

    if let Some(changes) = changes
        && !changes.is_empty()
    {
        let mut unsaved_buckets: Vec<Option<ChangeKind>> = vec![None; bucket_count];
        for hunk in changes.hunks() {
            let start_row = Editor::find_line_index(hunk.offset, line_starts).min(last_row);
            let end_row = if hunk.len > 1 {
                Editor::find_line_index(hunk.end().saturating_sub(1), line_starts).min(last_row)
            } else {
                start_row
            };
            let b_start = row_to_bucket(start_row);
            let b_end = row_to_bucket(end_row).max(b_start);
            for slot in &mut unsaved_buckets[b_start..=b_end] {
                *slot = Some(merge_bucket_kind(*slot, hunk.kind));
            }
        }
        for (slot, kind) in buckets.iter_mut().zip(unsaved_buckets) {
            if let Some(kind) = kind {
                *slot = Some(unsaved_colors.color_for(kind));
            }
        }
    }

    for (range, color) in highlights {
        if range.start >= range.end {
            continue;
        }
        let start_row = Editor::find_line_index(range.start, line_starts).min(last_row);
        let end_row = if range.end > range.start + 1 {
            Editor::find_line_index(range.end - 1, line_starts).min(last_row)
        } else {
            start_row
        };
        let b_start = row_to_bucket(start_row);
        let b_end = row_to_bucket(end_row).max(b_start);
        for slot in &mut buckets[b_start..=b_end] {
            *slot = Some(*color);
        }
    }

    let mut marks = Vec::new();
    for (b, slot) in buckets.into_iter().enumerate() {
        if let Some(color) = slot {
            marks.push(ScrollbarMark {
                position: (b as f32 + 0.5) / bucket_count as f32,
                color,
            });
        }
    }
    marks
}

#[derive(Clone, Copy, PartialEq)]
pub struct ScrollbarMarksCacheKey {
    pub generation: usize,
    pub has_unsaved_changes: bool,
    pub layout_version: usize,
    pub structure_layout_version: u64,
    pub bytes_per_row: usize,
    pub total_rows: usize,
    pub scrollbar_highlights_version: u64,
    pub show_unsaved_change_markers: bool,
    pub unsaved_colors: UnsavedChangeColors,
    pub track_height_bits: u32,
}

/// Caches bucketed overview scrollbar marks across frames when layout, document, and highlights are unchanged.
#[derive(Default)]
pub struct CachedScrollbarMarks {
    key: Option<ScrollbarMarksCacheKey>,
    marks: Vec<ScrollbarMark>,
}

impl CachedScrollbarMarks {
    pub fn ensure_updated(
        &mut self,
        key: ScrollbarMarksCacheKey,
        changes: Option<&UnsavedChanges>,
        highlights: &[(Range<usize>, Hsla)],
        line_starts: &LineMap,
        track_height: f32,
    ) -> &[ScrollbarMark] {
        if self.key == Some(key) {
            return &self.marks;
        }
        self.marks = collect_scrollbar_marks(changes, key.unsaved_colors, highlights, line_starts, key.total_rows, track_height);
        self.key = Some(key);
        &self.marks
    }
}

/// Paints a vertical scrollbar using HexView's dynamic row height on a GPUI canvas.
#[allow(clippy::too_many_arguments)]
pub fn paint_scrollbar(
    list_bounds: gpui_kit::Bounds<gpui_kit::Pixels>,
    scroll_offset: usize,
    total_rows: usize,
    row_height: f32,
    is_dragging: bool,
    is_hovered: bool,
    overview_marks: &[ScrollbarMark],
    theme: &gpui_kit::component::theme::Theme,
    window: &mut gpui_kit::Window,
) {
    crate::ui::components::scrollbar::CanvasScrollbar::new(list_bounds, scroll_offset, total_rows, row_height)
        .dragging(is_dragging)
        .hovered(is_hovered)
        .overview_marks(overview_marks)
        .paint(theme, window);
}
