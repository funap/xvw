use super::proto_parser::{
    ParsedProtoFile, ProtoAstEnum, ProtoAstExtend, ProtoAstField, ProtoAstFieldType, ProtoAstGroup, ProtoAstMessage, ProtoFieldLabel, ProtoItem, ProtoSyntax,
    parse_proto_file,
};
use super::wire::{PackedElementType, ProtobufDecodeType, WireType};
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Built-in scalar types in Protocol Buffers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProtoScalarType {
    Double,
    Float,
    Int64,
    Uint64,
    Int32,
    Fixed64,
    Fixed32,
    Bool,
    String,
    Bytes,
    Uint32,
    Sfixed32,
    Sfixed64,
    Sint32,
    Sint64,
}

impl ProtoScalarType {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "double" => Some(Self::Double),
            "float" => Some(Self::Float),
            "int64" => Some(Self::Int64),
            "uint64" => Some(Self::Uint64),
            "int32" => Some(Self::Int32),
            "fixed64" => Some(Self::Fixed64),
            "fixed32" => Some(Self::Fixed32),
            "bool" => Some(Self::Bool),
            "string" => Some(Self::String),
            "bytes" => Some(Self::Bytes),
            "uint32" => Some(Self::Uint32),
            "sfixed32" => Some(Self::Sfixed32),
            "sfixed64" => Some(Self::Sfixed64),
            "sint32" => Some(Self::Sint32),
            "sint64" => Some(Self::Sint64),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Double => "double",
            Self::Float => "float",
            Self::Int64 => "int64",
            Self::Uint64 => "uint64",
            Self::Int32 => "int32",
            Self::Fixed64 => "fixed64",
            Self::Fixed32 => "fixed32",
            Self::Bool => "bool",
            Self::String => "string",
            Self::Bytes => "bytes",
            Self::Uint32 => "uint32",
            Self::Sfixed32 => "sfixed32",
            Self::Sfixed64 => "sfixed64",
            Self::Sint32 => "sint32",
            Self::Sint64 => "sint64",
        }
    }

    pub const fn expected_wire_type(self) -> WireType {
        match self {
            Self::Int32 | Self::Int64 | Self::Uint32 | Self::Uint64 | Self::Sint32 | Self::Sint64 | Self::Bool => WireType::Varint,
            Self::Fixed64 | Self::Sfixed64 | Self::Double => WireType::I64,
            Self::Fixed32 | Self::Sfixed32 | Self::Float => WireType::I32,
            Self::String | Self::Bytes => WireType::Len,
        }
    }

    pub const fn to_decode_type(self) -> ProtobufDecodeType {
        match self {
            Self::Double => ProtobufDecodeType::Double,
            Self::Float => ProtobufDecodeType::Float,
            Self::Int64 => ProtobufDecodeType::Int64,
            Self::Uint64 => ProtobufDecodeType::Uint64,
            Self::Int32 => ProtobufDecodeType::Int32,
            Self::Fixed64 => ProtobufDecodeType::Fixed64,
            Self::Fixed32 => ProtobufDecodeType::Fixed32,
            Self::Bool => ProtobufDecodeType::Bool,
            Self::String => ProtobufDecodeType::String,
            Self::Bytes => ProtobufDecodeType::Bytes,
            Self::Uint32 => ProtobufDecodeType::Uint32,
            Self::Sfixed32 => ProtobufDecodeType::Sfixed32,
            Self::Sfixed64 => ProtobufDecodeType::Sfixed64,
            Self::Sint32 => ProtobufDecodeType::Sint32,
            Self::Sint64 => ProtobufDecodeType::Sint64,
        }
    }

    pub const fn to_packed_element_type(self) -> Option<PackedElementType> {
        match self {
            Self::Int32 => Some(PackedElementType::Int32),
            Self::Int64 => Some(PackedElementType::Int64),
            Self::Uint32 => Some(PackedElementType::Uint32),
            Self::Uint64 => Some(PackedElementType::Uint64),
            Self::Sint32 => Some(PackedElementType::Sint32),
            Self::Sint64 => Some(PackedElementType::Sint64),
            Self::Bool => Some(PackedElementType::Bool),
            Self::Fixed32 => Some(PackedElementType::Fixed32),
            Self::Sfixed32 => Some(PackedElementType::Sfixed32),
            Self::Float => Some(PackedElementType::Float),
            Self::Fixed64 => Some(PackedElementType::Fixed64),
            Self::Sfixed64 => Some(PackedElementType::Sfixed64),
            Self::Double => Some(PackedElementType::Double),
            Self::String | Self::Bytes => None,
        }
    }
}

/// Resolved field type inside a [`ProtoSchema`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtoFieldType {
    Scalar(ProtoScalarType),
    Message(String),
    Enum(String),
    Map { key: ProtoScalarType, value: Box<ProtoFieldType> },
    Group(String),
}

impl ProtoFieldType {
    pub fn short_label(&self, schema: &ProtoSchema) -> String {
        match self {
            Self::Scalar(scalar) => scalar.label().to_string(),
            Self::Message(fqdn) | Self::Group(fqdn) => schema
                .messages
                .get(fqdn)
                .map(|m| m.short_name.clone())
                .unwrap_or_else(|| short_type_name(fqdn).to_string()),
            Self::Enum(fqdn) => schema
                .enums
                .get(fqdn)
                .map(|e| e.short_name.clone())
                .unwrap_or_else(|| short_type_name(fqdn).to_string()),
            Self::Map { key, value } => format!("map<{}, {}>", key.label(), value.short_label(schema)),
        }
    }
}

/// Resolved field definition in a Protobuf message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtoFieldDef {
    pub name: String,
    pub number: u32,
    pub field_type: ProtoFieldType,
    pub is_repeated: bool,
    pub packed: Option<bool>,
    pub oneof_name: Option<String>,
}

/// Resolved message definition in a [`ProtoSchema`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtoMessageDef {
    pub full_name: String,
    pub short_name: String,
    pub fields_by_number: BTreeMap<u32, ProtoFieldDef>,
}

/// Resolved enum definition in a [`ProtoSchema`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtoEnumDef {
    pub full_name: String,
    pub short_name: String,
    pub values: Vec<(i32, String)>,
}

impl ProtoEnumDef {
    /// Returns the enum variant name matching `value`, if defined.
    pub fn label_for(&self, value: i32) -> Option<String> {
        self.values.iter().find(|(v, _)| *v == value).map(|(_, name)| name.clone())
    }
}

/// Compiled schema compiled from one or more `.proto` files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtoSchema {
    pub source_name: String,
    pub messages: BTreeMap<String, ProtoMessageDef>,
    pub enums: BTreeMap<String, ProtoEnumDef>,
    pub top_level_messages: Vec<String>,
    pub all_messages: Vec<String>,
}

/// Structured error returned when loading, parsing, or resolving a `.proto` schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtoSchemaError {
    Parse {
        source: String,
        error: super::proto_parser::ProtoParseError,
    },
    ImportNotFound {
        import_path: String,
    },
    ImportReadFailed {
        path: String,
        detail: String,
    },
    UnresolvedType {
        raw: String,
        scope: String,
    },
    ExtendTargetNotMessage {
        raw: String,
    },
    InvalidMapKeyType {
        key: String,
        field: String,
    },
}

impl std::fmt::Display for ProtoSchemaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for ProtoSchemaError {}

impl ProtoSchema {
    /// Parses and resolves a standalone `.proto` source string (falling back to built-in Well-Known Types for imports).
    #[cfg(test)]
    pub fn from_source(source_name: impl Into<String>, source: &str) -> Result<Self, ProtoSchemaError> {
        Self::from_source_with_imports(source_name, source, |_| Ok(None))
    }

    /// Parses and resolves a `.proto` file together with transitive `import` resolution.
    pub fn from_source_with_imports<F>(source_name: impl Into<String>, source: &str, mut resolve_import: F) -> Result<Self, ProtoSchemaError>
    where
        F: FnMut(&str) -> Result<Option<String>, ProtoSchemaError>,
    {
        let source_name = source_name.into();
        let root_ast = parse_proto_file(source).map_err(|error| ProtoSchemaError::Parse {
            source: source_name.clone(),
            error,
        })?;

        let mut files: Vec<(String, ParsedProtoFile, bool)> = Vec::new();
        let mut visited: HashSet<String> = HashSet::new();
        let mut queue: Vec<String> = root_ast.imports.clone();

        files.push((source_name.clone(), root_ast, true));

        // Breadth-first import loading with cycle guard and built-in WKT fallback.
        let mut idx = 0usize;
        while idx < queue.len() {
            let import_path = queue[idx].clone();
            idx += 1;
            if !visited.insert(import_path.clone()) {
                continue;
            }

            let resolved_src = match resolve_import(&import_path)? {
                Some(text) => text,
                None => builtin_wkt_source(&import_path)
                    .map(str::to_string)
                    .ok_or_else(|| ProtoSchemaError::ImportNotFound {
                        import_path: import_path.clone(),
                    })?,
            };
            let parsed = parse_proto_file(&resolved_src).map_err(|error| ProtoSchemaError::Parse {
                source: import_path.clone(),
                error,
            })?;
            for sub_import in &parsed.imports {
                if !visited.contains(sub_import) {
                    queue.push(sub_import.clone());
                }
            }
            files.push((import_path, parsed, false));
        }

        let mut schema = Self {
            source_name,
            messages: BTreeMap::new(),
            enums: BTreeMap::new(),
            top_level_messages: Vec::new(),
            all_messages: Vec::new(),
        };

        // Pass 1: Register all message and enum FQDNs so forward/cyclic/cross-file types resolve cleanly.
        let mut message_fqdn_seen = BTreeSet::new();
        let mut imported_top_level = Vec::new();
        let mut imported_all = Vec::new();

        for (file_name, parsed, is_root) in &files {
            let pkg_prefix = parsed.package.as_deref().unwrap_or("");
            for item in &parsed.items {
                match item {
                    ProtoItem::Message(msg) => {
                        let fqdn = join_fqdn(pkg_prefix, &msg.name);
                        if *is_root {
                            if !schema.top_level_messages.contains(&fqdn) {
                                schema.top_level_messages.push(fqdn.clone());
                            }
                        } else if !imported_top_level.contains(&fqdn) {
                            imported_top_level.push(fqdn.clone());
                        }
                        let bucket = if *is_root { &mut schema.all_messages } else { &mut imported_all };
                        register_message_symbols(msg, pkg_prefix, &mut schema.messages, &mut schema.enums, &mut message_fqdn_seen, bucket)?;
                    }
                    ProtoItem::Enum(en) => {
                        register_enum_symbol(en, pkg_prefix, &mut schema.enums)?;
                    }
                    ProtoItem::Extend(ext) => {
                        register_extend_groups(
                            ext,
                            pkg_prefix,
                            &mut schema.messages,
                            &mut schema.enums,
                            &mut message_fqdn_seen,
                            if *is_root { &mut schema.all_messages } else { &mut imported_all },
                            file_name,
                        )?;
                    }
                }
            }
        }

        for fqdn in imported_top_level {
            if !schema.top_level_messages.contains(&fqdn) {
                schema.top_level_messages.push(fqdn);
            }
        }
        for fqdn in imported_all {
            if !schema.all_messages.contains(&fqdn) {
                schema.all_messages.push(fqdn);
            }
        }

        // Pass 2: Resolve all field types and populate message definitions + extend targets.
        for (_file_name, parsed, _is_root) in &files {
            let pkg_prefix = parsed.package.as_deref().unwrap_or("");
            let syntax = parsed.syntax;
            for item in &parsed.items {
                match item {
                    ProtoItem::Message(msg) => {
                        populate_message_fields(msg, pkg_prefix, syntax, &mut schema)?;
                    }
                    ProtoItem::Enum(_) => {}
                    ProtoItem::Extend(ext) => {
                        populate_extend_fields(ext, pkg_prefix, syntax, &mut schema)?;
                    }
                }
            }
        }

        Ok(schema)
    }

    /// Returns the default root message full name (preferring root file top-level messages).
    pub fn default_root_message(&self) -> Option<&str> {
        self.top_level_messages.first().or_else(|| self.all_messages.first()).map(String::as_str)
    }
}

fn short_type_name(fqdn: &str) -> &str {
    fqdn.rsplit('.').next().unwrap_or(fqdn)
}

fn join_fqdn(scope: &str, name: &str) -> String {
    if scope.is_empty() { name.to_string() } else { format!("{scope}.{name}") }
}

fn register_enum_symbol(en: &ProtoAstEnum, scope: &str, enums: &mut BTreeMap<String, ProtoEnumDef>) -> Result<(), ProtoSchemaError> {
    let fqdn = join_fqdn(scope, &en.name);
    let values = en.values.iter().map(|(name, num)| (*num, name.clone())).collect();
    enums.insert(
        fqdn.clone(),
        ProtoEnumDef {
            full_name: fqdn,
            short_name: en.name.clone(),
            values,
        },
    );
    Ok(())
}

fn register_message_symbols(
    msg: &ProtoAstMessage,
    scope: &str,
    messages: &mut BTreeMap<String, ProtoMessageDef>,
    enums: &mut BTreeMap<String, ProtoEnumDef>,
    seen: &mut BTreeSet<String>,
    all_messages: &mut Vec<String>,
) -> Result<(), ProtoSchemaError> {
    let fqdn = join_fqdn(scope, &msg.name);
    if seen.insert(fqdn.clone()) {
        all_messages.push(fqdn.clone());
    }
    messages.entry(fqdn.clone()).or_insert_with(|| ProtoMessageDef {
        full_name: fqdn.clone(),
        short_name: msg.name.clone(),
        fields_by_number: BTreeMap::new(),
    });

    for nested_enum in &msg.nested_enums {
        register_enum_symbol(nested_enum, &fqdn, enums)?;
    }
    for nested_msg in &msg.nested_messages {
        register_message_symbols(nested_msg, &fqdn, messages, enums, seen, all_messages)?;
    }
    for group in &msg.groups {
        register_message_symbols(&group.message, &fqdn, messages, enums, seen, all_messages)?;
    }
    for ext in &msg.extends {
        register_extend_groups(ext, &fqdn, messages, enums, seen, all_messages, &fqdn)?;
    }
    Ok(())
}

fn register_extend_groups(
    ext: &ProtoAstExtend,
    scope: &str,
    messages: &mut BTreeMap<String, ProtoMessageDef>,
    enums: &mut BTreeMap<String, ProtoEnumDef>,
    seen: &mut BTreeSet<String>,
    all_messages: &mut Vec<String>,
    _context_name: &str,
) -> Result<(), ProtoSchemaError> {
    for group in &ext.groups {
        register_message_symbols(&group.message, scope, messages, enums, seen, all_messages)?;
    }
    Ok(())
}

fn resolve_named_field_type(raw: &str, enclosing_scope: &str, schema: &ProtoSchema) -> Result<ProtoFieldType, ProtoSchemaError> {
    if let Some(scalar) = ProtoScalarType::from_name(raw) {
        return Ok(ProtoFieldType::Scalar(scalar));
    }

    if let Some(abs) = raw.strip_prefix('.') {
        if schema.messages.contains_key(abs) {
            return Ok(ProtoFieldType::Message(abs.to_string()));
        }
        if schema.enums.contains_key(abs) {
            return Ok(ProtoFieldType::Enum(abs.to_string()));
        }
        return Err(ProtoSchemaError::UnresolvedType {
            raw: raw.to_string(),
            scope: enclosing_scope.to_string(),
        });
    }

    // Standard lexical scope resolution: walk from innermost enclosing scope to root package/global.
    let mut scope = enclosing_scope;
    loop {
        let candidate = join_fqdn(scope, raw);
        if schema.messages.contains_key(&candidate) {
            return Ok(ProtoFieldType::Message(candidate));
        }
        if schema.enums.contains_key(&candidate) {
            return Ok(ProtoFieldType::Enum(candidate));
        }
        if scope.is_empty() {
            break;
        }
        scope = match scope.rsplit_once('.') {
            Some((parent, _)) => parent,
            None => "",
        };
    }

    Err(ProtoSchemaError::UnresolvedType {
        raw: raw.to_string(),
        scope: enclosing_scope.to_string(),
    })
}

fn resolve_message_target(raw: &str, enclosing_scope: &str, schema: &ProtoSchema) -> Result<String, ProtoSchemaError> {
    match resolve_named_field_type(raw, enclosing_scope, schema)? {
        ProtoFieldType::Message(fqdn) => Ok(fqdn),
        _ => Err(ProtoSchemaError::ExtendTargetNotMessage { raw: raw.to_string() }),
    }
}

fn convert_ast_field(
    field: &ProtoAstField,
    enclosing_scope: &str,
    oneof_name: Option<String>,
    schema: &ProtoSchema,
) -> Result<ProtoFieldDef, ProtoSchemaError> {
    let (field_type, is_repeated) = match &field.field_type {
        ProtoAstFieldType::Named(raw) => (
            resolve_named_field_type(raw, enclosing_scope, schema)?,
            matches!(field.label, Some(ProtoFieldLabel::Repeated)),
        ),
        ProtoAstFieldType::Map { key, value } => {
            let key_scalar = ProtoScalarType::from_name(key).ok_or_else(|| ProtoSchemaError::InvalidMapKeyType {
                key: key.clone(),
                field: field.name.clone(),
            })?;
            let val_type = resolve_named_field_type(value, enclosing_scope, schema)?;
            (
                ProtoFieldType::Map {
                    key: key_scalar,
                    value: Box::new(val_type),
                },
                true,
            )
        }
    };

    Ok(ProtoFieldDef {
        name: field.name.clone(),
        number: field.number,
        field_type,
        is_repeated,
        packed: field.packed,
        oneof_name,
    })
}

fn convert_ast_group(group: &ProtoAstGroup, group_scope: &str, _syntax: ProtoSyntax) -> ProtoFieldDef {
    let group_fqdn = join_fqdn(group_scope, &group.name);
    ProtoFieldDef {
        name: group.name.to_ascii_lowercase(),
        number: group.number,
        field_type: ProtoFieldType::Group(group_fqdn),
        is_repeated: matches!(group.label, Some(ProtoFieldLabel::Repeated)),
        packed: None,
        oneof_name: None,
    }
}

fn populate_message_fields(msg: &ProtoAstMessage, enclosing_scope: &str, syntax: ProtoSyntax, schema: &mut ProtoSchema) -> Result<(), ProtoSchemaError> {
    let fqdn = join_fqdn(enclosing_scope, &msg.name);

    let mut resolved_fields = Vec::new();
    for field in &msg.fields {
        resolved_fields.push(convert_ast_field(field, &fqdn, None, schema)?);
    }
    for oneof in &msg.oneofs {
        for field in &oneof.fields {
            resolved_fields.push(convert_ast_field(field, &fqdn, Some(oneof.name.clone()), schema)?);
        }
    }
    for group in &msg.groups {
        resolved_fields.push(convert_ast_group(group, &fqdn, syntax));
    }

    if let Some(target_msg) = schema.messages.get_mut(&fqdn) {
        for field_def in resolved_fields {
            target_msg.fields_by_number.insert(field_def.number, field_def);
        }
    }

    for nested_msg in &msg.nested_messages {
        populate_message_fields(nested_msg, &fqdn, syntax, schema)?;
    }
    for group in &msg.groups {
        populate_message_fields(&group.message, &fqdn, syntax, schema)?;
    }
    for ext in &msg.extends {
        populate_extend_fields(ext, &fqdn, syntax, schema)?;
    }

    Ok(())
}

fn populate_extend_fields(ext: &ProtoAstExtend, enclosing_scope: &str, syntax: ProtoSyntax, schema: &mut ProtoSchema) -> Result<(), ProtoSchemaError> {
    let target_fqdn = resolve_message_target(&ext.target, enclosing_scope, schema)?;
    let mut resolved_fields = Vec::new();
    for field in &ext.fields {
        resolved_fields.push(convert_ast_field(field, enclosing_scope, None, schema)?);
    }
    for group in &ext.groups {
        resolved_fields.push(convert_ast_group(group, enclosing_scope, syntax));
    }
    if let Some(target_msg) = schema.messages.get_mut(&target_fqdn) {
        for field_def in resolved_fields {
            target_msg.fields_by_number.insert(field_def.number, field_def);
        }
    }
    for group in &ext.groups {
        populate_message_fields(&group.message, enclosing_scope, syntax, schema)?;
    }
    Ok(())
}

/// Built-in definitions for common Google Well-Known Types when not found on disk.
pub fn builtin_wkt_source(import_path: &str) -> Option<&'static str> {
    match import_path {
        "google/protobuf/timestamp.proto" => Some(
            r#"syntax = "proto3";
package google.protobuf;
message Timestamp {
  int64 seconds = 1;
  int32 nanos = 2;
}
"#,
        ),
        "google/protobuf/duration.proto" => Some(
            r#"syntax = "proto3";
package google.protobuf;
message Duration {
  int64 seconds = 1;
  int32 nanos = 2;
}
"#,
        ),
        "google/protobuf/any.proto" => Some(
            r#"syntax = "proto3";
package google.protobuf;
message Any {
  string type_url = 1;
  bytes value = 2;
}
"#,
        ),
        "google/protobuf/empty.proto" => Some(
            r#"syntax = "proto3";
package google.protobuf;
message Empty {}
"#,
        ),
        "google/protobuf/wrappers.proto" => Some(
            r#"syntax = "proto3";
package google.protobuf;
message DoubleValue { double value = 1; }
message FloatValue { float value = 1; }
message Int64Value { int64 value = 1; }
message UInt64Value { uint64 value = 1; }
message Int32Value { int32 value = 1; }
message UInt32Value { uint32 value = 1; }
message BoolValue { bool value = 1; }
message StringValue { string value = 1; }
message BytesValue { bytes value = 1; }
"#,
        ),
        "google/protobuf/struct.proto" => Some(
            r#"syntax = "proto3";
package google.protobuf;
enum NullValue {
  NULL_VALUE = 0;
}
message Struct {
  map<string, Value> fields = 1;
}
message Value {
  oneof kind {
    NullValue null_value = 1;
    double number_value = 2;
    string string_value = 3;
    bool bool_value = 4;
    Struct struct_value = 5;
    ListValue list_value = 6;
  }
}
message ListValue {
  repeated Value values = 1;
}
"#,
        ),
        _ => None,
    }
}
