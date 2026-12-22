use crate::core::dealloc::discard_in_background;
use crate::core::format::HexCase;
use crate::core::yara::{YaraResultSort, YaraScanResult, YaraScanScope, filter_and_sort_rules};
use gpui_kit::EntityId;
use std::collections::HashSet;
use std::sync::Arc;

/// Maximum number of per-editor YARA scan states retained in [`YaraStateCache`].
pub(super) const MAX_CACHED_STATES: usize = 16;

/// Document content fingerprint used to detect edits or scope changes that make displayed results stale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ScanSignature {
    pub content_state: usize,
    pub byte_len: usize,
    pub scope: YaraScanScope,
}

/// Cached scan state associated with a single editor tab.
pub(super) struct CachedYaraState {
    pub result: Option<Arc<YaraScanResult>>,
    pub scan_signature: Option<ScanSignature>,
    pub has_scanned: bool,
    pub expanded_rules: HashSet<usize>,
    pub expanded_patterns: HashSet<(usize, usize)>,
    pub selected_row: Option<usize>,
}

/// Bounded LRU cache of YARA scan results keyed by editor `EntityId`.
pub(super) struct YaraStateCache {
    max_entries: usize,
    entries: Vec<(EntityId, CachedYaraState)>,
}

impl YaraStateCache {
    pub(super) fn new(max_entries: usize) -> Self {
        Self {
            max_entries,
            entries: Vec::new(),
        }
    }

    pub(super) fn insert(&mut self, editor_id: EntityId, state: CachedYaraState) {
        if self.max_entries == 0 {
            if let Some(res) = state.result {
                discard_in_background(res);
            }
            return;
        }
        if let Some(pos) = self.entries.iter().position(|(id, _)| *id == editor_id) {
            let (_, old) = self.entries.remove(pos);
            if let Some(res) = old.result {
                discard_in_background(res);
            }
        }
        self.entries.push((editor_id, state));
        while self.entries.len() > self.max_entries {
            let (_, evicted) = self.entries.remove(0);
            if let Some(res) = evicted.result {
                discard_in_background(res);
            }
        }
    }

    pub(super) fn take(&mut self, editor_id: EntityId) -> Option<CachedYaraState> {
        let pos = self.entries.iter().position(|(id, _)| *id == editor_id)?;
        Some(self.entries.remove(pos).1)
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }
}

/// Flat row model for the 3-tier YARA results view (`Rule` -> `Meta` -> `Pattern` -> `Match`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ResultRowItem {
    Rule { rule_idx: usize },
    Meta { rule_idx: usize },
    Pattern { rule_idx: usize, pattern_idx: usize },
    Match { rule_idx: usize, pattern_idx: usize, match_idx: usize },
}

/// Flattens matching rules into visible rows respecting filter query, sort order, and expand state.
pub(super) fn build_visible_result_rows(
    result: &YaraScanResult,
    filter_query: &str,
    sort: YaraResultSort,
    expanded_rules: &HashSet<usize>,
    expanded_patterns: &HashSet<(usize, usize)>,
) -> Vec<ResultRowItem> {
    let ordered_rule_indices = filter_and_sort_rules(&result.rules, filter_query, sort);
    let mut rows = Vec::new();
    for rule_idx in ordered_rule_indices {
        let rule = &result.rules[rule_idx];
        rows.push(ResultRowItem::Rule { rule_idx });
        if !expanded_rules.contains(&rule_idx) {
            continue;
        }
        if !rule.metadata.is_empty() {
            rows.push(ResultRowItem::Meta { rule_idx });
        }
        for (pattern_idx, pattern) in rule.patterns.iter().enumerate() {
            rows.push(ResultRowItem::Pattern { rule_idx, pattern_idx });
            if !expanded_patterns.contains(&(rule_idx, pattern_idx)) {
                continue;
            }
            for match_idx in 0..pattern.matches.len() {
                rows.push(ResultRowItem::Match {
                    rule_idx,
                    pattern_idx,
                    match_idx,
                });
            }
        }
    }
    rows
}

/// Formats a physical address respecting the active [`HexCase`].
pub(super) fn format_yara_address(address: usize, hex_case: HexCase) -> String {
    hex_case.format_prefixed_pad(address, 8)
}

/// Formats scan duration compactly in milliseconds or seconds.
pub(super) fn format_elapsed(ms: u64) -> String {
    if ms < 1_000 {
        format!("{ms} ms")
    } else {
        format!("{:.2} s", ms as f64 / 1_000.0)
    }
}

/// Computes the next row index for keyboard `up`/`down` navigation.
pub(super) fn step_selection(current: Option<usize>, len: usize, down: bool) -> Option<usize> {
    if len == 0 {
        return None;
    }
    match (current, down) {
        (None, true) => Some(0),
        (None, false) => Some(len - 1),
        (Some(i), true) => Some((i + 1).min(len - 1)),
        (Some(i), false) => Some(i.saturating_sub(1)),
    }
}
