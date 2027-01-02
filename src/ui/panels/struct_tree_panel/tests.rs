use super::StructTreePanel;
use super::model::{
    AUTOFIT_CHAR_WIDTH, AUTOFIT_WIDE_CHAR_WIDTH, StructColumn, StructValueStyle, StructureMode, categorize_field_value, decode_field_number_path,
    default_yaml_file_name, encode_field_number_path, estimated_text_width, parse_protobuf_radix_usize, parse_protobuf_range_inputs, resolve_field_at_path,
    value_text,
};
use crate::core::color::RgbaColor;
use crate::core::format::HexCase;
use crate::core::radix::DisplayRadix;
use crate::core::structure::types::FieldValue;
use crate::core::structure::{ParseResult, ParsedField};
use std::collections::HashSet;

#[test]
fn test_struct_column_properties() {
    assert_eq!(StructColumn::Field.key(), "field");
    assert_eq!(StructColumn::Field.name(), "Field");
    assert_eq!(StructColumn::Address.key(), "address");
    assert_eq!(StructColumn::Address.name(), "Address");
    assert_eq!(StructColumn::Type.key(), "type");
    assert_eq!(StructColumn::Type.name(), "Type");
    assert_eq!(StructColumn::Size.key(), "size");
    assert_eq!(StructColumn::Size.name(), "Size");
    assert_eq!(StructColumn::Value.key(), "value");
    assert_eq!(StructColumn::Value.name(), "Value");
}

#[test]
fn test_estimated_text_width() {
    let ascii_width = estimated_text_width("abc");
    assert!((ascii_width - (3.0 * AUTOFIT_CHAR_WIDTH)).abs() < 0.001);

    let wide_width = estimated_text_width("あ");
    assert!((wide_width - AUTOFIT_WIDE_CHAR_WIDTH).abs() < 0.001);
}

#[test]
fn test_value_text_formatting() {
    let field_int = ParsedField {
        id: "magic".to_string(),
        field_type: "u4".to_string(),
        offset: 0,
        size: 4,
        value: FieldValue::U32(255),
        color: RgbaColor::default(),
        description: None,
        enum_label: None,
        is_instance: false,
        children: Vec::new(),
    };

    assert_eq!(value_text(&field_int, DisplayRadix::Decimal, HexCase::Lower), "255");
    assert_eq!(value_text(&field_int, DisplayRadix::Hexadecimal, HexCase::Lower), "0xff");
    assert_eq!(value_text(&field_int, DisplayRadix::Hexadecimal, HexCase::Upper), "0xFF");
    assert_eq!(value_text(&field_int, DisplayRadix::Octal, HexCase::Lower), "0o377");
    assert_eq!(value_text(&field_int, DisplayRadix::Binary, HexCase::Lower), "0b11111111");

    let field_with_enum = ParsedField {
        id: "kind".to_string(),
        field_type: "u1".to_string(),
        offset: 4,
        size: 1,
        value: FieldValue::U8(1),
        color: RgbaColor::default(),
        description: None,
        enum_label: Some("HEADER".to_string()),
        is_instance: false,
        children: Vec::new(),
    };

    assert_eq!(value_text(&field_with_enum, DisplayRadix::Decimal, HexCase::Lower), "1 (HEADER)");

    let field_struct = ParsedField {
        id: "header".to_string(),
        field_type: String::new(),
        offset: 0,
        size: 5,
        value: FieldValue::Struct,
        color: RgbaColor::default(),
        description: None,
        enum_label: None,
        is_instance: false,
        children: vec![field_int, field_with_enum],
    };

    assert_eq!(value_text(&field_struct, DisplayRadix::Decimal, HexCase::Lower), "2 children");
}

#[test]
fn test_categorize_field_value() {
    let field_int = ParsedField {
        id: "magic".to_string(),
        field_type: "u4".to_string(),
        offset: 0,
        size: 4,
        value: FieldValue::U32(255),
        color: RgbaColor::default(),
        description: None,
        enum_label: None,
        is_instance: false,
        children: Vec::new(),
    };
    assert_eq!(
        categorize_field_value(&field_int, DisplayRadix::Hexadecimal, HexCase::Lower),
        StructValueStyle::Number("0xff".to_string())
    );
    assert_eq!(
        categorize_field_value(&field_int, DisplayRadix::Hexadecimal, HexCase::Upper),
        StructValueStyle::Number("0xFF".to_string())
    );

    let field_str = ParsedField {
        id: "tag".to_string(),
        field_type: "str".to_string(),
        offset: 0,
        size: 4,
        value: FieldValue::String("PNG".to_string()),
        color: RgbaColor::default(),
        description: None,
        enum_label: None,
        is_instance: false,
        children: Vec::new(),
    };
    assert_eq!(
        categorize_field_value(&field_str, DisplayRadix::Decimal, HexCase::Lower),
        StructValueStyle::String("\"PNG\"".to_string())
    );

    let field_bytes = ParsedField {
        id: "buf".to_string(),
        field_type: "bytes".to_string(),
        offset: 0,
        size: 4,
        value: FieldValue::Bytes(vec![0; 4]),
        color: RgbaColor::default(),
        description: None,
        enum_label: None,
        is_instance: false,
        children: Vec::new(),
    };
    assert_eq!(
        categorize_field_value(&field_bytes, DisplayRadix::Decimal, HexCase::Lower),
        StructValueStyle::Bytes("[4 bytes]".to_string())
    );

    let field_enum = ParsedField {
        id: "kind".to_string(),
        field_type: "u1".to_string(),
        offset: 4,
        size: 1,
        value: FieldValue::U8(1),
        color: RgbaColor::default(),
        description: None,
        enum_label: Some("HEADER".to_string()),
        is_instance: false,
        children: Vec::new(),
    };
    assert_eq!(
        categorize_field_value(&field_enum, DisplayRadix::Decimal, HexCase::Lower),
        StructValueStyle::Enum {
            value: "1".to_string(),
            label: "HEADER".to_string(),
        }
    );

    let field_struct = ParsedField {
        id: "root".to_string(),
        field_type: String::new(),
        offset: 0,
        size: 5,
        value: FieldValue::Struct,
        color: RgbaColor::default(),
        description: None,
        enum_label: None,
        is_instance: false,
        children: vec![field_int, field_enum],
    };
    assert_eq!(
        categorize_field_value(&field_struct, DisplayRadix::Decimal, HexCase::Lower),
        StructValueStyle::StructSummary(2)
    );
}

#[test]
fn test_default_yaml_file_name() {
    assert_eq!(default_yaml_file_name("png"), "png.yaml");
    assert_eq!(default_yaml_file_name("zip.yaml"), "zip.yaml");
    assert_eq!(default_yaml_file_name("bad/name"), "bad_name.yaml");
    assert_eq!(default_yaml_file_name(""), "structure.yaml");
}

#[test]
fn test_resolve_field_at_path() {
    let field_a = ParsedField {
        id: "a".to_string(),
        field_type: "u1".to_string(),
        offset: 0,
        size: 1,
        value: FieldValue::U8(10),
        color: RgbaColor::default(),
        description: None,
        enum_label: None,
        is_instance: false,
        children: Vec::new(),
    };
    let field_b = ParsedField {
        id: "b".to_string(),
        field_type: "u1".to_string(),
        offset: 1,
        size: 1,
        value: FieldValue::U8(20),
        color: RgbaColor::default(),
        description: None,
        enum_label: None,
        is_instance: false,
        children: Vec::new(),
    };
    let field_parent = ParsedField {
        id: "parent".to_string(),
        field_type: String::new(),
        offset: 0,
        size: 2,
        value: FieldValue::Struct,
        color: RgbaColor::default(),
        description: None,
        enum_label: None,
        is_instance: false,
        children: vec![field_a, field_b],
    };

    let result = std::sync::Arc::new(ParseResult::new("test".to_string(), vec![field_parent], 2, Vec::new()));

    let opt_res = Some(result);
    assert_eq!(resolve_field_at_path(&opt_res, &[0]).map(|f| f.id.as_str()), Some("parent"));
    assert_eq!(resolve_field_at_path(&opt_res, &[0, 0]).map(|f| f.id.as_str()), Some("a"));
    assert_eq!(resolve_field_at_path(&opt_res, &[0, 1]).map(|f| f.id.as_str()), Some("b"));
    assert!(resolve_field_at_path(&opt_res, &[0, 2]).is_none());
    assert!(resolve_field_at_path(&opt_res, &[1]).is_none());
    assert!(resolve_field_at_path(&opt_res, &[]).is_none());
}

#[test]
fn test_flatten_fields_hierarchy() {
    let field_child = ParsedField {
        id: "child".to_string(),
        field_type: "u1".to_string(),
        offset: 0,
        size: 1,
        value: FieldValue::U8(1),
        color: RgbaColor::default(),
        description: None,
        enum_label: None,
        is_instance: false,
        children: Vec::new(),
    };
    let field_parent = ParsedField {
        id: "root".to_string(),
        field_type: String::new(),
        offset: 0,
        size: 1,
        value: FieldValue::Struct,
        color: RgbaColor::default(),
        description: None,
        enum_label: None,
        is_instance: false,
        children: vec![field_child],
    };

    // When collapsed (not in expanded_paths)
    let expanded = HashSet::new();
    let mut flattened = Vec::new();
    StructTreePanel::flatten_fields(std::iter::once(&field_parent), 0, &[], &expanded, &mut flattened, 0);
    assert_eq!(flattened.len(), 1);
    assert!(flattened[0].has_children);
    assert!(flattened[0].is_collapsed);
    assert_eq!(flattened[0].depth, 0);

    // When expanded
    let mut expanded = HashSet::new();
    expanded.insert(vec![0]);
    let mut flattened = Vec::new();
    StructTreePanel::flatten_fields(std::iter::once(&field_parent), 0, &[], &expanded, &mut flattened, 0);
    assert_eq!(flattened.len(), 2);
    assert_eq!(flattened[0].path, vec![0]);
    assert!(!flattened[0].is_collapsed);
    assert_eq!(flattened[1].path, vec![0, 0]);
    assert_eq!(flattened[1].depth, 1);
    assert!(!flattened[1].has_children);
}

#[test]
fn test_go_to_offset_action_target_format() {
    let field_offset = 0x12ABusize;
    let offset_hex = format!("0x{:08X}", field_offset);
    assert_eq!(offset_hex, "0x000012AB");

    let action = crate::actions::NavigateToOffset {
        target: offset_hex,
        target_file: None,
    };
    assert_eq!(action.target, "0x000012AB");
    assert!(action.target_file.is_none());
}

#[test]
fn test_struct_tree_panel_event_focus_editor() {
    let event = super::StructTreePanelEvent::FocusEditor;
    assert_eq!(event, super::StructTreePanelEvent::FocusEditor);

    let parent_ctx = gpui_kit::KeyContext::try_from("StructTreePanel").unwrap();
    let child_ctx = gpui_kit::KeyContext::try_from("DataTable").unwrap();
    let contexts = vec![parent_ctx, child_ctx];

    let pred_desc = gpui_kit::KeyBindingContextPredicate::parse("StructTreePanel > DataTable").unwrap();
    assert!(pred_desc.eval(&contexts));
    assert_eq!(pred_desc.depth_of(&contexts), Some(2));
}

#[test]
fn test_parse_protobuf_radix_usize() {
    assert_eq!(parse_protobuf_radix_usize("0"), Ok(0));
    assert_eq!(parse_protobuf_radix_usize(" 42 "), Ok(42));
    assert_eq!(parse_protobuf_radix_usize("+1_000"), Ok(1000));
    assert_eq!(parse_protobuf_radix_usize("0x1a_ff"), Ok(0x1aff));
    assert_eq!(parse_protobuf_radix_usize("0XFF"), Ok(0xff));
    assert_eq!(parse_protobuf_radix_usize("$DEAD_BEEF"), Ok(0xdead_beef));
    assert_eq!(parse_protobuf_radix_usize("0b1010_0101"), Ok(0b1010_0101));
    assert_eq!(parse_protobuf_radix_usize("0o755"), Ok(0o755));
    assert_eq!(parse_protobuf_radix_usize("0d256"), Ok(256));
    assert_eq!(parse_protobuf_radix_usize("#128"), Ok(128));

    assert!(parse_protobuf_radix_usize("").is_err());
    assert!(parse_protobuf_radix_usize("   ").is_err());
    assert!(parse_protobuf_radix_usize("-1").is_err());
    assert!(parse_protobuf_radix_usize("0x").is_err());
    assert!(parse_protobuf_radix_usize("$").is_err());
    assert!(parse_protobuf_radix_usize("0b").is_err());
    assert!(parse_protobuf_radix_usize("0o").is_err());
    assert!(parse_protobuf_radix_usize("0d").is_err());
    assert!(parse_protobuf_radix_usize("0xZZ").is_err());
    assert!(parse_protobuf_radix_usize("12abc").is_err());
}

#[test]
fn test_parse_protobuf_range_inputs() {
    // Empty inputs default to start=0, length=None.
    assert_eq!(parse_protobuf_range_inputs("", "", 64, Some), Ok((0, None)));
    assert_eq!(parse_protobuf_range_inputs("  ", "\t", 0, Some), Ok((0, None)));

    // Hex offset + decimal/hex length.
    assert_eq!(parse_protobuf_range_inputs("0x10", "32", 64, Some), Ok((16, Some(32))));
    assert_eq!(parse_protobuf_range_inputs("$08", "0x10", 64, Some), Ok((8, Some(16))));

    // AddressMap translation (e.g., 0x0800_0000 base address -> buffer offset).
    let map_addr = |addr: usize| addr.checked_sub(0x0800_0000).filter(|off| *off < 128);
    assert_eq!(parse_protobuf_range_inputs("0x08000010", "16", 128, map_addr), Ok((16, Some(16))));
    assert!(parse_protobuf_range_inputs("0x10", "", 128, map_addr).is_err());

    // Bounds & malformed errors.
    assert!(parse_protobuf_range_inputs("0x40", "", 64, Some).is_err());
    assert!(parse_protobuf_range_inputs("0x01", "", 0, Some).is_err());
    assert!(parse_protobuf_range_inputs("invalid", "", 64, Some).is_err());
    assert!(parse_protobuf_range_inputs("0", "invalid", 64, Some).is_err());
}

#[test]
fn test_encode_decode_field_number_path() {
    let single = [4];
    let encoded_single = encode_field_number_path(&single);
    assert_eq!(encoded_single, "4");
    assert_eq!(decode_field_number_path(&encoded_single), Some(vec![4]));

    let nested = [1, 12, 300];
    let encoded_nested = encode_field_number_path(&nested);
    assert_eq!(encoded_nested, "1.12.300");
    assert_eq!(decode_field_number_path(&encoded_nested), Some(vec![1, 12, 300]));

    assert_eq!(encode_field_number_path(&[]), "");
    assert_eq!(decode_field_number_path(""), None);
    assert_eq!(decode_field_number_path("1..2"), None);
    assert_eq!(decode_field_number_path("1.abc"), None);
}

#[test]
fn test_structure_mode_variants() {
    assert_eq!(StructureMode::ALL, [StructureMode::Kaitai, StructureMode::Protobuf]);
    assert_eq!(StructureMode::Kaitai.label(), "Kaitai");
    assert_eq!(StructureMode::Protobuf.label(), "Protobuf");
    assert!(!StructureMode::Kaitai.description().is_empty());
    assert!(!StructureMode::Protobuf.description().is_empty());
}

#[test]
fn test_format_parse_error_banner_maps_addresses_via_address_map() {
    use super::format_parse_error_banner;
    use crate::core::address_map::{AddressMap, MemorySegment};
    use crate::core::radix::HexCase;
    use crate::core::structure::{ParseError, ParseErrorKind};

    let map = AddressMap::from_segments(vec![MemorySegment {
        buffer_offset: 0,
        address: 0x0800_0000,
        length: 64,
    }]);

    assert_eq!(format_parse_error_banner(&[], &map, HexCase::Upper), None);

    let single = [ParseError::new(ParseErrorKind::EndOfStream, 0x10)];
    let (summary, details) = format_parse_error_banner(&single, &map, HexCase::Upper).expect("single error banner");
    assert!(!summary.is_empty());
    assert!(details.contains("@0x8000010:"), "expected mapped address in details, got: {details}");

    let multiple = [
        ParseError::new(ParseErrorKind::EndOfStream, 0x10),
        ParseError::new(ParseErrorKind::ContentsMismatch, 0x20),
    ];
    let (summary_multi, details_multi) = format_parse_error_banner(&multiple, &map, HexCase::Lower).expect("multiple error banner");
    assert!(summary_multi.contains("1"), "expected remaining error count in summary: {summary_multi}");
    assert!(
        details_multi.contains("@0x8000010:"),
        "expected first mapped address in details: {details_multi}"
    );
    assert!(
        details_multi.contains("@0x8000020:"),
        "expected second mapped address in details: {details_multi}"
    );
}

#[test]
fn test_switch_to_editor_without_proto_config_clears_proto_fields() {
    use super::model::{ProtoDraftFields, handle_editor_without_proto_config};
    use crate::core::structure::protobuf::wire::ProtobufDecodeType;
    use std::path::PathBuf;

    let mut had_cfg = true;
    let mut fields = ProtoDraftFields {
        schema: None,
        schema_path: Some(PathBuf::from("a.proto")),
        root_message: Some("pkg.Msg".to_string()),
        type_overrides: [(vec![1], ProtobufDecodeType::Int32)].into_iter().collect(),
        input_error: Some("bad input".to_string()),
        pending_auto_expand_field_path: Some(vec![1]),
        pending_offset_text: Some("0x10".to_string()),
        pending_length_text: Some("32".to_string()),
    };

    handle_editor_without_proto_config(&mut had_cfg, &mut fields);
    assert!(!had_cfg);
    assert!(fields.schema_path.is_none());
    assert!(fields.root_message.is_none());
    assert!(fields.type_overrides.is_empty());
    assert!(fields.input_error.is_none());
    assert!(fields.pending_auto_expand_field_path.is_none());
    assert_eq!(fields.pending_offset_text.as_deref(), Some(""));
    assert_eq!(fields.pending_length_text.as_deref(), Some(""));
}

#[test]
fn test_parse_sync_key_tracks_initial_parse_progress_finalizing_and_selection() {
    use super::model::ParseSyncKey;

    let idle = ParseSyncKey::from_state(None, 1, false, false, 0, None);
    let parsing_no_res = ParseSyncKey::from_state(None, 1, true, false, 0, None);
    assert_ne!(idle, parsing_no_res);

    let progress = ParseSyncKey::from_state(None, 1, true, false, 128, None);
    assert_ne!(parsing_no_res, progress);

    let finalizing = ParseSyncKey::from_state(None, 1, true, true, 128, None);
    assert_ne!(progress, finalizing);

    let sel_changed = ParseSyncKey::from_state(None, 1, false, false, 0, Some(16));
    assert_ne!(idle, sel_changed);
}

#[test]
fn test_default_proto_offset_input_works_on_nonzero_base_sparse_file() {
    use super::model::{DEFAULT_PROTO_OFFSET_INPUT, parse_protobuf_range_inputs};

    let res = parse_protobuf_range_inputs(DEFAULT_PROTO_OFFSET_INPUT, "", 64, |addr| {
        (0x0800_0000..0x0800_0040).contains(&addr).then(|| addr - 0x0800_0000)
    });
    assert_eq!(res, Ok((0, None)));
}

#[test]
fn test_parse_notice_key_is_independent_of_hex_case_formatting() {
    use super::model::build_parse_notice_key;

    let upper = build_parse_notice_key(None, StructureMode::Protobuf, 3, "@0xABCD: err", 1);
    let lower = build_parse_notice_key(None, StructureMode::Protobuf, 3, "@0xabcd: err", 1);
    assert_eq!(upper, lower);
}

#[test]
fn test_default_yaml_export_file_name_sanitizes_definition_id() {
    use super::model::default_yaml_export_file_name;

    let name = default_yaml_export_file_name(Some("fw.bin"), "../../evil:id");
    assert!(!name.contains('/'), "filename must not contain '/': {name}");
    assert!(!name.contains(':'), "filename must not contain ':': {name}");
    assert!(name.ends_with(".yaml"));
}
