use super::color::UnsavedChangeColors;
use crate::core::changes::{ChangeKind, UnsavedChanges};
use crate::core::editor::{Editor, LineMap};
use crate::ui::components::scrollbar::{SCROLLBAR_MARK_ACTIVE_HEIGHT, ScrollbarMark, ScrollbarMarkLane};
use gpui_kit::Hsla;
use std::ops::Range;
use std::sync::Arc;

/// Inputs describing binary search hit overview markers on the scrollbar track.
#[derive(Clone, Debug)]
pub struct ScrollbarSearchMarksInput {
    pub ranges: Arc<Vec<Range<usize>>>,
    pub tail_ranges: Arc<Vec<Range<usize>>>,
    pub current_range: Option<Range<usize>>,
    pub color: Hsla,
    pub current_color: Hsla,
}

impl Default for ScrollbarSearchMarksInput {
    fn default() -> Self {
        Self {
            ranges: Arc::new(Vec::new()),
            tail_ranges: Arc::new(Vec::new()),
            current_range: None,
            color: gpui_kit::hsla(0.0, 0.0, 0.0, 0.0),
            current_color: gpui_kit::hsla(0.0, 0.0, 0.0, 0.0),
        }
    }
}

impl ScrollbarSearchMarksInput {
    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty() && self.tail_ranges.is_empty() && self.current_range.as_ref().is_none_or(|r| r.start >= r.end)
    }
}

impl PartialEq for ScrollbarSearchMarksInput {
    fn eq(&self, other: &Self) -> bool {
        self.color == other.color
            && self.current_color == other.current_color
            && self.current_range == other.current_range
            && (Arc::ptr_eq(&self.ranges, &other.ranges) || self.ranges.as_ref() == other.ranges.as_ref())
            && (Arc::ptr_eq(&self.tail_ranges, &other.tail_ranges) || self.tail_ranges.as_ref() == other.tail_ranges.as_ref())
    }
}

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
            marks.push(ScrollbarMark::new((b as f32 + 0.5) / bucket_count as f32, colors.color_for(kind)));
        }
    }
    marks
}

/// Collects bucketed normalized overview marks for unsaved changes, byte-range highlights
/// (such as diff markers), and optional binary search hits along the scrollbar track.
pub fn collect_scrollbar_marks(
    changes: Option<&UnsavedChanges>,
    unsaved_colors: UnsavedChangeColors,
    highlights: &[(Range<usize>, Hsla)],
    search_marks: Option<&ScrollbarSearchMarksInput>,
    line_starts: &LineMap,
    total_rows: usize,
    track_height: f32,
) -> Vec<ScrollbarMark> {
    if total_rows == 0 || track_height <= 0.0 {
        return Vec::new();
    }
    let has_unsaved = changes.is_some_and(|c| !c.is_empty());
    let has_search_input = search_marks.is_some_and(|s| !s.is_empty());
    if !has_unsaved && highlights.is_empty() && !has_search_input {
        return Vec::new();
    }
    if highlights.is_empty() && !has_search_input {
        return collect_unsaved_scrollbar_marks(changes.expect("has_unsaved checked"), line_starts, total_rows, unsaved_colors, track_height);
    }

    let bucket_count = (track_height / 2.0).ceil().clamp(1.0, 2048.0) as usize;
    let last_row = total_rows - 1;
    let row_to_bucket = |row: usize| -> usize {
        ((row as f64 / total_rows as f64) * bucket_count as f64)
            .floor()
            .clamp(0.0, (bucket_count - 1) as f64) as usize
    };
    let range_to_buckets = |range: &Range<usize>| -> (usize, usize) {
        let start_row = Editor::find_line_index(range.start, line_starts).min(last_row);
        let end_row = if range.end > range.start + 1 {
            Editor::find_line_index(range.end - 1, line_starts).min(last_row)
        } else {
            start_row
        };
        let b_start = row_to_bucket(start_row);
        let b_end = row_to_bucket(end_row).max(b_start);
        (b_start, b_end)
    };

    let mut base_buckets: Vec<Option<Hsla>> = vec![None; bucket_count];
    let mut has_base_bucket = false;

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
        for (slot, kind) in base_buckets.iter_mut().zip(unsaved_buckets) {
            if let Some(kind) = kind {
                *slot = Some(unsaved_colors.color_for(kind));
                has_base_bucket = true;
            }
        }
    }

    for (range, color) in highlights {
        if range.start >= range.end {
            continue;
        }
        let (b_start, b_end) = range_to_buckets(range);
        for slot in &mut base_buckets[b_start..=b_end] {
            *slot = Some(*color);
        }
        has_base_bucket = true;
    }

    let mut search_passive_buckets: Vec<bool> = Vec::new();
    let mut search_active_buckets: Vec<bool> = Vec::new();
    let mut has_search_bucket = false;

    if let Some(search) = search_marks
        && !search.is_empty()
    {
        search_passive_buckets.resize(bucket_count, false);
        search_active_buckets.resize(bucket_count, false);

        for range in search.ranges.iter().chain(search.tail_ranges.iter()) {
            if range.start >= range.end {
                continue;
            }
            let (b_start, b_end) = range_to_buckets(range);
            for slot in &mut search_passive_buckets[b_start..=b_end] {
                *slot = true;
            }
            has_search_bucket = true;
        }

        if let Some(current) = &search.current_range
            && current.start < current.end
        {
            let (b_start, b_end) = range_to_buckets(current);
            for slot in &mut search_active_buckets[b_start..=b_end] {
                *slot = true;
            }
            has_search_bucket = true;
        }
    }

    let dual_lane = has_base_bucket && has_search_bucket;
    let base_lane = if dual_lane { ScrollbarMarkLane::Left } else { ScrollbarMarkLane::Full };
    let search_lane = if dual_lane { ScrollbarMarkLane::Right } else { ScrollbarMarkLane::Full };

    let mut marks = Vec::new();
    if has_base_bucket {
        for (b, slot) in base_buckets.into_iter().enumerate() {
            if let Some(color) = slot {
                marks.push(ScrollbarMark::new((b as f32 + 0.5) / bucket_count as f32, color).with_lane(base_lane));
            }
        }
    }

    if let Some(search) = search_marks
        && has_search_bucket
    {
        for b in 0..bucket_count {
            if search_passive_buckets[b] && !search_active_buckets[b] {
                marks.push(ScrollbarMark::new((b as f32 + 0.5) / bucket_count as f32, search.color).with_lane(search_lane));
            }
        }
        for (b, &is_active) in search_active_buckets.iter().enumerate() {
            if is_active {
                marks.push(
                    ScrollbarMark::new((b as f32 + 0.5) / bucket_count as f32, search.current_color)
                        .with_lane(search_lane)
                        .with_height(SCROLLBAR_MARK_ACTIVE_HEIGHT),
                );
            }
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
    pub scrollbar_search_marks_version: u64,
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
        search_marks: Option<&ScrollbarSearchMarksInput>,
        line_starts: &LineMap,
        track_height: f32,
    ) -> &[ScrollbarMark] {
        if self.key == Some(key) {
            return &self.marks;
        }
        self.marks = collect_scrollbar_marks(changes, key.unsaved_colors, highlights, search_marks, line_starts, key.total_rows, track_height);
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
