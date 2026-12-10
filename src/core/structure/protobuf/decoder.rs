use super::schema::{ProtoEnumDef, ProtoFieldDef, ProtoFieldType, ProtoMessageDef, ProtoSchema};
use super::wire::{
    PackedElementType, ProtobufDecodeType, WireDecodeError, WireDecodeErrorKind, WireType, read_tag, read_varint, zigzag_decode_32, zigzag_decode_64,
};
use crate::core::structure::palette;
use crate::core::structure::types::{FieldValue, ParseError, ParseResult, ParsedField};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Maximum message/group nesting depth allowed during decoding.
pub const MAX_RECURSION_DEPTH: usize = 64;
/// Maximum total fields emitted across a single Protobuf parse.
pub const MAX_FIELDS: usize = 200_000;

/// Configuration for decoding a byte buffer as a Protocol Buffers message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProtobufParseConfig {
    /// Byte offset (linear `BufferOffset`) where the Protobuf message begins.
    pub start_offset: usize,
    /// Optional maximum byte length from `start_offset` to parse (`None` = until EOF).
    pub length: Option<usize>,
    /// Manual decode-type overrides keyed by field-number path from the root message (e.g. `[4, 2]`).
    pub type_overrides: BTreeMap<Vec<u32>, ProtobufDecodeType>,
    /// Optional loaded `.proto` schema.
    pub schema: Option<Arc<ProtoSchema>>,
    /// Selected root message full name inside `schema` (`None` = schema default root message).
    pub root_message: Option<String>,
}

/// Per-node Protobuf metadata stored outside [`ParsedField`] for UI type-selection menus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtobufFieldMeta {
    pub field_number: u32,
    pub field_number_path: Vec<u32>,
    pub wire_type: WireType,
    pub active_decode_type: ProtobufDecodeType,
    pub is_overridden: bool,
    pub has_schema_type: bool,
    pub is_packed_element: bool,
}

/// Metadata attached to a [`ParseResult`] produced by the Protobuf decoder.
#[derive(Debug, Clone)]
pub struct ProtobufMetadata {
    pub fields_by_tree_path: HashMap<Vec<usize>, ProtobufFieldMeta>,
    pub start_offset: usize,
    #[cfg_attr(not(test), allow(dead_code))]
    pub parsed_end_offset: usize,
    pub range_end_offset: usize,
}

/// Decodes a byte buffer as a Protocol Buffers message starting at `config.start_offset`.
pub fn decode_protobuf_buffer(data: &[u8], config: &ProtobufParseConfig, cancel_token: Option<&AtomicBool>) -> ParseResult {
    let root_msg = config.schema.as_ref().and_then(|schema| {
        let target = config.root_message.as_deref().or_else(|| schema.default_root_message())?;
        schema.messages.get(target)
    });
    let definition_id = match root_msg {
        Some(msg) => format!("proto:{}", msg.short_name),
        None => "protobuf".to_string(),
    };

    if config.start_offset > data.len() {
        let err = WireDecodeError::new(
            config.start_offset,
            WireDecodeErrorKind::InvalidStartOffset {
                start_offset: config.start_offset,
                data_len: data.len(),
            },
        );
        let meta = Arc::new(ProtobufMetadata {
            fields_by_tree_path: HashMap::new(),
            start_offset: config.start_offset,
            parsed_end_offset: config.start_offset,
            range_end_offset: config.start_offset,
        });
        return ParseResult::new(
            definition_id,
            Vec::new(),
            0,
            vec![ParseError::new(
                crate::core::structure::types::ParseErrorKind::WireDecode(err.kind),
                config.start_offset,
            )],
        )
        .with_protobuf_meta(meta);
    }

    let range_end = match config.length {
        Some(len) => config.start_offset.saturating_add(len).min(data.len()),
        None => data.len(),
    };
    let slice = &data[config.start_offset..range_end];

    let mut ctx = DecoderContext {
        base_offset: config.start_offset,
        config,
        cancel_token,
        errors: Vec::new(),
        total_fields: 0,
        fields_by_tree_path: HashMap::new(),
    };

    let (fields, local_end, _) = ctx.decode_message_range(slice, 0, slice.len(), root_msg, None, 0, &[], &[]);
    let parsed_end_offset = config.start_offset.saturating_add(local_end);

    let meta = Arc::new(ProtobufMetadata {
        fields_by_tree_path: ctx.fields_by_tree_path,
        start_offset: config.start_offset,
        parsed_end_offset,
        range_end_offset: range_end,
    });

    ParseResult::new(definition_id, fields, local_end, ctx.errors).with_protobuf_meta(meta)
}

struct DecoderContext<'a> {
    base_offset: usize,
    config: &'a ProtobufParseConfig,
    cancel_token: Option<&'a AtomicBool>,
    errors: Vec<ParseError>,
    total_fields: usize,
    fields_by_tree_path: HashMap<Vec<usize>, ProtobufFieldMeta>,
}

impl<'a> DecoderContext<'a> {
    fn schema(&self) -> Option<&'a ProtoSchema> {
        self.config.schema.as_deref()
    }

    fn check_limits_and_cancel(&mut self, abs_offset: usize) -> bool {
        if self.total_fields >= MAX_FIELDS {
            self.push_wire_error(WireDecodeError::new(abs_offset, WireDecodeErrorKind::FieldLimitExceeded));
            return false;
        }
        if self.total_fields.is_multiple_of(64)
            && let Some(token) = self.cancel_token
            && token.load(Ordering::Relaxed)
        {
            self.push_wire_error(WireDecodeError::new(abs_offset, WireDecodeErrorKind::Cancelled));
            return false;
        }
        true
    }

    fn push_wire_error(&mut self, err: WireDecodeError) {
        self.errors
            .push(ParseError::new(crate::core::structure::types::ParseErrorKind::WireDecode(err.kind), err.offset));
    }

    fn push_local_error(&mut self, local_offset: usize, kind: WireDecodeErrorKind) {
        self.push_wire_error(WireDecodeError::new(self.base_offset.saturating_add(local_offset), kind));
    }

    /// Decodes fields inside `buf[start..end]`.
    ///
    /// Returns `(fields, end_pos_reached, matched_end_group)`.
    #[allow(clippy::too_many_arguments)]
    fn decode_message_range(
        &mut self,
        buf: &[u8],
        start: usize,
        end: usize,
        current_msg: Option<&ProtoMessageDef>,
        expected_group: Option<u32>,
        depth: usize,
        parent_field_num_path: &[u32],
        parent_tree_path: &[usize],
    ) -> (Vec<ParsedField>, usize, bool) {
        let mut fields = Vec::new();
        let mut pos = start;
        let scoped = &buf[..end];

        while pos < end {
            if !self.check_limits_and_cancel(self.base_offset.saturating_add(pos)) {
                return (fields, pos, false);
            }

            let tag_start = pos;
            let (field_number, wire_type, after_tag) = match read_tag(scoped, pos) {
                Ok(tag) => tag,
                Err(err) => {
                    self.push_wire_error(WireDecodeError::new(self.base_offset.saturating_add(err.offset), err.kind));
                    return (fields, pos, false);
                }
            };

            if wire_type == WireType::EGroup {
                if expected_group == Some(field_number) {
                    return (fields, after_tag, true);
                }
                self.push_local_error(tag_start, WireDecodeErrorKind::UnexpectedEndGroup(field_number));
                return (fields, pos, false);
            }

            let mut field_num_path = Vec::with_capacity(parent_field_num_path.len() + 1);
            field_num_path.extend_from_slice(parent_field_num_path);
            field_num_path.push(field_number);

            let mut tree_path = Vec::with_capacity(parent_tree_path.len() + 1);
            tree_path.extend_from_slice(parent_tree_path);
            tree_path.push(fields.len());

            let field_def = current_msg.and_then(|msg| msg.fields_by_number.get(&field_number));
            let has_schema_type = field_def.is_some();
            let field_name = field_def.map(|d| d.name.clone()).unwrap_or_else(|| {
                if current_msg.is_some() {
                    format!("unknown_#{field_number}")
                } else {
                    format!("field_{field_number}")
                }
            });

            let override_type = self
                .config
                .type_overrides
                .get(&field_num_path)
                .copied()
                .filter(|t| t.compatible_with(wire_type));

            let field_color = palette::color(field_number as usize);
            let tag_bytes = after_tag - tag_start;
            let oneof_suffix = field_def
                .and_then(|d| d.oneof_name.as_deref())
                .map(|o| format!(", oneof: {o}"))
                .unwrap_or_default();

            let (parsed_field, next_pos, should_stop_outer) = match wire_type {
                WireType::Varint => {
                    let (raw, after_val) = match read_varint(scoped, after_tag) {
                        Ok(res) => res,
                        Err(err) => {
                            self.push_wire_error(WireDecodeError::new(self.base_offset.saturating_add(err.offset), err.kind));
                            return (fields, pos, false);
                        }
                    };
                    let val_bytes = after_val - after_tag;

                    let (decode_type, type_label, enum_label, mismatch_note) = if let Some(ov) = override_type {
                        (ov, ov.label().to_string(), None, None)
                    } else if let Some(def) = field_def {
                        match &def.field_type {
                            ProtoFieldType::Scalar(scalar) if scalar.expected_wire_type() == WireType::Varint => {
                                (scalar.to_decode_type(), scalar.label().to_string(), None, None)
                            }
                            ProtoFieldType::Enum(enum_fqdn) => {
                                let enum_def = self.schema().and_then(|s| s.enums.get(enum_fqdn));
                                let type_label = enum_def.map(|e| e.short_name.clone()).unwrap_or_else(|| "enum".to_string());
                                let label = enum_def.and_then(|e| e.label_for(raw as i32));
                                (ProtobufDecodeType::Int32, type_label, label, None)
                            }
                            other => {
                                let dt = ProtobufDecodeType::default_for_wire(WireType::Varint, None);
                                let expected = self.schema().map(|s| other.short_label(s)).unwrap_or_else(|| "other".to_string());
                                (dt, dt.label().to_string(), None, Some(format!(", wire mismatch: expected {expected}")))
                            }
                        }
                    } else {
                        let dt = ProtobufDecodeType::default_for_wire(WireType::Varint, None);
                        (dt, dt.label().to_string(), None, None)
                    };

                    let value = decode_varint_value(raw, decode_type);
                    let mut desc = format!(
                        "field #{field_number}, wire: {} (tag {tag_bytes}B, val {val_bytes}B){oneof_suffix}",
                        wire_type.label()
                    );
                    if let Some(note) = mismatch_note {
                        desc.push_str(&note);
                    }

                    let field = ParsedField {
                        id: field_name,
                        field_type: type_label,
                        offset: self.base_offset.saturating_add(tag_start),
                        size: after_val - tag_start,
                        value,
                        color: field_color,
                        description: Some(desc),
                        children: Vec::new(),
                        enum_label,
                        is_instance: false,
                    };
                    self.total_fields += 1;
                    self.fields_by_tree_path.insert(
                        tree_path,
                        ProtobufFieldMeta {
                            field_number,
                            field_number_path: field_num_path,
                            wire_type,
                            active_decode_type: decode_type,
                            is_overridden: override_type.is_some(),
                            has_schema_type,
                            is_packed_element: false,
                        },
                    );
                    (field, after_val, false)
                }
                WireType::I64 => {
                    let Some(after_val) = after_tag.checked_add(8).filter(|&p| p <= end) else {
                        self.push_local_error(after_tag, WireDecodeErrorKind::TruncatedFixed64);
                        return (fields, pos, false);
                    };
                    let bytes: [u8; 8] = scoped[after_tag..after_val].try_into().expect("8 bytes verified");

                    let (decode_type, type_label, mismatch_note) = if let Some(ov) = override_type {
                        (ov, ov.label().to_string(), None)
                    } else if let Some(def) = field_def {
                        match &def.field_type {
                            ProtoFieldType::Scalar(scalar) if scalar.expected_wire_type() == WireType::I64 => {
                                (scalar.to_decode_type(), scalar.label().to_string(), None)
                            }
                            other => {
                                let dt = ProtobufDecodeType::default_for_wire(WireType::I64, None);
                                let expected = self.schema().map(|s| other.short_label(s)).unwrap_or_else(|| "other".to_string());
                                (dt, dt.label().to_string(), Some(format!(", wire mismatch: expected {expected}")))
                            }
                        }
                    } else {
                        let dt = ProtobufDecodeType::default_for_wire(WireType::I64, None);
                        (dt, dt.label().to_string(), None)
                    };

                    let value = decode_i64_value(bytes, decode_type);
                    let mut desc = format!("field #{field_number}, wire: {} (tag {tag_bytes}B, val 8B){oneof_suffix}", wire_type.label());
                    if let Some(note) = mismatch_note {
                        desc.push_str(&note);
                    }
                    let field = ParsedField {
                        id: field_name,
                        field_type: type_label,
                        offset: self.base_offset.saturating_add(tag_start),
                        size: after_val - tag_start,
                        value,
                        color: field_color,
                        description: Some(desc),
                        children: Vec::new(),
                        enum_label: None,
                        is_instance: false,
                    };
                    self.total_fields += 1;
                    self.fields_by_tree_path.insert(
                        tree_path,
                        ProtobufFieldMeta {
                            field_number,
                            field_number_path: field_num_path,
                            wire_type,
                            active_decode_type: decode_type,
                            is_overridden: override_type.is_some(),
                            has_schema_type,
                            is_packed_element: false,
                        },
                    );
                    (field, after_val, false)
                }
                WireType::I32 => {
                    let Some(after_val) = after_tag.checked_add(4).filter(|&p| p <= end) else {
                        self.push_local_error(after_tag, WireDecodeErrorKind::TruncatedFixed32);
                        return (fields, pos, false);
                    };
                    let bytes: [u8; 4] = scoped[after_tag..after_val].try_into().expect("4 bytes verified");

                    let (decode_type, type_label, mismatch_note) = if let Some(ov) = override_type {
                        (ov, ov.label().to_string(), None)
                    } else if let Some(def) = field_def {
                        match &def.field_type {
                            ProtoFieldType::Scalar(scalar) if scalar.expected_wire_type() == WireType::I32 => {
                                (scalar.to_decode_type(), scalar.label().to_string(), None)
                            }
                            other => {
                                let dt = ProtobufDecodeType::default_for_wire(WireType::I32, None);
                                let expected = self.schema().map(|s| other.short_label(s)).unwrap_or_else(|| "other".to_string());
                                (dt, dt.label().to_string(), Some(format!(", wire mismatch: expected {expected}")))
                            }
                        }
                    } else {
                        let dt = ProtobufDecodeType::default_for_wire(WireType::I32, None);
                        (dt, dt.label().to_string(), None)
                    };

                    let value = decode_i32_value(bytes, decode_type);
                    let mut desc = format!("field #{field_number}, wire: {} (tag {tag_bytes}B, val 4B){oneof_suffix}", wire_type.label());
                    if let Some(note) = mismatch_note {
                        desc.push_str(&note);
                    }
                    let field = ParsedField {
                        id: field_name,
                        field_type: type_label,
                        offset: self.base_offset.saturating_add(tag_start),
                        size: after_val - tag_start,
                        value,
                        color: field_color,
                        description: Some(desc),
                        children: Vec::new(),
                        enum_label: None,
                        is_instance: false,
                    };
                    self.total_fields += 1;
                    self.fields_by_tree_path.insert(
                        tree_path,
                        ProtobufFieldMeta {
                            field_number,
                            field_number_path: field_num_path,
                            wire_type,
                            active_decode_type: decode_type,
                            is_overridden: override_type.is_some(),
                            has_schema_type,
                            is_packed_element: false,
                        },
                    );
                    (field, after_val, false)
                }
                WireType::Len => {
                    let (len_u64, payload_start) = match read_varint(scoped, after_tag) {
                        Ok(res) => res,
                        Err(err) => {
                            self.push_wire_error(WireDecodeError::new(self.base_offset.saturating_add(err.offset), err.kind));
                            return (fields, pos, false);
                        }
                    };
                    let Ok(payload_len) = usize::try_from(len_u64) else {
                        self.push_local_error(after_tag, WireDecodeErrorKind::LengthExceedsLimit(len_u64));
                        return (fields, pos, false);
                    };
                    let available = end.saturating_sub(payload_start);
                    if payload_len > available {
                        self.push_local_error(
                            after_tag,
                            WireDecodeErrorKind::TruncatedLengthPayload {
                                declared: payload_len,
                                available,
                            },
                        );
                        return (fields, pos, false);
                    }
                    let payload_end = payload_start + payload_len;
                    let payload = &scoped[payload_start..payload_end];
                    let len_bytes = payload_start - after_tag;

                    enum LenSchemaAction<'s> {
                        DecodeType(ProtobufDecodeType, String, Option<String>),
                        Message(&'s ProtoMessageDef, String),
                        Map(ProtoMessageDef, String),
                        PackedEnum(&'s ProtoEnumDef, String),
                    }

                    let action = if let Some(ov) = override_type {
                        LenSchemaAction::DecodeType(ov, ov.label().to_string(), None)
                    } else if let Some(def) = field_def {
                        match &def.field_type {
                            ProtoFieldType::Scalar(scalar) if scalar.expected_wire_type() == WireType::Len => {
                                let dt = scalar.to_decode_type();
                                LenSchemaAction::DecodeType(dt, scalar.label().to_string(), None)
                            }
                            ProtoFieldType::Scalar(scalar) if def.is_repeated => {
                                if let Some(elem) = scalar.to_packed_element_type() {
                                    LenSchemaAction::DecodeType(ProtobufDecodeType::Packed(elem), elem.packed_label().to_string(), None)
                                } else {
                                    let dt = ProtobufDecodeType::default_for_wire(WireType::Len, Some(payload));
                                    let expected = self.schema().map(|s| def.field_type.short_label(s)).unwrap_or_else(|| "other".to_string());
                                    LenSchemaAction::DecodeType(dt, dt.label().to_string(), Some(format!(", wire mismatch: expected {expected}")))
                                }
                            }
                            ProtoFieldType::Enum(enum_fqdn) if def.is_repeated => {
                                if let Some(enum_def) = self.schema().and_then(|s| s.enums.get(enum_fqdn)) {
                                    let type_label = format!("packed<{}>", enum_def.short_name);
                                    LenSchemaAction::PackedEnum(enum_def, type_label)
                                } else {
                                    LenSchemaAction::DecodeType(ProtobufDecodeType::Packed(PackedElementType::Int32), "packed<enum>".to_string(), None)
                                }
                            }
                            ProtoFieldType::Message(msg_fqdn) => {
                                if let Some(child_msg) = self.schema().and_then(|s| s.messages.get(msg_fqdn)) {
                                    LenSchemaAction::Message(child_msg, child_msg.short_name.clone())
                                } else {
                                    LenSchemaAction::DecodeType(ProtobufDecodeType::Message, "message".to_string(), None)
                                }
                            }
                            ProtoFieldType::Map { key, value } => {
                                let type_label = self
                                    .schema()
                                    .map(|s| format!("map<{}, {}>", key.label(), value.short_label(s)))
                                    .unwrap_or_else(|| "map".to_string());
                                let mut map_fields = BTreeMap::new();
                                map_fields.insert(
                                    1,
                                    ProtoFieldDef {
                                        name: "key".to_string(),
                                        number: 1,
                                        field_type: ProtoFieldType::Scalar(*key),
                                        is_repeated: false,
                                        packed: None,
                                        oneof_name: None,
                                    },
                                );
                                map_fields.insert(
                                    2,
                                    ProtoFieldDef {
                                        name: "value".to_string(),
                                        number: 2,
                                        field_type: (**value).clone(),
                                        is_repeated: false,
                                        packed: None,
                                        oneof_name: None,
                                    },
                                );
                                let synthetic = ProtoMessageDef {
                                    full_name: type_label.clone(),
                                    short_name: type_label.clone(),
                                    fields_by_number: map_fields,
                                };
                                LenSchemaAction::Map(synthetic, type_label)
                            }
                            other => {
                                let dt = ProtobufDecodeType::default_for_wire(WireType::Len, Some(payload));
                                let expected = self.schema().map(|s| other.short_label(s)).unwrap_or_else(|| "other".to_string());
                                LenSchemaAction::DecodeType(dt, dt.label().to_string(), Some(format!(", wire mismatch: expected {expected}")))
                            }
                        }
                    } else {
                        let dt = ProtobufDecodeType::default_for_wire(WireType::Len, Some(payload));
                        LenSchemaAction::DecodeType(dt, dt.label().to_string(), None)
                    };

                    let (active_decode_type, type_label, mismatch_note) = match &action {
                        LenSchemaAction::DecodeType(dt, label, note) => (*dt, label.clone(), note.clone()),
                        LenSchemaAction::Message(_, label) | LenSchemaAction::Map(_, label) => (ProtobufDecodeType::Message, label.clone(), None),
                        LenSchemaAction::PackedEnum(_, label) => (ProtobufDecodeType::Packed(PackedElementType::Int32), label.clone(), None),
                    };

                    self.total_fields += 1;
                    self.fields_by_tree_path.insert(
                        tree_path.clone(),
                        ProtobufFieldMeta {
                            field_number,
                            field_number_path: field_num_path.clone(),
                            wire_type,
                            active_decode_type,
                            is_overridden: override_type.is_some(),
                            has_schema_type,
                            is_packed_element: false,
                        },
                    );

                    let mut desc = format!(
                        "field #{field_number}, wire: {} (tag {tag_bytes}B, len {len_bytes}B, data {payload_len}B){oneof_suffix}",
                        wire_type.label()
                    );
                    if let Some(note) = mismatch_note {
                        desc.push_str(&note);
                    }

                    let (value, children) = match action {
                        LenSchemaAction::DecodeType(ProtobufDecodeType::Bytes, _, _) => (FieldValue::Bytes(payload.to_vec()), Vec::new()),
                        LenSchemaAction::DecodeType(ProtobufDecodeType::String, _, _) => match std::str::from_utf8(payload) {
                            Ok(text) => (FieldValue::String(text.to_owned()), Vec::new()),
                            Err(_) => {
                                desc.push_str(" (invalid UTF-8, lossy)");
                                (FieldValue::String(String::from_utf8_lossy(payload).into_owned()), Vec::new())
                            }
                        },
                        LenSchemaAction::DecodeType(ProtobufDecodeType::Message, _, _) => {
                            if depth + 1 >= MAX_RECURSION_DEPTH {
                                self.push_local_error(payload_start, WireDecodeErrorKind::RecursionLimitExceeded);
                                desc.push_str(" (recursion limit exceeded)");
                                (FieldValue::Struct, Vec::new())
                            } else {
                                let err_before = self.errors.len();
                                let (sub_fields, _, _) =
                                    self.decode_message_range(buf, payload_start, payload_end, None, None, depth + 1, &field_num_path, &tree_path);
                                if self.errors.len() > err_before {
                                    desc.push_str(" (inner decode error)");
                                }
                                (FieldValue::Struct, sub_fields)
                            }
                        }
                        LenSchemaAction::Message(child_msg, _) => {
                            if depth + 1 >= MAX_RECURSION_DEPTH {
                                self.push_local_error(payload_start, WireDecodeErrorKind::RecursionLimitExceeded);
                                desc.push_str(" (recursion limit exceeded)");
                                (FieldValue::Struct, Vec::new())
                            } else {
                                let err_before = self.errors.len();
                                let (sub_fields, _, _) =
                                    self.decode_message_range(buf, payload_start, payload_end, Some(child_msg), None, depth + 1, &field_num_path, &tree_path);
                                if self.errors.len() > err_before {
                                    desc.push_str(" (inner decode error)");
                                }
                                (FieldValue::Struct, sub_fields)
                            }
                        }
                        LenSchemaAction::Map(synthetic, _) => {
                            if depth + 1 >= MAX_RECURSION_DEPTH {
                                self.push_local_error(payload_start, WireDecodeErrorKind::RecursionLimitExceeded);
                                desc.push_str(" (recursion limit exceeded)");
                                (FieldValue::Struct, Vec::new())
                            } else {
                                let err_before = self.errors.len();
                                let (sub_fields, _, _) =
                                    self.decode_message_range(buf, payload_start, payload_end, Some(&synthetic), None, depth + 1, &field_num_path, &tree_path);
                                if self.errors.len() > err_before {
                                    desc.push_str(" (inner decode error)");
                                }
                                (FieldValue::Struct, sub_fields)
                            }
                        }
                        LenSchemaAction::DecodeType(ProtobufDecodeType::Packed(elem_type), _, _) => {
                            let (packed_children, has_err) =
                                self.decode_packed_elements(buf, payload_start, payload_end, field_number, elem_type, None, &field_num_path, &tree_path);
                            if has_err {
                                desc.push_str(" (packed decode error)");
                            }
                            (FieldValue::Struct, packed_children)
                        }
                        LenSchemaAction::PackedEnum(enum_def, _) => {
                            let (packed_children, has_err) = self.decode_packed_elements(
                                buf,
                                payload_start,
                                payload_end,
                                field_number,
                                PackedElementType::Int32,
                                Some(enum_def),
                                &field_num_path,
                                &tree_path,
                            );
                            if has_err {
                                desc.push_str(" (packed decode error)");
                            }
                            (FieldValue::Struct, packed_children)
                        }
                        LenSchemaAction::DecodeType(_, _, _) => (FieldValue::Bytes(payload.to_vec()), Vec::new()),
                    };

                    let field = ParsedField {
                        id: field_name,
                        field_type: type_label,
                        offset: self.base_offset.saturating_add(tag_start),
                        size: payload_end - tag_start,
                        value,
                        color: field_color,
                        description: Some(desc),
                        children,
                        enum_label: None,
                        is_instance: false,
                    };
                    (field, payload_end, false)
                }
                WireType::SGroup => {
                    if depth + 1 >= MAX_RECURSION_DEPTH {
                        self.push_local_error(after_tag, WireDecodeErrorKind::RecursionLimitExceeded);
                        return (fields, pos, false);
                    }

                    let (group_msg, type_label, mismatch_note) = if let Some(def) = field_def {
                        match &def.field_type {
                            ProtoFieldType::Group(msg_fqdn) => {
                                let child_msg = self.schema().and_then(|s| s.messages.get(msg_fqdn));
                                let label = child_msg
                                    .map(|m| m.short_name.clone())
                                    .unwrap_or_else(|| ProtobufDecodeType::Group.label().to_string());
                                (child_msg, label, None)
                            }
                            other => {
                                let expected = self.schema().map(|s| other.short_label(s)).unwrap_or_else(|| "other".to_string());
                                (
                                    None,
                                    ProtobufDecodeType::Group.label().to_string(),
                                    Some(format!(", wire mismatch: expected {expected}")),
                                )
                            }
                        }
                    } else {
                        (None, ProtobufDecodeType::Group.label().to_string(), None)
                    };

                    self.total_fields += 1;
                    self.fields_by_tree_path.insert(
                        tree_path.clone(),
                        ProtobufFieldMeta {
                            field_number,
                            field_number_path: field_num_path.clone(),
                            wire_type,
                            active_decode_type: ProtobufDecodeType::Group,
                            is_overridden: override_type.is_some(),
                            has_schema_type,
                            is_packed_element: false,
                        },
                    );
                    let err_before = self.errors.len();
                    let (children, group_end, closed) =
                        self.decode_message_range(buf, after_tag, end, group_msg, Some(field_number), depth + 1, &field_num_path, &tree_path);
                    let mut desc = format!("field #{field_number}, wire: group (tag {tag_bytes}B){oneof_suffix}");
                    if let Some(note) = mismatch_note {
                        desc.push_str(&note);
                    }
                    if !closed {
                        if self.errors.len() == err_before {
                            self.push_local_error(group_end, WireDecodeErrorKind::UnclosedGroup(field_number));
                        }
                        desc.push_str(" (unclosed group)");
                    }
                    let field = ParsedField {
                        id: field_name,
                        field_type: type_label,
                        offset: self.base_offset.saturating_add(tag_start),
                        size: group_end - tag_start,
                        value: FieldValue::Struct,
                        color: field_color,
                        description: Some(desc),
                        children,
                        enum_label: None,
                        is_instance: false,
                    };
                    (field, group_end, !closed)
                }
                WireType::EGroup => unreachable!("handled above"),
            };

            fields.push(parsed_field);
            pos = next_pos;
            if should_stop_outer {
                return (fields, pos, false);
            }
        }

        if expected_group.is_some() {
            return (fields, pos, false);
        }

        (fields, pos, false)
    }

    #[allow(clippy::too_many_arguments)]
    fn decode_packed_elements(
        &mut self,
        buf: &[u8],
        payload_start: usize,
        payload_end: usize,
        field_number: u32,
        elem_type: PackedElementType,
        enum_def: Option<&ProtoEnumDef>,
        field_num_path: &[u32],
        parent_tree_path: &[usize],
    ) -> (Vec<ParsedField>, bool) {
        let mut elements = Vec::new();
        let mut pos = payload_start;
        let scoped = &buf[..payload_end];
        let elem_color = palette::color(field_number as usize);
        let elem_wire = elem_type.wire_type();
        let elem_decode = elem_type.to_decode_type();

        while pos < payload_end {
            if !self.check_limits_and_cancel(self.base_offset.saturating_add(pos)) {
                return (elements, true);
            }

            let elem_start = pos;
            let (value, enum_label, next_pos) = match elem_wire {
                WireType::Varint => match read_varint(scoped, pos) {
                    Ok((raw, next_pos)) => {
                        let label = enum_def.and_then(|e| e.label_for(raw as i32));
                        (decode_varint_value(raw, elem_decode), label, next_pos)
                    }
                    Err(err) => {
                        self.push_wire_error(WireDecodeError::new(self.base_offset.saturating_add(err.offset), err.kind));
                        return (elements, true);
                    }
                },
                WireType::I32 => {
                    let Some(next_pos) = pos.checked_add(4).filter(|&p| p <= payload_end) else {
                        self.push_local_error(pos, WireDecodeErrorKind::TruncatedFixed32);
                        return (elements, true);
                    };
                    let bytes: [u8; 4] = scoped[pos..next_pos].try_into().expect("4 bytes verified");
                    (decode_i32_value(bytes, elem_decode), None, next_pos)
                }
                WireType::I64 => {
                    let Some(next_pos) = pos.checked_add(8).filter(|&p| p <= payload_end) else {
                        self.push_local_error(pos, WireDecodeErrorKind::TruncatedFixed64);
                        return (elements, true);
                    };
                    let bytes: [u8; 8] = scoped[pos..next_pos].try_into().expect("8 bytes verified");
                    (decode_i64_value(bytes, elem_decode), None, next_pos)
                }
                _ => unreachable!("packed elements only use varint, i32, or i64"),
            };

            let idx = elements.len();
            let mut elem_tree_path = Vec::with_capacity(parent_tree_path.len() + 1);
            elem_tree_path.extend_from_slice(parent_tree_path);
            elem_tree_path.push(idx);

            self.total_fields += 1;
            self.fields_by_tree_path.insert(
                elem_tree_path,
                ProtobufFieldMeta {
                    field_number,
                    field_number_path: field_num_path.to_vec(),
                    wire_type: elem_wire,
                    active_decode_type: elem_decode,
                    is_overridden: false,
                    has_schema_type: enum_def.is_some(),
                    is_packed_element: true,
                },
            );

            let elem_type_label = enum_def.map(|e| e.short_name.clone()).unwrap_or_else(|| elem_type.label().to_string());

            elements.push(ParsedField {
                id: format!("[{idx}]"),
                field_type: elem_type_label.clone(),
                offset: self.base_offset.saturating_add(elem_start),
                size: next_pos - elem_start,
                value,
                color: elem_color,
                description: Some(format!("field #{field_number}[{idx}], packed {elem_type_label}")),
                children: Vec::new(),
                enum_label,
                is_instance: false,
            });
            pos = next_pos;
        }

        (elements, false)
    }
}

#[inline]
pub(crate) fn decode_varint_value(raw: u64, decode_type: ProtobufDecodeType) -> FieldValue {
    match decode_type {
        ProtobufDecodeType::Int32 => FieldValue::I32(raw as i32),
        ProtobufDecodeType::Int64 => FieldValue::I64(raw as i64),
        ProtobufDecodeType::Uint32 => FieldValue::U32(raw as u32),
        ProtobufDecodeType::Uint64 => FieldValue::U64(raw),
        ProtobufDecodeType::Sint32 => FieldValue::I32(zigzag_decode_32(raw)),
        ProtobufDecodeType::Sint64 => FieldValue::I64(zigzag_decode_64(raw)),
        ProtobufDecodeType::Bool => FieldValue::Bool(raw != 0),
        _ => FieldValue::U64(raw),
    }
}

#[inline]
pub(crate) fn decode_i64_value(bytes: [u8; 8], decode_type: ProtobufDecodeType) -> FieldValue {
    match decode_type {
        ProtobufDecodeType::Fixed64 => FieldValue::U64(u64::from_le_bytes(bytes)),
        ProtobufDecodeType::Sfixed64 => FieldValue::I64(i64::from_le_bytes(bytes)),
        ProtobufDecodeType::Double => FieldValue::F64(f64::from_le_bytes(bytes)),
        _ => FieldValue::U64(u64::from_le_bytes(bytes)),
    }
}

#[inline]
pub(crate) fn decode_i32_value(bytes: [u8; 4], decode_type: ProtobufDecodeType) -> FieldValue {
    match decode_type {
        ProtobufDecodeType::Fixed32 => FieldValue::U32(u32::from_le_bytes(bytes)),
        ProtobufDecodeType::Sfixed32 => FieldValue::I32(i32::from_le_bytes(bytes)),
        ProtobufDecodeType::Float => FieldValue::F32(f32::from_le_bytes(bytes)),
        _ => FieldValue::U32(u32::from_le_bytes(bytes)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn schemaless_decodes_all_wire_types_and_only_guesses_string_vs_bytes() {
        let mut msg = Vec::new();
        // #1 varint: zigzag(-2) = 3
        encode_tag(1, WireType::Varint, &mut msg);
        encode_varint(3, &mut msg);
        // #2 len: UTF-8 string "hi"
        encode_tag(2, WireType::Len, &mut msg);
        encode_varint(2, &mut msg);
        msg.extend_from_slice(b"hi");
        // #3 len: valid embedded message [1: varint 150] -> MUST remain bytes (no auto-message)
        let inner = vec![0x08, 0x96, 0x01];
        encode_tag(3, WireType::Len, &mut msg);
        encode_varint(inner.len() as u64, &mut msg);
        msg.extend_from_slice(&inner);
        // #4 i32: float 1.5
        encode_tag(4, WireType::I32, &mut msg);
        msg.extend_from_slice(&1.5f32.to_le_bytes());
        // #5 i64: double -2.25
        encode_tag(5, WireType::I64, &mut msg);
        msg.extend_from_slice(&(-2.25f64).to_le_bytes());

        let result = decode_protobuf_buffer(&msg, &ProtobufParseConfig::default(), None);
        assert!(result.errors.is_empty(), "unexpected errors: {:?}", result.errors);
        assert_eq!(result.total_parsed_bytes, msg.len());
        assert_eq!(result.fields.len(), 5);

        assert_eq!(result.fields.get(0).unwrap().value, FieldValue::U64(3));
        assert_eq!(result.fields.get(0).unwrap().field_type, "uint64");

        assert_eq!(result.fields.get(1).unwrap().value, FieldValue::String("hi".to_string()));
        assert_eq!(result.fields.get(1).unwrap().field_type, "string");

        let field3 = result.fields.get(2).unwrap();
        assert_eq!(field3.field_type, "bytes");
        assert_eq!(field3.value, FieldValue::Bytes(inner));
        assert!(field3.children.is_empty());

        assert_eq!(result.fields.get(3).unwrap().field_type, "fixed32");
        assert_eq!(result.fields.get(4).unwrap().field_type, "fixed64");
    }

    #[test]
    fn start_offset_and_length_produce_absolute_buffer_offsets() {
        let mut buf = vec![0xAA, 0xBB, 0xCC, 0xDD];
        let payload_start = buf.len();
        encode_tag(1, WireType::Varint, &mut buf);
        encode_varint(42, &mut buf);
        encode_tag(2, WireType::Len, &mut buf);
        encode_varint(3, &mut buf);
        buf.extend_from_slice(b"abc");
        let payload_len = buf.len() - payload_start;
        // Trailing non-protobuf footer bytes (CRC etc.)
        buf.extend_from_slice(&[0xFF, 0xFF, 0x00, 0x01]);

        let cfg = ProtobufParseConfig {
            start_offset: payload_start,
            length: Some(payload_len),
            ..Default::default()
        };
        let result = decode_protobuf_buffer(&buf, &cfg, None);
        assert!(result.errors.is_empty(), "errors: {:?}", result.errors);
        assert_eq!(result.total_parsed_bytes, payload_len);
        assert_eq!(result.fields.len(), 2);

        let f0 = result.fields.get(0).unwrap();
        assert_eq!(f0.offset, payload_start);
        assert_eq!(f0.size, 2);
        assert_eq!(f0.value, FieldValue::U64(42));

        let f1 = result.fields.get(1).unwrap();
        assert_eq!(f1.offset, payload_start + 2);
        assert_eq!(f1.size, 5);
        assert_eq!(f1.value, FieldValue::String("abc".to_string()));

        let meta = result.protobuf_meta.as_ref().unwrap();
        assert_eq!(meta.start_offset, payload_start);
        assert_eq!(meta.parsed_end_offset, payload_start + payload_len);
        assert_eq!(meta.range_end_offset, payload_start + payload_len);
    }

    #[test]
    fn type_overrides_decode_sint_float_double_message_packed_and_repeated_consistently() {
        let mut inner = Vec::new();
        encode_tag(2, WireType::Varint, &mut inner);
        encode_varint(5, &mut inner); // sint32: -3

        let mut msg = Vec::new();
        // #1 varint repeated twice -> override to sint32
        encode_tag(1, WireType::Varint, &mut msg);
        encode_varint(1, &mut msg); // -1
        encode_tag(1, WireType::Varint, &mut msg);
        encode_varint(2, &mut msg); // 1
        // #2 i32 -> float
        encode_tag(2, WireType::I32, &mut msg);
        msg.extend_from_slice(&3.25f32.to_le_bytes());
        // #3 i64 -> double
        encode_tag(3, WireType::I64, &mut msg);
        msg.extend_from_slice(&(-7.5f64).to_le_bytes());
        // #4 len -> message (with inner #2 overridden to sint64)
        encode_tag(4, WireType::Len, &mut msg);
        encode_varint(inner.len() as u64, &mut msg);
        msg.extend_from_slice(&inner);
        // #5 len -> packed<sint32> [0, 1, 2, 3] => [0, -1, 1, -2]
        encode_tag(5, WireType::Len, &mut msg);
        encode_varint(4, &mut msg);
        msg.extend_from_slice(&[0, 1, 2, 3]);

        let mut overrides = BTreeMap::new();
        overrides.insert(vec![1], ProtobufDecodeType::Sint32);
        overrides.insert(vec![2], ProtobufDecodeType::Float);
        overrides.insert(vec![3], ProtobufDecodeType::Double);
        overrides.insert(vec![4], ProtobufDecodeType::Message);
        overrides.insert(vec![4, 2], ProtobufDecodeType::Sint64);
        overrides.insert(vec![5], ProtobufDecodeType::Packed(PackedElementType::Sint32));

        let cfg = ProtobufParseConfig {
            start_offset: 0,
            length: None,
            type_overrides: overrides,
            ..Default::default()
        };
        let result = decode_protobuf_buffer(&msg, &cfg, None);
        assert!(result.errors.is_empty(), "errors: {:?}", result.errors);
        assert_eq!(result.fields.len(), 6);

        assert_eq!(result.fields.get(0).unwrap().value, FieldValue::I32(-1));
        assert_eq!(result.fields.get(1).unwrap().value, FieldValue::I32(1));
        assert_eq!(result.fields.get(2).unwrap().value, FieldValue::F32(3.25));
        assert_eq!(result.fields.get(3).unwrap().value, FieldValue::F64(-7.5));

        let msg_field = result.fields.get(4).unwrap();
        assert_eq!(msg_field.field_type, "message");
        assert_eq!(msg_field.children.len(), 1);
        assert_eq!(msg_field.children[0].value, FieldValue::I64(-3));

        let packed_field = result.fields.get(5).unwrap();
        assert_eq!(packed_field.field_type, "packed<sint32>");
        assert_eq!(packed_field.children.len(), 4);
        assert_eq!(packed_field.children[0].value, FieldValue::I32(0));
        assert_eq!(packed_field.children[1].value, FieldValue::I32(-1));
        assert_eq!(packed_field.children[2].value, FieldValue::I32(1));
        assert_eq!(packed_field.children[3].value, FieldValue::I32(-2));

        let meta = result.protobuf_meta.as_ref().unwrap();
        assert!(meta.fields_by_tree_path[&vec![0]].is_overridden);
        assert_eq!(meta.fields_by_tree_path[&vec![4, 0]].field_number_path, vec![4, 2]);
        assert!(meta.fields_by_tree_path[&vec![5, 1]].is_packed_element);
    }

    #[test]
    fn decodes_sgroup_egroup_and_preserves_partial_results_on_trailing_error() {
        let mut msg = Vec::new();
        encode_tag(1, WireType::SGroup, &mut msg);
        encode_tag(2, WireType::Varint, &mut msg);
        encode_varint(99, &mut msg);
        encode_tag(1, WireType::EGroup, &mut msg);
        // Trailing invalid wire type 6 on field #3
        msg.push((3 << 3) | 6);

        let result = decode_protobuf_buffer(&msg, &ProtobufParseConfig::default(), None);
        assert_eq!(result.fields.len(), 1);
        let group = result.fields.get(0).unwrap();
        assert_eq!(group.field_type, "group");
        assert_eq!(group.size, 4);
        assert_eq!(group.children.len(), 1);
        assert_eq!(group.children[0].value, FieldValue::U64(99));

        assert_eq!(result.errors.len(), 1);
        assert_eq!(result.errors[0].offset, 4);
    }

    #[test]
    fn invalid_start_offset_reports_error_safely() {
        let cfg = ProtobufParseConfig {
            start_offset: 10,
            length: None,
            ..Default::default()
        };
        let result = decode_protobuf_buffer(&[0x08, 0x01], &cfg, None);
        assert!(result.fields.is_empty());
        assert_eq!(result.errors.len(), 1);
        assert_eq!(result.errors[0].offset, 10);
    }

    #[test]
    fn cancellation_stops_decoding() {
        let mut msg = Vec::new();
        for i in 1..=200 {
            encode_tag(i, WireType::Varint, &mut msg);
            encode_varint(i as u64, &mut msg);
        }
        let cancel = AtomicBool::new(true);
        let result = decode_protobuf_buffer(&msg, &ProtobufParseConfig::default(), Some(&cancel));
        assert!(result.fields.is_empty());
        assert_eq!(result.errors.len(), 1);
    }

    #[test]
    fn recursion_limit_caps_deeply_nested_messages() {
        let mut payload = vec![0x08, 0x01];
        for _ in 0..70 {
            let mut outer = Vec::new();
            encode_tag(1, WireType::Len, &mut outer);
            encode_varint(payload.len() as u64, &mut outer);
            outer.extend_from_slice(&payload);
            payload = outer;
        }
        let mut overrides = BTreeMap::new();
        let mut path = Vec::new();
        for _ in 0..70 {
            path.push(1);
            overrides.insert(path.clone(), ProtobufDecodeType::Message);
        }
        let cfg = ProtobufParseConfig {
            start_offset: 0,
            length: None,
            type_overrides: overrides,
            ..Default::default()
        };
        let result = decode_protobuf_buffer(&payload, &cfg, None);
        assert!(!result.errors.is_empty());
        assert!(
            result
                .errors
                .iter()
                .any(|e| e.kind == crate::core::structure::types::ParseErrorKind::WireDecode(WireDecodeErrorKind::RecursionLimitExceeded))
        );
    }
}
