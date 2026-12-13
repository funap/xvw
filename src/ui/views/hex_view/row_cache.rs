use crate::core::bookmark::BookmarkItem;
use crate::core::document::Document;
use crate::core::editor::{Editor, LineMap};
use crate::core::encoding::Encoding;
use crate::core::pattern::{CompiledPatternRule, PatternCollection, compile_active_rules, scan_viewport_highlights};
use crate::core::radix::{ByteGroupSize, DisplayRadix, HexCase};
use crate::ui::color::BookmarkColorExt;
use crate::ui::views::hex_view::paint::{HIGHLIGHT_PRIORITY_BOOKMARK, HIGHLIGHT_PRIORITY_OVERLAY, HighlightStyle};
use crate::ui::views::hex_view::types::HexTextSource;
use gpui_kit::*;
use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;

/// Cached ASCII cell layout data for one character slot in a row.
#[derive(Clone, Copy, Debug)]
pub struct CachedAsciiCell {
    pub cell_idx: usize,
    pub byte: u8,
    pub is_printable: bool,
}

/// Precomputed glyph placement data for centered Hex cells.
#[derive(Clone, Copy, Debug)]
pub struct CachedHexGlyph {
    pub font_id: gpui::FontId,
    pub glyph_id: gpui::GlyphId,
    pub text_index: usize,
    pub group_idx: usize,
    pub x_offset: Pixels,
    pub glyph_width: f32,
    pub is_emoji: bool,
}

/// Precomputed glyph list and metrics for one Hex row.
#[derive(Clone, Debug)]
pub struct CachedHexGlyphs {
    pub cell_width: Pixels,
    pub font_size: Pixels,
    pub ascent: Pixels,
    pub descent: Pixels,
    pub glyphs: Vec<CachedHexGlyph>,
}

/// Precomputed glyph placement data for centered ASCII cells.
#[derive(Clone, Copy, Debug)]
pub struct CachedAsciiGlyph {
    pub font_id: gpui::FontId,
    pub glyph_id: gpui::GlyphId,
    pub x_offset: Pixels,
    pub cell_index: usize,
    pub is_emoji: bool,
}

/// Precomputed glyph list and metrics for one ASCII row.
#[derive(Clone, Debug)]
pub struct CachedAsciiGlyphs {
    pub font_size: Pixels,
    pub ascent: Pixels,
    pub descent: Pixels,
    pub glyphs: Vec<CachedAsciiGlyph>,
}

/// Cached description column layout and shaped text for one row.
#[derive(Clone, Debug)]
pub struct CachedRowDesc {
    pub full_text: SharedString,
    pub indent_level: usize,
    pub indent_px: f32,
    pub chevron_icon_path: Option<SharedString>,
    pub text_offset_px: f32,
    pub desc_text_width: f32,
    pub shaped_base_desc: Option<ShapedLine>,
    /// `(offset, size, start_x_px, width_px)` of each rendered leaf field in `shaped_base_desc`.
    pub leaf_field_spans: Vec<(usize, usize, f32, f32)>,
}

/// Cached structure indexing flags for one row.
#[derive(Clone, Copy, Debug)]
pub struct CachedRowStructureFields {
    pub is_structure_header_row: bool,
    pub is_collapsed_struct_row: bool,
}

/// Complete cached layout and shaped text for a single painted row.
#[derive(Clone, Debug)]
pub struct CachedRow {
    pub offset: usize,
    pub next_offset: usize,
    pub physical_address: usize,
    pub shaped_addr: Option<ShapedLine>,
    pub hex_source: HexTextSource,
    pub hex_glyphs: Option<CachedHexGlyphs>,
    pub ascii_cells: Vec<CachedAsciiCell>,
    pub ascii_glyphs: Option<CachedAsciiGlyphs>,
    pub structure_fields: Option<CachedRowStructureFields>,
    pub desc: Option<CachedRowDesc>,
}

/// Small lookup cache for WCAG contrast adjustments to avoid repeating `powf` luminance loops across cells.
#[derive(Default)]
pub struct HighlightContrastCache {
    last: Option<([u32; 4], [u32; 4], Hsla)>,
    entries: Vec<([u32; 4], [u32; 4], Hsla)>,
}

impl HighlightContrastCache {
    const MAX_ENTRIES: usize = 64;

    #[inline]
    fn hsla_key(c: Hsla) -> [u32; 4] {
        [c.h.to_bits(), c.s.to_bits(), c.l.to_bits(), c.a.to_bits()]
    }

    #[inline]
    pub fn get_or_compute(&mut self, fg: Hsla, bg: Hsla, compute: impl FnOnce(Hsla, Hsla) -> Hsla) -> Hsla {
        let fg_key = Self::hsla_key(fg);
        let bg_key = Self::hsla_key(bg);
        if let Some((last_fg, last_bg, last_color)) = self.last
            && last_fg == fg_key
            && last_bg == bg_key
        {
            return last_color;
        }
        for &(entry_fg, entry_bg, entry_color) in &self.entries {
            if entry_fg == fg_key && entry_bg == bg_key {
                self.last = Some((entry_fg, entry_bg, entry_color));
                return entry_color;
            }
        }
        let adjusted = compute(fg, bg);
        if self.entries.len() >= Self::MAX_ENTRIES {
            self.entries.remove(0);
        }
        self.entries.push((fg_key, bg_key, adjusted));
        self.last = Some((fg_key, bg_key, adjusted));
        adjusted
    }
}

struct CachedRowEntry {
    row: CachedRow,
    last_used: Cell<u64>,
}

/// Returns the trimmed first non-empty line of a bookmark comment, if any.
#[inline]
pub fn clean_comment_first_line(comment: &str) -> Option<&str> {
    let trimmed = comment.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains('\n') || trimmed.contains('\r') {
        trimmed.split(['\n', '\r']).map(str::trim).find(|line| !line.is_empty())
    } else {
        Some(trimmed)
    }
}

/// Pre-filtered visible bookmark comment associated with its display row index.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowCommentRef<'a> {
    pub row_idx: usize,
    pub badge_color: Hsla,
    pub clean_text: &'a str,
}

/// Collects and row-buckets visible bookmark comments for `[top_row, end_row)` once per frame.
pub fn collect_visible_comment_refs<'a>(
    bookmark_items: &'a [BookmarkItem],
    line_starts: &LineMap,
    total_size: usize,
    top_row: usize,
    end_row: usize,
    vp_start: usize,
    vp_end: usize,
) -> Vec<RowCommentRef<'a>> {
    if bookmark_items.is_empty() || end_row <= top_row {
        return Vec::new();
    }

    let end_bm = bookmark_items.partition_point(|h| h.offset <= vp_end);
    let mut visible = Vec::new();

    for h in &bookmark_items[..end_bm] {
        let Some(clean_text) = clean_comment_first_line(&h.comment) else {
            continue;
        };
        let h_end_offset = h.offset.saturating_add(h.size);
        let h_last_byte = h_end_offset.saturating_sub(1).max(h.offset);
        if h_last_byte < vp_start {
            continue;
        }
        let h_start_row = Editor::find_line_index(h.offset, line_starts);
        if h_start_row >= end_row {
            continue;
        }
        let display_row = h_start_row.max(top_row);
        let h_end_row = Editor::find_line_index(h_last_byte, line_starts);
        if display_row > h_end_row {
            continue;
        }
        if let Some((row_offset, row_next_offset)) = super::paint::row_byte_range(line_starts, display_row, total_size)
            && h.offset <= row_next_offset
            && h_last_byte >= row_offset
        {
            visible.push(RowCommentRef {
                row_idx: display_row,
                badge_color: h.color.to_badge_hsla(),
                clean_text,
            });
        }
    }

    visible.sort_by_key(|item| item.row_idx);
    visible
}

/// Caches shaped single-line bookmark comments keyed by text and foreground color bits.
#[inline]
fn hsla_key(color: Hsla) -> [u32; 4] {
    [color.h.to_bits(), color.s.to_bits(), color.l.to_bits(), color.a.to_bits()]
}

struct ShapedLabelVariant {
    size_key: u32,
    color_key: [u32; 4],
    shaped: ShapedLine,
    width: f32,
}

/// Bounded cache of shaped single-line labels keyed by clean text, font size, and color.
#[derive(Default)]
pub struct CommentShapeCache {
    entries: HashMap<String, Vec<ShapedLabelVariant>>,
}

impl CommentShapeCache {
    const MAX_UNIQUE_TEXTS: usize = 256;

    #[inline]
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    #[inline]
    pub fn get(&self, text: &str, color: Hsla, font_size: Pixels) -> Option<(&ShapedLine, f32)> {
        let size_key = f32::from(font_size).to_bits();
        let key = hsla_key(color);
        let variants = self.entries.get(text)?;
        variants
            .iter()
            .find(|variant| variant.size_key == size_key && variant.color_key == key)
            .map(|variant| (&variant.shaped, variant.width))
    }

    pub fn get_or_shape(&mut self, text: &str, color: Hsla, font: &Font, font_size: Pixels, window: &mut Window) -> (&ShapedLine, f32) {
        let _ = self.ensure_shaped_width(text, color, font, font_size, window);
        self.get(text, color, font_size).expect("shaped entry just inserted")
    }

    pub fn ensure_shaped_width(&mut self, text: &str, color: Hsla, font: &Font, font_size: Pixels, window: &mut Window) -> f32 {
        let size_key = f32::from(font_size).to_bits();
        let key = hsla_key(color);
        if let Some(variants) = self.entries.get(text)
            && let Some(variant) = variants.iter().find(|variant| variant.size_key == size_key && variant.color_key == key)
        {
            return variant.width;
        }

        if self.entries.len() >= Self::MAX_UNIQUE_TEXTS && !self.entries.contains_key(text) {
            self.entries.clear();
        }

        let shared = SharedString::from(text.to_string());
        let run = TextRun {
            len: shared.len(),
            font: font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = window.text_system().shape_line(shared, font_size, &[run], None);
        let width = f32::from(shaped.width);
        let variant = ShapedLabelVariant {
            size_key,
            color_key: key,
            shaped,
            width,
        };

        if let Some(variants) = self.entries.get_mut(text) {
            variants.push(variant);
        } else {
            self.entries.insert(text.to_string(), vec![variant]);
        }
        width
    }
}

/// Single-entry cache for the active cursor row's formatted address line.
#[derive(Default)]
pub struct CursorAddrShapeCache {
    entry: Option<(usize, [u32; 4], ShapedLine)>,
}

impl CursorAddrShapeCache {
    #[inline]
    pub fn clear(&mut self) {
        self.entry = None;
    }

    pub fn get_or_shape(
        &mut self,
        physical_address: usize,
        color: Hsla,
        font: &Font,
        font_size: Pixels,
        format_addr: impl FnOnce(usize) -> SharedString,
        window: &mut Window,
    ) -> &ShapedLine {
        let key = hsla_key(color);
        let hit = self.entry.as_ref().is_some_and(|(addr, c_key, _)| *addr == physical_address && *c_key == key);
        if !hit {
            let addr_str = format_addr(physical_address);
            let run = TextRun {
                len: addr_str.len(),
                font: font.clone(),
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window.text_system().shape_line(addr_str, font_size, &[run], None);
            self.entry = Some((physical_address, key, shaped));
        }
        &self.entry.as_ref().expect("cursor address shape populated").2
    }
}

/// Disjoint mutable caches exposed to `paint_hex_row` alongside a cached row reference.
pub struct RowPaintCaches<'a> {
    pub contrast: &'a mut HighlightContrastCache,
    pub comment_shapes: &'a mut CommentShapeCache,
    pub cursor_addr: &'a mut CursorAddrShapeCache,
}

/// Validation key determining whether cached row shaping and structure metadata remain valid.
#[derive(Clone, Copy, Debug)]
pub struct RowRenderCacheKey<'a> {
    pub generation: usize,
    pub layout_version: usize,
    pub pattern_layout_version: u64,
    pub bytes_per_row: usize,
    pub structure_layout_version: u64,
    pub is_parsing_structure: bool,
    pub show_offset: bool,
    pub show_ascii: bool,
    pub parse_result_ptr: usize,
    pub font_size: Pixels,
    pub font_family: &'a SharedString,
    pub radix: DisplayRadix,
    pub group_size: ByteGroupSize,
    pub is_big_endian: bool,
    pub hex_case: HexCase,
    pub encoding: Encoding,
    pub theme_bg: Hsla,
    pub theme_fg: Hsla,
}

/// Frame-to-frame row render cache for HexView to minimize text shaping and layout allocations.
#[derive(Default)]
pub struct RowRenderCache {
    generation: usize,
    layout_version: usize,
    pattern_layout_version: u64,
    bytes_per_row: usize,
    structure_layout_version: u64,
    is_parsing_structure: bool,
    show_offset: bool,
    show_ascii: bool,
    parse_result_ptr: usize,
    font_size: Pixels,
    font_family: SharedString,
    radix: DisplayRadix,
    group_size: ByteGroupSize,
    is_big_endian: bool,
    hex_case: HexCase,
    encoding: Encoding,
    theme_bg: Hsla,
    theme_fg: Hsla,
    rows: HashMap<usize, CachedRowEntry>,
    access_tick: Cell<u64>,
    contrast_cache: HighlightContrastCache,
    comment_shapes: CommentShapeCache,
    special_shapes: CommentShapeCache,
    cursor_addr_cache: CursorAddrShapeCache,
}

impl RowRenderCache {
    const MAX_CACHED_ROWS: usize = 512;
    const EVICT_TO_ROWS: usize = 384;

    #[inline]
    fn next_tick(&self) -> u64 {
        let next = self.access_tick.get().wrapping_add(1);
        self.access_tick.set(next);
        next
    }

    fn evict_stale_rows(&mut self) {
        if self.rows.len() < Self::MAX_CACHED_ROWS {
            return;
        }
        let evict_count = self.rows.len().saturating_sub(Self::EVICT_TO_ROWS);
        if evict_count == 0 {
            return;
        }
        let mut ticks: Vec<u64> = self.rows.values().map(|entry| entry.last_used.get()).collect();
        let (_, nth, _) = ticks.select_nth_unstable(evict_count - 1);
        let cutoff = *nth;
        self.rows.retain(|_, entry| entry.last_used.get() > cutoff);
    }

    /// Validates the cache against current document, structure, visibility, font, and theme properties.
    /// Clears cached rows if any configuration has changed.
    pub fn validate(&mut self, key: RowRenderCacheKey<'_>) {
        if self.font_size != key.font_size || &self.font_family != key.font_family {
            self.comment_shapes.clear();
            self.special_shapes.clear();
            self.cursor_addr_cache.clear();
        }
        if self.hex_case != key.hex_case {
            self.cursor_addr_cache.clear();
        }
        if self.generation != key.generation
            || self.layout_version != key.layout_version
            || self.pattern_layout_version != key.pattern_layout_version
            || self.bytes_per_row != key.bytes_per_row
            || self.structure_layout_version != key.structure_layout_version
            || self.is_parsing_structure != key.is_parsing_structure
            || self.show_offset != key.show_offset
            || self.show_ascii != key.show_ascii
            || self.parse_result_ptr != key.parse_result_ptr
            || self.font_size != key.font_size
            || &self.font_family != key.font_family
            || self.radix != key.radix
            || self.group_size != key.group_size
            || self.is_big_endian != key.is_big_endian
            || self.hex_case != key.hex_case
            || self.encoding != key.encoding
            || self.theme_bg != key.theme_bg
            || self.theme_fg != key.theme_fg
        {
            self.generation = key.generation;
            self.layout_version = key.layout_version;
            self.pattern_layout_version = key.pattern_layout_version;
            self.bytes_per_row = key.bytes_per_row;
            self.structure_layout_version = key.structure_layout_version;
            self.is_parsing_structure = key.is_parsing_structure;
            self.show_offset = key.show_offset;
            self.show_ascii = key.show_ascii;
            self.parse_result_ptr = key.parse_result_ptr;
            self.font_size = key.font_size;
            self.font_family = key.font_family.clone();
            self.radix = key.radix;
            self.group_size = key.group_size;
            self.is_big_endian = key.is_big_endian;
            self.hex_case = key.hex_case;
            self.encoding = key.encoding;
            self.theme_bg = key.theme_bg;
            self.theme_fg = key.theme_fg;
            self.rows.clear();
        }
    }

    #[inline]
    pub fn get(&self, row_idx: usize) -> Option<&CachedRow> {
        let entry = self.rows.get(&row_idx)?;
        entry.last_used.set(self.next_tick());
        Some(&entry.row)
    }

    /// Returns the cached row for `row_idx` only when it matches the requested byte range `[offset, next_offset)`.
    #[inline]
    pub fn get_for_range(&self, row_idx: usize, offset: usize, next_offset: usize) -> Option<&CachedRow> {
        let entry = self.rows.get(&row_idx)?;
        if entry.row.offset != offset || entry.row.next_offset != next_offset {
            return None;
        }
        entry.last_used.set(self.next_tick());
        Some(&entry.row)
    }

    #[inline]
    pub fn get_or_shape_special(&mut self, text: &str, color: Hsla, font: &Font, font_size: Pixels, window: &mut Window) -> (&ShapedLine, f32) {
        self.special_shapes.get_or_shape(text, color, font, font_size, window)
    }

    #[inline]
    pub fn row_and_caches_mut(&mut self, row_idx: usize) -> Option<(&CachedRow, RowPaintCaches<'_>)> {
        let tick = self.next_tick();
        let caches = RowPaintCaches {
            contrast: &mut self.contrast_cache,
            comment_shapes: &mut self.comment_shapes,
            cursor_addr: &mut self.cursor_addr_cache,
        };
        self.rows.get(&row_idx).map(|entry| {
            entry.last_used.set(tick);
            (&entry.row, caches)
        })
    }

    #[inline]
    pub fn insert(&mut self, row_idx: usize, row: CachedRow) {
        if !self.rows.contains_key(&row_idx) {
            self.evict_stale_rows();
        }
        let tick = self.next_tick();
        self.rows.insert(
            row_idx,
            CachedRowEntry {
                row,
                last_used: Cell::new(tick),
            },
        );
    }

    #[allow(dead_code)]
    #[inline]
    pub fn clear(&mut self) {
        self.rows.clear();
    }
}

/// Merges sorted pattern highlights, bookmark highlights, and overlay highlights (search/diff)
/// into a single range-sorted stream carrying explicit layer priority (`Overlay > Bookmark > Pattern`).
fn merge_sorted_highlights(
    bookmark_items: &[BookmarkItem],
    highlights: &[(Range<usize>, Hsla)],
    pattern_highlights: &[(Range<usize>, HighlightStyle)],
    out: &mut Vec<(Range<usize>, HighlightStyle)>,
) {
    out.reserve(bookmark_items.len() + highlights.len() + pattern_highlights.len());
    for (pr, ps) in pattern_highlights {
        out.push((pr.clone(), *ps));
    }
    for b in bookmark_items {
        out.push((b.range(), HighlightStyle::bg(b.rgba_color().into(), HIGHLIGHT_PRIORITY_BOOKMARK)));
    }
    for (hr, hc) in highlights {
        out.push((hr.clone(), HighlightStyle::bg(*hc, HIGHLIGHT_PRIORITY_OVERLAY)));
    }
    // Sort by (start, end, priority) so higher-priority styles appear after equal ranges.
    out.sort_by_key(|(r, s)| (r.start, r.end, s.priority));
}

/// Caches merged highlight ranges and maintains block-level max-end bounds for fast viewport queries.
#[derive(Default)]
pub struct EffectiveHighlightsCache {
    initialized: bool,
    bookmark_version: u64,
    highlights_version: u64,
    pattern_highlights_version: u64,
    items: Vec<(Range<usize>, HighlightStyle)>,
    block_max_end: Vec<usize>,
    viewport_scratch: Vec<(Range<usize>, HighlightStyle)>,
    sweep_active_scratch: Vec<(Range<usize>, HighlightStyle)>,
}

impl EffectiveHighlightsCache {
    const BLOCK_SIZE: usize = 64;

    pub fn ensure_updated(
        &mut self,
        bookmark_version: u64,
        bookmark_items: &[BookmarkItem],
        highlights_version: u64,
        highlights: &[(Range<usize>, Hsla)],
        pattern_highlights_version: u64,
        pattern_highlights: &[(Range<usize>, HighlightStyle)],
    ) {
        if self.initialized
            && self.bookmark_version == bookmark_version
            && self.highlights_version == highlights_version
            && self.pattern_highlights_version == pattern_highlights_version
        {
            return;
        }
        self.initialized = true;
        self.bookmark_version = bookmark_version;
        self.highlights_version = highlights_version;
        self.pattern_highlights_version = pattern_highlights_version;
        self.items.clear();
        self.block_max_end.clear();

        merge_sorted_highlights(bookmark_items, highlights, pattern_highlights, &mut self.items);
        for chunk in self.items.chunks(Self::BLOCK_SIZE) {
            let max_end = chunk.iter().map(|(r, _)| r.end).max().unwrap_or(0);
            self.block_max_end.push(max_end);
        }
    }

    fn collect_viewport_into(
        items: &[(Range<usize>, HighlightStyle)],
        block_max_end: &[usize],
        vp_start: usize,
        vp_end: usize,
        out: &mut Vec<(Range<usize>, HighlightStyle)>,
    ) {
        out.clear();
        if items.is_empty() || vp_end <= vp_start {
            return;
        }
        let end_idx = items.partition_point(|(r, _)| r.start < vp_end);
        if end_idx == 0 {
            return;
        }
        let block_count = end_idx.div_ceil(Self::BLOCK_SIZE);
        for (block_idx, &block_max) in block_max_end[..block_count].iter().enumerate() {
            if block_max <= vp_start {
                continue;
            }
            let start = block_idx * Self::BLOCK_SIZE;
            let end = (start + Self::BLOCK_SIZE).min(end_idx);
            for (range, style) in &items[start..end] {
                if range.end > vp_start {
                    out.push((range.clone(), *style));
                }
            }
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn collect_viewport(&self, vp_start: usize, vp_end: usize, out: &mut Vec<(Range<usize>, HighlightStyle)>) {
        Self::collect_viewport_into(&self.items, &self.block_max_end, vp_start, vp_end, out);
    }

    /// Reuses internal viewport and sweep scratch buffers to produce a zero-allocation `HighlightSweep`.
    pub fn viewport_sweep(&mut self, vp_start: usize, vp_end: usize) -> HighlightSweep<'_> {
        Self::collect_viewport_into(&self.items, &self.block_max_end, vp_start, vp_end, &mut self.viewport_scratch);
        self.sweep_active_scratch.clear();
        HighlightSweep {
            viewport: &self.viewport_scratch,
            cursor: 0,
            active: &mut self.sweep_active_scratch,
        }
    }
}

/// Incremental sweep cursor yielding the active highlights for consecutive rows within a viewport.
pub struct HighlightSweep<'a> {
    viewport: &'a [(Range<usize>, HighlightStyle)],
    cursor: usize,
    active: &'a mut Vec<(Range<usize>, HighlightStyle)>,
}

impl<'a> HighlightSweep<'a> {
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn new(viewport: &'a [(Range<usize>, HighlightStyle)], active: &'a mut Vec<(Range<usize>, HighlightStyle)>) -> Self {
        active.clear();
        Self { viewport, cursor: 0, active }
    }

    #[inline]
    pub fn advance_to(&mut self, offset: usize, next_offset: usize) -> &[(Range<usize>, HighlightStyle)] {
        self.active.retain(|(r, _)| r.end > offset);
        while let Some((r, s)) = self.viewport.get(self.cursor) {
            if r.start >= next_offset {
                break;
            }
            if r.end > offset {
                self.active.push((r.clone(), *s));
            }
            self.cursor += 1;
        }
        self.active
    }
}

const MAX_CONTIGUOUS_PATTERN_SCAN_BYTES: usize = 64 * 1024;

/// Collects non-folded visible byte ranges within `[top_row, end_row)` for pattern highlight scanning.
///
/// In the common case (no folded bookmarks/collapsed structs or a viewport smaller than 64 KiB),
/// returns the single contiguous span `[vp_start, vp_end)`. When large folded regions appear in the
/// viewport, skips folded rows so scanning remains O(actually visible bytes).
#[allow(clippy::too_many_arguments)]
pub fn collect_visible_pattern_scan_ranges(
    doc: &Document,
    line_starts: &LineMap,
    top_row: usize,
    end_row: usize,
    total_size: usize,
    vp_start: usize,
    vp_end: usize,
    has_folded_bookmarks: bool,
    has_collapsed_structs: bool,
) -> Vec<Range<usize>> {
    if vp_start >= vp_end || total_size == 0 {
        return Vec::new();
    }
    if (!has_folded_bookmarks && !has_collapsed_structs) || vp_end.saturating_sub(vp_start) <= MAX_CONTIGUOUS_PATTERN_SCAN_BYTES {
        return std::iter::once(vp_start..vp_end).collect();
    }

    let max_unfolded_row_bytes = line_starts.bytes_per_row().max(256);
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for row_idx in top_row..end_row {
        let Some(offset) = line_starts.get(row_idx) else {
            break;
        };
        let next_offset = if row_idx + 1 < line_starts.len() {
            line_starts.get(row_idx + 1).unwrap_or(total_size)
        } else {
            total_size
        };
        if next_offset <= offset {
            continue;
        }
        if has_folded_bookmarks && doc.fold_bookmark_summary_at(offset).is_some() {
            continue;
        }
        if has_collapsed_structs && next_offset.saturating_sub(offset) > max_unfolded_row_bytes {
            continue;
        }
        if let Some(last) = ranges.last_mut()
            && last.end == offset
        {
            last.end = next_offset;
        } else {
            ranges.push(offset..next_offset);
        }
    }
    ranges
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PatternViewportCacheKey {
    pattern_revision: u64,
    doc_generation: usize,
    layout_version: usize,
    pattern_layout_version: u64,
    structure_layout_version: u64,
    doc_len: usize,
    encoding: Encoding,
    vp_start: usize,
    vp_end: usize,
}

/// Caches compiled pattern rules and viewport-scoped pattern highlight spans directly for `HexView`.
///
/// Evaluated during paint against the exact visible byte range `[vp_start, vp_end)` so scrolling,
/// resizing, layout changes, and pattern edits always render up-to-date highlights on the same frame
/// while idle frames hit the cache in O(1) with zero allocations.
#[derive(Default)]
pub struct ViewportPatternHighlightsCache {
    compiled_revision: Option<u64>,
    compiled_encoding: Encoding,
    compiled_rules: Vec<CompiledPatternRule>,
    last_key: Option<PatternViewportCacheKey>,
    spans: Vec<(Range<usize>, HighlightStyle)>,
    version: u64,
}

impl ViewportPatternHighlightsCache {
    #[allow(clippy::too_many_arguments)]
    pub fn ensure_updated<FRanges, FSegs>(
        &mut self,
        collection: Option<&PatternCollection>,
        pattern_revision: u64,
        doc_generation: usize,
        layout_version: usize,
        pattern_layout_version: u64,
        structure_layout_version: u64,
        data: &[u8],
        encoding: Encoding,
        vp_start: usize,
        vp_end: usize,
        scan_ranges_fn: FRanges,
        segments_fn: FSegs,
    ) -> (u64, &[(Range<usize>, HighlightStyle)])
    where
        FRanges: FnOnce() -> Vec<Range<usize>>,
        FSegs: FnOnce() -> Vec<Range<usize>>,
    {
        let Some(collection) = collection else {
            return self.clear_if_needed();
        };
        if !collection.has_active_visual_rules() || vp_start >= vp_end || data.is_empty() {
            return self.clear_if_needed();
        }

        let key = PatternViewportCacheKey {
            pattern_revision,
            doc_generation,
            layout_version,
            pattern_layout_version,
            structure_layout_version,
            doc_len: data.len(),
            encoding,
            vp_start,
            vp_end,
        };
        if self.last_key == Some(key) {
            return (self.version, &self.spans);
        }

        if self.compiled_revision != Some(pattern_revision) || self.compiled_encoding != encoding {
            self.compiled_revision = Some(pattern_revision);
            self.compiled_encoding = encoding;
            self.compiled_rules = compile_active_rules(collection, encoding);
        }

        let next_spans: Vec<(Range<usize>, HighlightStyle)> = if self.compiled_rules.is_empty() {
            Vec::new()
        } else {
            let scan_ranges = scan_ranges_fn();
            let segments = segments_fn();
            let mut scanned = Vec::new();
            for range in scan_ranges {
                for span in scan_viewport_highlights(data, &self.compiled_rules, &segments, range) {
                    let bg = span.bg_color.resolve_bg().map(Hsla::from);
                    let fg = span.fg_color.resolve_fg().map(Hsla::from);
                    scanned.push((span.range, HighlightStyle::pattern(bg, fg)));
                }
            }
            scanned.sort_by_key(|(r, _)| (r.start, r.end));
            scanned
        };

        self.last_key = Some(key);
        if self.spans != next_spans {
            self.spans = next_spans;
            self.version = self.version.wrapping_add(1);
        }
        (self.version, &self.spans)
    }

    fn clear_if_needed(&mut self) -> (u64, &[(Range<usize>, HighlightStyle)]) {
        self.last_key = None;
        if !self.spans.is_empty() {
            self.spans.clear();
            self.version = self.version.wrapping_add(1);
        }
        (self.version, &self.spans)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CachedRow, EffectiveHighlightsCache, HighlightContrastCache, HighlightSweep, RowCommentRef, RowRenderCache, clean_comment_first_line,
        collect_visible_comment_refs,
    };
    use crate::core::bookmark::{BookmarkColor, BookmarkItem};
    use crate::core::editor::LineMap;
    use crate::ui::color::BookmarkColorExt;
    use crate::ui::views::hex_view::types::HexTextSource;
    use gpui_kit::{Hsla, SharedString, hsla};

    fn sample_cached_row(addr: usize) -> CachedRow {
        CachedRow {
            offset: addr,
            next_offset: addr + 16,
            physical_address: addr,
            shaped_addr: None,
            hex_source: HexTextSource {
                text: SharedString::default(),
                groups: Vec::new(),
            },
            hex_glyphs: None,
            ascii_cells: Vec::new(),
            ascii_glyphs: None,
            structure_fields: None,
            desc: None,
        }
    }

    #[test]
    fn row_render_cache_evicts_oldest_entries_preserving_hot_rows() {
        let mut cache = RowRenderCache::default();
        for idx in 0..RowRenderCache::MAX_CACHED_ROWS {
            cache.insert(idx, sample_cached_row(idx * 16));
        }
        assert_eq!(cache.rows.len(), RowRenderCache::MAX_CACHED_ROWS);

        // Mark row 0 as recently accessed right before adding new rows.
        assert_eq!(cache.get(0).map(|r| r.physical_address), Some(0));

        for idx in RowRenderCache::MAX_CACHED_ROWS..560 {
            cache.insert(idx, sample_cached_row(idx * 16));
        }

        assert!(cache.rows.len() < RowRenderCache::MAX_CACHED_ROWS);
        assert!(cache.get(0).is_some(), "recently accessed row should survive eviction");
        assert!(cache.get(559).is_some(), "newly inserted row should remain cached");
        assert!(cache.get(1).is_none(), "oldest cold row should be evicted");
    }

    #[test]
    fn effective_highlights_cache_and_sweep_match_brute_force() {
        use crate::ui::views::hex_view::paint::{HIGHLIGHT_PRIORITY_BOOKMARK, HIGHLIGHT_PRIORITY_OVERLAY, HighlightStyle, highlight_style_for_range};

        let mut bookmarks: Vec<BookmarkItem> = (0..200).map(|i| BookmarkItem::new(i * 32 + 4, 4, BookmarkColor::Orange, "")).collect();
        // Prepend a giant spanning bookmark across the entire range (tests block max-end skip correctness)
        bookmarks.insert(0, BookmarkItem::new(0, 20_000, BookmarkColor::Blue, ""));
        let search_hl: Vec<(std::ops::Range<usize>, Hsla)> = vec![(0..4, hsla(0.2, 0.5, 0.5, 1.0)), (4_000..4_008, hsla(0.5, 0.5, 0.5, 1.0))];
        let pattern_hl: Vec<(std::ops::Range<usize>, HighlightStyle)> = vec![
            (
                3_970..3_974,
                HighlightStyle::pattern(Some(hsla(0.8, 0.6, 0.5, 0.4)), Some(hsla(0.0, 0.0, 1.0, 1.0))),
            ),
            (4_000..4_004, HighlightStyle::pattern(Some(hsla(0.1, 0.6, 0.5, 0.4)), None)),
        ];

        let mut cache = EffectiveHighlightsCache::default();
        cache.ensure_updated(1, &bookmarks, 1, &search_hl, 1, &pattern_hl);

        let vp_start = 3_968;
        let vp_end = 4_064;
        let mut viewport = Vec::new();
        cache.collect_viewport(vp_start, vp_end, &mut viewport);

        // Verify viewport results match brute-force intersection against cache.items
        let expected_vp: Vec<_> = cache.items.iter().filter(|(r, _)| r.start < vp_end && r.end > vp_start).cloned().collect();
        assert_eq!(viewport, expected_vp);

        // Sweep across monotonic rows including zero-byte structure header rows [4000, 4000) and trailing EOF [4064, 4064)
        let rows = [(3_968, 3_984), (3_984, 4_000), (4_000, 4_000), (4_000, 4_016), (4_016, 4_032), (4_064, 4_064)];
        let mut sweep_scratch = Vec::new();
        let mut sweep = HighlightSweep::new(&viewport, &mut sweep_scratch);
        for &(offset, next_offset) in &rows {
            let active = sweep.advance_to(offset, next_offset);
            let expected_row: Vec<_> = cache.items.iter().filter(|(r, _)| r.start < next_offset && r.end > offset).cloned().collect();
            assert_eq!(active, expected_row.as_slice(), "mismatch on row {offset}..{next_offset}");
        }

        // Verify reusable `viewport_sweep` matches the explicit collect/sweep path
        let expected_per_row: Vec<Vec<_>> = rows
            .iter()
            .map(|&(offset, next_offset)| cache.items.iter().filter(|(r, _)| r.start < next_offset && r.end > offset).cloned().collect())
            .collect();
        let mut pooled_sweep = cache.viewport_sweep(vp_start, vp_end);
        for (&(offset, next_offset), expected_row) in rows.iter().zip(&expected_per_row) {
            let active = pooled_sweep.advance_to(offset, next_offset);
            assert_eq!(active, expected_row.as_slice(), "pooled sweep mismatch on row {offset}..{next_offset}");
        }

        // Calling again with same versions must preserve cached items without rebuilding
        let ptr_before = cache.items.as_ptr();
        cache.ensure_updated(1, &[], 1, &[], 1, &[]);
        assert_eq!(cache.items.as_ptr(), ptr_before);

        // Priority test: Overlay (Search) > Bookmark > Pattern regardless of range lengths
        let tied_bookmark = BookmarkItem::new(16, 8, BookmarkColor::Blue, "");
        let tied_search_color = hsla(0.5, 0.8, 0.5, 1.0);
        let pattern_style = HighlightStyle::pattern(Some(hsla(0.9, 0.8, 0.5, 0.4)), Some(hsla(0.0, 0.0, 1.0, 1.0)));
        let mut tied_cache = EffectiveHighlightsCache::default();
        tied_cache.ensure_updated(
            2,
            std::slice::from_ref(&tied_bookmark),
            2,
            &[(18..22, tied_search_color)],
            2,
            &[(16..18, pattern_style), (18..20, pattern_style), (24..26, pattern_style)],
        );

        // At 16..17: Bookmark (len 8, priority 1) beats shorter Pattern (len 2, priority 0)
        assert_eq!(
            highlight_style_for_range(16, 17, &tied_cache.items),
            Some(HighlightStyle::bg(tied_bookmark.rgba_color().into(), HIGHLIGHT_PRIORITY_BOOKMARK))
        );
        // At 18..19: Overlay Search (priority 2) beats both Bookmark and Pattern
        assert_eq!(
            highlight_style_for_range(18, 19, &tied_cache.items),
            Some(HighlightStyle::bg(tied_search_color, HIGHLIGHT_PRIORITY_OVERLAY))
        );
        // At 24..25: Pattern applies cleanly where neither bookmark nor overlay covers
        assert_eq!(highlight_style_for_range(24, 25, &tied_cache.items), Some(pattern_style));
    }

    #[test]
    fn clean_comment_first_line_trims_and_skips_blank_lines() {
        assert_eq!(clean_comment_first_line(""), None);
        assert_eq!(clean_comment_first_line("   \n\t \r\n "), None);
        assert_eq!(clean_comment_first_line("  hello world  "), Some("hello world"));
        assert_eq!(clean_comment_first_line("\r\n  \n  first line \r\n second line"), Some("first line"));
    }

    #[test]
    fn collect_visible_comment_refs_buckets_and_clamps_to_top_row() {
        // 8 rows * 16 bytes = 128 bytes
        let line_starts = LineMap::Standard {
            total_size: 128,
            bytes_per_row: 16,
        };
        let bookmarks = vec![
            BookmarkItem::new(0, 8, BookmarkColor::Red, "before viewport"),
            BookmarkItem::new(16, 48, BookmarkColor::Blue, "  \n  multi row spans top  \n detail"),
            BookmarkItem::new(48, 8, BookmarkColor::Green, "visible row 3"),
            BookmarkItem::new(64, 16, BookmarkColor::Yellow, "   "),
            BookmarkItem::new(96, 8, BookmarkColor::Cyan, "after viewport"),
        ];

        // Viewport covers rows 2..5 => bytes [32, 80)
        let refs = collect_visible_comment_refs(&bookmarks, &line_starts, 128, 2, 5, 32, 80);
        assert_eq!(
            refs,
            vec![
                RowCommentRef {
                    row_idx: 2,
                    badge_color: BookmarkColor::Blue.to_badge_hsla(),
                    clean_text: "multi row spans top",
                },
                RowCommentRef {
                    row_idx: 3,
                    badge_color: BookmarkColor::Green.to_badge_hsla(),
                    clean_text: "visible row 3",
                },
            ]
        );
    }

    #[test]
    fn highlight_contrast_cache_hits_and_bounds_capacity() {
        let mut cache = HighlightContrastCache::default();
        let mut calls = 0usize;
        let fg = hsla(0.0, 0.0, 0.9, 1.0);
        let bg1 = hsla(0.1, 0.5, 0.5, 1.0);
        let bg2 = hsla(0.6, 0.5, 0.3, 1.0);

        let r1 = cache.get_or_compute(fg, bg1, |c, _| {
            calls += 1;
            hsla(c.h, c.s, 0.1, 1.0)
        });
        let r1_again = cache.get_or_compute(fg, bg1, |_, _| {
            calls += 1;
            hsla(0.0, 0.0, 0.0, 1.0)
        });
        assert_eq!(r1, r1_again);
        assert_eq!(calls, 1);

        let r2 = cache.get_or_compute(fg, bg2, |c, _| {
            calls += 1;
            hsla(c.h, c.s, 0.8, 1.0)
        });
        assert_eq!(calls, 2);

        // Switching back to bg1 hits `entries` even though `last` holds `bg2`.
        let r1_from_entries = cache.get_or_compute(fg, bg1, |_, _| {
            calls += 1;
            hsla(0.0, 0.0, 0.0, 1.0)
        });
        assert_eq!(r1_from_entries, r1);
        assert_eq!(calls, 2);
        assert_ne!(r1, r2);

        for i in 0..80 {
            let bg = hsla(i as f32 / 100.0, 0.5, 0.4, 1.0);
            let _ = cache.get_or_compute(fg, bg, |_, b| b);
        }
        assert!(cache.entries.len() <= HighlightContrastCache::MAX_ENTRIES);
    }

    #[test]
    fn viewport_pattern_highlights_cache_recalculates_on_scroll_and_hits_on_idle_frames() {
        use super::{ViewportPatternHighlightsCache, collect_visible_pattern_scan_ranges};
        use crate::core::buffer::Buffer;
        use crate::core::document::Document;
        use crate::core::encoding::Encoding;
        use crate::core::pattern::{PatternCollection, PatternColor, PatternMode, PatternPaletteColor, PatternRule};
        use crate::ui::views::hex_view::paint::{HighlightStyle, highlight_style_for_range};
        use std::path::PathBuf;

        // 512-byte buffer with `DEAD` at offsets 4, 130, and 300 (crossing a 288..304 boundary at 300..304).
        let mut bytes = vec![0x00u8; 512];
        bytes[4..6].copy_from_slice(&[0xDE, 0xAD]);
        bytes[130..132].copy_from_slice(&[0xDE, 0xAD]);
        bytes[302..306].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);

        let mut collection = PatternCollection::default();
        let mut rule = PatternRule::new("Dead", PatternMode::Hex, "DE AD");
        rule.bg_color = PatternColor::Preset(PatternPaletteColor::Red);
        collection.add_rule(None, rule);

        let expected_style = HighlightStyle::pattern(PatternColor::Preset(PatternPaletteColor::Red).resolve_bg().map(Hsla::from), None);

        let mut cache = ViewportPatternHighlightsCache::default();
        let mut effective = EffectiveHighlightsCache::default();
        let mut scan_calls = 0usize;

        let single_range = |start: usize, end: usize| std::iter::once(start..end).collect::<Vec<_>>();

        // 1. Initial viewport [0, 64): finds match at 4..6.
        let (v1, spans1) = cache.ensure_updated(
            Some(&collection),
            1,
            0,
            0,
            0,
            0,
            &bytes,
            Encoding::Ascii,
            0,
            64,
            || {
                scan_calls += 1;
                single_range(0, 64)
            },
            Vec::new,
        );
        assert_eq!(scan_calls, 1);
        assert_eq!(spans1, &[(4..6, expected_style)]);

        effective.ensure_updated(0, &[], 0, &[], v1, spans1);
        let mut sweep = effective.viewport_sweep(0, 64);
        let row0 = sweep.advance_to(0, 16);
        assert_eq!(highlight_style_for_range(4, 5, row0), Some(expected_style));

        // 2. Idle frame on same viewport [0, 64): O(1) cache hit without invoking closures.
        let (v1_idle, spans1_idle) = cache.ensure_updated(
            Some(&collection),
            1,
            0,
            0,
            0,
            0,
            &bytes,
            Encoding::Ascii,
            0,
            64,
            || {
                scan_calls += 1;
                single_range(0, 64)
            },
            Vec::new,
        );
        assert_eq!(scan_calls, 1);
        assert_eq!(v1_idle, v1);
        assert_eq!(spans1_idle, &[(4..6, expected_style)]);

        // 3. Scroll down to [128, 192): immediately recalculates for new visible range and bumps version.
        let (v2, spans2) = cache.ensure_updated(
            Some(&collection),
            1,
            0,
            0,
            0,
            0,
            &bytes,
            Encoding::Ascii,
            128,
            192,
            || {
                scan_calls += 1;
                single_range(128, 192)
            },
            Vec::new,
        );
        assert_eq!(scan_calls, 2);
        assert_ne!(v2, v1);
        assert_eq!(spans2, &[(130..132, expected_style)]);

        effective.ensure_updated(0, &[], 0, &[], v2, spans2);
        let mut sweep2 = effective.viewport_sweep(128, 192);
        let scrolled_row = sweep2.advance_to(128, 144);
        assert_eq!(highlight_style_for_range(130, 131, scrolled_row), Some(expected_style));

        // 4. Scroll into a region with no matches [64, 128): clears highlights and bumps version.
        let (v3, spans3) = cache.ensure_updated(
            Some(&collection),
            1,
            0,
            0,
            0,
            0,
            &bytes,
            Encoding::Ascii,
            64,
            128,
            || {
                scan_calls += 1;
                single_range(64, 128)
            },
            Vec::new,
        );
        assert_eq!(scan_calls, 3);
        assert_ne!(v3, v2);
        assert!(spans3.is_empty());

        // 5. Scroll to a boundary-crossing viewport [303, 320): lookaround clips 302..304 to 303..304.
        let (v4, spans4) = cache.ensure_updated(
            Some(&collection),
            1,
            0,
            0,
            0,
            0,
            &bytes,
            Encoding::Ascii,
            303,
            320,
            || {
                scan_calls += 1;
                single_range(303, 320)
            },
            Vec::new,
        );
        assert_ne!(v4, v3);
        assert_eq!(spans4, &[(303..304, expected_style)]);

        // 6. Disabling master toggle clears spans immediately.
        collection.master_enabled = false;
        let (v5, spans5) = cache.ensure_updated(
            Some(&collection),
            2,
            0,
            0,
            0,
            0,
            &bytes,
            Encoding::Ascii,
            303,
            320,
            || single_range(303, 320),
            Vec::new,
        );
        assert_ne!(v5, v4);
        assert!(spans5.is_empty());

        // 7. Folded large region (>64 KiB) is skipped by collect_visible_pattern_scan_ranges.
        let total = 128 * 1024;
        let mut doc = Document::new(PathBuf::from("folded.bin"), Buffer::new(vec![0u8; total]));
        doc.metadata
            .bookmarks
            .add(BookmarkItem::new(16, 100 * 1024, BookmarkColor::Blue, "folded"), total);
        doc.metadata.bookmarks.hide_color(BookmarkColor::Blue);
        let doc_arc = std::sync::Arc::new(std::sync::RwLock::new(doc));
        let editor = crate::core::editor::Editor::new(doc_arc.clone());
        let line_starts = editor.line_starts();
        let doc_guard = doc_arc.read().expect("doc read");
        let end_row = 4.min(line_starts.len());
        let vp_end = line_starts.get(end_row).unwrap_or(total);
        let ranges = collect_visible_pattern_scan_ranges(&doc_guard, &line_starts, 0, end_row, total, 0, vp_end, true, false);
        assert_eq!(ranges, vec![0..16, (16 + 100 * 1024)..vp_end]);
    }
}
