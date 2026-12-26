use super::super::types::{ByteCategoryPalette, ColumnFadeRuns, FadeEdgeKind, HexGroupInfo, VerticalFadeRun};
use super::color::{ascii_item_text_color, contrast_ratio, hex_item_text_color, selection_background_color};
use super::description::{
    DescriptionPalette, build_continuation_field_runs, build_leaf_field_runs, build_structure_header_runs, calculate_description_indent_level,
    clean_single_line, span_x_from_glyph_positions,
};
use super::glyphs::{ColorRunTracker, HexInsertCursorParams, clip_column_mask, hex_insert_cursor_geometry};
use crate::core::radix::{ByteCategoryColors, ByteColoring, ByteGroupSize, CategoryColor, DisplayRadix, HexCase};
use crate::core::structure::IndexedField;
use gpui_kit::component::theme::Theme;
use gpui_kit::{Font, hsla, px};

#[test]
fn insert_cursor_advances_through_four_byte_group() {
    let group = HexGroupInfo {
        chunk_start: 0,
        chunk_end: 4,
        start_slot: 0,
        text_start: 0,
        text_end: 8,
    };

    let positions: Vec<f32> = (0..4)
        .map(|cursor| {
            let (x, _) = hex_insert_cursor_geometry(
                group,
                cursor,
                HexInsertCursorParams {
                    radix: DisplayRadix::Hexadecimal,
                    group_size: ByteGroupSize::Four,
                    is_big_endian: false,
                    selection_active: true,
                    has_pending_nibble: false,
                    origin_x: px(0.0),
                    cell_width: px(1.0),
                },
            )
            .expect("cursor is inside the group");
            f32::from(x)
        })
        .collect();

    assert_eq!(positions, vec![0.0, 2.0, 4.0, 6.0]);

    // When has_pending_nibble is true, cursor advances by 1 character
    let (x_nibble1, _) = hex_insert_cursor_geometry(
        group,
        0,
        HexInsertCursorParams {
            radix: DisplayRadix::Hexadecimal,
            group_size: ByteGroupSize::Four,
            is_big_endian: false,
            selection_active: true,
            has_pending_nibble: true,
            origin_x: px(0.0),
            cell_width: px(1.0),
        },
    )
    .expect("cursor is inside the group");
    assert_eq!(f32::from(x_nibble1), 1.0);
}

#[test]
fn test_selection_background_color() {
    let base = hsla(0.6, 0.8, 0.5, 0.3);

    let focused = selection_background_color(base, true);
    assert_eq!(focused, base);

    let unfocused = selection_background_color(base, false);
    assert_eq!(unfocused, base.opacity(0.5));
}

#[allow(clippy::field_reassign_with_default)]
fn test_theme() -> Theme {
    let mut theme = Theme::default();
    theme.background = hsla(0.0, 0.0, 0.0, 1.0);
    theme.foreground = hsla(0.0, 0.0, 1.0, 1.0);
    theme.muted_foreground = hsla(0.0, 0.0, 0.5, 1.0);
    theme.accent_foreground = hsla(0.0, 0.0, 0.9, 1.0);
    theme.red = hsla(0.0, 0.8, 0.5, 1.0);
    theme.green = hsla(120.0 / 360.0, 0.8, 0.5, 1.0);
    theme.blue = hsla(210.0 / 360.0, 0.8, 0.5, 1.0);
    theme.yellow = hsla(45.0 / 360.0, 0.8, 0.5, 1.0);
    theme.cyan = hsla(190.0 / 360.0, 0.8, 0.5, 1.0);
    theme.magenta = hsla(280.0 / 360.0, 0.8, 0.5, 1.0);
    theme.border = hsla(0.0, 0.0, 0.3, 1.0);
    theme
}

#[test]
fn test_hex_item_text_color() {
    let theme = test_theme();
    let fg = theme.foreground;
    let muted = theme.muted_foreground;

    let dim_zero_palette = ByteCategoryPalette::from_colors(ByteColoring::DimZero.colors().unwrap(), &theme);
    let uniform_palette = ByteCategoryPalette::from_colors(ByteColoring::Uniform.colors().unwrap(), &theme);
    let dim_padding_palette = ByteCategoryPalette::from_colors(ByteColoring::DimPadding.colors().unwrap(), &theme);
    let category_palette = ByteCategoryPalette::from_colors(ByteColoring::Category.colors().unwrap(), &theme);

    // When focused cursor is on item, use fg
    assert_eq!(hex_item_text_color(true, false, None, &[0x00], &dim_zero_palette, fg), fg);

    // When selected, use fg even if dimmed
    assert_eq!(hex_item_text_color(false, true, None, &[0x00], &dim_zero_palette, fg), fg);

    // When highlighted with dark highlight, ensure contrast keeps it readable
    let dark_hl = hsla(0.0, 0.0, 0.15, 1.0);
    let dark_hl_col = hex_item_text_color(false, false, Some(dark_hl), &[0x00], &dim_zero_palette, fg);
    assert!(contrast_ratio(dark_hl_col, dark_hl) >= 4.5);

    // When highlighted with bright yellow highlight, ensure contrast darkens text for legibility
    let yellow_hl = hsla(45.0 / 360.0, 0.8, 0.5, 1.0);
    let yellow_hl_col = hex_item_text_color(false, false, Some(yellow_hl), &[0x00], &dim_zero_palette, fg);
    assert!(contrast_ratio(yellow_hl_col, yellow_hl) >= 4.5);

    // Uniform mode: always fg
    assert_eq!(hex_item_text_color(false, false, None, &[0x00], &uniform_palette, fg), fg);

    // DimZero mode: 0x00 is dimmed
    assert_eq!(hex_item_text_color(false, false, None, &[0x00], &dim_zero_palette, fg), dim_zero_palette.null);
    assert_eq!(hex_item_text_color(false, false, None, &[0x42], &dim_zero_palette, fg), fg);

    // DimPadding mode: 0x00 and 0xFF are dimmed
    assert_eq!(hex_item_text_color(false, false, None, &[0xFF], &dim_padding_palette, fg), muted);

    // Category mode: distinct colors for different categories
    let null_col = hex_item_text_color(false, false, None, &[0x00], &category_palette, fg);
    let ascii_col = hex_item_text_color(false, false, None, b"A", &category_palette, fg);
    let ws_col = hex_item_text_color(false, false, None, b" ", &category_palette, fg);
    let ctrl_col = hex_item_text_color(false, false, None, &[0x01], &category_palette, fg);
    let non_ascii_col = hex_item_text_color(false, false, None, &[0x80], &category_palette, fg);
    let max_col = hex_item_text_color(false, false, None, &[0xFF], &category_palette, fg);

    assert_eq!(null_col, category_palette.null);
    assert_eq!(ascii_col, category_palette.ascii_printable);
    assert_eq!(ws_col, category_palette.ascii_whitespace);
    assert_eq!(ctrl_col, category_palette.ascii_control);
    assert_eq!(non_ascii_col, category_palette.non_ascii);
    assert_eq!(max_col, category_palette.max);

    assert_ne!(ascii_col, fg);
    assert_ne!(ascii_col, ws_col);
    assert_ne!(ws_col, ctrl_col);
    assert_ne!(ctrl_col, non_ascii_col);
    assert_ne!(non_ascii_col, max_col);

    // Mixed group defaults to fg
    let mixed_col = hex_item_text_color(false, false, None, &[b'A', 0x00], &category_palette, fg);
    assert_eq!(mixed_col, fg);
}

#[test]
fn test_ascii_item_text_color() {
    let theme = test_theme();
    let fg = theme.foreground;
    let muted = theme.muted_foreground;
    let dim_zero_palette = ByteCategoryPalette::from_colors(ByteColoring::DimZero.colors().unwrap(), &theme);
    let category_palette = ByteCategoryPalette::from_colors(ByteColoring::Category.colors().unwrap(), &theme);

    // Selection / highlight takes priority
    assert_eq!(ascii_item_text_color(true, None, b'A', true, &category_palette, fg, muted), fg);
    let hl_col = hsla(45.0 / 360.0, 0.8, 0.5, 1.0);
    let text_col = ascii_item_text_color(false, Some(hl_col), b'A', true, &category_palette, fg, muted);
    assert!(contrast_ratio(text_col, hl_col) >= 4.5);

    // Normal mode (DimZero)
    assert_eq!(ascii_item_text_color(false, None, b'A', true, &dim_zero_palette, fg, muted), fg);
    assert_eq!(ascii_item_text_color(false, None, 0x00, false, &dim_zero_palette, fg, muted), muted);
    assert_eq!(ascii_item_text_color(false, None, 0x01, false, &dim_zero_palette, fg, muted), muted);

    // Category mode
    let printable_col = ascii_item_text_color(false, None, b'A', true, &category_palette, fg, muted);
    let ws_col = ascii_item_text_color(false, None, b' ', true, &category_palette, fg, muted);
    assert_eq!(printable_col, category_palette.ascii_printable);
    assert_eq!(ws_col, category_palette.ascii_whitespace);

    let unprintable_col = ascii_item_text_color(false, None, 0x01, false, &category_palette, fg, muted);
    assert_eq!(unprintable_col, category_palette.ascii_control);
}

#[test]
fn test_alduin_theme_highlight_text_legibility() {
    // Alduin theme uses #9E9E9E as foreground and #facc15 (yellow-400) warning highlight
    let alduin_fg = hsla(0.0, 0.0, 0.62, 1.0); // #9E9E9E
    let warning_hl = hsla(48.0 / 360.0, 0.96, 0.53, 1.0); // #facc15 yellow-400
    let theme = test_theme();
    let category_palette = ByteCategoryPalette::from_colors(ByteColoring::Category.colors().unwrap(), &theme);

    let hex_text = hex_item_text_color(false, false, Some(warning_hl), &[0x41], &category_palette, alduin_fg);
    let hex_ratio = contrast_ratio(hex_text, warning_hl);
    assert!(hex_ratio >= 4.5, "Hex highlight text contrast ratio {hex_ratio} must be >= 4.5 on Alduin theme");

    let ascii_text = ascii_item_text_color(false, Some(warning_hl), b'A', true, &category_palette, alduin_fg, alduin_fg);
    let ascii_ratio = contrast_ratio(ascii_text, warning_hl);
    assert!(
        ascii_ratio >= 4.5,
        "ASCII highlight text contrast ratio {ascii_ratio} must be >= 4.5 on Alduin theme"
    );
}

#[test]
fn test_palette_from_colors() {
    let theme = test_theme();

    let custom_colors = ByteCategoryColors {
        null: CategoryColor::Muted,
        ascii_printable: CategoryColor::Default,
        ascii_whitespace: CategoryColor::Green,
        ascii_control: CategoryColor::Red,
        non_ascii: CategoryColor::Yellow,
        max: CategoryColor::Magenta,
    };

    let custom_palette = ByteCategoryPalette::from_colors(custom_colors, &theme);
    assert_eq!(custom_palette.null, theme.muted_foreground);
    assert_eq!(custom_palette.ascii_printable, theme.foreground);
    assert_eq!(custom_palette.ascii_whitespace, theme.green);
    assert_eq!(custom_palette.ascii_control, theme.red);
    assert_eq!(custom_palette.non_ascii, theme.yellow);
    assert_eq!(custom_palette.max, theme.magenta);
    assert_eq!(custom_palette.default, theme.foreground);
}

#[test]
fn test_build_structure_header_runs() {
    let theme = test_theme();
    let font = Font::default();
    let container = IndexedField {
        id: "sections[0]".into(),
        offset: 0x1E,
        size: 30,
        depth: 1,
        is_instance: false,
        type_name: "section".into(),
        collapse_key: "0x1E:1:sections[0]".into(),
        formatted_value: String::new(),
        enum_label: None,
        description: None,
        color: None,
        validation_failed: false,
        expression: String::new(),
    };

    let palette = DescriptionPalette::from_theme(&theme);

    // Expanded
    let (text_exp, runs_exp) = build_structure_header_runs(&container, false, font.clone(), &palette);
    assert_eq!(text_exp, "sections[0]: section (30B)");
    assert_eq!(runs_exp.iter().map(|r| r.len).sum::<usize>(), text_exp.len());

    // Collapsed
    let (text_col, runs_col) = build_structure_header_runs(&container, true, font, &palette);
    assert_eq!(text_col, "sections[0]: section (30B, collapsed)");
    assert_eq!(runs_col.iter().map(|r| r.len).sum::<usize>(), text_col.len());
}

#[test]
fn test_build_leaf_field_runs() {
    let theme = test_theme();
    let font = Font::default();
    let palette = DescriptionPalette::from_theme(&theme);
    let field = IndexedField {
        id: "magic".into(),
        offset: 0,
        size: 2,
        depth: 1,
        is_instance: false,
        type_name: "u2le".into(),
        collapse_key: "0:1:magic".into(),
        formatted_value: "0x3412 (13330)".into(),
        enum_label: Some("VALID".into()),
        description: Some("magic header".into()),
        color: None,
        validation_failed: false,
        expression: "magic = 3412h (13330)".into(),
    };

    let (text, runs) = build_leaf_field_runs(&field, font.clone(), &palette, true, false);

    assert_eq!(text, "▪ magic: u2le = 0x3412 (13330) (VALID) // magic header");
    assert_eq!(runs.iter().map(|r| r.len).sum::<usize>(), text.len());
    assert!(runs[0].background_color.is_none());

    // Test active highlight
    let (_act_text, act_runs) = build_leaf_field_runs(&field, font.clone(), &palette, true, true);
    assert!(act_runs[0].background_color.is_some());

    let (cont_text, cont_runs) = build_continuation_field_runs("body", 0x10, font.clone(), &palette, HexCase::Lower);
    assert_eq!(cont_text, "↳ body (+0x10)");
    assert_eq!(cont_runs.iter().map(|r| r.len).sum::<usize>(), cont_text.len());

    let (cont_text_upper, _) = build_continuation_field_runs("body", 0x1a, font.clone(), &palette, HexCase::Upper);
    assert_eq!(cont_text_upper, "↳ body (+0x1A)");

    // Test multi-line doc comment and values with newlines are sanitized and single-line
    let multiline_field = IndexedField {
        id: "data".into(),
        offset: 0,
        size: 4,
        depth: 0,
        is_instance: false,
        type_name: "str".into(),
        collapse_key: "0:0:data".into(),
        formatted_value: "\"line1\r\nline2\"".into(),
        enum_label: Some("LABEL\r\nCONTINUED".into()),
        description: Some("\n  Doc summary line\n  Second explanation line\n".into()),
        color: None,
        validation_failed: false,
        expression: "data = \"line1\r\nline2\"".into(),
    };

    let (ml_text, ml_runs) = build_leaf_field_runs(&multiline_field, font, &palette, true, false);

    assert!(!ml_text.contains('\n'));
    assert!(!ml_text.contains('\r'));
    assert_eq!(ml_runs.iter().map(|r| r.len).sum::<usize>(), ml_text.len());
    assert!(ml_text.contains("Doc summary line"));
    assert!(!ml_text.contains("Second explanation line"));
    assert_eq!(clean_single_line("hello\r\nworld\n"), "hello world ");
}

#[test]
fn test_description_palette_contrast_across_all_embedded_themes() {
    use crate::assets::Assets;
    use crate::theme::{load_themes_from_assets, theme_names};

    let registry = load_themes_from_assets(&Assets);
    let names = theme_names(registry.themes());
    assert!(!names.is_empty());

    for name in names {
        let config = registry.themes().get(&name).unwrap();
        let mut theme = Theme::default();
        theme.apply_config(config);

        let palette = DescriptionPalette::from_theme(&theme);
        let bg = theme.background;

        // Verify high contrast for all textual elements across every embedded theme
        assert!(
            contrast_ratio(palette.field_id, bg) >= 4.5,
            "Theme '{}' failed contrast for field_id: ratio was {:.2}:1",
            name,
            contrast_ratio(palette.field_id, bg)
        );
        assert!(
            contrast_ratio(palette.type_name, bg) >= 4.0,
            "Theme '{}' failed contrast for type_name: ratio was {:.2}:1",
            name,
            contrast_ratio(palette.type_name, bg)
        );
        assert!(
            contrast_ratio(palette.number_value, bg) >= 4.0,
            "Theme '{}' failed contrast for number_value: ratio was {:.2}:1",
            name,
            contrast_ratio(palette.number_value, bg)
        );
        assert!(
            contrast_ratio(palette.string_value, bg) >= 4.0,
            "Theme '{}' failed contrast for string_value: ratio was {:.2}:1",
            name,
            contrast_ratio(palette.string_value, bg)
        );
        assert!(
            contrast_ratio(palette.comment, bg) >= 3.5,
            "Theme '{}' failed contrast for comment: ratio was {:.2}:1",
            name,
            contrast_ratio(palette.comment, bg)
        );
    }
}

#[test]
fn test_calculate_description_indent_level_preserves_depth_for_duplicate_element_names() {
    // Scenario like zip.ksy:
    // pk_section.body is at depth 1 (container)
    // extra_field.body is at depth 5 (container)
    // local_file.body is at depth 2 (leaf)
    let outer_body_container = IndexedField {
        id: "body".into(),
        offset: 4,
        size: 100,
        depth: 1,
        is_instance: false,
        type_name: "local_file".into(),
        collapse_key: "4:1:body".into(),
        formatted_value: String::new(),
        enum_label: None,
        description: None,
        color: None,
        validation_failed: false,
        expression: String::new(),
    };

    let inner_body_container = IndexedField {
        id: "body".into(),
        offset: 40,
        size: 20,
        depth: 5,
        is_instance: false,
        type_name: "extended_timestamp".into(),
        collapse_key: "40:5:body".into(),
        formatted_value: String::new(),
        enum_label: None,
        description: None,
        color: None,
        validation_failed: false,
        expression: String::new(),
    };

    let leaf_body = IndexedField {
        id: "body".into(),
        offset: 60,
        size: 40,
        depth: 2,
        is_instance: false,
        type_name: "bytes".into(),
        collapse_key: "60:2:body".into(),
        formatted_value: "[40 bytes]".into(),
        enum_label: None,
        description: None,
        color: None,
        validation_failed: false,
        expression: "body = [40 bytes]".into(),
    };

    // 1. Header row for outer body: container.depth = 1
    let outer_indent = calculate_description_indent_level(None, Some(&outer_body_container), None, 1);
    assert_eq!(outer_indent, 1, "outer body must have indent level 1");

    // 2. Header row for inner body: container.depth = 5 (even when active_ranges has 6 items or ancestor has depth 1)
    let inner_indent = calculate_description_indent_level(None, Some(&inner_body_container), None, 6);
    assert_eq!(inner_indent, 5, "inner body must have indent level 5, not be overridden to ancestor depth");

    // 3. Leaf row for payload body: leaf.depth = 2 (even when active_ranges has 3 items)
    let leaf_indent = calculate_description_indent_level(None, None, Some(&leaf_body), 3);
    assert_eq!(leaf_indent, 2, "leaf body must have indent level 2");

    // 4. Continuation row for payload body: continuation_leaf.depth = 2
    let cont_indent = calculate_description_indent_level(Some(&leaf_body), None, None, 3);
    assert_eq!(cont_indent, 2, "continuation body must preserve indent level 2");
}

#[test]
fn test_span_x_from_glyph_positions() {
    // Two leaf fields separated by `"  "` (indices 10..12) on a 160px line.
    let glyphs = [(0, 0.0), (5, 35.0), (10, 70.0), (11, 77.0), (12, 84.0), (18, 126.0)];

    assert_eq!(span_x_from_glyph_positions(glyphs, 160.0, 0, 10), (0.0, 70.0));
    assert_eq!(span_x_from_glyph_positions(glyphs, 160.0, 12, 24), (84.0, 76.0));
    assert_eq!(span_x_from_glyph_positions(glyphs, 160.0, 10, 10), (0.0, 0.0));
    assert_eq!(span_x_from_glyph_positions(glyphs, 160.0, 30, 40), (0.0, 0.0));
}

#[test]
fn test_color_run_tracker_coalesces_and_clips_masks() {
    use gpui_kit::{Bounds, hsla, point, px, size};

    let c1 = hsla(0.1, 0.5, 0.5, 0.8);
    let c2 = hsla(0.6, 0.5, 0.5, 0.8);
    let transparent = hsla(0.0, 0.0, 0.0, 0.0);

    let inputs = [Some(c1), Some(c1), Some(c1), Some(c2), None, Some(transparent), Some(c2), Some(c2)];
    let mut runs = Vec::new();
    let mut tracker = ColorRunTracker::default();
    for (i, c) in inputs.into_iter().enumerate() {
        tracker.push(i, c, |s, e, color| runs.push((s, e, color)));
    }
    tracker.finish(|s, e, color| runs.push((s, e, color)));
    assert_eq!(runs, vec![(0, 2, c1), (3, 3, c2), (6, 7, c2)]);

    let scroll_bounds = Bounds::new(point(px(100.0), px(20.0)), size(px(300.0), px(20.0)));
    let partial_col = Bounds::new(point(px(50.0), px(20.0)), size(px(120.0), px(20.0)));
    let offscreen_col = Bounds::new(point(px(420.0), px(20.0)), size(px(80.0), px(20.0)));

    let clipped = clip_column_mask(scroll_bounds, partial_col);
    assert_eq!(clipped.origin.x, px(100.0));
    assert_eq!(clipped.size.width, px(70.0));
    assert_eq!(clip_column_mask(scroll_bounds, offscreen_col).size.width, px(0.0));
}

#[test]
fn test_column_fade_runs_coalesce_split_and_skip_empty() {
    use gpui_kit::{Bounds, point, px, size};

    let mut runs = ColumnFadeRuns::default();
    let mask = Bounds::new(point(px(100.0), px(0.0)), size(px(200.0), px(22.0)));
    let empty_mask = Bounds::new(point(px(100.0), px(0.0)), size(px(0.0), px(22.0)));

    // Zero-height and zero-width spans are ignored.
    runs.push(FadeEdgeKind::HexLeft, 0, px(100.0), mask, 40.0, 40.0);
    runs.push(FadeEdgeKind::HexLeft, 1, px(100.0), empty_mask, 40.0, 62.0);
    assert!(runs.runs_for(FadeEdgeKind::HexLeft).is_empty());

    // Contiguous rows coalesce.
    runs.push(FadeEdgeKind::HexLeft, 10, px(100.0), mask, 100.0, 122.0);
    runs.push(FadeEdgeKind::HexLeft, 11, px(100.0), mask, 122.0, 144.0);
    runs.push(FadeEdgeKind::HexLeft, 12, px(100.0), mask, 144.0, 166.0);

    // A missing/banner row at row 13 splits the run.
    runs.push(FadeEdgeKind::HexLeft, 14, px(100.0), mask, 188.0, 210.0);
    runs.push(FadeEdgeKind::HexLeft, 15, px(100.0), mask, 210.0, 232.0);

    assert_eq!(
        runs.runs_for(FadeEdgeKind::HexLeft),
        &[
            VerticalFadeRun {
                fade_start_x: 100.0,
                mask_left: 100.0,
                mask_width: 200.0,
                top_y: 100.0,
                bottom_y: 166.0,
                last_row_idx: 12,
            },
            VerticalFadeRun {
                fade_start_x: 100.0,
                mask_left: 100.0,
                mask_width: 200.0,
                top_y: 188.0,
                bottom_y: 232.0,
                last_row_idx: 15,
            },
        ]
    );

    runs.clear();
    assert!(runs.runs_for(FadeEdgeKind::HexLeft).is_empty());
}

#[test]
fn test_unsaved_change_colors_contrast_across_all_embedded_themes() {
    use super::UnsavedChangeColors;
    use crate::assets::Assets;
    use crate::theme::{load_themes_from_assets, theme_names};

    let registry = load_themes_from_assets(&Assets);
    let names = theme_names(registry.themes());
    assert!(!names.is_empty());

    for name in names {
        let config = registry.themes().get(&name).unwrap();
        let mut theme = Theme::default();
        theme.apply_config(config);

        let colors = UnsavedChangeColors::from_theme(&theme);
        let bg = theme.background;

        assert!(
            contrast_ratio(colors.modified, bg) >= 3.0,
            "Theme '{}' failed contrast for unsaved modified: {:.2}:1",
            name,
            contrast_ratio(colors.modified, bg)
        );
        assert!(
            contrast_ratio(colors.inserted, bg) >= 3.0,
            "Theme '{}' failed contrast for unsaved inserted: {:.2}:1",
            name,
            contrast_ratio(colors.inserted, bg)
        );
        assert!(
            contrast_ratio(colors.deleted, bg) >= 3.0,
            "Theme '{}' failed contrast for unsaved deleted: {:.2}:1",
            name,
            contrast_ratio(colors.deleted, bg)
        );
        assert_ne!(colors.modified, colors.inserted, "Theme '{name}' modified vs inserted must differ");
        assert_ne!(colors.modified, colors.deleted, "Theme '{name}' modified vs deleted must differ");
        assert_ne!(colors.inserted, colors.deleted, "Theme '{name}' inserted vs deleted must differ");
    }
}

#[test]
fn test_search_highlight_colors_warning_palette_and_contrast_across_all_themes() {
    use super::SearchHighlightColors;
    use crate::assets::Assets;
    use crate::theme::{load_themes_from_assets, theme_names};
    use gpui_kit::Hsla;

    let registry = load_themes_from_assets(&Assets);
    let names = theme_names(registry.themes());
    assert_eq!(names.len(), 38);

    let hue_deg = |c: Hsla| c.h.rem_euclid(1.0) * 360.0;

    for name in names {
        let config = registry.themes().get(&name).unwrap();
        let mut theme = Theme::default();
        theme.apply_config(config);

        let bg = theme.background;
        let colors = SearchHighlightColors::from_theme(&theme);

        assert_eq!(colors.match_active.a, 1.0, "Theme '{name}' match_active must be opaque");
        assert_eq!(colors.match_passive.a, 1.0, "Theme '{name}' match_passive must be opaque");
        assert_eq!(colors.scrollbar_mark.a, 1.0, "Theme '{name}' scrollbar_mark must be opaque");
        assert_eq!(colors.scrollbar_active_mark.a, 1.0, "Theme '{name}' scrollbar_active_mark must be opaque");

        assert!(
            contrast_ratio(colors.match_active, bg) >= 3.0,
            "Theme '{name}' match_active contrast too low: {:.2}",
            contrast_ratio(colors.match_active, bg)
        );
        assert!(
            contrast_ratio(colors.scrollbar_mark, bg) >= 3.0,
            "Theme '{name}' scrollbar_mark contrast too low: {:.2}",
            contrast_ratio(colors.scrollbar_mark, bg)
        );
        assert!(
            contrast_ratio(colors.scrollbar_active_mark, bg) >= 4.5,
            "Theme '{name}' scrollbar_active_mark contrast too low: {:.2}",
            contrast_ratio(colors.scrollbar_active_mark, bg)
        );

        assert_ne!(colors.match_passive, colors.match_active, "Theme '{name}' passive vs active must differ");
        assert_ne!(
            colors.scrollbar_active_mark, colors.scrollbar_mark,
            "Theme '{name}' scrollbar active vs passive must differ"
        );
        assert!(colors.match_active.s >= 0.30, "Theme '{name}' match_active saturation too low");
        assert!(colors.scrollbar_mark.s >= 0.30, "Theme '{name}' scrollbar_mark saturation too low");

        assert!(
            (20.0..=65.0).contains(&hue_deg(colors.match_active)),
            "Theme '{name}' match_active hue {:.1}° outside warning yellow/amber range",
            hue_deg(colors.match_active)
        );
        assert!(
            (20.0..=65.0).contains(&hue_deg(colors.scrollbar_mark)),
            "Theme '{name}' scrollbar_mark hue {:.1}° outside warning yellow/amber range",
            hue_deg(colors.scrollbar_mark)
        );
        assert!(
            (20.0..=65.0).contains(&hue_deg(colors.scrollbar_active_mark)),
            "Theme '{name}' scrollbar_active_mark hue {:.1}° outside warning yellow/amber range",
            hue_deg(colors.scrollbar_active_mark)
        );
    }
}

#[test]
fn test_search_highlight_colors_uses_theme_warning_and_fallbacks() {
    use super::SearchHighlightColors;
    use gpui_kit::Hsla;

    let hue_deg = |c: Hsla| c.h.rem_euclid(1.0) * 360.0;

    // Valid yellow/amber theme.warning preserves warning hue
    let mut theme = test_theme();
    theme.warning = hsla(48.0 / 360.0, 0.90, 0.55, 1.0);
    let colors = SearchHighlightColors::from_theme(&theme);
    assert!((hue_deg(colors.match_active) - 48.0).abs() < 1.0);
    assert!((hue_deg(colors.scrollbar_mark) - 48.0).abs() < 1.0);
    assert!(contrast_ratio(colors.match_active, theme.background) >= 3.0);
    assert!(contrast_ratio(colors.scrollbar_mark, theme.background) >= 3.0);
    assert!(contrast_ratio(colors.scrollbar_active_mark, theme.background) >= 4.5);

    // Desaturated or non-yellow theme.warning falls back to warning yellow on dark background
    for bad_warning in [hsla(0.0, 0.05, 0.50, 1.0), hsla(275.0 / 360.0, 0.80, 0.60, 1.0)] {
        let mut dark_theme = test_theme();
        dark_theme.warning = bad_warning;
        let dark_colors = SearchHighlightColors::from_theme(&dark_theme);
        assert!((20.0..=65.0).contains(&hue_deg(dark_colors.match_active)));
        assert!((20.0..=65.0).contains(&hue_deg(dark_colors.scrollbar_mark)));
        assert!((20.0..=65.0).contains(&hue_deg(dark_colors.scrollbar_active_mark)));
        assert!(contrast_ratio(dark_colors.match_active, dark_theme.background) >= 3.0);
        assert!(contrast_ratio(dark_colors.scrollbar_mark, dark_theme.background) >= 3.0);
        assert!(contrast_ratio(dark_colors.scrollbar_active_mark, dark_theme.background) >= 4.5);
    }

    // Desaturated or non-yellow theme.warning falls back to warning yellow on light background
    for bad_warning in [hsla(0.0, 0.10, 0.50, 1.0), hsla(275.0 / 360.0, 0.80, 0.60, 1.0)] {
        let mut light_theme = test_theme();
        light_theme.background = hsla(0.0, 0.0, 1.0, 1.0);
        light_theme.warning = bad_warning;
        let light_colors = SearchHighlightColors::from_theme(&light_theme);
        assert!((20.0..=65.0).contains(&hue_deg(light_colors.match_active)));
        assert!((20.0..=65.0).contains(&hue_deg(light_colors.scrollbar_mark)));
        assert!((20.0..=65.0).contains(&hue_deg(light_colors.scrollbar_active_mark)));
        assert!(contrast_ratio(light_colors.match_active, light_theme.background) >= 3.0);
        assert!(contrast_ratio(light_colors.scrollbar_mark, light_theme.background) >= 3.0);
        assert!(contrast_ratio(light_colors.scrollbar_active_mark, light_theme.background) >= 4.5);
    }
}

#[test]
fn test_gutter_bar_bounds_fits_inside_left_margin() {
    use super::gutter_bar_bounds;
    use crate::core::changes::ChangeKind;
    use gpui_kit::{Bounds, point, px, size};

    let row_bounds = Bounds::new(point(px(10.0), px(20.0)), size(px(500.0), px(22.0)));

    let mod_b = gutter_bar_bounds(row_bounds, 22.0, ChangeKind::Modified);
    assert_eq!(mod_b.origin.x, px(12.0));
    assert_eq!(mod_b.origin.y, px(20.0));
    assert_eq!(mod_b.size.width, px(3.0));
    assert_eq!(mod_b.size.height, px(22.0));
    assert!(mod_b.right() <= row_bounds.left() + px(8.0));

    let ins_b = gutter_bar_bounds(row_bounds, 22.0, ChangeKind::Inserted);
    assert_eq!(ins_b, mod_b);

    let del_b = gutter_bar_bounds(row_bounds, 22.0, ChangeKind::Deleted);
    assert!(del_b.left() >= row_bounds.left());
    assert!(del_b.right() <= row_bounds.left() + px(8.0));
    assert!(del_b.size.height < px(22.0));
}

#[test]
fn test_compute_hex_row_change_markers_endian_radix_and_deletions() {
    use super::compute_hex_row_change_markers;
    use crate::core::changes::{ChangeKind, UnsavedChanges};
    use crate::ui::views::hex_view::layout::{build_hex_text_source, hex_grid_x};

    let cell_w = px(10.0);
    let origin = px(100.0);
    let initial = vec![0xAA; 8];

    // 1. 1-byte Hex: modified byte 1, inserted byte 4, deletion at 0, 3, and EOF (after delete)
    let mut buf = initial.clone();
    let mut changes = UnsavedChanges::new();
    // Delete byte 0 -> buf len 7
    changes.apply_edit(&buf, 0, 1, &[]);
    buf.remove(0);
    // Overwrite byte 1 -> Modified(1..2)
    changes.apply_edit(&buf, 1, 1, &[0xBB]);
    buf[1] = 0xBB;
    // Delete at 3 -> Deleted(3), buf len 6 (byte at 3 remains clean 0xAA)
    changes.apply_edit(&buf, 3, 1, &[]);
    buf.remove(3);
    // Insert byte at 4 (one clean byte after Deleted(3)) -> Inserted(4..5), buf len 7
    changes.apply_edit(&buf, 4, 0, &[0xCC]);
    buf.insert(4, 0xCC);
    // Delete at EOF (offset 6) -> buf len 6
    changes.apply_edit(&buf, 6, 1, &[]);
    buf.remove(6);

    let src_1b = build_hex_text_source(&buf, 0, DisplayRadix::Hexadecimal, ByteGroupSize::One, false, HexCase::Upper);
    let markers_1b = compute_hex_row_change_markers(
        &changes,
        &src_1b.groups,
        0,
        buf.len(),
        true,
        DisplayRadix::Hexadecimal,
        ByteGroupSize::One,
        false,
        origin,
        cell_w,
    );
    assert_eq!(
        markers_1b.underlines,
        vec![
            (origin + hex_grid_x(src_1b.groups[1].text_start, cell_w), px(20.0), ChangeKind::Modified),
            (origin + hex_grid_x(src_1b.groups[4].text_start, cell_w), px(20.0), ChangeKind::Inserted),
        ]
    );
    // Deletions: at 0 (origin), at 3 (midpoint between group 2 and group 3), and at EOF (right of last group + 1px)
    assert_eq!(markers_1b.deletions.len(), 3);
    assert_eq!(markers_1b.deletions[0], origin);
    assert!(markers_1b.deletions[1] > origin + hex_grid_x(src_1b.groups[2].text_end, cell_w));
    assert!(markers_1b.deletions[1] < origin + hex_grid_x(src_1b.groups[3].text_start, cell_w));
    assert_eq!(
        markers_1b.deletions[2],
        origin + hex_grid_x(src_1b.groups.last().unwrap().text_end, cell_w) + px(1.0)
    );

    // 2. 4-byte Hex Little Endian vs Big Endian: single modified byte at offset 1 in group [0..4)
    let buf4 = vec![0x11, 0x22, 0x33, 0x44];
    let mut ch4 = UnsavedChanges::new();
    ch4.apply_edit(&buf4, 1, 1, &[0x99]);

    let src_le = build_hex_text_source(&buf4, 0, DisplayRadix::Hexadecimal, ByteGroupSize::Four, false, HexCase::Upper);
    let markers_le = compute_hex_row_change_markers(
        &ch4,
        &src_le.groups,
        0,
        4,
        true,
        DisplayRadix::Hexadecimal,
        ByteGroupSize::Four,
        false,
        origin,
        cell_w,
    );
    // LE orders bytes [3, 2, 1, 0] -> byte 1 sits at visual slot 2 (char 4..6)
    assert_eq!(markers_le.underlines, vec![(origin + hex_grid_x(4, cell_w), px(20.0), ChangeKind::Modified)]);

    let src_be = build_hex_text_source(&buf4, 0, DisplayRadix::Hexadecimal, ByteGroupSize::Four, true, HexCase::Upper);
    let markers_be = compute_hex_row_change_markers(
        &ch4,
        &src_be.groups,
        0,
        4,
        true,
        DisplayRadix::Hexadecimal,
        ByteGroupSize::Four,
        true,
        origin,
        cell_w,
    );
    // BE orders bytes [0, 1, 2, 3] -> byte 1 sits at visual slot 1 (char 2..4)
    assert_eq!(markers_be.underlines, vec![(origin + hex_grid_x(2, cell_w), px(20.0), ChangeKind::Modified)]);

    // 3. 4-byte Decimal: Modified + Inserted in same group underlines whole group as Modified
    let mut ch_dec = UnsavedChanges::new();
    ch_dec.apply_edit(&[0u8; 3], 1, 1, &[5]);
    ch_dec.apply_edit(&[0u8; 3], 2, 0, &[7]);
    let buf_dec = vec![0, 5, 7, 0];
    let src_dec = build_hex_text_source(&buf_dec, 0, DisplayRadix::Decimal, ByteGroupSize::Four, false, HexCase::Upper);
    let markers_dec = compute_hex_row_change_markers(
        &ch_dec,
        &src_dec.groups,
        0,
        4,
        true,
        DisplayRadix::Decimal,
        ByteGroupSize::Four,
        false,
        origin,
        cell_w,
    );
    let full_w = hex_grid_x(src_dec.groups[0].text_end - src_dec.groups[0].text_start, cell_w);
    assert_eq!(markers_dec.underlines, vec![(origin, full_w, ChangeKind::Modified)]);

    // 3b. 1-byte SignedDecimal: negative values preserve 4-char width and group underlines
    let buf_sdec = vec![0xFF, 0x80];
    let src_sdec = build_hex_text_source(&buf_sdec, 0, DisplayRadix::SignedDecimal, ByteGroupSize::One, false, HexCase::Upper);
    assert_eq!(src_sdec.text.as_ref(), "  -1 -128");
    let markers_sdec = compute_hex_row_change_markers(
        &ch_dec,
        &src_sdec.groups,
        0,
        2,
        true,
        DisplayRadix::SignedDecimal,
        ByteGroupSize::One,
        false,
        origin,
        cell_w,
    );
    let sdec_w = hex_grid_x(src_sdec.groups[1].text_end - src_sdec.groups[1].text_start, cell_w);
    assert_eq!(
        markers_sdec.underlines,
        vec![(origin + hex_grid_x(src_sdec.groups[1].text_start, cell_w), sdec_w, ChangeKind::Modified)]
    );

    // 4. Empty file after deleting all bytes still renders deletion tick at `origin`
    let mut ch_empty = UnsavedChanges::new();
    ch_empty.apply_edit(b"AB", 0, 2, b"");
    let markers_empty = compute_hex_row_change_markers(&ch_empty, &[], 0, 0, true, DisplayRadix::Hexadecimal, ByteGroupSize::One, false, origin, cell_w);
    assert!(markers_empty.underlines.is_empty());
    assert_eq!(markers_empty.deletions, vec![origin]);
}

#[test]
fn test_compute_ascii_row_change_markers_coalesces_underlines_and_deletions() {
    use super::compute_ascii_row_change_markers;
    use crate::core::changes::{ChangeKind, UnsavedChanges};

    let origin = px(200.0);
    let cell_w = 10.0;
    let mut buf = b"ABCDEFGH".to_vec();
    let mut changes = UnsavedChanges::new();
    // Modify 1..3
    changes.apply_edit(&buf, 1, 2, b"bc");
    buf[1..3].copy_from_slice(b"bc");
    // Insert 5..7
    changes.apply_edit(&buf, 5, 0, b"XY");
    buf.splice(5..5, b"XY".iter().copied());
    // Delete at 8 (between 'F' and 'G')
    changes.apply_edit(&buf, 8, 1, b"");
    buf.remove(8);

    let markers = compute_ascii_row_change_markers(&changes, 0, buf.len(), true, origin, cell_w);
    assert_eq!(
        markers.underlines,
        vec![
            (origin + px(10.0), px(20.0), ChangeKind::Modified),
            (origin + px(50.0), px(20.0), ChangeKind::Inserted),
        ]
    );
    assert_eq!(markers.deletions, vec![origin + px(80.0)]);
}

#[test]
fn test_collect_unsaved_scrollbar_marks_positions_priorities_and_bucketing() {
    use super::{UnsavedChangeColors, collect_unsaved_scrollbar_marks};
    use crate::core::changes::UnsavedChanges;
    use crate::core::editor::LineMap;

    let theme = test_theme();
    let colors = UnsavedChangeColors::from_theme(&theme);
    let line_starts = LineMap::Standard {
        total_size: 16_000,
        bytes_per_row: 16,
    };
    let total_rows = 1000;
    let track_height = 200.0; // 100 buckets (2px each)

    // 1. Empty changes -> empty marks
    let empty_changes = UnsavedChanges::new();
    assert!(collect_unsaved_scrollbar_marks(&empty_changes, &line_starts, total_rows, colors, track_height).is_empty());

    // 2. Single hunks at start (row 0 -> bucket 0), middle (row 500 -> bucket 50), end (row 999 -> bucket 99)
    let buf = vec![0xAA; 16_000];
    let mut changes = UnsavedChanges::new();
    changes.apply_edit(&buf, 0, 1, &[0xBB]); // Modified at row 0
    changes.apply_edit(&buf, 500 * 16, 0, &[0xCC]); // Inserted at row 500
    let marks = collect_unsaved_scrollbar_marks(&changes, &line_starts, total_rows, colors, track_height);
    assert_eq!(marks.len(), 2);
    assert_eq!(marks[0].color, colors.modified);
    assert!(marks[0].position < 0.02);
    assert_eq!(marks[1].color, colors.inserted);
    assert!((marks[1].position - 0.5).abs() < 0.02);

    // 3. Multi-row hunk spans multiple buckets (rows 100..200 -> 10 buckets)
    let mut multi_changes = UnsavedChanges::new();
    multi_changes.apply_edit(&buf, 100 * 16, 100 * 16, &vec![0xFF; 100 * 16]);
    let multi_marks = collect_unsaved_scrollbar_marks(&multi_changes, &line_starts, total_rows, colors, track_height);
    assert_eq!(multi_marks.len(), 10);
    assert!(multi_marks.iter().all(|m| m.color == colors.modified));

    // 4. Priority merging inside a single bucket: Inserted + Deleted -> Modified
    let mut merge_changes = UnsavedChanges::new();
    merge_changes.apply_edit(&buf, 10 * 16, 0, &[0x11]); // Inserted row 10
    merge_changes.apply_edit(&buf, 12 * 16, 1, &[]); // Deleted row 12 (same 10-row bucket)
    let merged_marks = collect_unsaved_scrollbar_marks(&merge_changes, &line_starts, total_rows, colors, track_height);
    assert_eq!(merged_marks.len(), 1);
    assert_eq!(merged_marks[0].color, colors.modified);

    // 5. Thousands of scattered edits stay bounded by bucket_count
    let mut scattered = UnsavedChanges::new();
    let mut big_buf = vec![0u8; 16_000];
    for i in (0..16_000).step_by(8) {
        scattered.apply_edit(&big_buf, i, 1, &[1]);
        big_buf[i] = 1;
    }
    let scattered_marks = collect_unsaved_scrollbar_marks(&scattered, &line_starts, total_rows, colors, track_height);
    assert!(scattered_marks.len() <= 100);
    assert_eq!(scattered_marks.len(), 100);
}

#[test]
fn test_collect_scrollbar_marks_with_highlights_and_cache() {
    use super::{CachedScrollbarMarks, ScrollbarMarksCacheKey, UnsavedChangeColors, collect_scrollbar_marks};
    use crate::core::changes::UnsavedChanges;
    use crate::core::editor::LineMap;

    let theme = test_theme();
    let unsaved_colors = UnsavedChangeColors::from_theme(&theme);
    let line_starts = LineMap::Standard {
        total_size: 16_000,
        bytes_per_row: 16,
    };
    let total_rows = 1000;
    let track_height = 200.0; // 100 buckets (2px each)

    let yellow = hsla(0.14, 0.9, 0.5, 1.0);
    let green = hsla(0.33, 0.8, 0.45, 1.0);
    let highlights = vec![(0..16, yellow), (500 * 16..600 * 16, green), (50 * 16..50 * 16, yellow)];

    // 1. Highlights only (no unsaved changes)
    let marks = collect_scrollbar_marks(None, unsaved_colors, &highlights, None, &line_starts, total_rows, track_height);
    assert_eq!(marks.len(), 11); // 1 bucket at row 0, 10 buckets for rows 500..600; empty range ignored
    assert_eq!(marks[0].color, yellow);
    assert!(marks[1..].iter().all(|m| m.color == green));

    // 2. Highlights override unsaved marks in overlapping buckets while preserving non-overlapping unsaved marks
    let buf = vec![0xAA; 16_000];
    let mut changes = UnsavedChanges::new();
    changes.apply_edit(&buf, 0, 1, &[0xBB]); // row 0 -> overlaps highlight (yellow wins)
    changes.apply_edit(&buf, 200 * 16, 0, &[0xCC]); // row 200 -> no highlight (unsaved inserted wins)
    let merged = collect_scrollbar_marks(Some(&changes), unsaved_colors, &highlights, None, &line_starts, total_rows, track_height);
    assert_eq!(merged.len(), 12);
    assert_eq!(merged[0].color, yellow);
    assert_eq!(merged[1].color, unsaved_colors.inserted);
    assert!((merged[1].position - 0.2).abs() < 0.02);

    // 3. CachedScrollbarMarks returns cached slice when key matches and recomputes on key change
    let mut cache = CachedScrollbarMarks::default();
    let key1 = ScrollbarMarksCacheKey {
        generation: 1,
        has_unsaved_changes: true,
        layout_version: 0,
        structure_layout_version: 0,
        bytes_per_row: 16,
        total_rows,
        scrollbar_highlights_version: 1,
        scrollbar_search_marks_version: 0,
        show_unsaved_change_markers: true,
        unsaved_colors,
        track_height_bits: track_height.to_bits(),
    };
    let first = cache
        .ensure_updated(key1, Some(&changes), &highlights, None, &line_starts, track_height)
        .to_vec();
    assert_eq!(first, merged);

    let key2 = ScrollbarMarksCacheKey {
        scrollbar_highlights_version: 2,
        ..key1
    };
    let second = cache.ensure_updated(key2, None, &highlights[..1], None, &line_starts, track_height).to_vec();
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].color, yellow);
}

#[test]
#[allow(clippy::single_range_in_vec_init)]
fn test_collect_scrollbar_marks_search_only_active_emphasis_and_tail_ranges() {
    use super::{ScrollbarSearchMarksInput, UnsavedChangeColors, collect_scrollbar_marks};
    use crate::core::editor::LineMap;
    use crate::ui::components::scrollbar::{SCROLLBAR_MARK_ACTIVE_HEIGHT, SCROLLBAR_MARK_DEFAULT_HEIGHT, ScrollbarMarkLane};
    use std::sync::Arc;

    let theme = test_theme();
    let unsaved_colors = UnsavedChangeColors::from_theme(&theme);
    let line_starts = LineMap::Standard {
        total_size: 16_000,
        bytes_per_row: 16,
    };
    let total_rows = 1000;
    let track_height = 200.0; // 100 buckets (2px each)

    let passive_color = hsla(0.12, 0.85, 0.55, 1.0);
    let active_color = hsla(0.12, 0.95, 0.78, 1.0);
    let input = ScrollbarSearchMarksInput {
        ranges: Arc::new(vec![0..4, 200 * 16..200 * 16 + 4]),
        tail_ranges: Arc::new(vec![900 * 16..900 * 16 + 4]),
        current_range: Some(200 * 16..200 * 16 + 4),
        color: passive_color,
        current_color: active_color,
    };

    let marks = collect_scrollbar_marks(None, unsaved_colors, &[], Some(&input), &line_starts, total_rows, track_height);
    assert_eq!(marks.len(), 3);
    // Passive marks (bucket 0 and tail bucket 90) come first in Full lane at default height
    assert_eq!(marks[0].lane, ScrollbarMarkLane::Full);
    assert_eq!(marks[0].color, passive_color);
    assert_eq!(marks[0].height, SCROLLBAR_MARK_DEFAULT_HEIGHT);
    assert!(marks[0].position < 0.02);

    assert_eq!(marks[1].lane, ScrollbarMarkLane::Full);
    assert_eq!(marks[1].color, passive_color);
    assert_eq!(marks[1].height, SCROLLBAR_MARK_DEFAULT_HEIGHT);
    assert!((marks[1].position - 0.90).abs() < 0.02);

    // Active match mark (bucket 20) is emitted LAST on top with active color and 3px height
    assert_eq!(marks[2].lane, ScrollbarMarkLane::Full);
    assert_eq!(marks[2].color, active_color);
    assert_eq!(marks[2].height, SCROLLBAR_MARK_ACTIVE_HEIGHT);
    assert!((marks[2].position - 0.20).abs() < 0.02);

    // Truncated search where current_range lies beyond `ranges` and `tail_ranges` still renders active mark
    let truncated_input = ScrollbarSearchMarksInput {
        ranges: Arc::new(vec![0..4]),
        tail_ranges: Arc::new(vec![900 * 16..900 * 16 + 4]),
        current_range: Some(750 * 16..750 * 16 + 4),
        color: passive_color,
        current_color: active_color,
    };
    let truncated_marks = collect_scrollbar_marks(None, unsaved_colors, &[], Some(&truncated_input), &line_starts, total_rows, track_height);
    assert_eq!(truncated_marks.len(), 3);
    assert_eq!(truncated_marks[2].color, active_color);
    assert_eq!(truncated_marks[2].height, SCROLLBAR_MARK_ACTIVE_HEIGHT);
    assert!((truncated_marks[2].position - 0.75).abs() < 0.02);
}

#[test]
#[allow(clippy::single_range_in_vec_init)]
fn test_collect_scrollbar_marks_dual_lane_with_diff_and_unsaved() {
    use super::{CachedScrollbarMarks, ScrollbarMarksCacheKey, ScrollbarSearchMarksInput, UnsavedChangeColors, collect_scrollbar_marks};
    use crate::core::changes::UnsavedChanges;
    use crate::core::editor::LineMap;
    use crate::ui::components::scrollbar::{SCROLLBAR_MARK_ACTIVE_HEIGHT, ScrollbarMarkLane};
    use std::sync::Arc;

    let theme = test_theme();
    let unsaved_colors = UnsavedChangeColors::from_theme(&theme);
    let line_starts = LineMap::Standard {
        total_size: 16_000,
        bytes_per_row: 16,
    };
    let total_rows = 1000;
    let track_height = 200.0; // 100 buckets

    let buf = vec![0xAA; 16_000];
    let mut changes = UnsavedChanges::new();
    changes.apply_edit(&buf, 200 * 16, 1, &[0xBB]); // bucket 20 unsaved modified

    let diff_yellow = hsla(0.14, 0.9, 0.5, 1.0);
    let highlights = vec![(0..16, diff_yellow)]; // bucket 0 diff highlight

    let passive_warning = hsla(0.12, 0.85, 0.55, 1.0);
    let active_warning = hsla(0.12, 0.95, 0.78, 1.0);
    let search_input = ScrollbarSearchMarksInput {
        ranges: Arc::new(vec![0..4, 200 * 16..200 * 16 + 4]),
        tail_ranges: Arc::new(Vec::new()),
        current_range: Some(0..4),
        color: passive_warning,
        current_color: active_warning,
    };

    let marks = collect_scrollbar_marks(
        Some(&changes),
        unsaved_colors,
        &highlights,
        Some(&search_input),
        &line_starts,
        total_rows,
        track_height,
    );
    assert_eq!(marks.len(), 4);

    // Base Change/Diff marks occupy Left lane (including overlapping bucket 0 and bucket 20)
    assert_eq!(marks[0].lane, ScrollbarMarkLane::Left);
    assert_eq!(marks[0].color, diff_yellow);
    assert_eq!(marks[1].lane, ScrollbarMarkLane::Left);
    assert_eq!(marks[1].color, unsaved_colors.modified);

    // Search marks occupy Right lane without overwriting Change/Diff marks
    assert_eq!(marks[2].lane, ScrollbarMarkLane::Right);
    assert_eq!(marks[2].color, passive_warning);
    assert!((marks[2].position - 0.20).abs() < 0.02);

    assert_eq!(marks[3].lane, ScrollbarMarkLane::Right);
    assert_eq!(marks[3].color, active_warning);
    assert_eq!(marks[3].height, SCROLLBAR_MARK_ACTIVE_HEIGHT);
    assert!(marks[3].position < 0.02);

    // Clearing search returns Change/Diff marks to Full lane and cache invalidates on version bump
    let mut cache = CachedScrollbarMarks::default();
    let key1 = ScrollbarMarksCacheKey {
        generation: 1,
        has_unsaved_changes: true,
        layout_version: 0,
        structure_layout_version: 0,
        bytes_per_row: 16,
        total_rows,
        scrollbar_highlights_version: 1,
        scrollbar_search_marks_version: 1,
        show_unsaved_change_markers: true,
        unsaved_colors,
        track_height_bits: track_height.to_bits(),
    };
    let cached_dual = cache
        .ensure_updated(key1, Some(&changes), &highlights, Some(&search_input), &line_starts, track_height)
        .to_vec();
    assert_eq!(cached_dual, marks);

    let key2 = ScrollbarMarksCacheKey {
        scrollbar_search_marks_version: 2,
        ..key1
    };
    let cached_cleared = cache
        .ensure_updated(key2, Some(&changes), &highlights, None, &line_starts, track_height)
        .to_vec();
    assert_eq!(cached_cleared.len(), 2);
    assert!(cached_cleared.iter().all(|m| m.lane == ScrollbarMarkLane::Full));
}
