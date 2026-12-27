use super::layout::{
    build_ascii_char_map, calculate_scroll_top_for_range, centered_glyph_offset, cursor_in_row_offset, for_each_ascii_char, is_cursor_header_column,
};
use super::paint::{highlight_color_for_range, is_cursor_row};
use super::types::{
    AUTO_FIT_SCAN_BYTES, AsciiChar, CachedActiveLeafField, CachedCommentContentWidth, CachedDescContentWidth, HexGroupInfo, HexViewLayout, HexViewLayoutState,
    HorizontalScrollTarget, LayoutInput, ScrollColumn,
};
use super::{
    HexView, ascii_byte_index_from_world_x, bounded_auto_fit_range, build_hex_text_source, can_chain_to_outer, hex_grid_width, hex_grid_x,
    make_hex_view_layout, weighted_text_width,
};
use crate::core::buffer::Buffer;
use crate::core::document::Document;
use crate::core::editor::Editor;
use crate::core::encoding::Encoding;
use crate::core::layout::LineMap;
use crate::core::radix::{ByteGroupSize, DisplayRadix, HexCase};
use crate::core::structure::types::{FieldValue, ParseResult, ParsedField};
use gpui_kit::{Hsla, hsla, px};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

fn layout(width: f32, is_struct_mode: bool, show_offset: bool, show_ascii: bool) -> HexViewLayout {
    make_hex_view_layout(LayoutInput {
        bounds_width: width,
        is_struct_mode,
        show_ascii,
        ascii_col_width: 160.0,
        ascii_inner_max: 0.0,
        fixed_column_width: if is_struct_mode || show_offset { 80.0 } else { 0.0 },
        hex_col_width: 200.0,
        desc_col_width: 240.0,
        comment_col_width: 300.0,
        hex_inner_max: 120.0,
        desc_inner_max: 80.0,
        comment_inner_max: 60.0,
        section_gap: 16.0,
        content_padding: 8.0,
        scrollbar_width: 12.0,
    })
}

fn check_layout_and_scrolling() {
    let l = layout(600.0, false, true, true);
    assert_eq!(l.fixed_width, 96.0);
    assert_eq!(l.hex.start, l.fixed_width);
    assert_eq!(l.hex.inner_max, 120.0);
    assert!(l.outer_max > 0.0);
    assert!(l.outer_max < l.content_width);

    let l_no_offset = layout(800.0, false, false, true);
    assert_eq!(l_no_offset.fixed_width, 16.0);
    assert_eq!(l_no_offset.hex.start, 16.0);

    let l_hit = layout(600.0, false, true, true);
    let outer_scroll_x = 40.0;
    let hex_x = l_hit.fixed_width + 10.0;
    assert_eq!(l_hit.column_at(hex_x, outer_scroll_x), Some(ScrollColumn::Hex));
    let ascii_x = l_hit.ascii.expect("ASCII column").start - outer_scroll_x + 10.0;
    assert_eq!(l_hit.column_at(ascii_x, outer_scroll_x), Some(ScrollColumn::Ascii));
    let fixed_x = l_hit.fixed_width - 2.0;
    assert_eq!(l_hit.column_at(fixed_x, outer_scroll_x), None);

    let l_struct = layout(600.0, true, true, false);
    let description = l_struct.description.expect("description column");
    assert!(l_struct.ascii.is_none());
    assert_eq!(l_struct.max_offset(HorizontalScrollTarget::Column(ScrollColumn::Description)), 80.0);
    assert_eq!(l_struct.progress(HorizontalScrollTarget::Column(ScrollColumn::Description), 40.0), 0.5);
    assert_eq!(l_struct.column_at(description.start + 10.0, 0.0), Some(ScrollColumn::Description));

    let l_struct_ascii = layout(1000.0, true, true, true);
    assert!(l_struct_ascii.ascii.is_some());
    assert!(l_struct_ascii.description.is_some());
    let ascii_col = l_struct_ascii.ascii.unwrap();
    let desc_col = l_struct_ascii.description.unwrap();
    assert!(ascii_col.start < desc_col.start);
    assert_eq!(l_struct_ascii.column_at(ascii_col.start + 5.0, 0.0), Some(ScrollColumn::Ascii));
    assert_eq!(l_struct_ascii.column_at(desc_col.start + 5.0, 0.0), Some(ScrollColumn::Description));

    let l_zero = make_hex_view_layout(LayoutInput {
        bounds_width: 1200.0,
        is_struct_mode: false,
        show_ascii: false,
        ascii_col_width: 160.0,
        ascii_inner_max: 0.0,
        fixed_column_width: 80.0,
        hex_col_width: 200.0,
        desc_col_width: 240.0,
        comment_col_width: 300.0,
        hex_inner_max: 0.0,
        desc_inner_max: 0.0,
        comment_inner_max: 0.0,
        section_gap: 16.0,
        content_padding: 8.0,
        scrollbar_width: 12.0,
    });
    assert_eq!(l_zero.progress(HorizontalScrollTarget::Column(ScrollColumn::Hex), 10.0), 0.0);

    let l_ascii = make_hex_view_layout(LayoutInput {
        bounds_width: 600.0,
        is_struct_mode: false,
        show_ascii: true,
        ascii_col_width: 320.0,
        ascii_inner_max: 0.0,
        fixed_column_width: 80.0,
        hex_col_width: 200.0,
        desc_col_width: 240.0,
        comment_col_width: 300.0,
        hex_inner_max: 0.0,
        desc_inner_max: 0.0,
        comment_inner_max: 0.0,
        section_gap: 16.0,
        content_padding: 8.0,
        scrollbar_width: 12.0,
    });
    assert_eq!(l_ascii.ascii.expect("ASCII column").width, 320.0);

    let l_ascii_scroll = make_hex_view_layout(LayoutInput {
        bounds_width: 600.0,
        is_struct_mode: false,
        show_ascii: true,
        ascii_col_width: 80.0,
        ascii_inner_max: 80.0,
        fixed_column_width: 80.0,
        hex_col_width: 200.0,
        desc_col_width: 240.0,
        comment_col_width: 300.0,
        hex_inner_max: 0.0,
        desc_inner_max: 0.0,
        comment_inner_max: 0.0,
        section_gap: 16.0,
        content_padding: 8.0,
        scrollbar_width: 12.0,
    });
    assert_eq!(l_ascii_scroll.max_offset(HorizontalScrollTarget::Column(ScrollColumn::Ascii)), 80.0);
    assert_eq!(l_ascii_scroll.progress(HorizontalScrollTarget::Column(ScrollColumn::Ascii), 40.0), 0.5);
    let ascii_col = l_ascii_scroll.ascii.expect("ASCII column");
    assert_eq!(ascii_byte_index_from_world_x(ascii_col.start + 5.0, ascii_col, 0.0, 10.0), 0);
    assert_eq!(ascii_byte_index_from_world_x(ascii_col.start + 5.0, ascii_col, 20.0, 10.0), 2);
    assert_eq!(ascii_byte_index_from_world_x(ascii_col.start + 16.0, ascii_col, 0.0, 14.0), 1);

    for column in [ScrollColumn::Hex, ScrollColumn::Ascii, ScrollColumn::Description, ScrollColumn::Comment] {
        assert!(can_chain_to_outer(HorizontalScrollTarget::Column(column), 1.0));
    }
    assert!(!can_chain_to_outer(HorizontalScrollTarget::View, 1.0));
    assert!(!can_chain_to_outer(HorizontalScrollTarget::Column(ScrollColumn::Hex), 0.0));
}

fn check_character_mapping_and_auto_fit() {
    let buffer = "€".as_bytes();
    let map = build_ascii_char_map(Encoding::Utf8, buffer, 0, 2);
    assert_eq!(map, vec![None, Some(AsciiChar::Printable('€', 3))]);

    let map2 = build_ascii_char_map(Encoding::Utf8, buffer, 1, 2);
    assert_eq!(map2, vec![None, None]);

    // Shift-JIS spanning row boundaries: "あい" is [0x82, 0xA0, 0x82, 0xA2]
    let sjis_bytes = [0x82, 0xA0, 0x82, 0xA2];
    let map_sjis_row1 = build_ascii_char_map(Encoding::ShiftJis, &sjis_bytes, 0, 1);
    assert_eq!(map_sjis_row1, vec![Some(AsciiChar::Printable('あ', 2))]);

    let map_sjis_row2 = build_ascii_char_map(Encoding::ShiftJis, &sjis_bytes, 1, 3);
    assert_eq!(map_sjis_row2, vec![None, Some(AsciiChar::Printable('い', 2)), None]);

    // Shift-JIS multi-byte character crossing 16-byte row boundary with following characters
    let mut sjis_doc = vec![b'X'];
    sjis_doc.extend_from_slice(&[0x82, 0xA0, 0x82, 0xA2, 0x82, 0xA4, 0x82, 0xA6, 0x82, 0xA8, 0x82, 0xAA, 0x82, 0xAC]);
    sjis_doc.extend_from_slice(&[0x82, 0xAE]); // 'く' (offsets 15, 16)
    sjis_doc.extend_from_slice(&[0x82, 0xB0]); // 'け' (offsets 17, 18)
    sjis_doc.extend_from_slice(&[0x82, 0xB2]); // 'こ' (offsets 19, 20)

    let row1 = build_ascii_char_map(Encoding::ShiftJis, &sjis_doc, 0, 16);
    assert_eq!(row1[0], Some(AsciiChar::Printable('X', 1)));
    assert_eq!(row1[1], Some(AsciiChar::Printable('あ', 2)));
    assert_eq!(row1[15], Some(AsciiChar::Printable('ぐ', 2)));

    let row2 = build_ascii_char_map(Encoding::ShiftJis, &sjis_doc, 16, 16);
    assert_eq!(row2[0], None); // Continuation byte of 'ぐ' skipped without corruption
    assert_eq!(row2[1], Some(AsciiChar::Printable('げ', 2))); // 'げ' decoded cleanly
    assert_eq!(row2[3], Some(AsciiChar::Printable('ご', 2))); // 'ご' decoded cleanly

    // User report regression test:
    // 00000380: 81 41 93 c7 82 dd 8d 9e 82 de 83 41 83 76 83 8a (|、読み込むアプリ|)
    // 00000390: 82 cc 95 b6 8e 9a 83 52 81 5b 83 68 82 aa 83 59 (|の文字コードがズ|)
    let mut sample_bytes = vec![0u8; 0x380];
    sample_bytes.extend_from_slice(&[0x81, 0x41, 0x93, 0xc7, 0x82, 0xdd, 0x8d, 0x9e, 0x82, 0xde, 0x83, 0x41, 0x83, 0x76, 0x83, 0x8a]);
    sample_bytes.extend_from_slice(&[0x82, 0xcc, 0x95, 0xb6, 0x8e, 0x9a, 0x83, 0x52, 0x81, 0x5b, 0x83, 0x68, 0x82, 0xaa, 0x83, 0x59]);

    let row_380 = build_ascii_char_map(Encoding::ShiftJis, &sample_bytes, 0x380, 16);
    assert_eq!(row_380[0], Some(AsciiChar::Printable('、', 2)));
    assert_eq!(row_380[14], Some(AsciiChar::Printable('リ', 2)));

    let row_390 = build_ascii_char_map(Encoding::ShiftJis, &sample_bytes, 0x390, 16);
    assert_eq!(row_390[0], Some(AsciiChar::Printable('の', 2))); // 82 CC correctly decoded as 'の', not blank + 'フ'
    assert_eq!(row_390[2], Some(AsciiChar::Printable('文', 2)));
    assert_eq!(row_390[4], Some(AsciiChar::Printable('字', 2)));
    assert_eq!(row_390[6], Some(AsciiChar::Printable('コ', 2)));
    assert_eq!(row_390[8], Some(AsciiChar::Printable('ー', 2)));
    assert_eq!(row_390[10], Some(AsciiChar::Printable('ド', 2)));
    assert_eq!(row_390[12], Some(AsciiChar::Printable('が', 2)));
    assert_eq!(row_390[14], Some(AsciiChar::Printable('ズ', 2)));

    // Character range selection check in multi-byte encodings
    assert_eq!(Encoding::ShiftJis.char_range_at(&sample_bytes, 0x390), 0x390..0x392);
    assert_eq!(Encoding::ShiftJis.char_range_at(&sample_bytes, 0x391), 0x390..0x392);
    assert_eq!(Encoding::ShiftJis.char_range_at(&sample_bytes, 0x392), 0x392..0x394);

    let range = bounded_auto_fit_range(1024 * 1024, 500_000, 500_512);
    assert_eq!(range.len(), AUTO_FIT_SCAN_BYTES);
    assert!(range.start <= 500_000);
    assert!(range.end >= 500_512);

    assert_eq!(bounded_auto_fit_range(1024, 100, 200), 0..1024);
    let range_eof = bounded_auto_fit_range(1024 * 1024, 1_020_000, 1_020_512);
    assert_eq!(range_eof.end, 1024 * 1024);
    assert!(range_eof.start <= 1_020_000);
    assert_eq!(range_eof.len(), AUTO_FIT_SCAN_BYTES);
}

fn check_structure_and_highlights() {
    let doc = Arc::new(RwLock::new(Document::new(PathBuf::from("test.bin"), Buffer::new(vec![0; 32]))));
    let editor = Editor::new(doc);

    let field1 = ParsedField {
        id: "magic".into(),
        field_type: "u4".into(),
        offset: 0,
        size: 4,
        value: FieldValue::U32(0x12345678),
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![],
        enum_label: None,
        is_instance: false,
    };
    let field2 = ParsedField {
        id: "flags".into(),
        field_type: "u4".into(),
        offset: 4,
        size: 4,
        value: FieldValue::U32(0x00000001),
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![],
        enum_label: None,
        is_instance: false,
    };
    let field3 = ParsedField {
        id: "version".into(),
        field_type: "u4".into(),
        offset: 8,
        size: 4,
        value: FieldValue::U32(2),
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![],
        enum_label: None,
        is_instance: false,
    };

    let container = ParsedField {
        id: "header".into(),
        field_type: "Header".into(),
        offset: 0,
        size: 12,
        value: FieldValue::Struct,
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![field1.clone(), field2.clone(), field3.clone()],
        enum_label: None,
        is_instance: false,
    };

    let parse_result = ParseResult::new("test_struct".into(), vec![container], 12, vec![]);
    let char_w = 8.0;

    let width_expanded = HexView::description_content_width_in_range(&editor, &parse_result, &(0..16), char_w);
    let single_field_width = weighted_text_width(&field1.format_expression(), char_w);
    assert!(
        width_expanded > single_field_width * 2.5,
        "Expanded row width ({width_expanded}) must aggregate all fields, strictly greater than a single field ({single_field_width})"
    );

    let mut editor_collapsed = Editor::new(Arc::new(RwLock::new(Document::new(PathBuf::from("test.bin"), Buffer::new(vec![0; 32])))));
    editor_collapsed.structure.toggle_collapsed("header");
    let width_collapsed = HexView::description_content_width_in_range(&editor_collapsed, &parse_result, &(0..16), char_w);
    assert!(
        width_collapsed < width_expanded,
        "Collapsed width ({width_collapsed}) should be smaller than expanded width ({width_expanded})"
    );

    let source = build_hex_text_source(&[0x12, 0x34, 0x56], 0, DisplayRadix::Hexadecimal, ByteGroupSize::One, false, HexCase::Lower);
    let cell_width = px(8.0);
    assert_eq!(source.text.as_ref(), "12 34 56");
    assert_eq!(f32::from(hex_grid_x(source.groups[0].text_start, cell_width)), 0.0);
    assert_eq!(f32::from(hex_grid_x(source.groups[1].text_start, cell_width)), 24.0);
    assert_eq!(f32::from(hex_grid_x(source.groups[2].text_start, cell_width)), 48.0);
    assert_eq!(f32::from(hex_grid_width(source.text.len(), cell_width)), 64.0);

    let source2 = build_hex_text_source(&[0x12], 1, DisplayRadix::Hexadecimal, ByteGroupSize::Four, false, HexCase::Lower);
    assert_eq!(source2.text.as_ref(), "..12....");
    assert_eq!(f32::from(hex_grid_x(source2.groups[0].text_start, cell_width)), 0.0);
    assert_eq!(f32::from(hex_grid_x(source2.groups[0].text_end, cell_width)), 64.0);
    assert_eq!(f32::from(hex_grid_width(source2.text.len(), cell_width)), 64.0);

    let lower_src = build_hex_text_source(&[0xAB, 0xCD, 0xEF], 0, DisplayRadix::Hexadecimal, ByteGroupSize::One, true, HexCase::Lower);
    let upper_src = build_hex_text_source(&[0xAB, 0xCD, 0xEF], 0, DisplayRadix::Hexadecimal, ByteGroupSize::One, true, HexCase::Upper);
    assert_eq!(lower_src.text.as_ref(), "ab cd ef");
    assert_eq!(upper_src.text.as_ref(), "AB CD EF");

    // 8-byte midpoint gap in 16-byte rows (and no extra gap for 8-byte rows)
    let bytes16: Vec<u8> = (0..16).collect();
    let src16_g1 = build_hex_text_source(&bytes16, 0, DisplayRadix::Hexadecimal, ByteGroupSize::One, true, HexCase::Upper);
    assert_eq!(src16_g1.text.as_ref(), "00 01 02 03 04 05 06 07  08 09 0A 0B 0C 0D 0E 0F");
    assert_eq!(src16_g1.groups[8].text_start - src16_g1.groups[7].text_end, 2);
    assert_eq!(src16_g1.groups[1].text_start - src16_g1.groups[0].text_end, 1);

    let src16_g4 = build_hex_text_source(&bytes16, 0, DisplayRadix::Hexadecimal, ByteGroupSize::Four, true, HexCase::Upper);
    assert_eq!(src16_g4.text.as_ref(), "00010203 04050607  08090A0B 0C0D0E0F");
    assert_eq!(src16_g4.groups[2].text_start - src16_g4.groups[1].text_end, 2);

    let src8_g1 = build_hex_text_source(&bytes16[..8], 0, DisplayRadix::Hexadecimal, ByteGroupSize::One, true, HexCase::Upper);
    assert_eq!(src8_g1.text.as_ref(), "00 01 02 03 04 05 06 07");

    // Dynamic font-size scaling helpers match defaults at 14px and scale cleanly
    assert_eq!(super::types::row_height_for_font_size(14.0), super::types::ROW_HEIGHT);
    assert_eq!(super::types::header_height_for_font_size(14.0), super::types::HEADER_HEIGHT);
    assert_eq!(super::types::ascii_cell_width_for_font_size(14.0), super::types::ASCII_CELL_WIDTH);
    assert!(super::types::row_height_for_font_size(20.0) > super::types::ROW_HEIGHT);
    assert!(super::types::header_height_for_font_size(20.0) > super::types::HEADER_HEIGHT);
    assert!(super::types::ascii_cell_width_for_font_size(20.0) > super::types::ASCII_CELL_WIDTH);
    assert!(super::types::row_height_for_font_size(8.0) >= 18.0);
    assert!(super::types::ascii_cell_width_for_font_size(8.0) >= 7.0);
    assert_eq!(super::types::address_col_width_for_font_size(14.0, 0x1000), super::types::ADDRESS_WIDTH);
    assert!(super::types::address_col_width_for_font_size(20.0, 0x1000) > super::types::ADDRESS_WIDTH);
    assert!(super::types::address_col_width_for_font_size(14.0, 0x1_0000_0000) > super::types::ADDRESS_WIDTH);

    // Column focus flash curve holds briefly at 1.0 then fades smoothly to 0.0
    assert_eq!(super::types::column_focus_flash_alpha(-0.1), 1.0);
    assert_eq!(super::types::column_focus_flash_alpha(0.0), 1.0);
    assert_eq!(super::types::column_focus_flash_alpha(0.2), 1.0);
    let mid_alpha = super::types::column_focus_flash_alpha(0.6);
    assert!(mid_alpha > 0.0 && mid_alpha < 1.0);
    assert!(super::types::column_focus_flash_alpha(0.8) < mid_alpha);
    assert_eq!(super::types::column_focus_flash_alpha(1.0), 0.0);
    assert_eq!(super::types::column_focus_flash_alpha(1.5), 0.0);

    assert_eq!(centered_glyph_offset(10.0, 6.0), 2.0);
    assert_eq!(centered_glyph_offset(10.0, 12.0), 0.0);

    let state = HexViewLayoutState {
        address_col_width: 120.0,
        hex_col_width: 350.0,
        desc_col_width: 280.0,
        comment_col_width: 400.0,
        ascii_col_width: 180.0,
        show_offset: false,
        show_ascii: true,
        show_header: false,
        scroll_offset: 42,
        outer_scroll_x: 15.0,
        hex_scroll_x: 25.0,
        ascii_scroll_x: 35.0,
        desc_scroll_x: 45.0,
        comment_scroll_x: 55.0,
    };
    let cloned = state.clone();
    assert_eq!(cloned.address_col_width, 120.0);
    assert_eq!(cloned.scroll_offset, 42);

    let highlight_color = hsla(0.1, 0.8, 0.5, 0.35);
    let highlights = [(0..16, highlight_color)];
    assert_eq!(highlight_color_for_range(4, 8, &highlights), Some(highlight_color));
    assert_eq!(highlight_color_for_range(20, 24, &highlights), None);
}

fn check_ascii_non_printable_mapping() {
    let ascii_bytes = [b'H', b'e', 0x00, 0x1F, b'!', b'.', 0x7F, 0xFF];
    let map = build_ascii_char_map(Encoding::Ascii, &ascii_bytes, 0, 8);
    assert_eq!(
        map,
        vec![
            Some(AsciiChar::Printable('H', 1)),
            Some(AsciiChar::Printable('e', 1)),
            Some(AsciiChar::NonPrintable),
            Some(AsciiChar::NonPrintable),
            Some(AsciiChar::Printable('!', 1)),
            Some(AsciiChar::Printable('.', 1)),
            Some(AsciiChar::NonPrintable),
            Some(AsciiChar::NonPrintable),
        ]
    );

    // Verify helper methods on AsciiChar
    assert_eq!(AsciiChar::Printable('A', 1).character(), 'A');
    assert_eq!(AsciiChar::Printable('A', 1).byte_len(), 1);
    assert!(AsciiChar::Printable('A', 1).is_printable());

    assert_eq!(AsciiChar::NonPrintable.character(), '.');
    assert_eq!(AsciiChar::NonPrintable.byte_len(), 1);
    assert!(!AsciiChar::NonPrintable.is_printable());

    // Verify EOF boundary handling: past-EOF cells remain None
    let short_buffer = [0x00, b'A'];
    let map_short = build_ascii_char_map(Encoding::Ascii, &short_buffer, 0, 4);
    assert_eq!(map_short, vec![Some(AsciiChar::NonPrintable), Some(AsciiChar::Printable('A', 1)), None, None,]);
}

fn check_calculate_scroll_top_for_range() {
    // 1. Target is already inside visible rows (10..=19 for top=10, visible=10, total=100)
    assert_eq!(calculate_scroll_top_for_range(10, 10, 100, 10, 10), None);
    assert_eq!(calculate_scroll_top_for_range(10, 10, 100, 15, 15), None);
    assert_eq!(calculate_scroll_top_for_range(10, 10, 100, 19, 19), None);
    assert_eq!(calculate_scroll_top_for_range(10, 10, 100, 12, 17), None);
    assert_eq!(calculate_scroll_top_for_range(10, 10, 100, 10, 19), None);

    // 2. Target is above visible rows (4-row top margin above start_row)
    assert_eq!(calculate_scroll_top_for_range(10, 10, 100, 5, 5), Some(1));
    assert_eq!(calculate_scroll_top_for_range(10, 10, 100, 0, 0), Some(0));
    assert_eq!(calculate_scroll_top_for_range(10, 10, 100, 4, 8), Some(0));
    assert_eq!(calculate_scroll_top_for_range(10, 10, 100, 8, 15), Some(4));

    // 3. Target is below visible rows (4-row top margin above start_row)
    assert_eq!(calculate_scroll_top_for_range(10, 10, 100, 20, 20), Some(16));
    assert_eq!(calculate_scroll_top_for_range(10, 10, 100, 25, 25), Some(21));
    assert_eq!(calculate_scroll_top_for_range(10, 10, 100, 20, 24), Some(16));
    assert_eq!(calculate_scroll_top_for_range(10, 10, 100, 15, 22), Some(11));

    // 4. Target range larger than viewport (span >= visible_rows)
    // Aligns 4-row margin above start_row
    assert_eq!(calculate_scroll_top_for_range(10, 10, 100, 30, 50), Some(26));
    assert_eq!(calculate_scroll_top_for_range(10, 10, 100, 10, 30), Some(6));

    // 5. Total rows / document boundary clamping
    assert_eq!(calculate_scroll_top_for_range(0, 10, 50, 48, 48), Some(40));
    assert_eq!(calculate_scroll_top_for_range(0, 10, 50, 49, 49), Some(40));
    assert_eq!(calculate_scroll_top_for_range(0, 10, 50, 60, 60), Some(40));

    // 6. Degenerate and edge cases
    assert_eq!(calculate_scroll_top_for_range(0, 0, 50, 5, 5), Some(1)); // visible_rows = 0 treated as 1
    assert_eq!(calculate_scroll_top_for_range(10, 10, 100, 8, 4), Some(0)); // inverted range normalized
    assert_eq!(calculate_scroll_top_for_range(0, 10, 1, 0, 0), None); // single-row document
}

fn check_hex_editing_state() {
    use super::input_controller::{HexCommit, HexInputResult, PendingHexInput};
    use super::types::EditColumn;

    let mut input = super::InputController::new();
    assert!(!input.has_pending());
    assert_eq!(input.pending_hex_digit(), None);
    assert!(input.is_hex());
    assert!(!input.is_ascii());

    // Switch column
    input.set_active_column(EditColumn::Ascii);
    assert!(input.is_ascii());
    assert!(!input.is_hex());
    input.set_active_column(EditColumn::Hex);

    // 1. Two-digit typing sequence (0x0A then 0x0B -> 0xAB)
    let res1 = input.handle_hex_digit(0x0a, 0, None, false, DisplayRadix::Hexadecimal);
    assert_eq!(res1, HexInputResult::Pending(PendingHexInput { offset: 0, digit: 0x0a }));
    assert!(input.has_pending());
    assert_eq!(input.pending_hex_digit(), Some((0, 0x0a)));

    let res2 = input.handle_hex_digit(0x0b, 0, None, false, DisplayRadix::Hexadecimal);
    assert_eq!(
        res2,
        HexInputResult::Commit(HexCommit {
            offset: 0,
            value: 0xab,
            replacement_range: None,
        })
    );
    assert!(!input.has_pending());
    assert_eq!(input.pending_hex_digit(), None);

    // 2. Navigation commit with zero padding (typing 0x01 then moving away -> 0x01)
    let res3 = input.handle_hex_digit(0x01, 2, None, false, DisplayRadix::Hexadecimal);
    assert_eq!(res3, HexInputResult::Pending(PendingHexInput { offset: 2, digit: 0x01 }));
    let commit = input.commit_pending_with_zero(DisplayRadix::Hexadecimal, false);
    assert_eq!(
        commit,
        Some(HexCommit {
            offset: 2,
            value: 0x01,
            replacement_range: None,
        })
    );
    assert!(!input.has_pending());

    // 3. Selection replacement
    let res4 = input.handle_hex_digit(0x0f, 0, Some(3..7), false, DisplayRadix::Hexadecimal);
    assert_eq!(res4, HexInputResult::Pending(PendingHexInput { offset: 3, digit: 0x0f }));
    let res5 = input.handle_hex_digit(0x0e, 3, None, false, DisplayRadix::Hexadecimal);
    assert_eq!(
        res5,
        HexInputResult::Commit(HexCommit {
            offset: 3,
            value: 0xfe,
            replacement_range: Some(3..7),
        })
    );

    // 4. Cancel pending (e.g. Backspace / Escape)
    input.handle_hex_digit(0x09, 10, None, false, DisplayRadix::Hexadecimal);
    assert!(input.has_pending());
    assert!(input.cancel_pending());
    assert!(!input.has_pending());
    assert!(!input.cancel_pending());

    // 5. Read-only and non-hex radix rejection
    assert_eq!(input.handle_hex_digit(0x01, 0, None, true, DisplayRadix::Hexadecimal), HexInputResult::Ignored);
    assert_eq!(input.handle_hex_digit(0x01, 0, None, false, DisplayRadix::Binary), HexInputResult::Ignored);

    // 6. ASCII/text encoding (single & multi-byte IME input)
    assert_eq!(input.encode_ascii_text("A", Encoding::Utf8, false), Some(vec![0x41]));
    assert_eq!(input.encode_ascii_text("日本語", Encoding::Utf8, false), Some("日本語".as_bytes().to_vec()));
    assert_eq!(input.encode_ascii_text("\n", Encoding::Utf8, false), None);
    assert_eq!(input.encode_ascii_text("A", Encoding::Utf8, true), None);

    // 7. 16-bit LE navigation
    assert_eq!(crate::core::radix::next_visual_byte(1, 4, ByteGroupSize::Two, false), 0);
    assert_eq!(crate::core::radix::next_visual_byte(0, 4, ByteGroupSize::Two, false), 3);
    assert_eq!(crate::core::radix::prev_visual_byte(0, 4, ByteGroupSize::Two, false), 1);
    assert_eq!(crate::core::radix::prev_visual_byte(3, 4, ByteGroupSize::Two, false), 0);
}

fn check_cursor_row_and_header_highlight() {
    let line_starts = LineMap::Standard {
        total_size: 32,
        bytes_per_row: 16,
    };

    // 1. is_cursor_row for normal positions
    // Cursor at offset 0 (Row 0)
    assert!(is_cursor_row(0, 0, 0, 16, &line_starts, 32));
    assert!(!is_cursor_row(0, 1, 16, 32, &line_starts, 32));

    // Cursor at offset 15 (Row 0 end)
    assert!(is_cursor_row(15, 0, 0, 16, &line_starts, 32));
    assert!(!is_cursor_row(15, 1, 16, 32, &line_starts, 32));

    // Cursor at offset 16 (Row 1 start)
    assert!(!is_cursor_row(16, 0, 0, 16, &line_starts, 32));
    assert!(is_cursor_row(16, 1, 16, 32, &line_starts, 32));

    // Cursor at offset 25 (Row 1 middle)
    assert!(!is_cursor_row(25, 0, 0, 16, &line_starts, 32));
    assert!(is_cursor_row(25, 1, 16, 32, &line_starts, 32));

    // 2. is_cursor_row for EOF with new line
    // total_size 32: 32 bytes = 2 full rows (row 0, row 1). Cursor at 32 is on a new line (row 2).
    assert!(!is_cursor_row(32, 0, 0, 16, &line_starts, 32));
    assert!(!is_cursor_row(32, 1, 16, 32, &line_starts, 32));
    assert!(is_cursor_row(32, 2, 32, 32, &line_starts, 32));

    // 3. is_cursor_row for EOF without new line
    let line_starts_20 = LineMap::Standard {
        total_size: 20,
        bytes_per_row: 16,
    };
    // total_size 20: row 0 [0, 16), row 1 [16, 20). Cursor at 20 is on row 1 (last line).
    assert!(!is_cursor_row(20, 0, 0, 16, &line_starts_20, 20));
    assert!(is_cursor_row(20, 1, 16, 20, &line_starts_20, 20));

    // 4. is_cursor_row for empty file
    let line_starts_empty = LineMap::Standard {
        total_size: 0,
        bytes_per_row: 16,
    };
    assert!(is_cursor_row(0, 0, 0, 0, &line_starts_empty, 0));

    // 5. cursor_in_row_offset
    assert_eq!(cursor_in_row_offset(0, 32, &line_starts), 0);
    assert_eq!(cursor_in_row_offset(5, 32, &line_starts), 5);
    assert_eq!(cursor_in_row_offset(15, 32, &line_starts), 15);
    assert_eq!(cursor_in_row_offset(16, 32, &line_starts), 0);
    assert_eq!(cursor_in_row_offset(21, 32, &line_starts), 5);
    // EOF on new line -> offset is 0 on the new line
    assert_eq!(cursor_in_row_offset(32, 32, &line_starts), 0);
    // EOF not on new line -> offset is 4 on row 1
    assert_eq!(cursor_in_row_offset(20, 20, &line_starts_20), 4);
    // Empty buffer
    assert_eq!(cursor_in_row_offset(0, 0, &line_starts_empty), 0);

    // 6. is_cursor_header_column
    // Group with 1-byte groups: 0..1, 1..2, ..., 15..16
    let group_4 = HexGroupInfo {
        chunk_start: 4,
        chunk_end: 5,
        start_slot: 0,
        text_start: 0,
        text_end: 2,
    };
    assert!(is_cursor_header_column(4, 4, group_4, 16));
    assert!(!is_cursor_header_column(3, 4, group_4, 16));
    assert!(!is_cursor_header_column(5, 4, group_4, 16));

    // Group with 2-byte groups: e.g. 2..4 (+2)
    let group_2 = HexGroupInfo {
        chunk_start: 2,
        chunk_end: 4,
        start_slot: 0,
        text_start: 0,
        text_end: 4,
    };
    assert!(is_cursor_header_column(2, 1, group_2, 8));
    assert!(is_cursor_header_column(3, 1, group_2, 8));
    assert!(!is_cursor_header_column(1, 1, group_2, 8));
    assert!(!is_cursor_header_column(4, 1, group_2, 8));

    // Last column handling for position at/past end of line
    let group_last = HexGroupInfo {
        chunk_start: 15,
        chunk_end: 16,
        start_slot: 0,
        text_start: 0,
        text_end: 2,
    };
    assert!(is_cursor_header_column(15, 15, group_last, 16));
    assert!(is_cursor_header_column(16, 15, group_last, 16));
}

fn check_description_indentation_with_duplicate_element_names() {
    use crate::ui::views::hex_view::calculate_description_indent_level;

    let leaf_val = ParsedField {
        id: "val".into(),
        field_type: "u2".into(),
        offset: 8,
        size: 2,
        value: FieldValue::U16(0x1234),
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![],
        enum_label: None,
        is_instance: false,
    };
    let inner_body = ParsedField {
        id: "body".into(),
        field_type: "extended_timestamp".into(),
        offset: 8,
        size: 2,
        value: FieldValue::Struct,
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![leaf_val],
        enum_label: None,
        is_instance: false,
    };
    let entries = ParsedField {
        id: "entries[0]".into(),
        field_type: "extra_field".into(),
        offset: 8,
        size: 2,
        value: FieldValue::Struct,
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![inner_body],
        enum_label: None,
        is_instance: false,
    };
    let extra = ParsedField {
        id: "extra".into(),
        field_type: "extras".into(),
        offset: 8,
        size: 2,
        value: FieldValue::Struct,
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![entries],
        enum_label: None,
        is_instance: false,
    };
    let header = ParsedField {
        id: "header".into(),
        field_type: "local_file_header".into(),
        offset: 4,
        size: 6,
        value: FieldValue::Struct,
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![extra],
        enum_label: None,
        is_instance: false,
    };
    let payload_body = ParsedField {
        id: "body".into(),
        field_type: "bytes".into(),
        offset: 10,
        size: 10,
        value: FieldValue::Bytes(vec![0; 10]),
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![],
        enum_label: None,
        is_instance: false,
    };
    let outer_body = ParsedField {
        id: "body".into(),
        field_type: "local_file".into(),
        offset: 4,
        size: 16,
        value: FieldValue::Struct,
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![header, payload_body],
        enum_label: None,
        is_instance: false,
    };
    let section = ParsedField {
        id: "sections[0]".into(),
        field_type: "pk_section".into(),
        offset: 0,
        size: 20,
        value: FieldValue::Struct,
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![outer_body],
        enum_label: None,
        is_instance: false,
    };

    let parse_result = ParseResult::new("zip_test".into(), vec![section], 20, vec![]);

    let outer_containers = parse_result.find_container_structs_starting_at(4, 1);
    let outer_body_field = outer_containers.iter().find(|f| f.id == "body" && f.offset == 4).unwrap();
    assert_eq!(outer_body_field.depth, 1);

    let inner_containers = parse_result.find_container_structs_starting_at(8, 1);
    let inner_body_field = inner_containers.iter().find(|f| f.id == "body" && f.offset == 8).unwrap();
    assert_eq!(inner_body_field.depth, 5);

    let active_ranges = parse_result.find_active_struct_ranges(8, 1);
    assert!(active_ranges.iter().any(|r| r.id == "body" && r.depth == 1));
    assert!(active_ranges.iter().any(|r| r.id == "body" && r.depth == 5));

    // Outer body header row indent must be 1
    let indent_outer = calculate_description_indent_level(None, Some(outer_body_field), None, active_ranges.len());
    assert_eq!(indent_outer, 1);

    // Inner body header row indent must be 5 (not 1)
    let indent_inner = calculate_description_indent_level(None, Some(inner_body_field), None, active_ranges.len());
    assert_eq!(indent_inner, 5);

    // Payload body leaf row indent must be 2
    let payload_leaves = parse_result.find_leaf_fields_starting_at(10, 1);
    let payload_field = payload_leaves.iter().find(|f| f.id == "body").unwrap();
    assert_eq!(payload_field.depth, 2);
    let indent_payload = calculate_description_indent_level(None, None, Some(payload_field), active_ranges.len());
    assert_eq!(indent_payload, 2);
}

#[test]
fn test_hex_view_layout_suite() {
    check_layout_and_scrolling();
    check_character_mapping_and_auto_fit();
    check_structure_and_highlights();
    check_ascii_non_printable_mapping();
    check_calculate_scroll_top_for_range();
    check_hex_editing_state();
    check_cursor_row_and_header_highlight();
    check_description_indentation_with_duplicate_element_names();
    check_row_render_cache();
    check_bytes_per_row_lifecycle();
    check_dual_search_highlight_resolution_and_precedence();
    check_search_visibility_lifecycle();
}

#[test]
fn test_dual_search_highlight_resolution_and_precedence() {
    check_dual_search_highlight_resolution_and_precedence();
}

#[test]
fn test_search_visibility_lifecycle() {
    check_search_visibility_lifecycle();
}

fn check_row_render_cache() {
    use super::row_cache::*;
    use super::types::HexTextSource;

    fn dummy_row(offset: usize, next_offset: usize, addr: usize) -> CachedRow {
        CachedRow {
            offset,
            next_offset,
            physical_address: addr,
            shaped_addr: None,
            hex_source: HexTextSource {
                text: gpui_kit::SharedString::from("00 01"),
                groups: Vec::new(),
            },
            hex_glyphs: None,
            ascii_cells: Vec::new(),
            ascii_glyphs: None,
            structure_fields: None,
            desc: None,
        }
    }

    let mut cache = RowRenderCache::default();
    cache.insert(0, dummy_row(0, 16, 0x1000));
    cache.insert(1, dummy_row(16, 32, 0x1010));

    assert_eq!(cache.get(0).unwrap().physical_address, 0x1000);
    assert_eq!(cache.get(1).unwrap().physical_address, 0x1010);
    assert!(cache.get(2).is_none());
    assert!(cache.get_for_range(0, 0, 16).is_some());
    assert!(cache.get_for_range(0, 0, 4).is_none(), "Mismatched next_offset must miss cache");
    assert!(cache.get_for_range(0, 16, 32).is_none(), "Mismatched offset must miss cache");

    let font_fam = gpui_kit::SharedString::from("monospace");
    let base_key = RowRenderCacheKey {
        generation: 1,
        layout_version: 1,
        pattern_layout_version: 0,
        bytes_per_row: 16,
        structure_layout_version: 0,
        is_parsing_structure: false,
        show_offset: true,
        show_ascii: true,
        parse_result_ptr: 0,
        font_size: px(13.0),
        font_family: &font_fam,
        radix: DisplayRadix::Hexadecimal,
        group_size: ByteGroupSize::One,
        is_big_endian: true,
        hex_case: HexCase::Lower,
        encoding: Encoding::Ascii,
        theme_bg: hsla(0.0, 0.0, 0.0, 1.0),
        theme_fg: hsla(0.0, 0.0, 1.0, 1.0),
    };
    cache.validate(base_key);
    cache.insert(0, dummy_row(0, 16, 0x1000));

    // Same parameters -> cached row retained
    cache.validate(base_key);
    assert!(cache.get(0).is_some());

    // Generation changed -> cached row invalidated
    let gen2_key = RowRenderCacheKey { generation: 2, ..base_key };
    cache.validate(gen2_key);
    assert!(cache.get(0).is_none());

    // Structure layout version changed -> cached row invalidated
    let struct_v1_key = RowRenderCacheKey {
        structure_layout_version: 1,
        ..gen2_key
    };
    cache.validate(struct_v1_key);
    cache.insert(0, dummy_row(0, 16, 0x2000));
    let struct_v2_key = RowRenderCacheKey {
        structure_layout_version: 2,
        ..gen2_key
    };
    cache.validate(struct_v2_key);
    assert!(cache.get(0).is_none());

    // Parsing flag changed -> cached row invalidated
    cache.insert(0, dummy_row(0, 16, 0x2000));
    let parsing_key = RowRenderCacheKey {
        is_parsing_structure: true,
        ..struct_v2_key
    };
    cache.validate(parsing_key);
    assert!(cache.get(0).is_none());

    // Show ASCII / show offset changed -> cached row invalidated
    cache.insert(0, dummy_row(0, 16, 0x2000));
    let no_ascii_key = RowRenderCacheKey {
        show_ascii: false,
        ..parsing_key
    };
    cache.validate(no_ascii_key);
    assert!(cache.get(0).is_none());

    cache.insert(0, dummy_row(0, 16, 0x2000));
    let no_offset_key = RowRenderCacheKey {
        show_offset: false,
        ..no_ascii_key
    };
    cache.validate(no_offset_key);
    assert!(cache.get(0).is_none());

    // Bytes per row changed -> cached row invalidated
    cache.insert(0, dummy_row(0, 16, 0x2000));
    // Same bytes_per_row -> retained
    cache.validate(no_offset_key);
    assert!(cache.get(0).is_some());
    // Changed bytes_per_row (e.g. 16 -> 8) -> invalidated
    let bpr8_key = RowRenderCacheKey {
        bytes_per_row: 8,
        ..no_offset_key
    };
    cache.validate(bpr8_key);
    assert!(cache.get(0).is_none());

    // HexCase changed -> cached row invalidated
    cache.insert(0, dummy_row(0, 8, 0x2000));
    assert!(cache.get(0).is_some());
    cache.validate(RowRenderCacheKey {
        hex_case: HexCase::Upper,
        ..bpr8_key
    });
    assert!(cache.get(0).is_none());
}

fn check_bytes_per_row_lifecycle() {
    use super::row_cache::*;
    use super::types::HexTextSource;

    let doc = Arc::new(RwLock::new(Document::new(PathBuf::from("/test.bin"), Buffer::new(vec![0xAA; 64]))));
    let mut editor = Editor::new(doc);
    assert_eq!(editor.bytes_per_row(), 16);
    let line_starts_16 = editor.line_starts();
    assert_eq!(line_starts_16.bytes_per_row(), 16);
    assert_eq!(line_starts_16.len(), 4);
    assert_eq!(line_starts_16.get(0), Some(0));
    assert_eq!(line_starts_16.get(1), Some(16));

    let mut cache = RowRenderCache::default();
    let font_fam = gpui_kit::SharedString::from("monospace");
    let make_key = |bpr: usize| RowRenderCacheKey {
        generation: 1,
        layout_version: 1,
        pattern_layout_version: 0,
        bytes_per_row: bpr,
        structure_layout_version: 0,
        is_parsing_structure: false,
        show_offset: true,
        show_ascii: true,
        parse_result_ptr: 0,
        font_size: px(13.0),
        font_family: &font_fam,
        radix: DisplayRadix::Hexadecimal,
        group_size: ByteGroupSize::One,
        is_big_endian: true,
        hex_case: HexCase::Lower,
        encoding: Encoding::Ascii,
        theme_bg: hsla(0.0, 0.0, 0.0, 1.0),
        theme_fg: hsla(0.0, 0.0, 1.0, 1.0),
    };
    cache.validate(make_key(line_starts_16.bytes_per_row()));
    cache.insert(
        0,
        CachedRow {
            offset: 0,
            next_offset: 16,
            physical_address: 0,
            shaped_addr: None,
            hex_source: HexTextSource {
                text: gpui_kit::SharedString::from("AA ".repeat(16)),
                groups: Vec::new(),
            },
            hex_glyphs: None,
            ascii_cells: Vec::new(),
            ascii_glyphs: None,
            structure_fields: None,
            desc: None,
        },
    );
    assert!(cache.get(0).is_some());

    // Update bytes_per_row to 8
    editor.set_bytes_per_row(8);
    assert_eq!(editor.bytes_per_row(), 8);
    let line_starts_8 = editor.line_starts();
    assert_eq!(line_starts_8.bytes_per_row(), 8);
    assert_eq!(line_starts_8.len(), 8);
    assert_eq!(line_starts_8.get(0), Some(0));
    assert_eq!(line_starts_8.get(1), Some(8));

    // When cache is validated with new line_starts.bytes_per_row(), cached rows are invalidated
    cache.validate(make_key(line_starts_8.bytes_per_row()));
    assert!(cache.get(0).is_none(), "Changing bytes_per_row from 16 to 8 must invalidate cached rows");

    // Insert row for 8 bytes per row
    cache.insert(
        0,
        CachedRow {
            offset: 0,
            next_offset: 8,
            physical_address: 0,
            shaped_addr: None,
            hex_source: HexTextSource {
                text: gpui_kit::SharedString::from("AA ".repeat(8)),
                groups: Vec::new(),
            },
            hex_glyphs: None,
            ascii_cells: Vec::new(),
            ascii_glyphs: None,
            structure_fields: None,
            desc: None,
        },
    );
    assert!(cache.get(0).is_some());

    // Update bytes_per_row to 32
    editor.set_bytes_per_row(32);
    assert_eq!(editor.bytes_per_row(), 32);
    let line_starts_32 = editor.line_starts();
    assert_eq!(line_starts_32.bytes_per_row(), 32);
    assert_eq!(line_starts_32.len(), 2);
    assert_eq!(line_starts_32.get(0), Some(0));
    assert_eq!(line_starts_32.get(1), Some(32));

    cache.validate(make_key(line_starts_32.bytes_per_row()));
    assert!(cache.get(0).is_none(), "Changing bytes_per_row from 8 to 32 must invalidate cached rows");
}

fn merge_search_and_find_highlights_for_test(
    search_highlights: Vec<(std::ops::Range<usize>, Hsla)>,
    find_highlights: Vec<(std::ops::Range<usize>, Hsla)>,
) -> Vec<(std::ops::Range<usize>, Hsla)> {
    crate::ui::views::editor_view::compose_search_highlights(search_highlights, find_highlights)
}

fn check_dual_search_highlight_resolution_and_precedence() {
    let search_panel_color = hsla(0.55, 0.7, 0.4, 1.0);
    let find_prominent = hsla(0.12, 0.9, 0.5, 1.0);
    let find_active_cursor = hsla(0.12, 0.9, 0.7, 1.0);

    // Scenario 1: Partial overlap - Find Widget match is inside SearchPanel match
    // SearchPanel matches 10..30.
    // Find Widget matches 16..24 with prominent highlight.
    let search_hl = vec![(10..30, search_panel_color)];
    let find_hl = vec![(16..24, find_prominent)];
    let merged = merge_search_and_find_highlights_for_test(search_hl, find_hl);

    // Verify non-overlapping SearchPanel ranges retain search panel highlight
    assert_eq!(highlight_color_for_range(10, 11, &merged), Some(search_panel_color));
    assert_eq!(highlight_color_for_range(15, 16, &merged), Some(search_panel_color));
    assert_eq!(highlight_color_for_range(24, 25, &merged), Some(search_panel_color));
    assert_eq!(highlight_color_for_range(29, 30, &merged), Some(search_panel_color));

    // Verify overlapping range is overridden by prominent Find Widget highlight
    assert_eq!(highlight_color_for_range(16, 17, &merged), Some(find_prominent));
    assert_eq!(highlight_color_for_range(20, 21, &merged), Some(find_prominent));
    assert_eq!(highlight_color_for_range(23, 24, &merged), Some(find_prominent));

    // Outside ranges have no highlight
    assert_eq!(highlight_color_for_range(9, 10, &merged), None);
    assert_eq!(highlight_color_for_range(30, 31, &merged), None);

    // Scenario 2: Active match under cursor in Find Widget overriding SearchPanel
    // SearchPanel matches 0..10 and 40..50.
    // Find Widget has normal match at 5..15 and active cursor match at 42..48.
    let search_hl2 = vec![(0..10, search_panel_color), (40..50, search_panel_color)];
    let find_hl2 = vec![(5..15, find_prominent), (42..48, find_active_cursor)];
    let merged2 = merge_search_and_find_highlights_for_test(search_hl2, find_hl2);

    // 0..5 retains SearchPanel highlight
    assert_eq!(highlight_color_for_range(2, 3, &merged2), Some(search_panel_color));
    // 5..15 overrides with prominent find highlight
    assert_eq!(highlight_color_for_range(5, 6, &merged2), Some(find_prominent));
    assert_eq!(highlight_color_for_range(8, 9, &merged2), Some(find_prominent));
    assert_eq!(highlight_color_for_range(12, 13, &merged2), Some(find_prominent));
    // 40..42 retains SearchPanel highlight
    assert_eq!(highlight_color_for_range(41, 42, &merged2), Some(search_panel_color));
    // 42..48 overrides with active cursor find highlight
    assert_eq!(highlight_color_for_range(44, 45, &merged2), Some(find_active_cursor));
    // 48..50 retains SearchPanel highlight
    assert_eq!(highlight_color_for_range(49, 50, &merged2), Some(search_panel_color));

    // Scenario 3: Complete overlap - Find Widget completely encompasses SearchPanel match
    let search_hl3 = vec![(10..20, search_panel_color)];
    let find_hl3 = vec![(8..22, find_prominent)];
    let merged3 = merge_search_and_find_highlights_for_test(search_hl3, find_hl3);
    assert_eq!(merged3.len(), 1);
    assert_eq!(merged3[0], (8..22, find_prominent));
    assert_eq!(highlight_color_for_range(15, 16, &merged3), Some(find_prominent));

    // Scenario 4: Disjoint matches (no overlap) - both retain their respective highlights
    let search_hl4 = vec![(0..8, search_panel_color)];
    let find_hl4 = vec![(12..20, find_prominent)];
    let merged4 = merge_search_and_find_highlights_for_test(search_hl4, find_hl4);
    assert_eq!(highlight_color_for_range(4, 5, &merged4), Some(search_panel_color));
    assert_eq!(highlight_color_for_range(10, 11, &merged4), None);
    assert_eq!(highlight_color_for_range(16, 17, &merged4), Some(find_prominent));
}

#[allow(clippy::single_range_in_vec_init)]
fn check_search_visibility_lifecycle() {
    use crate::core::search::{SearchLimit, find_occurrences_segmented, parse_text_pattern};

    type HighlightList = Vec<(std::ops::Range<usize>, Hsla)>;

    let buffer_data = b"ABC 123 DEF 123 GHI";
    let segments = [0..buffer_data.len()];
    let search_panel_query = "123";
    let find_widget_query = "DEF 123";

    let search_panel_color = hsla(0.55, 0.7, 0.4, 1.0);
    let find_prominent = hsla(0.12, 0.9, 0.5, 1.0);

    // Helper that models EditorView::update_highlights generation logic
    let generate_highlights = |is_search_visible: bool| -> (HighlightList, HighlightList) {
        // 1. SearchPanel matches
        let pattern_search = parse_text_pattern(search_panel_query, Encoding::Ascii).unwrap();
        let search_matches = find_occurrences_segmented(buffer_data, &pattern_search, SearchLimit::Unlimited, &segments, None);
        let search_hl: Vec<_> = search_matches
            .into_iter()
            .map(|offset| (offset..offset + pattern_search.len(), search_panel_color))
            .collect();

        // 2. Find Widget matches (emitted ONLY if is_search_visible is true)
        let find_hl = if is_search_visible && !find_widget_query.is_empty() {
            let pattern_find = parse_text_pattern(find_widget_query, Encoding::Ascii).unwrap();
            let find_matches = find_occurrences_segmented(buffer_data, &pattern_find, SearchLimit::Unlimited, &segments, None);
            find_matches
                .into_iter()
                .map(|offset| (offset..offset + pattern_find.len(), find_prominent))
                .collect()
        } else {
            Vec::new()
        };

        (search_hl, find_hl)
    };

    // State 1: Search bar is visible (`is_search_visible == true`)
    let (search_hl1, find_hl1) = generate_highlights(true);
    assert_eq!(search_hl1.len(), 2); // "123" at 4..7 and 12..15
    assert_eq!(find_hl1.len(), 1); // "DEF 123" at 8..15

    let merged1 = merge_search_and_find_highlights_for_test(search_hl1, find_hl1);
    // Byte 5 ("123" at 4..7) has no overlap with find (8..15) -> retains search_panel_color
    assert_eq!(highlight_color_for_range(5, 6, &merged1), Some(search_panel_color));
    // Byte 10 ("DEF" at 8..11) is part of find -> find_prominent
    assert_eq!(highlight_color_for_range(10, 11, &merged1), Some(find_prominent));
    // Byte 13 ("123" at 12..15) overlaps find (8..15) -> Find Widget overrides SearchPanel
    assert_eq!(highlight_color_for_range(13, 14, &merged1), Some(find_prominent));

    // State 2: Search bar is dismissed / closed (`is_search_visible == false`)
    let (search_hl2, find_hl2) = generate_highlights(false);
    // Crucial requirement: Exactly 0 find highlights emitted when is_search_visible == false
    assert_eq!(find_hl2.len(), 0, "0 find highlights must be emitted when search bar is not visible");
    assert_eq!(search_hl2.len(), 2, "SearchPanel highlights must remain intact");

    let merged2 = merge_search_and_find_highlights_for_test(search_hl2, find_hl2);
    // SearchPanel highlights remain active in HexView
    assert_eq!(highlight_color_for_range(5, 6, &merged2), Some(search_panel_color));
    // Byte 10 (DEF 123) is no longer highlighted because Find Widget is dismissed
    assert_eq!(highlight_color_for_range(10, 11, &merged2), None);
    // Byte 13 (second "123") has reverted to SearchPanel's highlight
    assert_eq!(highlight_color_for_range(13, 14, &merged2), Some(search_panel_color));

    // State 3: Search bar is re-opened (`is_search_visible == true`)
    let (search_hl3, find_hl3) = generate_highlights(true);
    assert_eq!(find_hl3.len(), 1);
    let merged3 = merge_search_and_find_highlights_for_test(search_hl3, find_hl3);
    // Byte 10 is prominent find highlight again
    assert_eq!(highlight_color_for_range(10, 11, &merged3), Some(find_prominent));
    // Byte 13 is overridden again by Find Widget
    assert_eq!(highlight_color_for_range(13, 14, &merged3), Some(find_prominent));
}

#[test]
fn test_for_each_ascii_char_matches_map_fast_and_multibyte_paths() {
    let sample = b"\x00AB\x7f\xe3\x81\x82CD\x82\xa0\xff";
    for encoding in [Encoding::Ascii, Encoding::Utf8, Encoding::ShiftJis] {
        for row_offset in [0, 3, 5, sample.len()] {
            let row_len = 6;
            let expected: Vec<(usize, AsciiChar)> = build_ascii_char_map(encoding, sample, row_offset, row_len)
                .into_iter()
                .enumerate()
                .filter_map(|(i, opt)| opt.map(|ch| (i, ch)))
                .collect();
            let mut visited = Vec::new();
            for_each_ascii_char(encoding, sample, row_offset, row_len, |idx, ch| {
                visited.push((idx, ch));
            });
            assert_eq!(visited, expected, "mismatch for {encoding:?} at offset {row_offset}");
        }
    }
}

#[test]
fn test_comment_content_width_in_range_accumulates_same_row_and_skips_empty_comments() {
    use crate::core::bookmark::model::{BookmarkColor, BookmarkItem};

    let buffer = Buffer::new(vec![0u8; 64]);
    let mut doc = Document::new(PathBuf::from("test.bin"), buffer);
    doc.metadata.bookmarks.add(BookmarkItem::new(4, 2, BookmarkColor::Yellow, "alpha"), 64);
    doc.metadata.bookmarks.add(BookmarkItem::new(8, 2, BookmarkColor::Blue, "   "), 64);
    doc.metadata.bookmarks.add(BookmarkItem::new(10, 2, BookmarkColor::Green, "beta"), 64);
    doc.metadata
        .bookmarks
        .add(BookmarkItem::new(16, 4, BookmarkColor::Red, "wide_comment_on_next_row"), 64);
    let editor = Editor::new(Arc::new(RwLock::new(doc)));

    let char_w = 8.0;
    assert_eq!(HexView::comment_content_width_in_range(&editor, &(0..0), char_w), 0.0);

    // Row 0 has "alpha" + "beta" (skipping whitespace-only comment); row 1 has "wide_comment_on_next_row".
    let w_row0 = HexView::comment_content_width_in_range(&editor, &(0..16), char_w);
    let expected_row0 = 8.0 + (8.0 + 5.0 + weighted_text_width("alpha", char_w) + 14.0) + (8.0 + 5.0 + weighted_text_width("beta", char_w) + 14.0);
    assert!((w_row0 - expected_row0).abs() < 1e-4, "w_row0={w_row0} expected={expected_row0}");

    // Whitespace-only comments alone return 0.0 cleanly.
    let mut ws_doc = Document::new(PathBuf::from("ws.bin"), Buffer::new(vec![0u8; 32]));
    ws_doc.metadata.bookmarks.add(BookmarkItem::new(4, 2, BookmarkColor::Blue, "   \n\t "), 32);
    let ws_editor = Editor::new(Arc::new(RwLock::new(ws_doc)));
    assert_eq!(HexView::comment_content_width_in_range(&ws_editor, &(0..32), char_w), 0.0);
}

#[test]
fn test_cached_comment_content_width_reuse_and_invalidation() {
    let cached = CachedCommentContentWidth {
        width: 140.0,
        scan_start: 1024,
        scan_end: 1024 + AUTO_FIT_SCAN_BYTES,
        total_size: 256 * 1024,
        bookmark_version: 3,
        layout_version: 7,
        bytes_per_row: 16,
        top_row: 100,
        visible_rows: 30,
    };

    assert!(cached.matches_row_state(3, 16, 100, 30));
    assert!(!cached.matches_row_state(4, 16, 100, 30));
    assert!(!cached.matches_row_state(3, 32, 100, 30));
    assert!(!cached.matches_row_state(3, 16, 101, 30));
    assert!(!cached.matches_row_state(3, 16, 100, 31));

    // Scrolling within the cached 64 KiB scan window hits without recomputation.
    assert!(cached.covers_viewport(1024, 2048, 256 * 1024, 3, 7, 16));
    assert!(cached.covers_viewport(4096, 1024 + AUTO_FIT_SCAN_BYTES, 256 * 1024, 3, 7, 16));

    // Scrolling past either scan boundary or mutating version/size invalidates coverage.
    assert!(!cached.covers_viewport(1008, 2048, 256 * 1024, 3, 7, 16));
    assert!(!cached.covers_viewport(1024, 1024 + AUTO_FIT_SCAN_BYTES + 16, 256 * 1024, 3, 7, 16));
    assert!(!cached.covers_viewport(1024, 2048, 256 * 1024, 4, 7, 16));
    assert!(!cached.covers_viewport(1024, 2048, 256 * 1024, 3, 8, 16));
    assert!(!cached.covers_viewport(1024, 2048, 256 * 1024, 3, 7, 32));
    assert!(!cached.covers_viewport(1024, 2048, 256 * 1024 + 1, 3, 7, 16));
}

#[test]
fn test_cached_desc_content_width_reuse_and_invalidation() {
    let cached = CachedDescContentWidth {
        width: 220.0,
        scan_start: 1024,
        scan_end: 4096,
        total_size: 256 * 1024,
        parse_result_ptr: 0x1000,
        collapsed_len: 2,
        layout_version: 7,
        bytes_per_row: 16,
        top_row: 100,
        visible_rows: 30,
    };

    assert!(cached.matches_row_state(0x1000, 2, 16, 100, 30));
    assert!(!cached.matches_row_state(0x2000, 2, 16, 100, 30));
    assert!(!cached.matches_row_state(0x1000, 3, 16, 100, 30));
    assert!(!cached.matches_row_state(0x1000, 2, 32, 100, 30));
    assert!(!cached.matches_row_state(0x1000, 2, 16, 101, 30));
    assert!(!cached.matches_row_state(0x1000, 2, 16, 100, 31));

    // Viewport inside the cached byte range hits without rescanning.
    assert!(cached.covers_viewport(1024, 2048, 256 * 1024, 0x1000, 2, 7, 16));
    assert!(cached.covers_viewport(2048, 4096, 256 * 1024, 0x1000, 2, 7, 16));

    // Scrolling past either scan boundary or mutating structure/layout inputs invalidates coverage.
    assert!(!cached.covers_viewport(1008, 2048, 256 * 1024, 0x1000, 2, 7, 16));
    assert!(!cached.covers_viewport(1024, 4112, 256 * 1024, 0x1000, 2, 7, 16));
    assert!(!cached.covers_viewport(1024, 2048, 256 * 1024, 0x2000, 2, 7, 16));
    assert!(!cached.covers_viewport(1024, 2048, 256 * 1024, 0x1000, 3, 7, 16));
    assert!(!cached.covers_viewport(1024, 2048, 256 * 1024, 0x1000, 2, 8, 16));
    assert!(!cached.covers_viewport(1024, 2048, 256 * 1024, 0x1000, 2, 7, 32));
    assert!(!cached.covers_viewport(1024, 2048, 256 * 1024 + 1, 0x1000, 2, 7, 16));
}

#[test]
fn test_byte_range_for_rows_clamps_virtual_eof_row() {
    let line_starts = LineMap::Standard {
        total_size: 64,
        bytes_per_row: 16,
    };
    assert_eq!(HexView::byte_range_for_rows(&line_starts, 64, 1, 2), (16, 64));
    // Virtual EOF row at index == line_starts.len() stays clamped at total_size instead of wrapping to 0.
    assert_eq!(HexView::byte_range_for_rows(&line_starts, 64, 4, 2), (64, 64));
}

#[test]
fn test_cached_active_leaf_field_hits_and_invalidates() {
    let field_a = ParsedField {
        id: "magic".into(),
        field_type: "u4".into(),
        offset: 0,
        size: 4,
        value: FieldValue::U32(1),
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![],
        enum_label: None,
        is_instance: false,
    };
    let field_b = ParsedField {
        id: "flags".into(),
        field_type: "u4".into(),
        offset: 4,
        size: 4,
        value: FieldValue::U32(2),
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![],
        enum_label: None,
        is_instance: false,
    };

    let pr1 = Arc::new(ParseResult::new("s1".into(), vec![field_a.clone(), field_b], 8, vec![]));
    let mut cache = CachedActiveLeafField::default();

    let first = cache.resolve(Some(&pr1), 2).expect("leaf at offset 2");
    assert_eq!(first.id, "magic");
    let ptr1 = first as *const _;

    // Reusing same ParseResult Arc and cursor offset returns the exact cached entry pointer.
    let second = cache.resolve(Some(&pr1), 2).expect("cached leaf");
    assert_eq!(second as *const _, ptr1);

    // Moving cursor resolves the new leaf field cleanly.
    assert_eq!(cache.resolve(Some(&pr1), 5).map(|f| f.id.as_str()), Some("flags"));

    // Replacing ParseResult Arc invalidates previous entry even at identical cursor offset.
    let mut field_v2 = field_a;
    field_v2.id = "header_v2".into();
    let pr2 = Arc::new(ParseResult::new("s2".into(), vec![field_v2], 4, vec![]));
    assert_eq!(cache.resolve(Some(&pr2), 2).map(|f| f.id.as_str()), Some("header_v2"));
    assert!(cache.resolve(None, 2).is_none());
}

#[test]
fn test_row_render_cache_invalidates_on_in_place_struct_collapse_toggle() {
    use super::row_cache::*;
    use super::types::HexTextSource;

    let doc = Arc::new(RwLock::new(Document::new(PathBuf::from("test.bin"), Buffer::new(vec![0u8; 48]))));
    let mut editor = Editor::new(doc);
    let header = ParsedField {
        id: "header".into(),
        field_type: "header_t".into(),
        offset: 0,
        size: 16,
        value: FieldValue::Struct,
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![
            ParsedField {
                id: "magic".into(),
                field_type: "u8".into(),
                offset: 0,
                size: 8,
                value: FieldValue::U64(1),
                color: crate::core::color::RgbaColor::default(),
                description: None,
                children: Vec::new(),
                enum_label: None,
                is_instance: false,
            },
            ParsedField {
                id: "flags".into(),
                field_type: "u8".into(),
                offset: 8,
                size: 8,
                value: FieldValue::U64(2),
                color: crate::core::color::RgbaColor::default(),
                description: None,
                children: Vec::new(),
                enum_label: None,
                is_instance: false,
            },
        ],
        enum_label: None,
        is_instance: false,
    };
    editor.set_parse_result(ParseResult::new("test_def".into(), vec![header], 16, Vec::new()));

    let mut cache = RowRenderCache::default();
    let font_fam = gpui_kit::SharedString::from("monospace");
    let validate_from_editor = |cache: &mut RowRenderCache, editor: &Editor| {
        let doc = editor.document.read().expect("doc read");
        let parse_res = if editor.structure.show_inline_structure_view {
            doc.metadata.parse_result.as_ref()
        } else {
            None
        };
        let parse_ptr = parse_res.map(|p| Arc::as_ptr(p) as usize).unwrap_or(0);
        cache.validate(RowRenderCacheKey {
            generation: doc.history().state_id(),
            layout_version: doc.layout_version(),
            pattern_layout_version: editor.pattern_state.layout_version(),
            bytes_per_row: editor.line_starts().bytes_per_row(),
            structure_layout_version: editor.structure.layout_version(),
            is_parsing_structure: editor.structure.is_parse_in_progress(),
            show_offset: true,
            show_ascii: true,
            parse_result_ptr: parse_ptr,
            font_size: px(13.0),
            font_family: &font_fam,
            radix: DisplayRadix::Hexadecimal,
            group_size: ByteGroupSize::One,
            is_big_endian: true,
            hex_case: HexCase::Lower,
            encoding: Encoding::Ascii,
            theme_bg: hsla(0.0, 0.0, 0.0, 1.0),
            theme_fg: hsla(0.0, 0.0, 1.0, 1.0),
        });
    };

    let sample_row = |offset: usize, next_offset: usize| CachedRow {
        offset,
        next_offset,
        physical_address: offset,
        shaped_addr: None,
        hex_source: HexTextSource {
            text: gpui_kit::SharedString::default(),
            groups: Vec::new(),
        },
        hex_glyphs: None,
        ascii_cells: Vec::new(),
        ascii_glyphs: None,
        structure_fields: None,
        desc: None,
    };

    validate_from_editor(&mut cache, &editor);
    cache.insert(0, sample_row(0, 0));
    assert!(cache.get_for_range(0, 0, 0).is_some());

    // Strong count of `collapsed_struct_ids` is 1 here (just like between render frames),
    // so `Arc::make_mut` mutates the HashSet in place. The cache must still invalidate.
    assert_eq!(Arc::strong_count(&editor.structure.collapsed_struct_ids), 1);
    editor.toggle_struct_collapsed("0:0:header");
    validate_from_editor(&mut cache, &editor);
    assert!(cache.get(0).is_none(), "Collapsing a struct must invalidate RowRenderCache");

    // Expanding a collapsed struct via click (`toggle_struct_collapsed`) with strong_count == 1 must also invalidate.
    cache.insert(0, sample_row(0, 16));
    assert!(cache.get_for_range(0, 0, 16).is_some());
    assert_eq!(Arc::strong_count(&editor.structure.collapsed_struct_ids), 1);
    editor.toggle_struct_collapsed("0:0:header");
    validate_from_editor(&mut cache, &editor);
    assert!(cache.get(0).is_none(), "Expanding a struct must invalidate RowRenderCache");

    // Collapse again, then auto-unfold -> must invalidate.
    editor.toggle_struct_collapsed("0:0:header");
    validate_from_editor(&mut cache, &editor);
    cache.insert(0, sample_row(0, 16));
    assert!(cache.get_for_range(0, 0, 16).is_some());
    assert!(editor.auto_unfold_if_needed(4));
    validate_from_editor(&mut cache, &editor);
    assert!(cache.get(0).is_none(), "Auto-unfolding a struct must invalidate RowRenderCache");

    // Parse lifecycle transitions (Parsing -> Finalizing -> Idle) must invalidate RowRenderCache
    // even when parse_result_ptr and doc.layout_version() have not changed.
    cache.insert(0, sample_row(0, 0));
    editor.structure.set_parsing();
    validate_from_editor(&mut cache, &editor);
    assert!(cache.get(0).is_none(), "Entering Parsing must invalidate RowRenderCache");

    cache.insert(0, sample_row(0, 16));
    editor.structure.set_finalizing();
    validate_from_editor(&mut cache, &editor);
    assert!(cache.get(0).is_none(), "Entering Finalizing must invalidate RowRenderCache");

    cache.insert(0, sample_row(0, 16));
    editor.structure.finish_parse();
    validate_from_editor(&mut cache, &editor);
    assert!(cache.get(0).is_none(), "Finishing parse must invalidate RowRenderCache");

    // Toggling inline structure view must also invalidate RowRenderCache.
    cache.insert(0, sample_row(0, 0));
    editor.toggle_inline_structure_view();
    validate_from_editor(&mut cache, &editor);
    assert!(cache.get(0).is_none(), "Toggling inline structure view must invalidate RowRenderCache");
}

#[test]
fn test_resolve_structure_row_flags_suppresses_headers_and_collapse_while_live_or_parsing() {
    use super::paint::resolve_structure_row_flags;
    use std::collections::HashSet;

    let container = ParsedField {
        id: "header".into(),
        field_type: "header_t".into(),
        offset: 0,
        size: 16,
        value: FieldValue::Struct,
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![ParsedField {
            id: "magic".into(),
            field_type: "u8".into(),
            offset: 0,
            size: 16,
            value: FieldValue::U64(1),
            color: crate::core::color::RgbaColor::default(),
            description: None,
            children: Vec::new(),
            enum_label: None,
            is_instance: false,
        }],
        enum_label: None,
        is_instance: false,
    };

    let live_res = ParseResult::empty("live".into()).append_fields_without_index(vec![container.clone()], 16);
    let final_res = ParseResult::new("final".into(), vec![container], 16, Vec::new());
    let live_containers = live_res.find_live_container_structs_starting_at(0, 16);
    let final_containers = final_res.find_container_structs_starting_at(0, 16);

    let mut collapsed = HashSet::new();
    collapsed.insert("0:0:header".to_string());

    // Live snapshot suppresses collapsed banner and header rows even when container matches 16-byte row.
    assert_eq!(
        resolve_structure_row_flags(Some(&live_res), false, &live_containers, &collapsed, 0, 16, 48),
        (false, false)
    );
    assert_eq!(
        resolve_structure_row_flags(Some(&live_res), true, &live_containers, &collapsed, 0, 0, 48),
        (false, false)
    );

    // Final snapshot while `is_parsing_structure == true` still suppresses collapse/header flags.
    assert_eq!(
        resolve_structure_row_flags(Some(&final_res), true, final_containers, &collapsed, 0, 16, 48),
        (false, false)
    );

    // Once parsing finishes with a finalized snapshot, collapsed container row and header row are enabled.
    assert_eq!(
        resolve_structure_row_flags(Some(&final_res), false, final_containers, &collapsed, 0, 16, 48),
        (false, true)
    );
    assert_eq!(
        resolve_structure_row_flags(Some(&final_res), false, final_containers, &HashSet::new(), 0, 0, 48),
        (true, false)
    );

    // Instance containers must never trigger a collapsed physical row banner.
    let mut instance_container = final_containers[0].clone();
    instance_container.is_instance = true;
    assert_eq!(
        resolve_structure_row_flags(Some(&final_res), false, &[instance_container], &collapsed, 0, 16, 48),
        (false, false)
    );
}
