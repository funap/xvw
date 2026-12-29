use crate::core::bookmark::model::{BookmarkColor, BookmarkItem, BookmarkStore, generate_bookmark_id};
use crate::core::color::RgbaColor;
use std::ops::Range;

fn same_persisted_items(a: &[BookmarkItem], b: &[BookmarkItem]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|(lhs, rhs)| lhs.offset == rhs.offset && lhs.size == rhs.size && lhs.color == rhs.color && lhs.comment == rhs.comment)
}

impl BookmarkStore {
    pub fn add_custom(&mut self, range: Range<usize>, color: RgbaColor, total_size: usize) {
        if range.is_empty() {
            return;
        }
        let clamped_start = range.start.min(total_size);
        let clamped_end = range.end.min(total_size);
        if clamped_start >= clamped_end {
            return;
        }
        let new_range = clamped_start..clamped_end;
        let hl_color = BookmarkColor::from_rgba(color);

        let mut updated = Vec::with_capacity(self.items.len() + 2);
        for h in &self.items {
            let h_range = h.range();
            if h_range.end <= new_range.start || h_range.start >= new_range.end {
                updated.push(h.clone());
            } else {
                if h_range.start < new_range.start {
                    let mut left = h.clone();
                    left.id = generate_bookmark_id();
                    left.size = new_range.start - h_range.start;
                    updated.push(left);
                }
                if h_range.end > new_range.end {
                    let mut right = h.clone();
                    right.id = generate_bookmark_id();
                    right.offset = new_range.end;
                    right.size = h_range.end - new_range.end;
                    updated.push(right);
                }
            }
        }
        updated.push(BookmarkItem::new(new_range.start, new_range.len(), hl_color, ""));
        updated.sort_by_key(|h| (h.offset, h.size));
        let changed = !same_persisted_items(&self.items, &updated);
        self.items = updated;
        if changed {
            self.bump_content_version(true);
        } else {
            self.bump_version();
        }
    }

    pub fn clear_custom(&mut self, range: Range<usize>) {
        if range.is_empty() {
            return;
        }
        let mut changed = false;
        let mut updated = Vec::with_capacity(self.items.len() + 2);
        for h in self.items.drain(..) {
            let h_range = h.range();
            if h_range.end <= range.start || h_range.start >= range.end {
                updated.push(h);
            } else {
                changed = true;
                if h_range.start < range.start {
                    let mut left = h.clone();
                    left.id = generate_bookmark_id();
                    left.size = range.start - h_range.start;
                    updated.push(left);
                }
                if h_range.end > range.end {
                    let mut right = h.clone();
                    right.id = generate_bookmark_id();
                    right.offset = range.end;
                    right.size = h_range.end - range.end;
                    updated.push(right);
                }
            }
        }
        self.items = updated;
        self.items.sort_by_key(|h| (h.offset, h.size));
        if changed {
            self.bump_content_version(true);
        } else {
            self.bump_version();
        }
    }

    #[cfg(test)]
    pub fn custom_bookmarks_for_rendering(&self) -> Vec<(Range<usize>, RgbaColor)> {
        self.items.iter().map(|h| (h.range(), h.rgba_color())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_add_and_clear_custom() {
        let mut store = BookmarkStore::new();
        let color = RgbaColor::new(255, 0, 0, 255);
        store.add_custom(10..20, color, 100);
        assert_eq!(store.items.len(), 1);
        assert_eq!(store.items[0].offset, 10);
        assert_eq!(store.items[0].size, 10);

        let color2 = RgbaColor::new(0, 255, 0, 255);
        store.add_custom(14..16, color2, 100);
        assert_eq!(store.items.len(), 3);
        assert_eq!(store.items[0].range(), 10..14);
        assert_eq!(store.items[1].range(), 14..16);
        assert_eq!(store.items[2].range(), 16..20);

        store.clear_custom(12..18);
        assert_eq!(store.items.len(), 2);
        assert_eq!(store.items[0].range(), 10..12);
        assert_eq!(store.items[1].range(), 18..20);

        let rendering = store.custom_bookmarks_for_rendering();
        assert_eq!(rendering.len(), 2);
        assert_eq!(rendering[0].0, 10..12);
        assert_eq!(rendering[1].0, 18..20);
    }

    #[test]
    fn test_interval_persistence_versions() {
        let mut store = BookmarkStore::new();
        let red = RgbaColor::new(255, 0, 0, 255);
        let green = RgbaColor::new(0, 255, 0, 255);

        store.add_custom(10..20, red, 100);
        assert!(store.needs_immediate_persist());
        assert!(store.has_unpersisted_changes());
        store.mark_persisted();

        // Re-applying identical range/color/empty-comment is a no-op for persistence.
        store.add_custom(10..20, red, 100);
        assert!(!store.needs_immediate_persist());
        assert!(!store.has_unpersisted_changes());

        // Clearing an unbookmarked range is a no-op for persistence.
        store.clear_custom(40..50);
        assert!(!store.needs_immediate_persist());
        assert!(!store.has_unpersisted_changes());

        // Overwriting color marks persistence dirty.
        store.add_custom(12..14, green, 100);
        assert!(store.needs_immediate_persist());
        assert!(store.has_unpersisted_changes());
        store.mark_persisted();

        // Clearing an overlapping range marks persistence dirty.
        store.clear_custom(12..14);
        assert!(store.needs_immediate_persist());
        assert!(store.has_unpersisted_changes());
    }
}
