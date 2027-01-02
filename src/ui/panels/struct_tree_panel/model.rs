use crate::core::radix::{DisplayRadix, HexCase};
use crate::core::structure::protobuf::schema::ProtoSchema;
use crate::core::structure::protobuf::wire::ProtobufDecodeType;
use crate::core::structure::{FieldValue, ParseResult, ParsedField};
use gpui_kit::{EntityId, Pixels, px};
use rust_i18n::t;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(super) const DEFAULT_PROTO_OFFSET_INPUT: &str = "";

pub(super) const TREE_INDICATOR_WIDTH: f32 = 12.0;
pub(super) const TREE_INDENT_WIDTH: f32 = 14.0;
pub(super) const COLUMN_GAP: f32 = 4.0;
pub(super) const FIELD_COLUMN_WIDTH: f32 = 150.0;
pub(super) const ADDRESS_COLUMN_WIDTH: f32 = 78.0;
pub(super) const TYPE_COLUMN_WIDTH: f32 = 108.0;
pub(super) const SIZE_COLUMN_WIDTH: f32 = 58.0;
pub(super) const VALUE_COLUMN_WIDTH: f32 = 180.0;
pub(super) const AUTOFIT_HORIZONTAL_PADDING: f32 = 16.0;
pub(super) const AUTOFIT_MIN_WIDTH: f32 = 52.0;
pub(super) const AUTOFIT_MAX_WIDTH: f32 = 360.0;
pub(super) const AUTOFIT_CHAR_WIDTH: f32 = 7.2;
pub(super) const AUTOFIT_WIDE_CHAR_WIDTH: f32 = 13.0;
pub(super) const AUTOFIT_MAX_TEXT_CHARS: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StructColumn {
    Field,
    Address,
    Type,
    Size,
    Value,
}

impl StructColumn {
    pub fn key(&self) -> &'static str {
        match self {
            Self::Field => "field",
            Self::Address => "address",
            Self::Type => "type",
            Self::Size => "size",
            Self::Value => "value",
        }
    }

    pub fn name(&self) -> String {
        match self {
            Self::Field => t!("panel.common.col_field").into_owned(),
            Self::Address => t!("panel.common.col_address").into_owned(),
            Self::Type => t!("panel.common.col_type").into_owned(),
            Self::Size => t!("panel.common.col_size").into_owned(),
            Self::Value => t!("panel.common.col_value").into_owned(),
        }
    }

    pub fn default_width(&self) -> Pixels {
        match self {
            Self::Field => px(FIELD_COLUMN_WIDTH),
            Self::Address => px(ADDRESS_COLUMN_WIDTH),
            Self::Type => px(TYPE_COLUMN_WIDTH),
            Self::Size => px(SIZE_COLUMN_WIDTH),
            Self::Value => px(VALUE_COLUMN_WIDTH),
        }
    }

    pub fn min_width(&self) -> Pixels {
        match self {
            Self::Field => px(60.0),
            Self::Address => px(50.0),
            Self::Type => px(50.0),
            Self::Size => px(40.0),
            Self::Value => px(60.0),
        }
    }
}

pub(super) fn path_from_string_file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| t!("common.untitled").into_owned())
}

pub(super) fn default_yaml_file_name(definition_id: &str) -> String {
    let mut name: String = definition_id
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
                character
            } else {
                '_'
            }
        })
        .collect();
    if name.is_empty() || name == "." || name == ".." {
        name = "structure".to_string();
    }
    if !name.ends_with(".yaml") && !name.ends_with(".yml") {
        name.push_str(".yaml");
    }
    name
}

pub(super) fn estimated_text_width(text: &str) -> f32 {
    text.chars()
        .take(AUTOFIT_MAX_TEXT_CHARS)
        .map(|character| if character.is_ascii() { AUTOFIT_CHAR_WIDTH } else { AUTOFIT_WIDE_CHAR_WIDTH })
        .sum()
}

pub(super) fn format_child_count(count: usize) -> String {
    if count == 1 {
        t!("panel.struct_tree.child_one", count = count).into_owned()
    } else {
        t!("panel.struct_tree.child_other", count = count).into_owned()
    }
}

pub(super) fn value_text(parsed_field: &ParsedField, radix: DisplayRadix, hex_case: HexCase) -> String {
    if parsed_field.is_struct() {
        format_child_count(parsed_field.children.len())
    } else if let Some(label) = &parsed_field.enum_label {
        format!("{} ({})", parsed_field.value.format_with_radix_and_case(radix, hex_case), label)
    } else {
        parsed_field.value.format_with_radix_and_case(radix, hex_case)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum StructValueStyle {
    StructSummary(usize),
    Enum { value: String, label: String },
    Number(String),
    String(String),
    Bytes(String),
}

pub(crate) fn categorize_field_value(parsed_field: &ParsedField, radix: DisplayRadix, hex_case: HexCase) -> StructValueStyle {
    if parsed_field.is_struct() {
        StructValueStyle::StructSummary(parsed_field.children.len())
    } else if let Some(label) = &parsed_field.enum_label {
        StructValueStyle::Enum {
            value: parsed_field.value.format_with_radix_and_case(radix, hex_case),
            label: label.clone(),
        }
    } else {
        let val_str = parsed_field.value.format_with_radix_and_case(radix, hex_case);
        match &parsed_field.value {
            FieldValue::String(_) => StructValueStyle::String(val_str),
            FieldValue::Bytes(_) => StructValueStyle::Bytes(val_str),
            _ => StructValueStyle::Number(val_str),
        }
    }
}

pub(super) fn resolve_field_at_path<'a>(parse_result: &'a Option<std::sync::Arc<ParseResult>>, path: &[usize]) -> Option<&'a ParsedField> {
    let res = parse_result.as_ref()?;
    let (&first, rest) = path.split_first()?;
    let mut target_field = res.fields.get(first)?;
    for &idx in rest {
        target_field = target_field.children.get(idx)?;
    }
    Some(target_field)
}

#[derive(Clone)]
pub struct FlattenedField {
    pub path: Vec<usize>,
    pub offset: usize,
    pub size: usize,
    pub depth: usize,
    pub has_children: bool,
    pub is_collapsed: bool,
}

#[derive(Clone, Default)]
pub(super) enum StructureExportStatus {
    #[default]
    Idle,
    Copying,
    Exporting,
    Success(String),
    Error(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructTreePanelEvent {
    NavigateTo { offset: usize, size: usize },
    FocusEditor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StructureMode {
    #[default]
    Kaitai,
    Protobuf,
}

impl StructureMode {
    pub const ALL: [Self; 2] = [Self::Kaitai, Self::Protobuf];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Kaitai => "Kaitai",
            Self::Protobuf => "Protobuf",
        }
    }

    pub fn description(self) -> String {
        match self {
            Self::Kaitai => t!("panel.struct_tree.mode_kaitai_desc").into_owned(),
            Self::Protobuf => t!("panel.struct_tree.mode_protobuf_desc").into_owned(),
        }
    }
}

pub(super) fn encode_field_number_path(path: &[u32]) -> String {
    let mut out = String::new();
    for (i, num) in path.iter().enumerate() {
        if i > 0 {
            out.push('.');
        }
        out.push_str(&num.to_string());
    }
    out
}

pub(super) fn decode_field_number_path(raw: &str) -> Option<Vec<u32>> {
    if raw.trim().is_empty() {
        return None;
    }
    let mut path = Vec::new();
    for part in raw.split('.') {
        let num = part.parse::<u32>().ok()?;
        path.push(num);
    }
    Some(path)
}

pub(super) fn parse_protobuf_radix_usize(input: &str) -> Result<usize, String> {
    let clean: String = input.chars().filter(|c| *c != '_' && !c.is_whitespace()).collect();
    if clean.is_empty() {
        return Err(t!("panel.struct_tree.proto_err_empty").into_owned());
    }
    if clean.starts_with('-') {
        return Err(t!("panel.struct_tree.proto_err_negative").into_owned());
    }
    let clean = clean.strip_prefix('+').unwrap_or(&clean);
    let lower = clean.to_ascii_lowercase();

    if let Some(rest) = lower.strip_prefix("0x") {
        if rest.is_empty() {
            return Err(t!("panel.struct_tree.proto_err_missing_0x").into_owned());
        }
        return usize::from_str_radix(rest, 16).map_err(|_| t!("panel.struct_tree.proto_err_invalid_hex", value = clean).into_owned());
    }
    if let Some(rest) = lower.strip_prefix('$') {
        if rest.is_empty() {
            return Err(t!("panel.struct_tree.proto_err_missing_dollar").into_owned());
        }
        return usize::from_str_radix(rest, 16).map_err(|_| t!("panel.struct_tree.proto_err_invalid_hex", value = clean).into_owned());
    }
    if let Some(rest) = lower.strip_prefix("0b") {
        if rest.is_empty() {
            return Err(t!("panel.struct_tree.proto_err_missing_0b").into_owned());
        }
        return usize::from_str_radix(rest, 2).map_err(|_| t!("panel.struct_tree.proto_err_invalid_binary", value = clean).into_owned());
    }
    if let Some(rest) = lower.strip_prefix("0o") {
        if rest.is_empty() {
            return Err(t!("panel.struct_tree.proto_err_missing_0o").into_owned());
        }
        return usize::from_str_radix(rest, 8).map_err(|_| t!("panel.struct_tree.proto_err_invalid_octal", value = clean).into_owned());
    }
    if let Some(rest) = lower.strip_prefix("0d").or_else(|| lower.strip_prefix('#')) {
        if rest.is_empty() {
            return Err(t!("panel.struct_tree.proto_err_missing_decimal").into_owned());
        }
        return rest
            .parse::<usize>()
            .map_err(|_| t!("panel.struct_tree.proto_err_invalid_decimal", value = clean).into_owned());
    }

    clean
        .parse::<usize>()
        .map_err(|_| t!("panel.struct_tree.proto_err_invalid_number", value = clean).into_owned())
}

pub(super) fn parse_protobuf_range_inputs(
    offset_str: &str,
    length_str: &str,
    doc_len: usize,
    address_to_offset: impl Fn(usize) -> Option<usize>,
) -> Result<(usize, Option<usize>), String> {
    let start_offset = if offset_str.trim().is_empty() {
        0
    } else {
        let addr = parse_protobuf_radix_usize(offset_str).map_err(|e| t!("panel.struct_tree.proto_err_start_offset", detail = e).into_owned())?;
        address_to_offset(addr).ok_or_else(|| t!("panel.struct_tree.proto_err_unmapped", addr = format!("{addr:X}")).into_owned())?
    };

    if doc_len > 0 && start_offset >= doc_len {
        return Err(t!(
            "panel.struct_tree.proto_err_past_eof",
            offset = format!("{start_offset:X}"),
            len = format!("{doc_len:X}")
        )
        .into_owned());
    }
    if doc_len == 0 && start_offset > 0 {
        return Err(t!("panel.struct_tree.proto_err_empty_file", offset = format!("{start_offset:X}")).into_owned());
    }

    let length = if length_str.trim().is_empty() {
        None
    } else {
        let len = parse_protobuf_radix_usize(length_str).map_err(|e| t!("panel.struct_tree.proto_err_length", detail = e).into_owned())?;
        Some(len)
    };

    Ok((start_offset, length))
}

fn sanitize_file_name_component(raw: &str) -> String {
    let mut name: String = raw
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
                character
            } else {
                '_'
            }
        })
        .collect();
    if name.is_empty() || name == "." || name == ".." {
        name = "structure".to_string();
    }
    name
}

pub(super) fn default_yaml_export_file_name(target_file_name: Option<&str>, definition_id: &str) -> String {
    let sanitized_id = sanitize_file_name_component(definition_id);
    if let Some(name) = target_file_name
        && !name.is_empty()
        && name != "Untitled"
        && name != "untitled"
    {
        format!("{name}.{sanitized_id}.yaml")
    } else {
        default_yaml_file_name(&sanitized_id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ParseSyncKey {
    pub parse_result_key: Option<(String, usize, usize, usize, usize, bool, usize)>,
    pub structure_generation: usize,
    pub is_parsing: bool,
    pub is_finalizing: bool,
    pub progress_offset: usize,
    pub selection_len: Option<usize>,
}

impl ParseSyncKey {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn from_state(
        parse_result_key: Option<(String, usize, usize, usize, usize, bool, usize)>,
        structure_generation: usize,
        is_parsing: bool,
        is_finalizing: bool,
        progress_offset: usize,
        selection_len: Option<usize>,
    ) -> Self {
        Self {
            parse_result_key,
            structure_generation,
            is_parsing,
            is_finalizing,
            progress_offset,
            selection_len,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ParseNoticeKey {
    editor_id: Option<EntityId>,
    mode: StructureMode,
    generation: usize,
    error_count: usize,
}

pub(super) fn build_parse_notice_key(
    editor_id: Option<EntityId>,
    mode: StructureMode,
    generation: usize,
    _formatted_details: &str,
    error_count: usize,
) -> ParseNoticeKey {
    ParseNoticeKey {
        editor_id,
        mode,
        generation,
        error_count,
    }
}

#[derive(Default)]
pub(super) struct ProtoDraftFields {
    pub schema: Option<Arc<ProtoSchema>>,
    pub schema_path: Option<PathBuf>,
    pub root_message: Option<String>,
    pub type_overrides: BTreeMap<Vec<u32>, ProtobufDecodeType>,
    pub input_error: Option<String>,
    pub pending_auto_expand_field_path: Option<Vec<u32>>,
    pub pending_offset_text: Option<String>,
    pub pending_length_text: Option<String>,
}

pub(super) fn handle_editor_without_proto_config(had_editor_proto_config: &mut bool, fields: &mut ProtoDraftFields) {
    *had_editor_proto_config = false;
    fields.schema = None;
    fields.schema_path = None;
    fields.root_message = None;
    fields.type_overrides.clear();
    fields.input_error = None;
    fields.pending_auto_expand_field_path = None;
    fields.pending_offset_text = Some(String::new());
    fields.pending_length_text = Some(String::new());
}
