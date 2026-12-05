use std::fmt;

/// Maximum legal Protocol Buffers field number (`2^29 - 1`).
pub const MAX_FIELD_NUMBER: u32 = 536_870_911;

/// Wire types defined by the Protocol Buffers binary encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum WireType {
    Varint = 0,
    I64 = 1,
    Len = 2,
    SGroup = 3,
    EGroup = 4,
    I32 = 5,
}

impl WireType {
    #[inline]
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Varint),
            1 => Some(Self::I64),
            2 => Some(Self::Len),
            3 => Some(Self::SGroup),
            4 => Some(Self::EGroup),
            5 => Some(Self::I32),
            _ => None,
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Varint => "varint",
            Self::I64 => "fixed64",
            Self::Len => "len",
            Self::SGroup => "sgroup",
            Self::EGroup => "egroup",
            Self::I32 => "fixed32",
        }
    }
}

/// Element types supported inside a length-delimited (`LEN`) packed repeated field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PackedElementType {
    Int32,
    Int64,
    Uint32,
    Uint64,
    Sint32,
    Sint64,
    Bool,
    Fixed32,
    Sfixed32,
    Float,
    Fixed64,
    Sfixed64,
    Double,
}

impl PackedElementType {
    pub const ALL: [Self; 13] = [
        Self::Int32,
        Self::Int64,
        Self::Uint32,
        Self::Uint64,
        Self::Sint32,
        Self::Sint64,
        Self::Bool,
        Self::Fixed32,
        Self::Sfixed32,
        Self::Float,
        Self::Fixed64,
        Self::Sfixed64,
        Self::Double,
    ];

    #[inline]
    pub const fn wire_type(self) -> WireType {
        match self {
            Self::Int32 | Self::Int64 | Self::Uint32 | Self::Uint64 | Self::Sint32 | Self::Sint64 | Self::Bool => WireType::Varint,
            Self::Fixed32 | Self::Sfixed32 | Self::Float => WireType::I32,
            Self::Fixed64 | Self::Sfixed64 | Self::Double => WireType::I64,
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Int32 => "int32",
            Self::Int64 => "int64",
            Self::Uint32 => "uint32",
            Self::Uint64 => "uint64",
            Self::Sint32 => "sint32",
            Self::Sint64 => "sint64",
            Self::Bool => "bool",
            Self::Fixed32 => "fixed32",
            Self::Sfixed32 => "sfixed32",
            Self::Float => "float",
            Self::Fixed64 => "fixed64",
            Self::Sfixed64 => "sfixed64",
            Self::Double => "double",
        }
    }

    #[inline]
    pub const fn packed_label(self) -> &'static str {
        match self {
            Self::Int32 => "packed<int32>",
            Self::Int64 => "packed<int64>",
            Self::Uint32 => "packed<uint32>",
            Self::Uint64 => "packed<uint64>",
            Self::Sint32 => "packed<sint32>",
            Self::Sint64 => "packed<sint64>",
            Self::Bool => "packed<bool>",
            Self::Fixed32 => "packed<fixed32>",
            Self::Sfixed32 => "packed<sfixed32>",
            Self::Float => "packed<float>",
            Self::Fixed64 => "packed<fixed64>",
            Self::Sfixed64 => "packed<sfixed64>",
            Self::Double => "packed<double>",
        }
    }

    #[inline]
    pub const fn action_key(self) -> &'static str {
        match self {
            Self::Int32 => "packed:int32",
            Self::Int64 => "packed:int64",
            Self::Uint32 => "packed:uint32",
            Self::Uint64 => "packed:uint64",
            Self::Sint32 => "packed:sint32",
            Self::Sint64 => "packed:sint64",
            Self::Bool => "packed:bool",
            Self::Fixed32 => "packed:fixed32",
            Self::Sfixed32 => "packed:sfixed32",
            Self::Float => "packed:float",
            Self::Fixed64 => "packed:fixed64",
            Self::Sfixed64 => "packed:sfixed64",
            Self::Double => "packed:double",
        }
    }

    #[inline]
    pub fn from_action_key(key: &str) -> Option<Self> {
        match key {
            "packed:int32" => Some(Self::Int32),
            "packed:int64" => Some(Self::Int64),
            "packed:uint32" => Some(Self::Uint32),
            "packed:uint64" => Some(Self::Uint64),
            "packed:sint32" => Some(Self::Sint32),
            "packed:sint64" => Some(Self::Sint64),
            "packed:bool" => Some(Self::Bool),
            "packed:fixed32" => Some(Self::Fixed32),
            "packed:sfixed32" => Some(Self::Sfixed32),
            "packed:float" => Some(Self::Float),
            "packed:fixed64" => Some(Self::Fixed64),
            "packed:sfixed64" => Some(Self::Sfixed64),
            "packed:double" => Some(Self::Double),
            _ => None,
        }
    }

    #[inline]
    pub const fn to_decode_type(self) -> ProtobufDecodeType {
        match self {
            Self::Int32 => ProtobufDecodeType::Int32,
            Self::Int64 => ProtobufDecodeType::Int64,
            Self::Uint32 => ProtobufDecodeType::Uint32,
            Self::Uint64 => ProtobufDecodeType::Uint64,
            Self::Sint32 => ProtobufDecodeType::Sint32,
            Self::Sint64 => ProtobufDecodeType::Sint64,
            Self::Bool => ProtobufDecodeType::Bool,
            Self::Fixed32 => ProtobufDecodeType::Fixed32,
            Self::Sfixed32 => ProtobufDecodeType::Sfixed32,
            Self::Float => ProtobufDecodeType::Float,
            Self::Fixed64 => ProtobufDecodeType::Fixed64,
            Self::Sfixed64 => ProtobufDecodeType::Sfixed64,
            Self::Double => ProtobufDecodeType::Double,
        }
    }
}

/// Interpretation types assignable to a Protocol Buffers field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProtobufDecodeType {
    Int32,
    Int64,
    Uint32,
    Uint64,
    Sint32,
    Sint64,
    Bool,
    Fixed64,
    Sfixed64,
    Double,
    Fixed32,
    Sfixed32,
    Float,
    Bytes,
    String,
    Message,
    Packed(PackedElementType),
    Group,
}

impl ProtobufDecodeType {
    pub const VARINT_OPTIONS: [Self; 7] = [Self::Int32, Self::Int64, Self::Uint32, Self::Uint64, Self::Sint32, Self::Sint64, Self::Bool];

    pub const I64_OPTIONS: [Self; 3] = [Self::Fixed64, Self::Sfixed64, Self::Double];

    pub const I32_OPTIONS: [Self; 3] = [Self::Fixed32, Self::Sfixed32, Self::Float];

    pub const LEN_OPTIONS: [Self; 3] = [Self::Bytes, Self::String, Self::Message];

    pub const SGROUP_OPTIONS: [Self; 1] = [Self::Group];

    #[inline]
    pub const fn compatible_with(self, wire_type: WireType) -> bool {
        match wire_type {
            WireType::Varint => matches!(
                self,
                Self::Int32 | Self::Int64 | Self::Uint32 | Self::Uint64 | Self::Sint32 | Self::Sint64 | Self::Bool
            ),
            WireType::I64 => matches!(self, Self::Fixed64 | Self::Sfixed64 | Self::Double),
            WireType::Len => matches!(self, Self::Bytes | Self::String | Self::Message | Self::Packed(_)),
            WireType::SGroup => matches!(self, Self::Group),
            WireType::EGroup => false,
            WireType::I32 => matches!(self, Self::Fixed32 | Self::Sfixed32 | Self::Float),
        }
    }

    /// Chooses the default decode type for a wire field when no schema or override applies.
    ///
    /// For `LEN` fields, this strictly distinguishes valid printable UTF-8 strings from raw bytes
    /// and never speculatively guesses nested `Message` structures.
    #[inline]
    pub fn default_for_wire(wire_type: WireType, payload: Option<&[u8]>) -> Self {
        match wire_type {
            WireType::Varint => Self::Uint64,
            WireType::I64 => Self::Fixed64,
            WireType::I32 => Self::Fixed32,
            WireType::SGroup => Self::Group,
            WireType::EGroup => Self::Bytes,
            WireType::Len => {
                if payload.is_some_and(is_likely_utf8_string) {
                    Self::String
                } else {
                    Self::Bytes
                }
            }
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Int32 => "int32",
            Self::Int64 => "int64",
            Self::Uint32 => "uint32",
            Self::Uint64 => "uint64",
            Self::Sint32 => "sint32",
            Self::Sint64 => "sint64",
            Self::Bool => "bool",
            Self::Fixed64 => "fixed64",
            Self::Sfixed64 => "sfixed64",
            Self::Double => "double",
            Self::Fixed32 => "fixed32",
            Self::Sfixed32 => "sfixed32",
            Self::Float => "float",
            Self::Bytes => "bytes",
            Self::String => "string",
            Self::Message => "message",
            Self::Packed(elem) => elem.packed_label(),
            Self::Group => "group",
        }
    }

    #[inline]
    pub const fn action_key(self) -> &'static str {
        match self {
            Self::Int32 => "int32",
            Self::Int64 => "int64",
            Self::Uint32 => "uint32",
            Self::Uint64 => "uint64",
            Self::Sint32 => "sint32",
            Self::Sint64 => "sint64",
            Self::Bool => "bool",
            Self::Fixed64 => "fixed64",
            Self::Sfixed64 => "sfixed64",
            Self::Double => "double",
            Self::Fixed32 => "fixed32",
            Self::Sfixed32 => "sfixed32",
            Self::Float => "float",
            Self::Bytes => "bytes",
            Self::String => "string",
            Self::Message => "message",
            Self::Packed(elem) => elem.action_key(),
            Self::Group => "group",
        }
    }

    #[inline]
    pub fn from_action_key(key: &str) -> Option<Self> {
        match key {
            "int32" => Some(Self::Int32),
            "int64" => Some(Self::Int64),
            "uint32" => Some(Self::Uint32),
            "uint64" => Some(Self::Uint64),
            "sint32" => Some(Self::Sint32),
            "sint64" => Some(Self::Sint64),
            "bool" => Some(Self::Bool),
            "fixed64" => Some(Self::Fixed64),
            "sfixed64" => Some(Self::Sfixed64),
            "double" => Some(Self::Double),
            "fixed32" => Some(Self::Fixed32),
            "sfixed32" => Some(Self::Sfixed32),
            "float" => Some(Self::Float),
            "bytes" => Some(Self::Bytes),
            "string" => Some(Self::String),
            "message" => Some(Self::Message),
            "group" => Some(Self::Group),
            other => PackedElementType::from_action_key(other).map(Self::Packed),
        }
    }

    /// Returns the non-packed decode choices compatible with `wire_type`.
    #[inline]
    pub const fn options_for_wire(wire_type: WireType) -> &'static [Self] {
        match wire_type {
            WireType::Varint => &Self::VARINT_OPTIONS,
            WireType::I64 => &Self::I64_OPTIONS,
            WireType::I32 => &Self::I32_OPTIONS,
            WireType::Len => &Self::LEN_OPTIONS,
            WireType::SGroup => &Self::SGROUP_OPTIONS,
            WireType::EGroup => &[],
        }
    }
}

/// Specific failure mode reported during wire-format decoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireDecodeErrorKind {
    TruncatedVarint,
    VarintOverflow,
    InvalidFieldNumber(u64),
    InvalidWireType(u8),
    UnexpectedEndGroup(u32),
    UnclosedGroup(u32),
    TruncatedFixed32,
    TruncatedFixed64,
    TruncatedLengthPayload { declared: usize, available: usize },
    LengthExceedsLimit(u64),
    RecursionLimitExceeded,
    FieldLimitExceeded,
    InvalidStartOffset { start_offset: usize, data_len: usize },
    Cancelled,
}

/// Wire decoding error paired with the byte offset where it occurred.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireDecodeError {
    pub offset: usize,
    pub kind: WireDecodeErrorKind,
}

impl WireDecodeError {
    #[inline]
    pub const fn new(offset: usize, kind: WireDecodeErrorKind) -> Self {
        Self { offset, kind }
    }
}

impl fmt::Display for WireDecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            WireDecodeErrorKind::TruncatedVarint => write!(f, "Truncated varint"),
            WireDecodeErrorKind::VarintOverflow => write!(f, "Varint exceeds 10 bytes"),
            WireDecodeErrorKind::InvalidFieldNumber(num) => write!(f, "Invalid field number: {num}"),
            WireDecodeErrorKind::InvalidWireType(wt) => write!(f, "Invalid wire type: {wt}"),
            WireDecodeErrorKind::UnexpectedEndGroup(num) => write!(f, "Unexpected end-group tag for field #{num}"),
            WireDecodeErrorKind::UnclosedGroup(num) => write!(f, "Unclosed group for field #{num}"),
            WireDecodeErrorKind::TruncatedFixed32 => write!(f, "Truncated 32-bit fixed value (expected 4 bytes)"),
            WireDecodeErrorKind::TruncatedFixed64 => write!(f, "Truncated 64-bit fixed value (expected 8 bytes)"),
            WireDecodeErrorKind::TruncatedLengthPayload { declared, available } => {
                write!(f, "Truncated length-delimited payload (declared {declared} B, available {available} B)")
            }
            WireDecodeErrorKind::LengthExceedsLimit(len) => write!(f, "Length-delimited size {len} exceeds platform address space"),
            WireDecodeErrorKind::RecursionLimitExceeded => write!(f, "Maximum message nesting depth exceeded"),
            WireDecodeErrorKind::FieldLimitExceeded => write!(f, "Maximum decoded field limit exceeded"),
            WireDecodeErrorKind::InvalidStartOffset { start_offset, data_len } => {
                write!(f, "Start offset 0x{start_offset:X} exceeds buffer size (0x{data_len:X})")
            }
            WireDecodeErrorKind::Cancelled => write!(f, "Parsing cancelled"),
        }
    }
}

impl std::error::Error for WireDecodeError {}

/// Reads an LEB128 varint up to 10 bytes starting at `pos`.
#[inline]
pub fn read_varint(data: &[u8], pos: usize) -> Result<(u64, usize), WireDecodeError> {
    let mut result: u64 = 0;
    let mut shift: u32 = 0;
    let mut cur = pos;

    for i in 0..10 {
        let Some(&byte) = data.get(cur) else {
            return Err(WireDecodeError::new(cur, WireDecodeErrorKind::TruncatedVarint));
        };
        cur += 1;
        if i == 9 && (byte & 0x80) != 0 {
            return Err(WireDecodeError::new(pos, WireDecodeErrorKind::VarintOverflow));
        }
        result |= ((byte & 0x7F) as u64) << shift;
        if (byte & 0x80) == 0 {
            return Ok((result, cur));
        }
        shift += 7;
    }

    Err(WireDecodeError::new(pos, WireDecodeErrorKind::VarintOverflow))
}

/// Reads a Protobuf field tag `(field_number, wire_type)` starting at `pos`.
#[inline]
pub fn read_tag(data: &[u8], pos: usize) -> Result<(u32, WireType, usize), WireDecodeError> {
    let (raw, next_pos) = read_varint(data, pos)?;
    let field_num = raw >> 3;
    if field_num == 0 || field_num > MAX_FIELD_NUMBER as u64 {
        return Err(WireDecodeError::new(pos, WireDecodeErrorKind::InvalidFieldNumber(field_num)));
    }
    let wire_raw = (raw & 0x07) as u8;
    let Some(wire_type) = WireType::from_u8(wire_raw) else {
        return Err(WireDecodeError::new(pos, WireDecodeErrorKind::InvalidWireType(wire_raw)));
    };
    Ok((field_num as u32, wire_type, next_pos))
}

/// Decodes a 32-bit ZigZag-encoded unsigned integer (`sint32`).
#[inline]
pub const fn zigzag_decode_32(v: u64) -> i32 {
    let n = v as u32;
    ((n >> 1) as i32) ^ (-((n & 1) as i32))
}

/// Decodes a 64-bit ZigZag-encoded unsigned integer (`sint64`).
#[inline]
pub const fn zigzag_decode_64(v: u64) -> i64 {
    ((v >> 1) as i64) ^ (-((v & 1) as i64))
}

/// Returns true when `bytes` is non-empty valid UTF-8 without control characters
/// (except `\t`, `\n`, and `\r`).
#[inline]
pub fn is_likely_utf8_string(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    let Ok(s) = std::str::from_utf8(bytes) else {
        return false;
    };
    s.chars().all(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varint_decodes_single_multi_and_negative_values() {
        assert_eq!(read_varint(&[0x00], 0), Ok((0, 1)));
        assert_eq!(read_varint(&[0x96, 0x01], 0), Ok((150, 2)));
        assert_eq!(
            read_varint(&[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01], 0),
            Ok((u64::MAX, 10))
        );

        let err_trunc = read_varint(&[0x80], 0).unwrap_err();
        assert_eq!(err_trunc.kind, WireDecodeErrorKind::TruncatedVarint);
        assert_eq!(err_trunc.offset, 1);

        let err_overflow = read_varint(&[0x80; 10], 0).unwrap_err();
        assert_eq!(err_overflow.kind, WireDecodeErrorKind::VarintOverflow);
        assert_eq!(err_overflow.offset, 0);
    }

    #[test]
    fn tag_validates_field_number_and_wire_type() {
        assert_eq!(read_tag(&[0x08], 0), Ok((1, WireType::Varint, 1)));
        assert_eq!(read_tag(&[0x12], 0), Ok((2, WireType::Len, 1)));
        assert_eq!(read_tag(&[0x1D], 0), Ok((3, WireType::I32, 1)));
        assert_eq!(read_tag(&[0x21], 0), Ok((4, WireType::I64, 1)));
        assert_eq!(read_tag(&[0x2B], 0), Ok((5, WireType::SGroup, 1)));
        assert_eq!(read_tag(&[0x2C], 0), Ok((5, WireType::EGroup, 1)));

        assert_eq!(read_tag(&[0x00], 0).unwrap_err().kind, WireDecodeErrorKind::InvalidFieldNumber(0));
        assert_eq!(read_tag(&[0x0E], 0).unwrap_err().kind, WireDecodeErrorKind::InvalidWireType(6));
        assert_eq!(read_tag(&[0x0F], 0).unwrap_err().kind, WireDecodeErrorKind::InvalidWireType(7));
    }

    #[test]
    fn zigzag_decoding_handles_zero_extremes_and_alternating_signs() {
        assert_eq!(zigzag_decode_32(0), 0);
        assert_eq!(zigzag_decode_32(1), -1);
        assert_eq!(zigzag_decode_32(2), 1);
        assert_eq!(zigzag_decode_32(3), -2);
        assert_eq!(zigzag_decode_32(0xFFFF_FFFE), i32::MAX);
        assert_eq!(zigzag_decode_32(0xFFFF_FFFF), i32::MIN);

        assert_eq!(zigzag_decode_64(0), 0);
        assert_eq!(zigzag_decode_64(1), -1);
        assert_eq!(zigzag_decode_64(2), 1);
        assert_eq!(zigzag_decode_64(u64::MAX - 1), i64::MAX);
        assert_eq!(zigzag_decode_64(u64::MAX), i64::MIN);
    }

    #[test]
    fn likely_utf8_string_only_detects_printable_utf8_text() {
        assert!(is_likely_utf8_string(b"hello world"));
        assert!(is_likely_utf8_string("こんにちは\t\r\n".as_bytes()));
        assert!(!is_likely_utf8_string(b""));
        assert!(!is_likely_utf8_string(&[0x08, 0x96, 0x01]));
        assert!(!is_likely_utf8_string(b"abc\0def"));
        assert!(!is_likely_utf8_string(&[0xFF, 0xFE]));
    }

    #[test]
    fn default_for_len_never_guesses_message() {
        // Valid embedded message bytes [tag=1(varint), val=150] must default to Bytes, not Message.
        assert_eq!(
            ProtobufDecodeType::default_for_wire(WireType::Len, Some(&[0x08, 0x96, 0x01])),
            ProtobufDecodeType::Bytes
        );
        // Even printable ASCII that looks like field #4 ("len=3 'abc'") defaults to String, not Message.
        assert_eq!(
            ProtobufDecodeType::default_for_wire(WireType::Len, Some(b"\x22\x03abc")),
            ProtobufDecodeType::Bytes
        );
        assert_eq!(ProtobufDecodeType::default_for_wire(WireType::Len, Some(b"hello")), ProtobufDecodeType::String);
    }

    #[test]
    fn action_key_roundtrips_all_decode_types() {
        for wire in [WireType::Varint, WireType::I64, WireType::I32, WireType::Len, WireType::SGroup] {
            for opt in ProtobufDecodeType::options_for_wire(wire) {
                assert_eq!(ProtobufDecodeType::from_action_key(opt.action_key()), Some(*opt));
            }
        }
        for elem in PackedElementType::ALL {
            let ty = ProtobufDecodeType::Packed(elem);
            assert_eq!(ProtobufDecodeType::from_action_key(ty.action_key()), Some(ty));
        }
        assert_eq!(ProtobufDecodeType::from_action_key("unknown"), None);
    }
}
