use super::decoder::{ProtobufParseConfig, decode_protobuf_buffer};
use super::schema::ProtoSchema;
use super::wire::{ProtobufDecodeType, WireType};
use crate::core::structure::types::FieldValue;
use std::collections::BTreeMap;
use std::sync::Arc;

const SAMPLE_PROTO: &str = include_str!("../../../../testdata/structure/sample.proto");

fn encode_varint(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
}

fn encode_tag(field_number: u32, wire_type: WireType, out: &mut Vec<u8>) {
    encode_varint(((field_number as u64) << 3) | (wire_type as u64), out);
}

fn encode_len(field_number: u32, data: &[u8], out: &mut Vec<u8>) {
    encode_tag(field_number, WireType::Len, out);
    encode_varint(data.len() as u64, out);
    out.extend_from_slice(data);
}

#[test]
fn parses_sample_proto_fixture_with_wkt_and_resolves_root_messages() {
    let schema = ProtoSchema::from_source("sample.proto", SAMPLE_PROTO).unwrap();
    assert_eq!(schema.default_root_message(), Some("xvw.demo.SampleMessage"));
    assert!(schema.top_level_messages.contains(&"xvw.demo.SampleMessage".to_string()));
    assert!(schema.top_level_messages.contains(&"xvw.demo.SecondaryPayload".to_string()));
    assert!(schema.messages.contains_key("xvw.demo.SampleMessage.Metadata"));
    assert!(schema.messages.contains_key("google.protobuf.Timestamp"));
    let status_enum = schema.enums.get("xvw.demo.Status").unwrap();
    assert_eq!(status_enum.label_for(1).as_deref(), Some("STATUS_ACTIVE"));
    assert_eq!(status_enum.label_for(-1).as_deref(), Some("STATUS_ERROR"));
    assert_eq!(status_enum.label_for(999), None);
}

#[test]
fn schema_decodes_names_enums_nested_maps_wkt_and_unknown_fields() {
    let schema = Arc::new(ProtoSchema::from_source("sample.proto", SAMPLE_PROTO).unwrap());

    let mut meta_bytes = Vec::new();
    encode_len(1, b"env", &mut meta_bytes);
    encode_tag(2, WireType::Varint, &mut meta_bytes);
    encode_varint(5, &mut meta_bytes); // sint64(-3)

    let mut map_entry = Vec::new();
    encode_len(1, b"hp", &mut map_entry);
    encode_tag(2, WireType::Varint, &mut map_entry);
    encode_varint(100, &mut map_entry);

    let mut ts_bytes = Vec::new();
    encode_tag(1, WireType::Varint, &mut ts_bytes);
    encode_varint(1_700_000_000, &mut ts_bytes);
    encode_tag(2, WireType::Varint, &mut ts_bytes);
    encode_varint(500, &mut ts_bytes);

    let mut msg = Vec::new();
    // 1: id = 7
    encode_tag(1, WireType::Varint, &mut msg);
    encode_varint(7, &mut msg);
    // 2: name = "alice"
    encode_len(2, b"alice", &mut msg);
    // 3: status = STATUS_ACTIVE (1)
    encode_tag(3, WireType::Varint, &mut msg);
    encode_varint(1, &mut msg);
    // 4: delta = sint32(-2) -> zigzag 3
    encode_tag(4, WireType::Varint, &mut msg);
    encode_varint(3, &mut msg);
    // 5: meta
    encode_len(5, &meta_bytes, &mut msg);
    // 6: packed repeated Status [0, 2]
    encode_len(6, &[0, 2], &mut msg);
    // 7: map<string, int32> scores {"hp": 100}
    encode_len(7, &map_entry, &mut msg);
    // 8: created_at (Timestamp)
    encode_len(8, &ts_bytes, &mut msg);
    // 9: oneof text_note = "note"
    encode_len(9, b"note", &mut msg);
    // 99: unknown field -> still decoded schemalessly
    encode_tag(99, WireType::Varint, &mut msg);
    encode_varint(123, &mut msg);

    let cfg = ProtobufParseConfig {
        start_offset: 0,
        length: None,
        type_overrides: BTreeMap::new(),
        schema: Some(schema),
        root_message: None,
    };
    let result = decode_protobuf_buffer(&msg, &cfg, None);
    assert!(result.errors.is_empty(), "unexpected errors: {:?}", result.errors);
    assert_eq!(result.definition_id, "proto:SampleMessage");
    assert_eq!(result.fields.len(), 10);

    let f_id = result.fields.get(0).unwrap();
    assert_eq!(f_id.id, "id");
    assert_eq!(f_id.value, FieldValue::U64(7));

    let f_name = result.fields.get(1).unwrap();
    assert_eq!(f_name.id, "name");
    assert_eq!(f_name.value, FieldValue::String("alice".to_string()));

    let f_status = result.fields.get(2).unwrap();
    assert_eq!(f_status.id, "status");
    assert_eq!(f_status.field_type, "Status");
    assert_eq!(f_status.value, FieldValue::I32(1));
    assert_eq!(f_status.enum_label.as_deref(), Some("STATUS_ACTIVE"));

    let f_delta = result.fields.get(3).unwrap();
    assert_eq!(f_delta.id, "delta");
    assert_eq!(f_delta.field_type, "sint32");
    assert_eq!(f_delta.value, FieldValue::I32(-2));

    let f_meta = result.fields.get(4).unwrap();
    assert_eq!(f_meta.id, "meta");
    assert_eq!(f_meta.field_type, "Metadata");
    assert_eq!(f_meta.children.len(), 2);
    assert_eq!(f_meta.children[0].id, "key");
    assert_eq!(f_meta.children[1].id, "counter");
    assert_eq!(f_meta.children[1].value, FieldValue::I64(-3));

    let f_hist = result.fields.get(5).unwrap();
    assert_eq!(f_hist.id, "history");
    assert_eq!(f_hist.field_type, "packed<Status>");
    assert_eq!(f_hist.children.len(), 2);
    assert_eq!(f_hist.children[0].enum_label.as_deref(), Some("STATUS_UNSPECIFIED"));
    assert_eq!(f_hist.children[1].enum_label.as_deref(), Some("STATUS_PAUSED"));

    let f_scores = result.fields.get(6).unwrap();
    assert_eq!(f_scores.id, "scores");
    assert_eq!(f_scores.field_type, "map<string, int32>");
    assert_eq!(f_scores.children[0].id, "key");
    assert_eq!(f_scores.children[0].value, FieldValue::String("hp".to_string()));
    assert_eq!(f_scores.children[1].id, "value");
    assert_eq!(f_scores.children[1].value, FieldValue::I32(100));

    let f_ts = result.fields.get(7).unwrap();
    assert_eq!(f_ts.id, "created_at");
    assert_eq!(f_ts.field_type, "Timestamp");
    assert_eq!(f_ts.children[0].id, "seconds");
    assert_eq!(f_ts.children[0].value, FieldValue::I64(1_700_000_000));

    let f_note = result.fields.get(8).unwrap();
    assert_eq!(f_note.id, "text_note");
    assert!(f_note.description.as_deref().unwrap().contains("oneof: payload"));

    let f_unknown = result.fields.get(9).unwrap();
    assert_eq!(f_unknown.id, "unknown_#99");
    assert_eq!(f_unknown.value, FieldValue::U64(123));

    let meta = result.protobuf_meta.as_ref().unwrap();
    assert!(meta.fields_by_tree_path[&vec![2]].has_schema_type);
    assert!(!meta.fields_by_tree_path[&vec![9]].has_schema_type);
}

#[test]
fn root_message_switching_and_manual_overrides_on_known_fields_work() {
    let schema = Arc::new(ProtoSchema::from_source("sample.proto", SAMPLE_PROTO).unwrap());

    let mut msg = Vec::new();
    encode_tag(1, WireType::I32, &mut msg);
    msg.extend_from_slice(&0x1234_5678u32.to_le_bytes());
    encode_tag(2, WireType::I64, &mut msg);
    msg.extend_from_slice(&2.5f64.to_le_bytes());

    let mut overrides = BTreeMap::new();
    overrides.insert(vec![1], ProtobufDecodeType::Sfixed32);

    let cfg = ProtobufParseConfig {
        start_offset: 0,
        length: None,
        type_overrides: overrides,
        schema: Some(schema),
        root_message: Some("xvw.demo.SecondaryPayload".to_string()),
    };
    let result = decode_protobuf_buffer(&msg, &cfg, None);
    assert!(result.errors.is_empty());
    assert_eq!(result.definition_id, "proto:SecondaryPayload");
    assert_eq!(result.fields.get(0).unwrap().id, "crc");
    assert_eq!(result.fields.get(0).unwrap().field_type, "sfixed32");
    assert_eq!(result.fields.get(1).unwrap().id, "ratio");
    assert_eq!(result.fields.get(1).unwrap().value, FieldValue::F64(2.5));

    let meta = result.protobuf_meta.as_ref().unwrap();
    assert!(meta.fields_by_tree_path[&vec![0]].is_overridden);
    assert!(meta.fields_by_tree_path[&vec![0]].has_schema_type);
}

#[test]
fn wire_type_mismatch_decodes_gracefully_with_note() {
    let schema = Arc::new(ProtoSchema::from_source("sample.proto", SAMPLE_PROTO).unwrap());

    // Field #2 in SampleMessage is `string name`, but wire encodes a Varint!
    let mut msg = Vec::new();
    encode_tag(2, WireType::Varint, &mut msg);
    encode_varint(42, &mut msg);

    let cfg = ProtobufParseConfig {
        schema: Some(schema),
        ..Default::default()
    };
    let result = decode_protobuf_buffer(&msg, &cfg, None);
    assert!(result.errors.is_empty());
    let f = result.fields.get(0).unwrap();
    assert_eq!(f.id, "name");
    assert_eq!(f.value, FieldValue::U64(42));
    assert!(f.description.as_deref().unwrap().contains("wire mismatch"));
}

#[test]
fn proto2_groups_extensions_and_imports_resolve_properly() {
    let base_proto = r#"
        syntax = "proto2";
        package acme.base;

        message Envelope {
            extensions 100 to 200;
            optional group Header = 1 {
                required uint32 version = 1;
            }
        }
    "#;

    let ext_proto = r#"
        syntax = "proto2";
        package acme.ext;
        import "base.proto";

        extend acme.base.Envelope {
            optional sint32 priority = 105;
        }
    "#;

    let schema = ProtoSchema::from_source_with_imports("ext.proto", ext_proto, |imp| {
        if imp == "base.proto" { Ok(Some(base_proto.to_string())) } else { Ok(None) }
    })
    .unwrap();

    let mut msg = Vec::new();
    encode_tag(1, WireType::SGroup, &mut msg);
    encode_tag(1, WireType::Varint, &mut msg);
    encode_varint(2, &mut msg);
    encode_tag(1, WireType::EGroup, &mut msg);
    encode_tag(105, WireType::Varint, &mut msg);
    encode_varint(5, &mut msg); // sint32(-3)

    let cfg = ProtobufParseConfig {
        schema: Some(Arc::new(schema)),
        root_message: Some("acme.base.Envelope".to_string()),
        ..Default::default()
    };
    let result = decode_protobuf_buffer(&msg, &cfg, None);
    assert!(result.errors.is_empty(), "errors: {:?}", result.errors);
    assert_eq!(result.fields.len(), 2);
    assert_eq!(result.fields.get(0).unwrap().id, "header");
    assert_eq!(result.fields.get(0).unwrap().field_type, "Header");
    assert_eq!(result.fields.get(0).unwrap().children[0].id, "version");
    assert_eq!(result.fields.get(1).unwrap().id, "priority");
    assert_eq!(result.fields.get(1).unwrap().value, FieldValue::I32(-3));
}
