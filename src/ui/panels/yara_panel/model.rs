use crate::core::dealloc::discard_in_background;
use crate::core::format::HexCase;
use crate::core::yara::{YaraResultSort, YaraScanResult, YaraScanScope, filter_and_sort_rules};
use gpui_kit::{EntityId, Pixels, Point};
use std::collections::HashSet;
use std::sync::Arc;

/// Maximum number of per-editor YARA scan states retained in [`YaraStateCache`].
pub(super) const MAX_CACHED_STATES: usize = 16;

/// Number of rows stepped by `PageUp`/`PageDown` navigation in the results list.
pub(super) const RESULT_PAGE_STEP: usize = 10;

/// Document content fingerprint used to detect edits or scope changes that make displayed results stale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ScanSignature {
    pub content_state: usize,
    pub byte_len: usize,
    pub scope: YaraScanScope,
}

/// Tracks which result banners the user dismissed for the current scan result.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct YaraDismissedBanners {
    pub stale_signature: Option<ScanSignature>,
    pub diagnostics: bool,
    pub timed_out: bool,
    pub truncated: bool,
}

/// Cached scan state associated with a single editor tab.
pub(super) struct CachedYaraState {
    pub result: Option<Arc<YaraScanResult>>,
    pub scan_signature: Option<ScanSignature>,
    pub has_scanned: bool,
    pub expanded_rules: HashSet<usize>,
    pub expanded_patterns: HashSet<(usize, usize)>,
    pub selected_row: Option<usize>,
    pub scroll_offset: Point<Pixels>,
    pub dismissed_banners: YaraDismissedBanners,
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
    Meta { rule_idx: usize, meta_idx: usize },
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
        for meta_idx in 0..rule.metadata.len() {
            rows.push(ResultRowItem::Meta { rule_idx, meta_idx });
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

/// Computes the next row index for keyboard navigation by a signed step delta.
pub(super) fn step_selection_by(current: Option<usize>, len: usize, delta: isize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    match current {
        None => {
            if delta >= 0 {
                Some(0)
            } else {
                Some(len - 1)
            }
        }
        Some(i) => {
            let clamped = i.min(len - 1);
            if delta >= 0 {
                Some(clamped.saturating_add(delta as usize).min(len - 1))
            } else {
                Some(clamped.saturating_sub(delta.unsigned_abs()))
            }
        }
    }
}

/// Computes the next row index for keyboard `up`/`down` navigation.
pub(super) fn step_selection(current: Option<usize>, len: usize, down: bool) -> Option<usize> {
    step_selection_by(current, len, if down { 1 } else { -1 })
}

pub(super) fn should_show_stale_banner(
    has_scanned: bool,
    is_scanning: bool,
    scan_sig: Option<&ScanSignature>,
    current_sig: Option<&ScanSignature>,
    dismissed_sig: Option<&ScanSignature>,
) -> bool {
    if is_scanning {
        return false;
    }
    let is_stale = has_scanned
        && match (scan_sig, current_sig) {
            (Some(prev), Some(curr)) => prev != curr,
            _ => false,
        };
    is_stale && dismissed_sig != current_sig
}

pub(super) fn should_cache_yara_state(has_scanned: bool, has_result: bool) -> bool {
    has_scanned || has_result
}

pub(super) fn sync_stale_dismissal(dismissed: &mut YaraDismissedBanners, is_stale: bool) {
    if !is_stale {
        dismissed.stale_signature = None;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RuleTreeCacheKey {
    pub registry_revision: u64,
    pub expanded_version: u64,
    pub filter_query: String,
}

#[derive(Default)]
pub(super) struct RuleTreeViewCache {
    key: Option<RuleTreeCacheKey>,
    pub total_files: usize,
    pub enabled_files_count: usize,
    pub visible_rows: Vec<crate::core::yara::tree::FlattenedRuleRow>,
    pub folder_states: std::collections::HashMap<std::path::PathBuf, crate::core::yara::FolderToggleState>,
    #[cfg(test)]
    pub recompute_count: usize,
}

impl RuleTreeViewCache {
    pub(super) fn ensure_fresh(
        &mut self,
        key: RuleTreeCacheKey,
        rule_tree: &[crate::core::yara::YaraRuleNode],
        selection: &crate::core::yara::YaraRuleSelectionState,
        expanded_folders: &HashSet<std::path::PathBuf>,
    ) {
        if self.key.as_ref() == Some(&key) {
            return;
        }
        let all_files = crate::core::yara::collect_all_files(rule_tree);
        self.total_files = all_files.len();
        self.enabled_files_count = all_files.iter().filter(|p| selection.is_file_enabled(p)).count();
        let rows = crate::core::yara::flatten_visible_rule_nodes(rule_tree, expanded_folders, &key.filter_query);
        let mut folder_states = std::collections::HashMap::new();
        let mut stack: Vec<&crate::core::yara::YaraRuleNode> = rule_tree.iter().collect();
        while let Some(node) = stack.pop() {
            if let crate::core::yara::YaraRuleNode::Folder { path, children, .. } = node {
                let state = crate::core::yara::folder_toggle_state(node, selection);
                folder_states.insert(path.clone(), state);
                for child in children {
                    if matches!(child, crate::core::yara::YaraRuleNode::Folder { .. }) {
                        stack.push(child);
                    }
                }
            }
        }
        self.visible_rows = rows;
        self.folder_states = folder_states;
        self.key = Some(key);
        #[cfg(test)]
        {
            self.recompute_count += 1;
        }
    }
}
