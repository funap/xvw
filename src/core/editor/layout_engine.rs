use crate::core::document::Document;
use crate::core::layout::{BYTES_PER_ROW, LayoutSegment, LineMap, SegmentKind, SparseLineMap};
use crate::core::structure::ParseResult;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
enum CollapsedStructsKey {
    Version(u64),
    Snapshot(HashSet<String>),
}

impl CollapsedStructsKey {
    fn matches(&self, version: Option<u64>, collapsed_struct_ids: &HashSet<String>) -> bool {
        match (self, version) {
            (Self::Version(cached), Some(v)) => *cached == v,
            (Self::Snapshot(cached), None) => cached == collapsed_struct_ids,
            _ => false,
        }
    }

    fn capture(version: Option<u64>, collapsed_struct_ids: &HashSet<String>) -> Self {
        match version {
            Some(v) => Self::Version(v),
            None => Self::Snapshot(collapsed_struct_ids.clone()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LayoutCacheKey {
    layout_version: usize,
    bookmarks_version: u64,
    pattern_breaks_version: u64,
    bytes_per_row: usize,
    total_size: usize,
    show_inline_structure_view: bool,
    is_parsing_structure: bool,
    parse_result_identity: Option<(usize, usize, usize)>,
    collapsed_structs: CollapsedStructsKey,
}

impl LayoutCacheKey {
    fn parse_identity(parse_result: &Option<Arc<ParseResult>>) -> Option<(usize, usize, usize)> {
        parse_result
            .as_ref()
            .map(|res| (Arc::as_ptr(res) as usize, res.total_parsed_bytes, res.fields.len()))
    }

    #[allow(clippy::too_many_arguments)]
    fn matches(
        &self,
        doc: &Document,
        bytes_per_row: usize,
        show_inline_structure_view: bool,
        is_parsing_structure: bool,
        collapsed_struct_ids: &HashSet<String>,
        structure_layout_version: Option<u64>,
        pattern_breaks_version: u64,
    ) -> bool {
        self.layout_version == doc.layout_version()
            && self.bookmarks_version == doc.metadata.bookmarks.version()
            && self.pattern_breaks_version == pattern_breaks_version
            && self.bytes_per_row == bytes_per_row
            && self.total_size == doc.buffer.len()
            && self.show_inline_structure_view == show_inline_structure_view
            && self.is_parsing_structure == is_parsing_structure
            && self.parse_result_identity == Self::parse_identity(&doc.metadata.parse_result)
            && self.collapsed_structs.matches(structure_layout_version, collapsed_struct_ids)
    }
}

/// Caches and computes layout mapping from buffer offsets to visual lines.
///
/// Cache invalidation is version-driven via [`LayoutCacheKey`], so mutations that bump
/// document/bookmark/structure/pattern versions invalidate automatically on next lookup.
#[derive(Debug)]
pub struct LayoutEngine {
    cached_line_map: RefCell<Option<LineMap>>,
    cached_key: RefCell<Option<LayoutCacheKey>>,
    bytes_per_row: Cell<usize>,
}

impl Default for LayoutEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl LayoutEngine {
    /// Creates a new `LayoutEngine` with the default bytes per row.
    pub fn new() -> Self {
        Self::with_bytes_per_row(BYTES_PER_ROW)
    }

    /// Creates a new `LayoutEngine` with custom bytes per row.
    pub fn with_bytes_per_row(bytes_per_row: usize) -> Self {
        Self {
            cached_line_map: RefCell::new(None),
            cached_key: RefCell::new(None),
            bytes_per_row: Cell::new(bytes_per_row.max(1)),
        }
    }

    /// Returns the number of bytes displayed per standard row.
    pub fn bytes_per_row(&self) -> usize {
        self.bytes_per_row.get()
    }

    /// Sets the number of bytes displayed per row and invalidates the cached layout if changed.
    pub fn set_bytes_per_row(&self, bytes_per_row: usize) {
        let bytes_per_row = bytes_per_row.max(1);
        if self.bytes_per_row.get() != bytes_per_row {
            self.bytes_per_row.set(bytes_per_row);
            self.invalidate();
        }
    }

    /// Invalidates the cached line map.
    pub fn invalidate(&self) {
        self.cached_line_map.replace(None);
        self.cached_key.replace(None);
    }

    /// Finds the line index containing `offset`, returning the data line if duplicate empty lines exist.
    pub fn find_line_index(offset: usize, line_starts: &LineMap) -> usize {
        match line_starts.binary_search(&offset) {
            Ok(mut idx) => {
                while idx + 1 < line_starts.len() && line_starts.get(idx + 1) == Some(offset) {
                    idx += 1;
                }
                idx
            }
            Err(idx) => idx.saturating_sub(1),
        }
    }

    /// Binary search lookup for `offset` within a sorted slice of line start offsets.
    pub fn find_line_index_in_slice(offset: usize, line_starts: &[usize]) -> usize {
        match line_starts.binary_search(&offset) {
            Ok(mut idx) => {
                while idx + 1 < line_starts.len() && line_starts[idx + 1] == offset {
                    idx += 1;
                }
                idx
            }
            Err(idx) => idx.saturating_sub(1),
        }
    }

    /// 上方向の次のデータ行（空行・折りたたみ行をスキップ）のインデックスを返す。
    pub fn prev_data_line(idx: usize, line_starts: &LineMap, folded_regions: &BTreeMap<usize, usize>) -> Option<usize> {
        let mut i = idx.checked_sub(1)?;
        if line_starts.is_empty() {
            return None;
        }
        loop {
            let line_start = line_starts.get(i)?;
            let line_end = if i + 1 < line_starts.len() {
                line_starts.get(i + 1)?
            } else {
                return if folded_regions.contains_key(&line_start) { None } else { Some(i) };
            };
            if line_end > line_start && !folded_regions.contains_key(&line_start) {
                return Some(i);
            }
            if i == 0 {
                return None;
            }
            i -= 1;
        }
    }

    /// 下方向の次のデータ行（空行・折りたたみ行をスキップ）のインデックスを返す。
    pub fn next_data_line(idx: usize, line_starts: &LineMap, total_size: usize, folded_regions: &BTreeMap<usize, usize>) -> Option<usize> {
        let mut i = idx + 1;
        while i < line_starts.len() {
            let line_start = line_starts.get(i)?;
            let line_end = if i + 1 < line_starts.len() { line_starts.get(i + 1)? } else { total_size };
            if line_end > line_start && !folded_regions.contains_key(&line_start) {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    /// Returns true if the inline structure view is active with a completed parse result.
    #[inline]
    fn is_structure_view_active(doc: &Document, show_inline_structure_view: bool, is_parsing_structure: bool) -> bool {
        show_inline_structure_view && !is_parsing_structure && doc.metadata.parse_result.as_ref().is_some_and(|res| !res.is_live())
    }

    /// Returns true if the document layout deviates from standard fixed-width rows.
    pub fn has_custom_layout(doc: &Document, show_inline_structure_view: bool, is_parsing_structure: bool) -> bool {
        Self::has_custom_layout_with_patterns(doc, show_inline_structure_view, is_parsing_structure, false)
    }

    /// Returns true if the document layout deviates from standard fixed-width rows,
    /// accounting for dynamic pattern line breaks when Structure View is inactive.
    pub fn has_custom_layout_with_patterns(doc: &Document, show_inline_structure_view: bool, is_parsing_structure: bool, has_pattern_breaks: bool) -> bool {
        let meta = &doc.metadata;
        let structure_view_active = Self::is_structure_view_active(doc, show_inline_structure_view, is_parsing_structure);
        !meta.custom_layout.is_empty()
            || !meta.bookmarks.hidden_colors.is_empty()
            || !meta.bookmarks.hidden_ids.is_empty()
            || meta.bookmarks.hide_unbookmarked
            || structure_view_active
            || (has_pattern_breaks && !structure_view_active)
            || doc.address_map.has_gaps()
    }

    /// Computes or retrieves the cached line mapping for `doc` without pattern breaks.
    pub fn line_starts(&self, doc: &Document, show_inline_structure_view: bool, is_parsing_structure: bool, collapsed_struct_ids: &HashSet<String>) -> LineMap {
        self.line_starts_with_versions(doc, show_inline_structure_view, is_parsing_structure, collapsed_struct_ids, None, &[], 0)
    }

    /// Computes or retrieves the cached line mapping for `doc`, merging dynamic `pattern_breaks`
    /// when inline Structure View is not active.
    pub fn line_starts_with_patterns(
        &self,
        doc: &Document,
        show_inline_structure_view: bool,
        is_parsing_structure: bool,
        collapsed_struct_ids: &HashSet<String>,
        pattern_breaks: &[usize],
        pattern_breaks_version: u64,
    ) -> LineMap {
        self.line_starts_with_versions(
            doc,
            show_inline_structure_view,
            is_parsing_structure,
            collapsed_struct_ids,
            None,
            pattern_breaks,
            pattern_breaks_version,
        )
    }

    /// Computes or retrieves the cached line mapping using version counters for O(1) cache validation.
    #[allow(clippy::too_many_arguments)]
    pub fn line_starts_with_versions(
        &self,
        doc: &Document,
        show_inline_structure_view: bool,
        is_parsing_structure: bool,
        collapsed_struct_ids: &HashSet<String>,
        structure_layout_version: Option<u64>,
        pattern_breaks: &[usize],
        pattern_breaks_version: u64,
    ) -> LineMap {
        let current_layout_version = doc.layout_version();
        let bytes_per_row = self.bytes_per_row.get();
        let total_size = doc.buffer.len();

        let cache_hit = self.cached_key.borrow().as_ref().is_some_and(|key| {
            key.matches(
                doc,
                bytes_per_row,
                show_inline_structure_view,
                is_parsing_structure,
                collapsed_struct_ids,
                structure_layout_version,
                pattern_breaks_version,
            )
        });

        if cache_hit && let Some(cached) = self.cached_line_map.borrow().as_ref() {
            return cached.clone();
        }

        self.cached_line_map.replace(None);
        self.cached_key.replace(None);

        let meta = &doc.metadata;
        let structure_view_active = Self::is_structure_view_active(doc, show_inline_structure_view, is_parsing_structure);
        let apply_pattern_breaks = !structure_view_active && !pattern_breaks.is_empty();

        // The parser prepares the default expanded structure layout before it
        // publishes the 100% result. Reuse it directly on the UI thread; the
        // dynamic builder below remains the compatibility path for custom
        // joins/breaks and collapsed structures.
        let map = if structure_view_active
            && collapsed_struct_ids.is_empty()
            && meta.custom_layout.is_empty()
            && meta.bookmarks.hidden_colors.is_empty()
            && meta.bookmarks.hidden_ids.is_empty()
            && !meta.bookmarks.hide_unbookmarked
            && !doc.address_map.has_gaps()
            && let Some(parse_res) = &meta.parse_result
            && let Some(line_map) = &parse_res.structure_line_map
            && line_map.bytes_per_row() == bytes_per_row
            && line_map.total_size() == total_size
        {
            (**line_map).clone()
        } else if !Self::has_custom_layout_with_patterns(doc, show_inline_structure_view, is_parsing_structure, !pattern_breaks.is_empty()) {
            LineMap::Standard { total_size, bytes_per_row }
        } else {
            let mut folded_regions = (*doc.computed_folded_regions()).clone();
            if structure_view_active && let Some(parse_res) = &meta.parse_result {
                parse_res.collect_collapsed_ranges(collapsed_struct_ids, &mut folded_regions);
            }
            let mut segments = Vec::new();

            if total_size == 0 {
                segments.push(LayoutSegment {
                    start_offset: 0,
                    start_line: 0,
                    byte_len: 0,
                    line_count: 1,
                    kind: SegmentKind::Custom { starts: Arc::new(vec![0]) },
                });
            } else {
                let mut current = 0;
                let mut current_line = 0;

                let custom_breaks = &meta.custom_layout.breaks;
                let custom_joins = &meta.custom_layout.joins;
                let mut empty_line_counts = meta.custom_layout.empty_lines.clone();

                let mut segment_breaks = std::collections::BTreeSet::new();
                doc.address_map.collect_segment_breaks(&mut segment_breaks);
                doc.address_map.collect_gap_lines(&mut empty_line_counts);

                let mut field_breaks: Vec<usize> = Vec::new();
                if structure_view_active && let Some(parse_res) = &meta.parse_result {
                    parse_res.collect_field_breaks(&mut field_breaks, collapsed_struct_ids);
                    parse_res.collect_structure_header_lines(&mut empty_line_counts, collapsed_struct_ids);
                }

                let extra_pattern_len = if apply_pattern_breaks { pattern_breaks.len() } else { 0 };
                let mut break_events: Vec<usize> = Vec::with_capacity(
                    custom_breaks.len() + segment_breaks.len() + empty_line_counts.len() + folded_regions.len() * 2 + field_breaks.len() + extra_pattern_len,
                );
                break_events.extend(custom_breaks.iter().copied());
                break_events.extend(segment_breaks.iter().copied());
                break_events.extend(empty_line_counts.keys().copied());
                for (&s, &e) in folded_regions.iter() {
                    let s = s.min(total_size);
                    let e = e.min(total_size);
                    if s < e {
                        break_events.push(s);
                        break_events.push(e);
                    }
                }
                break_events.extend_from_slice(&field_breaks);
                if apply_pattern_breaks {
                    break_events.extend(pattern_breaks.iter().copied().filter(|&b| b > 0 && b < total_size));
                }
                break_events.sort_unstable();
                break_events.dedup();

                let mut layout_events: Vec<usize> = Vec::with_capacity(break_events.len() + custom_joins.len());
                layout_events.extend_from_slice(&break_events);
                layout_events.extend(custom_joins.iter().copied());
                layout_events.sort_unstable();
                layout_events.dedup();

                let mut event_idx = 0;
                let mut break_idx = 0;

                while current < total_size {
                    // Check if current is a fold start
                    if let Some(&raw_fold_end) = folded_regions.get(&current) {
                        let fold_end = raw_fold_end.min(total_size);
                        if fold_end <= current {
                            current += 1;
                            continue;
                        }
                        let empty_count = empty_line_counts.remove(&current).unwrap_or(0);
                        let mut starts = Vec::with_capacity(empty_count + 1);
                        for _ in 0..empty_count {
                            starts.push(current);
                        }
                        starts.push(current);
                        let line_count = starts.len();
                        segments.push(LayoutSegment {
                            start_offset: current,
                            start_line: current_line,
                            byte_len: fold_end - current,
                            line_count,
                            kind: SegmentKind::Custom { starts: Arc::new(starts) },
                        });
                        current = fold_end;
                        current_line += line_count;
                        continue;
                    }

                    // Find next event > current
                    while event_idx < layout_events.len() && layout_events[event_idx] <= current {
                        event_idx += 1;
                    }
                    let next_event = if event_idx < layout_events.len() {
                        Some(layout_events[event_idx])
                    } else {
                        None
                    };

                    match next_event {
                        Some(ev) if ev - current > bytes_per_row => {
                            // We can fit one or more standard lines of bytes_per_row
                            let n = (ev - current - 1) / bytes_per_row;
                            if n > 0 {
                                let len_bytes = n * bytes_per_row;
                                segments.push(LayoutSegment {
                                    start_offset: current,
                                    start_line: current_line,
                                    byte_len: len_bytes,
                                    line_count: n,
                                    kind: SegmentKind::Standard,
                                });
                                current += len_bytes;
                                current_line += n;
                                continue;
                            }
                        }
                        None if total_size - current >= bytes_per_row => {
                            // No more events, and we have at least one full standard line remaining
                            let remaining_bytes = total_size - current;
                            let n = remaining_bytes / bytes_per_row;
                            let len_bytes = n * bytes_per_row;
                            segments.push(LayoutSegment {
                                start_offset: current,
                                start_line: current_line,
                                byte_len: len_bytes,
                                line_count: n,
                                kind: SegmentKind::Standard,
                            });
                            current += len_bytes;
                            current_line += n;
                            continue;
                        }
                        _ => {}
                    }

                    // Otherwise, we are too close to an event or at the end of the file.
                    // We must generate a Custom segment using localized layout logic.
                    let mut starts = Vec::new();
                    let start_offset = current;
                    let start_line = current_line;

                    while current < total_size {
                        // If current is a fold start, finish this segment if not empty, or handle fold
                        if let Some(&raw_fold_end) = folded_regions.get(&current) {
                            let fold_end = raw_fold_end.min(total_size);
                            if !starts.is_empty() {
                                break;
                            }
                            if fold_end <= current {
                                current += 1;
                                break;
                            }
                            if let Some(count) = empty_line_counts.remove(&current) {
                                for _ in 0..count {
                                    starts.push(current);
                                }
                            }
                            starts.push(current);
                            current = fold_end;
                            break;
                        }

                        // Check if we can transition back to Standard mode.
                        if !starts.is_empty() {
                            while event_idx < layout_events.len() && layout_events[event_idx] < current {
                                event_idx += 1;
                            }
                            let next_ev = if event_idx < layout_events.len() {
                                Some(layout_events[event_idx])
                            } else {
                                None
                            };

                            let can_transition = match next_ev {
                                Some(ev) => ev - current > bytes_per_row,
                                None => total_size - current >= bytes_per_row,
                            };

                            if can_transition {
                                break;
                            }
                        }

                        // Process empty lines at current
                        if let Some(count) = empty_line_counts.remove(&current) {
                            for _ in 0..count {
                                starts.push(current);
                            }
                        }

                        starts.push(current);

                        // Find next event break after current in O(1) amortized
                        while break_idx < break_events.len() && break_events[break_idx] <= current {
                            break_idx += 1;
                        }
                        let next_event_break = break_events.get(break_idx).copied();

                        // Advance in bytes_per_row increments, skipping joined boundaries
                        let mut next_pos = current + bytes_per_row;
                        while custom_joins.contains(&next_pos) && next_pos < total_size {
                            next_pos += bytes_per_row;
                        }

                        match next_event_break {
                            Some(break_pos) if break_pos < next_pos && break_pos > current => {
                                current = break_pos;
                            }
                            _ => {
                                current = next_pos;
                            }
                        }
                    }

                    let line_count = starts.len();
                    let byte_len = current.saturating_sub(start_offset);

                    segments.push(LayoutSegment {
                        start_offset,
                        start_line,
                        byte_len,
                        line_count,
                        kind: SegmentKind::Custom { starts: Arc::new(starts) },
                    });
                    current_line += line_count;
                }
            }

            // Quick final pass to compute max_bytes_per_row and total_lines
            let mut max_bytes_per_row = bytes_per_row;
            let mut total_lines = 0;
            for i in 0..segments.len() {
                let seg = &segments[i];
                total_lines += seg.line_count;
                match &seg.kind {
                    SegmentKind::Standard => {
                        if i + 1 == segments.len() {
                            let last_line_start = seg.start_offset + (seg.line_count - 1) * bytes_per_row;
                            let last_line_len = total_size - last_line_start;
                            max_bytes_per_row = max_bytes_per_row.max(last_line_len);
                        }
                    }
                    SegmentKind::Custom { starts } => {
                        let next_start_offset = if i + 1 < segments.len() { segments[i + 1].start_offset } else { total_size };
                        for j in 0..seg.line_count {
                            let line_st = starts[j];
                            if folded_regions.contains_key(&line_st) {
                                continue;
                            }
                            let end = if j + 1 < seg.line_count { starts[j + 1] } else { next_start_offset };
                            max_bytes_per_row = max_bytes_per_row.max(end.saturating_sub(line_st));
                        }
                    }
                }
            }

            LineMap::Sparse(Arc::new(SparseLineMap {
                segments,
                total_lines,
                total_size,
                max_bytes_per_row,
                bytes_per_row,
            }))
        };

        *self.cached_key.borrow_mut() = Some(LayoutCacheKey {
            layout_version: current_layout_version,
            bookmarks_version: doc.metadata.bookmarks.version(),
            pattern_breaks_version,
            bytes_per_row,
            total_size,
            show_inline_structure_view,
            is_parsing_structure,
            parse_result_identity: LayoutCacheKey::parse_identity(&doc.metadata.parse_result),
            collapsed_structs: CollapsedStructsKey::capture(structure_layout_version, collapsed_struct_ids),
        });
        *self.cached_line_map.borrow_mut() = Some(map.clone());
        map
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::buffer::Buffer;
    use std::path::PathBuf;

    #[test]
    fn test_layout_engine_standard_and_invalidation() {
        let engine = LayoutEngine::new();
        let doc = Document::new(PathBuf::from("test.bin"), Buffer::new(vec![0; 48]));
        let collapsed = HashSet::new();

        let map = engine.line_starts(&doc, false, false, &collapsed);
        assert_eq!(map.len(), 3); // 48 / 16 = 3 lines
        assert_eq!(map.get(0), Some(0));
        assert_eq!(map.get(1), Some(16));
        assert_eq!(map.get(2), Some(32));

        // Binary search find_line_index
        assert_eq!(LayoutEngine::find_line_index(0, &map), 0);
        assert_eq!(LayoutEngine::find_line_index(15, &map), 0);
        assert_eq!(LayoutEngine::find_line_index(16, &map), 1);
        assert_eq!(LayoutEngine::find_line_index(47, &map), 2);

        // Invalidate cached map
        engine.invalidate();
        assert!(engine.cached_line_map.borrow().is_none());
    }

    #[test]
    fn test_layout_engine_custom_bytes_per_row() {
        let engine = LayoutEngine::with_bytes_per_row(8);
        assert_eq!(engine.bytes_per_row(), 8);
        let doc = Document::new(PathBuf::from("test.bin"), Buffer::new(vec![0; 48]));
        let collapsed = HashSet::new();

        let map = engine.line_starts(&doc, false, false, &collapsed);
        assert_eq!(map.len(), 6); // 48 / 8 = 6 lines
        assert_eq!(map.get(0), Some(0));
        assert_eq!(map.get(1), Some(8));
        assert_eq!(map.get(2), Some(16));
        assert_eq!(map.bytes_per_row(), 8);

        // Update bytes_per_row to 24
        engine.set_bytes_per_row(24);
        assert_eq!(engine.bytes_per_row(), 24);
        let map2 = engine.line_starts(&doc, false, false, &collapsed);
        assert_eq!(map2.len(), 2); // 48 / 24 = 2 lines
        assert_eq!(map2.get(0), Some(0));
        assert_eq!(map2.get(1), Some(24));
        assert_eq!(map2.bytes_per_row(), 24);
    }

    #[test]
    fn test_layout_engine_fast_path_respects_hide_unbookmarked() {
        use crate::core::bookmark::{BookmarkColor, BookmarkItem};
        use crate::core::color::RgbaColor;
        use crate::core::structure::{FieldValue, ParsedField};

        let mut doc = Document::new(PathBuf::from("test.bin"), Buffer::new(vec![0; 64]));
        let field = ParsedField {
            id: "magic".into(),
            field_type: "u4be".into(),
            offset: 0,
            size: 4,
            value: FieldValue::U32(0),
            color: RgbaColor::default(),
            description: None,
            children: Vec::new(),
            enum_label: None,
            is_instance: false,
        };
        let parse_res = ParseResult::new("test".into(), vec![field], 4, Vec::new()).with_structure_line_map(64);
        doc.metadata.parse_result = Some(Arc::new(parse_res));

        doc.metadata.bookmarks.add(BookmarkItem::new(16, 16, BookmarkColor::Red, "Marked"), 64);
        doc.metadata.bookmarks.set_hide_unbookmarked(true);

        let engine = LayoutEngine::new();
        let map = engine.line_starts(&doc, true, false, &HashSet::new());

        // Unbookmarked gaps [0..16) and [32..64) must remain folded even when structure_line_map exists.
        assert_eq!(map, vec![0, 16, 32]);
    }

    #[test]
    fn test_layout_engine_cache_tracks_structure_and_bookmark_inputs() {
        use crate::core::bookmark::{BookmarkColor, BookmarkItem};
        use crate::core::color::RgbaColor;
        use crate::core::structure::{FieldValue, ParsedField};

        let mut doc = Document::new(PathBuf::from("test.bin"), Buffer::new(vec![0; 48]));
        let header = ParsedField {
            id: "header".into(),
            field_type: "header_t".into(),
            offset: 0,
            size: 16,
            value: FieldValue::Struct,
            color: RgbaColor::default(),
            description: None,
            children: vec![
                ParsedField {
                    id: "magic".into(),
                    field_type: "u8".into(),
                    offset: 0,
                    size: 8,
                    value: FieldValue::U64(1),
                    color: RgbaColor::default(),
                    description: None,
                    children: Vec::new(),
                    enum_label: None,
                    is_instance: false,
                },
                ParsedField {
                    id: "flags".into(),
                    field_type: "u8".into(),
                    offset: 8,
                    size: 8,
                    value: FieldValue::U64(2),
                    color: RgbaColor::default(),
                    description: None,
                    children: Vec::new(),
                    enum_label: None,
                    is_instance: false,
                },
            ],
            enum_label: None,
            is_instance: false,
        };
        let parse_res = ParseResult::new("test".into(), vec![header], 16, Vec::new()).with_structure_line_map(48);
        doc.metadata.parse_result = Some(Arc::new(parse_res));

        let engine = LayoutEngine::new();
        let mut collapsed = HashSet::new();

        // Standard layout when inline structure view is off
        assert_eq!(engine.line_starts(&doc, false, false, &collapsed), vec![0, 16, 32]);

        // Enabling inline structure view must invalidate cache automatically
        assert_eq!(engine.line_starts(&doc, true, false, &collapsed), vec![0, 0, 8, 16, 32]);

        // Switching into active parse state must fall back to standard layout automatically
        assert_eq!(engine.line_starts(&doc, true, true, &collapsed), vec![0, 16, 32]);

        // Collapsing a structure ID must invalidate cache without manual engine.invalidate()
        collapsed.insert("0:0:header".to_string());
        assert_eq!(engine.line_starts(&doc, true, false, &collapsed), vec![0, 16, 32]);

        // Bookmark state changes track bookmarks.version() even if layout_version wasn't bumped directly
        doc.metadata.bookmarks.add(BookmarkItem::new(32, 16, BookmarkColor::Blue, "Tail"), 48);
        doc.metadata.bookmarks.hide_color(BookmarkColor::Blue);
        assert_eq!(engine.line_starts(&doc, false, false, &HashSet::new()), vec![0, 16, 32]);
        assert!(engine.line_starts(&doc, false, false, &HashSet::new()).len() == 3);

        doc.metadata.bookmarks.set_hide_unbookmarked(true);
        assert_eq!(engine.line_starts(&doc, false, false, &HashSet::new()), vec![0, 32]);
    }

    #[test]
    fn test_layout_engine_pattern_breaks_dynamic_and_structure_suppression() {
        use crate::core::address_map::{AddressMap, MemorySegment};
        use crate::core::bookmark::{BookmarkColor, BookmarkItem};
        use crate::core::color::RgbaColor;
        use crate::core::structure::{FieldValue, ParsedField};

        let mut doc = Document::new(PathBuf::from("test.bin"), Buffer::new(vec![0; 48]));
        let engine = LayoutEngine::new();
        let collapsed = HashSet::new();

        // Standard layout initially
        assert_eq!(engine.line_starts_with_patterns(&doc, false, false, &collapsed, &[], 0), vec![0, 16, 32]);
        assert!(doc.metadata.custom_layout.is_empty());

        // Apply dynamic pattern breaks at 6 and 20 -> [0, 6, 20, 36]
        let pbreaks = vec![6, 20];
        assert_eq!(
            engine.line_starts_with_patterns(&doc, false, false, &collapsed, &pbreaks, 1),
            vec![0, 6, 20, 36]
        );
        // Document's persistent custom_layout must remain completely untouched
        assert!(doc.metadata.custom_layout.is_empty());

        // Clearing pattern breaks restores exact standard layout immediately via cache key change
        assert_eq!(engine.line_starts_with_patterns(&doc, false, false, &collapsed, &[], 2), vec![0, 16, 32]);

        // Combine with custom break (10) and pattern break (20)
        doc.metadata.custom_layout.breaks.insert(10);
        doc.bump_layout_version();
        assert_eq!(engine.line_starts_with_patterns(&doc, false, false, &collapsed, &[20], 3), vec![0, 10, 20, 36]);
        doc.metadata.custom_layout.clear_all();
        doc.bump_layout_version();

        // When inline Structure View is active with a completed ParseResult, pattern breaks are suppressed
        let field = ParsedField {
            id: "hdr".into(),
            field_type: "u8".into(),
            offset: 0,
            size: 8,
            value: FieldValue::U64(0),
            color: RgbaColor::default(),
            description: None,
            children: Vec::new(),
            enum_label: None,
            is_instance: false,
        };
        let parse_res = ParseResult::new("test".into(), vec![field], 8, Vec::new()).with_structure_line_map(48);
        doc.metadata.parse_result = Some(Arc::new(parse_res));

        // Structure view ON: pattern break at 20 is suppressed; only structure break at 8 applies
        assert_eq!(engine.line_starts_with_patterns(&doc, true, false, &collapsed, &[20], 4), vec![0, 8, 24, 40]);
        // Structure view OFF: pattern break at 20 automatically takes effect again
        assert_eq!(engine.line_starts_with_patterns(&doc, false, false, &collapsed, &[20], 4), vec![0, 16, 20, 36]);

        // Combine with folded bookmark [16..32) and address map gap at 32
        doc.metadata.parse_result = None;
        doc.metadata.bookmarks.add(BookmarkItem::new(16, 16, BookmarkColor::Red, "Folded"), 48);
        doc.metadata.bookmarks.hide_color(BookmarkColor::Red);
        doc.address_map = AddressMap::from_segments(vec![
            MemorySegment {
                buffer_offset: 0,
                address: 0x1000,
                length: 32,
            },
            MemorySegment {
                buffer_offset: 32,
                address: 0x2000,
                length: 16,
            },
        ]);
        doc.bump_layout_version();

        // Pattern break at 6 splits [0..16) -> [0..6), [6..16); [16..32) is folded; gap line at 32; pattern break at 40 splits [32..48)
        assert_eq!(
            engine.line_starts_with_patterns(&doc, false, false, &collapsed, &[6, 20, 40], 5),
            vec![0, 6, 16, 32, 32, 40]
        );
    }
}
