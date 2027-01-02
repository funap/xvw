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
fn test_validate_pattern_query() {
    assert!(validate_pattern_query(PatternMode::Hex, "AA ?? 4?", false, Encoding::Ascii).is_ok());
    assert!(validate_pattern_query(PatternMode::Hex, "ZZ", false, Encoding::Ascii).is_err());
    assert!(validate_pattern_query(PatternMode::Text, "ERROR", true, Encoding::Utf16Le).is_ok());
    assert!(validate_pattern_query(PatternMode::Regex, r"ERR_[0-9]+", false, Encoding::Ascii).is_ok());
    assert!(validate_pattern_query(PatternMode::Regex, "[unclosed", false, Encoding::Ascii).is_err());
}

#[test]
fn test_format_pattern_rule_tooltip() {
    let mut hex_rule = PatternRule::new("Sync", PatternMode::Hex, "AA 55");
    hex_rule.encoding = Some(Encoding::ShiftJis);
    assert_eq!(format_pattern_rule_tooltip(&hex_rule), "[HEX] AA 55");

    let text_auto = PatternRule::new("Err", PatternMode::Text, "ERR");
    assert_eq!(format_pattern_rule_tooltip(&text_auto), "[TXT] ERR");

    let mut text_sjis = PatternRule::new("JP", PatternMode::Text, "設定");
    text_sjis.encoding = Some(Encoding::ShiftJis);
    assert_eq!(format_pattern_rule_tooltip(&text_sjis), format!("[TXT / {}] 設定", Encoding::ShiftJis.label()));

    let mut regex_utf8 = PatternRule::new("Re", PatternMode::Regex, "ERR_[0-9]+");
    regex_utf8.encoding = Some(Encoding::Utf8);
    assert_eq!(
        format_pattern_rule_tooltip(&regex_utf8),
        format!("[REG / {}] ERR_[0-9]+", Encoding::Utf8.label())
    );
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

#[test]
fn test_color_picker_conversions_and_featured_swatches() {
    use super::color_palette::{ColorTarget, featured_colors_for, pattern_color_from_picker, picker_hsla_for};
    use crate::core::color::RgbaColor;
    use gpui_kit::Hsla;

    // Featured swatches stay bounded to 12 to fit gpui_kit's ColorPicker popover row.
    assert_eq!(featured_colors_for(ColorTarget::Background).len(), 12);
    assert_eq!(featured_colors_for(ColorTarget::Foreground).len(), 12);

    // Preset round-trips cleanly through Hsla for both background and foreground.
    let bg_preset = PatternColor::Preset(PatternPaletteColor::Blue);
    let bg_hsla = picker_hsla_for(ColorTarget::Background, bg_preset).expect("bg hsla");
    assert_eq!(pattern_color_from_picker(ColorTarget::Background, Some(bg_hsla)), bg_preset);

    let fg_preset = PatternColor::Preset(PatternPaletteColor::Green);
    let fg_hsla = picker_hsla_for(ColorTarget::Foreground, fg_preset).expect("fg hsla");
    assert_eq!(pattern_color_from_picker(ColorTarget::Foreground, Some(fg_hsla)), fg_preset);

    // Custom colors preserve RGBA for background and opaque RGB for foreground.
    let custom_bg = RgbaColor::new(0x12, 0x34, 0x56, 0x80);
    assert_eq!(
        pattern_color_from_picker(ColorTarget::Background, Some(Hsla::from(custom_bg))),
        PatternColor::Custom(custom_bg)
    );
    assert_eq!(
        pattern_color_from_picker(ColorTarget::Foreground, Some(Hsla::from(custom_bg))),
        PatternColor::Custom(RgbaColor::rgb(0x12, 0x34, 0x56))
    );

    // None and fully transparent map to PatternColor::None.
    assert_eq!(picker_hsla_for(ColorTarget::Background, PatternColor::None), None);
    assert_eq!(pattern_color_from_picker(ColorTarget::Background, None), PatternColor::None);
    assert_eq!(
        pattern_color_from_picker(ColorTarget::Background, Some(Hsla::from(RgbaColor::transparent()))),
        PatternColor::None
    );
}

#[test]
fn test_should_show_breaks_truncated_banner_hides_while_scanning_and_tracks_per_editor() {
    use std::collections::HashMap;

    let mut dismissed: HashMap<u64, u64> = HashMap::new();
    // Hidden while scanning even if stale truncated flag is still true.
    assert!(!should_show_breaks_truncated_banner(true, true, &1, 5, &dismissed));
    // Hidden when not truncated.
    assert!(!should_show_breaks_truncated_banner(false, false, &1, 5, &dismissed));
    // Shown when done scanning and truncated.
    assert!(should_show_breaks_truncated_banner(false, true, &1, 5, &dismissed));
    // Dismissing editor 1 generation 5 hides only editor 1 at generation 5.
    dismissed.insert(1, 5);
    assert!(!should_show_breaks_truncated_banner(false, true, &1, 5, &dismissed));
    // Editor 2 stays visible at generation 5, and editor 1 reappears on a newer generation.
    assert!(should_show_breaks_truncated_banner(false, true, &2, 5, &dismissed));
    assert!(should_show_breaks_truncated_banner(false, true, &1, 6, &dismissed));
}

#[test]
fn test_reconcile_form_draft_after_group_delete() {
    // Editing an existing rule in the deleted group clears the draft.
    let rule = PatternRule::new("Sync", PatternMode::Hex, "AA 55");
    let mut edit_in_deleted = Some(PatternFormDraft::from_rule("grp-del".to_string(), &rule));
    reconcile_form_draft_after_group_delete(&mut edit_in_deleted, "grp-del", "grp-keep");
    assert!(edit_in_deleted.is_none());

    // Creating a new rule in the deleted group reassigns it to the fallback group.
    let mut new_in_deleted = Some(PatternFormDraft::new_rule("grp-del".to_string()));
    reconcile_form_draft_after_group_delete(&mut new_in_deleted, "grp-del", "grp-keep");
    assert_eq!(new_in_deleted.as_ref().map(|d| d.group_id.as_str()), Some("grp-keep"));

    // Draft targeting another group is left untouched.
    let mut unrelated = Some(PatternFormDraft::from_rule("grp-other".to_string(), &rule));
    reconcile_form_draft_after_group_delete(&mut unrelated, "grp-del", "grp-keep");
    assert_eq!(unrelated.as_ref().map(|d| d.group_id.as_str()), Some("grp-other"));
}

#[test]
fn test_rule_validation_cache_reuses_unchanged_inputs() {
    let mut cache = RuleValidationCache::default();
    assert!(cache.validate(PatternMode::Hex, "AA 55", false, Encoding::Ascii).is_ok());
    assert_eq!(cache.recompute_count, 1);

    // Same key hits cache without recompiling.
    assert!(cache.validate(PatternMode::Hex, "AA 55", false, Encoding::Ascii).is_ok());
    assert_eq!(cache.recompute_count, 1);

    // Changing any key field recomputes.
    assert!(cache.validate(PatternMode::Hex, "AA 55 ZZ", false, Encoding::Ascii).is_err());
    assert_eq!(cache.recompute_count, 2);
    assert!(cache.validate(PatternMode::Text, "AA 55 ZZ", false, Encoding::Ascii).is_ok());
    assert_eq!(cache.recompute_count, 3);
    assert!(cache.validate(PatternMode::Text, "AA 55 ZZ", true, Encoding::Ascii).is_ok());
    assert_eq!(cache.recompute_count, 4);
    assert!(cache.validate(PatternMode::Text, "AA 55 ZZ", true, Encoding::Utf8).is_ok());
    assert_eq!(cache.recompute_count, 5);

    // Alternating back to earlier keys hits the bounded map cache without recomputing.
    assert!(cache.validate(PatternMode::Hex, "AA 55", false, Encoding::Ascii).is_ok());
    assert!(cache.validate(PatternMode::Hex, "AA 55 ZZ", false, Encoding::Ascii).is_err());
    assert_eq!(cache.recompute_count, 5);
}

#[test]
fn test_color_picker_anchor_matches_orientation() {
    use super::color_palette::color_picker_anchor;
    use crate::core::panel_layout::PanelOrientation;
    use gpui_kit::Anchor;

    assert_eq!(color_picker_anchor(PanelOrientation::Horizontal), Anchor::BottomLeft);
    assert_eq!(color_picker_anchor(PanelOrientation::Vertical), Anchor::TopLeft);
}
