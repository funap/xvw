//! Per-editor dynamic pattern line-break state managed independently of persistent custom layout rules.

use std::sync::Arc;

/// Stores dynamically computed pattern line-break offsets for a single `Editor`.
///
/// Kept separate from `Document::metadata.custom_layout` so toggling pattern rules off
/// restores the user's manual layout without mutation or undo-history side effects.
#[derive(Clone, Debug, Default)]
pub struct EditorPatternState {
    pub generation: u64,
    pub layout_version: u64,
    pub is_scanning_breaks: bool,
    pub pattern_breaks: Arc<Vec<usize>>,
    pub breaks_truncated: bool,
}

impl EditorPatternState {
    /// Starts a new asynchronous line-break scan generation and returns its token.
    pub fn begin_scan(&mut self) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.is_scanning_breaks = true;
        self.generation
    }

    /// Applies the result of a line-break scan if `generation` matches the latest request.
    /// Returns `true` if the active break offsets changed (requiring `LayoutEngine` invalidation).
    pub fn apply_scan_result(&mut self, generation: u64, breaks: Vec<usize>, truncated: bool) -> bool {
        if generation != self.generation {
            return false;
        }
        self.is_scanning_breaks = false;
        self.breaks_truncated = truncated;
        if self.pattern_breaks.as_ref() != &breaks {
            self.pattern_breaks = Arc::new(breaks);
            self.layout_version = self.layout_version.wrapping_add(1);
            true
        } else {
            false
        }
    }

    /// Directly replaces the active break offsets (useful for synchronous updates and tests).
    /// Returns `true` if the offsets changed.
    pub fn set_breaks(&mut self, mut breaks: Vec<usize>, truncated: bool) -> bool {
        breaks.sort_unstable();
        breaks.dedup();
        self.generation = self.generation.wrapping_add(1);
        self.is_scanning_breaks = false;
        self.breaks_truncated = truncated;
        if self.pattern_breaks.as_ref() != &breaks {
            self.pattern_breaks = Arc::new(breaks);
            self.layout_version = self.layout_version.wrapping_add(1);
            true
        } else {
            false
        }
    }

    /// Clears all dynamic pattern breaks and cancels any in-flight scan generation.
    /// Returns `true` if break offsets were previously non-empty.
    pub fn clear_breaks(&mut self) -> bool {
        self.generation = self.generation.wrapping_add(1);
        self.is_scanning_breaks = false;
        self.breaks_truncated = false;
        if !self.pattern_breaks.is_empty() {
            self.pattern_breaks = Arc::new(Vec::new());
            self.layout_version = self.layout_version.wrapping_add(1);
            true
        } else {
            false
        }
    }

    #[inline]
    pub fn breaks(&self) -> &[usize] {
        self.pattern_breaks.as_slice()
    }

    #[inline]
    pub fn layout_version(&self) -> u64 {
        self.layout_version
    }

    #[inline]
    pub fn has_breaks(&self) -> bool {
        !self.pattern_breaks.is_empty()
    }
}
