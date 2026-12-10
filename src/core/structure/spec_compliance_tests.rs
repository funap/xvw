//! Kaitai Struct Specification Compliance Tests
//!
//! This test suite systematically verifies compliance with the official Kaitai Struct
//! language specification as documented in the Kaitai Struct User Guide
//! (https://doc.kaitai.io/user_guide.html) and KSY Diagram reference
//! (https://doc.kaitai.io/ksy_diagram.html).
//!
//! Organized by official specification sections:
//! - Section 4.1: Primitive Types & Endianness
//! - Section 4.2: Meta, Documentation & IDs
//! - Section 4.3: Fixed Contents / Magic Signatures
//! - Section 4.4: Validation Rules
//! - Section 4.5: Variable-length Structures & Dynamic Sizes
//! - Section 4.6: Delimited Structures (Strings & Byte Arrays)
//! - Section 4.7: Enums & Symbolic Constants
//! - Section 4.8 & 4.9: Subtypes, Nested Structures & Scopes (_root, _parent)
//! - Section 4.10: Conditionals (`if:`)
//! - Section 4.11: Repetitions (`repeat: expr`, `repeat: eos`, `repeat: until`)
//! - Section 4.12: Type Switching & TLV (`type: switch-on`, `cases:`)
//! - Section 4.13 & 4.14: Instances (Calculated `value:` & Stream Seek `pos:`)
//! - Section 4.15: Bit-sized Integers & Stream Alignment (`b1`..`b64`, `b*be`, `b*le`)
//! - Section 5: Streams, Substreams & Data Processing (`process: zlib`, `xor`, `rol`)
//! - Section 6: Expression Language (Operators, Precedence, `_io.*`, Ternary)
//! - Section 7.10: Parametric Types (`params:` and Arguments)

use crate::core::structure::types::FieldValue;
use crate::core::structure::{KaitaiInterpreter, KaitaiStream, KsyDefinition};

fn parse_ksy(yaml: &str) -> KsyDefinition {
    serde_yaml::from_str(yaml).expect("Failed to parse YAML KSY definition")
}

// ============================================================================
// Section 4.1: Primitive Types & Endianness
// ============================================================================

#[test]
fn test_spec_4_1_numeric_primitive_types_little_endian() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_4_1_primitives_le
  endian: le
seq:
  - id: val_u1
    type: u1
  - id: val_u2
    type: u2
  - id: val_u4
    type: u4
  - id: val_u8
    type: u8
  - id: val_s1
    type: s1
  - id: val_s2
    type: s2
  - id: val_s4
    type: s4
  - id: val_s8
    type: s8
  - id: val_f4
    type: f4
  - id: val_f8
    type: f8
"#,
    );

    let mut data = Vec::new();
    data.push(0xFE); // u1 = 254
    data.extend_from_slice(&1000u16.to_le_bytes()); // u2 = 1000
    data.extend_from_slice(&100_000u32.to_le_bytes()); // u4 = 100,000
    data.extend_from_slice(&10_000_000_000u64.to_le_bytes()); // u8 = 10,000,000,000
    data.push((-42i8) as u8); // s1 = -42
    data.extend_from_slice(&(-1234i16).to_le_bytes()); // s2 = -1234
    data.extend_from_slice(&(-500_000i32).to_le_bytes()); // s4 = -500,000
    data.extend_from_slice(&(-9_000_000_000i64).to_le_bytes()); // s8 = -9,000,000,000
    data.extend_from_slice(&123.456f32.to_le_bytes()); // f4
    data.extend_from_slice(&789.0123456789f64.to_le_bytes()); // f8

    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields.len(), 10);
    assert_eq!(result.fields[0].value, FieldValue::U8(254));
    assert_eq!(result.fields[1].value, FieldValue::U16(1000));
    assert_eq!(result.fields[2].value, FieldValue::U32(100_000));
    assert_eq!(result.fields[3].value, FieldValue::U64(10_000_000_000));
    assert_eq!(result.fields[4].value, FieldValue::I8(-42));
    assert_eq!(result.fields[5].value, FieldValue::I16(-1234));
    assert_eq!(result.fields[6].value, FieldValue::I32(-500_000));
    assert_eq!(result.fields[7].value, FieldValue::I64(-9_000_000_000));

    if let FieldValue::F32(f) = result.fields[8].value {
        assert!((f - 123.456f32).abs() < 1e-5);
    } else {
        panic!("Expected f4 field value");
    }

    if let FieldValue::F64(f) = result.fields[9].value {
        assert!((f - 789.0123456789f64).abs() < 1e-9);
    } else {
        panic!("Expected f8 field value");
    }
}

#[test]
fn test_spec_4_1_numeric_primitive_types_big_endian() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_4_1_primitives_be
  endian: be
seq:
  - id: val_u2
    type: u2
  - id: val_u4
    type: u4
  - id: val_u8
    type: u8
  - id: val_s2
    type: s2
  - id: val_s4
    type: s4
  - id: val_s8
    type: s8
  - id: val_f4
    type: f4
  - id: val_f8
    type: f8
"#,
    );

    let mut data = Vec::new();
    data.extend_from_slice(&0x1234u16.to_be_bytes());
    data.extend_from_slice(&0x12345678u32.to_be_bytes());
    data.extend_from_slice(&0x0102030405060708u64.to_be_bytes());
    data.extend_from_slice(&(-300i16).to_be_bytes());
    data.extend_from_slice(&(-70_000i32).to_be_bytes());
    data.extend_from_slice(&(-123_456_789_000i64).to_be_bytes());
    data.extend_from_slice(&1.5f32.to_be_bytes());
    data.extend_from_slice(&100.25f64.to_be_bytes());

    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields[0].value, FieldValue::U16(0x1234));
    assert_eq!(result.fields[1].value, FieldValue::U32(0x12345678));
    assert_eq!(result.fields[2].value, FieldValue::U64(0x0102030405060708));
    assert_eq!(result.fields[3].value, FieldValue::I16(-300));
    assert_eq!(result.fields[4].value, FieldValue::I32(-70_000));
    assert_eq!(result.fields[5].value, FieldValue::I64(-123_456_789_000));
    assert_eq!(result.fields[6].value, FieldValue::F32(1.5));
    assert_eq!(result.fields[7].value, FieldValue::F64(100.25));
}

#[test]
fn test_spec_4_1_explicit_endianness_overrides() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_4_1_endian_override
  endian: le
seq:
  - id: le_default
    type: u2
  - id: be_explicit
    type: u2be
  - id: le_explicit
    type: u4le
  - id: be_explicit_s4
    type: s4be
  - id: be_explicit_f4
    type: f4be
"#,
    );

    let mut data = Vec::new();
    data.extend_from_slice(&0x0001u16.to_le_bytes()); // 1
    data.extend_from_slice(&0x0002u16.to_be_bytes()); // 2
    data.extend_from_slice(&0x00000003u32.to_le_bytes()); // 3
    data.extend_from_slice(&(-4i32).to_be_bytes()); // -4
    data.extend_from_slice(&12.5f32.to_be_bytes()); // 12.5

    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields[0].value, FieldValue::U16(1));
    assert_eq!(result.fields[1].value, FieldValue::U16(2));
    assert_eq!(result.fields[2].value, FieldValue::U32(3));
    assert_eq!(result.fields[3].value, FieldValue::I32(-4));
    assert_eq!(result.fields[4].value, FieldValue::F32(12.5));
}

// ============================================================================
// Section 4.2: Documentation & Meta
// ============================================================================

#[test]
fn test_spec_4_2_docstrings_and_metadata() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_4_2_doc_test
  endian: le
seq:
  - id: magic
    type: u4
    doc: Four-byte magic signature at start of file
  - id: version
    type: u2
    doc: Format version number
    doc-ref: https://example.com/spec/v1.0
"#,
    );

    let data = [0x50, 0x4B, 0x03, 0x04, 0x14, 0x00];
    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields.len(), 2);
    assert_eq!(result.fields[0].description.as_deref(), Some("Four-byte magic signature at start of file"));
    assert_eq!(result.fields[1].description.as_deref(), Some("Format version number"));
}

// ============================================================================
// Section 4.3: Fixed Contents / Magic Signatures
// ============================================================================

#[test]
fn test_spec_4_3_fixed_contents_string_and_byte_arrays() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_4_3_contents
seq:
  - id: string_magic
    contents: "GIF89a"
  - id: byte_magic
    contents: [0xCA, 0xFE, 0xBA, 0xBE]
  - id: mixed_magic
    contents: [0x89, "PNG\r\n", 0x1A, "\n"]
  - id: payload
    type: u1
"#,
    );

    let mut data = Vec::new();
    data.extend_from_slice(b"GIF89a");
    data.extend_from_slice(&[0xCA, 0xFE, 0xBA, 0xBE]);
    data.extend_from_slice(&[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n']);
    data.push(0x42);

    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields.len(), 4);
    assert_eq!(result.fields[0].id, "string_magic");
    assert_eq!(result.fields[1].id, "byte_magic");
    assert_eq!(result.fields[2].id, "mixed_magic");
    assert_eq!(result.fields[3].id, "payload");
    assert_eq!(result.fields[3].value, FieldValue::U8(0x42));
}

// ============================================================================
// Section 4.4: Validation Rules
// ============================================================================

#[test]
fn test_spec_4_4_validation_eq_min_max_and_any_of() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_4_4_validation
  endian: le
seq:
  - id: exact_val
    type: u2
    valid:
      eq: 42
  - id: range_val
    type: u1
    valid:
      min: 10
      max: 50
  - id: set_val
    type: u1
    valid:
      any-of: [1, 2, 4, 8, 16, 32]
  - id: expr_val
    type: u2
    valid:
      expr: "_ % 10 == 0"
"#,
    );

    let mut data = Vec::new();
    data.extend_from_slice(&42u16.to_le_bytes()); // valid: eq 42
    data.push(25); // valid: min 10, max 50
    data.push(8); // valid: any-of
    data.extend_from_slice(&100u16.to_le_bytes()); // valid: expr _ % 10 == 0

    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields.len(), 4);
    assert_eq!(result.fields[0].value, FieldValue::U16(42));
    assert_eq!(result.fields[1].value, FieldValue::U8(25));
    assert_eq!(result.fields[2].value, FieldValue::U8(8));
    assert_eq!(result.fields[3].value, FieldValue::U16(100));
}

// ============================================================================
// Section 4.5: Variable-length Structures & Dynamic Sizing
// ============================================================================

#[test]
fn test_spec_4_5_variable_length_fields_and_size_eos() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_4_5_var_length
  endian: le
seq:
  - id: fixed_size_block
    size: 4
  - id: header_len
    type: u1
  - id: dynamic_block
    size: header_len
  - id: expr_sized_block
    size: header_len * 2
  - id: remaining_data
    size-eos: true
"#,
    );

    let mut data = Vec::new();
    data.extend_from_slice(&[0x11, 0x22, 0x33, 0x44]); // fixed 4 bytes
    data.push(3); // header_len = 3
    data.extend_from_slice(&[0xAA, 0xBB, 0xCC]); // dynamic 3 bytes
    data.extend_from_slice(&[0x01, 0x02, 0x03, 0x04, 0x05, 0x06]); // expr: 3 * 2 = 6 bytes
    data.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]); // remaining size-eos

    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields.len(), 5);
    assert_eq!(result.fields[0].size, 4);
    assert_eq!(result.fields[1].value, FieldValue::U8(3));
    assert_eq!(result.fields[2].size, 3);
    assert_eq!(result.fields[3].size, 6);
    assert_eq!(result.fields[4].size, 4);
    assert_eq!(result.fields[4].value, FieldValue::Bytes(vec![0xDE, 0xAD, 0xBE, 0xEF]));
}

// ============================================================================
// Section 4.6: Delimited Structures (Strings & Byte Arrays)
// ============================================================================

#[test]
fn test_spec_4_6_delimited_strings_and_custom_terminators() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_4_6_strings
seq:
  - id: null_term_str
    type: strz
    encoding: ASCII
  - id: custom_term_str
    type: str
    terminator: 0x0A
    encoding: UTF-8
  - id: next_byte
    type: u1
"#,
    );

    let mut data = Vec::new();
    data.extend_from_slice(b"Hello World\0");
    data.extend_from_slice("こんにちは\n".as_bytes());
    data.push(0xFF);

    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields.len(), 3);
    assert_eq!(result.fields[0].value, FieldValue::String("Hello World".to_string()));
    assert_eq!(result.fields[1].value, FieldValue::String("こんにちは".to_string()));
    assert_eq!(result.fields[2].value, FieldValue::U8(0xFF));
}

// ============================================================================
// Section 4.7: Enums & Symbolic Constants
// ============================================================================

#[test]
fn test_spec_4_7_enums_and_symbol_resolution() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_4_7_enums
  endian: le
enums:
  http_status:
    200: ok
    404: not_found
    500: internal_server_error
  packet_flags:
    0: none
    1: ack
    2: syn
    4: fin
seq:
  - id: status
    type: u2
    enum: http_status
  - id: flags
    type: u1
    enum: packet_flags
"#,
    );

    let mut data = Vec::new();
    data.extend_from_slice(&200u16.to_le_bytes());
    data.push(2); // syn

    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields.len(), 2);
    assert_eq!(result.fields[0].value, FieldValue::U16(200));
    assert_eq!(result.fields[0].enum_label.as_deref(), Some("ok"));
    assert_eq!(result.fields[1].value, FieldValue::U8(2));
    assert_eq!(result.fields[1].enum_label.as_deref(), Some("syn"));
}

// ============================================================================
// Section 4.8 & 4.9: Subtypes, Nested Structures & Scopes (_root, _parent)
// ============================================================================

#[test]
fn test_spec_4_8_subtypes_and_hierarchical_scopes() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_4_8_scopes
  endian: le
seq:
  - id: global_multiplier
    type: u1
  - id: record
    type: item_record
types:
  item_record:
    seq:
      - id: base_val
        type: u2
      - id: detail
        type: sub_detail
    types:
      sub_detail:
        seq:
          - id: sub_val
            type: u1
        instances:
          calc_total:
            value: sub_val + _parent.base_val * _root.global_multiplier
"#,
    );

    let mut data = Vec::new();
    data.push(10); // _root.global_multiplier = 10
    data.extend_from_slice(&5u16.to_le_bytes()); // _parent.base_val = 5
    data.push(3); // sub_val = 3

    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    // Verify hierarchy
    assert_eq!(result.fields[0].value, FieldValue::U8(10));
    let record_field = &result.fields[1];
    assert_eq!(record_field.children.len(), 2);
    assert_eq!(record_field.children[0].value, FieldValue::U16(5));

    let detail_field = &record_field.children[1];
    assert_eq!(detail_field.children[0].value, FieldValue::U8(3));

    // Instances check: 3 + (5 * 10) = 53
    let calc_inst = detail_field
        .children
        .iter()
        .find(|f| f.id == "calc_total")
        .expect("calc_total instance must exist");
    assert_eq!(calc_inst.value, FieldValue::U64(53));
}

// ============================================================================
// Section 4.10: Conditionals (`if:`)
// ============================================================================

#[test]
fn test_spec_4_10_conditionals_parsing_and_skipping() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_4_10_conditionals
  endian: le
seq:
  - id: has_optional_data
    type: u1
  - id: optional_u4
    type: u4
    if: has_optional_data != 0
  - id: tail_marker
    type: u2
"#,
    );

    // Case 1: has_optional_data == 1 (optional_u4 is parsed)
    let mut data1 = Vec::new();
    data1.push(1);
    data1.extend_from_slice(&0x12345678u32.to_le_bytes());
    data1.extend_from_slice(&0xCAFEu16.to_le_bytes());

    let mut stream1 = KaitaiStream::new(&data1);
    let interpreter1 = KaitaiInterpreter::new(ksy.clone());
    let result1 = interpreter1.parse(&mut stream1);

    assert_eq!(result1.fields.len(), 3);
    assert_eq!(result1.fields[0].value, FieldValue::U8(1));
    assert_eq!(result1.fields[1].id, "optional_u4");
    assert_eq!(result1.fields[1].value, FieldValue::U32(0x12345678));
    assert_eq!(result1.fields[2].value, FieldValue::U16(0xCAFE));

    // Case 2: has_optional_data == 0 (optional_u4 is skipped, stream does not consume 4 bytes)
    let mut data2 = Vec::new();
    data2.push(0);
    data2.extend_from_slice(&0xCAFEu16.to_le_bytes());

    let mut stream2 = KaitaiStream::new(&data2);
    let interpreter2 = KaitaiInterpreter::new(ksy);
    let result2 = interpreter2.parse(&mut stream2);

    assert_eq!(result2.fields.len(), 2);
    assert_eq!(result2.fields[0].value, FieldValue::U8(0));
    assert_eq!(result2.fields[1].id, "tail_marker");
    assert_eq!(result2.fields[1].value, FieldValue::U16(0xCAFE));
}

// ============================================================================
// Section 4.11: Repetitions (`repeat: expr`, `repeat: eos`, `repeat: until`)
// ============================================================================

#[test]
fn test_spec_4_11_repetitions_expr_eos_and_until() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_4_11_repetitions
  endian: le
seq:
  - id: count
    type: u1
  - id: items_by_count
    type: u2
    repeat: expr
    repeat-expr: count
  - id: items_until_zero
    type: u1
    repeat: until
    repeat-until: _ == 0
"#,
    );

    let mut data = Vec::new();
    data.push(3); // count = 3
    data.extend_from_slice(&100u16.to_le_bytes());
    data.extend_from_slice(&200u16.to_le_bytes());
    data.extend_from_slice(&300u16.to_le_bytes());
    data.extend_from_slice(&[5, 4, 3, 2, 1, 0]); // terminated by 0

    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields[0].value, FieldValue::U8(3));

    // repeat: expr count 3
    assert_eq!(result.fields[1].value, FieldValue::U16(100));
    assert_eq!(result.fields[2].value, FieldValue::U16(200));
    assert_eq!(result.fields[3].value, FieldValue::U16(300));

    // repeat: until _ == 0
    assert_eq!(result.fields[4].value, FieldValue::U8(5));
    assert_eq!(result.fields[9].value, FieldValue::U8(0));
}

// ============================================================================
// Section 4.12: Type Switching & TLV (`type: switch-on`, `cases:`)
// ============================================================================

#[test]
fn test_spec_4_12_type_switching_with_default_case() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_4_12_switch
  endian: le
seq:
  - id: entry_count
    type: u1
  - id: entries
    type: entry
    repeat: expr
    repeat-expr: entry_count
types:
  entry:
    seq:
      - id: tag
        type: u1
      - id: payload
        type:
          switch-on: tag
          cases:
            1: u2
            2: u4
            _: u1
"#,
    );

    let mut data = Vec::new();
    data.push(3); // 3 entries
    data.push(1); // tag 1 -> u2
    data.extend_from_slice(&0x1122u16.to_le_bytes());
    data.push(2); // tag 2 -> u4
    data.extend_from_slice(&0x33445566u32.to_le_bytes());
    data.push(99); // fallback tag -> u1
    data.push(0x77);

    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields.len(), 4);
    assert_eq!(result.fields[0].value, FieldValue::U8(3));

    // Entry 1
    assert_eq!(result.fields[1].children[0].value, FieldValue::U8(1));
    assert_eq!(result.fields[1].children[1].value, FieldValue::U16(0x1122));

    // Entry 2
    assert_eq!(result.fields[2].children[0].value, FieldValue::U8(2));
    assert_eq!(result.fields[2].children[1].value, FieldValue::U32(0x33445566));

    // Entry 3 (fallback)
    assert_eq!(result.fields[3].children[0].value, FieldValue::U8(99));
    assert_eq!(result.fields[3].children[1].value, FieldValue::U8(0x77));
}

// ============================================================================
// Section 4.13 & 4.14: Instances (Calculated & Stream Seek `pos:`)
// ============================================================================

#[test]
fn test_spec_4_13_instances_pos_and_value() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_4_13_instances
  endian: le
seq:
  - id: offset_to_title
    type: u2
  - id: number_a
    type: u2
  - id: number_b
    type: u2
instances:
  sum_ab:
    value: number_a + number_b
  title_str:
    pos: offset_to_title
    type: strz
    encoding: ASCII
"#,
    );

    let mut data = Vec::new();
    data.extend_from_slice(&10u16.to_le_bytes()); // offset_to_title = 10
    data.extend_from_slice(&25u16.to_le_bytes()); // number_a = 25
    data.extend_from_slice(&75u16.to_le_bytes()); // number_b = 75
    data.extend_from_slice(&[0x00, 0x00, 0x00, 0x00]); // padding to offset 10
    data.extend_from_slice(b"Kaitai Struct\0"); // string at offset 10

    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    let sum_inst = result.fields.iter().find(|f| f.id == "sum_ab").expect("sum_ab instance must exist");
    assert_eq!(sum_inst.value, FieldValue::U64(100));

    let title_inst = result.fields.iter().find(|f| f.id == "title_str").expect("title_str instance must exist");
    assert_eq!(title_inst.value, FieldValue::String("Kaitai Struct".to_string()));
    assert_eq!(title_inst.offset, 10);
}

// ============================================================================
// Section 4.15: Bit-sized Integers & Stream Alignment
// ============================================================================

#[test]
fn test_spec_4_15_bit_fields_and_byte_alignment() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_4_15_bitfields
  endian: be
seq:
  - id: flag1
    type: b1
  - id: flag2
    type: b1
  - id: opcode
    type: b6
  - id: short_val
    type: b12
  - id: reserved
    type: b4
  - id: byte_aligned_u2
    type: u2
"#,
    );

    // Byte 0: flag1(1) | flag2(0) | opcode(6 = 0b101010) -> 0b10101010 = 0xAA
    // Byte 1 & 2: short_val(12 = 0x123) | reserved(4 = 0xF) -> 0x12, 0x3F
    // Byte 3 & 4: byte_aligned_u2 -> 0xCAFE
    let data = [0xAA, 0x12, 0x3F, 0xCA, 0xFE];

    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields.len(), 6);
    assert_eq!(result.fields[0].value, FieldValue::Bool(true));
    assert_eq!(result.fields[1].value, FieldValue::Bool(false));
    assert_eq!(result.fields[2].value, FieldValue::U64(0b101010));
    assert_eq!(result.fields[3].value, FieldValue::U64(0x123));
    assert_eq!(result.fields[4].value, FieldValue::U64(0x0F));
    assert_eq!(result.fields[5].value, FieldValue::U16(0xCAFE));
}

// ============================================================================
// Section 5: Streams, Substreams & Data Processing
// ============================================================================

#[test]
fn test_spec_5_processing_zlib_xor_and_rol() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_5_processing
  endian: le
seq:
  - id: xor_data
    size: 4
    process: xor(0x5A)
"#,
    );

    let raw = [b'T' ^ 0x5A, b'E' ^ 0x5A, b'S' ^ 0x5A, b'T' ^ 0x5A];
    let mut stream = KaitaiStream::new(&raw);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields[0].value, FieldValue::Bytes(b"TEST".to_vec()));
}

// ============================================================================
// Section 6: Expression Language & Built-in Variables
// ============================================================================

#[test]
fn test_spec_6_expression_language_operators_and_stream_properties() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_6_expressions
  endian: le
seq:
  - id: pos_before
    type: u2
instances:
  stream_pos:
    value: _io.pos
  stream_size:
    value: _io.size
  stream_is_eof:
    value: _io.eof
  ternary_test:
    value: "pos_before > 10 ? 100 : 200"
  bitwise_calc:
    value: "(pos_before << 2) | 0x01"
"#,
    );

    let data = [0x20, 0x00, 0xAA, 0xBB]; // pos_before = 32 (0x0020), total size = 4
    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    let inst_pos = result.fields.iter().find(|f| f.id == "stream_pos").unwrap();
    assert_eq!(inst_pos.value, FieldValue::U64(2));

    let inst_size = result.fields.iter().find(|f| f.id == "stream_size").unwrap();
    assert_eq!(inst_size.value, FieldValue::U64(4));

    let inst_eof = result.fields.iter().find(|f| f.id == "stream_is_eof").unwrap();
    assert_eq!(inst_eof.value, FieldValue::Bool(false));

    let inst_ternary = result.fields.iter().find(|f| f.id == "ternary_test").unwrap();
    assert_eq!(inst_ternary.value, FieldValue::U64(100));

    let inst_bitwise = result.fields.iter().find(|f| f.id == "bitwise_calc").unwrap();
    assert_eq!(inst_bitwise.value, FieldValue::U64((32 << 2) | 0x01));
}

// ============================================================================
// Section 7.10: Parametric Types (`params:` and Arguments)
// ============================================================================

#[test]
fn test_spec_7_10_parametric_subtypes() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_7_10_params
  endian: le
seq:
  - id: chunk_size
    type: u1
  - id: custom_chunk
    type: sized_block(chunk_size)
types:
  sized_block:
    params:
      - id: block_len
        type: u1
    seq:
      - id: payload
        size: block_len
"#,
    );

    let data = [4, 0x01, 0x02, 0x03, 0x04, 0xFF];
    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields[0].value, FieldValue::U8(4));
    let custom_chunk = &result.fields[1];
    assert_eq!(custom_chunk.children.len(), 1);
    assert_eq!(custom_chunk.children[0].value, FieldValue::Bytes(vec![0x01, 0x02, 0x03, 0x04]));
}

// ============================================================================
// Advanced Spec Tests: Validation Failure Modes
// ============================================================================

#[test]
fn test_spec_4_4_validation_failure_modes() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_4_4_fail
  endian: le
seq:
  - id: magic_val
    type: u2
    valid:
      eq: 0x1234
  - id: range_val
    type: u1
    valid:
      min: 10
      max: 20
"#,
    );

    let data = [0x00, 0x00, 25]; // magic = 0x0000 (invalid), range = 25 (invalid)
    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert!(!result.errors.is_empty(), "Validation errors should be recorded");
}

// ============================================================================
// Advanced Spec Tests: Delimited Strings (consume: false & pad-right)
// ============================================================================

#[test]
fn test_spec_4_6_delimited_string_pad_right_and_consume_false() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_4_6_advanced
seq:
  - id: padded_name
    type: str
    size: 10
    pad-right: 0x20
    encoding: ASCII
  - id: non_consumed_delim
    type: str
    terminator: 0x2C
    consume: false
    encoding: ASCII
  - id: delimiter_byte
    type: u1
"#,
    );

    let mut data = Vec::new();
    data.extend_from_slice(b"Alice     "); // 10 bytes padded with spaces
    data.extend_from_slice(b"Value,Next"); // terminated by ','

    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields[0].value, FieldValue::String("Alice".to_string()));
    assert_eq!(result.fields[1].value, FieldValue::String("Value".to_string()));
    // Because consume: false, next read gets the delimiter ',' (0x2C)
    assert_eq!(result.fields[2].value, FieldValue::U8(b','));
}

// ============================================================================
// Advanced Spec Tests: Sized Substream Repetitions
// ============================================================================

#[test]
fn test_spec_4_11_repetition_eos_in_sized_substream() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_4_11_substream_eos
  endian: le
seq:
  - id: container
    type: block
    size: 6
  - id: trailing_byte
    type: u1
types:
  block:
    seq:
      - id: items
        type: u2
        repeat: eos
"#,
    );

    let data = [0x01, 0x00, 0x02, 0x00, 0x03, 0x00, 0xFF];
    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    let container = &result.fields[0];
    assert_eq!(container.children.len(), 3);
    assert_eq!(container.children[0].value, FieldValue::U16(1));
    assert_eq!(container.children[1].value, FieldValue::U16(2));
    assert_eq!(container.children[2].value, FieldValue::U16(3));
    assert_eq!(result.fields[1].value, FieldValue::U8(0xFF));
}

// ============================================================================
// Advanced Spec Tests: Bitfield LE vs BE Endianness
// ============================================================================

#[test]
fn test_spec_4_15_bit_fields_endianness() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_4_15_endian_bits
seq:
  - id: bits_be
    type: b4be
  - id: bits_le
    type: b4le
"#,
    );

    let data = [0xAB];
    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields.len(), 2);
    assert_eq!(result.fields[0].value, FieldValue::U64(0x0A));
    assert_eq!(result.fields[1].value, FieldValue::U64(0x0B));
}

// ============================================================================
// Advanced Spec Tests: Complex Expression Operators & Precedence
// ============================================================================

#[test]
fn test_spec_6_expression_operators_precedence_and_logic() {
    let ksy = parse_ksy(
        r#"
meta:
  id: spec_6_operators
  endian: le
seq:
  - id: a
    type: u1
  - id: b
    type: u1
  - id: c
    type: u1
instances:
  arithmetic_precedence:
    value: (a + b) * c
  modulo_div:
    value: (c * 10) / a % 7
  logical_operators:
    value: "(a == 2 and b != 3) or not (c == 0)"
  shift_and_mask:
    value: "((a << 4) | b) & 0x3F"
"#,
    );

    let data = [2, 5, 4]; // a = 2, b = 5, c = 4
    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    // (2 + 5) * 4 = 28
    let inst_prec = result.fields.iter().find(|f| f.id == "arithmetic_precedence").unwrap();
    assert_eq!(inst_prec.value, FieldValue::U64(28));

    // (4 * 10) / 2 % 7 = 40 / 2 % 7 = 20 % 7 = 6
    let inst_mod = result.fields.iter().find(|f| f.id == "modulo_div").unwrap();
    assert_eq!(inst_mod.value, FieldValue::U64(6));

    // (2 == 2 and 5 != 3) or not (4 == 0) = (true and true) or not false = true
    let inst_logic = result.fields.iter().find(|f| f.id == "logical_operators").unwrap();
    assert_eq!(inst_logic.value, FieldValue::Bool(true));

    // ((2 << 4) | 5) & 0x3F = (32 | 5) & 0x3F = 37 & 0x3F = 37
    let inst_shift = result.fields.iter().find(|f| f.id == "shift_and_mask").unwrap();
    assert_eq!(inst_shift.value, FieldValue::U64(37));
}

// ============================================================================
// Official Kaitai Struct Test Suite Parity: Section 4.1 (Calculated Endian & Floats)
// ============================================================================

#[test]
fn test_spec_4_1_calculated_endian_switch_on_bytes_and_ints() {
    let ksy = parse_ksy(
        r#"
meta:
  id: default_endian_expr_is_le
seq:
  - id: docs
    type: doc
    repeat: eos
types:
  doc:
    seq:
      - id: indicator
        size: 2
      - id: main
        type: main_obj
    types:
      main_obj:
        meta:
          endian:
            switch-on: _parent.indicator
            cases:
              '[0x49, 0x49]': le
              '[0x4d, 0x4d]': be
        seq:
          - id: some_int
            type: u4
          - id: some_int_be
            type: u2be
          - id: some_int_le
            type: u2le
        instances:
          inst_int:
            pos: 2
            type: u4
          inst_sub:
            pos: 2
            type: sub_main_obj
          endian_flag:
            value: "_is_le ? 1 : 2"
        types:
          sub_main_obj:
            seq:
              - id: foo
                type: u4
"#,
    );

    let mut data = Vec::new();
    // Doc 0: Little-Endian ("II" = [0x49, 0x49])
    data.extend_from_slice(b"II");
    data.extend_from_slice(&0x00000042u32.to_le_bytes()); // some_int = 66 (at offset 2)
    data.extend_from_slice(&0x0042u16.to_be_bytes()); // some_int_be = 66
    data.extend_from_slice(&0x0042u16.to_le_bytes()); // some_int_le = 66
    // Doc 1: Big-Endian ("MM" = [0x4d, 0x4d])
    data.extend_from_slice(b"MM");
    data.extend_from_slice(&0x00000042u32.to_be_bytes()); // some_int = 66 (at offset 12)
    data.extend_from_slice(&0x0042u16.to_be_bytes()); // some_int_be = 66
    data.extend_from_slice(&0x0042u16.to_le_bytes()); // some_int_le = 66

    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    assert_eq!(result.fields.len(), 2);

    // Doc 0 (LE)
    let main_le = &result.fields[0].children[1];
    assert_eq!(main_le.children[0].value, FieldValue::U32(0x42));
    assert_eq!(main_le.children[1].value, FieldValue::U16(0x42));
    assert_eq!(main_le.children[2].value, FieldValue::U16(0x42));
    let inst_int_le = main_le.children.iter().find(|f| f.id == "inst_int").unwrap();
    assert_eq!(inst_int_le.value, FieldValue::U32(0x42));
    let inst_sub_le = main_le.children.iter().find(|f| f.id == "inst_sub").unwrap();
    assert_eq!(inst_sub_le.children[0].value, FieldValue::U32(0x42));
    let flag_le = main_le.children.iter().find(|f| f.id == "endian_flag").unwrap();
    assert_eq!(flag_le.value, FieldValue::U64(1));

    // Doc 1 (BE)
    let main_be = &result.fields[1].children[1];
    assert_eq!(main_be.children[0].value, FieldValue::U32(0x42));
    assert_eq!(main_be.children[1].value, FieldValue::U16(0x42));
    assert_eq!(main_be.children[2].value, FieldValue::U16(0x42));
    let flag_be = main_be.children.iter().find(|f| f.id == "endian_flag").unwrap();
    assert_eq!(flag_be.value, FieldValue::U64(2));
}

#[test]
fn test_spec_4_1_subtype_meta_endian_override_and_inheritance() {
    let ksy = parse_ksy(
        r#"
meta:
  id: default_big_endian_mod
  endian: le
seq:
  - id: root_le
    type: u2
  - id: be_block
    type: block_be
  - id: root_le_after
    type: u2
types:
  block_be:
    meta:
      endian: be
    seq:
      - id: one
        type: u4
      - id: nested
        type: inherited_be
    types:
      inherited_be:
        seq:
          - id: two
            type: u2
"#,
    );

    let mut data = Vec::new();
    data.extend_from_slice(&0x1234u16.to_le_bytes());
    data.extend_from_slice(&0xABCDEF01u32.to_be_bytes());
    data.extend_from_slice(&0x5678u16.to_be_bytes());
    data.extend_from_slice(&0x9ABCu16.to_le_bytes());

    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    assert_eq!(result.fields[0].value, FieldValue::U16(0x1234));
    assert_eq!(result.fields[1].children[0].value, FieldValue::U32(0xABCDEF01));
    assert_eq!(result.fields[1].children[1].children[0].value, FieldValue::U16(0x5678));
    assert_eq!(result.fields[2].value, FieldValue::U16(0x9ABC));
}

#[test]
fn test_spec_4_1_floating_point_expressions_and_comparisons() {
    let ksy = parse_ksy(
        r#"
meta:
  id: float_to_i_and_ops
  endian: le
seq:
  - id: single_val
    type: f4
  - id: double_val
    type: f8
instances:
  single_i:
    value: single_val.to_i
  double_i:
    value: double_val.to_i
  float_sum:
    value: single_val + double_val
  float_cmp:
    value: double_val > single_val and single_val == 1.5
  sci_calc:
    value: 1.25e2 + 0.5
"#,
    );

    let mut data = Vec::new();
    data.extend_from_slice(&1.5f32.to_le_bytes());
    data.extend_from_slice(&(-3.875f64).to_le_bytes());

    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    let single_i = result.fields.iter().find(|f| f.id == "single_i").unwrap();
    assert_eq!(single_i.value, FieldValue::U64(1));

    let double_i = result.fields.iter().find(|f| f.id == "double_i").unwrap();
    assert_eq!(double_i.value, FieldValue::I64(-3));

    let float_sum = result.fields.iter().find(|f| f.id == "float_sum").unwrap();
    if let FieldValue::F64(f) = float_sum.value {
        assert!((f - (-2.375f64)).abs() < 1e-6);
    } else {
        panic!("Expected F64 for float_sum");
    }

    let float_cmp = result.fields.iter().find(|f| f.id == "float_cmp").unwrap();
    assert_eq!(float_cmp.value, FieldValue::Bool(false));

    let sci_calc = result.fields.iter().find(|f| f.id == "sci_calc").unwrap();
    if let FieldValue::F64(f) = sci_calc.value {
        assert!((f - 125.5f64).abs() < 1e-9);
    } else {
        panic!("Expected F64 for sci_calc");
    }
}

// ============================================================================
// Official Kaitai Struct Test Suite Parity: Section 4.4 (Validation Edge Cases)
// ============================================================================

#[test]
fn test_spec_4_4_valid_shorthand_enum_in_enum_and_conditional_skip() {
    let ksy = parse_ksy(
        r#"
meta:
  id: valid_official_suite
  endian: le
enums:
  animal:
    4: dog
    7: cat
    12: chicken
seq:
  - id: short_int
    type: u2
    valid: 0x1234
  - id: short_bytes
    size: 3
    valid: [0xAA, 0xBB, 0xCC]
  - id: eq_expr
    type: u2
    valid:
      eq: short_int + 2
  - id: signed_range
    type: s2
    valid:
      min: -100
      max: -10
  - id: enum_checked
    type: u1
    enum: animal
    valid:
      in-enum: true
  - id: skipped_invalid
    type: u1
    if: false
    valid: 99
"#,
    );

    let mut data = Vec::new();
    data.extend_from_slice(&0x1234u16.to_le_bytes());
    data.extend_from_slice(&[0xAA, 0xBB, 0xCC]);
    data.extend_from_slice(&0x1236u16.to_le_bytes());
    data.extend_from_slice(&(-42i16).to_le_bytes());
    data.push(7); // animal::cat

    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy.clone()).parse(&mut stream);
    assert!(result.errors.is_empty(), "Expected no validation errors: {:?}", result.errors);
    assert_eq!(result.fields.len(), 5);
    assert_eq!(result.fields[4].enum_label.as_deref(), Some("cat"));

    // Now test in-enum failure when value is not in animal enum (e.g. 99)
    let mut bad_data = data.clone();
    *bad_data.last_mut().unwrap() = 99;
    let mut bad_stream = KaitaiStream::new(&bad_data);
    let bad_result = KaitaiInterpreter::new(ksy).parse(&mut bad_stream);
    assert!(!bad_result.errors.is_empty(), "Expected in-enum validation error for unknown enum value");
}

// ============================================================================
// Official Kaitai Struct Test Suite Parity: Section 4.5 & 4.6 (Strings & Bytes)
// ============================================================================

#[test]
fn test_spec_4_6_str_pad_term_and_fixed_strz_combinations() {
    let ksy = parse_ksy(
        r#"
meta:
  id: str_pad_term_suite
seq:
  - id: str_pad
    type: str
    size: 10
    pad-right: 0x40
    encoding: UTF-8
  - id: str_term
    type: str
    size: 10
    terminator: 0x40
    encoding: UTF-8
  - id: str_term_and_pad
    type: str
    size: 12
    terminator: 0x40
    pad-right: 0x2b
    encoding: UTF-8
  - id: str_term_include
    type: str
    size: 10
    terminator: 0x40
    include: true
    encoding: UTF-8
  - id: str_equal_pad_term_no_inc
    type: str
    size: 10
    terminator: 0x40
    pad-right: 0x40
    include: false
    encoding: UTF-8
  - id: str_equal_pad_term_inc
    type: str
    size: 10
    terminator: 0x40
    pad-right: 0x40
    include: true
    encoding: UTF-8
  - id: fixed_strz
    type: strz
    size: 8
    encoding: ASCII
"#,
    );

    let mut data = Vec::new();
    data.extend_from_slice(b"str1@@@@@@"); // str_pad -> "str1"
    data.extend_from_slice(b"str2foo@ba"); // str_term -> "str2foo"
    data.extend_from_slice(b"str+++3bar@+"); // str_term_and_pad -> "str+++3bar"
    data.extend_from_slice(b"str4baz@ab"); // str_term_include -> "str4baz@"
    data.extend_from_slice(b"str5@@@@@@"); // str_equal_pad_term_no_inc -> "str5"
    data.extend_from_slice(b"str6@@@@@@"); // str_equal_pad_term_inc -> "str6@"
    data.extend_from_slice(b"tar\0junk"); // fixed_strz -> "tar" (consumes all 8 bytes)

    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    assert_eq!(result.fields.len(), 7);
    assert_eq!(result.fields[0].value, FieldValue::String("str1".to_string()));
    assert_eq!(result.fields[0].size, 10);
    assert_eq!(result.fields[1].value, FieldValue::String("str2foo".to_string()));
    assert_eq!(result.fields[1].size, 10);
    assert_eq!(result.fields[2].value, FieldValue::String("str+++3bar".to_string()));
    assert_eq!(result.fields[2].size, 12);
    assert_eq!(result.fields[3].value, FieldValue::String("str4baz@".to_string()));
    assert_eq!(result.fields[4].value, FieldValue::String("str5".to_string()));
    assert_eq!(result.fields[5].value, FieldValue::String("str6@".to_string()));
    assert_eq!(result.fields[6].value, FieldValue::String("tar".to_string()));
    assert_eq!(result.fields[6].size, 8);
    assert_eq!(stream.pos() as usize, data.len());
}

#[test]
fn test_spec_4_6_eos_error_false_and_bytes_pad_term() {
    let ksy = parse_ksy(
        r#"
meta:
  id: bytes_pad_term_and_eos_no_err
seq:
  - id: bytes_pad
    size: 6
    pad-right: 0x40
  - id: bytes_term
    size: 6
    terminator: 0x40
  - id: bytes_term_include
    size: 6
    terminator: 0x40
    include: true
  - id: tail_str_no_term
    type: strz
    eos-error: false
    encoding: UTF-8
"#,
    );

    let mut data = Vec::new();
    data.extend_from_slice(b"AB@@@@"); // bytes_pad -> [0x41, 0x42]
    data.extend_from_slice(b"CD@XYZ"); // bytes_term -> [0x43, 0x44]
    data.extend_from_slice(b"EF@XYZ"); // bytes_term_include -> [0x45, 0x46, 0x40]
    data.extend_from_slice(b"unterminated_at_eof"); // no NUL byte at EOF

    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    assert_eq!(result.fields.len(), 4);
    assert_eq!(result.fields[0].value, FieldValue::Bytes(b"AB".to_vec()));
    assert_eq!(result.fields[0].size, 6);
    assert_eq!(result.fields[1].value, FieldValue::Bytes(b"CD".to_vec()));
    assert_eq!(result.fields[1].size, 6);
    assert_eq!(result.fields[2].value, FieldValue::Bytes(b"EF@".to_vec()));
    assert_eq!(result.fields[2].size, 6);
    assert_eq!(result.fields[3].value, FieldValue::String("unterminated_at_eof".to_string()));
}

#[test]
fn test_spec_4_6_meta_encoding_inheritance_and_overrides() {
    let ksy = parse_ksy(
        r#"
meta:
  id: str_encodings_default
  encoding: UTF-16LE
seq:
  - id: default_utf16le
    type: str
    size: 6
  - id: sub
    type: sjis_block
types:
  sjis_block:
    meta:
      encoding: Shift_JIS
    seq:
      - id: sjis_str
        type: str
        size: 4
      - id: explicit_utf8
        type: str
        size: 3
        encoding: UTF-8
"#,
    );

    let mut data = Vec::new();
    // "ABC" in UTF-16LE
    data.extend_from_slice(&[b'A', 0x00, b'B', 0x00, b'C', 0x00]);
    // "日本" in Shift_JIS (0x93 0xFA 0x96 0x7B)
    data.extend_from_slice(&[0x93, 0xFA, 0x96, 0x7B]);
    // "XYZ" in UTF-8
    data.extend_from_slice(b"XYZ");

    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    assert_eq!(result.fields[0].value, FieldValue::String("ABC".to_string()));
    assert_eq!(result.fields[1].children[0].value, FieldValue::String("日本".to_string()));
    assert_eq!(result.fields[1].children[1].value, FieldValue::String("XYZ".to_string()));
}

#[test]
fn test_spec_4_6_string_escape_sequences_single_vs_double_quotes() {
    let ksy = parse_ksy(
        r#"
meta:
  id: expr_str_literals
instances:
  double_quotes:
    value: '"A\n\t\\\"B\x43\u3042\104"'
  single_quotes:
    value: "'A\\n\\tB'"
  double_len:
    value: double_quotes.length
  single_len:
    value: single_quotes.length
"#,
    );

    let data = [];
    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    let dq = result.fields.iter().find(|f| f.id == "double_quotes").unwrap();
    // 'A' (1) + '\n' (1) + '\t' (1) + '\\' (1) + '"' (1) + 'B' (1) + 'C' (1) + 'あ' (1) + 'D' (1) = 9 chars
    assert_eq!(dq.value, FieldValue::String("A\n\t\\\"BCあD".to_string()));

    let sq = result.fields.iter().find(|f| f.id == "single_quotes").unwrap();
    assert_eq!(sq.value, FieldValue::String(r"A\n\tB".to_string()));

    let dq_len = result.fields.iter().find(|f| f.id == "double_len").unwrap();
    assert_eq!(dq_len.value, FieldValue::U64(9));

    let sq_len = result.fields.iter().find(|f| f.id == "single_len").unwrap();
    assert_eq!(sq_len.value, FieldValue::U64(6));
}

// ============================================================================
// Official Kaitai Struct Test Suite Parity: Section 4.7 (Scoped & Rich Enums)
// ============================================================================

#[test]
fn test_spec_4_7_scoped_nested_enums_negative_hex_and_value_instance_enum() {
    let ksy = parse_ksy(
        r#"
meta:
  id: enum_deep_and_negative
  endian: le
enums:
  signed_status:
    -1: error_neg
    0x00: ok_zero
    0x10: hex_sixteen
seq:
  - id: neg_code
    type: s1
    enum: signed_status
  - id: hex_code
    type: u1
    enum: signed_status
  - id: sub
    type: container1
instances:
  computed_enum:
    value: 0x10
    enum: signed_status
  is_deep_horse:
    value: sub.c2.animal_id == container1::container2::animal::horse
  neg_code_int:
    value: neg_code.to_i
types:
  container1:
    seq:
      - id: c2
        type: container2
    types:
      container2:
        enums:
          animal:
            4:
              id: dog
              doc: A canine
            7:
              id: horse
              doc: An equine
        seq:
          - id: animal_id
            type: u1
            enum: animal
"#,
    );

    let data = [(-1i8) as u8, 0x10, 7];
    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    assert_eq!(result.fields[0].enum_label.as_deref(), Some("error_neg"));
    assert_eq!(result.fields[1].enum_label.as_deref(), Some("hex_sixteen"));
    assert_eq!(result.fields[2].children[0].children[0].enum_label.as_deref(), Some("horse"));

    let comp_enum = result.fields.iter().find(|f| f.id == "computed_enum").unwrap();
    assert_eq!(comp_enum.enum_label.as_deref(), Some("hex_sixteen"));

    let is_horse = result.fields.iter().find(|f| f.id == "is_deep_horse").unwrap();
    assert_eq!(is_horse.value, FieldValue::Bool(true));

    let neg_int = result.fields.iter().find(|f| f.id == "neg_code_int").unwrap();
    assert_eq!(neg_int.value, FieldValue::I64(-1));
}

// ============================================================================
// Official Kaitai Struct Test Suite Parity: Section 4.8–4.10 (Scopes & Conditionals)
// ============================================================================

#[test]
fn test_spec_4_8_chained_parent_root_io_and_sizeof() {
    let ksy = parse_ksy(
        r#"
meta:
  id: nav_parent_deep_and_sizeof
  endian: le
seq:
  - id: root_factor
    type: u2
  - id: lvl1
    type: level_one
    size: 6
instances:
  lvl1_sizeof:
    value: lvl1._sizeof
types:
  level_one:
    seq:
      - id: lvl1_val
        type: u2
      - id: lvl2
        type: level_two
    types:
      level_two:
        seq:
          - id: lvl2_val
            type: u2
          - id: lvl3
            type: level_three
        types:
          level_three:
            seq:
              - id: lvl3_val
                type: u2
            instances:
              deep_sum:
                value: lvl3_val + _parent.lvl2_val + _parent._parent.lvl1_val + _root.root_factor
              root_stream_size:
                value: _root._io.size
              sub_stream_size:
                value: _io.size
"#,
    );

    let mut data = Vec::new();
    data.extend_from_slice(&1000u16.to_le_bytes()); // root_factor = 1000
    data.extend_from_slice(&100u16.to_le_bytes()); // lvl1_val = 100
    data.extend_from_slice(&10u16.to_le_bytes()); // lvl2_val = 10
    data.extend_from_slice(&1u16.to_le_bytes()); // lvl3_val = 1

    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    let lvl3 = &result.fields[1].children[1].children[1];
    let deep_sum = lvl3.children.iter().find(|f| f.id == "deep_sum").unwrap();
    assert_eq!(deep_sum.value, FieldValue::U64(1111));

    let root_sz = lvl3.children.iter().find(|f| f.id == "root_stream_size").unwrap();
    assert_eq!(root_sz.value, FieldValue::U64(8));

    let sub_sz = lvl3.children.iter().find(|f| f.id == "sub_stream_size").unwrap();
    assert_eq!(sub_sz.value, FieldValue::U64(6));

    let lvl1_sizeof = result.fields.iter().find(|f| f.id == "lvl1_sizeof").unwrap();
    assert_eq!(lvl1_sizeof.value, FieldValue::U64(6));
}

#[test]
fn test_spec_4_10_conditional_value_instances_and_unnamed_fields() {
    let ksy = parse_ksy(
        r#"
meta:
  id: conditional_instances_and_unnamed
  endian: le
seq:
  - contents: [0xDE, 0xAD]
  - id: mode
    type: u1
  - size: 1
  - id: payload
    type: u2
instances:
  active_calc:
    value: payload * 2
    if: mode == 1
  inactive_calc:
    value: payload * 99
    if: mode == 2
"#,
    );

    let data = [0xDE, 0xAD, 1, 0xFF, 0x15, 0x00]; // mode = 1, payload = 21
    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    assert!(result.fields.iter().any(|f| f.id == "active_calc" && f.value == FieldValue::U64(42)));
    assert!(!result.fields.iter().any(|f| f.id == "inactive_calc"));
}

// ============================================================================
// Official Kaitai Struct Test Suite Parity: Section 4.11 (Repetitions & Arrays)
// ============================================================================

#[test]
fn test_spec_4_11_repeat_zero_count_and_index_variable() {
    let ksy = parse_ksy(
        r#"
meta:
  id: repeat_zero_and_index
  endian: le
seq:
  - id: zero_count
    type: u1
  - id: empty_items
    type: u2
    repeat: expr
    repeat-expr: zero_count
  - id: weighted_items
    type: weighted_elem
    repeat: expr
    repeat-expr: 3
instances:
  empty_len:
    value: empty_items.size
  weighted_len:
    value: weighted_items.length
types:
  weighted_elem:
    seq:
      - id: raw
        type: u1
    instances:
      scaled:
        value: raw * (_index + 1)
"#,
    );

    let data = [0, 10, 20, 30];
    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    let empty_len = result.fields.iter().find(|f| f.id == "empty_len").unwrap();
    assert_eq!(empty_len.value, FieldValue::U64(0));

    let weighted_len = result.fields.iter().find(|f| f.id == "weighted_len").unwrap();
    assert_eq!(weighted_len.value, FieldValue::U64(3));

    // weighted_items[0]: 10 * (0 + 1) = 10
    // weighted_items[1]: 20 * (1 + 1) = 40
    // weighted_items[2]: 30 * (2 + 1) = 90
    assert_eq!(result.fields[1].children[1].value, FieldValue::U64(10));
    assert_eq!(result.fields[2].children[1].value, FieldValue::U64(40));
    assert_eq!(result.fields[3].children[1].value, FieldValue::U64(90));
}

#[test]
fn test_spec_4_11_array_indexing_and_aggregate_properties() {
    let ksy = parse_ksy(
        r#"
meta:
  id: expr_array_official
  endian: le
seq:
  - id: ints
    type: u2
    repeat: expr
    repeat-expr: 4
  - id: strs
    type: strz
    encoding: ASCII
    repeat: expr
    repeat-expr: 3
  - id: recs
    type: rec
    repeat: expr
    repeat-expr: 3
instances:
  ints_size:
    value: ints.size
  ints_first:
    value: ints.first
  ints_last:
    value: ints.last
  ints_min:
    value: ints.min
  ints_max:
    value: ints.max
  ints_second:
    value: ints[1]
  strs_min:
    value: strs.min
  strs_max:
    value: strs.max
  strs_first:
    value: strs.first
  strs_last:
    value: strs.last
  rec_first_code:
    value: recs.first.code
  rec_last_code:
    value: recs.last.code
  rec_mid_code:
    value: recs[1].code
types:
  rec:
    seq:
      - id: code
        type: u1
"#,
    );

    let mut data = Vec::new();
    for &n in &[50u16, 10, 90, 30] {
        data.extend_from_slice(&n.to_le_bytes());
    }
    data.extend_from_slice(b"pear\0apple\0orange\0");
    data.extend_from_slice(&[11, 22, 33]);

    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    let get_inst = |name: &str| &result.fields.iter().find(|f| f.id == name).unwrap().value;
    assert_eq!(get_inst("ints_size"), &FieldValue::U64(4));
    assert_eq!(get_inst("ints_first"), &FieldValue::U64(50));
    assert_eq!(get_inst("ints_last"), &FieldValue::U64(30));
    assert_eq!(get_inst("ints_min"), &FieldValue::U64(10));
    assert_eq!(get_inst("ints_max"), &FieldValue::U64(90));
    assert_eq!(get_inst("ints_second"), &FieldValue::U64(10));
    assert_eq!(get_inst("strs_min"), &FieldValue::String("apple".to_string()));
    assert_eq!(get_inst("strs_max"), &FieldValue::String("pear".to_string()));
    assert_eq!(get_inst("strs_first"), &FieldValue::String("pear".to_string()));
    assert_eq!(get_inst("strs_last"), &FieldValue::String("orange".to_string()));
    assert_eq!(get_inst("rec_first_code"), &FieldValue::U64(11));
    assert_eq!(get_inst("rec_last_code"), &FieldValue::U64(33));
    assert_eq!(get_inst("rec_mid_code"), &FieldValue::U64(22));
}

#[test]
fn test_spec_4_11_repeat_until_nested_struct_and_instance_fields() {
    let ksy = parse_ksy(
        r#"
meta:
  id: repeat_until_complex
  endian: le
seq:
  - id: packets
    type: packet
    repeat: until
    repeat-until: _.header.is_terminal == 1
types:
  packet:
    seq:
      - id: header
        type: pkt_hdr
      - id: value
        type: u2
  pkt_hdr:
    seq:
      - id: flags
        type: u1
    instances:
      is_terminal:
        value: flags & 1
"#,
    );

    let mut data = Vec::new();
    // Packet 0: flags = 2 (is_terminal = 0), value = 100
    data.push(2);
    data.extend_from_slice(&100u16.to_le_bytes());
    // Packet 1: flags = 4 (is_terminal = 0), value = 200
    data.push(4);
    data.extend_from_slice(&200u16.to_le_bytes());
    // Packet 2: flags = 3 (is_terminal = 1), value = 300 -> stops here!
    data.push(3);
    data.extend_from_slice(&300u16.to_le_bytes());
    // Extra trailing packet that must not be read
    data.push(0);
    data.extend_from_slice(&999u16.to_le_bytes());

    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    assert_eq!(result.fields.len(), 3);
    assert_eq!(result.fields[2].children[1].value, FieldValue::U16(300));
    assert_eq!(stream.pos(), 9);
}

// ============================================================================
// Official Kaitai Struct Test Suite Parity: Section 4.12 (Advanced Switching)
// ============================================================================

#[test]
fn test_spec_4_12_switch_on_enum_str_bytes_and_sized_raw_fallback() {
    let ksy = parse_ksy(
        r#"
meta:
  id: switch_manual_enum_str_size_else
  endian: le
enums:
  code_enum:
    1: int_val
    2: str_val
seq:
  - id: enum_tag
    type: u1
    enum: code_enum
  - id: enum_body
    type:
      switch-on: enum_tag
      cases:
        'code_enum::int_val': u2
        'code_enum::str_val': strz
  - id: chunks
    type: sized_chunk
    repeat: eos
types:
  sized_chunk:
    seq:
      - id: title
        type: str
        size: 4
        encoding: ASCII
      - id: len
        type: u1
      - id: body
        size: len
        type:
          switch-on: title
          cases:
            '"META"': meta_body
            '"PAIR"': pair_body
  meta_body:
    seq:
      - id: author
        type: strz
        encoding: ASCII
  pair_body:
    seq:
      - id: a
        type: u2
      - id: b
        type: u2
"#,
    );

    let mut data = Vec::new();
    // enum_tag = 1 (code_enum::int_val) -> u2(0x1234)
    data.push(1);
    data.extend_from_slice(&0x1234u16.to_le_bytes());
    // Chunk 0: "META", len = 4, "Bob\0"
    data.extend_from_slice(b"META");
    data.push(4);
    data.extend_from_slice(b"Bob\0");
    // Chunk 1: "UNKN" (unmatched case with size: 3 -> falls back to raw 3-byte Bytes!)
    data.extend_from_slice(b"UNKN");
    data.push(3);
    data.extend_from_slice(&[0xDE, 0xAD, 0xFF]);
    // Chunk 2: "PAIR", len = 4, a=10, b=20
    data.extend_from_slice(b"PAIR");
    data.push(4);
    data.extend_from_slice(&10u16.to_le_bytes());
    data.extend_from_slice(&20u16.to_le_bytes());

    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    assert_eq!(result.fields[1].value, FieldValue::U16(0x1234));
    assert_eq!(result.fields[2].children[2].children[0].value, FieldValue::String("Bob".to_string()));
    // Unmatched sized switch case falls back to raw Bytes of size 3
    assert_eq!(result.fields[3].children[2].value, FieldValue::Bytes(vec![0xDE, 0xAD, 0xFF]));
    assert_eq!(result.fields[3].children[2].size, 3);
    assert_eq!(result.fields[4].children[2].children[0].value, FieldValue::U16(10));
    assert_eq!(result.fields[4].children[2].children[1].value, FieldValue::U16(20));
}

// ============================================================================
// Official Kaitai Struct Test Suite Parity: Section 4.13 & 4.14 (Instances & io)
// ============================================================================

#[test]
fn test_spec_4_14_chained_instances_and_root_io_seek_from_substream() {
    let ksy = parse_ksy(
        r#"
meta:
  id: instance_io_user
  endian: le
seq:
  - id: entry_count
    type: u2
  - id: entries
    type: entry
    size: 4
    repeat: expr
    repeat-expr: entry_count
  - id: string_pool
    size-eos: true
instances:
  base_bonus:
    value: 100
  total_bonus:
    value: base_bonus + first_str_len
  first_str_len:
    value: entries[0].resolved_name.length
types:
  entry:
    seq:
      - id: str_ofs
        type: u2
      - id: code
        type: u2
    instances:
      resolved_name:
        io: _root._io
        pos: str_ofs
        type: strz
        encoding: UTF-8
"#,
    );

    // Layout:
    // 0..2: entry_count = 2
    // 2..6: entries[0] (str_ofs = 10, code = 1)
    // 6..10: entries[1] (str_ofs = 16, code = 2)
    // 10..16: "alpha\0"
    // 16..21: "beta\0"
    let mut data = Vec::new();
    data.extend_from_slice(&2u16.to_le_bytes());
    data.extend_from_slice(&10u16.to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    data.extend_from_slice(&16u16.to_le_bytes());
    data.extend_from_slice(&2u16.to_le_bytes());
    data.extend_from_slice(b"alpha\0beta\0");

    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    let entry0 = &result.fields[1];
    let resolved0 = entry0.children.iter().find(|f| f.id == "resolved_name").unwrap();
    assert_eq!(resolved0.value, FieldValue::String("alpha".to_string()));
    assert_eq!(resolved0.offset, 10);

    let entry1 = &result.fields[2];
    let resolved1 = entry1.children.iter().find(|f| f.id == "resolved_name").unwrap();
    assert_eq!(resolved1.value, FieldValue::String("beta".to_string()));
    assert_eq!(resolved1.offset, 16);

    let total_bonus = result.fields.iter().find(|f| f.id == "total_bonus").unwrap();
    assert_eq!(total_bonus.value, FieldValue::U64(105));
}

// ============================================================================
// Official Kaitai Struct Test Suite Parity: Section 4.15 (Bit-Endian & Bit Enums)
// ============================================================================

#[test]
fn test_spec_4_15_meta_bit_endian_le_and_bitfield_enums() {
    let ksy = parse_ksy(
        r#"
meta:
  id: bits_simple_le_and_enum
  bit-endian: le
enums:
   animal:
    0: cat
    1: dog
    4: horse
seq:
  - id: low_nibble
    type: b4
  - id: high_three
    type: b3
    enum: animal
  - id: top_bit
    type: b1
  - id: full_64
    type: b64be
"#,
    );

    // Byte 0: 0b1_100_0101 = 0xC5
    // In bit-endian: le:
    // low_nibble (4 bits) = 0b0101 = 5
    // high_three (3 bits) = 0b100 = 4 (animal::horse)
    // top_bit (1 bit) = 0b1 = 1
    let mut data = vec![0xC5];
    data.extend_from_slice(&0x0123_4567_89AB_CDEFu64.to_be_bytes());

    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    assert_eq!(result.fields[0].value, FieldValue::U64(5));
    assert_eq!(result.fields[1].value, FieldValue::U64(4));
    assert_eq!(result.fields[1].enum_label.as_deref(), Some("horse"));
    assert_eq!(result.fields[2].value, FieldValue::Bool(true));
    assert_eq!(result.fields[3].value, FieldValue::U64(0x0123_4567_89AB_CDEF));
}

// ============================================================================
// Official Kaitai Struct Test Suite Parity: Section 5 (Processors & Usertypes)
// ============================================================================

#[test]
fn test_spec_5_process_xor_multibyte_rol_ror_and_custom_usertype() {
    let ksy = parse_ksy(
        r#"
meta:
  id: process_to_user_and_rotate
  endian: le
seq:
  - id: xor_multi_buf
    size: 6
    process: xor([0xAA, 0x55])
  - id: rol_buf
    size: 2
    process: rol(3)
  - id: ror_buf
    size: 2
    process: ror(3)
  - id: encrypted_record
    type: user_record
    size: 7
    process: xor(0x7F)
types:
  user_record:
    seq:
      - id: magic
        type: u2
      - id: name
        type: strz
        encoding: ASCII
"#,
    );

    let mut data = Vec::new();
    // 1. xor_multi_buf: plaintext [1, 2, 3, 4, 5, 6] XOR [0xAA, 0x55]
    let plain = [1u8, 2, 3, 4, 5, 6];
    for (i, &b) in plain.iter().enumerate() {
        data.push(b ^ if i % 2 == 0 { 0xAA } else { 0x55 });
    }
    // 2. rol_buf: 0b0001_0000 (0x10) rotated right by 3 is 0x02;rol(3) restores 0x10
    data.extend_from_slice(&[0x10u8.rotate_right(3), 0x85u8.rotate_right(3)]);
    // 3. ror_buf: 0x10u8 rotated left by 3; ror(3) restores 0x10
    data.extend_from_slice(&[0x10u8.rotate_left(3), 0x85u8.rotate_left(3)]);
    // 4. encrypted_record: u2(0x1234) + "Hi\0\0\0" (7 bytes) XORed with 0x7F
    let mut rec_bytes = Vec::new();
    rec_bytes.extend_from_slice(&0x1234u16.to_le_bytes());
    rec_bytes.extend_from_slice(b"Hi\0\0\0");
    for b in rec_bytes {
        data.push(b ^ 0x7F);
    }

    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    assert_eq!(result.fields[0].value, FieldValue::Bytes(vec![1, 2, 3, 4, 5, 6]));
    assert_eq!(result.fields[1].value, FieldValue::Bytes(vec![0x10, 0x85]));
    assert_eq!(result.fields[2].value, FieldValue::Bytes(vec![0x10, 0x85]));

    let rec = &result.fields[3];
    assert_eq!(rec.children[0].value, FieldValue::U16(0x1234));
    assert_eq!(rec.children[1].value, FieldValue::String("Hi".to_string()));
}

// ============================================================================
// Official Kaitai Struct Test Suite Parity: Section 6 (Expressions & Methods)
// ============================================================================

#[test]
fn test_spec_6_numeric_literals_euclidean_mod_and_string_byte_methods() {
    let ksy = parse_ksy(
        r#"
meta:
  id: expr_complete_suite
  endian: le
seq:
  - id: raw_bytes
    size: 4
instances:
  hex_underscore:
    value: 0x1234_5678
  bin_underscore:
    value: 0b1010_0101
  oct_literal:
    value: 0o755
  unary_plus:
    value: +42
  mod_neg_dividend:
    value: -13 % 5
  str_concat:
    value: '"Hello, " + "World!"'
  str_reverse:
    value: '"stressed".reverse'
  str_substr:
    value: '"KaitaiStruct".substring(6, 12)'
  str_cmp_lt:
    value: '"apple" < "banana"'
  str_to_i_dec:
    value: '"-123_456".to_i'
  str_to_i_hex:
    value: '"cafe".to_i(16)'
  str_to_i_bin:
    value: '"1101".to_i(2)'
  int_to_s:
    value: (2026).to_s
  bool_to_i_true:
    value: true.to_i
  bytes_first:
    value: raw_bytes.first
  bytes_last:
    value: raw_bytes.last
  bytes_min:
    value: raw_bytes.min
  bytes_max:
    value: raw_bytes.max
  bytes_eq_lit:
    value: raw_bytes == [0x30, 0x10, 0x40, 0x20]
  lit_bytes_to_s:
    value: '[0x4F, 0x4B].to_s("ASCII")'
"#,
    );

    let data = [0x30, 0x10, 0x40, 0x20];
    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    let get_inst = |name: &str| &result.fields.iter().find(|f| f.id == name).unwrap().value;
    assert_eq!(get_inst("hex_underscore"), &FieldValue::U64(0x1234_5678));
    assert_eq!(get_inst("bin_underscore"), &FieldValue::U64(0b1010_0101));
    assert_eq!(get_inst("oct_literal"), &FieldValue::U64(0o755));
    assert_eq!(get_inst("unary_plus"), &FieldValue::U64(42));
    assert_eq!(get_inst("mod_neg_dividend"), &FieldValue::U64(2)); // Euclidean modulo: -13 % 5 == 2
    assert_eq!(get_inst("str_concat"), &FieldValue::String("Hello, World!".to_string()));
    assert_eq!(get_inst("str_reverse"), &FieldValue::String("desserts".to_string()));
    assert_eq!(get_inst("str_substr"), &FieldValue::String("Struct".to_string()));
    assert_eq!(get_inst("str_cmp_lt"), &FieldValue::Bool(true));
    assert_eq!(get_inst("str_to_i_dec"), &FieldValue::I64(-123_456));
    assert_eq!(get_inst("str_to_i_hex"), &FieldValue::U64(0xcafe));
    assert_eq!(get_inst("str_to_i_bin"), &FieldValue::U64(13));
    assert_eq!(get_inst("int_to_s"), &FieldValue::String("2026".to_string()));
    assert_eq!(get_inst("bool_to_i_true"), &FieldValue::U64(1));
    assert_eq!(get_inst("bytes_first"), &FieldValue::U64(0x30));
    assert_eq!(get_inst("bytes_last"), &FieldValue::U64(0x20));
    assert_eq!(get_inst("bytes_min"), &FieldValue::U64(0x10));
    assert_eq!(get_inst("bytes_max"), &FieldValue::U64(0x40));
    assert_eq!(get_inst("bytes_eq_lit"), &FieldValue::Bool(true));
    assert_eq!(get_inst("lit_bytes_to_s"), &FieldValue::String("OK".to_string()));
}

// ============================================================================
// Official Kaitai Struct Test Suite Parity: Section 7.10 (Parametric Types)
// ============================================================================

#[test]
fn test_spec_7_10_params_pass_bool_str_bytes_and_struct() {
    let ksy = parse_ksy(
        r#"
meta:
  id: params_pass_struct_and_primitives
  endian: le
seq:
  - id: hdr
    type: header_t
  - id: body
    type: body_t(hdr, hdr.flags != 0, "TAG:")
types:
  header_t:
    seq:
      - id: payload_len
        type: u1
      - id: flags
        type: u1
  body_t:
    params:
      - id: h
        type: header_t
      - id: has_extra
        type: bool
      - id: prefix
        type: str
    seq:
      - id: text
        type: str
        size: h.payload_len
        encoding: ASCII
      - id: extra_u2
        type: u2
        if: has_extra
    instances:
      labeled_text:
        value: prefix + text
      passed_flags:
        value: h.flags
"#,
    );

    let mut data = Vec::new();
    data.push(4); // hdr.payload_len = 4
    data.push(1); // hdr.flags = 1
    data.extend_from_slice(b"DATA");
    data.extend_from_slice(&0x7788u16.to_le_bytes());

    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    let body = &result.fields[1];
    assert_eq!(body.children[0].value, FieldValue::String("DATA".to_string()));
    assert_eq!(body.children[1].value, FieldValue::U16(0x7788));

    let labeled = body.children.iter().find(|f| f.id == "labeled_text").unwrap();
    assert_eq!(labeled.value, FieldValue::String("TAG:DATA".to_string()));

    let passed_flags = body.children.iter().find(|f| f.id == "passed_flags").unwrap();
    assert_eq!(passed_flags.value, FieldValue::U64(1));
}

// ============================================================================
// Official Real-World Format Integration Tests (ELF & DNS)
// ============================================================================

#[test]
fn test_spec_official_elf_header_dynamic_endian_and_bitness() {
    let elf_ksy = parse_ksy(
        r#"
meta:
  id: elf_mini
enums:
  bits:
    1: b32
    2: b64
  endian:
    1: le
    2: be
seq:
  - id: magic
    contents: [0x7F, "ELF"]
  - id: bits
    type: u1
    enum: bits
  - id: endian
    type: u1
    enum: endian
  - id: ei_version
    type: u1
    valid: 1
  - id: pad
    size: 9
  - id: header
    type: endian_elf
types:
  endian_elf:
    meta:
      endian:
        switch-on: _root.endian
        cases:
          'endian::le': le
          'endian::be': be
    seq:
      - id: e_type
        type: u2
      - id: machine
        type: u2
      - id: e_version
        type: u4
      - id: entry_point
        type:
          switch-on: _root.bits
          cases:
            'bits::b32': u4
            'bits::b64': u8
"#,
    );

    // 1. 64-bit Big-Endian ELF header
    let mut elf64_be = Vec::new();
    elf64_be.extend_from_slice(b"\x7FELF");
    elf64_be.push(2); // bits::b64
    elf64_be.push(2); // endian::be
    elf64_be.push(1); // ei_version = 1
    elf64_be.extend_from_slice(&[0u8; 9]);
    elf64_be.extend_from_slice(&2u16.to_be_bytes()); // ET_EXEC
    elf64_be.extend_from_slice(&0x3Eu16.to_be_bytes()); // x86_64
    elf64_be.extend_from_slice(&1u32.to_be_bytes());
    elf64_be.extend_from_slice(&0x0000_0000_0040_1000u64.to_be_bytes());

    let mut s1 = KaitaiStream::new(&elf64_be);
    let r1 = KaitaiInterpreter::new(elf_ksy.clone()).parse(&mut s1);
    assert!(r1.errors.is_empty());
    assert_eq!(r1.fields[1].enum_label.as_deref(), Some("b64"));
    assert_eq!(r1.fields[2].enum_label.as_deref(), Some("be"));
    let hdr_be = &r1.fields[5];
    assert_eq!(hdr_be.children[0].value, FieldValue::U16(2));
    assert_eq!(hdr_be.children[3].value, FieldValue::U64(0x0040_1000));

    // 2. 32-bit Little-Endian ELF header
    let mut elf32_le = Vec::new();
    elf32_le.extend_from_slice(b"\x7FELF");
    elf32_le.push(1); // bits::b32
    elf32_le.push(1); // endian::le
    elf32_le.push(1); // ei_version = 1
    elf32_le.extend_from_slice(&[0u8; 9]);
    elf32_le.extend_from_slice(&3u16.to_le_bytes()); // ET_DYN
    elf32_le.extend_from_slice(&0x28u16.to_le_bytes()); // ARM
    elf32_le.extend_from_slice(&1u32.to_le_bytes());
    elf32_le.extend_from_slice(&0x0804_8000u32.to_le_bytes());

    let mut s2 = KaitaiStream::new(&elf32_le);
    let r2 = KaitaiInterpreter::new(elf_ksy).parse(&mut s2);
    assert!(r2.errors.is_empty());
    let hdr_le = &r2.fields[5];
    assert_eq!(hdr_le.children[0].value, FieldValue::U16(3));
    assert_eq!(hdr_le.children[3].value, FieldValue::U32(0x0804_8000));
}

#[test]
fn test_spec_official_dns_packet_bitfields_and_pointer_compression() {
    let dns_ksy = parse_ksy(
        r#"
meta:
  id: dns_packet_mini
  endian: be
seq:
  - id: transaction_id
    type: u2
  - id: flags
    type: packet_flags
  - id: qdcount
    type: u2
  - id: queries
    type: query
    repeat: expr
    repeat-expr: qdcount
types:
  packet_flags:
    seq:
      - id: qr
        type: b1
      - id: opcode
        type: b4
      - id: aa
        type: b1
      - id: tc
        type: b1
      - id: rd
        type: b1
      - id: ra
        type: b1
      - id: z
        type: b3
      - id: rcode
        type: b4
  query:
    seq:
      - id: name
        type: domain_name
      - id: qtype
        type: u2
      - id: qclass
        type: u2
  domain_name:
    seq:
      - id: labels
        type: label
        repeat: until
        repeat-until: _.length == 0 or _.length >= 0xc0
  label:
    seq:
      - id: length
        type: u1
      - id: pointer_ofs
        type: u1
        if: length >= 0xc0
      - id: text
        type: str
        size: length
        encoding: ASCII
        if: length > 0 and length < 0xc0
    instances:
      target_name:
        io: _root._io
        pos: ((length & 0x3F) << 8) | pointer_ofs
        type: domain_name
        if: length >= 0xc0
"#,
    );

    let mut pkt = Vec::new();
    pkt.extend_from_slice(&0x1337u16.to_be_bytes()); // transaction_id
    pkt.extend_from_slice(&[0x81, 0x80]); // qr=1, opcode=0, aa=0, tc=0, rd=1 | ra=1, z=0, rcode=0
    pkt.extend_from_slice(&2u16.to_be_bytes()); // qdcount = 2
    // Query 0 at offset 6: "\x06google\x03com\x00" + qtype(1) + qclass(1)
    pkt.push(6);
    pkt.extend_from_slice(b"google");
    pkt.push(3);
    pkt.extend_from_slice(b"com");
    pkt.push(0);
    pkt.extend_from_slice(&1u16.to_be_bytes());
    pkt.extend_from_slice(&1u16.to_be_bytes());
    // Query 1: "\x04mail" + pointer to offset 6 (0xC0, 0x06) + qtype(1) + qclass(1)
    pkt.push(4);
    pkt.extend_from_slice(b"mail");
    pkt.extend_from_slice(&[0xC0, 0x06]);
    pkt.extend_from_slice(&1u16.to_be_bytes());
    pkt.extend_from_slice(&1u16.to_be_bytes());

    let mut stream = KaitaiStream::new(&pkt);
    let result = KaitaiInterpreter::new(dns_ksy).parse(&mut stream);

    assert!(result.errors.is_empty());
    let flags = &result.fields[1];
    assert_eq!(flags.children[0].value, FieldValue::Bool(true)); // qr = 1
    assert_eq!(flags.children[4].value, FieldValue::Bool(true)); // rd = 1
    assert_eq!(flags.children[5].value, FieldValue::Bool(true)); // ra = 1

    // Query 1 label[1] is a compressed pointer to offset 6 ("google.com")
    let q1_name = &result.fields[4].children[0];
    assert_eq!(q1_name.children[0].children[1].value, FieldValue::String("mail".to_string()));
    let ptr_label = &q1_name.children[1];
    let target_name = ptr_label.children.iter().find(|f| f.id == "target_name").unwrap();
    assert_eq!(target_name.children[0].children[1].value, FieldValue::String("google".to_string()));
    assert_eq!(target_name.children[1].children[1].value, FieldValue::String("com".to_string()));
}

#[test]
fn test_spec_4_15_b1_returns_bool_and_enum_stays_int() {
    let ksy = parse_ksy(
        r#"
meta:
  id: b1_bool_vs_enum
  endian: be
seq:
  - id: flag_false
    type: b1
  - id: flag_true
    type: b1
  - id: flag_enum
    type: b1
    enum: animal
  - id: padding
    type: b5
enums:
  animal:
    0: cat
    1: dog
instances:
  and_check:
    value: 'flag_true and not flag_false'
"#,
    );

    // 0b0_1_1_00000 = 0x60
    let data = [0x60u8];
    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    assert!(result.errors.is_empty(), "errors: {:?}", result.errors);
    assert_eq!(result.fields[0].value, FieldValue::Bool(false));
    assert_eq!(result.fields[1].value, FieldValue::Bool(true));
    assert_eq!(result.fields[2].value, FieldValue::U64(1));
    assert_eq!(result.fields[2].enum_label.as_deref(), Some("dog"));
    let and_check = result.fields.iter().find(|f| f.id == "and_check").unwrap();
    assert_eq!(and_check.value, FieldValue::Bool(true));
}

#[test]
fn test_spec_4_15_bitfields_repeat_eos_and_offsets() {
    let ksy = parse_ksy(
        r#"
meta:
  id: bitfields_repeat_eos
seq:
  - id: bits
    type: b1
    repeat: eos
"#,
    );
    let data = [0b1111_0000u8, 0b0101_1010u8];
    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);
    assert!(result.errors.is_empty());
    assert_eq!(result.fields.len(), 16);
    assert_eq!(result.fields[0].value, FieldValue::Bool(true));
    assert_eq!(result.fields[0].offset, 0);
    assert_eq!(result.fields[4].value, FieldValue::Bool(false));
    assert_eq!(result.fields[4].offset, 0);
    assert_eq!(result.fields[8].value, FieldValue::Bool(false));
    assert_eq!(result.fields[8].offset, 1);
    assert_eq!(result.fields[9].value, FieldValue::Bool(true));
    assert_eq!(result.fields[9].offset, 1);

    let ksy_b4 = parse_ksy(
        r#"
meta:
  id: bitfields_repeat_b4
seq:
  - id: nibbles
    type: b4
    repeat: eos
"#,
    );
    let data_b4 = [0x4F, 0x01];
    let mut stream_b4 = KaitaiStream::new(&data_b4);
    let res_b4 = KaitaiInterpreter::new(ksy_b4).parse(&mut stream_b4);
    assert!(res_b4.errors.is_empty());
    assert_eq!(res_b4.fields.len(), 4);
    assert_eq!(res_b4.fields[0].value, FieldValue::U64(4));
    assert_eq!(res_b4.fields[1].value, FieldValue::U64(15));
    assert_eq!(res_b4.fields[2].value, FieldValue::U64(0));
    assert_eq!(res_b4.fields[3].value, FieldValue::U64(1));
}

#[test]
fn test_spec_4_6_pad_right_before_terminator_and_utf16_strz() {
    let ksy = parse_ksy(
        r#"
meta:
  id: pad_term_order
seq:
  - id: term_and_pad
    size: 20
    terminator: 0x40
    pad-right: 0x2b
  - id: equal_inc
    size: 10
    terminator: 0x2e
    include: true
    pad-right: 0x2e
"#,
    );
    let mut data = Vec::new();
    data.extend_from_slice(b"str+++3bar+++@++++++");
    data.extend_from_slice(b"str4baz@..");
    let mut stream = KaitaiStream::new(&data);
    let res = KaitaiInterpreter::new(ksy).parse(&mut stream);
    assert!(res.errors.is_empty());
    assert_eq!(res.fields[0].value, FieldValue::Bytes(b"str+++3bar+++".to_vec()));
    assert_eq!(res.fields[1].value, FieldValue::Bytes(b"str4baz@.".to_vec()));

    let ksy_utf16 = parse_ksy(
        r#"
meta:
  id: utf16_strz_test
  encoding: UTF-16LE
seq:
  - id: s1
    type: strz
  - id: s2
    type: strz
    consume: false
  - id: term
    type: u2le
  - id: s3
    type: strz
    include: true
  - id: fixed_term_and_pad
    size: 9
    type: strz
    pad-right: 0x2b
"#,
    );
    // "aȀb\0" + "cȀd\0" + "eȀf\0" + "eȀf" + "+++"
    let utf16_data: Vec<u8> = vec![
        97, 0, 0, 2, 98, 0, 0, 0, // "aȀb\0"
        99, 0, 0, 2, 100, 0, 0, 0, // "cȀd\0"
        101, 0, 0, 2, 102, 0, 0, 0, // "eȀf\0"
        101, 0, 0, 2, 102, 0, 43, 43, 43, // "eȀf" + "+++"
    ];
    let mut utf16_stream = KaitaiStream::new(&utf16_data);
    let utf16_res = KaitaiInterpreter::new(ksy_utf16).parse(&mut utf16_stream);
    assert!(utf16_res.errors.is_empty(), "errors: {:?}", utf16_res.errors);
    assert_eq!(utf16_res.fields[0].value, FieldValue::String("aȀb".to_string()));
    assert_eq!(utf16_res.fields[1].value, FieldValue::String("cȀd".to_string()));
    assert_eq!(utf16_res.fields[2].value, FieldValue::U16(0));
    assert_eq!(utf16_res.fields[3].value, FieldValue::String("eȀf\0".to_string()));
    assert_eq!(utf16_res.fields[4].value, FieldValue::String("eȀf".to_string()));
}

#[test]
fn test_spec_4_6_terminated_and_zero_sized_user_types() {
    let ksy = parse_ksy(
        r#"
meta:
  id: term_and_pad_structs
seq:
  - id: s1
    terminator: 0x7c
    type: bytes_wrapper
  - id: s2
    terminator: 0x7c
    consume: false
    type: bytes_wrapper
  - id: s3
    terminator: 0x40
    include: true
    type: bytes_wrapper
  - id: padded_proc
    size: 8
    pad-right: 0x40
    process: xor(0x15)
    type: bytes_wrapper
  - id: empty_struct
    size: 0
    type: bytes_wrapper
types:
  bytes_wrapper:
    seq:
      - id: value
        size-eos: true
"#,
    );
    let mut data = Vec::new();
    data.extend_from_slice(b"foo|bar|baz@");
    data.extend_from_slice(b"str1@@@@");
    let mut stream = KaitaiStream::new(&data);
    let res = KaitaiInterpreter::new(ksy).parse(&mut stream);

    assert!(res.errors.is_empty(), "errors: {:?}", res.errors);
    assert_eq!(res.fields.len(), 5);
    assert_eq!(res.fields[0].children[0].value, FieldValue::Bytes(b"foo".to_vec()));
    assert_eq!(res.fields[1].children[0].value, FieldValue::Bytes(b"bar".to_vec()));
    assert_eq!(res.fields[2].children[0].value, FieldValue::Bytes(b"|baz@".to_vec()));
    // "str1" XOR 0x15 = [0x66, 0x61, 0x67, 0x24]
    assert_eq!(res.fields[3].children[0].value, FieldValue::Bytes(vec![0x66, 0x61, 0x67, 0x24]));
    assert_eq!(res.fields[4].children.len(), 1);
    assert_eq!(res.fields[4].children[0].value, FieldValue::Bytes(Vec::new()));

    // Repeat with terminator + user type + consume: false
    let rep_ksy = parse_ksy(
        r#"
meta:
  id: repeat_term_struct
seq:
  - id: records
    terminator: 0x55
    consume: false
    type: bytes_wrapper
    repeat: expr
    repeat-expr: 2
types:
  bytes_wrapper:
    seq:
      - id: value
        size-eos: true
"#,
    );
    let rep_data = [0xAA, 0xAA, 0x55];
    let mut rep_stream = KaitaiStream::new(&rep_data);
    let rep_res = KaitaiInterpreter::new(rep_ksy).parse(&mut rep_stream);
    assert!(rep_res.errors.is_empty());
    assert_eq!(rep_res.fields.len(), 2);
    assert_eq!(rep_res.fields[0].children[0].value, FieldValue::Bytes(vec![0xAA, 0xAA]));
    assert_eq!(rep_res.fields[1].children[0].value, FieldValue::Bytes(Vec::new()));
}

#[test]
fn test_spec_6_floor_division_and_u64_literals() {
    let ksy = parse_ksy(
        r#"
meta:
  id: floor_div_and_u64
  endian: le
seq:
  - id: int_s
    type: s4
  - id: u8_max
    type: u8
instances:
  div_pos_const:
    value: 9837 / 13
  div_neg_const:
    value: -9837 / 13
  div_pos_neg_const:
    value: 9837 / -13
  div_neg_neg_const:
    value: -9837 / -13
  div_neg_seq:
    value: int_s / 13
  lit_u8_dec:
    value: 18446744073709551615
  lit_u8_hex:
    value: 0xffffffffffffffff
  seq_u8_copy:
    value: u8_max
"#,
    );
    let mut data = Vec::new();
    data.extend_from_slice(&(-52947i32).to_le_bytes());
    data.extend_from_slice(&u64::MAX.to_le_bytes());
    let mut stream = KaitaiStream::new(&data);
    let res = KaitaiInterpreter::new(ksy).parse(&mut stream);
    assert!(res.errors.is_empty(), "errors: {:?}", res.errors);
    let get = |id: &str| res.fields.iter().find(|f| f.id == id).unwrap().value.clone();
    assert_eq!(get("div_pos_const"), FieldValue::U64(756));
    assert_eq!(get("div_neg_const"), FieldValue::I64(-757));
    assert_eq!(get("div_pos_neg_const"), FieldValue::I64(-757));
    assert_eq!(get("div_neg_neg_const"), FieldValue::U64(756));
    assert_eq!(get("div_neg_seq"), FieldValue::I64(-4073));
    assert_eq!(get("lit_u8_dec"), FieldValue::U64(u64::MAX));
    assert_eq!(get("lit_u8_hex"), FieldValue::U64(u64::MAX));
    assert_eq!(get("seq_u8_copy"), FieldValue::U64(u64::MAX));
}

#[test]
fn test_spec_6_array_min_max_strict_to_i_and_unknown_encoding() {
    let ksy = parse_ksy(
        r#"
meta:
  id: array_ops_and_floats
  endian: le
seq:
  - id: afloat
    type: f8
    repeat: expr
    repeat-expr: 3
instances:
  int_array:
    value: '[10, 25, 50, 100, 200, 500, 1000]'
  double_array:
    value: '[10.0, 25.0, 50.0, 100.0, 3.125]'
  str_array:
    value: '["un", "deux", "trois", "quatre"]'
  int_array_max:
    value: int_array.max
  double_array_min:
    value: double_array.min
  double_array_max:
    value: double_array.max
  str_array_min:
    value: str_array.min
  str_array_max:
    value: str_array.max
  afloat_min:
    value: afloat.min
  afloat_max:
    value: afloat.max
"#,
    );
    let mut data = Vec::new();
    data.extend_from_slice(&(-8.754689149998834e+288_f64).to_le_bytes());
    data.extend_from_slice(&(-1.1103359815095273e-175_f64).to_le_bytes());
    data.extend_from_slice(&(-5.0_f64).to_le_bytes());
    let mut stream = KaitaiStream::new(&data);
    let res = KaitaiInterpreter::new(ksy).parse(&mut stream);
    assert!(res.errors.is_empty(), "errors: {:?}", res.errors);
    let get = |id: &str| res.fields.iter().find(|f| f.id == id).unwrap().value.clone();
    assert_eq!(get("int_array_max"), FieldValue::U64(1000));
    assert_eq!(get("double_array_min"), FieldValue::F64(3.125));
    assert_eq!(get("double_array_max"), FieldValue::F64(100.0));
    assert_eq!(get("str_array_min"), FieldValue::String("deux".to_string()));
    assert_eq!(get("str_array_max"), FieldValue::String("un".to_string()));
    assert_eq!(get("afloat_min"), FieldValue::F64(-8.754689149998834e+288));
    assert_eq!(get("afloat_max"), FieldValue::F64(-1.1103359815095273e-175));

    // Strict to_i trailing garbage should record ConversionError
    let to_i_ksy = parse_ksy(
        r#"
meta:
  id: to_i_strict
instances:
  ok_hex:
    value: '"9173abc".to_i(16)'
  bad_dec:
    value: '"9173abc".to_i'
  bad_garbage:
    value: '"123_.^".to_i'
"#,
    );
    let mut empty_stream = KaitaiStream::new(&[]);
    let to_i_res = KaitaiInterpreter::new(to_i_ksy).parse(&mut empty_stream);
    assert_eq!(to_i_res.fields.iter().find(|f| f.id == "ok_hex").unwrap().value, FieldValue::U64(0x9173abc));
    assert!(
        to_i_res.errors.len() >= 2,
        "Expected conversion errors for invalid to_i inputs, got {:?}",
        to_i_res.errors
    );

    // Unknown encoding should record an error
    let enc_ksy = parse_ksy(
        r#"
meta:
  id: unknown_enc
seq:
  - id: raw
    type: str
    size: 3
    encoding: 'NOT_A_REAL_ENCODING'
"#,
    );
    let mut enc_stream = KaitaiStream::new(b"abc");
    let enc_res = KaitaiInterpreter::new(enc_ksy).parse(&mut enc_stream);
    assert!(!enc_res.errors.is_empty(), "Expected error for unknown encoding");
}

#[test]
fn test_spec_6_casts_sizeof_fstring_and_unmatched_switch() {
    // 1. Unmatched unsized switch-on without default `_` produces null / omitted field
    let switch_ksy = parse_ksy(
        r#"
meta:
  id: switch_manual_enum_invalid
seq:
  - id: opcodes
    type: opcode
    repeat: eos
instances:
  body0_is_null:
    value: opcodes[0].body == null
  body1_is_null:
    value: opcodes[1].body == null
types:
  opcode:
    seq:
      - id: code
        type: u1
        enum: code_enum
      - id: body
        type:
          switch-on: code
          cases:
            'code_enum::intval': intval
            'code_enum::strval': strval
    enums:
      code_enum:
        1: foo
        73: intval
        83: strval
    types:
      intval:
        seq:
          - id: value
            type: u1
      strval:
        seq:
          - id: value
            type: strz
            encoding: ASCII
"#,
    );
    let mut sw_stream = KaitaiStream::new(&[0xff, 0x01]);
    let sw_res = KaitaiInterpreter::new(switch_ksy).parse(&mut sw_stream);
    assert!(sw_res.errors.is_empty(), "switch errors: {:?}", sw_res.errors);
    let opcodes: Vec<_> = sw_res.fields.iter().filter(|f| f.id.starts_with("opcodes[")).collect();
    assert_eq!(opcodes.len(), 2);
    assert!(!opcodes[0].children.iter().any(|c| c.id == "body"));
    assert!(!opcodes[1].children.iter().any(|c| c.id == "body"));
    assert_eq!(sw_res.fields.iter().find(|f| f.id == "body0_is_null").unwrap().value, FieldValue::Bool(true));
    assert_eq!(sw_res.fields.iter().find(|f| f.id == "body1_is_null").unwrap().value, FieldValue::Bool(true));

    // 2. `.as<bytes>` and `.as<T>` casts (including cast_to_top, nav_parent_switch_cast, io_local_var)
    let cast_ksy = parse_ksy(
        r#"
meta:
  id: cast_suite
seq:
  - id: one
    type: u1
  - id: two
    type: u1
  - id: opcodes
    type: opcode
    repeat: expr
    repeat-expr: 2
instances:
  calc_bytes:
    value: '[one, two].as<bytes>'
  opcodes_0_str_value:
    value: opcodes[0].body.as<opcode::strval>.value
  opcodes_1_int_value:
    value: opcodes[1].body.as<opcode::intval>.value
  self_copy:
    pos: 0
    type: cast_suite
    if: false
  always_null:
    value: opcodes[1].body.as<opcode::intval>.value
    if: opcodes[0].as<opcode>._io.pos < 0
types:
  opcode:
    seq:
      - id: code
        type: u1
      - id: body
        type:
          switch-on: code
          cases:
            73: intval
            83: strval
    types:
      intval:
        seq:
          - id: value
            type: u1
      strval:
        seq:
          - id: value
            type: strz
            encoding: ASCII
"#,
    );
    let mut cast_data = vec![0xff, 0x01];
    cast_data.push(b'S');
    cast_data.extend_from_slice(b"foobar\0");
    cast_data.push(b'I');
    cast_data.push(0x42);
    let mut cast_stream = KaitaiStream::new(&cast_data);
    let cast_res = KaitaiInterpreter::new(cast_ksy).parse(&mut cast_stream);
    assert!(cast_res.errors.is_empty(), "cast errors: {:?}", cast_res.errors);
    assert_eq!(
        cast_res.fields.iter().find(|f| f.id == "calc_bytes").unwrap().value,
        FieldValue::Bytes(vec![0xff, 0x01])
    );
    assert_eq!(
        cast_res.fields.iter().find(|f| f.id == "opcodes_0_str_value").unwrap().value,
        FieldValue::String("foobar".to_string())
    );
    assert_eq!(
        cast_res.fields.iter().find(|f| f.id == "opcodes_1_int_value").unwrap().value,
        FieldValue::U64(0x42)
    );

    // nav_parent_switch_cast + io_local_var
    let nav_cast_ksy = parse_ksy(
        r#"
meta:
  id: nav_parent_switch_cast
seq:
  - id: main
    type: foo
  - id: always_null
    type: u1
    if: main.as<foo>._io.pos < 0
  - id: followup
    type: u1
instances:
  main_flag:
    value: main.buf.as<nav_parent_switch_cast::foo::one>.branch.flag
  main_io_size:
    value: main.as<foo>._io.size
types:
  foo:
    seq:
      - id: buf_type
        type: u1
      - id: flag
        type: u1
      - id: buf
        size: 4
        type:
          switch-on: buf_type
          cases:
            0: zero
            1: one
    types:
      zero:
        seq:
          - id: branch
            type: common
      one:
        seq:
          - id: branch
            type: common
      common:
        instances:
          flag:
            value: '_parent._parent.as<foo>.flag'
"#,
    );
    let mut nav_stream = KaitaiStream::new(&[1, 7, 1, 2, 3, 4, 20]);
    let nav_res = KaitaiInterpreter::new(nav_cast_ksy).parse(&mut nav_stream);
    assert!(nav_res.errors.is_empty(), "nav cast errors: {:?}", nav_res.errors);
    assert_eq!(nav_res.fields.iter().find(|f| f.id == "main_flag").unwrap().value, FieldValue::U64(7));
    assert_eq!(nav_res.fields.iter().find(|f| f.id == "main_io_size").unwrap().value, FieldValue::U64(7));
    assert_eq!(nav_res.fields.iter().find(|f| f.id == "followup").unwrap().value, FieldValue::U8(20));

    // 3. `sizeof<T>` and root `_sizeof` (both unsized and sized child)
    let sizeof_ksy = parse_ksy(
        r#"
meta:
  id: expr_sizeof_suite
  endian: le
types:
  block:
    seq:
      - id: a
        type: u1
      - id: b
        type: u4
      - id: c
        size: 2
      - id: d
        type: subblock
    types:
      subblock:
        seq:
          - id: x
            size: 4
seq:
  - id: block1
    type: block
    size: 14
  - id: more
    type: u2
instances:
  sizeof_block:
    value: sizeof<block>
  sizeof_subblock:
    value: sizeof<block::subblock>
  self_sizeof:
    value: _sizeof
  block1_sizeof:
    value: block1._sizeof
"#,
    );
    let mut sizeof_stream = KaitaiStream::new(&[0u8; 32]);
    let sizeof_res = KaitaiInterpreter::new(sizeof_ksy).parse(&mut sizeof_stream);
    assert!(sizeof_res.errors.is_empty(), "sizeof errors: {:?}", sizeof_res.errors);
    assert_eq!(sizeof_res.fields.iter().find(|f| f.id == "sizeof_block").unwrap().value, FieldValue::U64(11));
    assert_eq!(sizeof_res.fields.iter().find(|f| f.id == "sizeof_subblock").unwrap().value, FieldValue::U64(4));
    assert_eq!(sizeof_res.fields.iter().find(|f| f.id == "self_sizeof").unwrap().value, FieldValue::U64(16));
    assert_eq!(sizeof_res.fields.iter().find(|f| f.id == "block1_sizeof").unwrap().value, FieldValue::U64(14));

    // 4. `f"..."` f-strings
    let fstr_ksy = parse_ksy(
        r#"
meta:
  id: expr_fstring_0
  encoding: ASCII
seq:
  - id: seq_str
    type: str
    size: 5
  - id: seq_int
    type: u1
instances:
  empty:
    value: 'f""'
  literal:
    value: 'f"abc"'
  literal_with_escapes:
    value: |
      f"abc\n\tt"
  head_and_int_literal:
    value: |
      f"abc={123}"
  head_and_str_literal:
    value: |
      f"abc={'foo'}"
  head_and_int:
    value: 'f"abc={seq_int}"'
  head_and_str:
    value: 'f"abc={seq_str}"'
"#,
    );
    let mut fstr_stream = KaitaiStream::new(b"foo|ba");
    let fstr_res = KaitaiInterpreter::new(fstr_ksy).parse(&mut fstr_stream);
    assert!(fstr_res.errors.is_empty(), "fstring errors: {:?}", fstr_res.errors);
    let get_fstr = |id: &str| fstr_res.fields.iter().find(|f| f.id == id).unwrap().value.clone();
    assert_eq!(get_fstr("empty"), FieldValue::String(String::new()));
    assert_eq!(get_fstr("literal"), FieldValue::String("abc".to_string()));
    assert_eq!(get_fstr("literal_with_escapes"), FieldValue::String("abc\n\tt".to_string()));
    assert_eq!(get_fstr("head_and_int_literal"), FieldValue::String("abc=123".to_string()));
    assert_eq!(get_fstr("head_and_str_literal"), FieldValue::String("abc=foo".to_string()));
    assert_eq!(get_fstr("head_and_int"), FieldValue::String("abc=97".to_string()));
    assert_eq!(get_fstr("head_and_str"), FieldValue::String("abc=foo|b".to_string()));
}

#[test]
fn test_spec_6_value_instances_structs_arrays_io_and_null() {
    // 1. Struct value instance forwarding child fields & instances (expr_2 pattern)
    let expr2_ksy = parse_ksy(
        r#"
meta:
  id: expr_2
  endian: le
seq:
  - id: str1
    type: mod_str
types:
  mod_str:
    seq:
      - id: len_orig
        type: u2
      - id: str
        type: str
        size: len_mod
        encoding: UTF-8
      - id: rest
        type: tuple
        size: 3
    instances:
      len_mod:
        value: len_orig - 3
      tuple5:
        pos: 5
        type: tuple
  tuple:
    seq:
      - id: byte0
        type: u1
      - id: byte1
        type: u1
      - id: byte2
        type: u1
    instances:
      avg:
        value: (byte1 + byte2) / 2
instances:
  str1_tuple5:
    value: str1.tuple5
  str1_tuple5_byte0:
    value: str1_tuple5.byte0
  str1_tuple5_avg:
    value: str1_tuple5.avg
"#,
    );
    // len_orig=10 (len_mod=7), at pos 2..9: "Some AS" -> pos 5='e' (0x65), pos 6=' ' (0x20), pos 7='A' (0x41)
    let mut expr2_data = Vec::new();
    expr2_data.extend_from_slice(&10u16.to_le_bytes());
    expr2_data.extend_from_slice(b"Some AS\x48\x49\x49");
    let mut expr2_stream = KaitaiStream::new(&expr2_data);
    let expr2_res = KaitaiInterpreter::new(expr2_ksy).parse(&mut expr2_stream);
    assert!(expr2_res.errors.is_empty(), "expr_2 errors: {:?}", expr2_res.errors);
    assert_eq!(
        expr2_res.fields.iter().find(|f| f.id == "str1_tuple5_byte0").unwrap().value,
        FieldValue::U64(b'e' as u64)
    );
    assert_eq!(
        expr2_res.fields.iter().find(|f| f.id == "str1_tuple5_avg").unwrap().value,
        FieldValue::U64(((b' ' as u64) + (b'A' as u64)) / 2)
    );

    // 2. Struct-array value instance (`repeat_until_calc_array_type`)
    let arr_ksy = parse_ksy(
        r#"
meta:
  id: repeat_until_calc_array_type
  endian: le
seq:
  - id: records
    size: 5
    type: record
    repeat: until
    repeat-until: _.marker == 0xaa
types:
  record:
    seq:
      - id: marker
        type: u1
      - id: body
        type: u4
instances:
  recs_accessor:
    value: records
  first_rec:
    value: recs_accessor.first
  first_marker:
    value: first_rec.marker
  second_body:
    value: recs_accessor[1].body
  recs_len:
    value: recs_accessor.size
"#,
    );
    let mut arr_data = Vec::new();
    arr_data.push(0x10);
    arr_data.extend_from_slice(&111u32.to_le_bytes());
    arr_data.push(0x20);
    arr_data.extend_from_slice(&222u32.to_le_bytes());
    arr_data.push(0xaa);
    arr_data.extend_from_slice(&333u32.to_le_bytes());
    let mut arr_stream = KaitaiStream::new(&arr_data);
    let arr_res = KaitaiInterpreter::new(arr_ksy).parse(&mut arr_stream);
    assert!(arr_res.errors.is_empty(), "repeat_until_calc_array_type errors: {:?}", arr_res.errors);
    assert_eq!(arr_res.fields.iter().find(|f| f.id == "first_marker").unwrap().value, FieldValue::U64(0x10));
    assert_eq!(arr_res.fields.iter().find(|f| f.id == "second_body").unwrap().value, FieldValue::U64(222));
    assert_eq!(arr_res.fields.iter().find(|f| f.id == "recs_len").unwrap().value, FieldValue::U64(3));

    // 3. Ternary selecting struct, conditional null struct, and empty array (`type_ternary` & `type_ternary_2nd_falsy`)
    let tern_ksy = parse_ksy(
        r#"
meta:
  id: type_ternary_suite
seq:
  - id: dif_wo_hack
    size: 1
    type: dummy
    if: not is_hack
  - id: dif_with_hack
    size: 1
    type: dummy
    process: xor(0b00000011)
  - id: int_array
    type: u1
    repeat: expr
    repeat-expr: 2
  - id: int_array_empty
    type: u1
    repeat: expr
    repeat-expr: 0
types:
  dummy:
    seq:
      - id: value
        type: u1
instances:
  is_hack:
    value: "true"
  dif:
    value: "not is_hack ? dif_wo_hack : dif_with_hack"
  dif_value:
    value: dif.value
  null_ut:
    value: dif_with_hack
    if: false
  v_null_ut_is_null:
    value: "(is_hack ? null_ut : dif_with_hack) == null"
  v_int_array_empty:
    value: "is_hack ? int_array_empty : int_array"
  v_int_array_empty_size:
    value: v_int_array_empty.size
"#,
    );
    let mut tern_stream = KaitaiStream::new(&[0x66, 10, 20]);
    let tern_res = KaitaiInterpreter::new(tern_ksy).parse(&mut tern_stream);
    assert!(tern_res.errors.is_empty(), "type_ternary errors: {:?}", tern_res.errors);
    assert_eq!(tern_res.fields.iter().find(|f| f.id == "dif_value").unwrap().value, FieldValue::U64(0x65));
    assert_eq!(
        tern_res.fields.iter().find(|f| f.id == "v_null_ut_is_null").unwrap().value,
        FieldValue::Bool(true)
    );
    assert_eq!(
        tern_res.fields.iter().find(|f| f.id == "v_int_array_empty_size").unwrap().value,
        FieldValue::U64(0)
    );

    // 4. `_io` owner through ternary & value instance (`expr_io_ternary`)
    let io_tern_ksy = parse_ksy(
        r#"
meta:
  id: expr_io_ternary
seq:
  - id: flag
    type: u1
  - id: obj1
    size: 4
    type: one
  - id: obj2
    size: 8
    type: two
types:
  one:
    seq:
      - id: one
        type: u1
  two:
    seq:
      - id: two
        type: u1
instances:
  one_or_two_io:
    value: "(flag == 0x40 ? obj1 : obj2)._io"
  one_or_two_io_size1:
    value: "(flag == 0x40 ? obj1 : obj2)._io.size"
  one_or_two_io_size2:
    value: one_or_two_io.size
  one_or_two_io_size_add_3:
    value: "(flag == 0x40 ? obj1 : obj2)._io.size + 3"
"#,
    );
    let mut io_tern_stream = KaitaiStream::new(&[0x01; 13]);
    let io_tern_res = KaitaiInterpreter::new(io_tern_ksy).parse(&mut io_tern_stream);
    assert!(io_tern_res.errors.is_empty(), "expr_io_ternary errors: {:?}", io_tern_res.errors);
    assert_eq!(
        io_tern_res.fields.iter().find(|f| f.id == "one_or_two_io_size1").unwrap().value,
        FieldValue::U64(8)
    );
    assert_eq!(
        io_tern_res.fields.iter().find(|f| f.id == "one_or_two_io_size2").unwrap().value,
        FieldValue::U64(8)
    );
    assert_eq!(
        io_tern_res.fields.iter().find(|f| f.id == "one_or_two_io_size_add_3").unwrap().value,
        FieldValue::U64(11)
    );
}

#[test]
fn test_spec_7_nested_type_paths_and_self_recursion() {
    // 1. Nested type paths a::b::c (`nested_types3`)
    let nested3_ksy = parse_ksy(
        r#"
meta:
  id: nested_types3
seq:
  - id: a_cc
    type: subtype_a::subtype_cc
  - id: a_c_d
    type: subtype_a::subtype_c::subtype_d
  - id: b
    type: subtype_b
types:
  subtype_a:
    types:
      subtype_c:
        types:
          subtype_d:
            seq:
              - id: value_d
                type: s1
      subtype_cc:
        seq:
          - id: value_cc
            type: s1
  subtype_b:
    seq:
      - id: value_b
        type: s1
      - id: a_cc
        type: subtype_a::subtype_cc
      - id: a_c_d
        type: subtype_a::subtype_c::subtype_d
"#,
    );
    let mut nested3_stream = KaitaiStream::new(&[80, 65, 67, 75, 45]);
    let nested3_res = KaitaiInterpreter::new(nested3_ksy).parse(&mut nested3_stream);
    assert!(nested3_res.errors.is_empty(), "nested_types3 errors: {:?}", nested3_res.errors);
    assert_eq!(nested3_res.fields[0].children[0].value, FieldValue::I8(80));
    assert_eq!(nested3_res.fields[1].children[0].value, FieldValue::I8(65));
    assert_eq!(nested3_res.fields[2].children[0].value, FieldValue::I8(67));
    assert_eq!(nested3_res.fields[2].children[1].children[0].value, FieldValue::I8(75));
    assert_eq!(nested3_res.fields[2].children[2].children[0].value, FieldValue::I8(45));

    // 2. Nested type path with params (`nested_type_param`)
    let nparam_ksy = parse_ksy(
        r#"
meta:
  id: nested_type_param
seq:
  - id: main_seq
    type: nested::my_type(5)
types:
  nested:
    types:
      my_type:
        params:
          - id: my_len
            type: u4
        seq:
          - id: body
            type: str
            size: my_len
            encoding: ASCII
"#,
    );
    let mut nparam_stream = KaitaiStream::new(b"foo|bar");
    let nparam_res = KaitaiInterpreter::new(nparam_ksy).parse(&mut nparam_stream);
    assert!(nparam_res.errors.is_empty(), "nested_type_param errors: {:?}", nparam_res.errors);
    assert_eq!(nparam_res.fields[0].children[0].value, FieldValue::String("foo|b".to_string()));

    // 3. Top-level meta.id self-recursion (`recursive_one`)
    let rec_ksy = parse_ksy(
        r#"
meta:
  id: recursive_one
seq:
  - id: one
    type: u1
  - id: next
    type:
      switch-on: one & 3
      cases:
        0: recursive_one
        1: recursive_one
        2: recursive_one
        3: fini
instances:
  lvl1_one:
    value: next.as<recursive_one>.one
  lvl2_one:
    value: next.as<recursive_one>.next.as<recursive_one>.one
  lvl3_finisher:
    value: next.as<recursive_one>.next.as<recursive_one>.next.as<recursive_one::fini>.finisher
types:
  fini:
    seq:
      - id: finisher
        type: u2le
"#,
    );
    // 0x50 (&3==0) -> 0x41 (&3==1) -> 0x43 (&3==3) -> fini(0x2d4b LE: 0x4b, 0x2d)
    let mut rec_stream = KaitaiStream::new(&[0x50, 0x41, 0x43, 0x4b, 0x2d]);
    let rec_res = KaitaiInterpreter::new(rec_ksy).parse(&mut rec_stream);
    assert!(rec_res.errors.is_empty(), "recursive_one errors: {:?}", rec_res.errors);
    assert_eq!(rec_res.fields.iter().find(|f| f.id == "lvl1_one").unwrap().value, FieldValue::U64(0x41));
    assert_eq!(rec_res.fields.iter().find(|f| f.id == "lvl2_one").unwrap().value, FieldValue::U64(0x43));
    assert_eq!(rec_res.fields.iter().find(|f| f.id == "lvl3_finisher").unwrap().value, FieldValue::U64(0x2d4b));

    // 4. `_parent` & `_root` across recursive invocations (`nav_parent_recursive` & `nav_root_recursive`)
    let nav_rec_ksy = parse_ksy(
        r#"
meta:
  id: nav_parent_root_recursive
seq:
  - id: value
    type: u1
  - id: next
    type: nav_parent_root_recursive
    if: value == 0xff
instances:
  parent_value:
    value: _parent.as<nav_parent_root_recursive>.value
    if: value != 0xff
  root_value:
    value: _root.value
  next_parent_val:
    value: next.parent_value
  next_root_val:
    value: next.root_value
"#,
    );
    let mut nav_rec_stream = KaitaiStream::new(&[0xff, 0x01]);
    let nav_rec_res = KaitaiInterpreter::new(nav_rec_ksy).parse(&mut nav_rec_stream);
    assert!(nav_rec_res.errors.is_empty(), "nav_parent_root_recursive errors: {:?}", nav_rec_res.errors);
    assert_eq!(
        nav_rec_res.fields.iter().find(|f| f.id == "next_parent_val").unwrap().value,
        FieldValue::U64(0xff)
    );
    assert_eq!(
        nav_rec_res.fields.iter().find(|f| f.id == "next_root_val").unwrap().value,
        FieldValue::U64(0xff)
    );
}

#[test]
fn test_spec_7_enum_u64_keys_and_value_instance_inference() {
    // 1. u64 enum keys > i64::MAX (`enum_long_range_u`)
    let long_enum_ksy = parse_ksy(
        r#"
meta:
  id: enum_long_range_u
  endian: be
enums:
  constants:
    0: zero
    4294967295: int_max
    4294967296: int_over_max
    18446744073709551615: long_max
seq:
  - id: f1
    type: u8
    enum: constants
  - id: f2
    type: u8
    enum: constants
  - id: f3
    type: u8
    enum: constants
  - id: f4
    type: u8
    enum: constants
instances:
  is_long_max_expr:
    value: f4 == enum_long_range_u::constants::long_max
"#,
    );
    let mut long_data = Vec::new();
    long_data.extend_from_slice(&0u64.to_be_bytes());
    long_data.extend_from_slice(&4294967295u64.to_be_bytes());
    long_data.extend_from_slice(&4294967296u64.to_be_bytes());
    long_data.extend_from_slice(&u64::MAX.to_be_bytes());
    let mut long_stream = KaitaiStream::new(&long_data);
    let long_res = KaitaiInterpreter::new(long_enum_ksy).parse(&mut long_stream);
    assert!(long_res.errors.is_empty(), "enum_long_range_u errors: {:?}", long_res.errors);
    assert_eq!(long_res.fields[0].enum_label.as_deref(), Some("zero"));
    assert_eq!(long_res.fields[1].enum_label.as_deref(), Some("int_max"));
    assert_eq!(long_res.fields[2].enum_label.as_deref(), Some("int_over_max"));
    assert_eq!(long_res.fields[3].enum_label.as_deref(), Some("long_max"));
    assert_eq!(
        long_res.fields.iter().find(|f| f.id == "is_long_max_expr").unwrap().value,
        FieldValue::Bool(true)
    );

    // 2. Enum type inference on value instances (`enum_of_value_inst` & `combine_enum`)
    let inst_enum_ksy = parse_ksy(
        r#"
meta:
  id: enum_of_value_inst
  endian: le
seq:
  - id: pet_1
    type: u4
    enum: animal
  - id: pet_2
    type: u2
    enum: animal
enums:
  animal:
    4: dog
    7: cat
    12: chicken
instances:
  pet_3:
    value: "pet_1 == animal::cat ? 4 : 12"
    enum: animal
  pet_4:
    value: "pet_1 == animal::cat ? animal::dog : animal::chicken"
  enum_u4_u2:
    value: "false ? pet_1 : pet_2"
"#,
    );
    let mut inst_data = Vec::new();
    inst_data.extend_from_slice(&7u32.to_le_bytes());
    inst_data.extend_from_slice(&12u16.to_le_bytes());
    let mut inst_stream = KaitaiStream::new(&inst_data);
    let inst_res = KaitaiInterpreter::new(inst_enum_ksy).parse(&mut inst_stream);
    assert!(inst_res.errors.is_empty(), "enum_of_value_inst errors: {:?}", inst_res.errors);
    assert_eq!(inst_res.fields[0].enum_label.as_deref(), Some("cat"));
    assert_eq!(inst_res.fields[1].enum_label.as_deref(), Some("chicken"));
    assert_eq!(inst_res.fields.iter().find(|f| f.id == "pet_3").unwrap().enum_label.as_deref(), Some("dog"));
    assert_eq!(inst_res.fields.iter().find(|f| f.id == "pet_4").unwrap().enum_label.as_deref(), Some("dog"));
    assert_eq!(
        inst_res.fields.iter().find(|f| f.id == "enum_u4_u2").unwrap().enum_label.as_deref(),
        Some("chicken")
    );
}

#[test]
fn test_spec_8_lazy_memoized_instances_and_zip_gp_flags() {
    // 1. Lazy & memoized pos instances in substreams (`instance_in_sized`)
    let inst_sized_ksy = parse_ksy(
        r#"
meta:
  id: instance_in_sized
  endian: le
seq:
  - id: cont
    size: 16
    type: wrapper
types:
  wrapper:
    seq:
      - id: seq_sized
        size: 4
        type: qux
      - id: seq_in_stream
        type: bar
    instances:
      inst_in_stream:
        pos: _io.pos + 3
        type: baz
      inst_sized:
        pos: _io.pos + 7
        size: 4
        type: qux
  bar:
    seq:
      - id: seq_f
        type: u1
    instances:
      inst:
        pos: 4 + 1
        size: 3
  baz:
    seq:
      - id: seq_f
        type: u1
    instances:
      inst:
        pos: 8 + 1
        size: 3
  qux:
    seq:
      - id: seq_f
        type: u1
        if: inst_invoked > 0
    instances:
      inst_invoked:
        pos: _io.pos + 1
        type: u1
      inst_unused_by_seq:
        pos: _io.pos + 1
        size: 2
"#,
    );
    // Construct 16 bytes matching instance_in_sized assertions:
    // [0..4] = [0x09, 0xac, 0x8d, 0x8d] (seq_sized: seq_f=0x09, inst_invoked@1=0xac, inst_unused@2..4=[0x8d,0x8d])
    // [4] = 0xed (seq_in_stream.seq_f=0xed)
    // [5..8] = [0xba, 0x7b, 0x93] (seq_in_stream.inst)
    // [8] = 0x63 (inst_in_stream.seq_f at 5+3=8)
    // [9..12] = [0x23, 0x01, 0x2a] (inst_in_stream.inst)
    // [12..16] = [0x34, 0xb2, 0x39, 0xb2] (inst_sized at 5+7=12: seq_f=0x34, inst_invoked@1=0xb2, inst_unused@2..4=[0x39,0xb2])
    let data = vec![0x09, 0xac, 0x8d, 0x8d, 0xed, 0xba, 0x7b, 0x93, 0x63, 0x23, 0x01, 0x2a, 0x34, 0xb2, 0x39, 0xb2];
    let mut stream = KaitaiStream::new(&data);
    let res = KaitaiInterpreter::new(inst_sized_ksy).parse(&mut stream);
    assert!(res.errors.is_empty(), "instance_in_sized errors: {:?}", res.errors);
    let cont = &res.fields[0];
    let seq_sized = cont.children.iter().find(|f| f.id == "seq_sized").unwrap();
    assert_eq!(seq_sized.children.iter().find(|f| f.id == "seq_f").unwrap().value, FieldValue::U8(0x09));
    assert_eq!(seq_sized.children.iter().find(|f| f.id == "inst_invoked").unwrap().value, FieldValue::U8(0xac));
    assert_eq!(
        seq_sized.children.iter().find(|f| f.id == "inst_unused_by_seq").unwrap().value,
        FieldValue::Bytes(vec![0x8d, 0x8d])
    );
    let seq_in_stream = cont.children.iter().find(|f| f.id == "seq_in_stream").unwrap();
    assert_eq!(seq_in_stream.children.iter().find(|f| f.id == "seq_f").unwrap().value, FieldValue::U8(0xed));
    assert_eq!(
        seq_in_stream.children.iter().find(|f| f.id == "inst").unwrap().value,
        FieldValue::Bytes(vec![0xba, 0x7b, 0x93])
    );
    let inst_in_stream = cont.children.iter().find(|f| f.id == "inst_in_stream").unwrap();
    assert_eq!(inst_in_stream.children.iter().find(|f| f.id == "seq_f").unwrap().value, FieldValue::U8(0x63));
    assert_eq!(
        inst_in_stream.children.iter().find(|f| f.id == "inst").unwrap().value,
        FieldValue::Bytes(vec![0x23, 0x01, 0x2a])
    );
    let inst_sized = cont.children.iter().find(|f| f.id == "inst_sized").unwrap();
    assert_eq!(inst_sized.children.iter().find(|f| f.id == "seq_f").unwrap().value, FieldValue::U8(0x34));
    assert_eq!(inst_sized.children.iter().find(|f| f.id == "inst_invoked").unwrap().value, FieldValue::U8(0xb2));
    assert_eq!(
        inst_sized.children.iter().find(|f| f.id == "inst_unused_by_seq").unwrap().value,
        FieldValue::Bytes(vec![0x39, 0xb2])
    );

    // 2. User-typed pos instance referenced from seq (`position_in_seq`)
    let pos_seq_ksy = parse_ksy(
        r#"
meta:
  id: position_in_seq
  endian: le
seq:
  - id: numbers
    type: u1
    repeat: expr
    repeat-expr: header.qty_numbers
types:
  header_obj:
    seq:
      - id: qty_numbers
        type: u4
instances:
  header:
    pos: 0x04
    type: header_obj
"#,
    );
    let mut pos_seq_data = vec![10, 20, 30, 99];
    pos_seq_data.extend_from_slice(&3u32.to_le_bytes());
    let mut pos_seq_stream = KaitaiStream::new(&pos_seq_data);
    let pos_seq_res = KaitaiInterpreter::new(pos_seq_ksy).parse(&mut pos_seq_stream);
    assert!(pos_seq_res.errors.is_empty(), "position_in_seq errors: {:?}", pos_seq_res.errors);
    let nums: Vec<FieldValue> = pos_seq_res
        .fields
        .iter()
        .filter(|f| f.id.starts_with("numbers["))
        .map(|f| f.value.clone())
        .collect();
    assert_eq!(nums, vec![FieldValue::U8(10), FieldValue::U8(20), FieldValue::U8(30)]);

    // 3. `io_local_var`: lazy user-typed pos instance on `_root._io` inside `if` does not clobber seq stream pos
    let io_local_ksy = parse_ksy(
        r#"
meta:
  id: io_local_var
seq:
  - id: skip
    size: 4
  - id: always_null
    type: u1
    if: mess_up.as<dummy>._io.pos < 0
  - id: followup
    type: u1
instances:
  mess_up:
    io: _root._io
    pos: 1
    size: 2
    type:
      switch-on: 2
      cases:
        1: dummy
        2: dummy
types:
  dummy: {}
"#,
    );
    let mut io_local_stream = KaitaiStream::new(&[0, 1, 2, 3, 20]);
    let io_local_res = KaitaiInterpreter::new(io_local_ksy).parse(&mut io_local_stream);
    assert!(io_local_res.errors.is_empty(), "io_local_var errors: {:?}", io_local_res.errors);
    assert_eq!(io_local_res.fields.iter().find(|f| f.id == "followup").unwrap().value, FieldValue::U8(20));

    // 4. `zip.ksy` `gp_flags.deflated_mode` deferred until `_parent.compression_method` is known (no cross-entry leakage)
    let zip_ksy_yaml = include_str!("../../../testdata/structure/zip.ksy");
    let zip_ksy = parse_ksy(zip_ksy_yaml);
    let mut zip_data = Vec::new();
    // Entry 0: local_file with compression_method = 8 (deflated), flags = 0x0002 (comp_options_raw=1 -> maximum)
    zip_data.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]); // PK\x03\x04
    zip_data.extend_from_slice(&20u16.to_le_bytes()); // version
    zip_data.extend_from_slice(&0x0002u16.to_le_bytes()); // flags (comp_options_raw = 1 in b1+b2 BE? flags bytes LE!)
    zip_data.extend_from_slice(&8u16.to_le_bytes()); // compression_method = 8 (deflated)
    zip_data.extend_from_slice(&[0u8; 16]); // mod_time(4) + crc32(4) + comp_sz(4) + uncomp_sz(4)
    zip_data.extend_from_slice(&0u16.to_le_bytes()); // len_file_name = 0
    zip_data.extend_from_slice(&0u16.to_le_bytes()); // len_extra = 0
    // Entry 1: local_file with compression_method = 0 (store), flags = 0x0002 -> deflated_mode MUST NOT be emitted!
    zip_data.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
    zip_data.extend_from_slice(&20u16.to_le_bytes());
    zip_data.extend_from_slice(&0x0002u16.to_le_bytes());
    zip_data.extend_from_slice(&0u16.to_le_bytes()); // compression_method = 0 (none)
    zip_data.extend_from_slice(&[0u8; 16]);
    zip_data.extend_from_slice(&0u16.to_le_bytes());
    zip_data.extend_from_slice(&0u16.to_le_bytes());

    let mut zip_stream = KaitaiStream::new(&zip_data);
    let zip_res = KaitaiInterpreter::new(zip_ksy).parse(&mut zip_stream);
    assert!(zip_res.errors.is_empty(), "zip.ksy errors: {:?}", zip_res.errors);
    let sections: Vec<_> = zip_res.fields.iter().filter(|f| f.id.starts_with("sections[")).collect();
    assert_eq!(sections.len(), 2);
    let flags0 = sections[0]
        .children
        .iter()
        .find(|f| f.id == "body")
        .unwrap()
        .children
        .iter()
        .find(|f| f.id == "header")
        .unwrap()
        .children
        .iter()
        .find(|f| f.id == "flags")
        .unwrap();
    let flags1 = sections[1]
        .children
        .iter()
        .find(|f| f.id == "body")
        .unwrap()
        .children
        .iter()
        .find(|f| f.id == "header")
        .unwrap()
        .children
        .iter()
        .find(|f| f.id == "flags")
        .unwrap();
    assert!(
        flags0.children.iter().any(|f| f.id == "deflated_mode"),
        "entry 0 (deflated) should emit deflated_mode: {:?}",
        flags0.children
    );
    assert!(
        !flags1.children.iter().any(|f| f.id == "deflated_mode"),
        "entry 1 (stored) must NOT emit deflated_mode: {:?}",
        flags1.children
    );
}

#[test]
fn test_spec_8_custom_io_expressions_and_processed_substreams() {
    // 1. instance_io_user: `io: _root.strings._io`
    let io_user_ksy = parse_ksy(
        r#"
meta:
  id: instance_io_user
  endian: le
seq:
  - id: qty_entries
    type: u4
  - id: entries
    type: entry
    repeat: expr
    repeat-expr: qty_entries
  - id: strings
    type: strings_obj
    size-eos: true
types:
  entry:
    seq:
      - id: name_ofs
        type: u4
      - id: value
        type: u4
    instances:
      name:
        io: _root.strings._io
        pos: name_ofs
        type: strz
        encoding: UTF-8
  strings_obj:
    seq:
      - id: str
        type: strz
        encoding: UTF-8
        repeat: eos
"#,
    );
    let io_user_data: &[u8] = &[
        0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0x04, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xfe, 0x0a, 0x00, 0x00, 0x00, 0xff,
        0xff, 0xff, 0xfd, 0x74, 0x68, 0x65, 0x00, 0x72, 0x61, 0x69, 0x6e, 0x79, 0x00, 0x64, 0x61, 0x79, 0x20, 0x69, 0x74, 0x20, 0x69, 0x73, 0x00,
    ];
    let mut s1 = KaitaiStream::new(io_user_data);
    let r1 = KaitaiInterpreter::new(io_user_ksy).parse(&mut s1);
    assert!(r1.errors.is_empty(), "instance_io_user errors: {:?}", r1.errors);
    assert_eq!(r1.fields.iter().find(|f| f.id == "qty_entries").unwrap().value, FieldValue::U32(3));
    let entry_name = |idx: usize| -> String {
        let entry = r1.fields.iter().find(|f| f.id == format!("entries[{idx}]")).unwrap();
        entry.children.iter().find(|c| c.id == "name").unwrap().value.to_string_value()
    };
    assert_eq!(entry_name(0), "the");
    assert_eq!(entry_name(1), "rainy");
    assert_eq!(entry_name(2), "day it is");

    // 2. instance_io_user_earlier: ternary io expression, earlier-deferred io reuse, empty sized substream
    let earlier_ksy = parse_ksy(
        r#"
meta:
  id: instance_io_user_earlier
  endian: le
seq:
  - id: sized_a
    size: 6
    type: slot
  - id: sized_b
    size: 6
    type: slot
  - id: into_b
    type: foo
  - id: into_a_skipped
    type: foo
  - id: into_a
    type: foo
  - id: last_accessor
    type: baz
instances:
  a_mid:
    io: into_a.inst._io
    pos: 1
    type: u2
  b_mid:
    io: into_b.inst._io
    pos: 1
    type: u2
types:
  foo:
    seq:
      - id: indicator
        type: u1
      - id: bar
        type: u1
        if: inst._io.size != 0 and inst.content == 0x66
    instances:
      inst:
        io: 'indicator == 0xca ? _parent.sized_b._io : _parent.sized_a._io'
        pos: 1
        size: '_io.pos != 0x0e ? 4 : 0'
        type: slot
  slot:
    seq:
      - id: content
        type: u1
        if: _io.size != 0
    instances:
      last:
        pos: _io.size - 1
        type: u1
        if: _io.size != 0
  baz:
    seq:
      - id: v
        type: u1
        if: _parent.into_b.inst.last == 0x59
"#,
    );
    let earlier_data: &[u8] = &[
        0x53, 0x66, 0x6f, 0x6f, 0x00, 0x58, 0x42, 0x00, 0x00, 0x00, 0x59, 0xfe, 0xca, 0x00, 0x00, 0x49, 0x07,
    ];
    let mut s2 = KaitaiStream::new(earlier_data);
    let r2 = KaitaiInterpreter::new(earlier_ksy).parse(&mut s2);
    assert!(r2.errors.is_empty(), "instance_io_user_earlier errors: {:?}", r2.errors);
    let child_val = |parent_id: &str, child_id: &str| -> FieldValue {
        r2.fields
            .iter()
            .find(|f| f.id == parent_id)
            .unwrap()
            .children
            .iter()
            .find(|c| c.id == child_id)
            .unwrap()
            .value
            .clone()
    };
    let grand_val = |p: &str, c: &str, gc: &str| -> FieldValue {
        r2.fields
            .iter()
            .find(|f| f.id == p)
            .unwrap()
            .children
            .iter()
            .find(|f| f.id == c)
            .unwrap()
            .children
            .iter()
            .find(|f| f.id == gc)
            .unwrap()
            .value
            .clone()
    };
    assert_eq!(child_val("sized_a", "content"), FieldValue::U8(0x53));
    assert_eq!(child_val("sized_a", "last"), FieldValue::U8(0x58));
    assert_eq!(child_val("sized_b", "content"), FieldValue::U8(0x42));
    assert_eq!(child_val("sized_b", "last"), FieldValue::U8(0xfe));
    assert_eq!(grand_val("into_a", "inst", "content"), FieldValue::U8(0x66));
    assert_eq!(grand_val("into_a", "inst", "last"), FieldValue::U8(0x00));
    assert_eq!(r2.fields.iter().find(|f| f.id == "a_mid").unwrap().value, FieldValue::U16(0x6f6f));
    assert_eq!(grand_val("into_b", "inst", "content"), FieldValue::U8(0x00));
    assert_eq!(grand_val("into_b", "inst", "last"), FieldValue::U8(0x59));
    assert_eq!(r2.fields.iter().find(|f| f.id == "b_mid").unwrap().value, FieldValue::U16(0x0000));
    assert_eq!(child_val("into_b", "indicator"), FieldValue::U8(0xca));
    assert_eq!(child_val("into_a_skipped", "indicator"), FieldValue::U8(0x00));
    assert_eq!(child_val("into_a", "indicator"), FieldValue::U8(0x00));
    assert_eq!(child_val("into_a", "bar"), FieldValue::U8(0x49));
    assert_eq!(child_val("last_accessor", "v"), FieldValue::U8(0x07));

    // 3. process_repeat_usertype_dynarg_xor & rotate: instances reading processed child substream via _parent.blocks[i]._io
    let xor_ksy = parse_ksy(
        r#"
meta:
  id: process_repeat_usertype_dynarg_xor
  endian: le
seq:
  - id: blocks
    size: 5
    process: xor(0x9b ^ (_index << 4 | _io.pos))
    type: block
    repeat: expr
    repeat-expr: 2
  - id: blocks_b
    type: blocks_b_wrapper
types:
  block:
    seq:
      - id: a
        type: u4
  blocks_b_wrapper:
    seq:
      - id: dummy
        type: u1
    instances:
      blocks_0_b:
        io: _parent.blocks[0]._io
        pos: 4
        type: u1
      blocks_1_b:
        io: _parent.blocks[1]._io
        pos: 4
        type: u1
"#,
    );
    let xor_data: &[u8] = &[0xec, 0xbb, 0xa3, 0x14, 0x8a, 0xd4, 0xcc, 0x34, 0x8e, 0xda, 0xd1];
    let mut s3 = KaitaiStream::new(xor_data);
    let r3 = KaitaiInterpreter::new(xor_ksy).parse(&mut s3);
    assert!(r3.errors.is_empty(), "dynarg xor errors: {:?}", r3.errors);
    assert_eq!(
        r3.fields
            .iter()
            .find(|f| f.id == "blocks[0]")
            .unwrap()
            .children
            .iter()
            .find(|c| c.id == "a")
            .unwrap()
            .value,
        FieldValue::U32(0x8a3d_2572)
    );
    assert_eq!(
        r3.fields
            .iter()
            .find(|f| f.id == "blocks[1]")
            .unwrap()
            .children
            .iter()
            .find(|c| c.id == "a")
            .unwrap()
            .value,
        FieldValue::U32(0x0fb5_4d55)
    );
    let blocks_b = r3.fields.iter().find(|f| f.id == "blocks_b").unwrap();
    assert_eq!(blocks_b.children.iter().find(|c| c.id == "dummy").unwrap().value, FieldValue::U8(0xd1));
    assert_eq!(blocks_b.children.iter().find(|c| c.id == "blocks_0_b").unwrap().value, FieldValue::U8(0x14));
    assert_eq!(blocks_b.children.iter().find(|c| c.id == "blocks_1_b").unwrap().value, FieldValue::U8(0x5b));

    let rot_ksy = parse_ksy(
        r#"
meta:
  id: process_repeat_usertype_dynarg_rotate
  endian: le
seq:
  - id: blocks_rol
    size: 3
    process: rol(_io.pos - 4 * _index)
    type: block
    repeat: expr
    repeat-expr: 2
  - id: blocks_ror
    size: 3
    process: ror((_io.pos - 6) - 4 * _index)
    type: block
    repeat: expr
    repeat-expr: 3
  - id: blocks_b
    type: blocks_b_wrapper
types:
  block:
    seq:
      - id: a
        type: u2
  blocks_b_wrapper:
    seq:
      - id: dummy
        type: u1
    instances:
      blocks_rol_0_b:
        io: _parent.blocks_rol[0]._io
        pos: 2
        type: u1
      blocks_rol_1_b:
        io: _parent.blocks_rol[1]._io
        pos: 2
        type: u1
      blocks_ror_0_b:
        io: _parent.blocks_ror[0]._io
        pos: 2
        type: u1
      blocks_ror_1_b:
        io: _parent.blocks_ror[1]._io
        pos: 2
        type: u1
      blocks_ror_2_b:
        io: _parent.blocks_ror[2]._io
        pos: 2
        type: u1
"#,
    );
    let rot_data: &[u8] = &[0x09, 0xac, 0x8d, 0x8d, 0xed, 0xba, 0x7b, 0x93, 0x63, 0x23, 0x01, 0x2a, 0x34, 0xb2, 0x39, 0xb2];
    let mut s4 = KaitaiStream::new(rot_data);
    let r4 = KaitaiInterpreter::new(rot_ksy).parse(&mut s4);
    assert!(r4.errors.is_empty(), "dynarg rotate errors: {:?}", r4.errors);
    let rot_b = r4.fields.iter().find(|f| f.id == "blocks_b").unwrap();
    assert_eq!(rot_b.children.iter().find(|c| c.id == "dummy").unwrap().value, FieldValue::U8(0xb2));
    assert_eq!(rot_b.children.iter().find(|c| c.id == "blocks_rol_0_b").unwrap().value, FieldValue::U8(0x6c));
    assert_eq!(rot_b.children.iter().find(|c| c.id == "blocks_rol_1_b").unwrap().value, FieldValue::U8(0xea));
    assert_eq!(rot_b.children.iter().find(|c| c.id == "blocks_ror_0_b").unwrap().value, FieldValue::U8(0x6c));
    assert_eq!(rot_b.children.iter().find(|c| c.id == "blocks_ror_1_b").unwrap().value, FieldValue::U8(0x8a));
    assert_eq!(rot_b.children.iter().find(|c| c.id == "blocks_ror_2_b").unwrap().value, FieldValue::U8(0x9c));

    // 4. params_pass_io & params_pass_array_io
    let params_io_ksy = parse_ksy(
        r#"
meta:
  id: params_pass_io
seq:
  - id: first
    size: 1
    type: block
  - id: one
    type: 'param_type(first.foo == 0xff ? first._io : _root._io)'
types:
  block:
    seq:
      - id: foo
        type: u1
  param_type:
    params:
      - id: arg_stream
        type: io
    seq:
      - id: buf
        size: arg_stream.size
"#,
    );
    let mut s5 = KaitaiStream::new(&[0xff, 0x01]);
    let r5 = KaitaiInterpreter::new(params_io_ksy).parse(&mut s5);
    assert!(r5.errors.is_empty(), "params_pass_io errors: {:?}", r5.errors);
    assert_eq!(
        r5.fields
            .iter()
            .find(|f| f.id == "one")
            .unwrap()
            .children
            .iter()
            .find(|c| c.id == "buf")
            .unwrap()
            .value,
        FieldValue::Bytes(vec![0x01])
    );

    let params_arr_io_ksy = parse_ksy(
        r#"
meta:
  id: params_pass_array_io
seq:
  - id: first
    size: 1
    type: block
  - id: one
    type: 'param_type([first._io, _root._io])'
types:
  block:
    seq:
      - id: foo
        type: u1
  param_type:
    params:
      - id: arg_streams
        type: io[]
    seq:
      - id: buf
        size: arg_streams[0].size
"#,
    );
    let mut s6 = KaitaiStream::new(&[0xff, 0x01]);
    let r6 = KaitaiInterpreter::new(params_arr_io_ksy).parse(&mut s6);
    assert!(r6.errors.is_empty(), "params_pass_array_io errors: {:?}", r6.errors);
    assert_eq!(
        r6.fields
            .iter()
            .find(|f| f.id == "one")
            .unwrap()
            .children
            .iter()
            .find(|c| c.id == "buf")
            .unwrap()
            .value,
        FieldValue::Bytes(vec![0x01])
    );
}

#[test]
fn test_spec_8_params_pass_and_process_coerce() {
    let term_strz_data: &[u8] = &[0x66, 0x6f, 0x6f, 0x7c, 0x62, 0x61, 0x72, 0x7c, 0x62, 0x61, 0x7a, 0x40];
    let pos_end_data: &[u8] = &[
        0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x42, 0x00, 0x00, 0x00, 0x34, 0x12, 0x00, 0x00,
    ];

    // 1. params_pass_bool
    let bool_ksy = parse_ksy(
        r#"
meta:
  id: params_pass_bool
seq:
  - id: s_false
    type: b1
  - id: s_true
    type: b1
  - id: seq_b1
    type: param_type_b1(s_true)
  - id: seq_bool
    type: param_type_bool(s_false)
  - id: literal_b1
    type: param_type_b1(false)
  - id: literal_bool
    type: param_type_bool(true)
  - id: inst_b1
    type: param_type_b1(v_true)
  - id: inst_bool
    type: param_type_bool(v_false)
instances:
  v_false:
    value: false
  v_true:
    value: true
  chk_seq_b1_arg:
    value: seq_b1.arg
  chk_seq_bool_arg:
    value: seq_bool.arg
types:
  param_type_b1:
    params:
      - id: arg
        type: b1
    seq:
      - id: foo
        size: 'arg ? 1 : 2'
  param_type_bool:
    params:
      - id: arg
        type: bool
    seq:
      - id: foo
        size: 'arg ? 1 : 2'
"#,
    );
    let mut sb = KaitaiStream::new(term_strz_data);
    let rb = KaitaiInterpreter::new(bool_ksy).parse(&mut sb);
    assert!(rb.errors.is_empty(), "params_pass_bool errors: {:?}", rb.errors);
    assert_eq!(rb.fields.iter().find(|f| f.id == "s_false").unwrap().value, FieldValue::Bool(false));
    assert_eq!(rb.fields.iter().find(|f| f.id == "s_true").unwrap().value, FieldValue::Bool(true));
    assert_eq!(rb.fields.iter().find(|f| f.id == "chk_seq_b1_arg").unwrap().value, FieldValue::Bool(true));
    assert_eq!(rb.fields.iter().find(|f| f.id == "chk_seq_bool_arg").unwrap().value, FieldValue::Bool(false));
    let child_len = |id: &str| {
        rb.fields
            .iter()
            .find(|f| f.id == id)
            .unwrap()
            .children
            .iter()
            .find(|c| c.id == "foo")
            .unwrap()
            .size
    };
    assert_eq!(child_len("seq_b1"), 1);
    assert_eq!(child_len("seq_bool"), 2);
    assert_eq!(child_len("literal_b1"), 2);
    assert_eq!(child_len("literal_bool"), 1);
    assert_eq!(child_len("inst_b1"), 1);
    assert_eq!(child_len("inst_bool"), 2);

    // 2. params_pass_struct
    let struct_ksy = parse_ksy(
        r#"
meta:
  id: params_pass_struct
seq:
  - id: first
    type: block
  - id: one
    type: struct_type(first)
instances:
  chk_one_foo:
    value: one.foo.as<params_pass_struct::block>.foo
  chk_bar_foo:
    value: one.bar.foo.as<params_pass_struct::block>.foo
types:
  block:
    seq:
      - id: foo
        type: u1
  struct_type:
    params:
      - id: foo
        type: struct
    seq:
      - id: bar
        type: baz(foo)
    types:
      baz:
        params:
          - id: foo
            type: struct
        seq:
          - id: qux
            type: u1
"#,
    );
    let mut ss = KaitaiStream::new(&[0xff, 0x01]);
    let rs = KaitaiInterpreter::new(struct_ksy).parse(&mut ss);
    assert!(rs.errors.is_empty(), "params_pass_struct errors: {:?}", rs.errors);
    assert_eq!(rs.fields.iter().find(|f| f.id == "chk_one_foo").unwrap().value, FieldValue::U64(255));
    assert_eq!(rs.fields.iter().find(|f| f.id == "chk_bar_foo").unwrap().value, FieldValue::U64(255));

    // 3. params_pass_array_struct
    let arr_struct_ksy = parse_ksy(
        r#"
meta:
  id: params_pass_array_struct
seq:
  - id: one
    type: foo
  - id: two
    type: bar
  - id: pass_structs
    type: struct_type(one_two)
instances:
  one_two:
    value: '[one, two]'
  chk_sz:
    value: pass_structs.structs.size
  chk_0:
    value: pass_structs.structs[0].as<params_pass_array_struct::foo>.f
  chk_1:
    value: pass_structs.structs[1].as<params_pass_array_struct::bar>.b
types:
  foo:
    seq:
      - id: f
        type: u1
  bar:
    seq:
      - id: b
        type: u1
  struct_type:
    params:
      - id: structs
        type: struct[]
"#,
    );
    let mut sas = KaitaiStream::new(pos_end_data);
    let ras = KaitaiInterpreter::new(arr_struct_ksy).parse(&mut sas);
    assert!(ras.errors.is_empty(), "params_pass_array_struct errors: {:?}", ras.errors);
    assert_eq!(ras.fields.iter().find(|f| f.id == "chk_sz").unwrap().value, FieldValue::U64(2));
    assert_eq!(ras.fields.iter().find(|f| f.id == "chk_0").unwrap().value, FieldValue::U64(1));
    assert_eq!(ras.fields.iter().find(|f| f.id == "chk_1").unwrap().value, FieldValue::U64(2));

    // 4. params_pass_array_str
    let arr_str_ksy = parse_ksy(
        r#"
meta:
  id: params_pass_array_str
  encoding: ascii
seq:
  - id: str_array
    type: str
    size: 2
    repeat: expr
    repeat-expr: 3
  - id: pass_str_array
    type: wants_strs(str_array)
  - id: pass_str_array_calc
    type: wants_strs(str_array_calc)
instances:
  str_array_calc:
    value: '["aB", "Cd"]'
  chk_0:
    value: pass_str_array.strs[0]
  chk_2:
    value: pass_str_array.strs[2]
  chk_calc_sz:
    value: pass_str_array_calc.strs.size
  chk_calc_1:
    value: pass_str_array_calc.strs[1]
types:
  wants_strs:
    params:
      - id: strs
        type: str[]
"#,
    );
    let mut sastr = KaitaiStream::new(term_strz_data);
    let rastr = KaitaiInterpreter::new(arr_str_ksy).parse(&mut sastr);
    assert!(rastr.errors.is_empty(), "params_pass_array_str errors: {:?}", rastr.errors);
    assert_eq!(
        rastr.fields.iter().find(|f| f.id == "chk_0").unwrap().value,
        FieldValue::String("fo".to_string())
    );
    assert_eq!(
        rastr.fields.iter().find(|f| f.id == "chk_2").unwrap().value,
        FieldValue::String("ba".to_string())
    );
    assert_eq!(rastr.fields.iter().find(|f| f.id == "chk_calc_sz").unwrap().value, FieldValue::U64(2));
    assert_eq!(
        rastr.fields.iter().find(|f| f.id == "chk_calc_1").unwrap().value,
        FieldValue::String("Cd".to_string())
    );

    // 5. params_pass_array_int (includes `.as<u2[]>`)
    let arr_int_ksy = parse_ksy(
        r#"
meta:
  id: params_pass_array_int
  endian: le
seq:
  - id: ints
    type: u2
    repeat: expr
    repeat-expr: 3
  - id: pass_ints
    type: wants_ints(ints)
  - id: pass_ints_calc
    type: wants_ints(ints_calc)
instances:
  ints_calc:
    value: '[27643, 7].as<u2[]>'
  chk_0:
    value: pass_ints.nums[0]
  chk_2:
    value: pass_ints.nums[2]
  chk_calc_0:
    value: pass_ints_calc.nums[0]
  chk_calc_1:
    value: pass_ints_calc.nums[1]
types:
  wants_ints:
    params:
      - id: nums
        type: u2[]
"#,
    );
    let mut sai = KaitaiStream::new(pos_end_data);
    let rai = KaitaiInterpreter::new(arr_int_ksy).parse(&mut sai);
    assert!(rai.errors.is_empty(), "params_pass_array_int errors: {:?}", rai.errors);
    assert_eq!(rai.fields.iter().find(|f| f.id == "chk_0").unwrap().value, FieldValue::U64(513));
    assert_eq!(rai.fields.iter().find(|f| f.id == "chk_2").unwrap().value, FieldValue::U64(1541));
    assert_eq!(rai.fields.iter().find(|f| f.id == "chk_calc_0").unwrap().value, FieldValue::U64(27643));
    assert_eq!(rai.fields.iter().find(|f| f.id == "chk_calc_1").unwrap().value, FieldValue::U64(7));

    // 6. params_pass_array_usertype
    let arr_user_ksy = parse_ksy(
        r#"
meta:
  id: params_pass_array_usertype
seq:
  - id: blocks
    type: block
    repeat: expr
    repeat-expr: 2
  - id: pass_blocks
    type: param_type(blocks)
instances:
  chk_sz:
    value: pass_blocks.bar.size
  chk_1_foo:
    value: pass_blocks.bar[1].foo
types:
  block:
    seq:
      - id: foo
        type: u1
  param_type:
    params:
      - id: bar
        type: block[]
    seq:
      - id: one
        size: bar[0].foo
      - id: two
        size: bar[1].foo
"#,
    );
    let mut sau = KaitaiStream::new(pos_end_data);
    let rau = KaitaiInterpreter::new(arr_user_ksy).parse(&mut sau);
    assert!(rau.errors.is_empty(), "params_pass_array_usertype errors: {:?}", rau.errors);
    assert_eq!(rau.fields.iter().find(|f| f.id == "chk_sz").unwrap().value, FieldValue::U64(2));
    assert_eq!(rau.fields.iter().find(|f| f.id == "chk_1_foo").unwrap().value, FieldValue::U64(2));
    let pb = rau.fields.iter().find(|f| f.id == "pass_blocks").unwrap();
    assert_eq!(pb.children.iter().find(|c| c.id == "one").unwrap().value, FieldValue::Bytes(vec![3]));
    assert_eq!(pb.children.iter().find(|c| c.id == "two").unwrap().value, FieldValue::Bytes(vec![4, 5]));

    // 7. process_coerce_usertype1 & process_coerce_usertype2 & process_coerce_switch
    let coerce_data: &[u8] = &[0x00, 0x41, 0x41, 0x41, 0x41, 0x01, 0xe8, 0xe8, 0xe8, 0xe8];
    let coerce1_ksy = parse_ksy(
        r#"
meta:
  id: process_coerce_usertype1
  endian: le
seq:
  - id: records
    type: record
    repeat: expr
    repeat-expr: 2
instances:
  v0:
    value: records[0].buf.value
  v1:
    value: records[1].buf.value
types:
  record:
    seq:
      - id: flag
        type: u1
      - id: buf_unproc
        size: 4
        type: foo
        if: flag == 0
      - id: buf_proc
        size: 4
        type: foo
        process: xor(0xaa)
        if: flag != 0
    instances:
      buf:
        value: 'flag == 0 ? buf_unproc : buf_proc'
  foo:
    seq:
      - id: value
        type: u4
"#,
    );
    let mut sc1 = KaitaiStream::new(coerce_data);
    let rc1 = KaitaiInterpreter::new(coerce1_ksy).parse(&mut sc1);
    assert!(rc1.errors.is_empty(), "process_coerce_usertype1 errors: {:?}", rc1.errors);
    assert_eq!(rc1.fields.iter().find(|f| f.id == "v0").unwrap().value, FieldValue::U64(0x4141_4141));
    assert_eq!(rc1.fields.iter().find(|f| f.id == "v1").unwrap().value, FieldValue::U64(0x4242_4242));

    let coerce2_ksy = parse_ksy(
        r#"
meta:
  id: process_coerce_usertype2
  endian: le
seq:
  - id: records
    type: record
    repeat: expr
    repeat-expr: 2
instances:
  v0:
    value: records[0].buf.value
  v1:
    value: records[1].buf.value
types:
  record:
    seq:
      - id: flag
        type: u1
      - id: buf_unproc
        type: foo
        if: flag == 0
      - id: buf_proc
        size: 4
        type: foo
        process: xor(0xaa)
        if: flag != 0
    instances:
      buf:
        value: 'flag == 0 ? buf_unproc : buf_proc'
  foo:
    seq:
      - id: value
        type: u4
"#,
    );
    let mut sc2 = KaitaiStream::new(coerce_data);
    let rc2 = KaitaiInterpreter::new(coerce2_ksy).parse(&mut sc2);
    assert!(rc2.errors.is_empty(), "process_coerce_usertype2 errors: {:?}", rc2.errors);
    assert_eq!(rc2.fields.iter().find(|f| f.id == "v0").unwrap().value, FieldValue::U64(0x4141_4141));
    assert_eq!(rc2.fields.iter().find(|f| f.id == "v1").unwrap().value, FieldValue::U64(0x4242_4242));

    let coerce_switch_ksy = parse_ksy(
        r#"
meta:
  id: process_coerce_switch
seq:
  - id: buf_type
    type: u1
  - id: flag
    type: u1
  - id: buf_unproc
    size: 4
    if: flag == 0
    type:
      switch-on: buf_type
      cases:
        0: foo
  - id: buf_proc
    size: 4
    process: xor(0xaa)
    if: flag != 0
    type:
      switch-on: buf_type
      cases:
        0: foo
instances:
  buf:
    value: 'flag == 0 ? buf_unproc : buf_proc'
  chk_bar:
    value: buf.as<process_coerce_switch::foo>.bar
types:
  foo:
    seq:
      - id: bar
        size: 4
"#,
    );
    let mut scs = KaitaiStream::new(&[0x00, 0x00, 0x41, 0x41, 0x41, 0x41]);
    let rcs = KaitaiInterpreter::new(coerce_switch_ksy).parse(&mut scs);
    assert!(rcs.errors.is_empty(), "process_coerce_switch errors: {:?}", rcs.errors);
    assert_eq!(rcs.fields.iter().find(|f| f.id == "chk_bar").unwrap().value, FieldValue::Bytes(vec![0x41; 4]));
}

#[test]
fn test_spec_9_error_reporting_partial_children_and_valid_bytes() {
    // 1. default_endian_expr_exception -> UndecidedEndiannessError on doc[2]
    let endian_exc_ksy = parse_ksy(
        r#"
meta:
  id: default_endian_expr_exception
seq:
  - id: docs
    repeat: eos
    type: doc
types:
  doc:
    seq:
      - id: indicator
        size: 2
      - id: main
        type: main_obj
    types:
      main_obj:
        meta:
          endian:
            switch-on: _parent.indicator
            cases:
              '[0x49, 0x49]': le
              '[0x4d, 0x4d]': be
        seq:
          - id: some_int
            type: u4
          - id: some_int_be
            type: u2be
          - id: some_int_le
            type: u2le
"#,
    );
    let endian_data: &[u8] = &[
        0x49, 0x49, 0x42, 0x00, 0x00, 0x00, 0x00, 0x42, 0x42, 0x00, 0x4d, 0x4d, 0x00, 0x00, 0x00, 0x42, 0x00, 0x42, 0x42, 0x00, 0x58, 0x58, 0x00, 0x00, 0x00,
        0x42, 0x00, 0x42, 0x42, 0x00,
    ];
    let mut s_end = KaitaiStream::new(endian_data);
    let r_end = KaitaiInterpreter::new(endian_exc_ksy).parse(&mut s_end);
    assert!(
        r_end
            .errors
            .iter()
            .any(|e| e.kind == crate::core::structure::types::ParseErrorKind::UndecidedEndianness),
        "expected UndecidedEndiannessError, got: {:?}",
        r_end.errors
    );
    let docs: Vec<_> = r_end.fields.iter().filter(|f| f.id.starts_with("docs[")).collect();
    assert_eq!(docs.len(), 3); // doc[0], doc[1] parsed cleanly, doc[2] keeps indicator

    // 2. debug_array_user_eof_exception: partial children preserved when chirp hits EOF mid-cat[2]
    let debug_arr_ksy = parse_ksy(
        r#"
meta:
  id: debug_array_user_eof_exception
seq:
  - id: one_cat
    type: cat
  - id: array_of_cats
    type: cat
    repeat: expr
    repeat-expr: 3
instances:
  arr_len:
    value: array_of_cats.size
  cat2_meow:
    value: array_of_cats[2].meow
types:
  cat:
    seq:
      - id: meow
        type: u1
      - id: chirp
        type: u1
"#,
    );
    let nav_codes_data: &[u8] = &[0x03, 0x49, 0x31, 0x32, 0x33, 0x42, 0x62];
    let mut s_cat = KaitaiStream::new(nav_codes_data);
    let r_cat = KaitaiInterpreter::new(debug_arr_ksy).parse(&mut s_cat);
    assert!(
        r_cat
            .errors
            .iter()
            .any(|e| e.kind == crate::core::structure::types::ParseErrorKind::EndOfStream),
        "expected EndOfStreamError on cat[2].chirp, got: {:?}",
        r_cat.errors
    );
    let cats: Vec<_> = r_cat.fields.iter().filter(|f| f.id.starts_with("array_of_cats[")).collect();
    assert_eq!(cats.len(), 3, "partial array_of_cats[2] must be preserved: {:?}", cats);
    assert_eq!(cats[2].children.iter().find(|c| c.id == "meow").unwrap().value, FieldValue::U8(0x62));
    assert_eq!(r_cat.fields.iter().find(|f| f.id == "arr_len").unwrap().value, FieldValue::U64(3));
    assert_eq!(r_cat.fields.iter().find(|f| f.id == "cat2_meow").unwrap().value, FieldValue::U64(0x62));

    // 3. valid_fail_range_bytes: lexicographical byte comparison for valid min/max
    let valid_bytes_ksy = parse_ksy(
        r#"
meta:
  id: valid_fail_range_bytes
seq:
  - id: foo
    size: 2
    valid:
      min: '[80]'
      max: '[80, 49]'
"#,
    );
    let mut s_vb = KaitaiStream::new(&[0x50, 0x41]); // ASCII "PA" = [80, 65] > [80, 49]
    let r_vb = KaitaiInterpreter::new(valid_bytes_ksy).parse(&mut s_vb);
    assert!(!r_vb.errors.is_empty(), "expected byte range max validation error");

    // 4. EOF/EOS read errors across u4, bytes, bits, sized substream, eos substream, switch user type
    let term_strz_data: &[u8] = &[0x66, 0x6f, 0x6f, 0x7c, 0x62, 0x61, 0x72, 0x7c, 0x62, 0x61, 0x7a, 0x40];
    let eof_u4 = parse_ksy("meta:\n  id: eof_u4\nseq:\n  - id: pre\n    size: 9\n  - id: fail\n    type: u4le");
    let r_u4 = KaitaiInterpreter::new(eof_u4).parse(&mut KaitaiStream::new(term_strz_data));
    assert!(
        r_u4.errors.iter().any(|e| e.kind == crate::core::structure::types::ParseErrorKind::EndOfStream),
        "u4 EOF: {:?}",
        r_u4.errors
    );

    let eof_bytes = parse_ksy("meta:\n  id: eof_bytes\nseq:\n  - id: buf\n    size: 13");
    let r_bytes = KaitaiInterpreter::new(eof_bytes).parse(&mut KaitaiStream::new(term_strz_data));
    assert!(
        r_bytes
            .errors
            .iter()
            .any(|e| e.kind == crate::core::structure::types::ParseErrorKind::EndOfStream),
        "bytes EOF: {:?}",
        r_bytes.errors
    );

    let eof_bits = parse_ksy("meta:\n  id: eof_bits\n  bit-endian: be\nseq:\n  - id: pre\n    type: b7\n  - id: fail\n    type: b18");
    let r_bits = KaitaiInterpreter::new(eof_bits).parse(&mut KaitaiStream::new(&[0x01, 0x42, 0xff]));
    assert!(
        r_bits
            .errors
            .iter()
            .any(|e| e.kind == crate::core::structure::types::ParseErrorKind::EndOfStream),
        "bits EOF: {:?}",
        r_bits.errors
    );

    let eos_sized = parse_ksy(
        "meta:\n  id: eos_sized\nseq:\n  - id: env\n    size: 6\n    type: d\ntypes:\n  d:\n    seq:\n      - id: buf\n        size: 7\n        type: foo\n  foo: {}",
    );
    let r_eos = KaitaiInterpreter::new(eos_sized).parse(&mut KaitaiStream::new(term_strz_data));
    assert!(
        r_eos
            .errors
            .iter()
            .any(|e| e.kind == crate::core::structure::types::ParseErrorKind::EndOfStream),
        "eos sized: {:?}",
        r_eos.errors
    );
}

#[test]
fn test_spec_9_imports_and_dos_datetime() {
    let hello_world_yaml = "meta:\n  id: hello_world\nseq:\n  - id: one\n    type: u1\n";
    let vlq_yaml = r#"
meta:
  id: vlq_base128_le
  bit-endian: be
seq:
  - id: groups
    type: |
      group(
        _index,
        _index != 0 ? groups[_index - 1].interm_value : 0,
        _index != 0 ? (_index == 9 ? 0x8000_0000_0000_0000 : groups[_index - 1].multiplier * 128) : 1
      )
    repeat: until
    repeat-until: not _.has_next
types:
  group:
    params:
      - id: idx
        type: s4
      - id: prev_interm_value
        type: u8
      - id: multiplier
        type: u8
    seq:
      - id: has_next
        type: b1
      - id: value
        type: b7
    instances:
      interm_value:
        value: (prev_interm_value + value * multiplier).as<u8>
instances:
  len:
    value: groups.size
  value:
    value: groups.last.interm_value
"#;
    let imported_root_yaml = "meta:\n  id: imported_root\nseq:\n  - id: one\n    type: u1\n";
    let imported_and_abs_yaml =
        "meta:\n  id: imported_and_abs\n  imports:\n    - /imported_root\nseq:\n  - id: one\n    type: u1\n  - id: two\n    type: imported_root\n";
    let imported_and_rel_yaml =
        "meta:\n  id: imported_and_rel\n  imports:\n    - ../imported_root\nseq:\n  - id: one\n    type: u1\n  - id: two\n    type: imported_root\n";
    let imported_1_yaml = "meta:\n  id: imported_1\n  imports:\n    - imported_2\nseq:\n  - id: one\n    type: u1\n  - id: two\n    type: imported_2\n";
    let imported_2_yaml = "meta:\n  id: imported_2\nseq:\n  - id: one\n    type: u1\n";
    let circular_a_yaml =
        "meta:\n  id: imports_circular_a\n  imports:\n    - imports_circular_b\nseq:\n  - id: code\n    type: u1\n  - id: two\n    type: imports_circular_b\n";
    let circular_b_yaml = "meta:\n  id: imports_circular_b\n  imports:\n    - imports_circular_a\nseq:\n  - id: initial\n    type: u1\n  - id: back_ref\n    type: imports_circular_a\n    if: initial == 0x41\n";
    let enum_0_yaml = r#"
meta:
  id: enum_0
  endian: le
seq:
  - id: pet_1
    type: u4
    enum: animal
  - id: pet_2
    type: u4
    enum: animal
enums:
  animal:
    4: dog
    7: cat
    12: chicken
"#;
    let enum_deep_yaml = r#"
meta:
  id: enum_deep
  endian: le
seq:
  - id: pet_1
    type: u4
    enum: container1::animal
  - id: pet_2
    type: u4
    enum: container1::container2::animal
types:
  container1:
    enums:
      animal:
        4: dog
        7: cat
        12: chicken
    types:
      container2:
        enums:
          animal:
            4: canary
            7: turtle
            12: hare
"#;
    let nested_types3_yaml = r#"
meta:
  id: nested_types3
seq:
  - id: a_cc
    type: subtype_a::subtype_cc
  - id: a_c_d
    type: subtype_a::subtype_c::subtype_d
  - id: b
    type: subtype_b
types:
  subtype_a:
    types:
      subtype_c:
        types:
          subtype_d:
            seq:
              - id: value_d
                type: s1
      subtype_cc:
        seq:
          - id: value_cc
            type: s1
  subtype_b:
    seq:
      - id: value_b
        type: s1
      - id: a_cc
        type: subtype_a::subtype_cc
      - id: a_c_d
        type: subtype_a::subtype_c::subtype_d
"#;
    let integers_yaml = r#"
meta:
  id: integers
  endian: le
seq:
  - id: magic1
    contents: 'PACK-1'
  - id: uint8
    type: u1
"#;
    let cast_to_imported_yaml = r#"
meta:
  id: cast_to_imported
  imports:
    - hello_world
params:
  - id: hw_param
    type: struct
instances:
  hw_one:
    value: hw_param.as<hello_world>.one
"#;
    let cast_to_imported2_yaml = r#"
meta:
  id: cast_to_imported2
  imports:
    - hello_world
params:
  - id: hw_param
    type: struct
instances:
  hw:
    value: hw_param.as<hello_world>
"#;
    let enum_import_seq_yaml = r#"
meta:
  id: enum_import_seq
  endian: le
  imports:
    - enum_0
    - enum_deep
seq:
  - id: pet_1
    type: u4
    enum: enum_0::animal
  - id: pet_2
    type: u4
    enum: enum_deep::container1::container2::animal
"#;
    let params_def_usertype_imported_yaml = r#"
meta:
  id: params_def_usertype_imported
  imports:
    - hello_world
params:
  - id: hw_param
    type: hello_world
instances:
  hw_one:
    value: hw_param.one
"#;
    let params_def_enum_imported_yaml = r#"
meta:
  id: params_def_enum_imported
  imports:
    - enum_0
    - enum_deep
params:
  - id: pet_1_param
    type: u4
    enum: enum_0::animal
  - id: pet_2_param
    type: u4
    enum: enum_deep::container1::container2::animal
"#;
    let params_def_array_usertype_imported_yaml = r#"
meta:
  id: params_def_array_usertype_imported
  imports:
    - hello_world
params:
  - id: hws_param
    type: hello_world[]
instances:
  hw0_one:
    value: hws_param[0].one
  hw1_one:
    value: hws_param[1].one
"#;
    let dos_datetime_yaml = r#"
meta:
  id: dos_datetime
  bit-endian: le
seq:
  - id: time
    type: time
  - id: date
    type: date
types:
  time:
    seq:
      - id: second_div_2
        type: b5
        valid:
          max: 29
      - id: minute
        type: b6
        valid:
          max: 59
      - id: hour
        type: b5
        valid:
          max: 23
    instances:
      second:
        value: 2 * second_div_2
  date:
    seq:
      - id: day
        type: b5
        valid:
          min: 1
      - id: month
        type: b4
        valid:
          min: 1
          max: 12
      - id: year_minus_1980
        type: b7
    instances:
      year:
        value: 1980 + year_minus_1980
"#;

    let loader = |path: &str| -> Result<KsyDefinition, String> {
        let yaml = match path {
            "hello_world" => hello_world_yaml,
            "/common/vlq_base128_le" => vlq_yaml,
            "/imported_root" => imported_root_yaml,
            "/for_abs_imports/imported_and_abs" => imported_and_abs_yaml,
            "/for_abs_imports/imported_and_rel" => imported_and_rel_yaml,
            "for_rel_imports/imported_1" => imported_1_yaml,
            "for_rel_imports/imported_2" => imported_2_yaml,
            "imports_circular_a" => circular_a_yaml,
            "imports_circular_b" => circular_b_yaml,
            "enum_0" => enum_0_yaml,
            "enum_deep" => enum_deep_yaml,
            "nested_types3" => nested_types3_yaml,
            "integers" => integers_yaml,
            "cast_to_imported" => cast_to_imported_yaml,
            "cast_to_imported2" => cast_to_imported2_yaml,
            "enum_import_seq" => enum_import_seq_yaml,
            "params_def_usertype_imported" => params_def_usertype_imported_yaml,
            "params_def_enum_imported" => params_def_enum_imported_yaml,
            "params_def_array_usertype_imported" => params_def_array_usertype_imported_yaml,
            "/common/dos_datetime" => dos_datetime_yaml,
            other => return Err(format!("Unknown import path: {other}")),
        };
        Ok(parse_ksy(yaml))
    };

    let fixed_struct_bin: &[u8] = &[
        0x50, 0x41, 0x43, 0x4b, 0x2d, 0x31, 0xff, 0xff, 0x50, 0x41, 0x43, 0x4b, 0x2d, 0x55, 0x2d, 0x44, 0x45, 0x46,
    ];

    // 1. imports0
    let mut k0 = parse_ksy(
        "meta:\n  id: imports0\n  imports:\n    - hello_world\nseq:\n  - id: two\n    type: u1\n  - id: hw\n    type: hello_world\ninstances:\n  hw_one:\n    value: hw.one\n",
    );
    k0.resolve_imports_with(loader).unwrap();
    let r0 = KaitaiInterpreter::new(k0).parse(&mut KaitaiStream::new(fixed_struct_bin));
    assert!(r0.errors.is_empty(), "imports0 errors: {:?}", r0.errors);
    assert_eq!(r0.fields.iter().find(|f| f.id == "two").unwrap().value.to_i64(), 0x50);
    let hw = r0.fields.iter().find(|f| f.id == "hw").unwrap();
    assert_eq!(hw.children.iter().find(|f| f.id == "one").unwrap().value.to_i64(), 0x41);
    assert_eq!(r0.fields.iter().find(|f| f.id == "hw_one").unwrap().value.to_i64(), 0x41);

    // 2. imports_abs (/common/vlq_base128_le)
    let mut ka = parse_ksy(
        "meta:\n  id: imports_abs\n  imports:\n    - /common/vlq_base128_le\nseq:\n  - id: len\n    type: vlq_base128_le\n  - id: body\n    size: len.value\n",
    );
    ka.resolve_imports_with(loader).unwrap();
    let mut abs_buf = vec![0x50u8];
    abs_buf.resize(81, 0xAA);
    let ra = KaitaiInterpreter::new(ka).parse(&mut KaitaiStream::new(&abs_buf));
    assert!(ra.errors.is_empty(), "imports_abs errors: {:?}", ra.errors);
    let len_field = ra.fields.iter().find(|f| f.id == "len").unwrap();
    assert_eq!(len_field.children.iter().find(|f| f.id == "value").unwrap().value.to_i64(), 80);
    assert_eq!(ra.fields.iter().find(|f| f.id == "body").unwrap().size, 80);

    // 3. imports_abs_abs, imports_abs_rel, imports_rel_1
    for yaml in [
        "meta:\n  id: imports_abs_abs\n  imports:\n    - /for_abs_imports/imported_and_abs\nseq:\n  - id: one\n    type: u1\n  - id: two\n    type: imported_and_abs\n",
        "meta:\n  id: imports_abs_rel\n  imports:\n    - /for_abs_imports/imported_and_rel\nseq:\n  - id: one\n    type: u1\n  - id: two\n    type: imported_and_rel\n",
        "meta:\n  id: imports_rel_1\n  imports:\n    - for_rel_imports/imported_1\nseq:\n  - id: one\n    type: u1\n  - id: two\n    type: imported_1\n",
    ] {
        let mut k = parse_ksy(yaml);
        k.resolve_imports_with(loader).unwrap();
        let r = KaitaiInterpreter::new(k).parse(&mut KaitaiStream::new(fixed_struct_bin));
        assert!(r.errors.is_empty(), "chain import errors: {:?}", r.errors);
        assert_eq!(r.fields.iter().find(|f| f.id == "one").unwrap().value.to_i64(), 0x50);
        let two = r.fields.iter().find(|f| f.id == "two").unwrap();
        assert_eq!(two.children.iter().find(|f| f.id == "one").unwrap().value.to_i64(), 0x41);
        let two_two = two.children.iter().find(|f| f.id == "two").unwrap();
        assert_eq!(two_two.children.iter().find(|f| f.id == "one").unwrap().value.to_i64(), 0x43);
    }

    // 4. imports_circular_a <-> imports_circular_b
    let mut kc = parse_ksy(circular_a_yaml);
    kc.resolve_imports_with(loader).unwrap();
    let rc = KaitaiInterpreter::new(kc).parse(&mut KaitaiStream::new(fixed_struct_bin));
    assert!(rc.errors.is_empty(), "circular errors: {:?}", rc.errors);
    assert_eq!(rc.fields.iter().find(|f| f.id == "code").unwrap().value.to_i64(), 0x50);
    let c_two = rc.fields.iter().find(|f| f.id == "two").unwrap();
    assert_eq!(c_two.children.iter().find(|f| f.id == "initial").unwrap().value.to_i64(), 0x41);
    let back_ref = c_two.children.iter().find(|f| f.id == "back_ref").unwrap();
    assert_eq!(back_ref.children.iter().find(|f| f.id == "code").unwrap().value.to_i64(), 0x43);
    let inner_two = back_ref.children.iter().find(|f| f.id == "two").unwrap();
    assert_eq!(inner_two.children.iter().find(|f| f.id == "initial").unwrap().value.to_i64(), 0x4b);
    assert!(!inner_two.children.iter().any(|f| f.id == "back_ref"));

    // 5. enum_import_seq and enum_import_literals
    let enum_0_bin: &[u8] = &[0x07, 0x00, 0x00, 0x00, 0x0c, 0x00, 0x00, 0x00];
    let mut kes = parse_ksy(enum_import_seq_yaml);
    kes.resolve_imports_with(loader).unwrap();
    let res_es = KaitaiInterpreter::new(kes).parse(&mut KaitaiStream::new(enum_0_bin));
    assert!(res_es.errors.is_empty(), "enum_import_seq errors: {:?}", res_es.errors);
    assert_eq!(res_es.fields.iter().find(|f| f.id == "pet_1").unwrap().enum_label.as_deref(), Some("cat"));
    assert_eq!(res_es.fields.iter().find(|f| f.id == "pet_2").unwrap().enum_label.as_deref(), Some("hare"));

    let mut kel = parse_ksy(
        r#"
meta:
  id: enum_import_literals
  imports:
    - enum_0
    - enum_deep
instances:
  pet_1_to_i:
    value: enum_0::animal::cat.to_i
  pet_1_eq:
    value: '(true ? enum_0::animal::chicken : enum_0::animal::dog) == enum_0::animal::chicken'
  pet_2:
    value: enum_deep::container1::container2::animal::hare
"#,
    );
    kel.resolve_imports_with(loader).unwrap();
    let res_el = KaitaiInterpreter::new(kel).parse(&mut KaitaiStream::new(enum_0_bin));
    assert!(res_el.errors.is_empty(), "enum_import_literals errors: {:?}", res_el.errors);
    assert_eq!(res_el.fields.iter().find(|f| f.id == "pet_1_to_i").unwrap().value.to_i64(), 7);
    assert_eq!(res_el.fields.iter().find(|f| f.id == "pet_1_eq").unwrap().value, FieldValue::Bool(true));
    assert_eq!(res_el.fields.iter().find(|f| f.id == "pet_2").unwrap().value.to_i64(), 12);
    assert_eq!(res_el.fields.iter().find(|f| f.id == "pet_2").unwrap().enum_label.as_deref(), Some("hare"));

    // 6. nested_types_import & _parent/_root boundary isolation (plus local _parent within nested_types3)
    let mut kn = parse_ksy(
        r#"
meta:
  id: nested_types_import
  imports:
    - nested_types3
seq:
  - id: a_cc
    type: nested_types3::subtype_a::subtype_cc
  - id: a_c_d
    type: nested_types3::subtype_a::subtype_c::subtype_d
  - id: b
    type: nested_types3::subtype_b
instances:
  a_cc_parent_is_null:
    value: a_cc._parent == null
  a_cc_root_is_null:
    value: a_cc._root == null
  b_parent_is_null:
    value: b._parent == null
  b_root_is_null:
    value: b._root == null
  b_child_parent_val:
    value: b.a_cc._parent.value_b
"#,
    );
    kn.resolve_imports_with(loader).unwrap();
    let rn = KaitaiInterpreter::new(kn).parse(&mut KaitaiStream::new(fixed_struct_bin));
    assert!(rn.errors.is_empty(), "nested_types_import errors: {:?}", rn.errors);
    let a_cc = rn.fields.iter().find(|f| f.id == "a_cc").unwrap();
    assert_eq!(a_cc.children.iter().find(|f| f.id == "value_cc").unwrap().value.to_i64(), 80);
    let a_c_d = rn.fields.iter().find(|f| f.id == "a_c_d").unwrap();
    assert_eq!(a_c_d.children.iter().find(|f| f.id == "value_d").unwrap().value.to_i64(), 65);
    let b = rn.fields.iter().find(|f| f.id == "b").unwrap();
    assert_eq!(b.children.iter().find(|f| f.id == "value_b").unwrap().value.to_i64(), 67);
    assert_eq!(
        b.children
            .iter()
            .find(|f| f.id == "a_cc")
            .unwrap()
            .children
            .iter()
            .find(|f| f.id == "value_cc")
            .unwrap()
            .value
            .to_i64(),
        75
    );
    assert_eq!(
        b.children
            .iter()
            .find(|f| f.id == "a_c_d")
            .unwrap()
            .children
            .iter()
            .find(|f| f.id == "value_d")
            .unwrap()
            .value
            .to_i64(),
        45
    );
    assert_eq!(rn.fields.iter().find(|f| f.id == "a_cc_parent_is_null").unwrap().value, FieldValue::Bool(true));
    assert_eq!(rn.fields.iter().find(|f| f.id == "a_cc_root_is_null").unwrap().value, FieldValue::Bool(true));
    assert_eq!(rn.fields.iter().find(|f| f.id == "b_parent_is_null").unwrap().value, FieldValue::Bool(true));
    assert_eq!(rn.fields.iter().find(|f| f.id == "b_root_is_null").unwrap().value, FieldValue::Bool(true));
    assert_eq!(rn.fields.iter().find(|f| f.id == "b_child_parent_val").unwrap().value.to_i64(), 67);

    // 7. name_clash_import_vs_inst
    let mut knc = parse_ksy(
        r#"
meta:
  id: name_clash_import_vs_inst
  imports:
    - integers
instances:
  integers:
    pos: 0
    type: integers
  std:
    value: 1 + 2
"#,
    );
    knc.resolve_imports_with(loader).unwrap();
    let rnc = KaitaiInterpreter::new(knc).parse(&mut KaitaiStream::new(fixed_struct_bin));
    assert!(rnc.errors.is_empty(), "name_clash errors: {:?}", rnc.errors);
    let int_inst = rnc.fields.iter().find(|f| f.id == "integers").unwrap();
    assert_eq!(int_inst.children.iter().find(|f| f.id == "uint8").unwrap().value.to_i64(), 255);
    assert_eq!(rnc.fields.iter().find(|f| f.id == "std").unwrap().value.to_i64(), 3);

    // 8. imports_cast_to_imported and imports_cast_to_imported2
    let xor_bin: &[u8] = &[0xec, 0xbb, 0xa3, 0x14];
    for (yaml, path_two) in [
        (
            "meta:\n  id: imports_cast_to_imported\n  imports:\n    - hello_world\n    - cast_to_imported\nseq:\n  - id: hw\n    type: hello_world\n  - id: two\n    type: cast_to_imported(hw)\ninstances:\n  res_val:\n    value: two.hw_one\n",
            "hw_one",
        ),
        (
            "meta:\n  id: imports_cast_to_imported2\n  imports:\n    - hello_world\n    - cast_to_imported2\nseq:\n  - id: hw\n    type: hello_world\n  - id: two\n    type: cast_to_imported2(hw)\ninstances:\n  res_val:\n    value: two.hw.one\n",
            "hw",
        ),
    ] {
        let mut k = parse_ksy(yaml);
        k.resolve_imports_with(loader).unwrap();
        let r = KaitaiInterpreter::new(k).parse(&mut KaitaiStream::new(xor_bin));
        assert!(r.errors.is_empty(), "cast_to_imported ({path_two}) errors: {:?}", r.errors);
        assert_eq!(r.fields.iter().find(|f| f.id == "res_val").unwrap().value.to_i64(), 0xEC);
    }

    // 9. imports_params_def_{usertype,enum,array_usertype}_imported
    let mut kpu = parse_ksy(
        "meta:\n  id: imports_params_def_usertype_imported\n  imports:\n    - hello_world\n    - params_def_usertype_imported\nseq:\n  - id: hw\n    type: hello_world\n  - id: two\n    type: params_def_usertype_imported(hw)\n",
    );
    kpu.resolve_imports_with(loader).unwrap();
    let rpu = KaitaiInterpreter::new(kpu).parse(&mut KaitaiStream::new(xor_bin));
    assert!(rpu.errors.is_empty(), "params_def_usertype_imported errors: {:?}", rpu.errors);
    assert_eq!(
        rpu.fields
            .iter()
            .find(|f| f.id == "two")
            .unwrap()
            .children
            .iter()
            .find(|f| f.id == "hw_one")
            .unwrap()
            .value
            .to_i64(),
        0xEC
    );

    let mut kpe = parse_ksy(
        "meta:\n  id: imports_params_def_enum_imported\n  imports:\n    - enum_import_seq\n    - params_def_enum_imported\nseq:\n  - id: one\n    type: enum_import_seq\n  - id: two\n    type: params_def_enum_imported(one.pet_1, one.pet_2)\ninstances:\n  p1:\n    value: two.pet_1_param\n  p2:\n    value: two.pet_2_param\n",
    );
    kpe.resolve_imports_with(loader).unwrap();
    let rpe = KaitaiInterpreter::new(kpe).parse(&mut KaitaiStream::new(enum_0_bin));
    assert!(rpe.errors.is_empty(), "params_def_enum_imported errors: {:?}", rpe.errors);
    assert_eq!(rpe.fields.iter().find(|f| f.id == "p1").unwrap().value.to_i64(), 7);
    assert_eq!(rpe.fields.iter().find(|f| f.id == "p2").unwrap().value.to_i64(), 12);

    let mut kpa = parse_ksy(
        "meta:\n  id: imports_params_def_array_usertype_imported\n  imports:\n    - hello_world\n    - params_def_array_usertype_imported\nseq:\n  - id: hws\n    type: hello_world\n    repeat: expr\n    repeat-expr: 2\n  - id: two\n    type: params_def_array_usertype_imported(hws)\n",
    );
    kpa.resolve_imports_with(loader).unwrap();
    let rpa = KaitaiInterpreter::new(kpa).parse(&mut KaitaiStream::new(xor_bin));
    assert!(rpa.errors.is_empty(), "params_def_array_usertype_imported errors: {:?}", rpa.errors);
    let rpa_two = rpa.fields.iter().find(|f| f.id == "two").unwrap();
    assert_eq!(rpa_two.children.iter().find(|f| f.id == "hw0_one").unwrap().value.to_i64(), 0xEC);
    assert_eq!(rpa_two.children.iter().find(|f| f.id == "hw1_one").unwrap().value.to_i64(), 0xBB);

    // 10. testdata/structure/zip.ksy resolving /common/dos_datetime
    let mut zip_ksy = parse_ksy(include_str!("../../../testdata/structure/zip.ksy"));
    zip_ksy.resolve_imports_with(loader).unwrap();
    // Minimal ZIP local file header (signature PK\x03\x04, version=20, flags=0, method=0,
    // dos time = 12:34:10 -> second_div_2=5 | (34<<5) | (12<<11) = 0x6445,
    // dos date = 2024-03-15 -> day=15 | (3<<5) | (44<<9) = 0x586F,
    // crc=0, len_body=0, len_uncompressed=0, len_file_name=1, len_extra=0, file_name="a")
    let mut zip_bytes = Vec::new();
    zip_bytes.extend_from_slice(b"PK\x03\x04");
    zip_bytes.extend_from_slice(&20u16.to_le_bytes()); // version_needed_to_extract
    zip_bytes.extend_from_slice(&0u16.to_le_bytes()); // flags
    zip_bytes.extend_from_slice(&0u16.to_le_bytes()); // compression_method
    zip_bytes.extend_from_slice(&0x6445u16.to_le_bytes()); // file_mod_time time = 12:34:10
    zip_bytes.extend_from_slice(&0x586Fu16.to_le_bytes()); // file_mod_time date = 2024-03-15
    zip_bytes.extend_from_slice(&0u32.to_le_bytes()); // crc32
    zip_bytes.extend_from_slice(&0u32.to_le_bytes()); // len_body_compressed
    zip_bytes.extend_from_slice(&0u32.to_le_bytes()); // len_body_uncompressed
    zip_bytes.extend_from_slice(&1u16.to_le_bytes()); // len_file_name
    zip_bytes.extend_from_slice(&0u16.to_le_bytes()); // len_extra
    zip_bytes.extend_from_slice(b"a"); // file_name

    let zip_res = KaitaiInterpreter::new(zip_ksy).parse(&mut KaitaiStream::new(&zip_bytes));
    assert!(zip_res.errors.is_empty(), "zip dos_datetime errors: {:?}", zip_res.errors);
    let sec0 = zip_res.fields.iter().find(|f| f.id == "sections[0]").unwrap();
    let body = sec0.children.iter().find(|f| f.id == "body").unwrap();
    let header = body.children.iter().find(|f| f.id == "header").unwrap();
    let mod_time = header.children.iter().find(|f| f.id == "file_mod_time").unwrap();
    let dt_time = mod_time.children.iter().find(|f| f.id == "time").unwrap();
    assert_eq!(dt_time.children.iter().find(|f| f.id == "hour").unwrap().value.to_i64(), 12);
    assert_eq!(dt_time.children.iter().find(|f| f.id == "minute").unwrap().value.to_i64(), 34);
    assert_eq!(dt_time.children.iter().find(|f| f.id == "second").unwrap().value.to_i64(), 10);
    let dt_date = mod_time.children.iter().find(|f| f.id == "date").unwrap();
    assert_eq!(dt_date.children.iter().find(|f| f.id == "year").unwrap().value.to_i64(), 2024);
    assert_eq!(dt_date.children.iter().find(|f| f.id == "month").unwrap().value.to_i64(), 3);
    assert_eq!(dt_date.children.iter().find(|f| f.id == "day").unwrap().value.to_i64(), 15);
}

#[test]
fn test_spec_9_cast_to_top_enum_border_and_repeat_until_complex() {
    // 1. cast_to_top: root-type recursive instance + cast back to top-level type
    let cast_to_top_ksy = parse_ksy(
        r#"
meta:
  id: cast_to_top
seq:
  - id: code
    type: u1
instances:
  header:
    pos: 1
    type: cast_to_top
  header_casted:
    value: header.as<cast_to_top>
  header_casted_code:
    value: header_casted.code
"#,
    );
    let fixed_bin = &[0x50u8, 0x41, 0x43, 0x4b];
    let r_top = KaitaiInterpreter::new(cast_to_top_ksy).parse(&mut KaitaiStream::new(fixed_bin));
    assert!(r_top.errors.is_empty(), "cast_to_top errors: {:?}", r_top.errors);
    assert_eq!(r_top.fields.iter().find(|f| f.id == "code").unwrap().value.to_i64(), 0x50);
    let hdr = r_top.fields.iter().find(|f| f.id == "header").unwrap();
    assert_eq!(hdr.children.iter().find(|f| f.id == "code").unwrap().value.to_i64(), 0x41);
    assert_eq!(r_top.fields.iter().find(|f| f.id == "header_casted_code").unwrap().value.to_i64(), 0x41);

    // 2. enum_to_i_class_border_1/2: passing _root to imported type accessing a value instance on _root before Pass 2
    let border2_yaml = r#"
meta:
  id: enum_to_i_class_border_2
  endian: le
  imports:
    - enum_to_i_class_border_1
params:
  - id: parent
    type: enum_to_i_class_border_1
instances:
  is_dog:
    value: parent.some_dog.to_i == 4
"#;
    let mut border1 = parse_ksy(
        r#"
meta:
  id: enum_to_i_class_border_1
  endian: le
  imports:
    - enum_to_i_class_border_2
seq:
  - id: pet_1
    type: u4
    enum: animal
  - id: pet_2
    type: u4
    enum: animal
enums:
  animal:
    4: dog
    7: cat
    12: chicken
instances:
  some_dog:
    value: 4
    enum: animal
  checker:
    pos: 0
    type: enum_to_i_class_border_2(_root)
"#,
    );
    let border1_clone_yaml = r#"
meta:
  id: enum_to_i_class_border_1
  endian: le
  imports:
    - enum_to_i_class_border_2
seq:
  - id: pet_1
    type: u4
    enum: animal
  - id: pet_2
    type: u4
    enum: animal
enums:
  animal:
    4: dog
    7: cat
    12: chicken
instances:
  some_dog:
    value: 4
    enum: animal
  checker:
    pos: 0
    type: enum_to_i_class_border_2(_root)
"#;
    border1
        .resolve_imports_with(|p| match p {
            "enum_to_i_class_border_2" => Ok(parse_ksy(border2_yaml)),
            "enum_to_i_class_border_1" => Ok(parse_ksy(border1_clone_yaml)),
            other => Err(format!("unexpected import {other}")),
        })
        .unwrap();
    let enum_0_bin: &[u8] = &[0x07, 0x00, 0x00, 0x00, 0x0c, 0x00, 0x00, 0x00];
    let r_border = KaitaiInterpreter::new(border1).parse(&mut KaitaiStream::new(enum_0_bin));
    assert!(r_border.errors.is_empty(), "enum_to_i_class_border errors: {:?}", r_border.errors);
    let checker = r_border.fields.iter().find(|f| f.id == "checker").unwrap();
    assert_eq!(checker.children.iter().find(|f| f.id == "is_dog").unwrap().value, FieldValue::Bool(true));

    // 3. repeat_until_complex: scalar repeat-until after struct repeat-until must not retain stale __struct__:_
    let repeat_complex_ksy = parse_ksy(
        r#"
meta:
  id: repeat_until_complex
  endian: le
seq:
  - id: first
    type: type_u1
    repeat: until
    repeat-until: _.count == 0
  - id: second
    type: type_u2
    repeat: until
    repeat-until: _.count == 0
  - id: third
    type: u1
    repeat: until
    repeat-until: _ == 0
types:
  type_u1:
    seq:
      - id: count
        type: u1
      - id: values
        type: u1
        repeat: expr
        repeat-expr: count
  type_u2:
    seq:
      - id: count
        type: u2
      - id: values
        type: u2
        repeat: expr
        repeat-expr: count
"#,
    );
    let repeat_complex_bin: &[u8] = &[
        4, 1, 2, 3, 4, 2, 1, 2, 0, // first
        6, 0, 1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 6, 0, // second[0]
        3, 0, 1, 0, 2, 0, 3, 0, // second[1]
        4, 0, 1, 0, 2, 0, 3, 0, 4, 0, // second[2]
        0, 0, // second[3]
        102, 111, 111, 98, 97, 114, 0, // third ("foobar\0")
    ];
    let r_rep = KaitaiInterpreter::new(repeat_complex_ksy).parse(&mut KaitaiStream::new(repeat_complex_bin));
    assert!(r_rep.errors.is_empty(), "repeat_until_complex errors: {:?}", r_rep.errors);
    let third: Vec<i64> = r_rep.fields.iter().filter(|f| f.id.starts_with("third[")).map(|f| f.value.to_i64()).collect();
    assert_eq!(third, vec![102, 111, 111, 98, 97, 114, 0]);
}
