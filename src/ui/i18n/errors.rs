use crate::core::compression::{CompressionAlgorithm, CompressionError, CompressionFailureDetail};
use crate::core::fill::FillParseError;
use crate::core::format::{Base64ImportError, HexImportError, TextRepr};
use crate::core::goto::{GotoParseError, GotoPrefix};
use crate::core::inspector::{InspectorField, InspectorParseError};
use crate::core::new_file::{BufferSizeError, FillByteError, FillByteKind, classify_fill_byte};
use crate::core::search::{HexSearchError, SearchParseError};
use crate::core::structure::protobuf::proto_parser::{ProtoParseError, ProtoParseErrorKind};
use crate::core::structure::protobuf::schema::ProtoSchemaError;
use crate::core::structure::protobuf::wire::WireDecodeErrorKind;
use crate::core::structure::types::{ParseError, ParseErrorKind};
use rust_i18n::t;

/// Formats a [`FillParseError`] into a localized UI error message.
pub fn format_fill_parse_error(err: &FillParseError) -> String {
    match err {
        FillParseError::EmptyHexPattern => t!("errors.fill.empty_hex_pattern").into_owned(),
        FillParseError::InvalidHexChar(ch) => t!("errors.fill.invalid_hex_char", ch = ch).into_owned(),
        FillParseError::OddHexDigits(count) => t!("errors.fill.odd_hex_digits", count = count).into_owned(),
        FillParseError::EmptyTextPattern => t!("errors.fill.empty_text_pattern").into_owned(),
        FillParseError::InvalidHexEscape => t!("errors.fill.invalid_hex_escape").into_owned(),
        FillParseError::EmptyValue => t!("errors.fill.empty_value").into_owned(),
        FillParseError::InvalidHexValue => t!("errors.fill.invalid_hex_value").into_owned(),
        FillParseError::InvalidHexNumber => t!("errors.fill.invalid_hex_number").into_owned(),
        FillParseError::InvalidBinaryValue => t!("errors.fill.invalid_binary_value").into_owned(),
        FillParseError::InvalidBinaryNumber => t!("errors.fill.invalid_binary_number").into_owned(),
        FillParseError::InvalidNumber => t!("errors.fill.invalid_number").into_owned(),
        FillParseError::EmptyStep => t!("errors.fill.empty_step").into_owned(),
        FillParseError::InvalidNegativeHexStep => t!("errors.fill.invalid_negative_hex_step").into_owned(),
        FillParseError::InvalidNegativeStep => t!("errors.fill.invalid_negative_step").into_owned(),
    }
}

/// Formats a [`BufferSizeError`] into a localized UI error message.
pub fn format_buffer_size_error(err: BufferSizeError) -> String {
    match err {
        BufferSizeError::Empty => t!("errors.new_file.empty_size").into_owned(),
        BufferSizeError::InvalidHexSize => t!("errors.new_file.invalid_hex_size").into_owned(),
        BufferSizeError::InvalidHexNumber => t!("errors.new_file.invalid_hex_number").into_owned(),
        BufferSizeError::ExceedsMaxLimit => t!("errors.new_file.exceeds_max_limit").into_owned(),
        BufferSizeError::MissingNumberBeforeUnit => t!("errors.new_file.missing_number_before_unit").into_owned(),
        BufferSizeError::InvalidNumber => t!("errors.new_file.invalid_size_number").into_owned(),
        BufferSizeError::Negative => t!("errors.new_file.negative_size").into_owned(),
        BufferSizeError::Overflow => t!("errors.new_file.size_overflow").into_owned(),
    }
}

/// Formats a [`FillByteError`] into a localized UI error message.
pub fn format_fill_byte_error(err: FillByteError) -> String {
    match err {
        FillByteError::InvalidBinary => t!("errors.new_file.invalid_binary_byte").into_owned(),
        FillByteError::InvalidHex => t!("errors.new_file.invalid_hex_byte").into_owned(),
        FillByteError::DecimalExceedsMax => t!("errors.new_file.decimal_exceeds_max").into_owned(),
        FillByteError::InvalidFormat => t!("errors.new_file.invalid_byte_value").into_owned(),
    }
}

/// Formats a new buffer size preview string in the active locale.
pub fn format_size_preview(size: usize) -> String {
    if size == 0 {
        t!("preview.new_file.size_empty").into_owned()
    } else if size < 1024 {
        t!("preview.new_file.size_bytes", size = size, hex = format!("0x{size:X}")).into_owned()
    } else if size < 1024 * 1024 {
        let kb = format!("{:.2}", (size as f64) / 1024.0);
        t!("preview.new_file.size_kb", size = size, hex = format!("0x{size:X}"), kb = kb).into_owned()
    } else {
        let mb = format!("{:.2}", (size as f64) / (1024.0 * 1024.0));
        t!("preview.new_file.size_mb", size = size, hex = format!("0x{size:X}"), mb = mb).into_owned()
    }
}

/// Formats a fill byte preview string in the active locale.
pub fn format_fill_preview(byte: u8) -> String {
    let hex = format!("0x{byte:02X}");
    match classify_fill_byte(byte) {
        FillByteKind::Null => t!("preview.new_file.fill_null", hex = hex, dec = byte).into_owned(),
        FillByteKind::Space => t!("preview.new_file.fill_space", hex = hex, dec = byte).into_owned(),
        FillByteKind::Tab => t!("preview.new_file.fill_tab", hex = hex, dec = byte).into_owned(),
        FillByteKind::Lf => t!("preview.new_file.fill_lf", hex = hex, dec = byte).into_owned(),
        FillByteKind::Cr => t!("preview.new_file.fill_cr", hex = hex, dec = byte).into_owned(),
        FillByteKind::AllOnes => t!("preview.new_file.fill_all_ones", hex = hex, dec = byte).into_owned(),
        FillByteKind::PrintableAscii(ch) => t!("preview.new_file.fill_ascii", hex = hex, dec = byte, ch = ch).into_owned(),
        FillByteKind::Other => t!("preview.new_file.fill_other", hex = hex, dec = byte).into_owned(),
    }
}

/// Formats an [`InspectorParseError`] into a localized UI error message.
pub fn format_inspector_parse_error(err: InspectorParseError) -> String {
    match err {
        InspectorParseError::Empty => t!("errors.inspector.empty").into_owned(),
        InspectorParseError::InvalidHex(field) => match field {
            InspectorField::Hex8 => t!("errors.inspector.invalid_hex8").into_owned(),
            InspectorField::Hex16 => t!("errors.inspector.invalid_hex16").into_owned(),
            InspectorField::Hex32 => t!("errors.inspector.invalid_hex32").into_owned(),
            _ => t!("errors.inspector.invalid_hex64").into_owned(),
        },
        InspectorParseError::HexOutOfRange(field) => match field {
            InspectorField::Int8 => t!("errors.inspector.hex_out_of_range_1b").into_owned(),
            InspectorField::UInt8 => t!("errors.inspector.hex_out_of_range_u8").into_owned(),
            InspectorField::Int16 => t!("errors.inspector.hex_out_of_range_2b").into_owned(),
            InspectorField::UInt16 => t!("errors.inspector.hex_out_of_range_u16").into_owned(),
            InspectorField::Int32 => t!("errors.inspector.hex_out_of_range_4b").into_owned(),
            InspectorField::UInt32 => t!("errors.inspector.hex_out_of_range_u32").into_owned(),
            InspectorField::Int64 => t!("errors.inspector.hex_out_of_range_8b").into_owned(),
            _ => t!("errors.inspector.hex_out_of_range_u64").into_owned(),
        },
        InspectorParseError::ValueOutOfRange(field) => match field {
            InspectorField::Int8 => t!("errors.inspector.value_out_of_range_i8").into_owned(),
            InspectorField::UInt8 => t!("errors.inspector.value_out_of_range_u8").into_owned(),
            InspectorField::Int16 => t!("errors.inspector.value_out_of_range_i16").into_owned(),
            InspectorField::UInt16 => t!("errors.inspector.value_out_of_range_u16").into_owned(),
            InspectorField::Int32 => t!("errors.inspector.value_out_of_range_i32").into_owned(),
            InspectorField::UInt32 => t!("errors.inspector.value_out_of_range_u32").into_owned(),
            InspectorField::Int64 => t!("errors.inspector.value_out_of_range_i64").into_owned(),
            _ => t!("errors.inspector.value_out_of_range_u64").into_owned(),
        },
        InspectorParseError::InvalidFloat(InspectorField::Float32) => t!("errors.inspector.invalid_f32").into_owned(),
        InspectorParseError::InvalidFloat(_) => t!("errors.inspector.invalid_f64").into_owned(),
    }
}

/// Formats a [`GotoParseError`] into a localized UI error message.
pub fn format_goto_parse_error(err: &GotoParseError) -> String {
    match err {
        GotoParseError::Empty => t!("errors.goto.empty").into_owned(),
        GotoParseError::MissingDigitsAfterPrefix(prefix) => {
            let detail = match prefix {
                GotoPrefix::Hex0x => t!("errors.goto.missing_digits_0x"),
                GotoPrefix::HexDollar => t!("errors.goto.missing_digits_dollar"),
                GotoPrefix::Decimal => t!("errors.goto.missing_digits_decimal"),
                GotoPrefix::Octal => t!("errors.goto.missing_digits_0o"),
                GotoPrefix::Binary => t!("errors.goto.missing_digits_0b"),
            };
            t!("errors.goto.invalid_address", detail = detail).into_owned()
        }
        GotoParseError::InvalidHexNumber(val) => {
            let detail = t!("errors.goto.invalid_hex_number", value = val);
            t!("errors.goto.invalid_address", detail = detail).into_owned()
        }
        GotoParseError::InvalidDecimalNumber(val) => {
            let detail = t!("errors.goto.invalid_decimal_number", value = val);
            t!("errors.goto.invalid_address", detail = detail).into_owned()
        }
        GotoParseError::InvalidOctalNumber(val) => {
            let detail = t!("errors.goto.invalid_octal_number", value = val);
            t!("errors.goto.invalid_address", detail = detail).into_owned()
        }
        GotoParseError::InvalidBinaryNumber(val) => {
            let detail = t!("errors.goto.invalid_binary_number", value = val);
            t!("errors.goto.invalid_address", detail = detail).into_owned()
        }
        GotoParseError::MultipleRangeOperators => {
            let detail = t!("errors.goto.multiple_range_operators");
            t!("errors.goto.invalid_address", detail = detail).into_owned()
        }
        GotoParseError::InvalidPercentage(val) => {
            let detail = t!("errors.goto.invalid_percentage", value = val);
            t!("errors.goto.invalid_address", detail = detail).into_owned()
        }
        GotoParseError::NegativePercentage => {
            let detail = t!("errors.goto.negative_percentage");
            t!("errors.goto.invalid_address", detail = detail).into_owned()
        }
    }
}

/// Formats a [`SearchParseError`] into a localized UI error message.
pub fn format_search_parse_error(err: &SearchParseError) -> String {
    match err {
        SearchParseError::Empty => t!("errors.search.empty").into_owned(),
        SearchParseError::InvalidHex(detail) => {
            let reason = match detail {
                HexSearchError::ExpectedHexDigitsOrWildcards => t!("errors.search.hex_expected_digits_or_wildcards").into_owned(),
                HexSearchError::InvalidChar(ch) => t!("errors.search.hex_invalid_char", ch = ch).into_owned(),
            };
            t!("errors.search.invalid_hex", detail = reason).into_owned()
        }
        SearchParseError::EncodingError => t!("errors.search.encoding_error").into_owned(),
        SearchParseError::InvalidRegex(detail) => {
            let reason = detail
                .as_deref()
                .map(ToString::to_string)
                .unwrap_or_else(|| t!("errors.search.regex_invalid_syntax").into_owned());
            t!("errors.search.invalid_regex", detail = reason).into_owned()
        }
    }
}

/// Formats a [`CompressionFailureDetail`] into a localized UI detail string.
pub fn format_compression_failure_detail(detail: &CompressionFailureDetail) -> String {
    match detail {
        CompressionFailureDetail::Base64EmptyInput => t!("errors.compression.base64_empty_input").into_owned(),
        CompressionFailureDetail::Base64InvalidByte { byte, offset } => {
            let hex = format!("0x{byte:02X}");
            if byte.is_ascii_graphic() {
                t!("errors.compression.base64_invalid_byte_ascii", ch = *byte as char, hex = hex, offset = offset).into_owned()
            } else {
                t!("errors.compression.base64_invalid_byte", hex = hex, offset = offset).into_owned()
            }
        }
        CompressionFailureDetail::Base64InvalidLength => t!("errors.compression.base64_invalid_length").into_owned(),
        CompressionFailureDetail::Base64InvalidPadding => t!("errors.compression.base64_invalid_padding").into_owned(),
        CompressionFailureDetail::Base64UnexpectedAfterPadding => t!("errors.compression.base64_unexpected_after_padding").into_owned(),
        CompressionFailureDetail::StreamLengthOverflow => t!("errors.compression.stream_length_overflow").into_owned(),
        CompressionFailureDetail::GzipHeaderCrc16Mismatch { expected, actual } => t!(
            "errors.compression.gzip_header_crc16_mismatch",
            expected = format!("0x{expected:04X}"),
            actual = format!("0x{actual:04X}")
        )
        .into_owned(),
        CompressionFailureDetail::GzipCrc32Mismatch { expected, actual } => t!(
            "errors.compression.gzip_crc32_mismatch",
            expected = format!("0x{expected:08X}"),
            actual = format!("0x{actual:08X}")
        )
        .into_owned(),
        CompressionFailureDetail::GzipIsizeMismatch { expected, actual } => {
            t!("errors.compression.gzip_isize_mismatch", expected = expected, actual = actual).into_owned()
        }
        CompressionFailureDetail::Backend(msg) => msg.clone(),
    }
}

/// Formats a [`CompressionError`] into a localized UI error message.
pub fn format_compression_error(err: &CompressionError) -> String {
    match err {
        CompressionError::OffsetOutOfBounds { offset, len } => {
            t!("errors.compression.offset_out_of_bounds", offset = format!("0x{offset:X}"), len = len).into_owned()
        }
        CompressionError::InputTooShort {
            algorithm: CompressionAlgorithm::Base64,
        } => t!("errors.compression.base64_input_too_short").into_owned(),
        CompressionError::InputTooShort { algorithm } => t!("errors.compression.input_too_short", algorithm = algorithm.tag()).into_owned(),
        CompressionError::InvalidHeader { algorithm, offset } => t!(
            "errors.compression.invalid_header",
            algorithm = algorithm.tag(),
            offset = format!("0x{offset:X}")
        )
        .into_owned(),
        CompressionError::PresetDictionaryUnsupported { algorithm } => match algorithm {
            CompressionAlgorithm::Zlib => t!("errors.compression.preset_dict_zlib").into_owned(),
            CompressionAlgorithm::Zstd => t!("errors.compression.preset_dict_zstd").into_owned(),
            other => t!("errors.compression.preset_dict_other", algorithm = other.label()).into_owned(),
        },
        CompressionError::DecompressionFailed {
            algorithm: CompressionAlgorithm::Base64,
            detail,
        } => t!("errors.compression.base64_decode_error", detail = format_compression_failure_detail(detail)).into_owned(),
        CompressionError::DecompressionFailed { algorithm, detail } => t!(
            "errors.compression.decompression_error",
            algorithm = algorithm.label(),
            detail = format_compression_failure_detail(detail)
        )
        .into_owned(),
        CompressionError::OutputLimitExceeded { max_bytes } => t!("errors.compression.output_limit_exceeded", max_bytes = max_bytes).into_owned(),
        CompressionError::TruncatedStream { algorithm } => t!("errors.compression.truncated_stream", algorithm = algorithm.tag()).into_owned(),
        CompressionError::Cancelled {
            algorithm: CompressionAlgorithm::Base64,
        } => t!("errors.compression.base64_cancelled").into_owned(),
        CompressionError::Cancelled { algorithm } => t!("errors.compression.cancelled", algorithm = algorithm.label()).into_owned(),
    }
}

/// Formats a [`Base64ImportError`] into a localized UI error message.
pub fn format_base64_import_error(err: &Base64ImportError) -> String {
    match err {
        Base64ImportError::EmptyInput => t!("errors.format.empty_input").into_owned(),
        Base64ImportError::InvalidCharacter { char } => t!("errors.format.base64_invalid_char", ch = char).into_owned(),
        Base64ImportError::InvalidLength => t!("errors.format.base64_invalid_length").into_owned(),
        Base64ImportError::InvalidPadding => t!("errors.format.base64_invalid_padding").into_owned(),
    }
}

/// Formats a [`HexImportError`] into a localized UI error message.
pub fn format_hex_import_error(err: &HexImportError) -> String {
    match err {
        HexImportError::EmptyInput => t!("errors.format.empty_input").into_owned(),
        HexImportError::InvalidRecordStart { line, char } => t!("errors.format.invalid_record_start", line = line, ch = char).into_owned(),
        HexImportError::InvalidHexDigits { line, content } => t!("errors.format.invalid_hex_digits", line = line, content = content).into_owned(),
        HexImportError::LineTooShort { line } => t!("errors.format.line_too_short", line = line).into_owned(),
        HexImportError::ChecksumMismatch { line, expected, actual } => t!(
            "errors.format.checksum_mismatch",
            line = line,
            expected = format!("0x{expected:02X}"),
            actual = format!("0x{actual:02X}")
        )
        .into_owned(),
        HexImportError::UnsupportedRecordType { line, record_type } => {
            t!("errors.format.unsupported_record_type", line = line, record_type = record_type).into_owned()
        }
        HexImportError::NoDataRecords => t!("errors.format.no_data_records").into_owned(),
        HexImportError::UnknownFormat => t!("errors.format.unknown_format").into_owned(),
        HexImportError::AddressOverflow => t!("errors.format.address_overflow").into_owned(),
    }
}

/// Formats a [`TextRepr`] into a localized status-bar representation.
pub fn format_text_repr(repr: TextRepr) -> String {
    match repr {
        TextRepr::Printable(s) => s,
        TextRepr::NonPrintable(encoding) => t!("status_bar.non_printable_encoding", encoding = encoding.label()).into_owned(),
        TextRepr::Invalid(encoding) => t!("status_bar.invalid_encoding", encoding = encoding.label()).into_owned(),
    }
}

/// Formats a [`WireDecodeErrorKind`] into a localized UI error message.
pub fn format_wire_decode_error_kind(kind: &WireDecodeErrorKind) -> String {
    match kind {
        WireDecodeErrorKind::TruncatedVarint => t!("errors.protobuf.truncated_varint").into_owned(),
        WireDecodeErrorKind::VarintOverflow => t!("errors.protobuf.varint_overflow").into_owned(),
        WireDecodeErrorKind::InvalidFieldNumber(num) => t!("errors.protobuf.invalid_field_number", num = num).into_owned(),
        WireDecodeErrorKind::InvalidWireType(wt) => t!("errors.protobuf.invalid_wire_type", wt = wt).into_owned(),
        WireDecodeErrorKind::UnexpectedEndGroup(num) => t!("errors.protobuf.unexpected_end_group", num = num).into_owned(),
        WireDecodeErrorKind::UnclosedGroup(num) => t!("errors.protobuf.unclosed_group", num = num).into_owned(),
        WireDecodeErrorKind::TruncatedFixed32 => t!("errors.protobuf.truncated_fixed32").into_owned(),
        WireDecodeErrorKind::TruncatedFixed64 => t!("errors.protobuf.truncated_fixed64").into_owned(),
        WireDecodeErrorKind::TruncatedLengthPayload { declared, available } => {
            t!("errors.protobuf.truncated_length_payload", declared = declared, available = available).into_owned()
        }
        WireDecodeErrorKind::LengthExceedsLimit(len) => t!("errors.protobuf.length_exceeds_limit", len = len).into_owned(),
        WireDecodeErrorKind::RecursionLimitExceeded => t!("errors.protobuf.recursion_limit_exceeded").into_owned(),
        WireDecodeErrorKind::FieldLimitExceeded => t!("errors.protobuf.field_limit_exceeded").into_owned(),
        WireDecodeErrorKind::InvalidStartOffset { start_offset, data_len } => t!(
            "errors.protobuf.invalid_start_offset",
            start_offset = format!("0x{start_offset:X}"),
            data_len = format!("0x{data_len:X}")
        )
        .into_owned(),
        WireDecodeErrorKind::Cancelled => t!("errors.protobuf.cancelled").into_owned(),
    }
}

/// Formats a [`ParseError`] into a localized UI message.
pub fn format_parse_error(err: &ParseError) -> String {
    match &err.kind {
        ParseErrorKind::WireDecode(kind) => format_wire_decode_error_kind(kind),
        ParseErrorKind::EndOfStream => t!("errors.structure.end_of_stream").into_owned(),
        ParseErrorKind::UndecidedEndianness => t!("errors.structure.undecided_endianness").into_owned(),
        ParseErrorKind::MaxRecursionDepth(max) => t!("errors.structure.max_recursion_depth", max = max).into_owned(),
        ParseErrorKind::ContentsMismatch => t!("errors.structure.contents_mismatch").into_owned(),
        ParseErrorKind::ContentsMismatchNotBytes => t!("errors.structure.contents_mismatch_not_bytes").into_owned(),
        ParseErrorKind::EmptyExpression => t!("errors.structure.empty_expression").into_owned(),
        ParseErrorKind::UnknownEncoding(enc) => t!("errors.structure.unknown_encoding", encoding = enc).into_owned(),
        ParseErrorKind::UnknownSizeofType(ty) => t!("errors.structure.unknown_sizeof_type", type_name = ty).into_owned(),
        ParseErrorKind::DivisionByZeroFloat => t!("errors.structure.division_by_zero_float").into_owned(),
        ParseErrorKind::DivisionByZeroInt => t!("errors.structure.division_by_zero_int").into_owned(),
        ParseErrorKind::IntegerDivisionOverflow => t!("errors.structure.integer_division_overflow").into_owned(),
        ParseErrorKind::ModuloByZero => t!("errors.structure.modulo_by_zero").into_owned(),
        ParseErrorKind::IntegerModuloOverflow => t!("errors.structure.integer_modulo_overflow").into_owned(),
        ParseErrorKind::UnresolvedIdentifier(id) => t!("errors.structure.unresolved_identifier", id = id).into_owned(),
        ParseErrorKind::InvalidIntegerConversion { radix, value } => {
            t!("errors.structure.invalid_integer_conversion", radix = radix, value = value).into_owned()
        }
        ParseErrorKind::ValidationNotEqual { actual, expected } => {
            t!("errors.structure.validation_not_equal", actual = actual, expected = expected).into_owned()
        }
        ParseErrorKind::ValidationLessThanMin { actual, min } => t!("errors.structure.validation_less_than_min", actual = actual, min = min).into_owned(),
        ParseErrorKind::ValidationGreaterThanMax { actual, max } => t!("errors.structure.validation_greater_than_max", actual = actual, max = max).into_owned(),
        ParseErrorKind::ValidationNotInAnyOf { actual } => t!("errors.structure.validation_not_in_any_of", actual = actual).into_owned(),
        ParseErrorKind::ValidationNotInEnum { actual, enum_name } => t!(
            "errors.structure.validation_not_in_enum",
            actual = actual,
            enum_name = enum_name.as_deref().unwrap_or("")
        )
        .into_owned(),
        ParseErrorKind::ValidationExprFailed(expr) => t!("errors.structure.validation_expr_failed", expr = expr).into_owned(),
        ParseErrorKind::Custom(msg) => msg.clone(),
    }
}

/// Formats a [`ProtoParseError`] into a localized UI error message.
pub fn format_proto_parse_error(err: &ProtoParseError) -> String {
    let detail = match &err.kind {
        ProtoParseErrorKind::UnterminatedBlockComment => t!("errors.proto_parser.unterminated_block_comment").into_owned(),
        ProtoParseErrorKind::UnterminatedStringLiteral => t!("errors.proto_parser.unterminated_string_literal").into_owned(),
        ProtoParseErrorKind::UnterminatedEscape => t!("errors.proto_parser.unterminated_escape").into_owned(),
        ProtoParseErrorKind::UnexpectedChar(ch) => t!("errors.proto_parser.unexpected_char", ch = ch).into_owned(),
        ProtoParseErrorKind::ExpectedSymbol(ch) => t!("errors.proto_parser.expected_symbol", ch = ch).into_owned(),
        ProtoParseErrorKind::ExpectedIdentifier => t!("errors.proto_parser.expected_identifier").into_owned(),
        ProtoParseErrorKind::ExpectedStringLiteral => t!("errors.proto_parser.expected_string_literal").into_owned(),
        ProtoParseErrorKind::ExpectedIntegerLiteral => t!("errors.proto_parser.expected_integer_literal").into_owned(),
        ProtoParseErrorKind::InvalidI32(raw) => t!("errors.proto_parser.invalid_i32", raw = raw).into_owned(),
        ProtoParseErrorKind::ExpectedFieldNumber => t!("errors.proto_parser.expected_field_number").into_owned(),
        ProtoParseErrorKind::InvalidFieldNumber(raw) => t!("errors.proto_parser.invalid_field_number", raw = raw).into_owned(),
        ProtoParseErrorKind::FieldNumberOutOfRange { value, max } => t!("errors.proto_parser.field_number_out_of_range", value = value, max = max).into_owned(),
        ProtoParseErrorKind::ExpectedSemicolon => t!("errors.proto_parser.expected_semicolon").into_owned(),
        ProtoParseErrorKind::UnterminatedBraceBlock => t!("errors.proto_parser.unterminated_brace_block").into_owned(),
        ProtoParseErrorKind::UnterminatedFieldOptions => t!("errors.proto_parser.unterminated_field_options").into_owned(),
        ProtoParseErrorKind::UnexpectedTopLevelDeclaration => t!("errors.proto_parser.unexpected_top_level_declaration").into_owned(),
        ProtoParseErrorKind::UnterminatedMessageBlock => t!("errors.proto_parser.unterminated_message_block").into_owned(),
        ProtoParseErrorKind::UnterminatedOneofBlock => t!("errors.proto_parser.unterminated_oneof_block").into_owned(),
        ProtoParseErrorKind::UnterminatedExtendBlock => t!("errors.proto_parser.unterminated_extend_block").into_owned(),
        ProtoParseErrorKind::ExpectedEnumValueOrOption => t!("errors.proto_parser.expected_enum_value_or_option").into_owned(),
        ProtoParseErrorKind::UnterminatedEnumBlock => t!("errors.proto_parser.unterminated_enum_block").into_owned(),
        ProtoParseErrorKind::UnterminatedGroupBlock => t!("errors.proto_parser.unterminated_group_block").into_owned(),
    };
    t!("errors.proto_parser.at_location", line = err.line, column = err.column, detail = detail).into_owned()
}

/// Formats a [`ProtoSchemaError`] into a localized UI error message.
pub fn format_proto_schema_error(err: &ProtoSchemaError) -> String {
    match err {
        ProtoSchemaError::Parse { source, error } => t!("errors.proto_schema.parse", source = source, detail = format_proto_parse_error(error)).into_owned(),
        ProtoSchemaError::ImportNotFound { import_path } => t!("errors.proto_schema.import_not_found", path = import_path).into_owned(),
        ProtoSchemaError::ImportReadFailed { path, detail } => t!("errors.proto_schema.import_read_failed", path = path, detail = detail).into_owned(),
        ProtoSchemaError::UnresolvedType { raw, scope } => t!("errors.proto_schema.unresolved_type", raw = raw, scope = scope).into_owned(),
        ProtoSchemaError::ExtendTargetNotMessage { raw } => t!("errors.proto_schema.extend_target_not_message", raw = raw).into_owned(),
        ProtoSchemaError::InvalidMapKeyType { key, field } => t!("errors.proto_schema.invalid_map_key_type", key = key, field = field).into_owned(),
    }
}

/// Formats a [`crate::service::structure_service::ProtoLoadError`] into a localized UI error message.
pub fn format_proto_load_error(err: &crate::service::structure_service::ProtoLoadError) -> String {
    match err {
        crate::service::structure_service::ProtoLoadError::Read(io) => io.to_string(),
        crate::service::structure_service::ProtoLoadError::Schema(schema) => format_proto_schema_error(schema),
    }
}

/// Formats a [`crate::core::bookmark::BookmarkYamlError`] into a localized UI error message.
pub fn format_bookmark_yaml_error(err: &crate::core::bookmark::BookmarkYamlError) -> String {
    match err {
        crate::core::bookmark::BookmarkYamlError::Parse(e) => t!("errors.bookmark.yaml_parse", detail = e.to_string()).into_owned(),
        crate::core::bookmark::BookmarkYamlError::Serialize(e) => t!("errors.bookmark.yaml_serialize", detail = e.to_string()).into_owned(),
    }
}

/// Formats a [`crate::service::bookmark_service::BookmarkServiceError`] into a localized UI error message.
pub fn format_bookmark_service_error(err: &crate::service::bookmark_service::BookmarkServiceError) -> String {
    match err {
        crate::service::bookmark_service::BookmarkServiceError::Io(io) => io.to_string(),
        crate::service::bookmark_service::BookmarkServiceError::Yaml(yaml) => format_bookmark_yaml_error(yaml),
    }
}

/// Formats a [`crate::service::document_service::DocumentServiceError`] into a localized UI error message.
pub fn format_document_service_error(err: &crate::service::document_service::DocumentServiceError) -> String {
    match err {
        crate::service::document_service::DocumentServiceError::Io(io) => io.to_string(),
        crate::service::document_service::DocumentServiceError::IsDirectory { path } => {
            t!("errors.document.is_directory", path = path.display().to_string()).into_owned()
        }
        crate::service::document_service::DocumentServiceError::ReadOnly => t!("errors.document.read_only").into_owned(),
        crate::service::document_service::DocumentServiceError::Base64Parse(e) => {
            t!("errors.document.base64_parse", detail = format_base64_import_error(e)).into_owned()
        }
        crate::service::document_service::DocumentServiceError::HexImportParse(e) => {
            t!("errors.document.hex_import_parse", detail = format_hex_import_error(e)).into_owned()
        }
        crate::service::document_service::DocumentServiceError::TaskJoin(msg) => t!("errors.document.task_join", detail = msg).into_owned(),
    }
}

/// Formats a [`crate::service::diff_service::DiffServiceError`] into a localized UI error message.
pub fn format_diff_service_error(err: &crate::service::diff_service::DiffServiceError) -> String {
    match err {
        crate::service::diff_service::DiffServiceError::OpenFile { path, source } => {
            t!("errors.diff.open_file", path = path.display().to_string(), detail = source.to_string()).into_owned()
        }
        crate::service::diff_service::DiffServiceError::ReadMetadata { path, source } => {
            t!("errors.diff.read_metadata", path = path.display().to_string(), detail = source.to_string()).into_owned()
        }
        crate::service::diff_service::DiffServiceError::IsDirectory { path } => t!("errors.diff.is_directory", path = path.display().to_string()).into_owned(),
        crate::service::diff_service::DiffServiceError::MemoryMap { path, source } => {
            t!("errors.diff.memory_map", path = path.display().to_string(), detail = source.to_string()).into_owned()
        }
        crate::service::diff_service::DiffServiceError::CreateOutputDir { path, source } => {
            t!("errors.diff.create_output_dir", path = path.display().to_string(), detail = source.to_string()).into_owned()
        }
        crate::service::diff_service::DiffServiceError::CreateOutputFile { path, source } => {
            t!("errors.diff.create_output_file", path = path.display().to_string(), detail = source.to_string()).into_owned()
        }
        crate::service::diff_service::DiffServiceError::WriteReport { path, source } => {
            t!("errors.diff.write_report", path = path.display().to_string(), detail = source.to_string()).into_owned()
        }
        crate::service::diff_service::DiffServiceError::FlushReport { path, source } => {
            t!("errors.diff.flush_report", path = path.display().to_string(), detail = source.to_string()).into_owned()
        }
    }
}

/// Formats a [`crate::service::scratch_service::ScratchServiceError`] into a localized UI error message.
pub fn format_scratch_service_error(err: &crate::service::scratch_service::ScratchServiceError) -> String {
    match err {
        crate::service::scratch_service::ScratchServiceError::ConfigDirNotFound => t!("errors.scratch.config_dir_not_found").into_owned(),
        crate::service::scratch_service::ScratchServiceError::NoParentDirectory => t!("errors.scratch.no_parent_directory").into_owned(),
        crate::service::scratch_service::ScratchServiceError::Io(io) => io.to_string(),
    }
}

/// Formats a [`crate::service::pattern_service::PatternServiceError`] into a localized UI error message.
pub fn format_pattern_service_error(err: &crate::service::pattern_service::PatternServiceError) -> String {
    match err {
        crate::service::pattern_service::PatternServiceError::Io(io) => io.to_string(),
        crate::service::pattern_service::PatternServiceError::Codec(codec) => codec.to_string(),
    }
}
