use crate::core::editor::Editor;
use crate::core::encoding::Encoding;
use crate::core::pattern::{CompiledPatternRule, PatternCollection, compile_active_rules, scan_viewport_highlights};
use crate::core::search::{CompiledSearch, SearchLimit, SearchMode, TextSearchFlags, compile_search, find_ranges_segmented};
use crate::ui::views::hex_view::{HighlightStyle, ScrollbarSearchMarksInput, SearchHighlightColors};
use gpui_kit::Hsla;
use std::ops::Range;
use std::sync::Arc;

const REGEX_VIEWPORT_PAD: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct HighlightSyncState {
    pub(super) cursor_offset: Option<usize>,
    pub(super) search_generation: usize,
    pub(super) search_current_result: Option<usize>,
    pub(super) search_results_len: usize,
    pub(super) find_generation: usize,
    pub(super) has_search: bool,
    pub(super) pattern_revision: u64,
    pub(super) has_patterns: bool,
    pub(super) doc_generation: usize,
    pub(super) encoding: Encoding,
    pub(super) scroll_top_row: Option<usize>,
}

impl HighlightSyncState {
    pub(super) fn from_snapshot(ed: &Editor, has_search: bool, pattern_revision: u64, has_patterns: bool, scroll_top_row: Option<usize>) -> Self {
        let doc_generation = ed.document.read().map(|d| d.history.state_id()).unwrap_or(0);
        Self {
            cursor_offset: Some(ed.cursor.offset),
            search_generation: ed.search_state.generation,
            search_current_result: ed.search_state.current_result(),
            search_results_len: ed.search_state.results.len(),
            find_generation: ed.find_state.generation,
            has_search,
            pattern_revision,
            has_patterns,
            doc_generation,
            encoding: ed.options.encoding,
            scroll_top_row,
        }
    }

    pub(super) fn needs_editor_refresh(self, last: Self) -> bool {
        let search_changed = self.search_generation != last.search_generation
            || self.search_current_result != last.search_current_result
            || self.search_results_len != last.search_results_len;
        let find_changed = self.find_generation != last.find_generation;
        let cursor_changed_with_search = self.has_search && self.cursor_offset != last.cursor_offset;
        let search_visibility_changed = self.has_search != last.has_search;
        let pattern_changed = self.pattern_revision != last.pattern_revision
            || self.has_patterns != last.has_patterns
            || ((self.has_patterns || self.has_search) && (self.doc_generation != last.doc_generation || self.encoding != last.encoding));
        cursor_changed_with_search || search_changed || find_changed || search_visibility_changed || pattern_changed
    }

    pub(super) fn needs_scroll_refresh(self, last: Self) -> bool {
        (self.has_search || self.has_patterns) && self != last
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct CachedPatternRules {
    revision: Option<u64>,
    encoding: Encoding,
    compiled: Vec<CompiledPatternRule>,
}

impl CachedPatternRules {
    pub(super) fn resolve_compiled(&mut self, collection: &PatternCollection, revision: u64, encoding: Encoding) -> &[CompiledPatternRule] {
        if self.revision != Some(revision) || self.encoding != encoding {
            self.revision = Some(revision);
            self.encoding = encoding;
            self.compiled = if collection.has_active_visual_rules() {
                compile_active_rules(collection, encoding)
            } else {
                Vec::new()
            };
        }
        &self.compiled
    }
}

/// Scans only the visible viewport for active pattern rules and converts matched spans to `HighlightStyle`.
pub(super) fn scan_viewport_pattern_highlights(
    data: &[u8],
    compiled_rules: &[CompiledPatternRule],
    segments: &[Range<usize>],
    start: usize,
    end: usize,
) -> Vec<(Range<usize>, HighlightStyle)> {
    if compiled_rules.is_empty() || start >= end {
        return Vec::new();
    }
    scan_viewport_highlights(data, compiled_rules, segments, start..end)
        .into_iter()
        .map(|span| {
            let bg = span.bg_color.resolve_bg().map(Hsla::from);
            let fg = span.fg_color.resolve_fg().map(Hsla::from);
            (span.range, HighlightStyle::pattern(bg, fg))
        })
        .collect()
}

#[derive(Clone, Debug, Default)]
pub(super) struct CachedSearchPattern {
    query: String,
    mode: SearchMode,
    encoding: Encoding,
    flags: TextSearchFlags,
    compiled: Option<CompiledSearch>,
}

impl CachedSearchPattern {
    pub(super) fn resolve_compiled(&mut self, query: &str, mode: SearchMode, encoding: Encoding, flags: TextSearchFlags) -> Option<&CompiledSearch> {
        let encoding_relevant = mode == SearchMode::Text;
        let effective_flags = if encoding_relevant { flags } else { TextSearchFlags::default() };
        if self.query != query || self.mode != mode || (encoding_relevant && (self.encoding != encoding || self.flags != effective_flags)) {
            self.query.clear();
            self.query.push_str(query);
            self.mode = mode;
            self.encoding = encoding;
            self.flags = effective_flags;
            self.compiled = if query.is_empty() {
                None
            } else {
                compile_search(query, mode, encoding, effective_flags).ok()
            };
        }
        self.compiled.as_ref()
    }
}

/// Returns the subslice of sorted match offsets whose intervals `[m, m + pattern_len)` intersect `viewport`.
#[inline]
pub(super) fn viewport_match_slice(results: &[usize], pattern_len: usize, viewport: Range<usize>) -> &[usize] {
    if results.is_empty() || pattern_len == 0 || viewport.is_empty() {
        return &[];
    }
    let lo = results.partition_point(|&m| m.saturating_add(pattern_len) <= viewport.start);
    let hi = results.partition_point(|&m| m < viewport.end);
    if lo >= hi { &[] } else { &results[lo..hi] }
}

/// Returns the subslice of sorted non-overlapping match ranges that intersect `viewport`.
#[inline]
pub(super) fn viewport_range_slice(ranges: &[Range<usize>], viewport: Range<usize>) -> &[Range<usize>] {
    if ranges.is_empty() || viewport.is_empty() {
        return &[];
    }
    let lo = ranges.partition_point(|r| r.end <= viewport.start);
    let hi = ranges.partition_point(|r| r.start < viewport.end);
    if lo >= hi { &[] } else { &ranges[lo..hi] }
}

pub(super) fn scan_viewport_ranges(data: &[u8], compiled: &CompiledSearch, segments: &[Range<usize>], start: usize, end: usize) -> Vec<Range<usize>> {
    let pad = compiled.fixed_len().unwrap_or(REGEX_VIEWPORT_PAD);
    let scan_start = start.saturating_sub(pad);
    let scan_end = end.saturating_add(pad);
    find_ranges_segmented(data, compiled, SearchLimit::Unlimited, segments, Some(scan_start..scan_end), None)
        .into_iter()
        .filter(|r| r.end > start && r.start < end)
        .collect()
}

/// Composes search panel highlights and find widget highlights, giving precedence
/// to find widget highlights where they overlap.
pub(crate) fn compose_search_highlights(
    search_panel_highlights: Vec<(Range<usize>, Hsla)>,
    find_highlights: Vec<(Range<usize>, Hsla)>,
) -> Vec<(Range<usize>, Hsla)> {
    if find_highlights.is_empty() {
        return search_panel_highlights;
    }
    if search_panel_highlights.is_empty() {
        return find_highlights;
    }
    let find_mask: Vec<Range<usize>> = find_highlights.iter().map(|(r, _)| r.clone()).collect();
    let effective_search_highlights = subtract_ranges(search_panel_highlights, &find_mask);
    let mut combined = effective_search_highlights;
    combined.extend(find_highlights);
    combined
}

/// Subtracts a slice of mask ranges from a vector of highlighted ranges, preserving
/// non-overlapping portions with their original colors.
pub(super) fn subtract_ranges(source_ranges: Vec<(Range<usize>, Hsla)>, mask_ranges: &[Range<usize>]) -> Vec<(Range<usize>, Hsla)> {
    if mask_ranges.is_empty() {
        return source_ranges;
    }

    let mut result = Vec::new();

    for (range, color) in source_ranges {
        if range.start >= range.end {
            continue;
        }
        let mut current_pieces = vec![range];

        for mask in mask_ranges {
            if mask.start >= mask.end {
                continue;
            }
            let mut next_pieces = Vec::new();
            for piece in current_pieces {
                if piece.start >= mask.end || piece.end <= mask.start {
                    // No overlap
                    next_pieces.push(piece);
                } else {
                    // Overlap exists
                    if piece.start < mask.start {
                        next_pieces.push(piece.start..mask.start);
                    }
                    if piece.end > mask.end {
                        next_pieces.push(mask.end..piece.end);
                    }
                }
            }
            current_pieces = next_pieces;
            if current_pieces.is_empty() {
                break;
            }
        }

        for piece in current_pieces {
            if piece.start < piece.end {
                result.push((piece, color));
            }
        }
    }

    result
}

/// Builds normalized scrollbar search mark inputs with Find Bar taking precedence over SearchPanel.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_editor_scrollbar_search_marks(
    find_bar_active: bool,
    find_ranges: &Arc<Vec<Range<usize>>>,
    find_tail_ranges: &Arc<Vec<Range<usize>>>,
    find_current_range: Option<Range<usize>>,
    search_panel_active: bool,
    search_panel_ranges: &Arc<Vec<Range<usize>>>,
    search_panel_offsets: &[usize],
    search_panel_fallback_len: usize,
    search_panel_tail_ranges: &Arc<Vec<Range<usize>>>,
    search_panel_current_range: Option<Range<usize>>,
    colors: SearchHighlightColors,
) -> ScrollbarSearchMarksInput {
    if find_bar_active {
        return ScrollbarSearchMarksInput {
            ranges: Arc::clone(find_ranges),
            tail_ranges: Arc::clone(find_tail_ranges),
            current_range: find_current_range,
            color: colors.scrollbar_mark,
            current_color: colors.scrollbar_active_mark,
        };
    }

    if search_panel_active {
        let ranges = if !search_panel_ranges.is_empty() {
            Arc::clone(search_panel_ranges)
        } else if !search_panel_offsets.is_empty() {
            let len = search_panel_fallback_len.max(1);
            Arc::new(search_panel_offsets.iter().map(|&off| off..off.saturating_add(len)).collect())
        } else {
            Arc::new(Vec::new())
        };
        return ScrollbarSearchMarksInput {
            ranges,
            tail_ranges: Arc::clone(search_panel_tail_ranges),
            current_range: search_panel_current_range,
            color: colors.scrollbar_mark,
            current_color: colors.scrollbar_active_mark,
        };
    }

    ScrollbarSearchMarksInput::default()
}
