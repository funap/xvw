use crate::core::radix::{DisplayRadix, HexCase};
use crate::core::structure::{FieldValue, ParseResult, ParsedField};
use gpui_kit::{Pixels, px};
use std::path::Path;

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

    pub fn name(&self) -> &'static str {
        match self {
            Self::Field => "Field",
            Self::Address => "Address",
            Self::Type => "Type",
            Self::Size => "Size",
            Self::Value => "Value",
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
        .unwrap_or_else(|| "Untitled".to_string())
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

pub(super) fn value_text(parsed_field: &ParsedField, radix: DisplayRadix, hex_case: HexCase) -> String {
    if parsed_field.is_struct() {
        format!(
            "{} child{}",
            parsed_field.children.len(),
            if parsed_field.children.len() == 1 { "" } else { "ren" }
        )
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

    pub const fn description(self) -> &'static str {
        match self {
            Self::Kaitai => "Analyze binary structures using a Kaitai Struct (.ksy) definition",
            Self::Protobuf => "Decode Protocol Buffers wire data with optional .proto schema",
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
        return Err("Value is empty".to_string());
    }
    if clean.starts_with('-') {
        return Err("Value cannot be negative".to_string());
    }
    let clean = clean.strip_prefix('+').unwrap_or(&clean);
    let lower = clean.to_ascii_lowercase();

    if let Some(rest) = lower.strip_prefix("0x") {
        if rest.is_empty() {
            return Err("Missing digits after 0x".to_string());
        }
        return usize::from_str_radix(rest, 16).map_err(|_| format!("Invalid hex value '{clean}'"));
    }
    if let Some(rest) = lower.strip_prefix('$') {
        if rest.is_empty() {
            return Err("Missing digits after $".to_string());
        }
        return usize::from_str_radix(rest, 16).map_err(|_| format!("Invalid hex value '{clean}'"));
    }
    if let Some(rest) = lower.strip_prefix("0b") {
        if rest.is_empty() {
            return Err("Missing digits after 0b".to_string());
        }
        return usize::from_str_radix(rest, 2).map_err(|_| format!("Invalid binary value '{clean}'"));
    }
    if let Some(rest) = lower.strip_prefix("0o") {
        if rest.is_empty() {
            return Err("Missing digits after 0o".to_string());
        }
        return usize::from_str_radix(rest, 8).map_err(|_| format!("Invalid octal value '{clean}'"));
    }
    if let Some(rest) = lower.strip_prefix("0d").or_else(|| lower.strip_prefix('#')) {
        if rest.is_empty() {
            return Err("Missing digits after decimal prefix".to_string());
        }
        return rest.parse::<usize>().map_err(|_| format!("Invalid decimal value '{clean}'"));
    }

    clean.parse::<usize>().map_err(|_| format!("Invalid number '{clean}'"))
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
        let addr = parse_protobuf_radix_usize(offset_str).map_err(|e| format!("Start offset: {e}"))?;
        address_to_offset(addr).ok_or_else(|| format!("Address 0x{addr:X} is unmapped or out of bounds"))?
    };

    if doc_len > 0 && start_offset >= doc_len {
        return Err(format!("Start offset 0x{start_offset:X} is past end of file (0x{doc_len:X})"));
    }
    if doc_len == 0 && start_offset > 0 {
        return Err(format!("Start offset 0x{start_offset:X} exceeds empty file"));
    }

    let length = if length_str.trim().is_empty() {
        None
    } else {
        let len = parse_protobuf_radix_usize(length_str).map_err(|e| format!("Length: {e}"))?;
        Some(len)
    };

    Ok((start_offset, length))
}
