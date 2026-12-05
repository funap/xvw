use super::color::UnsavedChangeColors;
use crate::core::changes::{ChangeKind, UnsavedChanges};
use crate::core::editor::{Editor, LineMap};
use crate::ui::components::scrollbar::ScrollbarMark;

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
