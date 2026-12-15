pub mod base64;
pub mod copy;
pub mod display;
pub mod hex_case;
pub mod intel_hex;
pub mod raw_binary;
pub mod srec;

pub use base64::*;
pub use copy::*;
pub use display::*;
pub use hex_case::*;
pub use intel_hex::*;
pub use raw_binary::*;
pub use srec::*;

use crate::core::address_map::{AddressMap, MemorySegment};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::Path;

/// Formatting options and metadata for exporting Motorola S-Record, Intel HEX, and Base64 files.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HexFormatOptions {
    /// Number of data bytes per record line (0 = format default: 20 / 0x14 for Motorola S-Record, 16 / 0x10 for Intel HEX)
    pub record_data_length: usize,
    /// Explicit address width in bytes (2 = S1, 3 = S2, 4 = S3; 0 = auto-detect)
    pub address_width: usize,
    /// Header string for S0 record (None = no S0 record)
    pub header: Option<String>,
    /// Optional execution entry point address for termination record
    pub entry_point: Option<usize>,
    /// Whether an S5/S6 record count was present
    pub has_count_record: bool,
    /// Preferred line ending (CRLF or LF)
    pub crlf: bool,
}

/// Returns the recommended default file extension ("mot", "hex", "b64", or "bin")
/// based on the current path, address map structure, and preserved format options.
pub fn recommended_extension(current_path: &Path, address_map: &AddressMap, format_options: &HexFormatOptions) -> &'static str {
    let ext = current_path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    let is_mot = matches!(ext.as_str(), "mot" | "srec" | "s19" | "s28" | "s37");
    let is_hex = matches!(ext.as_str(), "hex" | "ihex" | "ihx");
    let is_b64 = matches!(ext.as_str(), "b64" | "base64");

    if is_mot {
        "mot"
    } else if is_hex {
        "hex"
    } else if is_b64 {
        "b64"
    } else if address_map.has_gaps()
        || format_options.address_width > 0
        || format_options.header.is_some()
        || format_options.has_count_record
        || format_options.record_data_length == 20
    {
        "mot"
    } else if format_options.record_data_length > 0 && address_map.base_address() > 0 {
        "hex"
    } else {
        "bin"
    }
}

/// Identifies the file format used when opening or importing a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FileFormat {
    /// Raw binary file (opened without record-format decoding).
    #[default]
    Binary,
    /// Intel HEX file format.
    IntelHex,
    /// Motorola S-Record file format.
    #[serde(alias = "motorola_s19", alias = "motorola_s28", alias = "motorola_s37")]
    MotorolaSrec,
    /// Generic / auto-detected Motorola S-Record or Intel HEX format.
    HexOrMot,
    /// Base64 encoded file format.
    Base64,
}

impl FileFormat {
    /// Returns true if this format represents an imported hex/record format rather than raw binary.
    pub fn is_import(&self) -> bool {
        matches!(self, Self::IntelHex | Self::MotorolaSrec | Self::HexOrMot | Self::Base64)
    }

    /// Attempts to determine the format from a file path or extension.
    pub fn from_path(path: &std::path::Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?;
        if ext.eq_ignore_ascii_case("hex") || ext.eq_ignore_ascii_case("ihex") {
            Some(Self::IntelHex)
        } else if ext.eq_ignore_ascii_case("mot")
            || ext.eq_ignore_ascii_case("srec")
            || ext.eq_ignore_ascii_case("s19")
            || ext.eq_ignore_ascii_case("s28")
            || ext.eq_ignore_ascii_case("s37")
            || ext.eq_ignore_ascii_case("s")
        {
            Some(Self::MotorolaSrec)
        } else if ext.eq_ignore_ascii_case("b64") || ext.eq_ignore_ascii_case("base64") {
            Some(Self::Base64)
        } else if ext.eq_ignore_ascii_case("bin") {
            Some(Self::Binary)
        } else {
            None
        }
    }

    /// Encodes binary data, address map, and format options into bytes for export.
    pub fn encode_bytes(&self, data: &[u8], address_map: &AddressMap, options: &HexFormatOptions) -> Vec<u8> {
        match self {
            Self::MotorolaSrec | Self::HexOrMot => export_motorola_srec(data, address_map, options).into_bytes(),
            Self::IntelHex => export_intel_hex(data, address_map, options).into_bytes(),
            Self::Binary => export_raw_binary(data, address_map, 0x00),
            Self::Base64 => export_base64(data, address_map, options).into_bytes(),
        }
    }

    /// Short badge label for displaying in lists (e.g. Recents).
    pub fn badge_text(&self) -> &'static str {
        match self {
            Self::Binary => "",
            Self::IntelHex => "HEX",
            Self::MotorolaSrec => "SREC",
            Self::HexOrMot => "HEX",
            Self::Base64 => "B64",
        }
    }

    /// Human-readable label describing the format.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Binary => "Binary",
            Self::IntelHex => "Intel HEX",
            Self::MotorolaSrec => "Motorola S-Record",
            Self::HexOrMot => "Motorola S-Record / Intel HEX",
            Self::Base64 => "Base64",
        }
    }
}

impl From<HexFormat> for FileFormat {
    fn from(format: HexFormat) -> Self {
        match format {
            HexFormat::MotorolaS19 | HexFormat::MotorolaS28 | HexFormat::MotorolaS37 => Self::MotorolaSrec,
            HexFormat::IntelHex => Self::IntelHex,
        }
    }
}

/// Identifies the format of the parsed hex/mot file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HexFormat {
    MotorolaS19,
    MotorolaS28,
    MotorolaS37,
    IntelHex,
}

impl HexFormat {
    pub fn label(&self) -> &'static str {
        match self {
            HexFormat::MotorolaS19 => "Motorola S-Record (S19)",
            HexFormat::MotorolaS28 => "Motorola S-Record (S28)",
            HexFormat::MotorolaS37 => "Motorola S-Record (S37)",
            HexFormat::IntelHex => "Intel HEX",
        }
    }
}

/// Result of importing a Motorola S-Record or Intel HEX file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HexImportResult {
    /// Combined contiguous data buffer of all segments
    pub data: Vec<u8>,
    /// Address map containing all memory segments and physical addresses
    pub address_map: AddressMap,
    /// Preserved source record formatting options for round-trip export
    pub format_options: HexFormatOptions,
    /// Format of the imported file
    pub format: HexFormat,
    /// Optional execution start address / entry point
    pub entry_point: Option<usize>,
    /// Optional header string from S0 record
    pub header: Option<String>,
}

/// Error type for parsing S-Record or Intel HEX files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HexImportError {
    EmptyInput,
    InvalidRecordStart { line: usize, char: char },
    InvalidHexDigits { line: usize, content: String },
    LineTooShort { line: usize },
    ChecksumMismatch { line: usize, expected: u8, actual: u8 },
    UnsupportedRecordType { line: usize, record_type: String },
    NoDataRecords,
    UnknownFormat,
    AddressOverflow,
}

impl fmt::Display for HexImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for HexImportError {}

/// Parse a two-character hex slice into a `u8`.
pub(crate) fn parse_hex_byte(s: &str, line_idx: usize) -> Result<u8, HexImportError> {
    u8::from_str_radix(s, 16).map_err(|_| HexImportError::InvalidHexDigits {
        line: line_idx + 1,
        content: s.to_string(),
    })
}

/// Assembles sorted data chunks into contiguous MemorySegments and compact buffer payload.
pub(crate) fn assemble_chunks_into_result(
    mut raw_chunks: Vec<(usize, Vec<u8>)>,
    format: HexFormat,
    entry_point: Option<usize>,
    header: Option<String>,
    format_options: HexFormatOptions,
) -> Result<HexImportResult, HexImportError> {
    // Sort chunks by starting address
    raw_chunks.sort_by_key(|(addr, _)| *addr);

    // Merge contiguous and overlapping chunks into distinct memory segments
    struct MergedBlock {
        address: usize,
        data: Vec<u8>,
    }

    let mut merged_blocks: Vec<MergedBlock> = Vec::new();

    for (chunk_addr, chunk_data) in raw_chunks {
        if let Some(last_byte_offset) = chunk_data.len().checked_sub(1) {
            chunk_addr.checked_add(last_byte_offset).ok_or(HexImportError::AddressOverflow)?;
        }

        if let Some(last) = merged_blocks.last_mut() {
            let offset_in_last = chunk_addr - last.address;
            if offset_in_last <= last.data.len() {
                // Overlap or strictly contiguous without overflowing address addition
                let needed_len = offset_in_last.checked_add(chunk_data.len()).ok_or(HexImportError::AddressOverflow)?;
                if needed_len > last.data.len() {
                    last.data.resize(needed_len, 0xFF);
                }
                last.data[offset_in_last..needed_len].copy_from_slice(&chunk_data);
                continue;
            }
        }
        merged_blocks.push(MergedBlock {
            address: chunk_addr,
            data: chunk_data,
        });
    }

    if merged_blocks.is_empty() {
        return Err(HexImportError::NoDataRecords);
    }

    let total_bytes = merged_blocks
        .iter()
        .try_fold(0usize, |acc, b| acc.checked_add(b.data.len()))
        .ok_or(HexImportError::AddressOverflow)?;
    let mut combined_data = Vec::with_capacity(total_bytes);
    let mut segments = Vec::with_capacity(merged_blocks.len());

    let mut current_buffer_offset = 0usize;
    for block in merged_blocks {
        let len = block.data.len();
        segments.push(MemorySegment {
            buffer_offset: current_buffer_offset,
            address: block.address,
            length: len,
        });
        combined_data.extend_from_slice(&block.data);
        current_buffer_offset = current_buffer_offset.checked_add(len).ok_or(HexImportError::AddressOverflow)?;
    }

    Ok(HexImportResult {
        data: combined_data,
        address_map: AddressMap::from_segments(segments),
        format_options,
        format,
        entry_point,
        header,
    })
}

/// Automatically detects format (Motorola S-Record or Intel HEX) and parses the input.
pub fn parse_hex_or_mot(content: &str) -> Result<HexImportResult, HexImportError> {
    let first_non_empty_line = content.lines().map(|l| l.trim()).find(|l| !l.is_empty());
    match first_non_empty_line {
        Some(line) => {
            if line.starts_with('S') || line.starts_with('s') {
                parse_motorola_srec(content)
            } else if line.starts_with(':') {
                parse_intel_hex(content)
            } else {
                Err(HexImportError::UnknownFormat)
            }
        }
        None => Err(HexImportError::EmptyInput),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_file_format_properties() {
        assert!(!FileFormat::Binary.is_import());
        assert!(FileFormat::IntelHex.is_import());
        assert!(FileFormat::MotorolaSrec.is_import());
        assert!(FileFormat::HexOrMot.is_import());
        assert!(FileFormat::Base64.is_import());

        assert_eq!(FileFormat::Binary.badge_text(), "");
        assert_eq!(FileFormat::IntelHex.badge_text(), "HEX");
        assert_eq!(FileFormat::MotorolaSrec.badge_text(), "SREC");
        assert_eq!(FileFormat::HexOrMot.badge_text(), "HEX");
        assert_eq!(FileFormat::Base64.badge_text(), "B64");

        assert_eq!(FileFormat::Base64.label(), "Base64");
    }

    #[test]
    fn test_file_format_serde() {
        let json = serde_json::to_string(&FileFormat::Base64).unwrap();
        assert_eq!(json, "\"base64\"");
        let deserialized: FileFormat = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, FileFormat::Base64);
    }

    #[test]
    fn test_recommended_extension() {
        let default_map = AddressMap::default();
        let default_opts = HexFormatOptions::default();
        assert_eq!(default_opts.record_data_length, 0);
        assert_eq!(recommended_extension(Path::new("firmware.dat"), &default_map, &default_opts), "bin");
        assert_eq!(recommended_extension(Path::new("Untitled"), &default_map, &default_opts), "bin");
        assert_eq!(
            recommended_extension(Path::new("dump.dat"), &AddressMap::single_segment(0x1000, 100), &default_opts),
            "bin"
        );

        assert_eq!(recommended_extension(Path::new("image.hex"), &default_map, &default_opts), "hex");
        assert_eq!(recommended_extension(Path::new("image.mot"), &default_map, &default_opts), "mot");
        assert_eq!(recommended_extension(Path::new("image.b64"), &default_map, &default_opts), "b64");

        let srec_map = AddressMap::from_segments(vec![MemorySegment {
            buffer_offset: 0,
            address: 0x1000,
            length: 20,
        }]);
        let srec_opts = HexFormatOptions {
            record_data_length: 20,
            address_width: 2,
            ..Default::default()
        };
        assert_eq!(recommended_extension(Path::new("image.dat"), &srec_map, &srec_opts), "mot");

        let hex_map = AddressMap::from_segments(vec![MemorySegment {
            buffer_offset: 0,
            address: 0x0800_0000,
            length: 16,
        }]);
        let hex_opts = HexFormatOptions {
            record_data_length: 16,
            address_width: 0,
            ..Default::default()
        };
        assert_eq!(recommended_extension(Path::new("image.dat"), &hex_map, &hex_opts), "hex");
    }

    #[test]
    fn test_assemble_chunks_overflow_protection() {
        // Chunk extending past usize::MAX must error cleanly instead of overflowing.
        let overflow_chunks = vec![(usize::MAX - 1, vec![0x01, 0x02, 0x03])];
        let err = assemble_chunks_into_result(overflow_chunks, HexFormat::IntelHex, None, None, HexFormatOptions::default()).unwrap_err();
        assert_eq!(err, HexImportError::AddressOverflow);

        // Exact inclusive end byte at usize::MAX is valid.
        let max_end_chunks = vec![(usize::MAX - 3, vec![0xAA, 0xBB, 0xCC, 0xDD])];
        let ok = assemble_chunks_into_result(max_end_chunks, HexFormat::IntelHex, None, None, HexFormatOptions::default())
            .expect("exact usize::MAX end byte is valid");
        assert_eq!(ok.data, vec![0xAA, 0xBB, 0xCC, 0xDD]);
        assert_eq!(ok.address_map.segments.len(), 1);
        assert_eq!(ok.address_map.segments[0].address, usize::MAX - 3);
        assert_eq!(ok.address_map.segments[0].length, 4);

        // Adjacent chunks ending at usize::MAX merge without addition overflow.
        let contiguous_max = vec![(usize::MAX - 3, vec![0x01, 0x02]), (usize::MAX - 1, vec![0x03, 0x04])];
        let merged = assemble_chunks_into_result(contiguous_max, HexFormat::IntelHex, None, None, HexFormatOptions::default())
            .expect("contiguous chunks to usize::MAX merge");
        assert_eq!(merged.data, vec![0x01, 0x02, 0x03, 0x04]);
        assert_eq!(merged.address_map.segments.len(), 1);
        assert_eq!(merged.address_map.segments[0].length, 4);
    }

    #[test]
    fn test_parse_hex_or_mot_dispatch() {
        let srec = "S0030000FC\nS107100001020304DE\nS9030000FC\n";
        let res = parse_hex_or_mot(srec).expect("srec dispatch");
        assert_eq!(res.format, HexFormat::MotorolaS19);

        let ihex = ":0400000001020304F2\n:00000001FF\n";
        let res2 = parse_hex_or_mot(ihex).expect("ihex dispatch");
        assert_eq!(res2.format, HexFormat::IntelHex);

        assert_eq!(parse_hex_or_mot("").unwrap_err(), HexImportError::EmptyInput);
        assert_eq!(parse_hex_or_mot("INVALID").unwrap_err(), HexImportError::UnknownFormat);
    }
}
