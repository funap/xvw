#![allow(dead_code)]

use std::ops::Deref;

/// Default visibility setting for git-diff-style unsaved change markers.
pub const DEFAULT_SHOW_UNSAVED_CHANGE_MARKERS: bool = true;

/// Global toggle controlling whether unsaved change markers are painted in the hex view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShowUnsavedChangeMarkers(pub bool);

impl Default for ShowUnsavedChangeMarkers {
    fn default() -> Self {
        Self(DEFAULT_SHOW_UNSAVED_CHANGE_MARKERS)
    }
}

impl Deref for ShowUnsavedChangeMarkers {
    type Target = bool;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl From<bool> for ShowUnsavedChangeMarkers {
    fn from(value: bool) -> Self {
        Self(value)
    }
}

/// Classification of an unsaved change relative to the last-saved document buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChangeKind {
    Modified,
    Inserted,
    Deleted,
}

/// A canonical sparse change hunk relative to the last-saved buffer.
///
/// Invariants:
/// - `Modified`: `len > 0`, `saved_bytes.len() == len`, and every byte differs from the current buffer.
/// - `Inserted`: `len > 0` and `saved_bytes.is_empty()`.
/// - `Deleted`: `len == 0` and `!saved_bytes.is_empty()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeHunk {
    pub offset: usize,
    pub len: usize,
    pub kind: ChangeKind,
    pub saved_bytes: Vec<u8>,
}

impl ChangeHunk {
    /// Returns the exclusive end offset of this hunk in the current buffer.
    #[inline]
    pub fn end(&self) -> usize {
        self.offset.saturating_add(self.len)
    }
}

/// Aggregate counts of unsaved modifications relative to the last-saved state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnsavedChangeSummary {
    pub hunk_count: usize,
    pub cluster_count: usize,
    pub modified_bytes: usize,
    pub inserted_bytes: usize,
    pub deleted_bytes: usize,
}

/// Cursor-local change detail used to show original saved bytes or change status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CursorChangeHint {
    Modified { saved_bytes: Vec<u8> },
    Inserted,
    Deleted { saved_bytes: Vec<u8> },
}

/// Tracks sparse unsaved modifications relative to the last-saved document buffer.
#[derive(Clone, Debug, Default)]
pub struct UnsavedChanges {
    hunks: Vec<ChangeHunk>,
    version: u64,
}

impl UnsavedChanges {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.hunks.is_empty()
    }

    #[inline]
    pub fn version(&self) -> u64 {
        self.version
    }

    #[inline]
    pub fn hunks(&self) -> &[ChangeHunk] {
        &self.hunks
    }

    pub fn clear(&mut self) {
        if !self.hunks.is_empty() {
            self.hunks.clear();
            self.version = self.version.wrapping_add(1);
        }
    }

    /// Updates sparse unsaved change hunks for an edit replacing `buffer_before[offset..offset + old_len]` with `new_bytes`.
    pub fn apply_edit(&mut self, buffer_before: &[u8], offset: usize, old_len: usize, new_bytes: &[u8]) {
        let pos = offset.min(buffer_before.len());
        let old_end = offset.saturating_add(old_len).min(buffer_before.len()).max(pos);
        let old_len = old_end - pos;
        let new_len = new_bytes.len();
        if old_len == 0 && new_len == 0 {
            return;
        }

        // Split any existing non-empty hunk strictly straddling `pos` or `old_end`.
        let mut split_hunks = split_hunks_at(std::mem::take(&mut self.hunks), pos);
        if old_end > pos {
            split_hunks = split_hunks_at(split_hunks, old_end);
        }

        // Partition into before, affected, and after.
        let mut before = Vec::new();
        let mut affected = Vec::new();
        let mut after = Vec::new();

        for hunk in split_hunks {
            if hunk.len > 0 {
                if hunk.end() <= pos {
                    before.push(hunk);
                } else if hunk.offset >= old_end {
                    after.push(hunk);
                } else {
                    affected.push(hunk);
                }
            } else if old_len == 0 && new_len > 0 {
                // Pure insertion: absorb deletion at `pos`.
                if hunk.offset < pos {
                    before.push(hunk);
                } else if hunk.offset == pos {
                    affected.push(hunk);
                } else {
                    after.push(hunk);
                }
            } else if old_len > 0 && new_len == 0 {
                // Pure deletion: absorb deletions anywhere in `[pos, old_end]`.
                if hunk.offset < pos {
                    before.push(hunk);
                } else if hunk.offset <= old_end {
                    affected.push(hunk);
                } else {
                    after.push(hunk);
                }
            } else {
                // Replacement: keep boundary deletions at `pos` or `old_end` stationary.
                if hunk.offset <= pos {
                    before.push(hunk);
                } else if hunk.offset >= old_end {
                    after.push(hunk);
                } else {
                    affected.push(hunk);
                }
            }
        }

        // Reconstruct original saved bytes corresponding to `buffer_before[pos..old_end]`.
        let mut affected_saved = Vec::with_capacity(old_len);
        let mut cur = pos;
        for hunk in affected {
            if hunk.offset > cur {
                affected_saved.extend_from_slice(&buffer_before[cur..hunk.offset]);
            }
            affected_saved.extend_from_slice(&hunk.saved_bytes);
            cur = hunk.end();
        }
        if cur < old_end {
            affected_saved.extend_from_slice(&buffer_before[cur..old_end]);
        }

        // Reconcile `(affected_saved, new_bytes)` at `pos` into canonical pure hunks.
        let emitted = reconcile_saved_and_current(pos, &affected_saved, new_bytes);

        // Shift downstream hunks by net delta (`new_len - old_len`).
        for hunk in &mut after {
            hunk.offset = hunk.offset.saturating_add(new_len).saturating_sub(old_len);
        }

        // Reassemble, reconcile any touching Inserted/Deleted pairs, and coalesce adjacent same-kind hunks.
        let mut result = Vec::with_capacity(before.len() + emitted.len() + after.len());
        let old_len_clamped = old_end - pos;
        let read_after = |range_start: usize, range_end: usize| -> Vec<u8> {
            let new_end = pos + new_len;
            let mut out = Vec::with_capacity(range_end.saturating_sub(range_start));
            for i in range_start..range_end {
                let b = if i < pos {
                    buffer_before[i]
                } else if i < new_end {
                    new_bytes[i - pos]
                } else {
                    buffer_before[i - new_len + old_len_clamped]
                };
                out.push(b);
            }
            out
        };
        for hunk in before.into_iter().chain(emitted).chain(after) {
            push_normalized_hunk(&mut result, hunk, &read_after);
        }

        self.hunks = result;
        self.version = self.version.wrapping_add(1);
    }

    /// Returns the slice of hunks overlapping `[start, end)`.
    /// When `include_end_deletion` is true, zero-length `Deleted` hunks at `offset == end` are also included.
    pub fn hunks_for_range(&self, start: usize, end: usize, include_end_deletion: bool) -> &[ChangeHunk] {
        if start > end || self.hunks.is_empty() {
            return &[];
        }
        let lo = self.hunks.partition_point(|h| if h.len == 0 { h.offset < start } else { h.end() <= start });
        let hi = self.hunks.partition_point(|h| {
            if h.len == 0 {
                if include_end_deletion { h.offset <= end } else { h.offset < end }
            } else {
                h.offset < end
            }
        });
        if lo >= hi { &[] } else { &self.hunks[lo..hi] }
    }

    /// Resolves the aggregate git-diff gutter bar classification for a byte range.
    /// Precedence: `Modified` (or mixed `Inserted` + `Deleted`) > `Inserted` > `Deleted`.
    pub fn row_gutter_kind(&self, start: usize, end: usize, include_end_deletion: bool) -> Option<ChangeKind> {
        let slice = self.hunks_for_range(start, end, include_end_deletion);
        if slice.is_empty() {
            return None;
        }
        let mut has_inserted = false;
        let mut has_deleted = false;
        for h in slice {
            match h.kind {
                ChangeKind::Modified => return Some(ChangeKind::Modified),
                ChangeKind::Inserted => has_inserted = true,
                ChangeKind::Deleted => has_deleted = true,
            }
        }
        match (has_inserted, has_deleted) {
            (true, true) => Some(ChangeKind::Modified),
            (true, false) => Some(ChangeKind::Inserted),
            (false, true) => Some(ChangeKind::Deleted),
            (false, false) => None,
        }
    }

    /// Returns the change kind (`Modified` or `Inserted`) for the byte at `offset`, if any.
    pub fn byte_change_kind(&self, offset: usize) -> Option<ChangeKind> {
        self.hunk_at_byte(offset).map(|h| h.kind)
    }

    fn hunk_at_byte(&self, offset: usize) -> Option<&ChangeHunk> {
        let idx = self.hunks.partition_point(|h| h.offset <= offset);
        idx.checked_sub(1).and_then(|i| self.hunks.get(i)).filter(|h| h.len > 0 && offset < h.end())
    }

    /// Returns the deleted saved bytes immediately before `offset`, if a `Deleted` hunk exists at `offset`.
    pub fn deletion_at(&self, offset: usize) -> Option<&[u8]> {
        let idx = self.hunks.partition_point(|h| h.offset < offset);
        self.hunks
            .get(idx)
            .filter(|h| h.kind == ChangeKind::Deleted && h.offset == offset)
            .map(|h| h.saved_bytes.as_slice())
    }

    /// Builds a change detail hint for the cursor byte or group `[offset, offset + len)`.
    pub fn cursor_change_hint(&self, offset: usize, len: usize, current_buffer: &[u8]) -> Option<CursorChangeHint> {
        if self.hunks.is_empty() {
            return None;
        }
        if offset >= current_buffer.len() {
            return self
                .deletion_at(current_buffer.len())
                .map(|deleted| CursorChangeHint::Deleted { saved_bytes: deleted.to_vec() });
        }

        let len = len.max(1);
        let end = offset.saturating_add(len).min(current_buffer.len());

        let mut has_modified = false;
        let mut has_inserted = false;
        for pos in offset..end {
            match self.byte_change_kind(pos) {
                Some(ChangeKind::Modified) => has_modified = true,
                Some(ChangeKind::Inserted) => has_inserted = true,
                Some(ChangeKind::Deleted) | None => {}
            }
        }

        if has_modified {
            let mut saved_bytes = Vec::with_capacity(end - offset);
            for (pos, &cur_byte) in current_buffer[offset..end].iter().enumerate() {
                let abs = offset + pos;
                match self.hunk_at_byte(abs) {
                    Some(h) if h.kind == ChangeKind::Modified => {
                        saved_bytes.push(h.saved_bytes[abs - h.offset]);
                    }
                    Some(h) if h.kind == ChangeKind::Inserted => {}
                    _ => saved_bytes.push(cur_byte),
                }
            }
            return Some(CursorChangeHint::Modified { saved_bytes });
        }

        if has_inserted {
            return Some(CursorChangeHint::Inserted);
        }

        if let Some(deleted) = self.deletion_at(offset) {
            return Some(CursorChangeHint::Deleted { saved_bytes: deleted.to_vec() });
        }

        if end == current_buffer.len()
            && let Some(deleted) = self.deletion_at(current_buffer.len())
        {
            return Some(CursorChangeHint::Deleted { saved_bytes: deleted.to_vec() });
        }

        None
    }

    /// Computes aggregate unsaved byte and cluster counts.
    pub fn summary(&self) -> UnsavedChangeSummary {
        let mut summary = UnsavedChangeSummary {
            hunk_count: self.hunks.len(),
            cluster_count: 0,
            modified_bytes: 0,
            inserted_bytes: 0,
            deleted_bytes: 0,
        };
        let mut last_cluster_end: Option<usize> = None;
        for hunk in &self.hunks {
            match hunk.kind {
                ChangeKind::Modified => summary.modified_bytes += hunk.len,
                ChangeKind::Inserted => summary.inserted_bytes += hunk.len,
                ChangeKind::Deleted => summary.deleted_bytes += hunk.saved_bytes.len(),
            }
            match last_cluster_end {
                Some(prev_end) if hunk.offset <= prev_end => {
                    last_cluster_end = Some(prev_end.max(hunk.end()));
                }
                _ => {
                    summary.cluster_count += 1;
                    last_cluster_end = Some(hunk.end());
                }
            }
        }
        summary
    }

    /// Merges touching hunks (`next.offset <= prev_end`) into disjoint `[start, end)` clusters.
    pub fn change_clusters(&self) -> Vec<(usize, usize)> {
        let mut clusters: Vec<(usize, usize)> = Vec::new();
        for hunk in &self.hunks {
            if let Some(last) = clusters.last_mut()
                && hunk.offset <= last.1
            {
                last.1 = last.1.max(hunk.end());
            } else {
                clusters.push((hunk.offset, hunk.end()));
            }
        }
        clusters
    }

    /// Returns the jump target offset of the next unsaved change cluster, wrapping around.
    pub fn next_change_offset(&self, current_offset: usize, total_size: usize) -> Option<usize> {
        let clusters = self.change_clusters();
        if clusters.is_empty() {
            return None;
        }
        let target_for = |start: usize| -> usize { if total_size == 0 { 0 } else { start.min(total_size - 1) } };
        let inside_idx = clusters
            .iter()
            .position(|&(s, e)| (s <= current_offset && current_offset < e) || target_for(s) == current_offset);

        let next_idx = if let Some(i) = inside_idx {
            (i + 1) % clusters.len()
        } else {
            clusters.iter().position(|&(s, _)| target_for(s) > current_offset).unwrap_or(0)
        };
        Some(target_for(clusters[next_idx].0))
    }

    /// Returns the jump target offset of the previous unsaved change cluster, wrapping around.
    pub fn prev_change_offset(&self, current_offset: usize, total_size: usize) -> Option<usize> {
        let clusters = self.change_clusters();
        if clusters.is_empty() {
            return None;
        }
        let target_for = |start: usize| -> usize { if total_size == 0 { 0 } else { start.min(total_size - 1) } };
        let inside_idx = clusters
            .iter()
            .position(|&(s, e)| (s <= current_offset && current_offset < e) || target_for(s) == current_offset);

        let prev_idx = if let Some(i) = inside_idx {
            (i + clusters.len() - 1) % clusters.len()
        } else {
            clusters
                .iter()
                .rposition(|&(s, _)| target_for(s) < current_offset)
                .unwrap_or(clusters.len() - 1)
        };
        Some(target_for(clusters[prev_idx].0))
    }
}

fn split_hunks_at(hunks: Vec<ChangeHunk>, at: usize) -> Vec<ChangeHunk> {
    let mut out = Vec::with_capacity(hunks.len() + 1);
    for hunk in hunks {
        if hunk.len > 0 && hunk.offset < at && at < hunk.end() {
            let left_len = at - hunk.offset;
            let right_len = hunk.len - left_len;
            match hunk.kind {
                ChangeKind::Modified => {
                    let mut saved = hunk.saved_bytes;
                    let right_saved = saved.split_off(left_len);
                    out.push(ChangeHunk {
                        offset: hunk.offset,
                        len: left_len,
                        kind: ChangeKind::Modified,
                        saved_bytes: saved,
                    });
                    out.push(ChangeHunk {
                        offset: at,
                        len: right_len,
                        kind: ChangeKind::Modified,
                        saved_bytes: right_saved,
                    });
                }
                ChangeKind::Inserted => {
                    out.push(ChangeHunk {
                        offset: hunk.offset,
                        len: left_len,
                        kind: ChangeKind::Inserted,
                        saved_bytes: Vec::new(),
                    });
                    out.push(ChangeHunk {
                        offset: at,
                        len: right_len,
                        kind: ChangeKind::Inserted,
                        saved_bytes: Vec::new(),
                    });
                }
                ChangeKind::Deleted => out.push(hunk),
            }
        } else {
            out.push(hunk);
        }
    }
    out
}

fn reconcile_saved_and_current(pos: usize, saved: &[u8], current: &[u8]) -> Vec<ChangeHunk> {
    let prefix = saved.iter().zip(current.iter()).take_while(|(a, b)| a == b).count();
    let cur_offset = pos + prefix;
    let saved_tail = &saved[prefix..];
    let current_tail = &current[prefix..];

    let suffix = saved_tail.iter().rev().zip(current_tail.iter().rev()).take_while(|(a, b)| a == b).count();

    let rem_saved = &saved_tail[..saved_tail.len() - suffix];
    let rem_cur = &current_tail[..current_tail.len() - suffix];

    let mut emitted = Vec::new();
    if rem_saved.is_empty() && rem_cur.is_empty() {
        return emitted;
    }
    if rem_saved.is_empty() {
        emitted.push(ChangeHunk {
            offset: cur_offset,
            len: rem_cur.len(),
            kind: ChangeKind::Inserted,
            saved_bytes: Vec::new(),
        });
        return emitted;
    }
    if rem_cur.is_empty() {
        emitted.push(ChangeHunk {
            offset: cur_offset,
            len: 0,
            kind: ChangeKind::Deleted,
            saved_bytes: rem_saved.to_vec(),
        });
        return emitted;
    }

    let common = rem_saved.len().min(rem_cur.len());
    let mut i = 0;
    while i < common {
        if rem_saved[i] == rem_cur[i] {
            i += 1;
            continue;
        }
        let run_start = i;
        while i < common && rem_saved[i] != rem_cur[i] {
            i += 1;
        }
        emitted.push(ChangeHunk {
            offset: cur_offset + run_start,
            len: i - run_start,
            kind: ChangeKind::Modified,
            saved_bytes: rem_saved[run_start..i].to_vec(),
        });
    }

    if rem_cur.len() > common {
        emitted.push(ChangeHunk {
            offset: cur_offset + common,
            len: rem_cur.len() - common,
            kind: ChangeKind::Inserted,
            saved_bytes: Vec::new(),
        });
    }
    if rem_saved.len() > common {
        emitted.push(ChangeHunk {
            offset: cur_offset + common,
            len: 0,
            kind: ChangeKind::Deleted,
            saved_bytes: rem_saved[common..].to_vec(),
        });
    }

    emitted
}

fn push_normalized_hunk(out: &mut Vec<ChangeHunk>, hunk: ChangeHunk, read_after: &impl Fn(usize, usize) -> Vec<u8>) {
    if hunk.len == 0 && hunk.saved_bytes.is_empty() {
        return;
    }
    if let Some(prev) = out.last() {
        if prev.kind == ChangeKind::Inserted && hunk.kind == ChangeKind::Deleted && prev.end() == hunk.offset {
            let prev = out.pop().expect("checked non-empty");
            let current = read_after(prev.offset, prev.end());
            for reconciled in reconcile_saved_and_current(prev.offset, &hunk.saved_bytes, &current) {
                push_coalesced(out, reconciled);
            }
            return;
        }
        if prev.kind == ChangeKind::Deleted && hunk.kind == ChangeKind::Inserted && prev.offset == hunk.offset {
            let prev = out.pop().expect("checked non-empty");
            let current = read_after(hunk.offset, hunk.end());
            for reconciled in reconcile_saved_and_current(hunk.offset, &prev.saved_bytes, &current) {
                push_coalesced(out, reconciled);
            }
            return;
        }
    }
    push_coalesced(out, hunk);
}

fn push_coalesced(out: &mut Vec<ChangeHunk>, hunk: ChangeHunk) {
    if hunk.len == 0 && hunk.saved_bytes.is_empty() {
        return;
    }
    if let Some(prev) = out.last_mut()
        && prev.kind == hunk.kind
        && prev.end() == hunk.offset
    {
        match prev.kind {
            ChangeKind::Modified => {
                prev.len += hunk.len;
                prev.saved_bytes.extend_from_slice(&hunk.saved_bytes);
                return;
            }
            ChangeKind::Inserted => {
                prev.len += hunk.len;
                return;
            }
            ChangeKind::Deleted => {
                prev.saved_bytes.extend_from_slice(&hunk.saved_bytes);
                return;
            }
        }
    }
    out.push(hunk);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reconstruct_saved(current: &[u8], changes: &UnsavedChanges) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cur = 0usize;
        for h in changes.hunks() {
            assert!(h.offset >= cur, "hunk offset {} < cursor {}", h.offset, cur);
            if h.offset > cur {
                out.extend_from_slice(&current[cur..h.offset]);
                cur = h.offset;
            }
            match h.kind {
                ChangeKind::Modified => {
                    out.extend_from_slice(&h.saved_bytes);
                    cur = h.end();
                }
                ChangeKind::Inserted => {
                    cur = h.end();
                }
                ChangeKind::Deleted => {
                    out.extend_from_slice(&h.saved_bytes);
                }
            }
        }
        if cur < current.len() {
            out.extend_from_slice(&current[cur..]);
        }
        out
    }

    fn assert_canonical_invariants(current: &[u8], changes: &UnsavedChanges, expected_saved: &[u8]) {
        for h in changes.hunks() {
            match h.kind {
                ChangeKind::Modified => {
                    assert!(h.len > 0, "Modified hunk must have len > 0");
                    assert_eq!(h.saved_bytes.len(), h.len, "Modified saved_bytes len mismatch");
                    assert!(h.end() <= current.len(), "Modified hunk out of bounds");
                    for i in 0..h.len {
                        assert_ne!(
                            h.saved_bytes[i],
                            current[h.offset + i],
                            "Modified hunk must not contain unchanged byte at offset {}",
                            h.offset + i
                        );
                    }
                }
                ChangeKind::Inserted => {
                    assert!(h.len > 0, "Inserted hunk must have len > 0");
                    assert!(h.saved_bytes.is_empty(), "Inserted hunk must have empty saved_bytes");
                    assert!(h.end() <= current.len(), "Inserted hunk out of bounds");
                }
                ChangeKind::Deleted => {
                    assert_eq!(h.len, 0, "Deleted hunk must have len == 0");
                    assert!(!h.saved_bytes.is_empty(), "Deleted hunk must have non-empty saved_bytes");
                    assert!(h.offset <= current.len(), "Deleted hunk out of bounds");
                }
            }
        }

        for pair in changes.hunks().windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            assert!(a.end() <= b.offset, "hunks out of order or overlapping: {:?} then {:?}", a, b);
            if a.end() == b.offset {
                assert_ne!(a.kind, b.kind, "adjacent same-kind hunks not coalesced: {:?} then {:?}", a, b);
                assert!(
                    !matches!(
                        (a.kind, b.kind),
                        (ChangeKind::Inserted, ChangeKind::Deleted) | (ChangeKind::Deleted, ChangeKind::Inserted)
                    ),
                    "touching Inserted and Deleted hunks should reconcile: {:?} then {:?}",
                    a,
                    b
                );
            }
            if a.offset == b.offset {
                assert_eq!(a.kind, ChangeKind::Deleted, "at identical offset, Deleted must come first");
                assert_ne!(b.kind, ChangeKind::Deleted, "two Deleted hunks at same offset must coalesce");
            }
        }

        assert_eq!(
            reconstruct_saved(current, changes),
            expected_saved,
            "saved buffer reconstruction mismatch; hunks={:?}",
            changes.hunks()
        );
    }

    fn apply_buf_and_changes(buf: &mut Vec<u8>, changes: &mut UnsavedChanges, offset: usize, old_len: usize, new_bytes: &[u8]) {
        changes.apply_edit(buf, offset, old_len, new_bytes);
        let pos = offset.min(buf.len());
        let end = offset.saturating_add(old_len).min(buf.len()).max(pos);
        buf.splice(pos..end, new_bytes.iter().copied());
    }

    #[test]
    fn test_overwrite_coalescing_and_restore_to_saved_clears() {
        let saved = b"ABCDEF".to_vec();
        let mut buf = saved.clone();
        let mut changes = UnsavedChanges::new();

        // Overwrite bytes 1, 2, 3 one by one -> coalesces into single Modified(1..4)
        apply_buf_and_changes(&mut buf, &mut changes, 1, 1, b"b");
        assert_canonical_invariants(&buf, &changes, &saved);
        apply_buf_and_changes(&mut buf, &mut changes, 3, 1, b"d");
        assert_canonical_invariants(&buf, &changes, &saved);
        apply_buf_and_changes(&mut buf, &mut changes, 2, 1, b"c");
        assert_canonical_invariants(&buf, &changes, &saved);
        assert_eq!(
            changes.hunks(),
            &[ChangeHunk {
                offset: 1,
                len: 3,
                kind: ChangeKind::Modified,
                saved_bytes: b"BCD".to_vec(),
            }]
        );

        // Restore middle byte (offset 2 -> 'C') -> splits into two Modified hunks
        apply_buf_and_changes(&mut buf, &mut changes, 2, 1, b"C");
        assert_canonical_invariants(&buf, &changes, &saved);
        assert_eq!(
            changes.hunks(),
            &[
                ChangeHunk {
                    offset: 1,
                    len: 1,
                    kind: ChangeKind::Modified,
                    saved_bytes: b"B".to_vec(),
                },
                ChangeHunk {
                    offset: 3,
                    len: 1,
                    kind: ChangeKind::Modified,
                    saved_bytes: b"D".to_vec(),
                },
            ]
        );

        // Restore remaining bytes -> completely clean
        apply_buf_and_changes(&mut buf, &mut changes, 1, 1, b"B");
        apply_buf_and_changes(&mut buf, &mut changes, 3, 1, b"D");
        assert_canonical_invariants(&buf, &changes, &saved);
        assert!(changes.is_empty());
    }

    #[test]
    fn test_insert_at_start_middle_end_and_shift_downstream_hunks() {
        let saved = b"hello world".to_vec();
        let mut buf = saved.clone();
        let mut changes = UnsavedChanges::new();

        // Modify "world" at offset 6..11
        apply_buf_and_changes(&mut buf, &mut changes, 6, 5, b"WORLD");
        assert_canonical_invariants(&buf, &changes, &saved);

        // Insert "XX" at start (offset 0) -> only 0..2 is Inserted, downstream Modified shifts to 8..13
        apply_buf_and_changes(&mut buf, &mut changes, 0, 0, b"XX");
        assert_canonical_invariants(&buf, &changes, &saved);
        assert_eq!(changes.byte_change_kind(0), Some(ChangeKind::Inserted));
        assert_eq!(changes.byte_change_kind(1), Some(ChangeKind::Inserted));
        assert_eq!(changes.byte_change_kind(2), None); // original 'h' is still clean!
        assert_eq!(changes.byte_change_kind(8), Some(ChangeKind::Modified));

        // Insert "Y" in the middle of the Modified hunk (at offset 10)
        apply_buf_and_changes(&mut buf, &mut changes, 10, 0, b"Y");
        assert_canonical_invariants(&buf, &changes, &saved);
        assert_eq!(changes.byte_change_kind(9), Some(ChangeKind::Modified));
        assert_eq!(changes.byte_change_kind(10), Some(ChangeKind::Inserted));
        assert_eq!(changes.byte_change_kind(11), Some(ChangeKind::Modified));

        // Insert "!" at EOF
        let eof = buf.len();
        apply_buf_and_changes(&mut buf, &mut changes, eof, 0, b"!");
        assert_canonical_invariants(&buf, &changes, &saved);
        assert_eq!(changes.byte_change_kind(buf.len() - 1), Some(ChangeKind::Inserted));
    }

    #[test]
    fn test_insert_adjacent_to_modified_keeps_kinds_distinct() {
        let saved = b"ABCD".to_vec();
        let mut buf = saved.clone();
        let mut changes = UnsavedChanges::new();

        apply_buf_and_changes(&mut buf, &mut changes, 1, 2, b"xy");
        assert_canonical_invariants(&buf, &changes, &saved);

        // Insert right before Modified(1..3)
        apply_buf_and_changes(&mut buf, &mut changes, 1, 0, b"1");
        assert_canonical_invariants(&buf, &changes, &saved);
        // Insert right after Modified(2..4)
        apply_buf_and_changes(&mut buf, &mut changes, 4, 0, b"2");
        assert_canonical_invariants(&buf, &changes, &saved);

        assert_eq!(
            changes.hunks(),
            &[
                ChangeHunk {
                    offset: 1,
                    len: 1,
                    kind: ChangeKind::Inserted,
                    saved_bytes: Vec::new(),
                },
                ChangeHunk {
                    offset: 2,
                    len: 2,
                    kind: ChangeKind::Modified,
                    saved_bytes: b"BC".to_vec(),
                },
                ChangeHunk {
                    offset: 4,
                    len: 1,
                    kind: ChangeKind::Inserted,
                    saved_bytes: Vec::new(),
                },
            ]
        );
    }

    #[test]
    fn test_delete_start_middle_end_consecutive_and_entire_file() {
        let saved = b"01234567".to_vec();
        let mut buf = saved.clone();
        let mut changes = UnsavedChanges::new();

        // Delete at start
        apply_buf_and_changes(&mut buf, &mut changes, 0, 1, b"");
        assert_canonical_invariants(&buf, &changes, &saved);
        assert_eq!(changes.deletion_at(0), Some(b"0".as_slice()));

        // Consecutive forward delete at 0
        apply_buf_and_changes(&mut buf, &mut changes, 0, 1, b"");
        assert_canonical_invariants(&buf, &changes, &saved);
        assert_eq!(changes.deletion_at(0), Some(b"01".as_slice()));

        // Consecutive backward deletes in middle (buf is now "234567"): delete '5' then '4'
        apply_buf_and_changes(&mut buf, &mut changes, 3, 1, b""); // deletes '5'
        apply_buf_and_changes(&mut buf, &mut changes, 2, 1, b""); // deletes '4' -> buf "2367"
        assert_canonical_invariants(&buf, &changes, &saved);
        assert_eq!(changes.deletion_at(2), Some(b"45".as_slice()));

        // Delete at EOF
        let last = buf.len() - 1;
        apply_buf_and_changes(&mut buf, &mut changes, last, 1, b"");
        assert_canonical_invariants(&buf, &changes, &saved);
        assert_eq!(changes.deletion_at(buf.len()), Some(b"7".as_slice()));

        // Delete remaining bytes until empty file
        let rem = buf.len();
        apply_buf_and_changes(&mut buf, &mut changes, 0, rem, b"");
        assert_canonical_invariants(&buf, &changes, &saved);
        assert!(buf.is_empty());
        assert_eq!(changes.deletion_at(0), Some(saved.as_slice()));

        // Re-inserting original bytes clears deletion completely
        apply_buf_and_changes(&mut buf, &mut changes, 0, 0, &saved);
        assert_canonical_invariants(&buf, &changes, &saved);
        assert!(changes.is_empty());
    }

    #[test]
    fn test_overwrite_adjacent_to_deletion_keeps_deletion_stationary() {
        let saved = b"ABCDE".to_vec();
        let mut buf = saved.clone();
        let mut changes = UnsavedChanges::new();

        // Delete 'C' at offset 2 -> buf = "ABDE", Deleted(2, "C")
        apply_buf_and_changes(&mut buf, &mut changes, 2, 1, b"");
        assert_canonical_invariants(&buf, &changes, &saved);

        // Overwrite 'D' at offset 2 (right after Deleted(2)) -> Deleted(2) MUST stay before Modified(2..3)
        apply_buf_and_changes(&mut buf, &mut changes, 2, 1, b"d");
        assert_canonical_invariants(&buf, &changes, &saved);
        assert_eq!(
            changes.hunks(),
            &[
                ChangeHunk {
                    offset: 2,
                    len: 0,
                    kind: ChangeKind::Deleted,
                    saved_bytes: b"C".to_vec(),
                },
                ChangeHunk {
                    offset: 2,
                    len: 1,
                    kind: ChangeKind::Modified,
                    saved_bytes: b"D".to_vec(),
                },
            ]
        );

        // Overwrite 'B' at offset 1 (right before Deleted(2)) -> Deleted(2) MUST stay at offset 2
        apply_buf_and_changes(&mut buf, &mut changes, 1, 1, b"b");
        assert_canonical_invariants(&buf, &changes, &saved);
        assert_eq!(
            changes.hunks(),
            &[
                ChangeHunk {
                    offset: 1,
                    len: 1,
                    kind: ChangeKind::Modified,
                    saved_bytes: b"B".to_vec(),
                },
                ChangeHunk {
                    offset: 2,
                    len: 0,
                    kind: ChangeKind::Deleted,
                    saved_bytes: b"C".to_vec(),
                },
                ChangeHunk {
                    offset: 2,
                    len: 1,
                    kind: ChangeKind::Modified,
                    saved_bytes: b"D".to_vec(),
                },
            ]
        );
    }

    #[test]
    fn test_replace_shorter_and_longer_ranges() {
        let saved = b"0123456789".to_vec();

        // Replace 2 bytes with 4 bytes -> Modified(2) + Inserted(2)
        let mut buf1 = saved.clone();
        let mut ch1 = UnsavedChanges::new();
        apply_buf_and_changes(&mut buf1, &mut ch1, 2, 2, b"WXYZ");
        assert_canonical_invariants(&buf1, &ch1, &saved);
        assert_eq!(
            ch1.hunks(),
            &[
                ChangeHunk {
                    offset: 2,
                    len: 2,
                    kind: ChangeKind::Modified,
                    saved_bytes: b"23".to_vec(),
                },
                ChangeHunk {
                    offset: 4,
                    len: 2,
                    kind: ChangeKind::Inserted,
                    saved_bytes: Vec::new(),
                },
            ]
        );

        // Replace 4 bytes with 2 bytes -> Modified(2) + Deleted(2)
        let mut buf2 = saved.clone();
        let mut ch2 = UnsavedChanges::new();
        apply_buf_and_changes(&mut buf2, &mut ch2, 2, 4, b"XY");
        assert_canonical_invariants(&buf2, &ch2, &saved);
        assert_eq!(
            ch2.hunks(),
            &[
                ChangeHunk {
                    offset: 2,
                    len: 2,
                    kind: ChangeKind::Modified,
                    saved_bytes: b"23".to_vec(),
                },
                ChangeHunk {
                    offset: 4,
                    len: 0,
                    kind: ChangeKind::Deleted,
                    saved_bytes: b"45".to_vec(),
                },
            ]
        );
    }

    #[test]
    fn test_row_gutter_kind_precedence_and_end_deletion_flag() {
        let saved = b"0123456789ABCDEF".to_vec();
        let mut buf = saved.clone();
        let mut changes = UnsavedChanges::new();

        // Deleted at end of row 0 (offset 8) when row 0 is 0..8 and row 1 is 8..16
        apply_buf_and_changes(&mut buf, &mut changes, 8, 1, b"");
        assert_canonical_invariants(&buf, &changes, &saved);
        assert_eq!(changes.row_gutter_kind(0, 8, false), None);
        assert_eq!(changes.row_gutter_kind(8, 15, true), Some(ChangeKind::Deleted));

        // Insert at offset 2 -> row 0 has Inserted
        apply_buf_and_changes(&mut buf, &mut changes, 2, 0, b"i");
        assert_canonical_invariants(&buf, &changes, &saved);
        assert_eq!(changes.row_gutter_kind(0, 8, false), Some(ChangeKind::Inserted));

        // Inserted + Deleted on same row -> Modified precedence
        apply_buf_and_changes(&mut buf, &mut changes, 5, 1, b"");
        assert_canonical_invariants(&buf, &changes, &saved);
        assert_eq!(changes.row_gutter_kind(0, 8, false), Some(ChangeKind::Modified));

        // EOF deletion on last row includes end_deletion
        let last = buf.len() - 1;
        apply_buf_and_changes(&mut buf, &mut changes, last, 1, b"");
        assert_canonical_invariants(&buf, &changes, &saved);
        assert_eq!(changes.row_gutter_kind(8, buf.len(), true), Some(ChangeKind::Deleted));
    }

    #[test]
    fn test_cursor_change_hint_and_summary_and_navigation() {
        let saved = b"ABCDEFGH".to_vec();
        let mut buf = saved.clone();
        let mut changes = UnsavedChanges::new();

        // Modify byte 1 ('B' -> 'b')
        apply_buf_and_changes(&mut buf, &mut changes, 1, 1, b"b");
        // Insert byte at 4 ('X') -> buf "AbCDXEFGH"
        apply_buf_and_changes(&mut buf, &mut changes, 4, 0, b"X");
        // Delete byte at 8 ('H') -> buf "AbCDXEFG", Deleted(8, "H")
        apply_buf_and_changes(&mut buf, &mut changes, 8, 1, b"");
        assert_canonical_invariants(&buf, &changes, &saved);

        assert_eq!(
            changes.cursor_change_hint(1, 1, &buf),
            Some(CursorChangeHint::Modified { saved_bytes: b"B".to_vec() })
        );
        assert_eq!(
            changes.cursor_change_hint(0, 4, &buf),
            Some(CursorChangeHint::Modified { saved_bytes: b"ABCD".to_vec() })
        );
        assert_eq!(changes.cursor_change_hint(4, 1, &buf), Some(CursorChangeHint::Inserted));
        assert_eq!(
            changes.cursor_change_hint(8, 1, &buf),
            Some(CursorChangeHint::Deleted { saved_bytes: b"H".to_vec() })
        );
        // Clean byte immediately adjacent to EOF deletion reports deletion hint
        assert_eq!(
            changes.cursor_change_hint(7, 1, &buf),
            Some(CursorChangeHint::Deleted { saved_bytes: b"H".to_vec() })
        );
        assert_eq!(changes.cursor_change_hint(0, 1, &buf), None);

        let summary = changes.summary();
        assert_eq!(
            summary,
            UnsavedChangeSummary {
                hunk_count: 3,
                cluster_count: 3,
                modified_bytes: 1,
                inserted_bytes: 1,
                deleted_bytes: 1,
            }
        );

        let n = buf.len();
        assert_eq!(changes.next_change_offset(0, n), Some(1));
        assert_eq!(changes.next_change_offset(1, n), Some(4));
        assert_eq!(changes.next_change_offset(4, n), Some(7));
        assert_eq!(changes.next_change_offset(7, n), Some(1)); // wraps around

        assert_eq!(changes.prev_change_offset(0, n), Some(7)); // wraps around
        assert_eq!(changes.prev_change_offset(7, n), Some(4));
        assert_eq!(changes.prev_change_offset(4, n), Some(1));
        assert_eq!(changes.prev_change_offset(1, n), Some(7));
    }

    #[test]
    fn test_deterministic_fuzz_canonical_invariants_and_queries() {
        let saved = b"0123456789ABCDEF".to_vec();
        let mut buf = saved.clone();
        let mut changes = UnsavedChanges::new();
        let mut seed = 0xD1B5_4A32_D192_ED03u64;
        let mut next_rand = || -> usize {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as usize
        };

        for step in 0..200 {
            let cur_len = buf.len();
            let pos = if cur_len == 0 { 0 } else { next_rand() % (cur_len + 1) };
            let old_len = if pos >= cur_len { 0 } else { (next_rand() % 5).min(cur_len - pos) };
            let new_len = next_rand() % 5;
            let new_bytes: Vec<u8> = (0..new_len)
                .map(|k| {
                    if next_rand().is_multiple_of(3) && !saved.is_empty() {
                        saved[(pos + k) % saved.len()]
                    } else {
                        ((step + k) as u8).wrapping_mul(19).wrapping_add(b'!')
                    }
                })
                .collect();

            apply_buf_and_changes(&mut buf, &mut changes, pos, old_len, &new_bytes);
            assert_canonical_invariants(&buf, &changes, &saved);

            // Brute-force check `hunks_for_range`, `byte_change_kind`, and `deletion_at`
            for s in 0..=buf.len() {
                for e in s..=buf.len() {
                    for include_end in [false, true] {
                        let expected: Vec<_> = changes
                            .hunks()
                            .iter()
                            .filter(|h| {
                                if h.len == 0 {
                                    if include_end {
                                        h.offset >= s && h.offset <= e
                                    } else {
                                        h.offset >= s && h.offset < e
                                    }
                                } else {
                                    h.offset < e && h.end() > s
                                }
                            })
                            .cloned()
                            .collect();
                        assert_eq!(
                            changes.hunks_for_range(s, e, include_end),
                            expected.as_slice(),
                            "hunks_for_range({s}, {e}, {include_end}) mismatch at step {step}"
                        );
                    }
                }
                assert_eq!(
                    changes.byte_change_kind(s),
                    changes.hunks().iter().find(|h| h.len > 0 && h.offset <= s && s < h.end()).map(|h| h.kind)
                );
                assert_eq!(
                    changes.deletion_at(s),
                    changes
                        .hunks()
                        .iter()
                        .find(|h| h.kind == ChangeKind::Deleted && h.offset == s)
                        .map(|h| h.saved_bytes.as_slice())
                );
            }
        }
    }
}
