use crate::core::bookmark::yaml::{BookmarkFile, BookmarkYamlError, default_bookmark_color, deserialize_offset_or_hex};
use crate::core::color::RgbaColor;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static BOOKMARK_ID_COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn generate_bookmark_id() -> String {
    let id = BOOKMARK_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("bm-{}", id)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BookmarkColor {
    Red,
    Orange,
    #[default]
    Yellow,
    Green,
    Cyan,
    Blue,
    Purple,
    Pink,
    Custom {
        r: u8,
        g: u8,
        b: u8,
        a: u8,
    },
}

impl BookmarkColor {
    pub const ALL_PRESETS: &'static [BookmarkColor] = &[
        BookmarkColor::Red,
        BookmarkColor::Orange,
        BookmarkColor::Yellow,
        BookmarkColor::Green,
        BookmarkColor::Cyan,
        BookmarkColor::Blue,
        BookmarkColor::Purple,
        BookmarkColor::Pink,
    ];

    /// Returns the RGBA color for this bookmark preset.
    pub fn to_rgba(self) -> RgbaColor {
        match self {
            BookmarkColor::Red => RgbaColor::from_hsla_f32(0.0, 0.75, 0.55, 0.35),
            BookmarkColor::Orange => RgbaColor::from_hsla_f32(30.0 / 360.0, 0.85, 0.55, 0.35),
            BookmarkColor::Yellow => RgbaColor::from_hsla_f32(50.0 / 360.0, 0.85, 0.50, 0.35),
            BookmarkColor::Green => RgbaColor::from_hsla_f32(120.0 / 360.0, 0.65, 0.45, 0.35),
            BookmarkColor::Cyan => RgbaColor::from_hsla_f32(180.0 / 360.0, 0.70, 0.45, 0.35),
            BookmarkColor::Blue => RgbaColor::from_hsla_f32(215.0 / 360.0, 0.75, 0.55, 0.35),
            BookmarkColor::Purple => RgbaColor::from_hsla_f32(280.0 / 360.0, 0.70, 0.55, 0.35),
            BookmarkColor::Pink => RgbaColor::from_hsla_f32(330.0 / 360.0, 0.75, 0.55, 0.35),
            BookmarkColor::Custom { r, g, b, a } => RgbaColor::new(r, g, b, a),
        }
    }

    /// Solid / opaque RGBA color for badges, icon swatches, or UI indicator dots.
    pub fn to_badge_rgba(self) -> RgbaColor {
        match self {
            BookmarkColor::Red => RgbaColor::from_hsla_f32(0.0, 0.85, 0.60, 1.0),
            BookmarkColor::Orange => RgbaColor::from_hsla_f32(30.0 / 360.0, 0.90, 0.60, 1.0),
            BookmarkColor::Yellow => RgbaColor::from_hsla_f32(50.0 / 360.0, 0.90, 0.55, 1.0),
            BookmarkColor::Green => RgbaColor::from_hsla_f32(120.0 / 360.0, 0.75, 0.50, 1.0),
            BookmarkColor::Cyan => RgbaColor::from_hsla_f32(180.0 / 360.0, 0.80, 0.50, 1.0),
            BookmarkColor::Blue => RgbaColor::from_hsla_f32(215.0 / 360.0, 0.85, 0.60, 1.0),
            BookmarkColor::Purple => RgbaColor::from_hsla_f32(280.0 / 360.0, 0.80, 0.60, 1.0),
            BookmarkColor::Pink => RgbaColor::from_hsla_f32(330.0 / 360.0, 0.85, 0.60, 1.0),
            BookmarkColor::Custom { r, g, b, .. } => RgbaColor::rgb(r, g, b),
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            BookmarkColor::Red => "Red",
            BookmarkColor::Orange => "Orange",
            BookmarkColor::Yellow => "Yellow",
            BookmarkColor::Green => "Green",
            BookmarkColor::Cyan => "Cyan",
            BookmarkColor::Blue => "Blue",
            BookmarkColor::Purple => "Purple",
            BookmarkColor::Pink => "Pink",
            BookmarkColor::Custom { .. } => "Custom",
        }
    }

    pub fn from_rgba(rgba: RgbaColor) -> Self {
        let h_deg = rgba.hue();
        if (0.0..15.0).contains(&h_deg) || (345.0..=360.0).contains(&h_deg) {
            BookmarkColor::Red
        } else if (15.0..40.0).contains(&h_deg) {
            BookmarkColor::Orange
        } else if (40.0..80.0).contains(&h_deg) {
            BookmarkColor::Yellow
        } else if (80.0..150.0).contains(&h_deg) {
            BookmarkColor::Green
        } else if (150.0..200.0).contains(&h_deg) {
            BookmarkColor::Cyan
        } else if (200.0..250.0).contains(&h_deg) {
            BookmarkColor::Blue
        } else if (250.0..310.0).contains(&h_deg) {
            BookmarkColor::Purple
        } else {
            BookmarkColor::Pink
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookmarkItem {
    #[serde(default = "generate_bookmark_id", skip_serializing)]
    pub id: String,
    #[serde(deserialize_with = "deserialize_offset_or_hex")]
    pub offset: usize,
    #[serde(deserialize_with = "deserialize_offset_or_hex")]
    pub size: usize,
    #[serde(default = "default_bookmark_color")]
    pub color: BookmarkColor,
    #[serde(default)]
    pub comment: String,
}

impl BookmarkItem {
    pub fn new(offset: usize, size: usize, color: BookmarkColor, comment: impl Into<String>) -> Self {
        Self {
            id: generate_bookmark_id(),
            offset,
            size,
            color,
            comment: comment.into(),
        }
    }

    pub fn range(&self) -> Range<usize> {
        self.offset..self.offset.saturating_add(self.size)
    }

    pub fn rgba_color(&self) -> RgbaColor {
        self.color.to_rgba()
    }

    #[cfg(test)]
    pub fn format_offset(&self) -> String {
        format!("0x{:08X}", self.offset)
    }

    #[cfg(test)]
    pub fn format_size(&self) -> String {
        if self.size == 1 {
            "1 byte".to_string()
        } else if self.size < 1024 {
            format!("{} bytes", self.size)
        } else if self.size < 1024 * 1024 {
            format!("{:.1} KB", self.size as f64 / 1024.0)
        } else {
            format!("{:.2} MB", self.size as f64 / (1024.0 * 1024.0))
        }
    }
}

/// Encapsulates bookmark entries, visibility filters, and interval state.
pub(crate) type CachedFoldedRegions = Arc<std::sync::Mutex<Option<(usize, Arc<BTreeMap<usize, usize>>)>>>;

#[derive(Debug, Clone)]
pub struct BookmarkStore {
    pub(super) items: Vec<BookmarkItem>,
    pub(super) hidden_colors: HashSet<BookmarkColor>,
    pub(super) hidden_ids: HashSet<String>,
    pub(super) hide_unbookmarked: bool,
    pub(super) unfolded_unbookmarked_ranges: Vec<(usize, usize)>,
    version: u64,
    content_version: u64,
    persisted_content_version: u64,
    explicit_mutation_version: u64,
    persisted_explicit_version: u64,
    snapshot_cache: Arc<Vec<BookmarkItem>>,
    pub(super) cached_folded_regions: CachedFoldedRegions,
}

impl PartialEq for BookmarkStore {
    fn eq(&self, other: &Self) -> bool {
        self.items == other.items
            && self.hidden_colors == other.hidden_colors
            && self.hidden_ids == other.hidden_ids
            && self.hide_unbookmarked == other.hide_unbookmarked
            && self.unfolded_unbookmarked_ranges == other.unfolded_unbookmarked_ranges
    }
}

impl Eq for BookmarkStore {}

impl Default for BookmarkStore {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            hidden_colors: HashSet::new(),
            hidden_ids: HashSet::new(),
            hide_unbookmarked: false,
            unfolded_unbookmarked_ranges: Vec::new(),
            version: 0,
            content_version: 0,
            persisted_content_version: 0,
            explicit_mutation_version: 0,
            persisted_explicit_version: 0,
            snapshot_cache: Arc::new(Vec::new()),
            cached_folded_regions: Arc::new(std::sync::Mutex::new(None)),
        }
    }
}

impl BookmarkStore {
    #[cfg(test)]
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub(super) fn bump_version(&mut self) {
        self.version = self.version.wrapping_add(1);
        self.snapshot_cache = Arc::new(self.items.clone());
        if let Ok(mut guard) = self.cached_folded_regions.lock() {
            *guard = None;
        }
    }

    #[inline]
    pub(super) fn bump_content_version(&mut self, explicit: bool) {
        self.content_version = self.content_version.wrapping_add(1);
        if explicit {
            self.explicit_mutation_version = self.explicit_mutation_version.wrapping_add(1);
        }
        self.bump_version();
    }

    /// Returns `true` if explicit user bookmark edits have occurred since the last persist.
    #[inline]
    pub fn needs_immediate_persist(&self) -> bool {
        self.explicit_mutation_version != self.persisted_explicit_version
    }

    /// Returns `true` if bookmark items differ from the last persisted state (including byte-edit shifts).
    #[inline]
    pub fn has_unpersisted_changes(&self) -> bool {
        self.content_version != self.persisted_content_version
    }

    /// Records the current bookmark content and explicit mutation versions as persisted.
    #[inline]
    pub fn mark_persisted(&mut self) {
        self.persisted_content_version = self.content_version;
        self.persisted_explicit_version = self.explicit_mutation_version;
    }

    /// Loads persisted bookmarks into the store, assigning fresh unique IDs, clamping to `total_size`,
    /// and marking the resulting state as already persisted.
    pub fn load_persisted_items(&mut self, items: Vec<BookmarkItem>, total_size: usize) {
        for mut item in items {
            item.id = generate_bookmark_id();
            self.add(item, total_size);
        }
        self.mark_persisted();
    }

    #[inline]
    pub fn version(&self) -> u64 {
        self.version
    }

    #[inline]
    pub fn snapshot_arc(&self) -> Arc<Vec<BookmarkItem>> {
        self.snapshot_cache.clone()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn items(&self) -> &[BookmarkItem] {
        &self.items
    }

    pub fn snapshot(&self) -> Vec<BookmarkItem> {
        self.items.clone()
    }

    pub fn by_id(&self, id: &str) -> Option<&BookmarkItem> {
        self.items.iter().find(|b| b.id == id)
    }

    pub fn by_id_cloned(&self, id: &str) -> Option<BookmarkItem> {
        self.by_id(id).cloned()
    }

    pub fn add(&mut self, item: BookmarkItem, total_size: usize) -> String {
        if item.size == 0 {
            return String::new();
        }
        let clamped_offset = item.offset.min(total_size);
        let clamped_size = item.size.min(total_size.saturating_sub(clamped_offset));
        if clamped_size == 0 {
            return String::new();
        }

        let mut item = item;
        item.offset = clamped_offset;
        item.size = clamped_size;

        if let Some(existing) = self.items.iter_mut().find(|h| h.offset == item.offset && h.size == item.size) {
            let mut changed = existing.color != item.color;
            existing.color = item.color;
            if !item.comment.is_empty() && existing.comment != item.comment {
                existing.comment = item.comment;
                changed = true;
            }
            let existing_id = existing.id.clone();
            if changed {
                self.bump_content_version(true);
            } else {
                self.bump_version();
            }
            return existing_id;
        }

        if item.id.is_empty() || self.items.iter().any(|h| h.id == item.id) {
            item.id = generate_bookmark_id();
        }

        let id = item.id.clone();
        self.items.push(item);
        self.items.sort_by_key(|h| (h.offset, h.size));
        self.bump_content_version(true);
        id
    }

    pub fn update_comment(&mut self, id: &str, comment: impl Into<String>) -> bool {
        if let Some(item) = self.items.iter_mut().find(|h| h.id == id) {
            let comment = comment.into();
            if item.comment != comment {
                item.comment = comment;
                self.bump_content_version(true);
            } else {
                self.bump_version();
            }
            true
        } else {
            false
        }
    }

    pub fn update_color(&mut self, id: &str, color: BookmarkColor) -> bool {
        if let Some(item) = self.items.iter_mut().find(|h| h.id == id) {
            if item.color != color {
                item.color = color;
                self.bump_content_version(true);
            } else {
                self.bump_version();
            }
            true
        } else {
            false
        }
    }

    pub fn update_range(&mut self, id: &str, offset: usize, size: usize, total_size: usize) -> bool {
        if size == 0 {
            return false;
        }
        let clamped_offset = offset.min(total_size);
        let clamped_size = size.min(total_size.saturating_sub(clamped_offset));
        if clamped_size == 0 {
            return false;
        }

        if let Some(item) = self.items.iter_mut().find(|h| h.id == id) {
            if item.offset != clamped_offset || item.size != clamped_size {
                item.offset = clamped_offset;
                item.size = clamped_size;
                self.items.sort_by_key(|h| (h.offset, h.size));
                self.bump_content_version(true);
            } else {
                self.bump_version();
            }
            true
        } else {
            false
        }
    }

    pub fn remove_by_id(&mut self, id: &str) -> bool {
        let initial_len = self.items.len();
        self.items.retain(|h| h.id != id);
        let changed = self.items.len() < initial_len;
        if changed {
            self.bump_content_version(true);
        }
        changed
    }

    pub fn remove_by_index(&mut self, index: usize) -> Option<BookmarkItem> {
        if index < self.items.len() {
            let item = self.items.remove(index);
            self.bump_content_version(true);
            Some(item)
        } else {
            None
        }
    }

    pub fn clear_all(&mut self) {
        let had_items = !self.items.is_empty();
        self.items.clear();
        if had_items {
            self.bump_content_version(true);
        } else {
            self.bump_version();
        }
    }

    pub fn to_yaml(&self, doc_path: Option<&Path>) -> Result<String, BookmarkYamlError> {
        BookmarkFile::to_yaml(&self.items, doc_path)
    }

    pub fn import_items(&mut self, items: Vec<BookmarkItem>, total_size: usize) -> usize {
        let count = items.len();
        for item in items {
            self.add(item, total_size);
        }
        count
    }

    pub fn is_color_hidden(&self, color: BookmarkColor) -> bool {
        if self.hidden_colors.contains(&color) {
            return true;
        }
        if self.hidden_ids.is_empty() {
            return false;
        }
        let mut count_total = 0;
        let mut count_hidden = 0;
        for b in &self.items {
            if b.color == color {
                count_total += 1;
                if self.hidden_ids.contains(&b.id) {
                    count_hidden += 1;
                }
            }
        }
        count_total > 0 && count_total == count_hidden
    }

    pub fn is_id_hidden(&self, id: &str) -> bool {
        self.hidden_ids.contains(id)
    }

    pub fn is_item_hidden(&self, item: &BookmarkItem) -> bool {
        self.hidden_colors.contains(&item.color) || self.hidden_ids.contains(&item.id)
    }

    pub fn has_any_visibility_filter(&self) -> bool {
        !self.hidden_colors.is_empty() || !self.hidden_ids.is_empty() || self.hide_unbookmarked
    }

    pub fn toggle_color(&mut self, color: BookmarkColor) {
        if self.is_color_hidden(color) {
            self.show_color(color);
        } else {
            self.hide_color(color);
        }
    }

    pub fn show_color(&mut self, color: BookmarkColor) {
        self.hidden_colors.remove(&color);
        for b in &self.items {
            if b.color == color {
                self.hidden_ids.remove(&b.id);
            }
        }
        self.bump_version();
    }

    pub fn hide_color(&mut self, color: BookmarkColor) {
        self.hidden_colors.insert(color);
        for b in &self.items {
            if b.color == color {
                self.hidden_ids.remove(&b.id);
            }
        }
        self.bump_version();
    }

    pub fn show_only_color(&mut self, target_color: BookmarkColor) {
        let all_colors: Vec<BookmarkColor> = self.items.iter().map(|b| b.color).collect();
        self.hidden_colors.clear();
        for c in all_colors {
            if c != target_color {
                self.hidden_colors.insert(c);
            }
        }
        self.hidden_ids.clear();
        self.bump_version();
    }

    pub fn show_all(&mut self) {
        self.hidden_colors.clear();
        self.hidden_ids.clear();
        self.bump_version();
    }

    pub fn hide_all(&mut self) {
        let all_colors: Vec<BookmarkColor> = self.items.iter().map(|b| b.color).collect();
        for c in all_colors {
            self.hidden_colors.insert(c);
        }
        self.hidden_ids.clear();
        self.bump_version();
    }

    pub fn toggle_item_visibility(&mut self, id: &str) {
        let target_item = self.items.iter().find(|b| b.id == id).cloned();

        if let Some(target) = target_item {
            if self.hidden_colors.contains(&target.color) {
                self.hidden_colors.remove(&target.color);
                for other_bm in &self.items {
                    if other_bm.color == target.color && other_bm.id != id {
                        self.hidden_ids.insert(other_bm.id.clone());
                    }
                }
                self.hidden_ids.remove(id);
            } else if self.hidden_ids.contains(id) {
                self.hidden_ids.remove(id);
            } else {
                self.hidden_ids.insert(id.to_string());
            }
        } else if self.hidden_ids.contains(id) {
            self.hidden_ids.remove(id);
        } else {
            self.hidden_ids.insert(id.to_string());
        }
        self.bump_version();
    }

    pub fn is_hide_unbookmarked(&self) -> bool {
        self.hide_unbookmarked
    }

    pub fn insert_unfolded_unbookmarked_range(&mut self, start: usize, end: usize) -> bool {
        if start >= end {
            return false;
        }
        if self
            .unfolded_unbookmarked_ranges
            .iter()
            .any(|&(u_start, u_end)| u_start <= start && end <= u_end)
        {
            return false;
        }
        self.unfolded_unbookmarked_ranges.push((start, end));
        self.unfolded_unbookmarked_ranges.sort_unstable_by_key(|&(s, e)| (s, e));
        let mut merged: Vec<(usize, usize)> = Vec::with_capacity(self.unfolded_unbookmarked_ranges.len());
        for (s, e) in self.unfolded_unbookmarked_ranges.drain(..) {
            if let Some(last) = merged.last_mut()
                && s <= last.1
            {
                last.1 = last.1.max(e);
            } else {
                merged.push((s, e));
            }
        }
        self.unfolded_unbookmarked_ranges = merged;
        true
    }

    pub fn toggle_hide_unbookmarked(&mut self) {
        self.hide_unbookmarked = !self.hide_unbookmarked;
        self.unfolded_unbookmarked_ranges.clear();
        self.bump_version();
    }

    pub fn set_hide_unbookmarked(&mut self, hide: bool) {
        self.hide_unbookmarked = hide;
        self.unfolded_unbookmarked_ranges.clear();
        self.bump_version();
    }

    pub fn adjust_after_edit(&mut self, start: usize, old_len: usize, new_len: usize, shift: impl Fn(usize) -> usize) {
        let old_end = start.saturating_add(old_len);
        let mut items_changed = false;
        for item in self.items.iter_mut() {
            let item_start = item.offset;
            let item_end = item.offset.saturating_add(item.size);
            if old_len == 0 {
                if item_start >= start {
                    let next_offset = item_start.saturating_add(new_len);
                    if next_offset != item.offset {
                        item.offset = next_offset;
                        items_changed = true;
                    }
                } else if item_end > start {
                    let next_size = item.size.saturating_add(new_len);
                    if next_size != item.size {
                        item.size = next_size;
                        items_changed = true;
                    }
                }
                continue;
            }

            if item_end <= start {
                continue;
            }
            if item_start >= old_end {
                let next_offset = shift(item_start);
                if next_offset != item.offset {
                    item.offset = next_offset;
                    items_changed = true;
                }
                continue;
            }

            let new_start = map_bookmark_boundary_after_edit(item_start, start, old_len, new_len);
            let new_end = if item_end >= old_end {
                shift(item_end)
            } else {
                map_bookmark_boundary_after_edit(item_end, start, old_len, new_len)
            };
            let new_size = new_end.saturating_sub(new_start);
            if new_start != item.offset || new_size != item.size {
                item.offset = new_start;
                item.size = new_size;
                items_changed = true;
            }
        }
        let len_before_retain = self.items.len();
        self.items.retain(|item| item.size > 0);
        if self.items.len() != len_before_retain {
            items_changed = true;
        }
        self.items.sort_by_key(|item| (item.offset, item.size));

        let old_unfolded = std::mem::take(&mut self.unfolded_unbookmarked_ranges);
        for (u_start, u_end) in old_unfolded {
            if old_len == 0 {
                if u_end <= start {
                    self.insert_unfolded_unbookmarked_range(u_start, u_end);
                } else if u_start >= start {
                    self.insert_unfolded_unbookmarked_range(u_start.saturating_add(new_len), u_end.saturating_add(new_len));
                } else {
                    self.insert_unfolded_unbookmarked_range(u_start, u_end.saturating_add(new_len));
                }
            } else {
                let new_start = if u_start >= old_end {
                    shift(u_start)
                } else {
                    map_bookmark_boundary_after_edit(u_start, start, old_len, new_len)
                };
                let new_end = if u_end >= old_end {
                    shift(u_end)
                } else {
                    map_bookmark_boundary_after_edit(u_end, start, old_len, new_len)
                };
                self.insert_unfolded_unbookmarked_range(new_start, new_end);
            }
        }

        if items_changed {
            self.bump_content_version(false);
        } else {
            self.bump_version();
        }
    }
}

fn map_bookmark_boundary_after_edit(offset: usize, start: usize, old_len: usize, new_len: usize) -> usize {
    let old_end = start.saturating_add(old_len);
    if offset <= start {
        offset
    } else if offset >= old_end {
        let new_end = start.saturating_add(new_len);
        new_end.saturating_add(offset - old_end)
    } else {
        start.saturating_add((offset - start).min(new_len))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bookmark_color_presets_and_names() {
        for color in BookmarkColor::ALL_PRESETS {
            let rgba = color.to_rgba();
            assert!(rgba.a > 0);
            let badge = color.to_badge_rgba();
            assert_eq!(badge.a, 255);
            assert!(!color.name().is_empty());
        }
    }

    #[test]
    fn test_bookmark_item_formatting() {
        let item = BookmarkItem::new(0x1234, 16, BookmarkColor::Green, "Test");
        assert_eq!(item.format_offset(), "0x00001234");
        assert_eq!(item.format_size(), "16 bytes");

        let single = BookmarkItem::new(0, 1, BookmarkColor::Blue, "");
        assert_eq!(single.format_size(), "1 byte");

        let kb = BookmarkItem::new(0, 2048, BookmarkColor::Orange, "");
        assert_eq!(kb.format_size(), "2.0 KB");
    }

    #[test]
    fn test_adjust_after_edit_overlapping_and_adjacent_bookmarks_no_multi_inflation() {
        let shift =
            |start: usize, old_len: usize, new_len: usize| move |off: usize| crate::core::document::shift_offset_after_edit(off, start, old_len, new_len);

        // 1. Same-length overwrite across two adjacent bookmarks [10..20) and [20..30)
        let mut store = BookmarkStore::new();
        store.add(BookmarkItem::new(10, 10, BookmarkColor::Red, "A"), 100);
        store.add(BookmarkItem::new(20, 10, BookmarkColor::Blue, "B"), 100);
        store.adjust_after_edit(15, 10, 10, shift(15, 10, 10));
        assert_eq!(store.items.len(), 2);
        assert_eq!((store.items[0].offset, store.items[0].size), (10, 10));
        assert_eq!((store.items[1].offset, store.items[1].size), (20, 10));

        // 2. Expanding replacement [15..25) -> 20 bytes (+10 net) across [10..20) and [20..30)
        // Total span [10..30) expands from 20 to 30 bytes without double-adding new_len=20.
        let mut expand = BookmarkStore::new();
        expand.add(BookmarkItem::new(10, 10, BookmarkColor::Red, "A"), 100);
        expand.add(BookmarkItem::new(20, 10, BookmarkColor::Blue, "B"), 100);
        expand.adjust_after_edit(15, 10, 20, shift(15, 10, 20));
        assert_eq!(expand.items.len(), 2);
        assert_eq!((expand.items[0].offset, expand.items[0].size), (10, 10));
        assert_eq!((expand.items[1].offset, expand.items[1].size), (20, 20));

        // 3. Nested overlapping bookmarks [5..35) and [15..25) with [10..20) -> 15 bytes (+5 net)
        let mut nested = BookmarkStore::new();
        nested.add(BookmarkItem::new(5, 30, BookmarkColor::Green, "Outer"), 100);
        nested.add(BookmarkItem::new(15, 10, BookmarkColor::Yellow, "Inner"), 100);
        nested.adjust_after_edit(10, 10, 15, shift(10, 10, 15));
        assert_eq!(nested.items.len(), 2);
        assert_eq!((nested.items[0].offset, nested.items[0].size), (5, 35));
        assert_eq!((nested.items[1].offset, nested.items[1].size), (15, 15));

        // 4. Shrinking replacement [15..25) -> 3 bytes across [10..20), [18..22), [20..30)
        let mut shrink = BookmarkStore::new();
        shrink.add(BookmarkItem::new(10, 10, BookmarkColor::Red, "Head"), 100);
        shrink.add(BookmarkItem::new(18, 4, BookmarkColor::Green, "Truncated"), 100);
        shrink.add(BookmarkItem::new(20, 10, BookmarkColor::Blue, "Tail"), 100);
        shrink.adjust_after_edit(15, 10, 3, shift(15, 10, 3));
        assert_eq!(shrink.items.len(), 2);
        assert_eq!((shrink.items[0].offset, shrink.items[0].size), (10, 8));
        assert_eq!((shrink.items[1].offset, shrink.items[1].size), (18, 5));

        // 5. Unfolded unbookmarked ranges track edits cleanly
        let mut unfolded = BookmarkStore::new();
        unfolded.set_hide_unbookmarked(true);
        unfolded.insert_unfolded_unbookmarked_range(10, 20);
        unfolded.insert_unfolded_unbookmarked_range(30, 50);
        unfolded.adjust_after_edit(0, 0, 5, shift(0, 0, 5));
        assert_eq!(unfolded.unfolded_unbookmarked_ranges, vec![(15, 25), (35, 55)]);
        unfolded.adjust_after_edit(25, 10, 0, shift(25, 10, 0));
        assert_eq!(unfolded.unfolded_unbookmarked_ranges, vec![(15, 45)]);
    }

    #[test]
    fn test_explicit_mutation_and_noop_persistence_versions() {
        let mut store = BookmarkStore::new();
        assert!(!store.needs_immediate_persist());
        assert!(!store.has_unpersisted_changes());

        // Clear on empty store is a no-op for persistence.
        store.clear_all();
        assert!(!store.needs_immediate_persist());
        assert!(!store.has_unpersisted_changes());

        // add
        let id = store.add(BookmarkItem::new(10, 8, BookmarkColor::Yellow, "Header"), 100);
        assert!(store.needs_immediate_persist());
        assert!(store.has_unpersisted_changes());
        store.mark_persisted();
        assert!(!store.needs_immediate_persist());
        assert!(!store.has_unpersisted_changes());

        // Re-adding identical item does not mark dirty.
        let same_id = store.add(BookmarkItem::new(10, 8, BookmarkColor::Yellow, "Header"), 100);
        assert_eq!(same_id, id);
        assert!(!store.needs_immediate_persist());
        assert!(!store.has_unpersisted_changes());

        // Re-adding with empty comment preserves existing comment and does not mark dirty.
        store.add(BookmarkItem::new(10, 8, BookmarkColor::Yellow, ""), 100);
        assert!(!store.needs_immediate_persist());

        // update_comment: same value is no-op (still returns true); changed value marks dirty.
        assert!(store.update_comment(&id, "Header"));
        assert!(!store.needs_immediate_persist());
        assert!(store.update_comment(&id, "File Header"));
        assert!(store.needs_immediate_persist());
        assert!(store.has_unpersisted_changes());
        store.mark_persisted();

        // update_color: same value is no-op (still returns true); changed value marks dirty.
        assert!(store.update_color(&id, BookmarkColor::Yellow));
        assert!(!store.needs_immediate_persist());
        assert!(store.update_color(&id, BookmarkColor::Blue));
        assert!(store.needs_immediate_persist());
        assert!(store.has_unpersisted_changes());
        store.mark_persisted();

        // update_range: same range is no-op (still returns true); changed range marks dirty.
        assert!(store.update_range(&id, 10, 8, 100));
        assert!(!store.needs_immediate_persist());
        assert!(store.update_range(&id, 12, 10, 100));
        assert!(store.needs_immediate_persist());
        assert!(store.has_unpersisted_changes());
        store.mark_persisted();

        // import_items
        store.import_items(vec![BookmarkItem::new(40, 4, BookmarkColor::Green, "CRC")], 100);
        assert!(store.needs_immediate_persist());
        assert!(store.has_unpersisted_changes());
        store.mark_persisted();

        // remove_by_id
        assert!(store.remove_by_id(&id));
        assert!(store.needs_immediate_persist());
        store.mark_persisted();
        assert!(!store.remove_by_id("nonexistent"));
        assert!(!store.needs_immediate_persist());

        // remove_by_index
        assert!(store.remove_by_index(0).is_some());
        assert!(store.needs_immediate_persist());
        store.mark_persisted();

        // clear_all on non-empty store marks dirty.
        store.add(BookmarkItem::new(0, 4, BookmarkColor::Red, "Magic"), 100);
        store.mark_persisted();
        store.clear_all();
        assert!(store.needs_immediate_persist());
        assert!(store.has_unpersisted_changes());
    }

    #[test]
    fn test_load_persisted_items_clamps_assigns_fresh_ids_and_stays_clean() {
        let mut store = BookmarkStore::new();
        let mut item1 = BookmarkItem::new(8, 16, BookmarkColor::Cyan, "First");
        let mut item2 = BookmarkItem::new(20, 20, BookmarkColor::Purple, "Clamped");
        let out_of_bounds = BookmarkItem::new(40, 8, BookmarkColor::Red, "Dropped");
        item1.id = "dup-id".to_string();
        item2.id = "dup-id".to_string();

        store.load_persisted_items(vec![item1, item2, out_of_bounds], 32);

        assert_eq!(store.items.len(), 2);
        assert_ne!(store.items[0].id, store.items[1].id);
        assert_ne!(store.items[0].id, "dup-id");
        assert_eq!((store.items[0].offset, store.items[0].size), (8, 16));
        assert_eq!((store.items[1].offset, store.items[1].size), (20, 12));
        assert!(!store.needs_immediate_persist());
        assert!(!store.has_unpersisted_changes());
    }

    #[test]
    fn test_visibility_and_folding_do_not_mark_persistence_dirty() {
        let mut store = BookmarkStore::new();
        let id = store.add(BookmarkItem::new(16, 16, BookmarkColor::Red, "Target"), 100);
        store.mark_persisted();
        let initial_version = store.version();

        store.hide_color(BookmarkColor::Red);
        store.show_all();
        store.toggle_item_visibility(&id);
        store.toggle_hide_unbookmarked();
        let folds = store.computed_folded_regions(100);
        assert!(store.unfold_at(16, &folds));

        assert!(store.version() > initial_version);
        assert!(!store.needs_immediate_persist());
        assert!(!store.has_unpersisted_changes());
    }

    #[test]
    fn test_adjust_after_edit_marks_non_explicit_content_change_only() {
        let shift =
            |start: usize, old_len: usize, new_len: usize| move |off: usize| crate::core::document::shift_offset_after_edit(off, start, old_len, new_len);

        let mut store = BookmarkStore::new();
        store.add(BookmarkItem::new(10, 10, BookmarkColor::Red, "Block"), 100);
        store.mark_persisted();

        // Same-length overwrite does not change bookmark offsets or sizes.
        store.adjust_after_edit(12, 4, 4, shift(12, 4, 4));
        assert!(!store.has_unpersisted_changes());
        assert!(!store.needs_immediate_persist());

        // Edit strictly after bookmarks does not change them.
        store.adjust_after_edit(50, 0, 8, shift(50, 0, 8));
        assert!(!store.has_unpersisted_changes());
        assert!(!store.needs_immediate_persist());

        // Insert before bookmark shifts it: unpersisted change, but NOT immediate persist.
        store.adjust_after_edit(0, 0, 4, shift(0, 0, 4));
        assert_eq!((store.items[0].offset, store.items[0].size), (14, 10));
        assert!(store.has_unpersisted_changes());
        assert!(!store.needs_immediate_persist());
        store.mark_persisted();

        // Delete entire bookmark drops it: unpersisted change, NOT immediate persist.
        store.adjust_after_edit(14, 10, 0, shift(14, 10, 0));
        assert!(store.items.is_empty());
        assert!(store.has_unpersisted_changes());
        assert!(!store.needs_immediate_persist());
    }
}
