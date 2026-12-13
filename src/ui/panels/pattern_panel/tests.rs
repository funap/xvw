use super::model::*;
use crate::core::encoding::Encoding;
use crate::core::pattern::{PatternColor, PatternLineBreak, PatternMode, PatternPaletteColor, PatternRule};

#[test]
fn test_pattern_rule_matches_filter() {
    let rule = PatternRule::new("Frame Sync", PatternMode::Hex, "AA 55 ??");
    assert!(pattern_rule_matches_filter(&rule, "Serial", ""));
    assert!(pattern_rule_matches_filter(&rule, "Serial", "sync"));
    assert!(pattern_rule_matches_filter(&rule, "Serial", "aa 55"));
    assert!(pattern_rule_matches_filter(&rule, "Serial", "serial"));
    assert!(pattern_rule_matches_filter(&rule, "Serial", "hex"));
    assert!(!pattern_rule_matches_filter(&rule, "Serial", "ethernet"));
}

#[test]
fn test_format_selection_bytes_as_hex() {
    assert_eq!(format_selection_bytes_as_hex(&[], 64), "");
    assert_eq!(format_selection_bytes_as_hex(&[0xaa, 0x55, 0x01, 0xff], 64), "AA 55 01 FF");
    assert_eq!(format_selection_bytes_as_hex(&[0x01, 0x02, 0x03, 0x04], 2), "01 02");
}

#[test]
fn test_validate_pattern_query_and_encoding_cycle() {
    assert!(validate_pattern_query(PatternMode::Hex, "AA ?? 4?", false, Encoding::Ascii).is_ok());
    assert!(validate_pattern_query(PatternMode::Hex, "ZZ", false, Encoding::Ascii).is_err());
    assert!(validate_pattern_query(PatternMode::Text, "ERROR", true, Encoding::Utf16Le).is_ok());
    assert!(validate_pattern_query(PatternMode::Regex, r"ERR_[0-9]+", false, Encoding::Ascii).is_ok());
    assert!(validate_pattern_query(PatternMode::Regex, "[unclosed", false, Encoding::Ascii).is_err());

    let mut enc = None;
    for _ in 0..PATTERN_ENCODING_OPTIONS.len() {
        enc = next_pattern_encoding(enc);
    }
    assert_eq!(enc, None);
}

#[test]
fn test_pattern_form_draft_from_rule_preserves_fields() {
    let mut rule = PatternRule::new("CRLF", PatternMode::Hex, "0D 0A");
    rule.enabled = false;
    rule.bg_color = PatternColor::Preset(PatternPaletteColor::Yellow);
    rule.fg_color = PatternColor::Preset(PatternPaletteColor::Black);
    rule.line_break = PatternLineBreak::After;

    let draft = PatternFormDraft::from_rule("grp-1".to_string(), &rule);
    assert_eq!(draft.editing_rule_id.as_deref(), Some(rule.id.as_str()));
    assert_eq!(draft.group_id, "grp-1");
    assert!(!draft.enabled);
    assert_eq!(draft.bg_color, PatternColor::Preset(PatternPaletteColor::Yellow));
    assert_eq!(draft.fg_color, PatternColor::Preset(PatternPaletteColor::Black));
    assert_eq!(draft.line_break, PatternLineBreak::After);
}
