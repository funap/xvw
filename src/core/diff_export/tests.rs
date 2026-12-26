use super::*;
use crate::core::address_map::{AddressMap, MemorySegment};
use crate::core::checksum::{crc32, sha256};
use crate::core::diff::compute_simple_diff;
use crate::core::encoding::Encoding;
use crate::core::format::HexCase;
use crate::core::radix::{ByteGroupSize, DisplayRadix};
use std::path::Path;

fn side<'a>(name: &'a str, data: &'a [u8], address_map: &'a AddressMap) -> DiffHtmlSideInput<'a> {
    DiffHtmlSideInput {
        display_name: name,
        full_path: None,
        data,
        address_map,
        is_dirty: false,
        is_read_only: false,
        sha256: None,
        crc32: None,
    }
}

fn default_config() -> DiffHtmlExportConfig {
    DiffHtmlExportConfig {
        settings: DiffHtmlExportSettings::default(),
        display: DiffHtmlDisplayConfig::standard_hex(HexCase::Lower),
        palette: DiffHtmlPalette::default_light(),
        generated_at_utc: "2026-12-05 12:00:00 UTC".to_string(),
    }
}

#[test]
fn test_identical_files_report_shows_identical_badge_and_100_percent() {
    let data = vec![0x41u8; 64];
    let diff = compute_simple_diff(&data, &data);
    let map = AddressMap::default();
    let left = side("a.bin", &data, &map);
    let right = side("b.bin", &data, &map);

    let html = render_diff_html_to_string(&left, &right, &diff, &default_config());
    assert!(html.contains("Identical"));
    assert!(html.contains("100.00% identical"));
    assert!(html.contains("64 identical bytes omitted"));
    assert!(!html.contains("Difference Index"));
}

#[test]
fn test_header_decluttered_generated_top_right_and_subgrid_alignment() {
    let left_data = b"ABCDEFGH";
    let right_data = b"ABXXEFGH";
    let diff = compute_simple_diff(left_data, right_data);
    let map = AddressMap::single_segment(0x1000, left_data.len());
    let mut cfg = default_config();
    cfg.display.encoding = Encoding::Utf8;

    let html = render_diff_html_to_string(&side("left.bin", left_data, &map), &side("right.bin", right_data, &map), &diff, &cfg);

    // Clutter metadata pills are removed
    assert!(!html.contains("xvw v"));
    assert!(!html.contains("Encoding:"));
    assert!(!html.contains("B/row"));
    assert!(!html.contains("HEX /"));
    assert!(!html.contains("Scope:"));
    assert!(!html.contains("Address Map:"));
    assert!(!html.contains("class=\"meta-pills\""));

    // Quiet top-right Generated timestamp
    assert!(html.contains("<div class=\"header-top\">"));
    assert!(html.contains("<div class=\"generated-at\">Generated: 2026-12-05 12:00:00 UTC</div>"));

    // Shared grid + subgrid column alignment for Offset / Left / Right headers and rows
    assert!(html.contains("grid-template-columns: subgrid;"));
    assert!(html.contains("--gutter-w: calc("));
    assert!(html.contains("side-hdr-unified"));
}

#[test]
fn test_embedded_palette_and_no_html_theme_switcher() {
    let left_data = b"ABCD";
    let right_data = b"ABXY";
    let diff = compute_simple_diff(left_data, right_data);
    let map = AddressMap::default();

    // Light palette with view toggles enabled: layout switcher exists, theme switcher does NOT
    let mut light_cfg = default_config();
    light_cfg.settings.interactive = true;
    light_cfg.settings.interactive_view_toggles = true;
    light_cfg.palette = DiffHtmlPalette::default_light();
    light_cfg.palette.bg = "#fafafa".to_string();

    let html_light = render_diff_html_to_string(&side("l.bin", left_data, &map), &side("r.bin", right_data, &map), &diff, &light_cfg);
    assert!(html_light.contains("data-theme-mode=\"light\""));
    assert!(html_light.contains("color-scheme: light;"));
    assert!(html_light.contains("--bg: #fafafa;"));
    assert!(html_light.contains("--btn-bg:"));
    assert!(html_light.contains("--btn-fg:"));
    assert!(html_light.contains("--btn-hover-bg:"));
    assert!(html_light.contains("--btn-hover-fg:"));
    assert!(html_light.contains("--btn-active-bg:"));
    assert!(html_light.contains("--btn-active-fg:"));
    assert!(html_light.contains("--btn-active-hover-bg:"));
    assert!(html_light.contains("--btn-active-hover-fg:"));
    assert!(html_light.contains(".tb-btn:hover:not(:disabled):not(.is-active)"));
    assert!(html_light.contains(".tb-btn.is-active:hover:not(:disabled)"));
    assert!(html_light.contains("data-set-layout=\"side-by-side\""));
    assert!(!html_light.contains("data-set-theme"));
    assert!(!html_light.contains("prefers-color-scheme: dark"));

    // Dark palette embeds dark mode + custom colors safely (CSS injection characters stripped)
    let mut dark_cfg = default_config();
    dark_cfg.palette = DiffHtmlPalette::default_dark();
    dark_cfg.palette.bg = "#1a1b26;<script>".to_string();
    let html_dark = render_diff_html_to_string(&side("l.bin", left_data, &map), &side("r.bin", right_data, &map), &diff, &dark_cfg);
    assert!(html_dark.contains("data-theme-mode=\"dark\""));
    assert!(html_dark.contains("color-scheme: dark;"));
    assert!(html_dark.contains("--bg: #1a1b26script;"));
    assert!(!html_dark.contains("<script>alert"));
}

#[test]
fn test_empty_files_and_empty_vs_non_empty() {
    let map = AddressMap::default();
    let empty_diff = compute_simple_diff(&[], &[]);
    let html_empty = render_diff_html_to_string(&side("l.bin", &[], &map), &side("r.bin", &[], &map), &empty_diff, &default_config());
    assert!(html_empty.contains("Both files are empty (0 bytes)."));
    assert!(html_empty.contains("Identical"));

    let right_data = b"HELLO";
    let diff_add = compute_simple_diff(&[], right_data);
    let html_add = render_diff_html_to_string(&side("l.bin", &[], &map), &side("r.bin", right_data, &map), &diff_add, &default_config());
    assert!(html_add.contains("Added: 5 B"));
    assert!(html_add.contains("st-add"));
    assert!(html_add.contains("st-empty"));
}

#[test]
fn test_modified_removed_added_classification_and_stats() {
    let left_data = b"ABCDEFGH_REMOVED";
    let right_data = b"ABXXEFGH";
    let diff = compute_simple_diff(left_data, right_data);
    let stats = compute_diff_byte_stats(left_data.len(), right_data.len(), &diff);

    assert_eq!(stats.left_len, 16);
    assert_eq!(stats.right_len, 8);
    assert_eq!(stats.modified_bytes, 2);
    assert_eq!(stats.removed_bytes, 8);
    assert_eq!(stats.added_bytes, 0);
    assert_eq!(stats.equal_bytes, 6);
    assert_eq!(stats.total_diff_bytes, 10);
    assert_eq!(stats.diff_chunk_count, 2);

    let map = AddressMap::default();
    let html = render_diff_html_to_string(
        &side("left.bin", left_data, &map),
        &side("right.bin", right_data, &map),
        &diff,
        &default_config(),
    );
    assert!(html.contains("Modified: 2 B"));
    assert!(html.contains("Removed: 8 B"));
    assert!(html.contains("Added: 0 B"));
    assert!(html.contains("st-mod"));
    assert!(html.contains("st-rem"));
}

#[test]
fn test_context_folding_vs_all_rows_and_adjacent_merge() {
    // 10 rows of 16 bytes = 160 bytes; diffs in row 0 and row 9, plus row 3+4 merge test
    let mut left_data = vec![0x00u8; 160];
    let mut right_data = vec![0x00u8; 160];
    left_data[2] = 0xAA;
    right_data[2] = 0xBB;
    left_data[145] = 0xCC;
    right_data[145] = 0xDD;

    let diff = compute_simple_diff(&left_data, &right_data);
    let mut cfg = default_config();
    cfg.settings.scope = DiffHtmlScope::Context;
    cfg.settings.context_rows = 1;

    let plan = estimate_diff_html_plan(left_data.len(), right_data.len(), &diff, &cfg.settings, 16);
    // Chunk 0 at row 0 -> 0..2; Chunk 1 at row 9 -> 8..10
    assert_eq!(plan.row_ranges, vec![0..2, 8..10]);
    assert_eq!(plan.exported_rows, 4);
    assert!(!plan.truncated);

    let map = AddressMap::default();
    let html = render_diff_html_to_string(&side("l.bin", &left_data, &map), &side("r.bin", &right_data, &map), &diff, &cfg);
    assert!(html.contains("96 identical bytes omitted"));

    // Context rows = 4 merges 0..5 and 5..10 into 0..10
    cfg.settings.context_rows = 4;
    let merged_plan = estimate_diff_html_plan(left_data.len(), right_data.len(), &diff, &cfg.settings, 16);
    assert_eq!(merged_plan.row_ranges, vec![0..10]);

    // All rows
    cfg.settings.scope = DiffHtmlScope::All;
    let all_plan = estimate_diff_html_plan(left_data.len(), right_data.len(), &diff, &cfg.settings, 16);
    assert_eq!(all_plan.row_ranges, vec![0..10]);
    assert_eq!(all_plan.exported_rows, 10);
}

#[test]
fn test_max_rows_truncation_and_omitted_chunk_count() {
    let mut left_data = vec![0x00u8; 16 * 10];
    let mut right_data = vec![0x00u8; 16 * 10];
    left_data[0] = 0x01;
    right_data[0] = 0x02;
    left_data[16 * 5] = 0x01;
    right_data[16 * 5] = 0x02;
    left_data[16 * 9] = 0x01;
    right_data[16 * 9] = 0x02;

    let diff = compute_simple_diff(&left_data, &right_data);
    let mut cfg = default_config();
    cfg.settings.scope = DiffHtmlScope::All;
    cfg.settings.max_rows = 6;

    let plan = estimate_diff_html_plan(left_data.len(), right_data.len(), &diff, &cfg.settings, 16);
    assert!(plan.truncated);
    assert_eq!(plan.planned_rows, 10);
    assert_eq!(plan.exported_rows, 6);
    assert_eq!(plan.exported_diff_chunks, 2);
    assert_eq!(plan.omitted_diff_chunks, 1);
    assert_eq!(plan.truncated_after_offset, Some(96));

    let map = AddressMap::default();
    let html = render_diff_html_to_string(&side("l.bin", &left_data, &map), &side("r.bin", &right_data, &map), &diff, &cfg);
    assert!(html.contains("Output truncated at row cap:"));
    assert!(html.contains("exported 6 of 10 planned rows"));
    assert!(html.contains("1 differing chunk omitted."));
    assert!(html.contains("(omitted)"));
}

#[test]
fn test_interactive_toggles_emit_exact_controls_and_scripts() {
    let left_data = b"ABCD";
    let right_data = b"ABXD";
    let diff = compute_simple_diff(left_data, right_data);
    let map = AddressMap::default();

    // 1. Static HTML: interactive = false emits zero <script>, toolbar, or inspector
    let mut cfg = default_config();
    cfg.settings.interactive = false;
    let html_static = render_diff_html_to_string(&side("l.bin", left_data, &map), &side("r.bin", right_data, &map), &diff, &cfg);
    assert!(!html_static.contains("<script>"));
    assert!(!html_static.contains("id=\"xvw-toolbar\""));
    assert!(!html_static.contains("id=\"xvw-inspector\""));
    assert!(!html_static.contains("data-v="));

    // 2. Interactive enabled, only navigation enabled
    cfg.settings.interactive = true;
    cfg.settings.interactive_navigation = true;
    cfg.settings.interactive_view_toggles = false;
    cfg.settings.interactive_inspector = false;
    let html_nav = render_diff_html_to_string(&side("l.bin", left_data, &map), &side("r.bin", right_data, &map), &diff, &cfg);
    assert!(html_nav.contains("<script>"));
    assert!(html_nav.contains("id=\"btn-next-diff\""));
    assert!(!html_nav.contains("data-set-layout"));
    assert!(!html_nav.contains("id=\"xvw-inspector\""));
    assert!(!html_nav.contains("data-v="));

    // 3. Interactive enabled, only inspector enabled
    cfg.settings.interactive_navigation = false;
    cfg.settings.interactive_view_toggles = false;
    cfg.settings.interactive_inspector = true;
    let html_insp = render_diff_html_to_string(&side("l.bin", left_data, &map), &side("r.bin", right_data, &map), &diff, &cfg);
    assert!(html_insp.contains("<script>"));
    assert!(html_insp.contains("id=\"xvw-inspector\""));
    assert!(html_insp.contains("data-v=\""));
    assert!(!html_insp.contains("id=\"xvw-toolbar\""));
    assert!(!html_insp.contains("id=\"btn-next-diff\""));

    // 4. Master interactive true, all 3 sub-toggles false -> no <script>
    cfg.settings.interactive_inspector = false;
    let html_none = render_diff_html_to_string(&side("l.bin", left_data, &map), &side("r.bin", right_data, &map), &diff, &cfg);
    assert!(!html_none.contains("<script>"));
    assert!(!html_none.contains("id=\"xvw-toolbar\""));
}

#[test]
fn test_html_escaping_xss_and_bidi_sanitization() {
    let left_data = b"<script>alert(1)</script>\xE2\x80\xAE";
    let right_data = b"<script>alert(2)</script>\xE2\x80\xAE";
    let diff = compute_simple_diff(left_data, right_data);
    let map = AddressMap::default();
    let bad_name = "evil_<script>\"'\u{202E}name.bin";
    let bad_path = "/tmp/<img onerror=alert(1)>/\u{202E}file.bin";

    let mut cfg = default_config();
    cfg.settings.interactive = false;
    cfg.settings.include_full_paths = true;

    let left_input = DiffHtmlSideInput {
        display_name: bad_name,
        full_path: Some(bad_path),
        data: left_data,
        address_map: &map,
        is_dirty: true,
        is_read_only: true,
        sha256: None,
        crc32: None,
    };
    let right_input = side("ok.bin", right_data, &map);

    let html = render_diff_html_to_string(&left_input, &right_input, &diff, &cfg);
    assert!(!html.contains("<script>"));
    assert!(!html.contains("<img "));
    assert!(!html.contains('\u{202E}'));
    assert!(html.contains("&lt;script&gt;"));
    assert!(html.contains("Unsaved"));
    assert!(html.contains("Read-only"));
    assert!(html.contains("/tmp/&lt;img onerror=alert(1)&gt;/.file.bin"));
}

#[test]
fn test_full_paths_and_checksums_toggles() {
    let left_data = b"1234";
    let right_data = b"1294";
    let diff = compute_simple_diff(left_data, right_data);
    let map = AddressMap::default();

    let expected_sha: String = sha256(left_data).iter().map(|b| format!("{b:02x}")).collect();
    let expected_crc = format!("0x{:08x}", crc32(left_data));

    let mut left_input = side("left.bin", left_data, &map);
    left_input.full_path = Some("/secret/dir/left.bin");
    let right_input = side("right.bin", right_data, &map);

    // Default: include_full_paths = false, include_checksums = true
    let cfg_default = default_config();
    let html_default = render_diff_html_to_string(&left_input, &right_input, &diff, &cfg_default);
    assert!(!html_default.contains("/secret/dir/left.bin"));
    assert!(html_default.contains(&expected_sha));
    assert!(html_default.contains(&expected_crc));

    // Flip both
    let mut cfg_flipped = default_config();
    cfg_flipped.settings.include_full_paths = true;
    cfg_flipped.settings.include_checksums = false;
    let html_flipped = render_diff_html_to_string(&left_input, &right_input, &diff, &cfg_flipped);
    assert!(html_flipped.contains("/secret/dir/left.bin"));
    assert!(!html_flipped.contains(&expected_sha));
    assert!(!html_flipped.contains("SHA-256:"));
}

#[test]
fn test_text_column_toggle_and_multibyte_encodings() {
    let left_utf8 = "あA".as_bytes();
    let right_utf8 = "いA".as_bytes();
    let diff = compute_simple_diff(left_utf8, right_utf8);
    let map = AddressMap::default();

    let mut cfg = default_config();
    cfg.display.encoding = Encoding::Utf8;
    cfg.settings.include_text_column = true;

    let html_with_text = render_diff_html_to_string(&side("l.bin", left_utf8, &map), &side("r.bin", right_utf8, &map), &diff, &cfg);
    assert!(html_with_text.contains("data-ti=\"0\" data-te=\"2\""));
    assert!(html_with_text.contains(">あ</span>"));
    assert!(html_with_text.contains(">い</span>"));

    cfg.settings.include_text_column = false;
    let html_no_text = render_diff_html_to_string(&side("l.bin", left_utf8, &map), &side("r.bin", right_utf8, &map), &diff, &cfg);
    assert!(!html_no_text.contains("<span class=\"text\">"));

    // Shift-JIS
    let sjis_left = [0x82u8, 0xA0]; // 'あ'
    let sjis_right = [0x82u8, 0xA2]; // 'い'
    let sjis_diff = compute_simple_diff(&sjis_left, &sjis_right);
    cfg.settings.include_text_column = true;
    cfg.display.encoding = Encoding::ShiftJis;
    let html_sjis = render_diff_html_to_string(&side("l.bin", &sjis_left, &map), &side("r.bin", &sjis_right, &map), &sjis_diff, &cfg);
    assert!(html_sjis.contains(">あ</span>"));
    assert!(html_sjis.contains(">い</span>"));

    // UTF-16 LE
    let u16_left = [0x41u8, 0x00]; // 'A'
    let u16_right = [0x42u8, 0x00]; // 'B'
    let u16_diff = compute_simple_diff(&u16_left, &u16_right);
    cfg.display.encoding = Encoding::Utf16Le;
    let html_u16 = render_diff_html_to_string(&side("l.bin", &u16_left, &map), &side("r.bin", &u16_right, &map), &u16_diff, &cfg);
    assert!(html_u16.contains(">A</span>"));
    assert!(html_u16.contains(">B</span>"));
}

#[test]
fn test_radix_grouping_endianness_hex_case_and_bytes_per_row() {
    let left_data = [0x12u8, 0xAB, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04];
    let right_data = [0x12u8, 0xCD, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04];
    let diff = compute_simple_diff(&left_data, &right_data);
    let map = AddressMap::default();

    let mut cfg = default_config();
    cfg.display = DiffHtmlDisplayConfig {
        bytes_per_row: 8,
        encoding: Encoding::Ascii,
        radix: DisplayRadix::Hexadecimal,
        group_size: ByteGroupSize::Two,
        is_big_endian: false,
        hex_case: HexCase::Upper,
    };

    let html_le_upper = render_diff_html_to_string(&side("l.bin", &left_data, &map), &side("r.bin", &right_data, &map), &diff, &cfg);
    assert!(html_le_upper.contains(">AB12</span>"));
    assert!(html_le_upper.contains(">CD12</span>"));
    assert!(html_le_upper.contains("data-h=\"12 AB\""));

    cfg.display.is_big_endian = true;
    cfg.display.radix = DisplayRadix::Decimal;
    let html_be_dec = render_diff_html_to_string(&side("l.bin", &left_data, &map), &side("r.bin", &right_data, &map), &diff, &cfg);
    // 0x12AB = 4779
    assert!(html_be_dec.contains(" 4779</span>"));

    cfg.display.is_big_endian = false;
    cfg.display.radix = DisplayRadix::SignedDecimal;
    cfg.display.group_size = ByteGroupSize::One;
    let html_sdec = render_diff_html_to_string(&side("l.bin", &left_data, &map), &side("r.bin", &right_data, &map), &diff, &cfg);
    // 0xAB as i8 = -85, 0xCD as i8 = -51
    assert!(html_sdec.contains(" -85</span>"));
    assert!(html_sdec.contains(" -51</span>"));
}

#[test]
fn test_custom_address_map_rendering() {
    let left_data = vec![0x11u8; 32];
    let mut right_data = vec![0x11u8; 16];
    right_data[4] = 0x22;
    let diff = compute_simple_diff(&left_data, &right_data);

    let left_map = AddressMap::from_segments(vec![
        MemorySegment {
            buffer_offset: 0,
            address: 0x0800_0000,
            length: 16,
        },
        MemorySegment {
            buffer_offset: 16,
            address: 0x0800_1000,
            length: 16,
        },
    ]);
    let right_map = AddressMap::single_segment(0x0800_0000, 16);

    let mut cfg = default_config();
    cfg.settings.scope = DiffHtmlScope::All;
    let html = render_diff_html_to_string(&side("l.hex", &left_data, &left_map), &side("r.hex", &right_data, &right_map), &diff, &cfg);

    assert!(html.contains("data-custom-addr=\"true\""));
    assert!(html.contains("08000000"));
    assert!(html.contains("08001000"));
    assert!(html.contains("<span class=\"side-addr is-eof\">--------</span>"));
}

#[test]
fn test_default_diff_html_filename_sanitization_and_utf8_truncation() {
    assert_eq!(
        default_diff_html_filename(Path::new("/a/b/firmware_v1.bin"), Path::new("/c/d/firmware_v2.bin")),
        "diff_firmware_v1_vs_firmware_v2.html"
    );
    assert_eq!(
        default_diff_html_filename(Path::new("Untitled"), Path::new("foo:bar*baz?.bin")),
        "diff_left_vs_foo_bar_baz.html"
    );

    // Multi-byte Japanese filename longer than 40 chars must truncate cleanly at char boundaries
    let long_jp = format!("/tmp/{}.bin", "あ".repeat(60));
    let out = default_diff_html_filename(Path::new(&long_jp), Path::new("b.bin"));
    assert!(out.starts_with("diff_"));
    assert!(out.ends_with("_vs_b.html"));
    assert_eq!(out, format!("diff_{}_vs_b.html", "あ".repeat(40)));
}

#[test]
fn test_format_utc_timestamp() {
    assert_eq!(format_utc_timestamp(0), "1970-01-01 00:00:00 UTC");
    // 2000-02-29 23:59:59 UTC (leap century)
    assert_eq!(format_utc_timestamp(951_868_799), "2000-02-29 23:59:59 UTC");
    // 2024-02-29 01:02:03 UTC (leap year)
    assert_eq!(format_utc_timestamp(1_709_168_523), "2024-02-29 01:02:03 UTC");
}
