use crate::core::bookmark::BookmarkColor;
use crate::core::checksum::ChecksumCategory;
use crate::core::compression::CompressionAlgorithm;
use crate::core::diff_export::{DiffHtmlLayout, DiffHtmlScope};
use crate::core::editor::OverwriteDeleteBehavior;
use crate::core::encoding::EncodingCategory;
use crate::core::entropy::EntropyLevel;
use crate::core::fill::{RandomMode, SequentialWidth};
use crate::core::format::{FileFormat, HexCase};
use crate::core::inspector::InspectorField;
use crate::core::radix::{ByteColoring, ByteGroupSize, ByteOrder, CategoryColor, DisplayRadix, HexByteCategory};
use crate::core::visual_map::{CgaColor, VisualMapByteCategory, VisualMapColorMode};
use crate::service::document_service::OpenedDocumentFormat;
use crate::service::scratch_service::ScratchEntry;
use rust_i18n::t;

/// Returns the localized display label for an [`OpenedDocumentFormat`].
pub fn opened_document_format_label(format: OpenedDocumentFormat) -> String {
    match format {
        OpenedDocumentFormat::Binary => t!("formats.binary").into_owned(),
        OpenedDocumentFormat::Base64 => t!("formats.base64").into_owned(),
        OpenedDocumentFormat::IntelHex => t!("formats.intel_hex").into_owned(),
        OpenedDocumentFormat::MotorolaSrec => t!("formats.motorola_srec").into_owned(),
        OpenedDocumentFormat::MotorolaSrecS19 => t!("formats.motorola_srec_s19").into_owned(),
        OpenedDocumentFormat::MotorolaSrecS28 => t!("formats.motorola_srec_s28").into_owned(),
        OpenedDocumentFormat::MotorolaSrecS37 => t!("formats.motorola_srec_s37").into_owned(),
        OpenedDocumentFormat::HexOrMot => t!("formats.hex_or_mot").into_owned(),
    }
}

/// Returns the localized display label for a [`FileFormat`].
pub fn file_format_label(format: FileFormat) -> String {
    match format {
        FileFormat::Binary => t!("formats.binary").into_owned(),
        FileFormat::Base64 => t!("formats.base64").into_owned(),
        FileFormat::IntelHex => t!("formats.intel_hex").into_owned(),
        FileFormat::MotorolaSrec => t!("formats.motorola_srec").into_owned(),
        FileFormat::HexOrMot => t!("formats.hex_or_mot").into_owned(),
    }
}

/// Returns the localized display title for a [`ScratchEntry`].
pub fn scratch_entry_title(entry: &ScratchEntry) -> String {
    scratch_entry_title_for_locale(entry, &rust_i18n::locale())
}

/// Returns the display title for a [`ScratchEntry`] in the specified locale.
pub fn scratch_entry_title_for_locale(entry: &ScratchEntry, locale: &str) -> String {
    if let Some(title) = &entry.title {
        return title.clone();
    }
    if let Some(id) = entry.id {
        t!("scratchpad.default_title", locale = locale, id = id).into_owned()
    } else {
        entry
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| entry.filename.clone())
    }
}

/// Formats a [`ScratchEntry`] label for menus and dropdown lists.
pub fn scratch_entry_menu_label(entry: &ScratchEntry) -> String {
    scratch_entry_menu_label_for_locale(entry, &rust_i18n::locale())
}

/// Formats a [`ScratchEntry`] label for menus and dropdown lists in the specified locale.
pub fn scratch_entry_menu_label_for_locale(entry: &ScratchEntry, locale: &str) -> String {
    let title = scratch_entry_title_for_locale(entry, locale);
    if title != entry.filename {
        format!("{title} ({})", entry.filename)
    } else {
        title
    }
}

/// Returns the localized label for a [`DisplayRadix`].
pub fn display_radix_label(radix: DisplayRadix) -> String {
    display_radix_label_for_locale(radix, &rust_i18n::locale())
}

/// Returns the label for a [`DisplayRadix`] in the specified locale.
pub fn display_radix_label_for_locale(radix: DisplayRadix, locale: &str) -> String {
    match radix {
        DisplayRadix::Hexadecimal => t!("labels.radix.hex", locale = locale).into_owned(),
        DisplayRadix::SignedDecimal => t!("labels.radix.dec_signed", locale = locale).into_owned(),
        DisplayRadix::Decimal => t!("labels.radix.dec_unsigned", locale = locale).into_owned(),
        DisplayRadix::Octal => t!("labels.radix.oct", locale = locale).into_owned(),
        DisplayRadix::Binary => t!("labels.radix.bin", locale = locale).into_owned(),
    }
}

/// Returns the localized label for a [`ByteGroupSize`].
pub fn byte_group_size_label(size: ByteGroupSize) -> String {
    byte_group_size_label_for_locale(size, &rust_i18n::locale())
}

/// Returns the label for a [`ByteGroupSize`] in the specified locale.
pub fn byte_group_size_label_for_locale(size: ByteGroupSize, locale: &str) -> String {
    match size {
        ByteGroupSize::One => t!("labels.grouping.b1", locale = locale).into_owned(),
        ByteGroupSize::Two => t!("labels.grouping.b2", locale = locale).into_owned(),
        ByteGroupSize::Four => t!("labels.grouping.b4", locale = locale).into_owned(),
        ByteGroupSize::Eight => t!("labels.grouping.b8", locale = locale).into_owned(),
    }
}

/// Returns the localized label for a [`ByteOrder`].
pub fn byte_order_label(order: ByteOrder) -> String {
    byte_order_label_for_locale(order, &rust_i18n::locale())
}

/// Returns the label for a [`ByteOrder`] in the specified locale.
pub fn byte_order_label_for_locale(order: ByteOrder, locale: &str) -> String {
    match order {
        ByteOrder::LittleEndian => t!("labels.byte_order.little", locale = locale).into_owned(),
        ByteOrder::BigEndian => t!("labels.byte_order.big", locale = locale).into_owned(),
    }
}

/// Returns the localized label for an [`EncodingCategory`].
pub fn encoding_category_label(category: EncodingCategory) -> String {
    encoding_category_label_for_locale(category, &rust_i18n::locale())
}

/// Returns the label for an [`EncodingCategory`] in the specified locale.
pub fn encoding_category_label_for_locale(category: EncodingCategory, locale: &str) -> String {
    match category {
        EncodingCategory::Unicode => t!("labels.encoding_category.unicode", locale = locale).into_owned(),
        EncodingCategory::Japanese => t!("labels.encoding_category.japanese", locale = locale).into_owned(),
        EncodingCategory::ChineseKorean => t!("labels.encoding_category.chinese_korean", locale = locale).into_owned(),
        EncodingCategory::Iso8859 => t!("labels.encoding_category.iso8859", locale = locale).into_owned(),
        EncodingCategory::Windows => t!("labels.encoding_category.windows", locale = locale).into_owned(),
        EncodingCategory::Legacy => t!("labels.encoding_category.legacy", locale = locale).into_owned(),
    }
}

/// Returns the localized name for a [`BookmarkColor`].
pub fn bookmark_color_name(color: BookmarkColor) -> String {
    bookmark_color_name_for_locale(color, &rust_i18n::locale())
}

/// Returns the name for a [`BookmarkColor`] in the specified locale.
pub fn bookmark_color_name_for_locale(color: BookmarkColor, locale: &str) -> String {
    match color {
        BookmarkColor::Red => t!("labels.bookmark_color.red", locale = locale).into_owned(),
        BookmarkColor::Orange => t!("labels.bookmark_color.orange", locale = locale).into_owned(),
        BookmarkColor::Yellow => t!("labels.bookmark_color.yellow", locale = locale).into_owned(),
        BookmarkColor::Green => t!("labels.bookmark_color.green", locale = locale).into_owned(),
        BookmarkColor::Cyan => t!("labels.bookmark_color.cyan", locale = locale).into_owned(),
        BookmarkColor::Blue => t!("labels.bookmark_color.blue", locale = locale).into_owned(),
        BookmarkColor::Purple => t!("labels.bookmark_color.purple", locale = locale).into_owned(),
        BookmarkColor::Pink => t!("labels.bookmark_color.pink", locale = locale).into_owned(),
        BookmarkColor::Custom { .. } => t!("labels.bookmark_color.custom", locale = locale).into_owned(),
    }
}

/// Returns the label for "Only <Color>" bookmark visibility filter items in the specified locale.
pub fn bookmark_color_only_label_for_locale(color: BookmarkColor, locale: &str) -> String {
    t!("menu.edit.only_color", locale = locale, color = bookmark_color_name_for_locale(color, locale)).into_owned()
}

/// Returns the localized label for a [`RandomMode`].
pub fn random_mode_label(mode: RandomMode) -> String {
    match mode {
        RandomMode::Pseudo => t!("labels.random_mode.pseudo").into_owned(),
        RandomMode::Cryptographic => t!("labels.random_mode.cryptographic").into_owned(),
    }
}

/// Returns the localized label for a [`SequentialWidth`].
pub fn sequential_width_label(width: SequentialWidth) -> String {
    match width {
        SequentialWidth::U8 => t!("labels.sequential_width.u8").into_owned(),
        SequentialWidth::U16 => t!("labels.sequential_width.u16").into_owned(),
        SequentialWidth::U32 => t!("labels.sequential_width.u32").into_owned(),
        SequentialWidth::U64 => t!("labels.sequential_width.u64").into_owned(),
    }
}

/// Returns the localized label for a [`HexCase`].
pub fn hex_case_label(hex_case: HexCase) -> String {
    match hex_case {
        HexCase::Lower => t!("labels.hex_case.lower").into_owned(),
        HexCase::Upper => t!("labels.hex_case.upper").into_owned(),
    }
}

/// Returns the localized label for an [`OverwriteDeleteBehavior`].
pub fn overwrite_delete_behavior_label(behavior: OverwriteDeleteBehavior) -> String {
    match behavior {
        OverwriteDeleteBehavior::DeleteBytes => t!("labels.overwrite_delete.delete_bytes").into_owned(),
        OverwriteDeleteBehavior::ZeroFill => t!("labels.overwrite_delete.zero_fill").into_owned(),
    }
}

/// Returns the localized label for a [`ByteColoring`] mode.
pub fn byte_coloring_label(mode: ByteColoring) -> String {
    match mode {
        ByteColoring::Uniform => t!("labels.byte_coloring.uniform").into_owned(),
        ByteColoring::DimZero => t!("labels.byte_coloring.dim_zero").into_owned(),
        ByteColoring::DimPadding => t!("labels.byte_coloring.dim_padding").into_owned(),
        ByteColoring::Category => t!("labels.byte_coloring.category").into_owned(),
        ByteColoring::Custom => t!("labels.byte_coloring.custom").into_owned(),
    }
}

/// Returns the localized label for a [`HexByteCategory`].
pub fn hex_byte_category_label(category: HexByteCategory) -> String {
    match category {
        HexByteCategory::Null => t!("labels.hex_byte_category.null_byte").into_owned(),
        HexByteCategory::AsciiControl => t!("labels.hex_byte_category.ascii_control").into_owned(),
        HexByteCategory::AsciiWhitespace => t!("labels.hex_byte_category.ascii_whitespace").into_owned(),
        HexByteCategory::AsciiPrintable => t!("labels.hex_byte_category.ascii_printable").into_owned(),
        HexByteCategory::NonAscii => t!("labels.hex_byte_category.non_ascii").into_owned(),
        HexByteCategory::Max => t!("labels.hex_byte_category.max").into_owned(),
    }
}

/// Returns the localized label for a [`CategoryColor`].
pub fn category_color_label(color: CategoryColor) -> String {
    match color {
        CategoryColor::Default => t!("labels.category_color.default").into_owned(),
        CategoryColor::Muted => t!("labels.category_color.muted").into_owned(),
        CategoryColor::Red => t!("labels.category_color.red").into_owned(),
        CategoryColor::Green => t!("labels.category_color.green").into_owned(),
        CategoryColor::Blue => t!("labels.category_color.blue").into_owned(),
        CategoryColor::Yellow => t!("labels.category_color.yellow").into_owned(),
        CategoryColor::Cyan => t!("labels.category_color.cyan").into_owned(),
        CategoryColor::Magenta => t!("labels.category_color.magenta").into_owned(),
    }
}

/// Returns the localized label for a [`ChecksumCategory`].
pub fn checksum_category_label(category: ChecksumCategory) -> String {
    match category {
        ChecksumCategory::Sums => t!("labels.checksum_category.sums").into_owned(),
        ChecksumCategory::Crc => t!("labels.checksum_category.crc").into_owned(),
        ChecksumCategory::Crypto => t!("labels.checksum_category.crypto").into_owned(),
    }
}

/// Returns the localized label for a [`DiffHtmlScope`].
pub fn diff_html_scope_label(scope: DiffHtmlScope) -> String {
    match scope {
        DiffHtmlScope::Context => t!("labels.diff_html_scope.context").into_owned(),
        DiffHtmlScope::All => t!("labels.diff_html_scope.all").into_owned(),
    }
}

/// Returns the localized label for a [`DiffHtmlLayout`].
pub fn diff_html_layout_label(layout: DiffHtmlLayout) -> String {
    match layout {
        DiffHtmlLayout::SideBySide => t!("labels.diff_html_layout.side_by_side").into_owned(),
        DiffHtmlLayout::Unified => t!("labels.diff_html_layout.unified").into_owned(),
    }
}

/// Returns the localized description for a [`CompressionAlgorithm`].
pub fn compression_algorithm_description(algorithm: CompressionAlgorithm) -> String {
    match algorithm {
        CompressionAlgorithm::Zlib => t!("labels.compression_desc.zlib").into_owned(),
        CompressionAlgorithm::Gzip => t!("labels.compression_desc.gzip").into_owned(),
        CompressionAlgorithm::RawDeflate => t!("labels.compression_desc.raw_deflate").into_owned(),
        CompressionAlgorithm::Zstd => t!("labels.compression_desc.zstd").into_owned(),
        CompressionAlgorithm::Base64 => t!("labels.compression_desc.base64").into_owned(),
    }
}

/// Returns the localized scanning hint for a [`CompressionAlgorithm`].
pub fn compression_algorithm_scanning_hint(algorithm: CompressionAlgorithm) -> String {
    match algorithm {
        CompressionAlgorithm::Zlib => t!("labels.compression_hint.zlib").into_owned(),
        CompressionAlgorithm::Gzip => t!("labels.compression_hint.gzip").into_owned(),
        CompressionAlgorithm::RawDeflate => t!("labels.compression_hint.raw_deflate").into_owned(),
        CompressionAlgorithm::Zstd => t!("labels.compression_hint.zstd").into_owned(),
        CompressionAlgorithm::Base64 => t!("labels.compression_hint.base64").into_owned(),
    }
}

/// Returns the localized label for a [`VisualMapColorMode`].
pub fn visual_map_color_mode_label(mode: VisualMapColorMode) -> String {
    match mode {
        VisualMapColorMode::Grayscale => t!("labels.visual_map_mode.grayscale").into_owned(),
        VisualMapColorMode::DataCategory => t!("labels.visual_map_mode.data_category").into_owned(),
        VisualMapColorMode::Rainbow => t!("labels.visual_map_mode.rainbow").into_owned(),
        VisualMapColorMode::Entropy => t!("labels.visual_map_mode.entropy").into_owned(),
        VisualMapColorMode::Rgb565 => "RGB 565".to_string(),
        VisualMapColorMode::Rgb555 => "RGB 555".to_string(),
        VisualMapColorMode::Rgb888 => "RGB 888".to_string(),
        VisualMapColorMode::Bgr888 => "BGR 888".to_string(),
        VisualMapColorMode::Rgba => "RGBA".to_string(),
        VisualMapColorMode::Argb => "ARGB".to_string(),
        VisualMapColorMode::Bgra => "BGRA".to_string(),
        VisualMapColorMode::Mono1bpp => t!("labels.visual_map_mode.mono_1bpp").into_owned(),
        VisualMapColorMode::Indexed2bpp => t!("labels.visual_map_mode.indexed_2bpp").into_owned(),
        VisualMapColorMode::Indexed4bpp => t!("labels.visual_map_mode.indexed_4bpp").into_owned(),
        VisualMapColorMode::Vga256 => t!("labels.visual_map_mode.indexed_8bpp").into_owned(),
        VisualMapColorMode::Planar4bpp => t!("labels.visual_map_mode.planar_4bpp").into_owned(),
    }
}

/// Returns the localized label for a [`VisualMapByteCategory`].
pub fn visual_map_byte_category_label(category: VisualMapByteCategory) -> String {
    match category {
        VisualMapByteCategory::Null => t!("labels.visual_map_category.null_byte").into_owned(),
        VisualMapByteCategory::Control => t!("labels.visual_map_category.control").into_owned(),
        VisualMapByteCategory::Space => t!("labels.visual_map_category.space").into_owned(),
        VisualMapByteCategory::Ascii => t!("labels.visual_map_category.ascii").into_owned(),
        VisualMapByteCategory::Extended => t!("labels.visual_map_category.extended").into_owned(),
    }
}

/// Returns the compact legend chip label for a [`VisualMapByteCategory`].
pub fn visual_map_byte_category_short_label(category: VisualMapByteCategory) -> String {
    match category {
        VisualMapByteCategory::Null => t!("panel_labels.visual_map_category_short.null_byte").into_owned(),
        VisualMapByteCategory::Control => t!("panel_labels.visual_map_category_short.control").into_owned(),
        VisualMapByteCategory::Space => t!("panel_labels.visual_map_category_short.space").into_owned(),
        VisualMapByteCategory::Ascii => t!("panel_labels.visual_map_category_short.ascii").into_owned(),
        VisualMapByteCategory::Extended => t!("panel_labels.visual_map_category_short.extended").into_owned(),
    }
}

/// Returns the localized label for an [`EntropyLevel`].
pub fn entropy_level_label(level: EntropyLevel) -> String {
    match level {
        EntropyLevel::Uniform => t!("panel_labels.entropy_level.uniform").into_owned(),
        EntropyLevel::Structured => t!("panel_labels.entropy_level.structured").into_owned(),
        EntropyLevel::CodeText => t!("panel_labels.entropy_level.code_text").into_owned(),
        EntropyLevel::HighDensity => t!("panel_labels.entropy_level.high_density").into_owned(),
        EntropyLevel::PackedEncrypted => t!("panel_labels.entropy_level.packed_encrypted").into_owned(),
    }
}

/// Returns the localized name for a [`CgaColor`].
pub fn cga_color_label(color: CgaColor) -> String {
    match color {
        CgaColor::Black => t!("panel_labels.cga_color.black").into_owned(),
        CgaColor::Blue => t!("panel_labels.cga_color.blue").into_owned(),
        CgaColor::Green => t!("panel_labels.cga_color.green").into_owned(),
        CgaColor::Cyan => t!("panel_labels.cga_color.cyan").into_owned(),
        CgaColor::Red => t!("panel_labels.cga_color.red").into_owned(),
        CgaColor::Magenta => t!("panel_labels.cga_color.magenta").into_owned(),
        CgaColor::Brown => t!("panel_labels.cga_color.brown").into_owned(),
        CgaColor::LightGray => t!("panel_labels.cga_color.light_gray").into_owned(),
        CgaColor::DarkGray => t!("panel_labels.cga_color.dark_gray").into_owned(),
        CgaColor::LightBlue => t!("panel_labels.cga_color.light_blue").into_owned(),
        CgaColor::LightGreen => t!("panel_labels.cga_color.light_green").into_owned(),
        CgaColor::LightCyan => t!("panel_labels.cga_color.light_cyan").into_owned(),
        CgaColor::LightRed => t!("panel_labels.cga_color.light_red").into_owned(),
        CgaColor::LightMagenta => t!("panel_labels.cga_color.light_magenta").into_owned(),
        CgaColor::Yellow => t!("panel_labels.cga_color.yellow").into_owned(),
        CgaColor::BrightWhite => t!("panel_labels.cga_color.bright_white").into_owned(),
    }
}

/// Returns the localized label for an [`InspectorField`].
pub fn inspector_field_label(field: InspectorField) -> String {
    match field {
        InspectorField::Hex8 => t!("panel_labels.inspector_field.hex8").into_owned(),
        InspectorField::Hex16 => t!("panel_labels.inspector_field.hex16").into_owned(),
        InspectorField::Hex32 => t!("panel_labels.inspector_field.hex32").into_owned(),
        InspectorField::Hex64 => t!("panel_labels.inspector_field.hex64").into_owned(),
        InspectorField::Int8 => "Int8".to_string(),
        InspectorField::UInt8 => "UInt8".to_string(),
        InspectorField::Int16 => "Int16".to_string(),
        InspectorField::UInt16 => "UInt16".to_string(),
        InspectorField::Int32 => "Int32".to_string(),
        InspectorField::UInt32 => "UInt32".to_string(),
        InspectorField::Int64 => "Int64".to_string(),
        InspectorField::UInt64 => "UInt64".to_string(),
        InspectorField::Float32 => "Float32".to_string(),
        InspectorField::Float64 => "Float64".to_string(),
    }
}
