use crate::core::command::DocumentEdit;

/// Manages undo/redo history of pure [`DocumentEdit`] values.
#[derive(Default)]
pub struct History {
    undo_stack: Vec<HistoryEntry>,
    redo_stack: Vec<HistoryEntry>,
    next_state_id: usize,
    current_state_id: usize,
}

struct HistoryEntry {
    edit: DocumentEdit,
    state_id: usize,
}

impl History {
    /// Creates a new empty history.
    pub fn new() -> Self {
        Self::default()
    }

    /// Pushes a new edit onto the undo stack and clears the redo stack.
    pub fn push(&mut self, edit: DocumentEdit) {
        self.next_state_id = self.next_state_id.wrapping_add(1).max(1);
        self.current_state_id = self.next_state_id;
        self.undo_stack.push(HistoryEntry {
            edit,
            state_id: self.current_state_id,
        });
        self.redo_stack.clear();
    }

    /// Peeks the top edit on the undo stack without mutating history state.
    pub fn peek_undo(&self) -> Option<&DocumentEdit> {
        self.undo_stack.last().map(|entry| &entry.edit)
    }

    /// Peeks the top edit on the redo stack without mutating history state.
    pub fn peek_redo(&self) -> Option<&DocumentEdit> {
        self.redo_stack.last().map(|entry| &entry.edit)
    }

    /// Moves the top undo entry onto the redo stack and updates [`Self::state_id`].
    pub fn commit_undo(&mut self) -> bool {
        let Some(entry) = self.undo_stack.pop() else {
            return false;
        };
        self.current_state_id = self.undo_stack.last().map_or(0, |top| top.state_id);
        self.redo_stack.push(entry);
        true
    }

    /// Moves the top redo entry back onto the undo stack and updates [`Self::state_id`].
    pub fn commit_redo(&mut self) -> bool {
        let Some(entry) = self.redo_stack.pop() else {
            return false;
        };
        self.current_state_id = entry.state_id;
        self.undo_stack.push(entry);
        true
    }

    /// Clears all undo and redo entries.
    #[cfg(test)]
    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.current_state_id = 0;
    }

    /// Returns the number of entries currently on the undo stack.
    pub fn version(&self) -> usize {
        self.undo_stack.len()
    }

    /// Returns an identity for the current content state.
    ///
    /// Unlike the undo stack depth, this remains unique when a new edit is made
    /// after undoing an earlier edit. Documents use it to determine whether
    /// the current bytes are the same history state that was last saved.
    pub fn state_id(&self) -> usize {
        self.current_state_id
    }

    /// Returns whether an undo operation is available.
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Returns whether a redo operation is available.
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_edit(byte: u8) -> DocumentEdit {
        DocumentEdit::insert(0, vec![byte])
    }

    #[test]
    fn test_history_push_commit_and_clear() {
        let mut history = History::new();
        assert_eq!(history.version(), 0);
        assert_eq!(history.state_id(), 0);

        history.push(sample_edit(b'a'));
        let id1 = history.state_id();
        assert_eq!(history.version(), 1);
        assert!(history.can_undo());
        assert!(!history.can_redo());

        history.push(sample_edit(b'b'));
        let id2 = history.state_id();
        assert_ne!(id1, id2);
        assert_eq!(history.version(), 2);

        assert!(history.commit_undo());
        assert_eq!(history.state_id(), id1);
        assert_eq!(history.version(), 1);
        assert!(history.can_redo());

        assert!(history.commit_redo());
        assert_eq!(history.state_id(), id2);
        assert!(!history.can_redo());

        // Pushing a new edit after undo clears redo and allocates a fresh state_id.
        assert!(history.commit_undo());
        history.push(sample_edit(b'c'));
        let id3 = history.state_id();
        assert_ne!(id3, id2);
        assert!(!history.can_redo());

        history.clear();
        assert_eq!(history.version(), 0);
        assert_eq!(history.state_id(), 0);
    }
}
