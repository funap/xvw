//! Pure UI helpers, filtering, validation, and draft state for `PatternPanel`.

use crate::core::encoding::Encoding;
use crate::core::pattern::{PatternColor, PatternLineBreak, PatternMode, PatternPaletteColor, PatternRule, compile_rule_query};
use crate::core::search::SearchParseError;
use rust_i18n::t;

/// Maximum number of selected bytes converted into a pre-filled Hex pattern from HexView context menu.
pub const MAX_SELECTION_PATTERN_BYTES: usize = 64;

/// Formats a compact hover tooltip summarizing a rule's mode, optional encoding override, and query.
pub fn format_pattern_rule_tooltip(rule: &PatternRule) -> String {
    let mode_tag = pattern_mode_badge(rule.mode);
    let enc_part = if rule.mode != PatternMode::Hex
        && let Some(enc) = rule.encoding
    {
        format!(" / {}", enc.label())
    } else {
        String::new()
    };
    format!("[{mode_tag}{enc_part}] {}", rule.query)
}

/// Formats an optional pattern rule encoding as a compact localized label.
pub fn format_pattern_encoding_label(encoding: Option<Encoding>) -> String {
    match encoding {
        None => t!("panel.pattern.encoding_auto").into_owned(),
        Some(enc) => enc.label().to_string(),
    }
}

/// Compact uppercase mode tag shown on each pattern row.
pub fn pattern_mode_badge(mode: PatternMode) -> &'static str {
    match mode {
        PatternMode::Hex => "HEX",
        PatternMode::Text => "TXT",
        PatternMode::Regex => "REG",
    }
}

/// Localized display label for a [`PatternMode`].
pub fn pattern_mode_label(mode: PatternMode) -> String {
    match mode {
        PatternMode::Hex => t!("panel.pattern.mode_hex").into_owned(),
        PatternMode::Text => t!("panel.pattern.mode_text").into_owned(),
        PatternMode::Regex => t!("panel.pattern.mode_regex").into_owned(),
    }
}

/// Localized display label for a [`PatternLineBreak`].
pub fn pattern_line_break_label(lb: PatternLineBreak) -> String {
    match lb {
        PatternLineBreak::None => t!("panel.pattern.line_break_none").into_owned(),
        PatternLineBreak::Before => t!("panel.pattern.line_break_before").into_owned(),
        PatternLineBreak::After => t!("panel.pattern.line_break_after").into_owned(),
        PatternLineBreak::Both => t!("panel.pattern.line_break_both").into_owned(),
    }
}

/// Returns true if `rule` matches the case-insensitive filter string by name, query, mode badge, or group name.
pub fn pattern_rule_matches_filter(rule: &PatternRule, group_name: &str, filter: &str) -> bool {
    let q = filter.trim();
    if q.is_empty() {
        return true;
    }
    let q_lower = q.to_lowercase();
    rule.name.to_lowercase().contains(&q_lower)
        || rule.query.to_lowercase().contains(&q_lower)
        || group_name.to_lowercase().contains(&q_lower)
        || pattern_mode_badge(rule.mode).to_lowercase().contains(&q_lower)
}

/// Validates a pattern rule's query syntax against `encoding`.
pub fn validate_pattern_query(mode: PatternMode, query: &str, case_insensitive: bool, encoding: Encoding) -> Result<(), SearchParseError> {
    compile_rule_query(mode, query, case_insensitive, encoding).map(|_| ())
}

/// Formats raw selected bytes into a space-separated uppercase hex pattern (truncated safely at `max_bytes`).
pub fn format_selection_bytes_as_hex(bytes: &[u8], max_bytes: usize) -> String {
    let take_len = bytes.len().min(max_bytes);
    let mut out = String::with_capacity(take_len.saturating_mul(3));
    for (idx, &b) in bytes.iter().take(take_len).enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02X}");
    }
    out
}

/// Editable draft state for creating or modifying a [`PatternRule`] in the inline editor form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternFormDraft {
    /// `None` when creating a new rule; `Some(rule_id)` when editing an existing rule.
    pub editing_rule_id: Option<String>,
    pub group_id: String,
    pub enabled: bool,
    pub mode: PatternMode,
    pub case_insensitive: bool,
    pub encoding: Option<Encoding>,
    pub bg_color: PatternColor,
    pub fg_color: PatternColor,
    pub line_break: PatternLineBreak,
}

impl PatternFormDraft {
    pub fn new_rule(group_id: String) -> Self {
        Self {
            editing_rule_id: None,
            group_id,
            enabled: true,
            mode: PatternMode::Hex,
            case_insensitive: false,
            encoding: None,
            bg_color: PatternColor::Preset(PatternPaletteColor::Blue),
            fg_color: PatternColor::None,
            line_break: PatternLineBreak::None,
        }
    }

    pub fn from_rule(group_id: String, rule: &PatternRule) -> Self {
        Self {
            editing_rule_id: Some(rule.id.clone()),
            group_id,
            enabled: rule.enabled,
            mode: rule.mode,
            case_insensitive: rule.case_insensitive,
            encoding: rule.encoding,
            bg_color: rule.bg_color,
            fg_color: rule.fg_color,
            line_break: rule.line_break,
        }
    }
}

/// Decides whether the breaks-truncated warning banner should be shown for an editor.
pub fn should_show_breaks_truncated_banner<K: Eq + std::hash::Hash>(
    is_scanning_breaks: bool,
    breaks_truncated: bool,
    editor_id: &K,
    generation: u64,
    dismissed: &std::collections::HashMap<K, u64>,
) -> bool {
    if is_scanning_breaks || !breaks_truncated {
        return false;
    }
    dismissed.get(editor_id).copied() != Some(generation)
}

/// Reconciles `draft` after deleting `deleted_group_id`.
///
/// Clears the draft if editing an existing rule belonging to the deleted group,
/// reassigns `group_id` to `fallback_group_id` if creating a new rule in that group,
/// and leaves drafts targeting other groups untouched.
pub fn reconcile_form_draft_after_group_delete(draft: &mut Option<PatternFormDraft>, deleted_group_id: &str, fallback_group_id: &str) {
    let Some(current) = draft.as_mut() else {
        return;
    };
    if current.group_id != deleted_group_id {
        return;
    }
    if current.editing_rule_id.is_some() {
        *draft = None;
    } else {
        current.group_id = fallback_group_id.to_string();
    }
}

/// Maximum number of distinct `(mode, query, case_insensitive, encoding)` entries kept in [`RuleValidationCache`].
const RULE_VALIDATION_CACHE_CAP: usize = 256;

type RuleValidationKey = (PatternMode, String, bool, Encoding);

/// Caches query validation results keyed by `(mode, query, case_insensitive, encoding)` across renders.
#[derive(Clone, Debug, Default)]
pub struct RuleValidationCache {
    entries: std::collections::HashMap<RuleValidationKey, Result<(), SearchParseError>>,
    #[cfg(test)]
    pub recompute_count: usize,
}

impl RuleValidationCache {
    pub fn validate(&mut self, mode: PatternMode, query: &str, case_insensitive: bool, encoding: Encoding) -> Result<(), SearchParseError> {
        let key = (mode, query.to_string(), case_insensitive, encoding);
        if let Some(cached) = self.entries.get(&key) {
            return cached.clone();
        }
        #[cfg(test)]
        {
            self.recompute_count += 1;
        }
        let res = validate_pattern_query(mode, query, case_insensitive, encoding);
        if self.entries.len() >= RULE_VALIDATION_CACHE_CAP {
            self.entries.clear();
        }
        self.entries.insert(key, res.clone());
        res
    }
}
