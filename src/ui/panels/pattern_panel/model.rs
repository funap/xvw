//! Pure UI helpers, filtering, validation, and draft state for `PatternPanel`.

use crate::core::encoding::Encoding;
use crate::core::pattern::{PatternColor, PatternLineBreak, PatternMode, PatternPaletteColor, PatternRule, compile_rule_query};
use crate::core::search::SearchParseError;
use rust_i18n::t;

/// Maximum number of selected bytes converted into a pre-filled Hex pattern from HexView context menu.
pub const MAX_SELECTION_PATTERN_BYTES: usize = 64;

/// Common encodings exposed directly in the PatternPanel rule editor.
/// `None` means "follow the active editor's current display encoding".
pub const PATTERN_ENCODING_OPTIONS: &[Option<Encoding>] = &[
    None,
    Some(Encoding::Ascii),
    Some(Encoding::Utf8),
    Some(Encoding::Utf16Le),
    Some(Encoding::Utf16Be),
    Some(Encoding::ShiftJis),
    Some(Encoding::EucJp),
    Some(Encoding::Gbk),
    Some(Encoding::Iso8859_1),
];

/// Returns the next encoding option in `PATTERN_ENCODING_OPTIONS` (wrapping around).
pub fn next_pattern_encoding(current: Option<Encoding>) -> Option<Encoding> {
    let idx = PATTERN_ENCODING_OPTIONS.iter().position(|&e| e == current).unwrap_or(0);
    PATTERN_ENCODING_OPTIONS[(idx + 1) % PATTERN_ENCODING_OPTIONS.len()]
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

/// Compact badge shown on rule rows when logical line break is enabled.
pub fn pattern_line_break_badge(lb: PatternLineBreak) -> Option<String> {
    match lb {
        PatternLineBreak::None => None,
        PatternLineBreak::Before => Some(format!("↵ {}", t!("panel.pattern.line_break_before"))),
        PatternLineBreak::After => Some(format!("↵ {}", t!("panel.pattern.line_break_after"))),
        PatternLineBreak::Both => Some(format!("↵ {}", t!("panel.pattern.line_break_both"))),
    }
}

/// Localized tooltip label for a [`PatternPaletteColor`].
pub fn pattern_palette_color_name(color: PatternPaletteColor) -> String {
    match color {
        PatternPaletteColor::Red => t!("panel.pattern.color_red").into_owned(),
        PatternPaletteColor::Orange => t!("panel.pattern.color_orange").into_owned(),
        PatternPaletteColor::Amber => t!("panel.pattern.color_amber").into_owned(),
        PatternPaletteColor::Yellow => t!("panel.pattern.color_yellow").into_owned(),
        PatternPaletteColor::Green => t!("panel.pattern.color_green").into_owned(),
        PatternPaletteColor::Teal => t!("panel.pattern.color_teal").into_owned(),
        PatternPaletteColor::Cyan => t!("panel.pattern.color_cyan").into_owned(),
        PatternPaletteColor::Blue => t!("panel.pattern.color_blue").into_owned(),
        PatternPaletteColor::Indigo => t!("panel.pattern.color_indigo").into_owned(),
        PatternPaletteColor::Purple => t!("panel.pattern.color_purple").into_owned(),
        PatternPaletteColor::Pink => t!("panel.pattern.color_pink").into_owned(),
        PatternPaletteColor::Gray => t!("panel.pattern.color_gray").into_owned(),
        PatternPaletteColor::White => t!("panel.pattern.color_white").into_owned(),
        PatternPaletteColor::Black => t!("panel.pattern.color_black").into_owned(),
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
