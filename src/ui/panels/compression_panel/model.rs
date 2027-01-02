use crate::core::address_map::AddressMap;
use crate::core::compression::{CompressedStreamMatch, CompressionAlgorithm};
use crate::core::dealloc::discard_in_background;
use crate::core::format::HexCase;
use gpui_kit::component::table::ColumnSort;
use gpui_kit::component::theme::Theme;
use gpui_kit::{EntityId, Hsla, SharedString};
use std::sync::Arc;

/// Maximum number of per-(editor, algorithm) scan states retained in [`CompressionStateCache`].
pub(super) const MAX_CACHED_STATES: usize = 32;

/// Document content fingerprint used to detect edits that invalidate cached compression results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ScanSignature {
    pub content_state: usize,
    pub byte_len: usize,
}

/// Unified table row view-model for a single validated compressed stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CompressionResultRow {
    pub algorithm: CompressionAlgorithm,
    pub offset: usize,
    pub compressed_len: usize,
    pub decompressed_len: usize,
    pub compressed_label: SharedString,
    pub decompressed_label: SharedString,
    pub preview: SharedString,
    pub preview_char_count: usize,
}

/// Converts pure domain [`CompressedStreamMatch`] items into display-ready [`CompressionResultRow`] entries.
pub(super) fn build_compression_rows(matches: &[CompressedStreamMatch]) -> Arc<[CompressionResultRow]> {
    matches
        .iter()
        .map(|item| {
            let preview_string = item.format_preview();
            let preview_char_count = preview_string.chars().count();
            CompressionResultRow {
                algorithm: item.algorithm,
                offset: item.offset,
                compressed_len: item.compressed_len,
                decompressed_len: item.decompressed_len,
                compressed_label: SharedString::from(format!("{} B", item.compressed_len)),
                decompressed_label: SharedString::from(format!("{} B", item.decompressed_len)),
                preview: SharedString::from(preview_string),
                preview_char_count,
            }
        })
        .collect::<Vec<_>>()
        .into()
}

/// Snapshot of scanned compression results cached per editor tab and algorithm.
pub(super) struct CachedCompressionState {
    pub results_id: u64,
    pub rows: Arc<[CompressionResultRow]>,
    pub is_truncated: bool,
    pub truncation_notice_dismissed: bool,
    pub scan_max_results: usize,
    pub selected_index: Option<usize>,
    pub scan_signature: Option<ScanSignature>,
}

/// Bounded LRU cache of scanned editor/algorithm states that offloads heavy evicted buffers to background threads.
pub(super) struct CompressionStateCache {
    max_entries: usize,
    entries: Vec<((EntityId, CompressionAlgorithm), CachedCompressionState)>,
}

impl CompressionStateCache {
    pub(super) fn new(max_entries: usize) -> Self {
        Self {
            max_entries,
            entries: Vec::new(),
        }
    }

    pub(super) fn insert(&mut self, key: (EntityId, CompressionAlgorithm), state: CachedCompressionState) {
        if self.max_entries == 0 {
            discard_in_background(state.rows);
            return;
        }
        if let Some(pos) = self.entries.iter().position(|(k, _)| *k == key) {
            let (_, old) = self.entries.remove(pos);
            discard_in_background(old.rows);
        }
        self.entries.push((key, state));
        while self.entries.len() > self.max_entries {
            let (_, evicted) = self.entries.remove(0);
            discard_in_background(evicted.rows);
        }
    }

    pub(super) fn take(&mut self, key: (EntityId, CompressionAlgorithm)) -> Option<CachedCompressionState> {
        let pos = self.entries.iter().position(|(k, _)| *k == key)?;
        Some(self.entries.remove(pos).1)
    }

    pub(super) fn remove(&mut self, key: (EntityId, CompressionAlgorithm)) {
        if let Some(pos) = self.entries.iter().position(|(k, _)| *k == key) {
            let (_, removed) = self.entries.remove(pos);
            discard_in_background(removed.rows);
        }
    }

    pub(super) fn remove_for_editor(&mut self, editor_id: EntityId) {
        let mut idx = 0;
        while idx < self.entries.len() {
            if self.entries[idx].0.0 == editor_id {
                let (_, removed) = self.entries.remove(idx);
                discard_in_background(removed.rows);
            } else {
                idx += 1;
            }
        }
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }
}

/// Lazy per-row cache of formatted hexadecimal address labels.
pub(super) struct AddressLabelCache {
    results_id: u64,
    editor_id: Option<EntityId>,
    hex_case: HexCase,
    address_map: AddressMap,
    labels: Vec<Option<SharedString>>,
}

impl AddressLabelCache {
    pub(super) fn new(results_id: u64, editor_id: Option<EntityId>, hex_case: HexCase, address_map: AddressMap, len: usize) -> Self {
        Self {
            results_id,
            editor_id,
            hex_case,
            address_map,
            labels: vec![None; len],
        }
    }

    pub(super) fn matches(&self, results_id: u64, editor_id: Option<EntityId>, hex_case: HexCase, len: usize) -> bool {
        self.results_id == results_id && self.editor_id == editor_id && self.hex_case == hex_case && self.labels.len() == len
    }

    pub(super) fn get_or_format(&mut self, index: usize, offset: usize) -> SharedString {
        if let Some(Some(cached)) = self.labels.get(index) {
            return cached.clone();
        }
        let formatted: SharedString = self.hex_case.format_prefixed_pad(self.address_map.offset_to_address(offset), 8).into();
        if let Some(slot) = self.labels.get_mut(index) {
            *slot = Some(formatted.clone());
        }
        formatted
    }
}

/// Sorts row indices in place according to the active column sort order.
pub(super) fn sort_compression_indices(rows: &[CompressionResultRow], indices: &mut [usize], sort_column: Option<(usize, ColumnSort)>) {
    let Some((col_ix, sort)) = sort_column else {
        indices.sort_unstable();
        return;
    };
    if sort == ColumnSort::Default {
        indices.sort_unstable();
        return;
    }

    indices.sort_by(|left, right| {
        let left_row = &rows[*left];
        let right_row = &rows[*right];
        let ordering = match col_ix {
            0 => left_row.offset.cmp(&right_row.offset),
            1 => left_row.compressed_len.cmp(&right_row.compressed_len),
            2 => left_row.decompressed_len.cmp(&right_row.decompressed_len),
            3 => left_row.preview.cmp(&right_row.preview),
            _ => std::cmp::Ordering::Equal,
        };
        let ordering = if sort == ColumnSort::Descending { ordering.reverse() } else { ordering };
        ordering.then_with(|| left.cmp(right))
    });
}

/// Foreground text colors used inside [`CompressionTableDelegate`](super::CompressionTableDelegate) cells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CompressionCellColors {
    pub address_color: Hsla,
    pub size_color: Hsla,
    pub preview_color: Hsla,
}

pub(super) fn compression_cell_colors(theme: &Theme) -> CompressionCellColors {
    CompressionCellColors {
        address_color: theme.foreground,
        size_color: theme.muted_foreground,
        preview_color: theme.foreground,
    }
}

pub(super) fn replace_delegate_rows(
    results_changed: bool,
    target: &mut Arc<[CompressionResultRow]>,
    next: Arc<[CompressionResultRow]>,
) -> Option<Arc<[CompressionResultRow]>> {
    let old = std::mem::replace(target, next);
    if results_changed && !old.is_empty() { Some(old) } else { None }
}

pub(super) fn should_apply_table_sort(delegate_results_id: u64, panel_results_id: u64) -> bool {
    delegate_results_id == panel_results_id
}

pub(super) fn is_decompress_menu_disabled(is_scanning: bool, is_decompressing: bool) -> bool {
    is_scanning || is_decompressing
}
