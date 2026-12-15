/// Description of a byte range change resulting from an edit, undo, or redo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditDelta {
    pub offset: usize,
    pub old_len: usize,
    pub new_len: usize,
}

/// A single contiguous byte replacement (`old` bytes at `offset` replaced by `new` bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ByteReplacement {
    pub offset: usize,
    pub old: Vec<u8>,
    pub new: Vec<u8>,
}

impl ByteReplacement {
    pub fn new(offset: usize, old: Vec<u8>, new: Vec<u8>) -> Self {
        Self { offset, old, new }
    }

    pub fn is_noop(&self) -> bool {
        self.old == self.new
    }
}

/// A pure, reversible byte edit value recorded in [`crate::core::history::History`].
///
/// An empty `old` vector represents insertion and an empty `new` vector represents deletion,
/// covering all single-range and multi-range atomic buffer edits without trait objects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentEdit {
    /// Replaces a single contiguous byte range.
    Replace(ByteReplacement),
    /// Atomically replaces multiple non-overlapping byte ranges sorted strictly ascending by `offset`.
    ///
    /// Execution applies edits from highest offset to lowest so earlier offsets stay valid;
    /// undo restores edits from lowest offset to highest (exact inverse).
    Batch(Vec<ByteReplacement>),
}

impl DocumentEdit {
    /// Creates a single-range replacement edit.
    pub fn replace(offset: usize, old: Vec<u8>, new: Vec<u8>) -> Self {
        Self::Replace(ByteReplacement::new(offset, old, new))
    }

    /// Creates an insertion edit at `offset`.
    #[cfg(test)]
    pub fn insert(offset: usize, bytes: Vec<u8>) -> Self {
        Self::replace(offset, Vec::new(), bytes)
    }

    /// Creates a deletion edit removing `old` bytes starting at `offset`.
    #[cfg(test)]
    pub fn delete(offset: usize, old: Vec<u8>) -> Self {
        Self::replace(offset, old, Vec::new())
    }

    /// Creates an atomic batch edit from ascending non-overlapping `(offset, old, new)` tuples,
    /// filtering out no-op entries where `old == new`.
    pub fn batch(edits: Vec<(usize, Vec<u8>, Vec<u8>)>) -> Self {
        let filtered = edits
            .into_iter()
            .filter(|(_, old, new)| old != new)
            .map(|(offset, old, new)| ByteReplacement::new(offset, old, new))
            .collect();
        Self::Batch(filtered)
    }

    /// Returns `true` when applying this edit would not modify any bytes.
    pub fn is_noop(&self) -> bool {
        match self {
            Self::Replace(rep) => rep.is_noop(),
            Self::Batch(reps) => reps.iter().all(ByteReplacement::is_noop),
        }
    }

    /// Applies this edit in the forward direction using `replace(offset, old_len, new_bytes) -> new_total_len`.
    pub(crate) fn apply_with(&self, current_len: usize, mut replace: impl FnMut(usize, usize, &[u8]) -> usize) -> Option<EditDelta> {
        if self.is_noop() {
            return None;
        }
        match self {
            Self::Replace(rep) => {
                if rep.offset.saturating_add(rep.old.len()) > current_len {
                    return None;
                }
                replace(rep.offset, rep.old.len(), &rep.new);
                Some(EditDelta {
                    offset: rep.offset,
                    old_len: rep.old.len(),
                    new_len: rep.new.len(),
                })
            }
            Self::Batch(reps) => {
                let first_offset = reps.first()?.offset;
                let mut total_len = current_len;
                let mut applied = false;
                for rep in reps.iter().rev() {
                    if !rep.is_noop() && rep.offset.saturating_add(rep.old.len()) <= total_len {
                        total_len = replace(rep.offset, rep.old.len(), &rep.new);
                        applied = true;
                    }
                }
                if !applied {
                    return None;
                }
                Some(EditDelta {
                    offset: first_offset,
                    old_len: current_len.saturating_sub(first_offset),
                    new_len: total_len.saturating_sub(first_offset),
                })
            }
        }
    }

    /// Reverts this edit (exact inverse of [`Self::apply_with`]).
    pub(crate) fn revert_with(&self, current_len: usize, mut replace: impl FnMut(usize, usize, &[u8]) -> usize) -> Option<EditDelta> {
        if self.is_noop() {
            return None;
        }
        match self {
            Self::Replace(rep) => {
                if rep.offset.saturating_add(rep.new.len()) > current_len {
                    return None;
                }
                replace(rep.offset, rep.new.len(), &rep.old);
                Some(EditDelta {
                    offset: rep.offset,
                    old_len: rep.new.len(),
                    new_len: rep.old.len(),
                })
            }
            Self::Batch(reps) => {
                let first_offset = reps.first()?.offset;
                let mut total_len = current_len;
                let mut applied = false;
                for rep in reps {
                    if !rep.is_noop() && rep.offset.saturating_add(rep.new.len()) <= total_len {
                        total_len = replace(rep.offset, rep.new.len(), &rep.old);
                        applied = true;
                    }
                }
                if !applied {
                    return None;
                }
                Some(EditDelta {
                    offset: first_offset,
                    old_len: current_len.saturating_sub(first_offset),
                    new_len: total_len.saturating_sub(first_offset),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DocumentEdit, EditDelta};
    use crate::core::buffer::Buffer;
    use crate::core::document::Document;
    use std::path::PathBuf;

    #[test]
    fn test_insert_edit_apply_and_undo() {
        let mut doc = Document::new(PathBuf::from("test.bin"), Buffer::new(b"ac".to_vec()));
        let delta = doc.apply_edit(DocumentEdit::insert(1, vec![b'b']));

        assert_eq!(
            delta,
            Some(EditDelta {
                offset: 1,
                old_len: 0,
                new_len: 1,
            })
        );
        assert_eq!(doc.data(), b"abc");

        let undo_delta = doc.undo();
        assert_eq!(
            undo_delta,
            Some(EditDelta {
                offset: 1,
                old_len: 1,
                new_len: 0,
            })
        );
        assert_eq!(doc.data(), b"ac");
    }

    #[test]
    fn test_delete_edit_apply_and_undo() {
        let mut doc = Document::new(PathBuf::from("test.bin"), Buffer::new(b"abc".to_vec()));
        let delta = doc.apply_edit(DocumentEdit::delete(1, vec![b'b']));

        assert_eq!(
            delta,
            Some(EditDelta {
                offset: 1,
                old_len: 1,
                new_len: 0,
            })
        );
        assert_eq!(doc.data(), b"ac");

        let undo_delta = doc.undo();
        assert_eq!(
            undo_delta,
            Some(EditDelta {
                offset: 1,
                old_len: 0,
                new_len: 1,
            })
        );
        assert_eq!(doc.data(), b"abc");
    }

    #[test]
    fn test_replace_edit_apply_and_undo() {
        let mut doc = Document::new(PathBuf::from("test.bin"), Buffer::new(b"hello world".to_vec()));
        let delta = doc.apply_edit(DocumentEdit::replace(6, b"world".to_vec(), b"rust".to_vec()));

        assert_eq!(
            delta,
            Some(EditDelta {
                offset: 6,
                old_len: 5,
                new_len: 4,
            })
        );
        assert_eq!(doc.data(), b"hello rust");

        let undo_delta = doc.undo();
        assert_eq!(
            undo_delta,
            Some(EditDelta {
                offset: 6,
                old_len: 4,
                new_len: 5,
            })
        );
        assert_eq!(doc.data(), b"hello world");
    }

    #[test]
    fn test_out_of_bounds_edits_are_rejected() {
        let mut doc = Document::new(PathBuf::from("test.bin"), Buffer::new(b"abc".to_vec()));

        assert_eq!(doc.apply_edit(DocumentEdit::delete(3, vec![b'x'])), None);
        assert_eq!(doc.apply_edit(DocumentEdit::insert(4, vec![b'x'])), None);
        assert_eq!(doc.data(), b"abc");
        assert!(!doc.can_undo());
    }

    #[test]
    fn test_batch_edit_apply_and_undo_variable_length() {
        let mut doc = Document::new(PathBuf::from("test.bin"), Buffer::new(b"foo bar foo baz foo".to_vec()));
        let edit = DocumentEdit::batch(vec![
            (0, b"foo".to_vec(), b"XXXXX".to_vec()),
            (8, b"foo".to_vec(), b"XXXXX".to_vec()),
            (16, b"foo".to_vec(), b"XXXXX".to_vec()),
        ]);
        assert!(doc.apply_edit(edit).is_some());
        assert_eq!(doc.data(), b"XXXXX bar XXXXX baz XXXXX");

        assert!(doc.undo().is_some());
        assert_eq!(doc.data(), b"foo bar foo baz foo");

        assert!(doc.redo().is_some());
        assert_eq!(doc.data(), b"XXXXX bar XXXXX baz XXXXX");

        // Deleting all occurrences (shorter replacement)
        let edit_del = DocumentEdit::batch(vec![
            (0, b"XXXXX".to_vec(), b"!".to_vec()),
            (10, b"XXXXX".to_vec(), b"!".to_vec()),
            (20, b"XXXXX".to_vec(), b"!".to_vec()),
        ]);
        assert!(doc.apply_edit(edit_del).is_some());
        assert_eq!(doc.data(), b"! bar ! baz !");
        assert!(doc.undo().is_some());
        assert_eq!(doc.data(), b"XXXXX bar XXXXX baz XXXXX");
    }
}
