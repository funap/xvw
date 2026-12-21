//! Pure domain models, rule-tree helpers, and `yara-x` engine wrappers.
//!
//! This module contains no GPUI, Tokio, or filesystem I/O logic.

pub mod engine;
pub mod model;
pub mod tree;

#[cfg(test)]
mod tests;

pub use engine::{CompiledYaraBundle, YaraCompileOptions, YaraSourceInput, compile_sources, scan_compiled};
pub use model::{
    DEFAULT_YARA_MAX_MATCHES_PER_PATTERN, DEFAULT_YARA_SCAN_TIMEOUT_SECS, MAX_YARA_MAX_MATCHES_PER_PATTERN, MAX_YARA_SCAN_TIMEOUT_SECS,
    MIN_YARA_MAX_MATCHES_PER_PATTERN, YaraCompileDiagnostic, YaraDiagnosticSeverity, YaraExternalVars, YaraMatchSpan, YaraMetaValue, YaraPatternMatch,
    YaraResultSort, YaraRuleMatch, YaraRuleSelectionState, YaraScanResult, YaraScanScope, YaraSettings, filter_and_sort_rules, format_match_preview,
};
pub use tree::{
    FlattenedRuleRow, FolderToggleState, YaraRuleNode, collect_all_files, collect_descendants, collect_enabled_files, flatten_visible_rule_nodes,
    folder_toggle_state, is_yara_rule_extension, sort_rule_nodes,
};
