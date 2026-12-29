use crate::core::address_map::AddressMap;
use crate::core::bookmark::BookmarkStore;
use crate::core::buffer::Buffer;
use crate::core::changes::UnsavedChanges;
use crate::core::command::{DocumentEdit, EditDelta};
use crate::core::format::{FileFormat, HexFormatOptions};
use crate::core::history::History;
use crate::core::layout::CustomLayoutRules;
use crate::core::structure::protobuf::ProtobufParseConfig;
use crate::core::structure::{KsyDefinition, ParseResult};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use crate::core::bookmark::FoldedBookmarkSummary;

/// Active mutually-exclusive structure schema attached to a [`Document`].
#[derive(Clone, Debug)]
pub enum StructureSchema {
    Kaitai(Arc<KsyDefinition>),
    Protobuf(Arc<ProtobufParseConfig>),
}

/// Encapsulates metadata, annotations, structural analysis results,
/// and formatting configuration associated with a [`Document`].
#[derive(Debug, Clone, Default)]
pub struct DocumentMetadata {
    pub bookmarks: BookmarkStore,
    pub custom_layout: CustomLayoutRules,
    pub structure_schema: Option<StructureSchema>,
    pub parse_result: Option<Arc<ParseResult>>,
    /// Monotonically increasing version counter used to invalidate derived layout caches.
    pub layout_version: usize,
}

impl DocumentMetadata {
    /// Returns the attached Kaitai Struct definition if one is active.
    pub fn ksy_definition(&self) -> Option<Arc<KsyDefinition>> {
        match &self.structure_schema {
            Some(StructureSchema::Kaitai(ksy)) => Some(Arc::clone(ksy)),
            _ => None,
        }
    }

    /// Returns the attached Protobuf parse configuration if one is active.
    pub fn protobuf_config(&self) -> Option<Arc<ProtobufParseConfig>> {
        match &self.structure_schema {
            Some(StructureSchema::Protobuf(cfg)) => Some(Arc::clone(cfg)),
            _ => None,
        }
    }

    /// Increments the layout version counter.
    #[inline]
    pub fn bump_layout_version(&mut self) {
        self.layout_version = self.layout_version.wrapping_add(1);
    }
}

/// Pure helper calculating shifted offset after byte range replacement.
#[inline]
pub fn shift_offset_after_edit(offset: usize, start: usize, old_len: usize, new_len: usize) -> usize {
    let old_end = start.saturating_add(old_len);
    if old_len == 0 {
        if offset >= start { offset.saturating_add(new_len) } else { offset }
    } else if offset <= start {
        offset
    } else if offset >= old_end {
        if new_len >= old_len {
            offset.saturating_add(new_len - old_len)
        } else {
            offset.saturating_sub(old_len - new_len)
        }
    } else {
        start.saturating_add(new_len)
    }
}

/// Represents a document processing unit that bundles a file buffer, edit history, and metadata.
///
/// Byte and history mutations must go through [`Self::apply_edit`], [`Self::undo`],
/// [`Self::redo`], or [`Self::replace_bytes`] so `read_only`, `changes`, `address_map`,
/// `bookmarks`, `custom_layout`, and `layout_version` invariants stay synchronized.
pub struct Document {
    pub path: PathBuf,
    buffer: Buffer,
    history: History,
    changes: UnsavedChanges,
    last_saved_version: usize,
    read_only: bool,
    backed_by_file: bool,
    pub address_map: AddressMap,
    pub format: FileFormat,
    pub format_options: HexFormatOptions,
    pub metadata: DocumentMetadata,
}

impl Document {
    pub fn new(path: PathBuf, buffer: Buffer) -> Self {
        Self {
            path,
            buffer,
            history: History::new(),
            changes: UnsavedChanges::new(),
            last_saved_version: 0,
            read_only: false,
            backed_by_file: false,
            address_map: AddressMap::default(),
            format: FileFormat::Binary,
            format_options: HexFormatOptions::default(),
            metadata: DocumentMetadata::default(),
        }
    }

    /// Creates a document that starts in read-only mode.
    pub fn new_read_only(path: PathBuf, buffer: Buffer) -> Self {
        let mut document = Self::new(path, buffer);
        document.read_only = true;
        document
    }

    /// Sets the file format for this document and returns self.
    pub fn with_format(mut self, format: FileFormat) -> Self {
        self.format = format;
        self
    }

    /// Sets the preserved export format options for this document and returns self.
    pub fn with_format_options(mut self, format_options: HexFormatOptions) -> Self {
        self.format_options = format_options;
        self
    }

    /// Sets the address map for this document and returns self.
    pub fn with_address_map(mut self, address_map: AddressMap) -> Self {
        self.address_map = address_map;
        self
    }

    /// Returns the base address of the document.
    pub fn base_address(&self) -> usize {
        self.address_map.base_address()
    }

    /// Converts a linear buffer offset to its physical memory address.
    pub fn offset_to_address(&self, offset: usize) -> usize {
        self.address_map.offset_to_address(offset)
    }

    /// Converts a physical memory address to a linear buffer offset.
    pub fn address_to_offset(&self, address: usize) -> Option<usize> {
        self.address_map.address_to_offset(address)
    }

    /// Returns the maximum contiguous slice of bytes starting at `offset` up to `count` bytes.
    ///
    /// If `address_map` defines memory segments, the returned slice will not exceed the current
    /// segment's boundary, ensuring that unmapped address gaps are not bridged.
    pub fn read_contiguous_bytes(&self, offset: usize, count: usize) -> &[u8] {
        let data = self.buffer.data();
        if offset >= data.len() || count == 0 {
            return &[];
        }

        let max_end = if self.address_map.segments.is_empty() {
            data.len()
        } else {
            match self.address_map.segment_at_offset(offset) {
                Some(seg) => seg.end_buffer_offset(),
                None => return &[],
            }
        };

        let end = offset.saturating_add(count).min(max_end).min(data.len());
        if offset < end { &data[offset..end] } else { &[] }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns a reference to the underlying buffer.
    pub fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    /// Returns the length of the document buffer in bytes.
    pub fn len(&self) -> usize {
        self.buffer.len()
    }

    /// Returns true if the document buffer is empty.
    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }

    /// Returns a slice of the document's byte data.
    #[cfg(test)]
    pub fn data(&self) -> &[u8] {
        self.buffer.data()
    }

    /// Returns a reference to the document's edit history.
    pub fn history(&self) -> &History {
        &self.history
    }

    /// Changes the file path used by subsequent save operations.
    pub fn set_path(&mut self, path: PathBuf) {
        self.path = path;
    }

    /// Atomically replaces bytes, adjusting address map and layout metadata.
    /// Does nothing and returns false if the document is read-only.
    #[cfg(test)]
    pub fn replace_bytes(&mut self, offset: usize, old_len: usize, new_bytes: &[u8]) -> bool {
        if self.read_only {
            return false;
        }
        Self::replace_bytes_inner(
            &mut self.buffer,
            &mut self.changes,
            &mut self.address_map,
            &mut self.metadata,
            offset,
            old_len,
            new_bytes,
        );
        true
    }

    /// Returns true if the current undo-history state differs from the last-saved state ID.
    ///
    /// Note: unlike [`Self::has_unsaved_changes`] (which compares actual byte diffs against the
    /// last-saved snapshot), this tracks whether the history pointer has returned to the exact
    /// saved revision.
    pub fn is_dirty(&self) -> bool {
        self.history.state_id() != self.last_saved_version
    }

    /// Returns tracked sparse unsaved changes relative to the last-saved buffer.
    pub fn unsaved_changes(&self) -> &UnsavedChanges {
        &self.changes
    }

    /// Returns true if any unsaved byte differences exist relative to the last-saved buffer.
    pub fn has_unsaved_changes(&self) -> bool {
        !self.changes.is_empty()
    }

    /// Returns whether editing and normal saves are currently disabled.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Changes whether the document accepts edits and normal saves.
    pub fn set_read_only(&mut self, read_only: bool) {
        self.read_only = read_only;
    }

    /// Toggles read-only mode and returns the new state.
    pub fn toggle_read_only(&mut self) -> bool {
        self.read_only = !self.read_only;
        self.read_only
    }

    /// Returns whether this document is backed by a file on disk (used for automatic bookmark persistence).
    pub fn is_backed_by_file(&self) -> bool {
        self.backed_by_file
    }

    /// Updates whether this document is backed by a file on disk.
    pub fn set_backed_by_file(&mut self, backed_by_file: bool) {
        self.backed_by_file = backed_by_file;
    }

    /// Marks the document as saved, updating the last saved version and clearing tracked unsaved changes.
    pub fn mark_as_saved(&mut self) {
        self.last_saved_version = self.history.state_id();
        self.changes.clear();
    }

    /// Returns the current layout version of the document.
    pub fn layout_version(&self) -> usize {
        self.metadata.layout_version
    }

    /// Increments the layout version, invalidating any cached line maps.
    pub fn bump_layout_version(&mut self) {
        self.metadata.bump_layout_version();
    }

    /// Applies a raw byte replacement without checking `read_only`, returning the new buffer length.
    fn replace_bytes_inner(
        buffer: &mut Buffer,
        changes: &mut UnsavedChanges,
        address_map: &mut AddressMap,
        metadata: &mut DocumentMetadata,
        offset: usize,
        old_len: usize,
        new_bytes: &[u8],
    ) -> usize {
        changes.apply_edit(buffer.data(), offset, old_len, new_bytes);
        let new_len = new_bytes.len();
        buffer.replace_range(offset..offset.saturating_add(old_len), new_bytes);
        address_map.adjust_after_edit(offset, old_len, new_len);
        let shift = |o: usize| shift_offset_after_edit(o, offset, old_len, new_len);
        metadata.bump_layout_version();
        metadata.custom_layout.adjust_after_edit(offset, old_len, new_len, shift);
        metadata.bookmarks.adjust_after_edit(offset, old_len, new_len, shift);
        buffer.len()
    }

    /// Applies an edit to the document, recording it in history if it modified any bytes.
    pub fn apply_edit(&mut self, edit: DocumentEdit) -> Option<EditDelta> {
        if self.read_only || edit.is_noop() {
            return None;
        }
        let delta = edit.apply_with(self.buffer.len(), |offset, old_len, new_bytes| {
            Self::replace_bytes_inner(
                &mut self.buffer,
                &mut self.changes,
                &mut self.address_map,
                &mut self.metadata,
                offset,
                old_len,
                new_bytes,
            )
        })?;
        self.history.push(edit);
        Some(delta)
    }

    /// Undoes the last edit in history, reverting the document modification.
    pub fn undo(&mut self) -> Option<EditDelta> {
        if self.read_only {
            return None;
        }
        let edit = self.history.peek_undo()?;
        let delta = edit.revert_with(self.buffer.len(), |offset, old_len, new_bytes| {
            Self::replace_bytes_inner(
                &mut self.buffer,
                &mut self.changes,
                &mut self.address_map,
                &mut self.metadata,
                offset,
                old_len,
                new_bytes,
            )
        })?;
        self.history.commit_undo();
        Some(delta)
    }

    /// Redoes the last undone edit in history, re-applying the modification.
    pub fn redo(&mut self) -> Option<EditDelta> {
        if self.read_only {
            return None;
        }
        let edit = self.history.peek_redo()?;
        let delta = edit.apply_with(self.buffer.len(), |offset, old_len, new_bytes| {
            Self::replace_bytes_inner(
                &mut self.buffer,
                &mut self.changes,
                &mut self.address_map,
                &mut self.metadata,
                offset,
                old_len,
                new_bytes,
            )
        })?;
        self.history.commit_redo();
        Some(delta)
    }

    /// Returns whether an undo operation is available.
    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    /// Returns whether a redo operation is available.
    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Computes the active folded regions (as a start -> end map).
    ///
    /// Hidden bookmarks and unbookmarked gaps (when `hide_unbookmarked` is enabled)
    /// are calculated as separate, non-overlapping folded intervals.
    pub fn computed_folded_regions(&self) -> Arc<BTreeMap<usize, usize>> {
        self.metadata.bookmarks.computed_folded_regions(self.buffer.len())
    }

    /// Returns true if any bookmark folding mode is active.
    #[inline]
    pub fn has_folded_regions(&self) -> bool {
        self.metadata.bookmarks.has_folded_regions()
    }

    /// Returns summary details for a folded region starting at `offset`.
    pub fn fold_bookmark_summary_at(&self, offset: usize) -> Option<FoldedBookmarkSummary> {
        self.metadata.bookmarks.fold_bookmark_summary_at(offset, self.buffer.len())
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        let old_schema = self.metadata.structure_schema.take();
        let old_parse_result = self.metadata.parse_result.take();
        if old_schema.is_some() || old_parse_result.is_some() {
            crate::core::dealloc::discard_in_background((old_schema, old_parse_result));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::command::{DocumentEdit, EditDelta};

    #[test]
    fn test_is_dirty() {
        let mut doc = Document::new(PathBuf::from("test"), Buffer::new(b"ab".to_vec()));

        // Initially clean
        assert!(!doc.is_dirty());

        // Modify document
        doc.apply_edit(DocumentEdit::replace(0, b"a".to_vec(), b"A".to_vec())).expect("edit 1");
        assert!(doc.is_dirty());

        // Save
        doc.mark_as_saved();
        assert!(!doc.is_dirty());

        // Modify again
        doc.apply_edit(DocumentEdit::replace(1, b"b".to_vec(), b"B".to_vec())).expect("edit 2");
        assert!(doc.is_dirty());

        // Undo returns to saved state
        doc.undo().expect("undo");
        assert!(!doc.is_dirty());
    }

    #[test]
    fn test_read_only_state() {
        let mut doc = Document::new_read_only(PathBuf::from("test"), Buffer::empty());
        assert!(doc.is_read_only());

        doc.set_read_only(false);
        assert!(!doc.is_read_only());
        assert!(doc.toggle_read_only());
        assert!(doc.is_read_only());
    }

    #[test]
    fn test_backed_by_file_default_and_setter() {
        let mut doc = Document::new(PathBuf::from("Untitled-1.bin"), Buffer::empty());
        assert!(!doc.is_backed_by_file());
        doc.set_backed_by_file(true);
        assert!(doc.is_backed_by_file());

        let ro_doc = Document::new_read_only(PathBuf::from("test.bin"), Buffer::empty());
        assert!(!ro_doc.is_backed_by_file());
    }

    #[test]
    fn test_new_read_only_with_format_and_address_map() {
        let doc = Document::new_read_only(PathBuf::from("test.b64"), Buffer::empty())
            .with_format(FileFormat::Base64)
            .with_address_map(AddressMap::default());
        assert!(doc.is_read_only());
        assert_eq!(doc.format, FileFormat::Base64);
    }

    #[test]
    fn test_read_contiguous_bytes_with_segments() {
        use crate::core::address_map::{AddressMap, MemorySegment};

        let data = b"Hello 0Hello 1".to_vec();
        let map = AddressMap::from_segments(vec![
            MemorySegment {
                buffer_offset: 0,
                address: 0x0000,
                length: 7,
            },
            MemorySegment {
                buffer_offset: 7,
                address: 0x1000,
                length: 7,
            },
        ]);
        let doc = Document::new(PathBuf::from("test.mot"), Buffer::new(data)).with_address_map(map);

        // Near end of segment 0 (offset 5, reading 8 bytes): must clamp to segment 0 boundary (offset 7)
        let bytes = doc.read_contiguous_bytes(5, 8);
        assert_eq!(bytes, b" 0");

        // Within segment 1: reading 4 bytes
        let bytes = doc.read_contiguous_bytes(7, 4);
        assert_eq!(bytes, b"Hell");

        // Out of bounds
        assert!(doc.read_contiguous_bytes(14, 8).is_empty());
    }

    #[test]
    fn test_document_apply_edit_undo_redo() {
        let mut doc = Document::new(PathBuf::from("test.bin"), Buffer::new(b"hello world".to_vec()));
        assert!(!doc.can_undo());
        assert!(!doc.can_redo());

        // Replace "world" with "rust"
        let delta = doc.apply_edit(DocumentEdit::replace(6, b"world".to_vec(), b"rust".to_vec()));
        assert_eq!(
            delta,
            Some(EditDelta {
                offset: 6,
                old_len: 5,
                new_len: 4,
            })
        );
        assert_eq!(doc.buffer.data(), b"hello rust");
        assert!(doc.can_undo());
        assert!(!doc.can_redo());
        assert!(doc.is_dirty());

        // Undo
        let undo_delta = doc.undo();
        assert_eq!(
            undo_delta,
            Some(EditDelta {
                offset: 6,
                old_len: 4,
                new_len: 5,
            })
        );
        assert_eq!(doc.buffer.data(), b"hello world");
        assert!(!doc.can_undo());
        assert!(doc.can_redo());
        assert!(!doc.is_dirty());

        // Redo
        let redo_delta = doc.redo();
        assert_eq!(
            redo_delta,
            Some(EditDelta {
                offset: 6,
                old_len: 5,
                new_len: 4,
            })
        );
        assert_eq!(doc.buffer.data(), b"hello rust");
        assert!(doc.can_undo());
        assert!(!doc.can_redo());
        assert!(doc.is_dirty());
    }

    #[test]
    fn test_read_only_invariant_blocks_replace_bytes() {
        let mut doc = Document::new_read_only(PathBuf::from("readonly.bin"), Buffer::new(b"immutable".to_vec()));
        assert!(doc.is_read_only());

        // Attempting direct replace_bytes should fail and return false
        assert!(!doc.replace_bytes(0, 9, b"corrupted"));
        assert_eq!(doc.data(), b"immutable");

        // Attempting apply_edit should also return None
        assert!(doc.apply_edit(DocumentEdit::replace(0, b"immutable".to_vec(), b"corrupted".to_vec())).is_none());
        assert_eq!(doc.data(), b"immutable");
    }

    #[test]
    fn test_document_accessors() {
        let doc = Document::new(PathBuf::from("test.bin"), Buffer::new(b"test data".to_vec()));
        assert_eq!(doc.len(), 9);
        assert!(!doc.is_empty());
        assert_eq!(doc.data(), b"test data");
        assert_eq!(doc.buffer().len(), 9);
    }

    #[test]
    fn test_undo_redo_empty_and_read_only_preserve_state() {
        let mut doc = Document::new(PathBuf::from("test.bin"), Buffer::new(b"hello".to_vec()));
        assert_eq!(doc.undo(), None);
        assert_eq!(doc.redo(), None);
        assert!(!doc.can_undo());
        assert!(!doc.can_redo());
        assert!(!doc.is_dirty());

        doc.apply_edit(DocumentEdit::replace(0, b"h".to_vec(), b"H".to_vec())).expect("first edit");
        doc.mark_as_saved();
        assert!(!doc.is_dirty());

        doc.apply_edit(DocumentEdit::replace(1, b"e".to_vec(), b"E".to_vec())).expect("second edit");
        assert_eq!(doc.data(), b"HEllo");
        assert!(doc.is_dirty());

        doc.set_read_only(true);
        assert_eq!(doc.undo(), None);
        assert_eq!(doc.data(), b"HEllo");
        assert!(doc.can_undo());
        assert!(!doc.can_redo());
        assert!(doc.is_dirty());

        doc.set_read_only(false);
        assert!(doc.undo().is_some());
        assert_eq!(doc.data(), b"Hello");
        assert!(!doc.is_dirty());
        assert!(doc.can_redo());

        doc.set_read_only(true);
        assert_eq!(doc.redo(), None);
        assert_eq!(doc.data(), b"Hello");
        assert!(doc.can_redo());
        assert!(!doc.is_dirty());

        doc.set_read_only(false);
        assert!(doc.redo().is_some());
        assert_eq!(doc.data(), b"HEllo");
        assert!(!doc.can_redo());
        assert!(doc.is_dirty());
    }

    #[test]
    fn test_apply_noop_edit_does_not_pollute_history() {
        let mut doc = Document::new(PathBuf::from("test.bin"), Buffer::new(b"abc".to_vec()));
        doc.apply_edit(DocumentEdit::replace(0, b"a".to_vec(), b"z".to_vec())).expect("edit");
        assert!(doc.undo().is_some());
        assert!(!doc.can_undo());
        assert!(doc.can_redo());
        assert!(!doc.is_dirty());

        // Same-bytes replace and empty batch edits must not record history entries or clear redo history.
        assert_eq!(doc.apply_edit(DocumentEdit::replace(0, b"a".to_vec(), b"a".to_vec())), None);
        assert_eq!(doc.apply_edit(DocumentEdit::batch(vec![(0, b"a".to_vec(), b"a".to_vec())])), None);
        assert!(!doc.can_undo());
        assert!(doc.can_redo());
        assert!(!doc.is_dirty());
    }

    #[test]
    fn test_document_unsaved_changes_undo_past_save_and_mixed_edits() {
        let initial = b"0123456789ABCDEF".to_vec();
        let mut doc = Document::new(PathBuf::from("test.bin"), Buffer::new(initial.clone()));
        assert!(!doc.has_unsaved_changes());

        // Make initial edit then save -> new baseline
        doc.apply_edit(DocumentEdit::replace(0, b"01".to_vec(), b"XX".to_vec())).expect("initial edit");
        doc.mark_as_saved();
        let saved_v1 = doc.data().to_vec();
        assert!(!doc.has_unsaved_changes());
        assert_eq!(saved_v1, b"XX23456789ABCDEF");

        // Undo past save! Document now differs from saved_v1 -> must show Modified at 0..2 with saved_bytes = b"XX"
        assert!(doc.undo().is_some());
        assert!(doc.is_dirty());
        assert!(doc.has_unsaved_changes());
        assert_eq!(doc.data(), initial.as_slice());
        assert_eq!(doc.unsaved_changes().summary().modified_bytes, 2);

        // Redo back to save point -> clears unsaved changes!
        assert!(doc.redo().is_some());
        assert!(!doc.is_dirty());
        assert!(!doc.has_unsaved_changes());

        // Exercise insert, delete, batch + undo/redo + save
        assert!(doc.apply_edit(DocumentEdit::insert(2, vec![b'!'])).is_some());
        assert_eq!(doc.unsaved_changes().byte_change_kind(2), Some(crate::core::changes::ChangeKind::Inserted));

        let deleted_byte = doc.data()[5];
        assert!(doc.apply_edit(DocumentEdit::delete(5, vec![deleted_byte])).is_some());
        assert!(doc.unsaved_changes().deletion_at(5).is_some());

        let batch = DocumentEdit::batch(vec![(4, b"3".to_vec(), b"AA".to_vec()), (8, b"89".to_vec(), b"Z".to_vec())]);
        assert!(doc.apply_edit(batch).is_some());
        assert!(doc.has_unsaved_changes());

        // Undo all 3 edits back to saved_v1
        assert!(doc.undo().is_some());
        assert!(doc.undo().is_some());
        assert!(doc.undo().is_some());
        assert_eq!(doc.data(), saved_v1.as_slice());
        assert!(!doc.has_unsaved_changes());

        // Deterministic pseudo-random stress test of 60 mixed operations verifying reconstruction against saved baseline
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next_rand = || -> usize {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as usize
        };

        let mut saved_baseline = doc.data().to_vec();
        for step in 0..60 {
            let cur_len = doc.len();
            let op = next_rand() % 5;
            match op {
                0 if cur_len > 0 => {
                    // Overwrite 1..=3 bytes
                    let pos = next_rand() % cur_len;
                    let len = (next_rand() % 3 + 1).min(cur_len - pos);
                    let old = doc.data()[pos..pos + len].to_vec();
                    let new: Vec<u8> = (0..len).map(|k| ((step + k) as u8).wrapping_mul(37).wrapping_add(b'a')).collect();
                    doc.apply_edit(DocumentEdit::replace(pos, old, new));
                }
                1 => {
                    // Insert 1..=3 bytes
                    let pos = if cur_len == 0 { 0 } else { next_rand() % (cur_len + 1) };
                    let len = next_rand() % 3 + 1;
                    let new: Vec<u8> = (0..len).map(|k| ((step + k) as u8).wrapping_add(b'A')).collect();
                    doc.apply_edit(DocumentEdit::insert(pos, new));
                }
                2 if cur_len > 0 => {
                    // Delete 1..=2 bytes
                    let pos = next_rand() % cur_len;
                    let len = (next_rand() % 2 + 1).min(cur_len - pos);
                    let old = doc.data()[pos..pos + len].to_vec();
                    doc.apply_edit(DocumentEdit::delete(pos, old));
                }
                3 if doc.can_undo() => {
                    doc.undo();
                }
                4 if doc.can_redo() => {
                    doc.redo();
                }
                _ => {}
            }

            if step == 30 {
                doc.mark_as_saved();
                saved_baseline = doc.data().to_vec();
                assert!(!doc.has_unsaved_changes());
            }

            let mut reconstructed = Vec::new();
            let mut cur = 0usize;
            let data = doc.data();
            for h in doc.unsaved_changes().hunks() {
                if h.offset > cur {
                    reconstructed.extend_from_slice(&data[cur..h.offset]);
                    cur = h.offset;
                }
                match h.kind {
                    crate::core::changes::ChangeKind::Modified => {
                        reconstructed.extend_from_slice(&h.saved_bytes);
                        cur = h.end();
                    }
                    crate::core::changes::ChangeKind::Inserted => {
                        cur = h.end();
                    }
                    crate::core::changes::ChangeKind::Deleted => {
                        reconstructed.extend_from_slice(&h.saved_bytes);
                    }
                }
            }
            if cur < data.len() {
                reconstructed.extend_from_slice(&data[cur..]);
            }
            assert_eq!(reconstructed, saved_baseline, "baseline reconstruction failed at step {step}");
        }
    }
}
