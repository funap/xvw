use super::*;
use crate::core::color::RgbaColor;
use crate::core::encoding::Encoding;
use std::sync::atomic::AtomicBool;

#[test]
fn test_pattern_color_presets_and_custom_hex() {
    for &preset in PatternPaletteColor::ALL_PRESETS {
        let key = preset.key();
        assert_eq!(PatternPaletteColor::from_key(key), Some(preset));
        let bg = PatternColor::Preset(preset).resolve_bg().expect("preset bg");
        assert!(bg.a > 0);
        let fg = PatternColor::Preset(preset).resolve_fg().expect("preset fg");
        assert_eq!(fg.a, 255);
    }

    assert_eq!(PatternColor::None.resolve_bg(), None);
    assert_eq!(PatternColor::None.resolve_fg(), None);

    let custom_bg = PatternColor::parse_custom_hex("#112233", true).expect("custom 6-digit bg");
    assert_eq!(custom_bg, PatternColor::Custom(RgbaColor::new(0x11, 0x22, 0x33, 0x73)));

    let custom_fg = PatternColor::parse_custom_hex("445566", false).expect("custom 6-digit fg");
    assert_eq!(custom_fg, PatternColor::Custom(RgbaColor::rgb(0x44, 0x55, 0x66)));

    let custom_rgba = PatternColor::parse_custom_hex("#11223380", true).expect("custom 8-digit");
    assert_eq!(custom_rgba, PatternColor::Custom(RgbaColor::new(0x11, 0x22, 0x33, 0x80)));

    assert_eq!(PatternColor::parse_custom_hex("あいう", true), None);
    assert_eq!(PatternColor::parse_custom_hex("#ZZZZZZ", false), None);
}

#[test]
fn test_collection_operations_and_unlimited_rules() {
    let mut col = PatternCollection::default();
    let g1 = col.groups[0].id.clone();
    let g2 = col.add_group("Protocol A");

    // Verify no artificial upper limit on rule count.
    for i in 0..150 {
        col.add_rule(Some(&g1), PatternRule::new(format!("Rule {i}"), PatternMode::Hex, format!("{:02X}", i % 256)));
    }
    assert_eq!(col.total_rules(), 150);

    let r_a = col.add_rule(Some(&g2), PatternRule::new("Header", PatternMode::Hex, "AA 55"));
    let r_b = col.add_rule(Some(&g2), PatternRule::new("Footer", PatternMode::Hex, "0D 0A"));
    assert_eq!(col.total_rules(), 152);

    assert!(col.move_rule_up(&r_b));
    assert_eq!(col.groups[1].rules[0].id, r_b);
    assert_eq!(col.groups[1].rules[1].id, r_a);

    let dup_id = col.duplicate_rule(&r_b, " (Copy)").expect("duplicated");
    assert_ne!(dup_id, r_b);
    assert_eq!(col.groups[1].rules[1].id, dup_id);
    assert_eq!(col.groups[1].rules[1].name, "Footer (Copy)");

    // Toggling group disables its rules from active_rules().
    assert!(col.toggle_group(&g2));
    assert!(!col.active_rules().any(|r| r.id == r_a || r.id == r_b));

    // Master toggle disables all rules.
    col.master_enabled = false;
    assert_eq!(col.active_rules().count(), 0);
}

#[test]
fn test_hex_wildcards_and_non_overlapping_scan() {
    let data = [0xAA, 0xAA, 0xAA, 0xAA, 0x45, 0x9B, 0x4F, 0x1B];
    let compiled_aa = compile_rule_query(PatternMode::Hex, "AA AA", false, Encoding::Ascii).expect("compile");
    let (matches, truncated) = find_non_overlapping_segmented(&data, &compiled_aa, &[], None, None, None);
    assert!(!truncated);
    assert_eq!(matches, vec![0..2, 2..4]);

    // Half-byte wildcard `4? ?B`
    let compiled_wild = compile_rule_query(PatternMode::Hex, "4? ?B", false, Encoding::Ascii).expect("compile");
    let (matches, _) = find_non_overlapping_segmented(&data, &compiled_wild, &[], None, None, None);
    assert_eq!(matches, vec![4..6, 6..8]);
}

#[test]
fn test_text_encoding_and_regex_zero_length_guard() {
    // UTF-16LE "AB" -> 41 00 42 00
    let data = b"\x00\x41\x00\x42\x00\xFF";
    let mut rule = PatternRule::new("UTF16", PatternMode::Text, "ab");
    rule.case_insensitive = true;
    rule.encoding = Some(Encoding::Utf16Le);
    let compiled = compile_pattern_rule(&rule, Encoding::Ascii).expect("compile utf16");
    let (matches, _) = find_non_overlapping_segmented(data, &compiled.compiled, &[], None, None, None);
    assert_eq!(matches, vec![1..5]);

    // Zero-length regex like `a*` must terminate and only emit non-empty matches.
    let compiled_zero = compile_rule_query(PatternMode::Regex, "a*", false, Encoding::Ascii).expect("compile regex");
    let (matches, _) = find_non_overlapping_segmented(b"baab", &compiled_zero, &[], None, None, None);
    assert_eq!(matches, vec![1..3]);
}

#[test]
fn test_viewport_highlights_priority_clipping_and_segments() {
    // Data: [0..4] = AA 55 01 02, [4..8] = 55 01 FF FF
    let data = [0xAA, 0x55, 0x01, 0x02, 0x55, 0x01, 0xFF, 0xFF];

    let mut r_high = PatternRule::new("Inner", PatternMode::Hex, "55 01");
    r_high.bg_color = PatternColor::Preset(PatternPaletteColor::Red);
    r_high.fg_color = PatternColor::Preset(PatternPaletteColor::White);

    let mut r_low = PatternRule::new("Packet", PatternMode::Hex, "AA 55 ?? ??");
    r_low.bg_color = PatternColor::Preset(PatternPaletteColor::Blue);
    r_low.fg_color = PatternColor::None;

    let mut col = PatternCollection::default();
    col.add_rule(None, r_high);
    col.add_rule(None, r_low);

    let compiled = compile_active_rules(&col, Encoding::Ascii);
    let spans = scan_viewport_highlights(&data, &compiled, &[], 0..8);

    // Expect: [0..1] Blue (Packet left remainder), [1..3] Red/White (Inner wins), [3..4] Blue (Packet right remainder), [4..6] Red/White
    assert_eq!(
        spans,
        vec![
            PatternHighlightSpan {
                range: 0..1,
                bg_color: PatternColor::Preset(PatternPaletteColor::Blue),
                fg_color: PatternColor::None,
            },
            PatternHighlightSpan {
                range: 1..3,
                bg_color: PatternColor::Preset(PatternPaletteColor::Red),
                fg_color: PatternColor::Preset(PatternPaletteColor::White),
            },
            PatternHighlightSpan {
                range: 3..4,
                bg_color: PatternColor::Preset(PatternPaletteColor::Blue),
                fg_color: PatternColor::None,
            },
            PatternHighlightSpan {
                range: 4..6,
                bg_color: PatternColor::Preset(PatternPaletteColor::Red),
                fg_color: PatternColor::Preset(PatternPaletteColor::White),
            },
        ]
    );

    // Viewport clipping: only 2..5 should return clipped spans [2..3], [3..4], [4..5]
    let clipped = scan_viewport_highlights(&data, &compiled, &[], 2..5);
    assert_eq!(clipped.iter().map(|s| s.range.clone()).collect::<Vec<_>>(), vec![2..3, 3..4, 4..5]);

    // Segment boundary between 0..2 and 2..8 prevents `55 01` at 1..3 and `AA 55 ?? ??` at 0..4 from straddling the gap.
    let seg_spans = scan_viewport_highlights(&data, &compiled, &[0..2, 2..8], 0..8);
    assert_eq!(seg_spans.iter().map(|s| s.range.clone()).collect::<Vec<_>>(), vec![4..6]);
}

#[test]
fn test_line_break_scan_modes_cap_and_cancellation() {
    // 0: 00 01 | 2: AA 55 | 4: 02 03 | 6: 0D 0A | 8: FF
    let data = [0x00, 0x01, 0xAA, 0x55, 0x02, 0x03, 0x0D, 0x0A, 0xFF];

    let mut r_before = PatternRule::new("Header", PatternMode::Hex, "AA 55");
    r_before.line_break = PatternLineBreak::Before;

    let mut r_after = PatternRule::new("CRLF", PatternMode::Hex, "0D 0A");
    r_after.line_break = PatternLineBreak::After;

    let mut r_both = PatternRule::new("Mid", PatternMode::Hex, "02 03");
    r_both.line_break = PatternLineBreak::Both;

    let mut col = PatternCollection::default();
    col.add_rule(None, r_before);
    col.add_rule(None, r_after);
    col.add_rule(None, r_both);

    let compiled = compile_active_line_break_rules(&col, Encoding::Ascii);
    let result = scan_pattern_line_breaks(&data, &compiled, &[], MAX_PATTERN_LINE_BREAKS, None);
    assert!(!result.cancelled);
    assert!(!result.truncated);
    // Before AA 55 -> 2; Both 02 03 -> 4, 6; After 0D 0A -> 8
    assert_eq!(result.breaks, vec![2, 4, 6, 8]);

    // Safety cap test: matching every byte `00` with max_breaks = 3
    let zeros = vec![0u8; 20];
    let mut r_zero = PatternRule::new("Zero", PatternMode::Hex, "00");
    r_zero.line_break = PatternLineBreak::After;
    let c_zero = vec![compile_pattern_rule(&r_zero, Encoding::Ascii).expect("compile")];
    let capped = scan_pattern_line_breaks(&zeros, &c_zero, &[], 3, None);
    assert!(capped.truncated);
    assert_eq!(capped.breaks, vec![1, 2, 3]);

    // Cancellation test
    let cancel = AtomicBool::new(true);
    let cancelled = scan_pattern_line_breaks(&zeros, &c_zero, &[], 100, Some(&cancel));
    assert!(cancelled.cancelled);
    assert!(cancelled.breaks.is_empty());
}

#[test]
fn test_single_shot_next_and_prev_navigation() {
    let data = b"xxERRxxERRxx";
    let rule = PatternRule::new("ERR", PatternMode::Text, "ERR");

    assert_eq!(find_next_rule_match(data, &rule, Encoding::Ascii, 0, &[]), Ok(Some((2..5, false))));
    assert_eq!(find_next_rule_match(data, &rule, Encoding::Ascii, 3, &[]), Ok(Some((7..10, false))));
    assert_eq!(find_next_rule_match(data, &rule, Encoding::Ascii, 8, &[]), Ok(Some((2..5, true))));

    assert_eq!(find_prev_rule_match(data, &rule, Encoding::Ascii, 10, &[]), Ok(Some((7..10, false))));
    assert_eq!(find_prev_rule_match(data, &rule, Encoding::Ascii, 7, &[]), Ok(Some((2..5, false))));
    assert_eq!(find_prev_rule_match(data, &rule, Encoding::Ascii, 2, &[]), Ok(Some((7..10, true))));
}

#[test]
fn test_toml_codec_roundtrip_and_resilience() {
    let mut col = PatternCollection::default();
    let g2 = col.add_group("Frames");

    let mut r1 = PatternRule::new("Sync", PatternMode::Hex, "AA 55 ??");
    r1.bg_color = PatternColor::Preset(PatternPaletteColor::Cyan);
    r1.fg_color = PatternColor::Custom(RgbaColor::rgb(0xFF, 0xEE, 0x00));
    r1.line_break = PatternLineBreak::Before;
    col.add_rule(Some(&g2), r1);

    let mut r2 = PatternRule::new("Error", PatternMode::Regex, "ERR_[0-9]+");
    r2.case_insensitive = true;
    r2.encoding = Some(Encoding::Utf8);
    r2.bg_color = PatternColor::None;
    r2.fg_color = PatternColor::Preset(PatternPaletteColor::Red);
    r2.line_break = PatternLineBreak::After;
    col.add_rule(Some(&g2), r2);

    let toml_text = to_toml_string(&col).expect("serialize");
    let decoded = from_toml_str(&toml_text).expect("deserialize");
    assert_eq!(decoded, col);

    // Malformed field resilience & duplicate ID healing
    let weird = r#"
schema_version = 99
master_enabled = "not-a-bool"

[[groups]]
id = "dup"
name = "A"
[[groups.rules]]
id = "r1"
name = "First"
mode = "unknown-mode"
query = "FF"
bg_color = "invalid-color"
line_break = "bogus"

[[groups]]
id = "dup"
name = "B"
[[groups.rules]]
id = "r1"
name = "Second"
mode = "text"
query = "OK"
"#;
    let healed = from_toml_str(weird).expect("resilient parse");
    assert!(healed.master_enabled);
    assert_eq!(healed.groups.len(), 2);
    assert_ne!(healed.groups[0].id, healed.groups[1].id);
    assert_ne!(healed.groups[0].rules[0].id, healed.groups[1].rules[0].id);
    assert_eq!(healed.groups[0].rules[0].mode, PatternMode::Hex);
    assert_eq!(healed.groups[0].rules[0].bg_color, PatternColor::None);
    assert_eq!(healed.groups[0].rules[0].line_break, PatternLineBreak::None);
}

#[test]
fn test_loaded_ids_advance_counters_and_prevent_group_or_rule_collisions() {
    // Simulate a persisted patterns.toml loaded after restart whose numeric IDs sit ahead of or at the counter.
    let persisted = r#"
schema_version = 1
master_enabled = true

[[groups]]
id = ""
name = "MissingFirst"

[[groups]]
id = "grp-50000"
name = "Default"
[[groups.rules]]
id = "pat-50000"
name = "Existing"
mode = "hex"
query = "AA"
"#;

    let mut col = from_toml_str(persisted).expect("parse persisted");
    assert_eq!(col.groups.len(), 2);
    assert_ne!(col.groups[0].id, col.groups[1].id);
    assert_eq!(col.groups[1].id, "grp-50000");

    // Adding a new group must never collide with any existing group ID (including Default).
    let added_gid = col.add_group("New Group");
    assert_ne!(added_gid, col.groups[0].id);
    assert_ne!(added_gid, col.groups[1].id);
    assert!(col.rename_group(&added_gid, "Renamed"));
    assert_eq!(col.groups[1].name, "Default");
    assert_eq!(col.groups[2].name, "Renamed");

    // Adding a rule with a colliding ID or a fresh rule must always produce a unique rule ID.
    let mut dup_rule = PatternRule::new("DupID", PatternMode::Hex, "BB");
    dup_rule.id = "pat-50000".to_string();
    let assigned_rid = col.add_rule(Some(&added_gid), dup_rule);
    assert_ne!(assigned_rid, "pat-50000");

    let dup_copy_id = col.duplicate_rule("pat-50000", " (copy)").expect("duplicate");
    assert_ne!(dup_copy_id, "pat-50000");
    assert_ne!(dup_copy_id, assigned_rid);
}
