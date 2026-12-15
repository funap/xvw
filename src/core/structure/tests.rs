use crate::core::structure::types::FieldValue;
use crate::core::structure::{KaitaiInterpreter, KaitaiStream, KsyDefinition};

fn parse_ksy_yaml(yaml: &str) -> KsyDefinition {
    serde_yaml::from_str(yaml).expect("Failed to parse YAML")
}

#[test]
fn test_endian_explicit() {
    let yaml = r#"
meta:
  id: test_endian
seq:
  - id: val1
    type: u2le
  - id: val2
    type: u4be
"#;
    let ksy = parse_ksy_yaml(yaml);
    let data = vec![0x01, 0x02, 0x00, 0x00, 0x00, 0x05];
    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields.len(), 2);
    assert_eq!(result.fields[0].id, "val1");
    if let FieldValue::U16(v) = result.fields[0].value {
        assert_eq!(v, 0x0201); // little endian
    } else {
        panic!("Wrong type");
    }

    assert_eq!(result.fields[1].id, "val2");
    if let FieldValue::U32(v) = result.fields[1].value {
        assert_eq!(v, 5); // big endian
    } else {
        panic!("Wrong type");
    }
}

#[test]
fn test_switch_on() {
    let yaml = r#"
meta:
  id: test_switch
seq:
  - id: tag
    type: u1
  - id: body
    type:
      switch-on: tag
      cases:
        1: u2le
        2: u4le
"#;
    let ksy = parse_ksy_yaml(yaml);
    let data = vec![0x01, 0xFF, 0x00];
    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy.clone());
    let result1 = interpreter.parse(&mut stream);

    assert_eq!(result1.fields.len(), 2);
    if let FieldValue::U16(v) = result1.fields[1].value {
        assert_eq!(v, 0xFF);
    } else {
        panic!("Expected U16");
    }

    let data2 = vec![0x02, 0x11, 0x22, 0x33, 0x44];
    let mut stream2 = KaitaiStream::new(&data2);
    let interpreter2 = KaitaiInterpreter::new(ksy);
    let result2 = interpreter2.parse(&mut stream2);

    assert_eq!(result2.fields.len(), 2);
    if let FieldValue::U32(v) = result2.fields[1].value {
        assert_eq!(v, 0x44332211);
    } else {
        panic!("Expected U32");
    }
}

#[test]
fn test_size_eos() {
    let yaml = r#"
meta:
  id: test_eos
seq:
  - id: first
    type: u1
  - id: rest
    size-eos: true
"#;
    let ksy = parse_ksy_yaml(yaml);
    let data = vec![0xAA, 0xBB, 0xCC, 0xDD];
    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields.len(), 2);
    assert_eq!(result.fields[1].size, 3);
    if let FieldValue::Bytes(b) = &result.fields[1].value {
        assert_eq!(b, &[0xBB, 0xCC, 0xDD]);
    } else {
        panic!("Expected Bytes");
    }
}

#[test]
fn test_bit_fields_parsing() {
    let yaml = r#"
meta:
  id: test_bits
seq:
  - id: part1
    type: b4
  - id: part2
    type: b4
  - id: part3
    type: b8
"#;
    let ksy = parse_ksy_yaml(yaml);
    // 0b1011_0011 (0xB3), 0b0101_1010 (0x5A)
    // part1: 4 bits -> 0b1011 (11)
    // part2: 4 bits -> 0b0011 (3)
    // part3: 8 bits -> 0x5A (90)
    let data = vec![0xB3, 0x5A];
    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields.len(), 3);

    assert_eq!(result.fields[0].id, "part1");
    if let FieldValue::U64(v) = result.fields[0].value {
        assert_eq!(v, 11);
    } else {
        panic!("Expected U64");
    }

    assert_eq!(result.fields[1].id, "part2");
    if let FieldValue::U64(v) = result.fields[1].value {
        assert_eq!(v, 3);
    } else {
        panic!("Expected U64");
    }

    assert_eq!(result.fields[2].id, "part3");
    if let FieldValue::U64(v) = result.fields[2].value {
        assert_eq!(v, 90);
    } else {
        panic!("Expected U64");
    }
}

#[test]
fn test_process_xor() {
    let yaml = r#"
meta:
  id: test_xor
seq:
  - id: key
    type: u1
  - id: body
    size: 4
    process: xor(key)
"#;
    let ksy = parse_ksy_yaml(yaml);
    let data = vec![0x55, 0x11 ^ 0x55, 0x22 ^ 0x55, 0x33 ^ 0x55, 0x44 ^ 0x55];
    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields.len(), 2);
    assert_eq!(result.fields[1].id, "body");
    if let FieldValue::Bytes(ref b) = result.fields[1].value {
        assert_eq!(b, &[0x11, 0x22, 0x33, 0x44]);
    } else {
        panic!("Expected Bytes");
    }
}

#[test]
fn test_process_zlib() {
    // Zlib compressed "Hello"
    let compressed = vec![120, 156, 243, 72, 205, 201, 201, 7, 0, 5, 140, 1, 245];

    let yaml = r#"
meta:
  id: test_zlib
seq:
  - id: body
    size: 13
    process: zlib
"#;
    let ksy = parse_ksy_yaml(yaml);
    let mut stream = KaitaiStream::new(&compressed);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields.len(), 1);
    if let FieldValue::Bytes(ref b) = result.fields[0].value {
        assert_eq!(std::str::from_utf8(b).unwrap(), "Hello");
    } else {
        panic!("Expected Bytes");
    }
}

#[test]
fn test_ensure_fixed_contents() {
    let yaml = r#"
meta:
  id: test_fixed
seq:
  - id: magic
    contents: [0x89, "PNG"]
  - id: rest
    size: 1
"#;
    let ksy = parse_ksy_yaml(yaml);
    let data = vec![0x89, b'P', b'N', b'G', 0xFF];
    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.errors.len(), 0);
    assert_eq!(result.fields.len(), 2);

    // Test invalid magic
    let invalid_data = vec![0x89, b'P', b'D', b'G', 0xFF];
    let mut stream2 = KaitaiStream::new(&invalid_data);
    let interpreter2 = KaitaiInterpreter::new(parse_ksy_yaml(yaml));
    let result2 = interpreter2.parse(&mut stream2);
    assert_eq!(result2.errors.len(), 1);
    assert_eq!(result2.errors[0].kind, crate::core::structure::types::ParseErrorKind::ContentsMismatch);
}

#[test]
fn test_expression_bitwise() {
    use crate::core::structure::expression::{EvalContext, ExprEvaluator};
    use std::collections::HashMap;
    let mut values = HashMap::new();
    values.insert("flags".to_string(), 0b1010_1100);

    let string_values = HashMap::new();
    let base_path = vec![];
    let enums = HashMap::new();

    let ctx = EvalContext {
        values: &values,
        string_values: &string_values,
        byte_arrays: &crate::core::structure::expression::G_EMPTY_BYTE_MAP,
        array_values: &crate::core::structure::expression::G_EMPTY_ARRAY_MAP,
        base_path: &base_path,
        active_io_prefixes: &[],
        stream_eof: false,
        stream_size: 0,
        stream_pos: 0,
        enums: &enums,
        errors: None,
        instance_resolver: None,
        ..EvalContext::default()
    };

    assert_eq!(ExprEvaluator::eval_i64("flags & 0b1000_0000", &ctx), 128);
    assert_eq!(ExprEvaluator::eval_i64("flags | 0x03", &ctx), 0b1010_1111);
    assert_eq!(ExprEvaluator::eval_i64("1 << 3", &ctx), 8);
}

#[test]
fn test_term_multi_backtrack() {
    let data = vec![0xAA, 0xAA, 0xBB, 0xCC];
    let mut stream = KaitaiStream::new(&data);
    let terminator = vec![0xAA, 0xBB];
    let res = stream.read_bytes_term_multi(&terminator, false, true, true);
    assert_eq!(res, Some(vec![0xAA])); // should consume AA, AA, BB and return AA
    assert_eq!(stream.pos(), 3);
}

#[test]
fn test_term_eos_error() {
    let data = vec![0x11, 0x22, 0x33];
    let mut stream = KaitaiStream::new(&data);
    let res = stream.read_bytes_term(0x00, false, true, true);
    assert_eq!(res, None); // terminator not found, and eos_error is true
}

#[test]
fn test_expression_zero_division() {
    use crate::core::structure::expression::{EvalContext, ExprEvaluator};
    use std::collections::HashMap;

    let values = HashMap::new();
    let string_values = HashMap::new();
    let base_path = vec![];
    let enums = HashMap::new();
    let errors = std::cell::RefCell::new(Vec::new());

    let ctx = EvalContext {
        values: &values,
        string_values: &string_values,
        byte_arrays: &crate::core::structure::expression::G_EMPTY_BYTE_MAP,
        array_values: &crate::core::structure::expression::G_EMPTY_ARRAY_MAP,
        base_path: &base_path,
        active_io_prefixes: &[],
        stream_eof: false,
        stream_size: 0,
        stream_pos: 0,
        enums: &enums,
        errors: Some(&errors),
        instance_resolver: None,
        ..EvalContext::default()
    };

    let res = ExprEvaluator::eval_i64("10 / 0", &ctx);
    assert_eq!(res, 0);
    assert!(!errors.borrow().is_empty());
}

#[test]
fn test_expr_ast_compilation_and_evaluation() {
    use crate::core::structure::expression::{EvalContext, ExprAST, ExprEvaluator};
    use std::collections::HashMap;

    let mut values = HashMap::new();
    values.insert("header.len".to_string(), 16);
    values.insert("flags".to_string(), 0x05);

    let string_values = HashMap::new();
    let base_path = vec!["header".to_string()];
    let enums = HashMap::new();
    let errors = std::cell::RefCell::new(Vec::new());

    let ctx = EvalContext {
        values: &values,
        string_values: &string_values,
        byte_arrays: &crate::core::structure::expression::G_EMPTY_BYTE_MAP,
        array_values: &crate::core::structure::expression::G_EMPTY_ARRAY_MAP,
        base_path: &base_path,
        active_io_prefixes: &[],
        stream_eof: false,
        stream_size: 100,
        stream_pos: 0,
        enums: &enums,
        errors: Some(&errors),
        instance_resolver: None,
        ..EvalContext::default()
    };

    let ast = ExprAST::compile("flags & 0x01 != 0 ? len * 2 : 0").expect("Failed to compile AST");
    let val = ExprEvaluator::eval_ast_i64(&ast, &ctx);
    assert_eq!(val, 32);
}

#[test]
fn test_ast_member_access_with_base_path() {
    use crate::core::structure::expression::{EvalContext, ExprAST, ExprEvaluator};
    use std::collections::HashMap;

    let mut values = HashMap::new();
    values.insert("header.sub.val".to_string(), 42);

    let string_values = HashMap::new();
    let base_path = vec!["header".to_string()];
    let enums = HashMap::new();

    let ctx = EvalContext {
        values: &values,
        string_values: &string_values,
        byte_arrays: &crate::core::structure::expression::G_EMPTY_BYTE_MAP,
        array_values: &crate::core::structure::expression::G_EMPTY_ARRAY_MAP,
        base_path: &base_path,
        active_io_prefixes: &[],
        stream_eof: false,
        stream_size: 100,
        stream_pos: 0,
        enums: &enums,
        errors: None,
        instance_resolver: None,
        ..EvalContext::default()
    };

    let ast = ExprAST::compile("sub.val").expect("Failed to compile AST");
    let val = ExprEvaluator::eval_ast_i64(&ast, &ctx);
    assert_eq!(val, 42);
}

#[test]
fn test_editor_reparse_structure_on_command() {
    use crate::core::command::DocumentEdit;
    use crate::core::document::Document;
    use crate::core::editor::Editor;
    use std::sync::{Arc, RwLock};

    let ksy_yaml = r#"
meta:
  id: test_reparse
seq:
  - id: len
    type: u1
  - id: data
    size: len
"#;
    let ksy = Arc::new(parse_ksy_yaml(ksy_yaml));
    let buffer = crate::core::buffer::Buffer::new(vec![0x02, 0xAA, 0xBB]);
    let doc = Arc::new(RwLock::new(Document::new(std::path::PathBuf::from("test.bin"), buffer)));
    let mut editor = Editor::new(doc);
    editor.set_kaitai_definition(ksy);

    assert_eq!(editor.parse_result().as_ref().unwrap().fields.len(), 2);
    assert_eq!(editor.parse_result().as_ref().unwrap().fields[1].size, 2);

    // Apply edit that changes `len` from 2 to 1
    editor.set_cursor_offset(0);
    editor.apply_edit(DocumentEdit::insert(0, vec![0x01]));
    assert!(editor.pending_structure_reparse().is_some());
    editor.reparse_structure();

    assert_eq!(editor.parse_result().as_ref().unwrap().fields[1].size, 1);

    // Undo edit
    editor.undo();
    assert!(editor.pending_structure_reparse().is_some());
    editor.reparse_structure();
    assert_eq!(editor.parse_result().as_ref().unwrap().fields[1].size, 2);
}

#[test]
fn test_shared_structure_parse_result_across_split_editors() {
    use crate::core::document::Document;
    use crate::core::editor::Editor;
    use std::sync::{Arc, RwLock};

    let ksy_yaml = r#"
meta:
  id: test_shared
seq:
  - id: len
    type: u1
  - id: body
    size: len
"#;
    let ksy = Arc::new(parse_ksy_yaml(ksy_yaml));
    let buffer = crate::core::buffer::Buffer::new(vec![0x02, 0xAA, 0xBB]);
    let doc = Arc::new(RwLock::new(Document::new(std::path::PathBuf::from("test_shared.bin"), buffer)));
    let mut editor1 = Editor::new(doc.clone());
    let editor2 = Editor::new(doc.clone());

    editor1.set_kaitai_definition(ksy);

    // editor2 immediately sees the parsed structure through the shared lock
    assert_eq!(editor2.parse_result().as_ref().unwrap().fields.len(), 2);
    assert_eq!(editor2.parse_result().as_ref().unwrap().fields[1].size, 2);
}

#[test]
fn test_split_editor_edit_requests_async_reparse_instead_of_sync_parse() {
    use crate::core::command::DocumentEdit;
    use crate::core::document::Document;
    use crate::core::editor::Editor;
    use std::sync::{Arc, RwLock};

    let ksy_yaml = r#"
meta:
  id: test_split_async
seq:
  - id: len
    type: u1
  - id: body
    size: len
"#;
    let ksy = Arc::new(parse_ksy_yaml(ksy_yaml));
    let buffer = crate::core::buffer::Buffer::new(vec![0x02, 0xAA, 0xBB]);
    let doc = Arc::new(RwLock::new(Document::new(std::path::PathBuf::from("test_split_async.bin"), buffer)));
    let mut editor1 = Editor::new(doc.clone());
    let mut editor2 = Editor::new(doc.clone());

    editor1.structure.start_async_parse(3, Arc::new(std::sync::atomic::AtomicBool::new(false)));
    editor1.set_ksy_definition(ksy);
    assert!(!editor2.structure.is_async);

    // Editing via the split pane whose local `is_async` was initially false
    // must schedule an async reparse instead of running synchronous parsing.
    editor2.set_cursor_offset(0);
    assert!(editor2.apply_edit(DocumentEdit::insert(0, vec![0x01])));

    assert!(editor2.structure.is_async);
    assert!(editor2.structure.is_parsing());
    let (target, generation) = editor2.pending_structure_reparse().expect("async reparse must be requested");
    let crate::core::editor::structure_state::StructureReparseTarget::Kaitai(pending_ksy) = target else {
        panic!("expected Kaitai reparse target");
    };
    assert_eq!(pending_ksy.meta.id, "test_split_async");
    assert!(editor2.parse_result().as_ref().unwrap().fields.is_empty());
    assert!(editor2.take_structure_reparse_request(generation).is_some());
}

#[test]
fn test_parse_zip_ksy() {
    let zip_ksy_content = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/structure/zip.ksy"));

    let ksy: KsyDefinition = serde_yaml::from_str(zip_ksy_content).expect("zip.ksy YAML deserialization failed");

    // Construct a minimal valid ZIP binary in memory:
    // Local File Header + File name ("test.txt") + Body ("hello") + Central Dir + End of Central Dir
    let mut sample_zip = Vec::new();
    // Local File Header magic: PK\x03\x04
    sample_zip.extend_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
    // version needed (2 bytes): 20
    sample_zip.extend_from_slice(&[20, 0]);
    // flags (2 bytes): 0
    sample_zip.extend_from_slice(&[0, 0]);
    // compression method (2 bytes): 0 (store)
    sample_zip.extend_from_slice(&[0, 0]);
    // mod time (4 bytes): 0
    sample_zip.extend_from_slice(&[0, 0, 0, 0]);
    // crc32 (4 bytes): 0
    sample_zip.extend_from_slice(&[0, 0, 0, 0]);
    // compressed size (4 bytes): 5
    sample_zip.extend_from_slice(&[5, 0, 0, 0]);
    // uncompressed size (4 bytes): 5
    sample_zip.extend_from_slice(&[5, 0, 0, 0]);
    // len_file_name (2 bytes): 8 ("test.txt")
    sample_zip.extend_from_slice(&[8, 0]);
    // len_extra (2 bytes): 0
    sample_zip.extend_from_slice(&[0, 0]);
    // file_name: "test.txt"
    sample_zip.extend_from_slice(b"test.txt");
    // body: "hello"
    sample_zip.extend_from_slice(b"hello");

    let mut stream = KaitaiStream::new(&sample_zip);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert!(!result.fields.is_empty(), "Parsed fields should not be empty");
    assert_eq!(result.fields[0].id, "sections[0]");
    assert_eq!(result.fields[0].children.len(), 3); // magic, section_type, body
}

#[test]
fn test_parse_realistic_zip_with_switch_on() {
    let zip_ksy = r#"
meta:
  id: zip
  endian: le
seq:
  - id: sections
    type: pk_section
    repeat: eos
types:
  pk_section:
    seq:
      - id: magic
        contents: "PK"
      - id: section_type
        type: u2
      - id: body
        type:
          switch-on: section_type
          cases:
            0x0403: local_file
            0x0201: central_dir_entry
            0x0605: end_of_central_dir
  local_file:
    seq:
      - id: header
        type: local_file_header
      - id: body
        size: header.len_body
  local_file_header:
    seq:
      - id: version
        type: u2
      - id: flags
        type: u2
      - id: compression_method
        type: u2
      - id: file_mod_time
        type: u2
      - id: file_mod_date
        type: u2
      - id: crc32
        type: u4
      - id: len_body_compressed
        type: u4
      - id: len_body_uncompressed
        type: u4
      - id: len_file_name
        type: u2
      - id: len_extra
        type: u2
      - id: file_name
        type: str
        size: len_file_name
        encoding: UTF-8
      - id: extra
        size: len_extra
    instances:
      len_body:
        value: len_body_compressed
  central_dir_entry:
    seq:
      - id: version_made_by
        type: u2
      - id: version_needed
        type: u2
      - id: flags
        type: u2
      - id: compression_method
        type: u2
      - id: file_mod_time
        type: u2
      - id: file_mod_date
        type: u2
      - id: crc32
        type: u4
      - id: len_body_compressed
        type: u4
      - id: len_body_uncompressed
        type: u4
      - id: len_file_name
        type: u2
      - id: len_extra
        type: u2
      - id: len_comment
        type: u2
      - id: disk_number_start
        type: u2
      - id: int_file_attr
        type: u2
      - id: ext_file_attr
        type: u4
      - id: ofs_local_header
        type: u4
      - id: file_name
        type: str
        size: len_file_name
        encoding: UTF-8
      - id: extra
        size: len_extra
      - id: comment
        size: len_comment
    instances:
      local_header:
        pos: ofs_local_header
        type: pk_section
  end_of_central_dir:
    seq:
      - id: disk_number
        type: u2
      - id: disk_number_cd
        type: u2
      - id: num_entries_this_disk
        type: u2
      - id: num_entries_total
        type: u2
      - id: ofs_central_dir
        type: u4
      - id: len_central_dir
        type: u4
      - id: len_comment
        type: u2
      - id: comment
        size: len_comment
"#;
    let ksy = parse_ksy_yaml(zip_ksy);

    // Build valid zip: Local file + Central dir + End of central dir
    let mut sample = Vec::new();
    // 1. Local File: PK\x03\x04
    sample.extend_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
    sample.extend_from_slice(&[20, 0]); // version
    sample.extend_from_slice(&[0, 0]); // flags
    sample.extend_from_slice(&[0, 0]); // comp method
    sample.extend_from_slice(&[0, 0, 0, 0]); // time + date
    sample.extend_from_slice(&[0, 0, 0, 0]); // crc
    sample.extend_from_slice(&[5, 0, 0, 0]); // compressed
    sample.extend_from_slice(&[5, 0, 0, 0]); // uncompressed
    sample.extend_from_slice(&[8, 0]); // name len
    sample.extend_from_slice(&[0, 0]); // extra len
    sample.extend_from_slice(b"test.txt");
    sample.extend_from_slice(b"hello");

    // 2. Central Dir: PK\x01\x02
    let cd_ofs = sample.len();
    sample.extend_from_slice(&[0x50, 0x4B, 0x01, 0x02]);
    sample.extend_from_slice(&[20, 0]); // made by
    sample.extend_from_slice(&[20, 0]); // needed
    sample.extend_from_slice(&[0, 0]); // flags
    sample.extend_from_slice(&[0, 0]); // comp
    sample.extend_from_slice(&[0, 0, 0, 0]); // time + date
    sample.extend_from_slice(&[0, 0, 0, 0]); // crc
    sample.extend_from_slice(&[5, 0, 0, 0]); // comp len
    sample.extend_from_slice(&[5, 0, 0, 0]); // uncomp len
    sample.extend_from_slice(&[8, 0]); // name len
    sample.extend_from_slice(&[0, 0]); // extra len
    sample.extend_from_slice(&[0, 0]); // comment len
    sample.extend_from_slice(&[0, 0]); // disk
    sample.extend_from_slice(&[0, 0]); // int attr
    sample.extend_from_slice(&[0, 0, 0, 0]); // ext attr
    sample.extend_from_slice(&[0, 0, 0, 0]); // local header ofs
    sample.extend_from_slice(b"test.txt");

    // 3. End of Central Dir: PK\x05\x06
    let cd_len = sample.len() - cd_ofs;
    sample.extend_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
    sample.extend_from_slice(&[0, 0]); // disk
    sample.extend_from_slice(&[0, 0]); // cd disk
    sample.extend_from_slice(&[1, 0]); // num entries disk
    sample.extend_from_slice(&[1, 0]); // num entries total
    sample.extend_from_slice(&(cd_ofs as u32).to_le_bytes()); // ofs cd
    sample.extend_from_slice(&(cd_len as u32).to_le_bytes()); // len cd
    sample.extend_from_slice(&[0, 0]); // comment len

    let total_size = sample.len();
    let mut stream = KaitaiStream::new(&sample);
    let interpreter = KaitaiInterpreter::new(ksy);

    let mut progress_list = Vec::new();
    let result = interpreter.parse_with_progress(&mut stream, |p| {
        progress_list.push((p.parsed_offset, p.total_bytes, p.is_done));
    });

    assert_eq!(result.total_parsed_bytes, total_size, "Full zip file should be completely parsed");
    assert_eq!(result.fields.len(), 3, "3 sections expected (local_file, central_dir, eocd)");
    assert!(result.errors.is_empty(), "No parse errors expected: {:?}", result.errors);

    let last_p = progress_list.last().unwrap();
    assert_eq!(last_p.0, total_size);
    assert_eq!(last_p.1, total_size);
    assert!(last_p.2, "Final progress should have is_done = true");
}

#[test]
fn test_repeat_eos_stops_on_contents_mismatch() {
    let yaml = r#"
meta:
  id: test_repeat_mismatch
  endian: le
seq:
  - id: items
    type: item
    repeat: eos
types:
  item:
    seq:
      - id: magic
        contents: "PK"
      - id: data_len
        type: u2
      - id: data
        size: data_len
"#;
    let ksy = parse_ksy_yaml(yaml);

    // Item 0: PK + len 4 + 4 bytes data (valid)
    // Next bytes: not "PK" (garbage payload like deflate compressed stream)
    let mut data = Vec::new();
    data.extend_from_slice(b"PK");
    data.extend_from_slice(&[4, 0]);
    data.extend_from_slice(b"ABCD");
    // Invalid magic follows
    data.extend_from_slice(&[0xD4, 0xBD, 0x7B, 0x7C, 0x53, 0x55]);

    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    // Should only have parsed the first item (item 0), and stopped at offset 10 where mismatch occurred
    assert_eq!(result.fields.len(), 1, "Only the first valid item should be parsed");
    assert_eq!(result.total_parsed_bytes, 10);
    assert_eq!(result.errors.len(), 1);
    assert_eq!(result.errors[0].kind, crate::core::structure::types::ParseErrorKind::ContentsMismatch);
    assert_eq!(result.errors[0].offset, 10);
}

#[test]
fn test_zero_sized_body_does_not_leak_into_next_zip_section_description() {
    let zip_ksy = r#"
meta:
  id: zip_zero_body
  endian: le
seq:
  - id: sections
    type: pk_section
    repeat: eos
types:
  pk_section:
    seq:
      - id: magic
        contents: 'PK'
      - id: section_type
        type: u2
      - id: body
        type:
          switch-on: section_type
          cases:
            0x0403: local_file
            0x0605: end_of_central_dir
  local_file:
    seq:
      - id: header
        type: local_file_header
      - id: body
        size: header.compressed_size
  local_file_header:
    seq:
      - id: compressed_size
        type: u4
  end_of_central_dir:
    seq:
      - id: marker
        type: u1
"#;
    let ksy = parse_ksy_yaml(zip_ksy);

    // A zero-length local-file body ends exactly where the next PK section
    // starts. The empty leaf must remain in the parse tree but must not be
    // selected as a description for the next section's data row.
    let data = [
        0x50, 0x4B, 0x03, 0x04, // local-file signature
        0x00, 0x00, 0x00, 0x00, // header.compressed_size = 0
        0x50, 0x4B, 0x05, 0x06, // end-of-central-directory signature
        0xAA,
    ];
    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(ksy).parse(&mut stream);

    assert_eq!(result.fields.len(), 2);
    let local_section = &result.fields[0];
    assert_eq!(local_section.id, "sections[0]");
    assert_eq!(local_section.offset, 0);
    assert_eq!(local_section.size, 8);

    let local_file = &local_section.children[2];
    assert_eq!(local_file.id, "body");
    assert_eq!(local_file.field_type, "local_file");
    let local_file_index = result
        .find_container_structs_starting_at(4, 4)
        .iter()
        .find(|field| field.id == "body")
        .expect("switched local_file container should be indexed");
    assert_eq!(local_file_index.format_container_label(), "body: local_file");
    let empty_body = &local_file.children[1];
    assert_eq!(empty_body.id, "body");
    assert_eq!(empty_body.offset, 8);
    assert_eq!(empty_body.size, 0);

    assert_eq!(result.fields[1].id, "sections[1]");
    assert_eq!(result.fields[1].offset, 8);
    let next_section_leaves = result.find_leaf_fields_starting_at(8, 1);
    assert!(next_section_leaves.iter().all(|field| field.id != "body"));
}

#[test]
fn test_parse_with_cancellation_token() {
    let yaml = r#"
meta:
  id: cancellation_test
seq:
  - id: items
    type: u1
    repeat: eos
"#;
    let ksy = parse_ksy_yaml(yaml);
    let data = vec![0x42; 1000];
    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);

    let cancel_token = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    // Cancel immediately after first item
    cancel_token.store(true, std::sync::atomic::Ordering::SeqCst);

    let result = interpreter.parse_with_progress_cancellable(&mut stream, Some(&cancel_token), |_| {});

    assert!(
        result.fields.is_empty() || result.fields.len() < 1000,
        "Parsing should have stopped early due to cancellation"
    );
}

#[test]
fn test_infinite_loop_prevention() {
    let yaml = r#"
meta:
  id: test_zero_byte_repeat
seq:
  - id: empty_items
    type: empty_type
    repeat: eos
types:
  empty_type:
    seq: []
"#;
    let ksy = parse_ksy_yaml(yaml);
    let data = vec![0x01, 0x02, 0x03];
    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert!(result.fields.len() <= 1, "Should terminate loop when stream position does not advance");
}

#[test]
fn test_parse_result_inline_helpers() {
    use crate::core::structure::types::{FieldValue, ParseResult, ParsedField};

    let leaf1 = ParsedField {
        id: "e_magic".into(),
        field_type: "u2".into(),
        offset: 0,
        size: 2,
        value: FieldValue::U16(0x5A4D),
        color: crate::core::color::RgbaColor::default(),
        description: Some("Magic number".into()),
        children: vec![],
        enum_label: None,
        is_instance: false,
    };

    let leaf2 = ParsedField {
        id: "e_cblp".into(),
        field_type: "u2".into(),
        offset: 2,
        size: 2,
        value: FieldValue::U16(50),
        color: crate::core::color::RgbaColor::default(),
        description: Some("Bytes on last page".into()),
        children: vec![],
        enum_label: None,
        is_instance: false,
    };

    let container = ParsedField {
        id: "IMAGE_DOS_HEADER".into(),
        field_type: "dos_header".into(),
        offset: 0,
        size: 64,
        value: FieldValue::Struct,
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![leaf1.clone(), leaf2.clone()],
        enum_label: None,
        is_instance: false,
    };

    let result = ParseResult::new("pe".into(), vec![container], 64, vec![]);

    let containers = result.find_container_structs_starting_at(0, 16);
    assert_eq!(containers.len(), 1);
    assert_eq!(containers[0].id, "IMAGE_DOS_HEADER");

    let leaves = result.find_leaf_fields_starting_at(0, 16);
    assert_eq!(leaves.len(), 2);
    assert_eq!(leaves[0].id, "e_magic");
    assert_eq!(leaves[1].id, "e_cblp");

    let active_ranges = result.find_active_struct_ranges(0, 16);
    assert_eq!(active_ranges.len(), 1);
    assert_eq!(active_ranges[0].id, "IMAGE_DOS_HEADER");

    assert_eq!(leaf1.format_expression(), "e_magic = 5A4Dh (23117)");
    assert_eq!(leaf1.format_comment(), Some("Magic number".into()));
}

#[test]
fn test_active_struct_range_index_handles_nested_ranges() {
    use crate::core::structure::types::{FieldValue, ParseResult, ParsedField};

    fn struct_field(id: &str, offset: usize, size: usize, children: Vec<ParsedField>) -> ParsedField {
        ParsedField {
            id: id.into(),
            field_type: id.into(),
            offset,
            size,
            value: FieldValue::Struct,
            color: crate::core::color::RgbaColor::default(),
            description: None,
            children,
            enum_label: None,
            is_instance: false,
        }
    }

    let result = ParseResult::new(
        "nested".into(),
        vec![struct_field(
            "outer",
            0,
            100,
            vec![struct_field("inner_a", 0, 10, Vec::new()), struct_field("inner_b", 40, 20, Vec::new())],
        )],
        100,
        Vec::new(),
    );

    let ranges = result.find_active_struct_ranges(45, 1);
    let ids: Vec<_> = ranges.iter().map(|range| range.id.as_str()).collect();
    assert_eq!(ids, ["outer", "inner_b"]);

    let ranges = result.find_active_struct_ranges(20, 1);
    assert_eq!(ranges.len(), 1);
    assert_eq!(ranges[0].id, "outer");

    assert!(result.find_active_struct_ranges(100, 1).is_empty());
}

#[test]
fn test_structure_index_sorts_offset_lookups() {
    use crate::core::structure::types::{FieldValue, ParseResult, ParsedField};

    fn field(id: &str, offset: usize, size: usize, value: FieldValue, children: Vec<ParsedField>) -> ParsedField {
        ParsedField {
            id: id.into(),
            field_type: id.into(),
            offset,
            size,
            value,
            color: crate::core::color::RgbaColor::default(),
            description: None,
            children,
            enum_label: None,
            is_instance: false,
        }
    }

    let earlier_section = field(
        "section[2]",
        0,
        800,
        FieldValue::Struct,
        vec![field("body", 8, 792, FieldValue::Bytes(vec![0; 792]), Vec::new())],
    );
    let later_section = field("section[3]", 800, 16, FieldValue::Struct, Vec::new());

    // This is the order produced when a later structure contains a `pos`
    // instance that points backwards: traversal order is not file order.
    let result = ParseResult::new("ordered_lookup".into(), vec![later_section, earlier_section], 816, Vec::new());

    let body_containers = result.find_container_structs_starting_at(8, 16);
    assert!(body_containers.is_empty(), "a body row must not inherit the next section name");

    let section_containers = result.find_container_structs_starting_at(0, 8);
    assert_eq!(section_containers.len(), 1);
    assert_eq!(section_containers[0].id, "section[2]");

    let body_fields = result.find_leaf_fields_starting_at(8, 16);
    assert_eq!(body_fields.len(), 1);
    assert_eq!(body_fields[0].id, "body");
}

#[test]
fn test_editor_line_starts_breaks_per_field() {
    use crate::core::document::Document;
    use crate::core::editor::Editor;
    use std::sync::{Arc, RwLock};

    let ksy_yaml = r#"
meta:
  id: test_header
seq:
  - id: field_a
    type: u2
  - id: field_b
    type: u2
  - id: field_c
    type: u4
"#;
    let ksy = Arc::new(parse_ksy_yaml(ksy_yaml));
    let buffer = crate::core::buffer::Buffer::new(vec![0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A]);
    let doc = Arc::new(RwLock::new(Document::new(std::path::PathBuf::from("test.bin"), buffer)));
    let mut editor = Editor::new(doc);
    editor.set_kaitai_definition(ksy);

    let line_map = editor.line_starts();
    assert_eq!(line_map.get(0), Some(0)); // field_a (0..2)
    assert_eq!(line_map.get(1), Some(2)); // field_b (2..4)
    assert_eq!(line_map.get(2), Some(4)); // field_c (4..8)
    assert_eq!(line_map.get(3), Some(8)); // unparsed tail (8..10)
}

#[test]
fn test_editor_adds_description_only_rows_for_parent_structures() {
    use crate::core::document::Document;
    use crate::core::editor::Editor;
    use crate::core::structure::{FieldValue, ParseResult, ParsedField};
    use std::sync::{Arc, RwLock};

    let child_a = ParsedField {
        id: "first".into(),
        field_type: "u2".into(),
        offset: 0,
        size: 2,
        value: FieldValue::U16(0x0102),
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: Vec::new(),
        enum_label: None,
        is_instance: false,
    };
    let child_b = ParsedField {
        id: "second".into(),
        field_type: "u2".into(),
        offset: 2,
        size: 2,
        value: FieldValue::U16(0x0304),
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: Vec::new(),
        enum_label: None,
        is_instance: false,
    };
    let parent = ParsedField {
        id: "record".into(),
        field_type: "record".into(),
        offset: 0,
        size: 4,
        value: FieldValue::Struct,
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![child_a, child_b],
        enum_label: None,
        is_instance: false,
    };

    let buffer = crate::core::buffer::Buffer::new(vec![1, 2, 3, 4]);
    let doc = Arc::new(RwLock::new(Document::new(std::path::PathBuf::from("test.bin"), buffer)));
    let mut editor = Editor::new(doc);
    editor.set_parse_result(ParseResult::new("records".into(), vec![parent], 4, Vec::new()));

    assert_eq!(editor.line_starts(), vec![0, 0, 2]);
}

#[test]
fn test_editor_defers_structure_line_breaks_while_parsing() {
    use crate::core::document::Document;
    use crate::core::editor::Editor;
    use std::sync::{Arc, RwLock};

    let ksy_yaml = r#"
meta:
  id: test_header
seq:
  - id: field_a
    type: u2
  - id: field_b
    type: u2
"#;
    let ksy = Arc::new(parse_ksy_yaml(ksy_yaml));
    let buffer = crate::core::buffer::Buffer::new(vec![0x01, 0x02, 0x03, 0x04, 0x05]);
    let doc = Arc::new(RwLock::new(Document::new(std::path::PathBuf::from("test.bin"), buffer)));
    let mut editor = Editor::new(doc);
    editor.set_kaitai_definition(ksy);

    assert_eq!(editor.line_starts(), vec![0, 2, 4]);

    editor.structure.set_parsing();
    editor.invalidate_line_map();
    assert_eq!(editor.line_starts(), vec![0]);

    editor.structure.set_idle();
    editor.invalidate_line_map();
    assert_eq!(editor.line_starts(), vec![0, 2, 4]);
}

#[test]
fn test_editor_toggle_inline_structure_view_and_collapse() {
    use crate::core::document::Document;
    use crate::core::editor::Editor;
    use std::sync::{Arc, RwLock};

    let ksy_yaml = r#"
meta:
  id: test_header
seq:
  - id: field_a
    type: u2
  - id: field_b
    type: u2
"#;
    let ksy = Arc::new(parse_ksy_yaml(ksy_yaml));
    let buffer = crate::core::buffer::Buffer::new(vec![0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A]);
    let doc = Arc::new(RwLock::new(Document::new(std::path::PathBuf::from("test.bin"), buffer)));
    let mut editor = Editor::new(doc);
    editor.set_kaitai_definition(ksy);

    assert!(editor.has_custom_layout());

    // Toggle inline structure view off
    editor.toggle_inline_structure_view();
    assert!(!editor.structure.show_inline_structure_view);
    assert!(!editor.has_custom_layout());

    // Toggle back on
    editor.toggle_inline_structure_view();
    assert!(editor.structure.show_inline_structure_view);
    assert!(editor.has_custom_layout());
}

#[test]
fn test_toggle_struct_collapsed_folds_child_rows_and_restores() {
    use crate::core::buffer::Buffer;
    use crate::core::document::Document;
    use crate::core::editor::Editor;
    use std::sync::{Arc, RwLock};

    let ksy_yaml = r#"
meta:
  id: container_test
seq:
  - id: header
    type: header_t
  - id: footer
    type: u4
types:
  header_t:
    seq:
      - id: magic
        type: u2
      - id: version
        type: u2
"#;
    let ksy = Arc::new(parse_ksy_yaml(ksy_yaml));
    let bytes = vec![0x12, 0x34, 0x01, 0x00, 0xAA, 0xBB, 0xCC, 0xDD];
    let doc = Arc::new(RwLock::new(Document::new(std::path::PathBuf::from("test.bin"), Buffer::new(bytes))));
    let mut editor = Editor::new(doc);
    editor.set_kaitai_definition(ksy);

    assert!(editor.structure.show_inline_structure_view);
    let map = editor.line_starts();
    let expanded_starts: Vec<usize> = (0..map.len()).filter_map(|i| map.get(i)).collect();
    assert!(expanded_starts.len() >= 4, "expanded_starts was: {expanded_starts:?}");
    assert_eq!(expanded_starts[0], 0);
    assert_eq!(expanded_starts[1], 0);

    let collapse_key = "0:0:header";
    assert!(!editor.structure.is_collapsed(collapse_key));

    // Collapse the 'header' structure
    editor.toggle_struct_collapsed(collapse_key);
    assert!(editor.structure.is_collapsed(collapse_key));

    let map_collapsed = editor.line_starts();
    let collapsed_starts: Vec<usize> = (0..map_collapsed.len()).filter_map(|i| map_collapsed.get(i)).collect();
    // When collapsed:
    // Header struct takes row 0 (covers bytes 0..4).
    // All child fields of 'header' (magic at 0, version at 2) are hidden!
    // The next row is footer at offset 4!
    assert_eq!(
        collapsed_starts,
        vec![0, 4],
        "Collapsed line starts should omit all child elements: {collapsed_starts:?}"
    );

    // Expand again
    editor.toggle_struct_collapsed(collapse_key);
    assert!(!editor.structure.is_collapsed(collapse_key));
    let map_restored = editor.line_starts();
    let restored_starts: Vec<usize> = (0..map_restored.len()).filter_map(|i| map_restored.get(i)).collect();
    assert_eq!(restored_starts, expanded_starts, "Restored starts must match original expanded starts");
}

#[test]
fn test_nested_struct_collapse_folds_descendants() {
    use crate::core::buffer::Buffer;
    use crate::core::document::Document;
    use crate::core::editor::Editor;
    use std::sync::{Arc, RwLock};

    let ksy_yaml = r#"
meta:
  id: nested_test
seq:
  - id: body
    type: body_t
  - id: footer
    type: u4
types:
  body_t:
    seq:
      - id: sub
        type: sub_t
      - id: padding
        type: u4
  sub_t:
    seq:
      - id: val1
        type: u2
      - id: val2
        type: u2
"#;
    let ksy = Arc::new(parse_ksy_yaml(ksy_yaml));
    let bytes = vec![0u8; 16]; // 4 (sub) + 4 (padding) + 4 (footer) + 4 (extra) = 16 bytes
    let doc = Arc::new(RwLock::new(Document::new(std::path::PathBuf::from("test.bin"), Buffer::new(bytes))));
    let mut editor = Editor::new(doc);
    editor.set_kaitai_definition(ksy);

    let map = editor.line_starts();
    let expanded: Vec<usize> = (0..map.len()).filter_map(|i| map.get(i)).collect();
    // expanded:
    // 0: empty header line for body
    // 0: empty header line for sub
    // 0: val1 (0..2)
    // 2: val2 (2..4)
    // 4: padding (4..8)
    // 8: footer (8..12)
    // 12: extra (12..16)
    assert!(expanded.len() >= 6, "expanded was: {expanded:?}");

    // Collapse sub_t (offset 0..4)
    let sub_key = "0:1:sub";
    editor.toggle_struct_collapsed(sub_key);
    let map_sub = editor.line_starts();
    let starts_sub: Vec<usize> = (0..map_sub.len()).filter_map(|i| map_sub.get(i)).collect();
    // Body header is still at 0 (empty line, chunk_len=0).
    // Sub is collapsed into a single row at offset 0 (chunk_len=4).
    // val1 and val2 are hidden!
    // Next row is padding at offset 4!
    assert_eq!(starts_sub, vec![0, 0, 4, 8, 12], "starts_sub was: {starts_sub:?}");

    // Uncollapse sub, and collapse body (offset 0..8)
    editor.toggle_struct_collapsed(sub_key);
    let body_key = "0:0:body";
    editor.toggle_struct_collapsed(body_key);
    let map_body = editor.line_starts();
    let starts_body: Vec<usize> = (0..map_body.len()).filter_map(|i| map_body.get(i)).collect();
    // Body is collapsed into a single row at offset 0 (chunk_len=8).
    // All of body's children (sub, val1, val2, padding) are hidden!
    // Next row is footer at offset 8!
    assert_eq!(starts_body, vec![0, 8, 12], "starts_body was: {starts_body:?}");

    // Restore body
    editor.toggle_struct_collapsed(body_key);
    let map_restored = editor.line_starts();
    let starts_restored: Vec<usize> = (0..map_restored.len()).filter_map(|i| map_restored.get(i)).collect();
    assert_eq!(starts_restored, expanded);
}

#[test]
fn test_deduplicate_leaf_fields_sharing_offset() {
    use crate::core::structure::types::{FieldValue, ParseResult, ParsedField};

    let magic1 = ParsedField {
        id: "magic".into(),
        field_type: "bytes".into(),
        offset: 0,
        size: 2,
        value: FieldValue::Bytes(vec![0x50, 0x4B]),
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: Vec::new(),
        enum_label: None,
        is_instance: false,
    };

    let magic2 = ParsedField {
        id: "magic".into(),
        field_type: "bytes".into(),
        offset: 0,
        size: 2,
        value: FieldValue::Bytes(vec![0x50, 0x4B]),
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: Vec::new(),
        enum_label: None,
        is_instance: false,
    };

    let section0 = ParsedField {
        id: "sections[0]".into(),
        field_type: "pk_section".into(),
        offset: 0,
        size: 30,
        value: FieldValue::Struct,
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![magic1],
        enum_label: None,
        is_instance: false,
    };

    let local_header_inst = ParsedField {
        id: "local_header".into(),
        field_type: "pk_section".into(),
        offset: 0,
        size: 30,
        value: FieldValue::Struct,
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![magic2],
        enum_label: None,
        is_instance: false,
    };

    let parse_result = ParseResult::new("zip".into(), vec![section0, local_header_inst], 30, Vec::new());

    let leaves = parse_result.find_leaf_fields_starting_at(0, 2);
    assert_eq!(leaves.len(), 1, "Duplicate leaf fields with same offset and ID must be deduplicated");
    assert_eq!(leaves[0].id, "magic");
}

#[test]
fn test_binary_search_index_for_many_fields() {
    use crate::core::structure::types::{FieldValue, ParseResult, ParsedField};

    // Keep this as a deterministic index correctness test.  Wall-clock
    // assertions belong in a benchmark, not in the default test suite.
    let count = 100;
    let mut fields = Vec::with_capacity(count);

    for i in 0..count {
        let offset = i * 32;
        let leaf = ParsedField {
            id: format!("field_{}", i),
            field_type: "u4".into(),
            offset,
            size: 4,
            value: FieldValue::U32(i as u32),
            color: crate::core::color::RgbaColor::default(),
            description: Some(format!("Description for field {}", i)),
            children: Vec::new(),
            enum_label: None,
            is_instance: false,
        };

        let container = ParsedField {
            id: format!("entry_{}", i),
            field_type: "zip_entry".into(),
            offset,
            size: 32,
            value: FieldValue::Struct,
            color: crate::core::color::RgbaColor::default(),
            description: None,
            children: vec![leaf],
            enum_label: None,
            is_instance: false,
        };

        fields.push(container);
    }

    let parse_result = ParseResult::new("large_zip".into(), fields, count * 32, Vec::new());

    // Verify O(log N) binary search correctness at various offsets
    let test_offsets = [0, 32 * 10, 32 * 50, 32 * 99];
    for &off in &test_offsets {
        let target_idx = off / 32;
        let containers = parse_result.find_container_structs_starting_at(off, 32);
        assert_eq!(containers.len(), 1);
        assert_eq!(containers[0].id, format!("entry_{}", target_idx));

        let leaves = parse_result.find_leaf_fields_starting_at(off, 32);
        assert_eq!(leaves.len(), 1);
        assert_eq!(leaves[0].id, format!("field_{}", target_idx));
    }

    // Exercise lookups at many positions, including positions between fields.
    for row in 0..100 {
        let row_offset = (row * 16) % (count * 32);
        let _ = parse_result.find_container_structs_starting_at(row_offset, 16);
        let _ = parse_result.find_leaf_fields_starting_at(row_offset, 16);
        let _ = parse_result.find_active_struct_ranges(row_offset, 16);
    }
}

#[test]
fn test_struct_tree_all_collapsed_by_default() {
    use crate::core::structure::types::{FieldValue, ParsedField};
    use std::collections::HashSet;

    let leaf = ParsedField {
        id: "magic".into(),
        field_type: "u2".into(),
        offset: 0,
        size: 2,
        value: FieldValue::U16(0x5A4D),
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: Vec::new(),
        enum_label: None,
        is_instance: false,
    };

    let child_container = ParsedField {
        id: "child_struct".into(),
        field_type: "child_type".into(),
        offset: 0,
        size: 2,
        value: FieldValue::Struct,
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![leaf],
        enum_label: None,
        is_instance: false,
    };

    let root_container = ParsedField {
        id: "root_struct".into(),
        field_type: "root_type".into(),
        offset: 0,
        size: 2,
        value: FieldValue::Struct,
        color: crate::core::color::RgbaColor::default(),
        description: None,
        children: vec![child_container],
        enum_label: None,
        is_instance: false,
    };

    let fields = [root_container];
    let mut collapsed_paths = HashSet::new();

    let mut stack = Vec::new();
    for (idx, field) in fields.iter().enumerate().rev() {
        stack.push((field, vec![idx]));
    }
    while let Some((field, current_path)) = stack.pop() {
        if !field.children.is_empty() {
            collapsed_paths.insert(current_path.clone());
            for (idx, child) in field.children.iter().enumerate().rev() {
                let mut child_path = current_path.clone();
                child_path.push(idx);
                stack.push((child, child_path));
            }
        }
    }

    // root_struct (path: [0]) and child_struct (path: [0, 0]) should both be collapsed
    assert!(collapsed_paths.contains(&vec![0]));
    assert!(collapsed_paths.contains(&vec![0, 0]));
}

#[test]
fn test_operator_precedence_bitwise_and_comparison() {
    use crate::core::structure::expression::{EvalContext, ExprEvaluator};
    use std::collections::HashMap;

    let mut values = HashMap::new();
    values.insert("byte0".to_string(), 0b1100_0000);

    let string_values = HashMap::new();
    let base_path = vec![];
    let enums = HashMap::new();

    let ctx = EvalContext {
        values: &values,
        string_values: &string_values,
        byte_arrays: &crate::core::structure::expression::G_EMPTY_BYTE_MAP,
        array_values: &crate::core::structure::expression::G_EMPTY_ARRAY_MAP,
        base_path: &base_path,
        active_io_prefixes: &[],
        stream_eof: false,
        stream_size: 0,
        stream_pos: 0,
        enums: &enums,
        errors: None,
        instance_resolver: None,
        ..EvalContext::default()
    };

    // In Kaitai / Python, (byte0 & 0b1110_0000 == 0b1100_0000) should be true (1)
    let res = ExprEvaluator::eval_bool("(byte0 & 0b1110_0000 == 0b1100_0000) ? true : false", &ctx);
    assert!(res, "Bitwise & must have higher precedence than ==");
}

#[test]
fn test_utf8_ksy_full_parse() {
    let utf8_ksy_content = r#"
meta:
  id: utf8
  endian: le
seq:
  - id: codepoints
    type: utf8_codepoint(_io.pos)
    repeat: eos
types:
  utf8_codepoint:
    params:
      - id: ofs
        type: u8
    seq:
      - id: bytes
        size: len_bytes
    instances:
      byte0:
        pos: ofs
        type: u1
      len_bytes:
        value: '(byte0 & 0b1000_0000 == 0) ? 1 : ((byte0 & 0b1110_0000 == 0b1100_0000) ? 2 : ((byte0 & 0b1111_0000 == 0b1110_0000) ? 3 : ((byte0 & 0b1111_1000 == 0b1111_0000) ? 4 : 1)))'
      raw0:
        value: 'bytes[0] & ((len_bytes == 1) ? 0b0111_1111 : ((len_bytes == 2) ? 0b0001_1111 : ((len_bytes == 3) ? 0b0000_1111 : ((len_bytes == 4) ? 0b0000_0111 : 0))))'
      raw1:
        value: '(len_bytes >= 2) ? (bytes[1] & 0b0011_1111) : 0'
      raw2:
        value: '(len_bytes >= 3) ? (bytes[2] & 0b0011_1111) : 0'
      raw3:
        value: '(len_bytes >= 4) ? (bytes[3] & 0b0011_1111) : 0'
      value_as_int:
        value: '(len_bytes == 1) ? raw0 : ((len_bytes == 2) ? ((raw0 << 6) | raw1) : ((len_bytes == 3) ? ((raw0 << 12) | (raw1 << 6) | raw2) : ((len_bytes == 4) ? ((raw0 << 18) | (raw1 << 12) | (raw2 << 6) | raw3) : 0)))'
"#;

    let ksy: KsyDefinition = serde_yaml::from_str(utf8_ksy_content).expect("Failed to deserialize utf8.ksy YAML");
    let sample = "Hello, 世界!".as_bytes(); // 'H'(0x48), 'e'(0x65), 'l'(0x6C), 'l'(0x6C), 'o'(0x6F), ','(0x2C), ' '(0x20), '世'(0xE4,0xB8,0x96 -> 0x4E16), '界'(0xE7,0x95,0x8C -> 0x754C), '!'(0x21)
    let mut stream = KaitaiStream::new(sample);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert!(!result.fields.is_empty(), "Parsed fields must not be empty");
    assert_eq!(result.fields.len(), 10, "10 unicode codepoints expected for 'Hello, 世界!'");
    assert_eq!(result.fields[0].size, 1);
    assert_eq!(result.fields[7].size, 3, "'世' is 3 bytes in UTF-8");
    assert_eq!(result.fields[8].size, 3, "'界' is 3 bytes in UTF-8");
    assert_eq!(result.fields[9].size, 1, "'!' is 1 byte");

    // Verify that instances (byte0: pos: ofs, type: u1) do NOT cause field breaks within multi-byte characters
    let mut breaks = Vec::new();
    result.collect_field_breaks(&mut breaks, &std::collections::HashSet::new());
    breaks.sort_unstable();
    breaks.dedup();
    // The breaks must only be at codepoint boundaries: 0, 1, 2, 3, 4, 5, 6, 7, 10, 13, 14
    assert_eq!(breaks, vec![0, 1, 2, 3, 4, 5, 6, 7, 10, 13, 14]);

    // Verify with Editor line_starts
    use crate::core::document::Document;
    use crate::core::editor::Editor;
    use std::sync::{Arc, RwLock};

    let ksy_arc = Arc::new(parse_ksy_yaml(utf8_ksy_content));
    let buffer = crate::core::buffer::Buffer::new(sample.to_vec());
    let doc = Arc::new(RwLock::new(Document::new(std::path::PathBuf::from("utf8_sample.txt"), buffer)));
    let mut editor = Editor::new(doc);
    editor.set_kaitai_definition(ksy_arc);

    let line_starts = editor.line_starts();
    // Each parsed codepoint is a parent structure, so its description gets a
    // zero-byte row immediately before the row containing its bytes.
    let world_row = Editor::find_line_index(7, &line_starts);
    let punctuation_row = Editor::find_line_index(10, &line_starts);
    let exclamation_row = Editor::find_line_index(13, &line_starts);
    assert_eq!(line_starts.get(world_row.saturating_sub(1)), Some(7)); // parent row
    assert_eq!(line_starts.get(world_row), Some(7)); // '世' starts at offset 7
    assert_eq!(line_starts.get(punctuation_row.saturating_sub(1)), Some(10)); // parent row
    assert_eq!(line_starts.get(punctuation_row), Some(10)); // '界' starts at offset 10
    assert_eq!(line_starts.get(exclamation_row.saturating_sub(1)), Some(13)); // parent row
    assert_eq!(line_starts.get(exclamation_row), Some(13)); // '!' starts at offset 13
}

#[test]
fn test_parse_with_progress_notifications() {
    let yaml = r#"
meta:
  id: test_progress
seq:
  - id: count
    type: u2le
  - id: items
    type: u1
    repeat: expr
    repeat-expr: count
"#;
    let ksy = parse_ksy_yaml(yaml);
    let data = vec![0x03, 0x00, 0xAA, 0xBB, 0xCC];
    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);

    let mut progress_events = Vec::new();
    let result = interpreter.parse_with_progress(&mut stream, |progress| {
        progress_events.push((
            progress.parsed_offset,
            progress.total_bytes,
            progress.fields.len(),
            progress.is_done,
            progress.is_finalizing,
        ));
    });

    assert_eq!(result.total_parsed_bytes, 5);
    assert!(!progress_events.is_empty(), "Progress events should be emitted");

    // First event is initial state
    assert_eq!(progress_events[0].1, 5); // total_bytes
    assert!(!progress_events[0].3); // is_done: false

    // Intermediate notifications carry only newly completed root fields.
    let intermediate_field_counts: Vec<_> = progress_events.iter().filter(|event| !event.3).map(|event| event.2).collect();
    assert!(intermediate_field_counts.iter().any(|&count| count > 0));
    assert!(progress_events.iter().any(|event| event.4), "finalization phase should be observable");

    // Last event is done
    let last = progress_events.last().unwrap();
    assert_eq!(last.0, 5); // parsed_offset = 5
    assert_eq!(last.1, 5); // total_bytes = 5
    assert!(last.3); // is_done = true
    assert!(!last.4); // finalization is complete
}

#[test]
fn test_parse_progress_batches_do_not_grow_unbounded_for_repeated_fields() {
    let yaml = r#"
meta:
  id: test_progress_batch_limit
seq:
  - id: items
    type: u1
    repeat: eos
"#;
    let ksy = parse_ksy_yaml(yaml);
    let data = vec![0xAA; 4096];
    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let mut progress_field_counts = Vec::new();

    let result = interpreter.parse_with_progress(&mut stream, |progress| {
        if !progress.is_done {
            progress_field_counts.push(progress.fields.len());
        }
    });

    assert_eq!(result.fields.len(), data.len());
    assert!(!progress_field_counts.is_empty());
    assert!(progress_field_counts.iter().all(|&count| count <= 512));
}

#[test]
fn test_editor_parse_progress_tracking() {
    use crate::core::document::Document;
    use crate::core::editor::Editor;
    use std::sync::{Arc, RwLock};

    let sample = vec![0x01, 0x02, 0x03, 0x04];
    let buffer = crate::core::buffer::Buffer::new(sample.clone());
    let doc = Arc::new(RwLock::new(Document::new(std::path::PathBuf::from("test.bin"), buffer)));
    let mut editor = Editor::new(doc);

    assert_eq!(editor.structure.progress_offset, 0);
    assert_eq!(editor.structure.total_size, 0);
    assert!(!editor.structure.is_parsing());

    // Update progress
    editor.structure.set_parsing();
    editor.update_parse_progress(2, 4, None);
    assert_eq!(editor.structure.progress_offset, 2);
    assert_eq!(editor.structure.total_size, 4);
    assert!(editor.structure.is_parsing());

    // Clear
    editor.clear_structure_definition();
    assert_eq!(editor.structure.progress_offset, 0);
    assert_eq!(editor.structure.total_size, 0);
    assert!(!editor.structure.is_parsing());
}

#[test]
fn test_clear_structure_definition_discards_a_completed_result() {
    use crate::core::document::Document;
    use crate::core::editor::Editor;
    use crate::core::structure::{FieldValue, ParseResult, ParsedField};
    use std::sync::{Arc, RwLock};

    let buffer = crate::core::buffer::Buffer::new(vec![0xAA, 0xBB]);
    let document = Arc::new(RwLock::new(Document::new(std::path::PathBuf::from("test.bin"), buffer)));
    let mut editor = Editor::new(document);
    editor.structure.is_async = true;
    editor.set_parse_result(ParseResult::new(
        "completed".into(),
        vec![ParsedField {
            id: "value".into(),
            field_type: "u2".into(),
            offset: 0,
            size: 2,
            value: FieldValue::U16(0xAABB),
            color: crate::core::color::RgbaColor::default(),
            description: None,
            children: Vec::new(),
            enum_label: None,
            is_instance: false,
        }],
        2,
        Vec::new(),
    ));
    let old_generation = editor.structure.generation;

    editor.clear_structure_definition();

    assert!(editor.ksy_definition().is_none());
    assert!(editor.parse_result().is_none());
    assert!(!editor.structure.is_parsing());
    assert!(!editor.structure.is_async);
    assert_eq!(editor.structure.progress_offset, 0);
    assert_eq!(editor.structure.total_size, 0);
    assert_ne!(editor.structure.generation, old_generation);
}

#[test]
fn test_struct_parsing_preserves_nested_record_shape() {
    // Test parsing a representative array of nested custom types.  Timing
    // assertions are intentionally excluded from the correctness suite.
    let ksy_yaml = r#"
meta:
  id: test_perf
  endian: le
seq:
  - id: count
    type: u4
  - id: records
    type: record
    repeat: expr
    repeat-expr: count
types:
  record:
    seq:
      - id: id
        type: u4
      - id: flags
        type: u2
      - id: tag
        type: str
        size: 4
        encoding: utf-8
      - id: val
        type: u4
    instances:
      is_special:
        value: '(flags & 0x8000 != 0) ? 1 : 0'
      computed_sum:
        value: 'id + val'
"#;

    let ksy = parse_ksy_yaml(ksy_yaml);

    let count = 64u32;
    let mut data = Vec::with_capacity(4 + count as usize * 14);
    data.extend_from_slice(&count.to_le_bytes());
    for i in 0..count {
        data.extend_from_slice(&i.to_le_bytes()); // id: u4
        data.extend_from_slice(&0x8001u16.to_le_bytes()); // flags: u2
        data.extend_from_slice(b"TAG_"); // tag: 4 bytes utf-8
        data.extend_from_slice(&(i * 2).to_le_bytes()); // val: u4
    }

    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert_eq!(result.fields.len(), (count + 1) as usize);
    if let FieldValue::U32(c) = result.fields[0].value {
        assert_eq!(c, count);
    } else {
        panic!("count mismatch");
    }

    assert_eq!(result.fields[1].id, "records[0]");
    assert_eq!(result.fields[1].children.len(), 6);
    assert!(result.fields[1].children.iter().any(|c| c.id == "is_special" && c.is_instance));
    assert!(result.fields[1].children.iter().any(|c| c.id == "computed_sum" && c.is_instance));
}

#[test]
fn test_expression_overflow_division() {
    use crate::core::structure::expression::{EvalContext, ExprAST, ExprEvaluator};
    use std::collections::HashMap;

    let mut values = HashMap::new();
    values.insert("min_val".to_string(), i64::MIN);
    values.insert("neg_one".to_string(), -1i64);

    let string_values = HashMap::new();
    let base_path = vec![];
    let enums = HashMap::new();
    let errors = std::cell::RefCell::new(Vec::new());

    let ctx = EvalContext {
        values: &values,
        string_values: &string_values,
        byte_arrays: &crate::core::structure::expression::G_EMPTY_BYTE_MAP,
        array_values: &crate::core::structure::expression::G_EMPTY_ARRAY_MAP,
        base_path: &base_path,
        active_io_prefixes: &[],
        stream_eof: false,
        stream_size: 0,
        stream_pos: 0,
        enums: &enums,
        errors: Some(&errors),
        instance_resolver: None,
        ..EvalContext::default()
    };

    // Direct interpreter evaluation
    let res_div = ExprEvaluator::eval_i64("min_val / neg_one", &ctx);
    assert_eq!(res_div, 0);

    let res_mod = ExprEvaluator::eval_i64("min_val % neg_one", &ctx);
    assert_eq!(res_mod, 0);

    // AST evaluation
    let ast_div = ExprAST::compile("min_val / neg_one").expect("compile div");
    let res_ast_div = ExprEvaluator::eval_ast_i64(&ast_div, &ctx);
    assert_eq!(res_ast_div, 0);

    let ast_mod = ExprAST::compile("min_val % neg_one").expect("compile mod");
    let res_ast_mod = ExprEvaluator::eval_ast_i64(&ast_mod, &ctx);
    assert_eq!(res_ast_mod, 0);

    assert!(errors.borrow().len() >= 2);
}

#[test]
fn test_byte_array_validation_and_methods() {
    let yaml = r#"
meta:
  id: test_png_chunk
seq:
  - id: len
    type: u4be
  - id: type_raw
    size: 4
    valid:
      expr: |
        (_[0] >= 0x41 and _[0] <= 0x5a or _[0] >= 0x61 and _[0] <= 0x7a) and
        (_[1] >= 0x41 and _[1] <= 0x5a or _[1] >= 0x61 and _[1] <= 0x7a) and
        (_[2] >= 0x41 and _[2] <= 0x5a or _[2] >= 0x61 and _[2] <= 0x7a) and
        (_[3] >= 0x41 and _[3] <= 0x5a or _[3] >= 0x61 and _[3] <= 0x7a)
  - id: body
    size: len
    type:
      switch-on: type
      cases:
        '"sRGB"': srgb_chunk
types:
  srgb_chunk:
    seq:
      - id: rendering_intent
        type: u1
instances:
  type:
    value: type_raw.to_s('ASCII')
  is_ancillary:
    value: type_raw[0] & 0x20 != 0
"#;
    let ksy = parse_ksy_yaml(yaml);
    let data = vec![0x00, 0x00, 0x00, 0x01, 0x73, 0x52, 0x47, 0x42, 0x00];
    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert!(result.errors.is_empty(), "Parse errors: {:?}", result.errors);
    let fields: Vec<_> = result.fields.iter().collect();
    assert_eq!(fields[0].id, "len");
    assert_eq!(fields[1].id, "type_raw");
    assert_eq!(fields[2].id, "body");
    assert_eq!(fields[2].children.len(), 1);
    assert_eq!(fields[2].children[0].id, "rendering_intent");
}

#[test]
fn test_repeat_until_instance_string_matching() {
    let yaml = r#"
meta:
  id: test_chunks
seq:
  - id: chunks
    type: chunk
    repeat: until
    repeat-until: _.type == "IEND" or _io.eof
types:
  chunk:
    seq:
      - id: len
        type: u4be
      - id: type_raw
        size: 4
      - id: body
        size: len
    instances:
      type:
        value: type_raw.to_s('ASCII')
"#;
    let ksy = parse_ksy_yaml(yaml);
    let mut data = vec![0x00, 0x00, 0x00, 0x01, 0x73, 0x52, 0x47, 0x42, 0x00];
    data.extend_from_slice(&[0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44]);
    let mut stream = KaitaiStream::new(&data);
    let interpreter = KaitaiInterpreter::new(ksy);
    let result = interpreter.parse(&mut stream);

    assert!(result.errors.is_empty(), "Parse errors: {:?}", result.errors);
    let fields: Vec<_> = result.fields.iter().collect();
    assert_eq!(fields.len(), 2);
    assert_eq!(fields[0].id, "chunks[0]");
    assert_eq!(fields[1].id, "chunks[1]");
}

#[test]
fn test_expression_method_calls() {
    use crate::core::structure::expression::{EvalContext, ExprEvaluator};
    use std::collections::HashMap;

    let mut byte_map = HashMap::new();
    byte_map.insert("raw".to_string(), vec![0x41, 0x42, 0x43, 0x44]); // "ABCD"
    let mut string_map = HashMap::new();
    string_map.insert("greeting".to_string(), "Hello, World!".to_string());
    string_map.insert("num_str".to_string(), "12345".to_string());
    string_map.insert("hex_str".to_string(), "0x1a".to_string());

    let empty_values = HashMap::new();
    let empty_enums = HashMap::new();
    let base_path = Vec::new();

    let ctx = EvalContext {
        values: &empty_values,
        string_values: &string_map,
        byte_arrays: &byte_map,
        array_values: &crate::core::structure::expression::G_EMPTY_ARRAY_MAP,
        base_path: &base_path,
        active_io_prefixes: &[],
        stream_eof: false,
        stream_size: 0,
        stream_pos: 0,
        enums: &empty_enums,
        errors: None,
        instance_resolver: None,
        ..EvalContext::default()
    };

    assert_eq!(ExprEvaluator::eval_string("raw.to_s('ASCII')", &ctx), "ABCD");
    assert_eq!(ExprEvaluator::eval_string("raw.to_s", &ctx), "ABCD");
    assert_eq!(ExprEvaluator::eval_i64("raw.length", &ctx), 4);
    assert_eq!(ExprEvaluator::eval_i64("raw.size", &ctx), 4);
    assert_eq!(ExprEvaluator::eval_i64("raw[1]", &ctx), 0x42);
    assert_eq!(ExprEvaluator::eval_string("greeting.substring(0, 5)", &ctx), "Hello");
    assert_eq!(ExprEvaluator::eval_i64("greeting.length", &ctx), 13);
    assert_eq!(ExprEvaluator::eval_i64("num_str.to_i", &ctx), 12345);
    assert_eq!(ExprEvaluator::eval_i64("hex_str.to_i", &ctx), 0x1a);
}

#[test]
fn test_decode_bytes_kaitai_encodings() {
    use crate::core::structure::expression::decode_bytes;

    // ASCII
    assert_eq!(decode_bytes(b"Hello", "ASCII"), "Hello");
    assert_eq!(decode_bytes(b"Hello", "US-ASCII"), "Hello");

    // UTF-8
    assert_eq!(decode_bytes("こんにちは".as_bytes(), "UTF-8"), "こんにちは");
    assert_eq!(decode_bytes("こんにちは".as_bytes(), "utf8"), "こんにちは");

    // Shift_JIS / SJIS / CP932
    let sjis_bytes = [0x82, 0xb1, 0x82, 0xf1]; // "こん"
    assert_eq!(decode_bytes(&sjis_bytes, "Shift_JIS"), "こん");
    assert_eq!(decode_bytes(&sjis_bytes, "SJIS"), "こん");
    assert_eq!(decode_bytes(&sjis_bytes, "CP932"), "こん");
    assert_eq!(decode_bytes(&sjis_bytes, "sjis"), "こん");

    // EUC-JP
    let euc_jp_bytes = [0xa4, 0xb3, 0xa4, 0xf3]; // "こん"
    assert_eq!(decode_bytes(&euc_jp_bytes, "EUC-JP"), "こん");
    assert_eq!(decode_bytes(&euc_jp_bytes, "eucjp"), "こん");

    // IBM437 / CP437
    let cp437_bytes = [0x41, 0x82, 0x9c]; // 'A', 'é', '£'
    assert_eq!(decode_bytes(&cp437_bytes, "IBM437"), "Aé£");
    assert_eq!(decode_bytes(&cp437_bytes, "cp437"), "Aé£");
    assert_eq!(decode_bytes(&cp437_bytes, "437"), "Aé£");

    // UTF-16
    let u16le_bytes = [0x41, 0x00, 0x42, 0x00];
    assert_eq!(decode_bytes(&u16le_bytes, "UTF-16LE"), "AB");
    assert_eq!(decode_bytes(&u16le_bytes, "utf16le"), "AB");
    let u16be_bytes = [0x00, 0x41, 0x00, 0x42];
    assert_eq!(decode_bytes(&u16be_bytes, "UTF-16BE"), "AB");
    assert_eq!(decode_bytes(&u16be_bytes, "utf16be"), "AB");

    // UTF-32
    let u32le_bytes = [0x41, 0x00, 0x00, 0x00, 0x42, 0x00, 0x00, 0x00];
    assert_eq!(decode_bytes(&u32le_bytes, "UTF-32LE"), "AB");
    let u32be_bytes = [0x00, 0x00, 0x00, 0x41, 0x00, 0x00, 0x00, 0x42];
    assert_eq!(decode_bytes(&u32be_bytes, "UTF-32BE"), "AB");

    // ISO-8859-1
    let latin1_bytes = [0xe9]; // 'é' (0xE9)
    assert_eq!(decode_bytes(&latin1_bytes, "ISO-8859-1"), "é");
    assert_eq!(decode_bytes(&latin1_bytes, "latin1"), "é");

    // Windows-1252 (0x80 is Euro symbol)
    let win1252_bytes = [0x80];
    assert_eq!(decode_bytes(&win1252_bytes, "windows-1252"), "€");
    assert_eq!(decode_bytes(&win1252_bytes, "cp1252"), "€");
}

#[test]
fn test_pos_with_repeat_eos_terminates_without_infinite_loop() {
    // Constant `pos:` with `repeat: eos` reads sequentially from `pos` to EOS and restores stream position.
    let yaml_const_pos = r#"
meta:
  id: pos_repeat_eos
seq:
  - id: prefix
    type: u1
  - id: tail_items
    type: u1
    pos: 2
    repeat: eos
  - id: after_prefix
    type: u1
"#;
    let data = [0x10, 0x20, 0xAA, 0xBB, 0xCC];
    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(parse_ksy_yaml(yaml_const_pos)).parse(&mut stream);
    assert!(result.errors.is_empty(), "errors: {:?}", result.errors);
    assert_eq!(result.fields.len(), 5);
    assert_eq!(result.fields[0].value, FieldValue::U8(0x10));
    assert_eq!(result.fields[1].id, "tail_items[0]");
    assert_eq!(result.fields[1].offset, 2);
    assert_eq!(result.fields[1].value, FieldValue::U8(0xAA));
    assert_eq!(result.fields[2].offset, 3);
    assert_eq!(result.fields[2].value, FieldValue::U8(0xBB));
    assert_eq!(result.fields[3].offset, 4);
    assert_eq!(result.fields[3].value, FieldValue::U8(0xCC));
    assert_eq!(result.fields[4].id, "after_prefix");
    assert_eq!(result.fields[4].offset, 1);
    assert_eq!(result.fields[4].value, FieldValue::U8(0x20));

    // Constant `pos:` with 0-byte struct and `repeat: eos` must terminate cleanly.
    let yaml_zero_pos = r#"
meta:
  id: pos_repeat_eos_zero
seq:
  - id: empty_items
    type: empty_type
    pos: 1
    repeat: eos
types:
  empty_type:
    seq: []
"#;
    let mut stream2 = KaitaiStream::new(&data);
    let result2 = KaitaiInterpreter::new(parse_ksy_yaml(yaml_zero_pos)).parse(&mut stream2);
    assert!(result2.fields.len() <= 1);

    // `_index`-based non-advancing `pos:` with `repeat: eos` must stop instead of looping forever.
    let yaml_stagnant_idx = r#"
meta:
  id: pos_repeat_eos_stagnant
seq:
  - id: items
    type: u1
    pos: _index * 0
    repeat: eos
"#;
    let mut stream3 = KaitaiStream::new(&data);
    let result3 = KaitaiInterpreter::new(parse_ksy_yaml(yaml_stagnant_idx)).parse(&mut stream3);
    assert_eq!(result3.fields.len(), 1);
    assert_eq!(result3.fields[0].offset, 0);
}

#[test]
fn test_pos_with_repeat_until_false_terminates_without_infinite_loop() {
    // Constant `pos:` with `repeat-until: false` advances sequentially until EOS and restores stream position.
    let yaml_const_until = r#"
meta:
  id: pos_repeat_until_const
seq:
  - id: head
    type: u1
  - id: items
    type: u1
    pos: 2
    repeat: until
    repeat-until: 'false'
  - id: second
    type: u1
"#;
    let data = [0x01, 0x02, 0x03, 0x04];
    let mut stream = KaitaiStream::new(&data);
    let result = KaitaiInterpreter::new(parse_ksy_yaml(yaml_const_until)).parse(&mut stream);
    assert_eq!(result.fields.len(), 4);
    assert_eq!(result.fields[1].offset, 2);
    assert_eq!(result.fields[2].offset, 3);
    assert_eq!(result.fields[3].id, "second");
    assert_eq!(result.fields[3].value, FieldValue::U8(0x02));

    // Cyclic `_index`-based `pos:` with `repeat-until: false` detects the repeated span and exits cleanly.
    let yaml_cyclic_until = r#"
meta:
  id: pos_repeat_until_cyclic
seq:
  - id: items
    type: u1
    pos: _index % 2
    repeat: until
    repeat-until: 'false'
"#;
    let mut stream2 = KaitaiStream::new(&data);
    let result2 = KaitaiInterpreter::new(parse_ksy_yaml(yaml_cyclic_until)).parse(&mut stream2);
    assert_eq!(result2.fields.len(), 2);
    assert_eq!(result2.fields[0].offset, 0);
    assert_eq!(result2.fields[1].offset, 1);

    // Distinct non-monotonic spans in `_index`-based `repeat-until` still work until `repeat-until` matches.
    let yaml_reverse = r#"
meta:
  id: pos_repeat_until_reverse
seq:
  - id: items
    type: u1
    pos: 3 - _index
    repeat: until
    repeat-until: _ == 0xAA
"#;
    let rev_data = [0x11, 0xAA, 0xBB, 0xCC];
    let mut stream3 = KaitaiStream::new(&rev_data);
    let result3 = KaitaiInterpreter::new(parse_ksy_yaml(yaml_reverse)).parse(&mut stream3);
    assert_eq!(result3.fields.len(), 3);
    assert_eq!(result3.fields[0].value, FieldValue::U8(0xCC));
    assert_eq!(result3.fields[1].value, FieldValue::U8(0xBB));
    assert_eq!(result3.fields[2].value, FieldValue::U8(0xAA));
}

#[test]
fn test_nested_custom_type_propagates_progress_and_cancellation() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let yaml = r#"
meta:
  id: nested_progress_and_cancel
seq:
  - id: container
    type: body_type
    size: _io.size
  - id: tail_check
    type: u1
    if: 'false'
types:
  body_type:
    seq:
      - id: items
        type: u1
        repeat: eos
"#;
    let ksy = parse_ksy_yaml(yaml);
    let data = vec![0x5Au8; 131072]; // 128 KiB -> exceeds 64 KiB progress chunk threshold

    // 1. Progress updates must fire while parsing inside nested custom type, without leaking child fields into root progress batches.
    let mut stream_prog = KaitaiStream::new(&data);
    let mut intermediate_offsets = Vec::new();
    let mut nested_progress_field_counts = Vec::new();
    let mut emitted_progress_field_ids = Vec::new();
    let res_full = KaitaiInterpreter::new(ksy.clone()).parse_with_progress_cancellable(&mut stream_prog, None, |p| {
        if !p.is_done && !p.is_finalizing {
            intermediate_offsets.push(p.parsed_offset);
            if p.parsed_offset < data.len() {
                nested_progress_field_counts.push(p.fields.len());
            }
            for f in p.fields.iter() {
                emitted_progress_field_ids.push(f.id.clone());
            }
        }
    });
    assert_eq!(res_full.fields.len(), 1);
    assert_eq!(res_full.fields[0].children.len(), data.len());
    assert!(
        intermediate_offsets.iter().any(|&ofs| ofs >= 65536 && ofs < data.len()),
        "Expected intermediate progress update inside nested type, got offsets: {:?}",
        intermediate_offsets
    );
    assert!(
        nested_progress_field_counts.iter().all(|&c| c == 0),
        "Nested child fields must not be pushed as root-level progress fields: {:?}",
        nested_progress_field_counts
    );
    assert_eq!(
        emitted_progress_field_ids,
        vec!["container".to_string()],
        "Only root container field should be emitted in root progress batches"
    );

    // 2. Cancellation signaled during nested progress callback stops the inner repeat loop early.
    let cancel_token = AtomicBool::new(false);
    let mut stream_cancel = KaitaiStream::new(&data);
    let res_cancelled = KaitaiInterpreter::new(ksy).parse_with_progress_cancellable(&mut stream_cancel, Some(&cancel_token), |p| {
        if !p.is_done && p.parsed_offset >= 65536 {
            cancel_token.store(true, Ordering::SeqCst);
        }
    });
    assert_eq!(res_cancelled.fields.len(), 1);
    let parsed_children = res_cancelled.fields[0].children.len();
    assert!(
        parsed_children >= 65536 && parsed_children < data.len(),
        "Expected nested parsing to cancel early after ~64 KiB, got {parsed_children} items"
    );

    // 3. Cancellation also stops long repeat loops inside nested custom-type instances.
    let inst_yaml = r#"
meta:
  id: nested_instance_cancel
seq:
  - id: holder
    type: inst_holder
    size: _io.size
types:
  inst_holder:
    seq: []
    instances:
      all_bytes:
        type: u1
        pos: 0
        repeat: eos
"#;
    let inst_ksy = parse_ksy_yaml(inst_yaml);
    let inst_cancel = AtomicBool::new(false);
    let mut stream_inst = KaitaiStream::new(&data);
    let res_inst = KaitaiInterpreter::new(inst_ksy).parse_with_progress_cancellable(&mut stream_inst, Some(&inst_cancel), |p| {
        if !p.is_done && p.parsed_offset >= 65536 {
            inst_cancel.store(true, Ordering::SeqCst);
        }
    });
    assert_eq!(res_inst.fields.len(), 1);
    let inst_children = res_inst.fields[0].children.len();
    assert!(
        inst_children >= 65536 && inst_children < data.len(),
        "Expected nested instance parsing to cancel early after ~64 KiB, got {inst_children} items"
    );

    // 4. Non-substream nested custom type also propagates progress and cancellation.
    let direct_yaml = r#"
meta:
  id: nested_direct_cancel
seq:
  - id: container
    type: body_type
types:
  body_type:
    seq:
      - id: items
        type: u1
        repeat: eos
"#;
    let direct_cancel = AtomicBool::new(false);
    let mut stream_direct = KaitaiStream::new(&data);
    let res_direct = KaitaiInterpreter::new(parse_ksy_yaml(direct_yaml)).parse_with_progress_cancellable(&mut stream_direct, Some(&direct_cancel), |p| {
        if !p.is_done && p.parsed_offset >= 65536 {
            direct_cancel.store(true, Ordering::SeqCst);
        }
    });
    assert_eq!(res_direct.fields.len(), 1);
    let direct_children = res_direct.fields[0].children.len();
    assert!(
        direct_children >= 65536 && direct_children < data.len(),
        "Expected non-substream nested parsing to cancel early after ~64 KiB, got {direct_children} items"
    );
}

#[test]
fn test_m3_unresolved_extra_and_io_errors() {
    let yaml = r#"
meta:
  id: unresolved_extra_io
types:
  sub_pair:
    seq:
      - id: v
        type: u1
  child_underflow:
    seq:
      - id: inner
        type: u1
      - id: bad_parent
        type: u1
        if: _parent._parent._io.eof == false
seq:
  - id: sub
    type: sub_pair
  - id: child
    type: child_underflow
  - id: skip_extra
    type: u1
    if: extra == 1
  - id: skip_has_extra
    type: u1
    if: has_extra == 1
  - id: skip_sub_extra
    type: u1
    if: sub.extra == 1
  - id: skip_missing_io
    type: u1
    if: missing._io.pos == 0
"#;
    let ksy = parse_ksy_yaml(yaml);
    let data = vec![0x01, 0x02, 0x03];
    let mut stream = KaitaiStream::new(&data);
    let res = KaitaiInterpreter::new(ksy).parse(&mut stream);

    use crate::core::structure::types::ParseErrorKind;
    let kinds: Vec<&ParseErrorKind> = res.errors.iter().map(|e| &e.kind).collect();
    assert!(
        kinds.contains(&&ParseErrorKind::UnresolvedIdentifier("_parent._parent._io.eof".into())),
        "errors: {kinds:?}"
    );
    assert!(kinds.contains(&&ParseErrorKind::UnresolvedIdentifier("extra".into())), "errors: {kinds:?}");
    assert!(kinds.contains(&&ParseErrorKind::UnresolvedIdentifier("has_extra".into())), "errors: {kinds:?}");
    assert!(kinds.contains(&&ParseErrorKind::UnresolvedIdentifier("sub.extra".into())), "errors: {kinds:?}");
    assert!(
        kinds.contains(&&ParseErrorKind::UnresolvedIdentifier("missing._io.pos".into())),
        "errors: {kinds:?}"
    );
}

#[test]
fn test_m3_io_state_tracking_substream_shared_and_root() {
    let yaml = r#"
meta:
  id: io_scope_tracking
  endian: le
types:
  root_peek:
    seq:
      - id: byte_val
        type: u1
    instances:
      root_sz:
        value: _io.size
  sub_type:
    seq:
      - id: b0
        type: u1
      - id: tail
        size-eos: true
    instances:
      sub_pos_after:
        value: _io.pos
      sub_size:
        value: _io.size
      sub_eof:
        value: _io.eof
      parent_pos_in_sub:
        value: _parent._io.pos
      parent_size_in_sub:
        value: _parent._io.size
      parent_eof_in_sub:
        value: _parent._io.eof
      root_pos_in_sub:
        value: _root._io.pos
      root_size_in_sub:
        value: _root._io.size
      root_eof_in_sub:
        value: _root._io.eof
      deep_root:
        pos: 10
        io: _root._io
        type: root_peek
  shared_type:
    seq:
      - id: x
        type: u2
    instances:
      shared_pos_in:
        value: _io.pos
      shared_size_in:
        value: _io.size
      shared_eof_in:
        value: _io.eof
  chunk:
    seq:
      - id: val
        type: u2be
seq:
  - id: sub
    type: sub_type
    size: 4
  - id: shared
    type: shared_type
  - id: chunks
    type: chunk
    size: 2
    repeat: expr
    repeat-expr: 2
  - id: tail_bytes
    size: 2
instances:
  sub_pos_ext:
    value: sub._io.pos
  sub_size_ext:
    value: sub._io.size
  sub_eof_ext:
    value: sub._io.eof
  shared_pos_ext:
    value: shared._io.pos
  shared_size_ext:
    value: shared._io.size
  shared_eof_ext:
    value: shared._io.eof
  first_chunk_pos:
    value: chunks.first._io.pos
  first_chunk_eof:
    value: chunks.first._io.eof
  last_chunk_size:
    value: chunks.last._io.size
  last_chunk_eof:
    value: chunks.last._io.eof
  root_end_pos:
    value: _root._io.pos
  root_end_eof:
    value: _root._io.eof
"#;
    let ksy = parse_ksy_yaml(yaml);
    let data = vec![0x10, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70, 0x80, 0x90, 0xAA, 0xBB, 0xCC];
    let mut stream = KaitaiStream::new(&data);
    let res = KaitaiInterpreter::new(ksy).parse(&mut stream);

    assert!(res.errors.is_empty(), "Expected no parse errors, got {:?}", res.errors);

    let find_child = |parent_id: &str, child_id: &str| {
        let parent = res.fields.iter().find(|f| f.id == parent_id).expect(parent_id);
        parent.children.iter().find(|c| c.id == child_id).expect(child_id).value.clone()
    };
    let find_root = |id: &str| res.fields.iter().find(|f| f.id == id).expect(id).value.clone();

    // Inside `sub` (4-byte substream after reading 4 bytes from 12-byte parent/root stream):
    assert_eq!(find_child("sub", "sub_pos_after").to_i64(), 4);
    assert_eq!(find_child("sub", "sub_size").to_i64(), 4);
    assert_eq!(find_child("sub", "sub_eof"), FieldValue::Bool(true));
    assert_eq!(find_child("sub", "parent_pos_in_sub").to_i64(), 4);
    assert_eq!(find_child("sub", "parent_size_in_sub").to_i64(), 12);
    assert_eq!(find_child("sub", "parent_eof_in_sub"), FieldValue::Bool(false));
    assert_eq!(find_child("sub", "root_pos_in_sub").to_i64(), 4);
    assert_eq!(find_child("sub", "root_size_in_sub").to_i64(), 12);
    assert_eq!(find_child("sub", "root_eof_in_sub"), FieldValue::Bool(false));

    let sub_field = res.fields.iter().find(|f| f.id == "sub").unwrap();
    let deep_root = sub_field.children.iter().find(|c| c.id == "deep_root").unwrap();
    assert_eq!(deep_root.offset, 10);
    assert_eq!(deep_root.children.iter().find(|c| c.id == "byte_val").unwrap().value.to_i64(), 0xBB);
    assert_eq!(deep_root.children.iter().find(|c| c.id == "root_sz").unwrap().value.to_i64(), 12);

    // Inside `shared` (no size:, shared root stream advancing from offset 4 to 6):
    assert_eq!(find_child("shared", "shared_pos_in").to_i64(), 6);
    assert_eq!(find_child("shared", "shared_size_in").to_i64(), 12);
    assert_eq!(find_child("shared", "shared_eof_in"), FieldValue::Bool(false));

    // Root-level access to child/array/root `_io` properties:
    assert_eq!(find_root("sub_pos_ext").to_i64(), 4);
    assert_eq!(find_root("sub_size_ext").to_i64(), 4);
    assert_eq!(find_root("sub_eof_ext"), FieldValue::Bool(true));
    assert_eq!(find_root("shared_pos_ext").to_i64(), 6);
    assert_eq!(find_root("shared_size_ext").to_i64(), 12);
    assert_eq!(find_root("shared_eof_ext"), FieldValue::Bool(false));
    assert_eq!(find_root("first_chunk_pos").to_i64(), 2);
    assert_eq!(find_root("first_chunk_eof"), FieldValue::Bool(true));
    assert_eq!(find_root("last_chunk_size").to_i64(), 2);
    assert_eq!(find_root("last_chunk_eof"), FieldValue::Bool(true));
    assert_eq!(find_root("root_end_pos").to_i64(), 12);
    assert_eq!(find_root("root_end_eof"), FieldValue::Bool(true));
}

#[test]
fn test_m3_max_recursion_records_error() {
    let yaml = r#"
meta:
  id: recursive_chain
types:
  node:
    seq:
      - id: byte
        type: u1
      - id: next
        type: node
seq:
  - id: head
    type: node
"#;
    let ksy = parse_ksy_yaml(yaml);
    let data = vec![0x42u8; 64];
    let mut stream = KaitaiStream::new(&data);
    let res = KaitaiInterpreter::new(ksy).parse(&mut stream);

    assert!(
        res.errors
            .iter()
            .any(|e| e.kind == crate::core::structure::types::ParseErrorKind::MaxRecursionDepth(24)),
        "Expected max recursion error, got {:?}",
        res.errors
    );
}

#[test]
fn test_m3_param_and_enum_scope_isolation() {
    // 1. Valid shadowing & restoration across normal exit, zero-size exit, and failed mid-parse exit.
    let valid_yaml = r#"
meta:
  id: valid_scope_isolation
enums:
  shared_enum:
    1: root_one
types:
  inner_param:
    params:
      - id: p
    seq:
      - id: b
        type: u1
  inner_zero:
    params:
      - id: p
    enums:
      zero_enum:
        5: zero_label
    seq:
      - id: ignored
        size-eos: true
  inner_fail:
    params:
      - id: p
    enums:
      fail_enum:
        6: fail_label
    seq:
      - id: ok_byte
        type: u1
      - id: missing_byte
        type: u4be
  inner_with_enum:
    enums:
      shared_enum:
        9: inner_nine
      local_enum:
        7: lucky
        8: eight
    types:
      deep_child:
        enums:
          deep_enum:
            3: three
        seq:
          - id: v
            type: u1
    seq:
      - id: tag
        type: u1
        enum: shared_enum
    instances:
      inside_shadowed:
        value: shared_enum::inner_nine
      inside_local:
        value: local_enum::lucky
      inside_deep:
        value: deep_child::deep_enum::three
  outer_param:
    params:
      - id: p
    seq:
      - id: inner
        type: inner_param(99)
      - id: empty_sub
        type: inner_zero(123)
        size: 0
      - id: shadowed
        type: inner_with_enum
    instances:
      p_after_inner:
        value: p
      shadowed_ext_missing:
        value: shared_enum::inner_nine
      root_restored:
        value: shared_enum::root_one
seq:
  - id: outer
    type: outer_param(42)
  - id: maybe_fail
    type: inner_fail(777)
    size: 1
instances:
  root_enum_ok:
    value: shared_enum::root_one
"#;
    let valid_data = vec![0x01, 0x09, 0xFF];
    let mut valid_stream = KaitaiStream::new(&valid_data);
    let valid_res = KaitaiInterpreter::new(parse_ksy_yaml(valid_yaml)).parse(&mut valid_stream);

    assert_eq!(
        valid_res.errors.len(),
        1,
        "Expected only EndOfStreamError from maybe_fail in valid scope test, got {:?}",
        valid_res.errors
    );
    assert_eq!(
        valid_res.errors[0].kind,
        crate::core::structure::types::ParseErrorKind::EndOfStream,
        "Expected EndOfStreamError, got {:?}",
        valid_res.errors
    );

    let outer = valid_res.fields.iter().find(|f| f.id == "outer").unwrap();
    let shadowed = outer.children.iter().find(|c| c.id == "shadowed").unwrap();
    assert_eq!(shadowed.children.iter().find(|c| c.id == "inside_shadowed").unwrap().value.to_i64(), 9);
    assert_eq!(shadowed.children.iter().find(|c| c.id == "inside_local").unwrap().value.to_i64(), 7);
    assert_eq!(shadowed.children.iter().find(|c| c.id == "inside_deep").unwrap().value.to_i64(), 3);

    // Outer's `p` must remain 42 after inner(99) and zero-sized inner_zero(123) return.
    assert_eq!(outer.children.iter().find(|c| c.id == "p_after_inner").unwrap().value.to_i64(), 42);
    // Outer must see root's shared_enum (1), not inner's shadowed shared_enum.
    assert_eq!(outer.children.iter().find(|c| c.id == "root_restored").unwrap().value.to_i64(), 1);
    assert_eq!(outer.children.iter().find(|c| c.id == "shadowed_ext_missing").unwrap().value.to_i64(), 0);
    assert_eq!(valid_res.fields.iter().find(|f| f.id == "root_enum_ok").unwrap().value.to_i64(), 1);

    // 2. Exiting param/local/zero/fail scopes must NOT leak into subsequent sibling or root scopes.
    let leak_check_yaml = r#"
meta:
  id: leak_check
types:
  helper:
    params:
      - id: secret_param
    enums:
      secret_enum:
        11: val_eleven
    seq:
      - id: v
        type: u1
  helper_zero:
    params:
      - id: zero_param
    enums:
      zero_enum:
        12: val_twelve
    seq:
      - id: v
        type: u1
  helper_fail:
    params:
      - id: fail_param
    enums:
      fail_enum:
        13: val_thirteen
    seq:
      - id: ok
        type: u1
      - id: oob
        type: u8
seq:
  - id: h
    type: helper(55)
  - id: hz
    type: helper_zero(66)
    size: 0
  - id: hf
    type: helper_fail(77)
    size: 1
instances:
  leaked_param:
    value: secret_param
  leaked_zero_param:
    value: zero_param
  leaked_fail_param:
    value: fail_param
  leaked_enum:
    value: secret_enum::val_eleven
  leaked_zero_enum:
    value: zero_enum::val_twelve
  leaked_fail_enum:
    value: fail_enum::val_thirteen
"#;
    let leak_data = vec![0x01, 0x02];
    let mut leak_stream = KaitaiStream::new(&leak_data);
    let leak_res = KaitaiInterpreter::new(parse_ksy_yaml(leak_check_yaml)).parse(&mut leak_stream);
    use crate::core::structure::types::ParseErrorKind;
    let kinds: Vec<&ParseErrorKind> = leak_res.errors.iter().map(|e| &e.kind).collect();

    assert!(
        kinds.contains(&&ParseErrorKind::UnresolvedIdentifier("secret_param".into())),
        "errors: {kinds:?}"
    );
    assert!(kinds.contains(&&ParseErrorKind::UnresolvedIdentifier("zero_param".into())), "errors: {kinds:?}");
    assert!(kinds.contains(&&ParseErrorKind::UnresolvedIdentifier("fail_param".into())), "errors: {kinds:?}");
    assert!(
        kinds.contains(&&ParseErrorKind::UnresolvedIdentifier("secret_enum::val_eleven".into())),
        "errors: {kinds:?}"
    );
    assert!(
        kinds.contains(&&ParseErrorKind::UnresolvedIdentifier("zero_enum::val_twelve".into())),
        "errors: {kinds:?}"
    );
    assert!(
        kinds.contains(&&ParseErrorKind::UnresolvedIdentifier("fail_enum::val_thirteen".into())),
        "errors: {kinds:?}"
    );
}

#[test]
fn test_m3_clamped_pos_offset_no_overflow() {
    let yaml = r#"
meta:
  id: clamped_pos_test
types:
  empty_struct:
    seq: []
    instances:
      tag:
        value: 1
  sub_container:
    seq:
      - id: item
        type: u1
    instances:
      far_zero:
        pos: 0x7fffffffffffffff
        size: 0
      far_struct:
        pos: 0x7fffffffffffffff
        type: empty_struct
seq:
  - id: c0
    type: sub_container
    size: 2
  - id: c1
    pos: 2
    type: sub_container
    size: 2
instances:
  root_far_zero:
    pos: 0x7fffffffffffffff
    size: 0
  root_far_struct_zero:
    pos: 0x7fffffffffffffff
    size: 0
    type: empty_struct
  root_far_struct:
    pos: 0x7fffffffffffffff
    type: empty_struct
"#;
    let ksy = parse_ksy_yaml(yaml);
    let data = vec![0x11, 0x22, 0x33, 0x44];
    let mut stream = KaitaiStream::new(&data);
    let res = KaitaiInterpreter::new(ksy).parse(&mut stream);

    assert!(res.errors.is_empty(), "Unexpected errors: {:?}", res.errors);

    let root_far_zero = res.fields.iter().find(|f| f.id == "root_far_zero").unwrap();
    assert_eq!(root_far_zero.offset, data.len());
    assert_eq!(root_far_zero.size, 0);

    let root_far_struct_zero = res.fields.iter().find(|f| f.id == "root_far_struct_zero").unwrap();
    assert_eq!(root_far_struct_zero.offset, data.len());
    assert_eq!(root_far_struct_zero.size, 0);

    let root_far_struct = res.fields.iter().find(|f| f.id == "root_far_struct").unwrap();
    assert_eq!(root_far_struct.offset, data.len());
    assert_eq!(root_far_struct.children[0].offset, data.len());

    let c0 = res.fields.iter().find(|f| f.id == "c0").unwrap();
    assert_eq!(c0.children.iter().find(|c| c.id == "far_zero").unwrap().offset, 2);
    assert_eq!(c0.children.iter().find(|c| c.id == "far_struct").unwrap().offset, 2);

    let c1 = res.fields.iter().find(|f| f.id == "c1").unwrap();
    assert_eq!(c1.offset, 2);
    assert_eq!(c1.children.iter().find(|c| c.id == "far_zero").unwrap().offset, 4);
    assert_eq!(c1.children.iter().find(|c| c.id == "far_struct").unwrap().offset, 4);
}

#[test]
fn test_m3_process_rol_ror_negative_parity() {
    let yaml = r#"
meta:
  id: process_rot_parity
types:
  byte_pair:
    seq:
      - id: b0
        type: u1
      - id: b1
        type: u1
seq:
  - id: neg_val
    size: 0
  - id: str_rol_neg1
    pos: 0
    size: 3
    process: rol(-1)
  - id: map_rol_neg1
    pos: 0
    size: 3
    process:
      algo: rol
      amount: -1
  - id: str_ror_pos1
    pos: 0
    size: 3
    process: ror(1)
  - id: str_ror_neg2
    pos: 0
    size: 3
    process: ror(-2)
  - id: map_ror_neg2_n
    pos: 0
    size: 3
    process:
      algo: ror
      n: -2
  - id: str_rol_pos2
    pos: 0
    size: 3
    process: rol(2)
  - id: str_rol_i64_min
    pos: 0
    size: 3
    process: rol(-9223372036854775807 - 1)
  - id: map_rol_i64_min
    pos: 0
    size: 3
    process:
      algo: rol
      amount: -9223372036854775808
  - id: str_rol_i64_min_plus1
    pos: 0
    size: 3
    process: rol(-9223372036854775807)
  - id: map_rol_i64_min_plus1
    pos: 0
    size: 3
    process:
      algo: rol
      amount: -9223372036854775807
  - id: str_rol_pos1
    pos: 0
    size: 3
    process: rol(1)
  - id: str_rol_neg9
    pos: 0
    size: 3
    process: rol(-9)
  - id: map_rol_neg9
    pos: 0
    size: 3
    process:
      algo: rol
      amount: -9
  - id: sub_str_rol_neg1
    pos: 0
    size: 2
    type: byte_pair
    process: rol(-1)
  - id: sub_map_rol_neg1
    pos: 0
    size: 2
    type: byte_pair
    process:
      algo: rol
      amount: -1
"#;
    let ksy = parse_ksy_yaml(yaml);
    let data = vec![0xB5, 0x4E, 0x0F];
    let mut stream = KaitaiStream::new(&data);
    let res = KaitaiInterpreter::new(ksy).parse(&mut stream);

    assert!(res.errors.is_empty(), "Unexpected errors: {:?}", res.errors);
    let bytes_of = |id: &str| match &res.fields.iter().find(|f| f.id == id).unwrap().value {
        FieldValue::Bytes(b) => b.clone(),
        other => panic!("expected bytes for {id}, got {other:?}"),
    };

    assert_eq!(bytes_of("str_rol_neg1"), bytes_of("map_rol_neg1"));
    assert_eq!(bytes_of("str_rol_neg1"), bytes_of("str_ror_pos1"));
    assert_eq!(bytes_of("str_rol_neg9"), bytes_of("map_rol_neg9"));
    assert_eq!(bytes_of("str_rol_neg9"), bytes_of("str_rol_neg1"));
    assert_eq!(bytes_of("str_ror_neg2"), bytes_of("map_ror_neg2_n"));
    assert_eq!(bytes_of("str_ror_neg2"), bytes_of("str_rol_pos2"));
    assert_eq!(bytes_of("str_rol_i64_min"), data);
    assert_eq!(bytes_of("map_rol_i64_min"), data);
    // |-9223372036854775807| % 8 == 7 with negative sign -> ror(7) == rol(1)
    assert_eq!(bytes_of("str_rol_i64_min_plus1"), bytes_of("map_rol_i64_min_plus1"));
    assert_eq!(bytes_of("str_rol_i64_min_plus1"), bytes_of("str_rol_pos1"));

    let sub_str = res.fields.iter().find(|f| f.id == "sub_str_rol_neg1").unwrap();
    let sub_map = res.fields.iter().find(|f| f.id == "sub_map_rol_neg1").unwrap();
    assert_eq!(sub_str.children[0].value, sub_map.children[0].value);
    assert_eq!(sub_str.children[1].value, sub_map.children[1].value);
}

#[test]
fn test_m3_validate_contents_empty() {
    // 1. Empty contents on 0-byte field succeeds.
    let ok_yaml = r#"
meta:
  id: empty_contents_ok
seq:
  - id: empty_arr
    contents: []
  - id: empty_str
    contents: ""
  - id: empty_sized
    size: 0
    contents: []
  - id: next_byte
    type: u1
"#;
    let data = vec![0x7A];
    let ok_res = KaitaiInterpreter::new(parse_ksy_yaml(ok_yaml)).parse(&mut KaitaiStream::new(&data));
    assert!(ok_res.errors.is_empty(), "Expected no errors, got {:?}", ok_res.errors);
    assert_eq!(ok_res.fields.len(), 4);
    assert_eq!(ok_res.fields[3].value.to_i64(), 0x7A);

    // 2. Non-empty bytes compared against contents: [] must fail.
    let mismatch_arr_yaml = r#"
meta:
  id: empty_contents_mismatch_arr
seq:
  - id: header
    size: 2
    contents: []
"#;
    let two_bytes = vec![0x01, 0x02];
    let err_arr = KaitaiInterpreter::new(parse_ksy_yaml(mismatch_arr_yaml)).parse(&mut KaitaiStream::new(&two_bytes));
    assert!(
        err_arr
            .errors
            .iter()
            .any(|e| e.kind == crate::core::structure::types::ParseErrorKind::ContentsMismatch),
        "Expected contents mismatch for sized field with contents: [], got {:?}",
        err_arr.errors
    );
    assert!(err_arr.fields.is_empty());

    // 3. Non-empty bytes compared against contents: "" must fail.
    let mismatch_str_yaml = r#"
meta:
  id: empty_contents_mismatch_str
seq:
  - id: header
    size: 2
    contents: ""
"#;
    let err_str = KaitaiInterpreter::new(parse_ksy_yaml(mismatch_str_yaml)).parse(&mut KaitaiStream::new(&two_bytes));
    assert!(
        err_str
            .errors
            .iter()
            .any(|e| e.kind == crate::core::structure::types::ParseErrorKind::ContentsMismatch),
        "Expected contents mismatch for sized field with contents: \"\", got {:?}",
        err_str.errors
    );
    assert!(err_str.fields.is_empty());

    // 4. Scalar field with contents: [] must fail.
    let mismatch_scalar_yaml = r#"
meta:
  id: empty_contents_mismatch_scalar
seq:
  - id: scalar
    type: u1
    contents: []
"#;
    let err_scalar = KaitaiInterpreter::new(parse_ksy_yaml(mismatch_scalar_yaml)).parse(&mut KaitaiStream::new(&two_bytes));
    assert!(
        err_scalar
            .errors
            .iter()
            .any(|e| e.kind == crate::core::structure::types::ParseErrorKind::ContentsMismatchNotBytes),
        "Expected type mismatch for scalar field with contents: [], got {:?}",
        err_scalar.errors
    );
}

#[test]
fn test_m3_condition_evaluated_once() {
    // 1. Root skipped condition + substream + shared-stream + non-_index repeated attr each evaluate `if:` only once.
    let yaml = r#"
meta:
  id: cond_once_test
types:
  sub_type:
    seq:
      - id: sub_skipped
        type: u1
        if: missing_sub == 1
  shared_type:
    seq:
      - id: shared_skipped
        type: u1
        if: missing_shared == 1
seq:
  - id: root_skipped
    type: u1
    if: missing_root == 1
  - id: sub
    type: sub_type
    size: 1
  - id: shared
    type: shared_type
  - id: rep_items
    type: u1
    repeat: expr
    repeat-expr: 4
    if: missing_rep == 0
"#;
    let ksy = parse_ksy_yaml(yaml);
    let data = vec![0xAA, 0x01, 0x02, 0x03, 0x04];
    let mut stream = KaitaiStream::new(&data);
    let res = KaitaiInterpreter::new(ksy).parse(&mut stream);

    use crate::core::structure::types::ParseErrorKind;
    let count_err = |ident: &str| {
        res.errors
            .iter()
            .filter(|e| matches!(&e.kind, ParseErrorKind::UnresolvedIdentifier(name) if name == ident))
            .count()
    };
    assert_eq!(res.errors.len(), 4, "errors: {:?}", res.errors);
    assert_eq!(count_err("missing_root"), 1, "errors: {:?}", res.errors);
    assert_eq!(count_err("sub.missing_sub"), 1, "errors: {:?}", res.errors);
    assert_eq!(count_err("shared.missing_shared"), 1, "errors: {:?}", res.errors);
    assert_eq!(count_err("missing_rep"), 1, "errors: {:?}", res.errors);

    let rep_count = res.fields.iter().filter(|f| f.id.starts_with("rep_items[")).count();
    assert_eq!(rep_count, 4);

    // 2. Non-repeated field whose `if:` passes (missing_eof == 0) but parsing fails on EOF evaluates `if:` only once.
    let eof_yaml = r#"
meta:
  id: cond_once_eof
seq:
  - id: only_byte
    type: u1
    if: missing_eof == 0
"#;
    let empty = Vec::new();
    let eof_res = KaitaiInterpreter::new(parse_ksy_yaml(eof_yaml)).parse(&mut KaitaiStream::new(&empty));
    let missing_eof_count = eof_res
        .errors
        .iter()
        .filter(|e| matches!(&e.kind, ParseErrorKind::UnresolvedIdentifier(name) if name == "missing_eof"))
        .count();
    assert_eq!(missing_eof_count, 1, "errors: {:?}", eof_res.errors);
    assert!(
        eof_res.errors.iter().any(|e| e.kind == ParseErrorKind::EndOfStream),
        "errors: {:?}",
        eof_res.errors
    );

    // 3. `_index`-dependent `if:` inside repeat must still be evaluated on each iteration.
    let idx_yaml = r#"
meta:
  id: cond_per_index_test
seq:
  - id: items
    type: u1
    repeat: expr
    repeat-expr: 3
    if: missing_idx + _index == 0
"#;
    let idx_res = KaitaiInterpreter::new(parse_ksy_yaml(idx_yaml)).parse(&mut KaitaiStream::new(&data));
    assert_eq!(idx_res.errors.len(), 3, "errors: {:?}", idx_res.errors);
    assert!(
        idx_res
            .errors
            .iter()
            .all(|e| matches!(&e.kind, ParseErrorKind::UnresolvedIdentifier(name) if name == "missing_idx"))
    );
    assert_eq!(idx_res.fields.len(), 1);
    assert_eq!(idx_res.fields[0].id, "items[0]");
}
