use crate::core::checksum::{ChecksumAlgorithm, ChecksumResults};
use crate::core::editor::Editor;
use gpui_kit::EntityId;
use std::ops::Range;

/// Maximum byte length automatically computed without manual confirmation.
pub const AUTO_CALC_MAX_BYTES: usize = 1_000_000;

/// Maximum byte length computed synchronously on the foreground thread to avoid async 1-frame flicker.
pub const SYNC_CALC_MAX_BYTES: usize = 32 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CalculationRange {
    Selection,
    EntireFile,
}

/// Identifies the exact byte slice and document state for a checksum calculation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CalculationSignature {
    pub editor_id: EntityId,
    pub content_state: usize,
    pub total_len: usize,
    pub range_mode: CalculationRange,
    pub byte_range: Range<usize>,
}

pub(super) struct CachedChecksumState {
    pub(super) calculation_range: CalculationRange,
    pub(super) auto_calculate: bool,
    pub(super) results: Option<ChecksumResults>,
    pub(super) computed_signature: Option<CalculationSignature>,
    pub(super) last_observed_signature: Option<CalculationSignature>,
    pub(super) suppressed_signature: Option<CalculationSignature>,
    pub(super) selected_algorithm: Option<ChecksumAlgorithm>,
}

/// Events emitted by the checksum panel for workspace navigation and focus coordination.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChecksumPanelEvent {
    NavigateTo { offset: usize, len: usize },
    FocusEditor,
}

pub(crate) fn format_byte_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

/// Resolves the effective byte range to hash for the given range mode, selection, and total file length.
/// Empty ranges are normalized to `0..0` so cursor movements without a selection do not change the range identity.
pub(crate) fn resolve_target_range(range_mode: CalculationRange, selected_range: Option<Range<usize>>, total_len: usize) -> Range<usize> {
    match range_mode {
        CalculationRange::Selection => {
            let range = selected_range.unwrap_or(0..0);
            let start = range.start.min(total_len);
            let end = range.end.min(total_len).max(start);
            if start == end { 0..0 } else { start..end }
        }
        CalculationRange::EntireFile => 0..total_len,
    }
}

/// Splits a string into fixed-character chunks for responsive multi-line wrapping without ellipsis truncation.
pub(crate) fn split_hex_chunks(hex: &str, chunk_size: usize) -> Vec<&str> {
    if hex.is_empty() || chunk_size == 0 {
        return Vec::new();
    }
    let mut chunks = Vec::new();
    let mut start = 0;
    let mut count = 0;
    for (idx, _) in hex.char_indices() {
        if count == chunk_size {
            chunks.push(&hex[start..idx]);
            start = idx;
            count = 0;
        }
        count += 1;
    }
    if start < hex.len() {
        chunks.push(&hex[start..]);
    }
    chunks
}

/// Truncates a long checksum value for compact context menu labels while preserving start and end characters.
pub(crate) fn truncate_menu_preview(value: &str, max_len: usize) -> String {
    let char_count = value.chars().count();
    if char_count <= max_len || max_len < 8 {
        return value.to_string();
    }
    let head_chars = (max_len - 3) / 2;
    let tail_chars = max_len - 3 - head_chars;
    let head_end = value.char_indices().nth(head_chars).map(|(i, _)| i).unwrap_or(value.len());
    let tail_start = value.char_indices().nth(char_count.saturating_sub(tail_chars)).map(|(i, _)| i).unwrap_or(0);
    format!("{}...{}", &value[..head_end], &value[tail_start..])
}

pub(super) fn selected_range_for_checksum(editor: &Editor) -> Option<Range<usize>> {
    if editor.has_selection() { editor.selected_range_or_cursor() } else { None }
}

pub(super) fn step_algorithm_selection(current: Option<ChecksumAlgorithm>, moving_down: bool) -> Option<ChecksumAlgorithm> {
    let algos = ChecksumAlgorithm::ALL;
    let last_idx = algos.len().checked_sub(1)?;
    let next_idx = match current.and_then(|a| algos.iter().position(|&x| x == a)) {
        Some(idx) if moving_down => (idx + 1).min(last_idx),
        Some(idx) => idx.saturating_sub(1),
        None => 0,
    };
    algos.get(next_idx).copied()
}

pub(super) const MAX_CACHED_CHECKSUM_STATES: usize = 32;

pub(super) fn should_auto_start_calculation(
    auto_calculate: bool,
    current_sig: Option<&CalculationSignature>,
    computed_sig: Option<&CalculationSignature>,
    calculating_sig: Option<&CalculationSignature>,
    suppressed_sig: Option<&CalculationSignature>,
) -> bool {
    if !auto_calculate {
        return false;
    }
    let Some(sig) = current_sig else {
        return false;
    };
    if suppressed_sig == Some(sig) {
        return false;
    }
    computed_sig != Some(sig) && calculating_sig != Some(sig) && !sig.byte_range.is_empty() && sig.byte_range.len() <= AUTO_CALC_MAX_BYTES
}

pub(super) struct ChecksumStateCache {
    max_entries: usize,
    entries: Vec<(EntityId, CachedChecksumState)>,
}

impl ChecksumStateCache {
    pub(super) fn new(max_entries: usize) -> Self {
        Self {
            max_entries,
            entries: Vec::new(),
        }
    }

    pub(super) fn insert(&mut self, editor_id: EntityId, state: CachedChecksumState) {
        if self.max_entries == 0 {
            return;
        }
        if let Some(pos) = self.entries.iter().position(|(id, _)| *id == editor_id) {
            self.entries.remove(pos);
        }
        self.entries.push((editor_id, state));
        while self.entries.len() > self.max_entries {
            self.entries.remove(0);
        }
    }

    pub(super) fn take(&mut self, editor_id: EntityId) -> Option<CachedChecksumState> {
        let pos = self.entries.iter().position(|(id, _)| *id == editor_id)?;
        Some(self.entries.remove(pos).1)
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }
}
