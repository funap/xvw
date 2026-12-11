use crate::core::bookmark::BookmarkColor;
use crate::core::checksum::ChecksumCategory;
use crate::core::compression::CompressionAlgorithm;
use crate::core::diff_export::{DiffHtmlLayout, DiffHtmlScope};
use crate::core::editor::OverwriteDeleteBehavior;
use crate::core::encoding::EncodingCategory;
use crate::core::fill::RandomMode;
use crate::core::format::{FileFormat, HexCase};
use crate::core::radix::{ByteColoring, ByteGroupSize, ByteOrder, CategoryColor, DisplayRadix, HexByteCategory};
use crate::core::visual_map::{VisualMapByteCategory, VisualMapColorMode};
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
    if let Some(title) = &entry.title {
        return title.clone();
    }
    if let Some(id) = entry.id {
        t!("scratchpad.default_title", id = id).into_owned()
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
    let title = scratch_entry_title(entry);
    if title != entry.filename {
        format!("{title} ({})", entry.filename)
    } else {
        title
    }
}

/// Returns the localized label for a [`DisplayRadix`].
pub fn display_radix_label(radix: DisplayRadix) -> String {
    match radix {
        DisplayRadix::Hexadecimal => t!("labels.radix.hex").into_owned(),
        DisplayRadix::Decimal => t!("labels.radix.dec").into_owned(),
        DisplayRadix::Octal => t!("labels.radix.oct").into_owned(),
        DisplayRadix::Binary => t!("labels.radix.bin").into_owned(),
    }
}

/// Returns the localized label for a [`ByteGroupSize`].
pub fn byte_group_size_label(size: ByteGroupSize) -> String {
    match size {
        ByteGroupSize::One => t!("labels.grouping.b1").into_owned(),
        ByteGroupSize::Two => t!("labels.grouping.b2").into_owned(),
        ByteGroupSize::Four => t!("labels.grouping.b4").into_owned(),
        ByteGroupSize::Eight => t!("labels.grouping.b8").into_owned(),
    }
}

/// Returns the localized label for a [`ByteOrder`].
pub fn byte_order_label(order: ByteOrder) -> String {
    match order {
        ByteOrder::LittleEndian => t!("labels.byte_order.little").into_owned(),
        ByteOrder::BigEndian => t!("labels.byte_order.big").into_owned(),
    }
}

/// Returns the localized label for an [`EncodingCategory`].
pub fn encoding_category_label(category: EncodingCategory) -> String {
    match category {
        EncodingCategory::Unicode => t!("labels.encoding_category.unicode").into_owned(),
        EncodingCategory::Japanese => t!("labels.encoding_category.japanese").into_owned(),
        EncodingCategory::ChineseKorean => t!("labels.encoding_category.chinese_korean").into_owned(),
        EncodingCategory::Iso8859 => t!("labels.encoding_category.iso8859").into_owned(),
        EncodingCategory::Windows => t!("labels.encoding_category.windows").into_owned(),
        EncodingCategory::Legacy => t!("labels.encoding_category.legacy").into_owned(),
    }
}

/// Returns the localized name for a [`BookmarkColor`].
pub fn bookmark_color_name(color: BookmarkColor) -> String {
    match color {
        BookmarkColor::Red => t!("labels.bookmark_color.red").into_owned(),
        BookmarkColor::Orange => t!("labels.bookmark_color.orange").into_owned(),
        BookmarkColor::Yellow => t!("labels.bookmark_color.yellow").into_owned(),
        BookmarkColor::Green => t!("labels.bookmark_color.green").into_owned(),
        BookmarkColor::Cyan => t!("labels.bookmark_color.cyan").into_owned(),
        BookmarkColor::Blue => t!("labels.bookmark_color.blue").into_owned(),
        BookmarkColor::Purple => t!("labels.bookmark_color.purple").into_owned(),
        BookmarkColor::Pink => t!("labels.bookmark_color.pink").into_owned(),
        BookmarkColor::Custom { .. } => t!("labels.bookmark_color.custom").into_owned(),
    }
}

/// Returns the localized label for "Only <Color>" bookmark visibility filter items.
pub fn bookmark_color_only_label(color: BookmarkColor) -> String {
    t!("menu.edit.only_color", color = bookmark_color_name(color)).into_owned()
}

/// Returns the localized label for a [`RandomMode`].
pub fn random_mode_label(mode: RandomMode) -> String {
    match mode {
        RandomMode::Pseudo => t!("labels.random_mode.pseudo").into_owned(),
        RandomMode::Cryptographic => t!("labels.random_mode.cryptographic").into_owned(),
    }
}

/// Returns the localized label for a [`HexCase`].
#[allow(dead_code)]
pub fn hex_case_label(hex_case: HexCase) -> String {
    match hex_case {
        HexCase::Lower => t!("labels.hex_case.lower").into_owned(),
        HexCase::Upper => t!("labels.hex_case.upper").into_owned(),
    }
}

/// Returns the localized label for an [`OverwriteDeleteBehavior`].
#[allow(dead_code)]
pub fn overwrite_delete_behavior_label(behavior: OverwriteDeleteBehavior) -> String {
    match behavior {
        OverwriteDeleteBehavior::DeleteBytes => t!("labels.overwrite_delete.delete_bytes").into_owned(),
        OverwriteDeleteBehavior::ZeroFill => t!("labels.overwrite_delete.zero_fill").into_owned(),
    }
}

/// Returns the localized label for a [`ByteColoring`] mode.
#[allow(dead_code)]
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
#[allow(dead_code)]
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
#[allow(dead_code)]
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
#[allow(dead_code)]
pub fn checksum_category_label(category: ChecksumCategory) -> String {
    match category {
        ChecksumCategory::Sums => t!("labels.checksum_category.sums").into_owned(),
        ChecksumCategory::Crc => t!("labels.checksum_category.crc").into_owned(),
        ChecksumCategory::Crypto => t!("labels.checksum_category.crypto").into_owned(),
    }
}

/// Returns the localized label for a [`DiffHtmlScope`].
#[allow(dead_code)]
pub fn diff_html_scope_label(scope: DiffHtmlScope) -> String {
    match scope {
        DiffHtmlScope::Context => t!("labels.diff_html_scope.context").into_owned(),
        DiffHtmlScope::All => t!("labels.diff_html_scope.all").into_owned(),
    }
}

/// Returns the localized label for a [`DiffHtmlLayout`].
#[allow(dead_code)]
pub fn diff_html_layout_label(layout: DiffHtmlLayout) -> String {
    match layout {
        DiffHtmlLayout::SideBySide => t!("labels.diff_html_layout.side_by_side").into_owned(),
        DiffHtmlLayout::Unified => t!("labels.diff_html_layout.unified").into_owned(),
    }
}

/// Returns the localized description for a [`CompressionAlgorithm`].
#[allow(dead_code)]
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
#[allow(dead_code)]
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
#[allow(dead_code)]
pub fn visual_map_color_mode_label(mode: VisualMapColorMode) -> String {
    match mode {
        VisualMapColorMode::Grayscale => t!("labels.visual_map_mode.grayscale").into_owned(),
        VisualMapColorMode::DataCategory => t!("labels.visual_map_mode.data_category").into_owned(),
        VisualMapColorMode::Rainbow => t!("labels.visual_map_mode.rainbow").into_owned(),
        VisualMapColorMode::Entropy => t!("labels.visual_map_mode.entropy").into_owned(),
        VisualMapColorMode::Rgb565 => "RGB565".to_string(),
        VisualMapColorMode::Rgb555 => "RGB555".to_string(),
        VisualMapColorMode::Rgb888 => "RGB888".to_string(),
        VisualMapColorMode::Bgr888 => "BGR888".to_string(),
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
#[allow(dead_code)]
pub fn visual_map_byte_category_label(category: VisualMapByteCategory) -> String {
    match category {
        VisualMapByteCategory::Null => t!("labels.visual_map_category.null_byte").into_owned(),
        VisualMapByteCategory::Control => t!("labels.visual_map_category.control").into_owned(),
        VisualMapByteCategory::Space => t!("labels.visual_map_category.space").into_owned(),
        VisualMapByteCategory::Ascii => t!("labels.visual_map_category.ascii").into_owned(),
        VisualMapByteCategory::Extended => t!("labels.visual_map_category.extended").into_owned(),
    }
}
