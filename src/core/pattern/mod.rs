//! Pure domain engine for pattern matching: rules, groups, color palettes,
//! viewport highlight scanning, conditional line-break scanning, and TOML codec.

pub mod codec;
pub mod matcher;
pub mod model;

#[cfg(test)]
mod tests;

pub use codec::{PatternCodecError, from_toml_str, to_toml_string};
pub use matcher::{
    CompiledPatternRule, MAX_PATTERN_LINE_BREAKS, PatternBreakScanResult, PatternHighlightSpan, compile_active_line_break_rules, compile_active_rules,
    compile_pattern_rule, compile_rule_query, find_next_rule_match, find_non_overlapping_segmented, find_prev_rule_match, scan_pattern_line_breaks,
    scan_viewport_highlights,
};
pub use model::{PatternCollection, PatternColor, PatternGroup, PatternLineBreak, PatternMode, PatternPaletteColor, PatternRule, generate_rule_id};
