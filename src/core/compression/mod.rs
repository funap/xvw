pub mod base64;
pub mod deflate;
pub mod gzip;
pub mod zlib;
pub mod zstd;

use crate::core::format::HexCase;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fmt::{self, Write as _};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Maximum number of leading decompressed bytes retained per [`CompressedStreamMatch`] for preview generation.
pub const STREAM_PREVIEW_SAMPLE_BYTES: usize = 64;

/// Upper bound on speculative initial output buffer reservation from caller-supplied size hints.
pub(crate) const MAX_INITIAL_DECOMPRESS_RESERVE: usize = 64 * 1024 * 1024;

/// Check cooperative cancellation roughly once per 4 KiB during linear byte scanning.
pub(crate) const CANCEL_CHECK_INTERVAL_MASK: usize = 0x0FFF;

const STREAM_TEXT_PREVIEW_CHARS: usize = 48;
const STREAM_HEX_PREVIEW_BYTES: usize = 16;

/// Supported compression and encoding algorithms for embedded stream scanning and selection decompression.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CompressionAlgorithm {
    #[default]
    Zlib,
    Gzip,
    RawDeflate,
    Zstd,
    Base64,
}

impl CompressionAlgorithm {
    /// All supported compression and decoding algorithms in UI presentation order.
    pub const ALL: [Self; 5] = [Self::Zlib, Self::Gzip, Self::RawDeflate, Self::Zstd, Self::Base64];

    /// Compression algorithms supported by the embedded stream scanner panel.
    pub const SCANNABLE: [Self; 3] = [Self::Zlib, Self::Gzip, Self::Zstd];

    /// Returns `true` if `CompressionPanel` supports embedded stream scanning for this algorithm.
    pub const fn supports_scan(self) -> bool {
        matches!(self, Self::Zlib | Self::Gzip | Self::Zstd)
    }

    /// Display label for UI controls and headings.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Zlib => "Zlib",
            Self::Gzip => "Gzip",
            Self::RawDeflate => "Raw Deflate",
            Self::Zstd => "Zstd",
            Self::Base64 => "Base64",
        }
    }

    /// Lowercase identifier used in virtual filenames and error messages.
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Zlib => "zlib",
            Self::Gzip => "gzip",
            Self::RawDeflate => "deflate",
            Self::Zstd => "zstd",
            Self::Base64 => "base64",
        }
    }

    /// Short tooltip / description for the algorithm.
    pub const fn description(self) -> &'static str {
        match self {
            Self::Zlib => "RFC 1950 zlib / Deflate streams",
            Self::Gzip => "RFC 1952 Gzip streams",
            Self::RawDeflate => "RFC 1951 raw Deflate streams",
            Self::Zstd => "RFC 8878 Zstandard frames",
            Self::Base64 => "RFC 4648 Base64 encoded data",
        }
    }

    /// Descriptive empty-state hint shown while scanning for streams.
    pub const fn scanning_hint(self) -> &'static str {
        match self {
            Self::Zlib => "Searching for valid zlib headers and compressed payloads",
            Self::Gzip => "Searching for valid gzip headers and compressed payloads",
            Self::RawDeflate => "Decompresses RFC 1951 raw deflate byte selections",
            Self::Zstd => "Searching for valid zstd frames and compressed payloads",
            Self::Base64 => "Decodes RFC 4648 Base64 byte selections",
        }
    }
}

/// Errors returned while validating or decompressing an embedded compressed stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompressionError {
    /// The requested start offset lies outside the source buffer.
    OffsetOutOfBounds { offset: usize, len: usize },
    /// The bounded input slice is shorter than the minimum valid stream length.
    InputTooShort { algorithm: CompressionAlgorithm },
    /// The bytes at `offset` do not form a valid stream/frame header for `algorithm`.
    InvalidHeader { algorithm: CompressionAlgorithm, offset: usize },
    /// Streams requiring an external preset dictionary cannot be decoded standalone.
    PresetDictionaryUnsupported { algorithm: CompressionAlgorithm },
    /// The underlying decoder rejected the bitstream or integrity checksum.
    DecompressionFailed { algorithm: CompressionAlgorithm, message: String },
    /// Decompressed output exceeded [`crate::core::new_file::MAX_BUFFER_SIZE`].
    OutputLimitExceeded { max_bytes: usize },
    /// Input ended before reaching the end of the compressed stream and any trailing checksum.
    TruncatedStream { algorithm: CompressionAlgorithm },
    /// Cooperative cancellation was signaled before decompression finished.
    Cancelled { algorithm: CompressionAlgorithm },
}

impl fmt::Display for CompressionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OffsetOutOfBounds { offset, len } => write!(f, "Offset 0x{offset:X} is out of bounds (buffer length {len})"),
            Self::InputTooShort {
                algorithm: CompressionAlgorithm::Base64,
            } => write!(f, "Slice is too short to contain valid base64 data"),
            Self::InputTooShort { algorithm } => write!(f, "Slice is too short to contain a complete {} stream", algorithm.tag()),
            Self::InvalidHeader { algorithm, offset } => write!(f, "Invalid {} header at offset 0x{offset:X}", algorithm.tag()),
            Self::PresetDictionaryUnsupported { algorithm } => match algorithm {
                CompressionAlgorithm::Zlib => write!(f, "Zlib streams with a preset dictionary (FDICT=1) are not supported"),
                CompressionAlgorithm::Zstd => write!(f, "Zstd streams requiring a preset dictionary are not supported"),
                other => write!(f, "{} streams requiring a preset dictionary are not supported", other.label()),
            },
            Self::DecompressionFailed {
                algorithm: CompressionAlgorithm::Base64,
                message,
            } => write!(f, "Base64 decoding error: {message}"),
            Self::DecompressionFailed { algorithm, message } => write!(f, "{} decompression error: {message}", algorithm.label()),
            Self::OutputLimitExceeded { max_bytes } => write!(f, "Decompressed data exceeds maximum buffer limit of {max_bytes} bytes"),
            Self::TruncatedStream { algorithm } => write!(f, "Truncated or incomplete {} stream", algorithm.tag()),
            Self::Cancelled {
                algorithm: CompressionAlgorithm::Base64,
            } => write!(f, "Base64 decoding cancelled"),
            Self::Cancelled { algorithm } => write!(f, "{} decompression cancelled", algorithm.label()),
        }
    }
}

impl std::error::Error for CompressionError {}

/// A validated compressed stream found in a byte buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompressedStreamMatch {
    /// The compression algorithm that matched and decoded this stream.
    pub algorithm: CompressionAlgorithm,
    /// The buffer byte offset at which the compressed stream starts.
    pub offset: usize,
    /// The exact compressed stream/frame byte length.
    pub compressed_len: usize,
    /// The exact uncompressed payload byte length.
    pub decompressed_len: usize,
    sample: [u8; STREAM_PREVIEW_SAMPLE_BYTES],
    sample_len: u8,
}

impl CompressedStreamMatch {
    /// Creates a [`CompressedStreamMatch`] retaining up to [`STREAM_PREVIEW_SAMPLE_BYTES`] of `sample_bytes`.
    pub fn from_sample(algorithm: CompressionAlgorithm, offset: usize, compressed_len: usize, decompressed_len: usize, sample_bytes: &[u8]) -> Self {
        let mut sample = [0u8; STREAM_PREVIEW_SAMPLE_BYTES];
        let copy_len = sample_bytes.len().min(STREAM_PREVIEW_SAMPLE_BYTES);
        sample[..copy_len].copy_from_slice(&sample_bytes[..copy_len]);
        Self {
            algorithm,
            offset,
            compressed_len,
            decompressed_len,
            sample,
            sample_len: copy_len as u8,
        }
    }

    /// Returns the retained prefix of decompressed payload bytes for preview rendering.
    #[inline]
    pub fn preview_sample(&self) -> &[u8] {
        &self.sample[..usize::from(self.sample_len)]
    }

    /// Formats a concise human-readable preview of this stream's decompressed payload.
    pub fn format_preview(&self) -> String {
        format_stream_preview(self.preview_sample(), self.decompressed_len)
    }
}

/// Outcome of scanning a buffer (or segmented ranges) for embedded compressed streams.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompressionScanResult {
    /// Discovered non-empty, integrity-verified streams in ascending offset order.
    pub matches: Vec<CompressedStreamMatch>,
    /// `true` if additional valid streams existed beyond the configured `max_results` limit.
    pub is_truncated: bool,
    /// `true` if scanning terminated early due to cooperative cancellation.
    pub cancelled: bool,
}

#[inline]
pub(crate) fn is_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
}

pub(crate) enum ProbeOutcome {
    Match(CompressedStreamMatch),
    NoMatch,
    Cancelled,
}

/// Finds all complete, non-empty compressed streams for `algorithm` in `data`.
#[allow(dead_code)]
pub fn find_compressed_streams(algorithm: CompressionAlgorithm, data: &[u8]) -> Vec<CompressedStreamMatch> {
    find_compressed_streams_segmented(algorithm, data, &[], usize::MAX, None).matches
}

/// Finds non-empty compressed streams for `algorithm` in `data` while capping returned matches at `max_results`.
#[allow(dead_code)]
pub fn find_compressed_streams_limited(algorithm: CompressionAlgorithm, data: &[u8], max_results: usize) -> CompressionScanResult {
    find_compressed_streams_segmented(algorithm, data, &[], max_results, None)
}

/// Finds non-empty compressed streams for `algorithm` across `ranges` while capping returned matches
/// at `max_results` and honoring optional cooperative cancellation.
pub fn find_compressed_streams_segmented(
    algorithm: CompressionAlgorithm,
    data: &[u8],
    ranges: &[Range<usize>],
    max_results: usize,
    cancel: Option<&AtomicBool>,
) -> CompressionScanResult {
    match algorithm {
        CompressionAlgorithm::Zlib => zlib::find_zlib_streams_segmented(data, ranges, max_results, cancel),
        CompressionAlgorithm::Gzip => gzip::find_gzip_streams_segmented(data, ranges, max_results, cancel),
        CompressionAlgorithm::Zstd => zstd::find_zstd_streams_segmented(data, ranges, max_results, cancel),
        CompressionAlgorithm::RawDeflate | CompressionAlgorithm::Base64 => CompressionScanResult {
            matches: Vec::new(),
            is_truncated: false,
            cancelled: false,
        },
    }
}

/// Decompresses the stream of `algorithm` starting at `offset` in `data`.
#[allow(dead_code)]
pub fn decompress_stream_at(
    algorithm: CompressionAlgorithm,
    data: &[u8],
    offset: usize,
    max_compressed_len: Option<usize>,
) -> Result<Vec<u8>, CompressionError> {
    decompress_stream_at_cancellable(algorithm, data, offset, max_compressed_len, None, None)
}

/// Decompresses the stream of `algorithm` starting at `offset` in `data` with an optional output-size hint
/// and cooperative cancellation flag.
pub fn decompress_stream_at_cancellable(
    algorithm: CompressionAlgorithm,
    data: &[u8],
    offset: usize,
    max_compressed_len: Option<usize>,
    expected_decompressed_len: Option<usize>,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<u8>, CompressionError> {
    match algorithm {
        CompressionAlgorithm::Zlib => zlib::decompress_zlib_at_cancellable(data, offset, max_compressed_len, expected_decompressed_len, cancel),
        CompressionAlgorithm::Gzip => gzip::decompress_gzip_at_cancellable(data, offset, max_compressed_len, expected_decompressed_len, cancel),
        CompressionAlgorithm::RawDeflate => deflate::decompress_raw_deflate_at_cancellable(data, offset, max_compressed_len, expected_decompressed_len, cancel),
        CompressionAlgorithm::Zstd => zstd::decompress_zstd_at_cancellable(data, offset, max_compressed_len, expected_decompressed_len, cancel),
        CompressionAlgorithm::Base64 => base64::decompress_base64_at_cancellable(data, offset, max_compressed_len, expected_decompressed_len, cancel),
    }
}

/// Formats a preview string from a prefix sample of decompressed bytes.
///
/// Renders printable single-line UTF-8 text when the sample is valid printable text
/// containing non-whitespace characters, or uppercase spaced hex bytes for binary payloads.
pub fn format_stream_preview(sample: &[u8], total_decompressed_len: usize) -> String {
    if sample.is_empty() || total_decompressed_len == 0 {
        return String::new();
    }

    let valid_text = match std::str::from_utf8(sample) {
        Ok(s) => Some(s),
        Err(err) => {
            let up_to = err.valid_up_to();
            if err.error_len().is_none() && up_to > 0 {
                std::str::from_utf8(&sample[..up_to]).ok()
            } else {
                None
            }
        }
    };

    if let Some(text) = valid_text
        && !sample.contains(&0)
        && text.chars().all(|ch| !ch.is_control() || matches!(ch, '\n' | '\r' | '\t'))
        && text.chars().any(|ch| !ch.is_whitespace())
    {
        let mut out = String::new();
        let mut emitted_chars = 0usize;
        let mut emitted_bytes = 0usize;
        let mut clipped_chars = false;
        let mut pending_space = false;

        for (byte_idx, ch) in text.char_indices() {
            if matches!(ch, '\n' | '\r' | '\t' | ' ') {
                if !out.is_empty() {
                    pending_space = true;
                }
                emitted_bytes = byte_idx + ch.len_utf8();
                continue;
            }

            if pending_space {
                if emitted_chars >= STREAM_TEXT_PREVIEW_CHARS {
                    clipped_chars = true;
                    break;
                }
                out.push(' ');
                emitted_chars += 1;
                pending_space = false;
            }

            if emitted_chars >= STREAM_TEXT_PREVIEW_CHARS {
                clipped_chars = true;
                break;
            }

            out.push(ch);
            emitted_chars += 1;
            emitted_bytes = byte_idx + ch.len_utf8();
        }

        if !out.is_empty() {
            if clipped_chars || total_decompressed_len > emitted_bytes {
                out.push('…');
            }
            return out;
        }
    }

    let shown = sample.len().min(STREAM_HEX_PREVIEW_BYTES);
    let mut hex = String::with_capacity(shown * 3 + 3);
    for (idx, byte) in sample[..shown].iter().enumerate() {
        if idx > 0 {
            hex.push(' ');
        }
        let _ = write!(&mut hex, "{byte:02X}");
    }
    if total_decompressed_len > shown {
        hex.push('…');
    }
    hex
}

/// Builds a unique virtual path for a newly created decompressed document.
///
/// The filename includes the source file stem, algorithm tag, and stream address (`<stem>_<algo>_0x<addr>.bin`),
/// appending `_2`, `_3`, ... until `exists(&candidate)` returns `false` so existing disk files
/// and open editor tabs are never collided with.
pub fn build_decompressed_document_path_with(
    algorithm: CompressionAlgorithm,
    source_path: &Path,
    address: usize,
    hex_case: HexCase,
    exists: impl Fn(&Path) -> bool,
) -> PathBuf {
    let raw_stem = source_path.file_stem().and_then(|s| s.to_str()).unwrap_or("").trim();
    let tag = algorithm.tag();
    let prefix = if raw_stem.is_empty() { tag.to_string() } else { format!("{raw_stem}_{tag}") };
    let parent = source_path.parent().filter(|p| !p.as_os_str().is_empty());
    let addr_str = hex_case.format_prefixed(address);

    for suffix_idx in 0usize.. {
        let filename = if suffix_idx == 0 {
            format!("{prefix}_{addr_str}.bin")
        } else {
            format!("{prefix}_{addr_str}_{}.bin", suffix_idx + 1)
        };
        let candidate = match parent {
            Some(dir) => dir.join(filename),
            None => PathBuf::from(filename),
        };
        if !exists(&candidate) {
            return candidate;
        }
    }

    unreachable!("unbounded suffix iterator always finds a unique path")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn algorithm_metadata_and_error_display_are_well_formed() {
        assert_eq!(
            CompressionAlgorithm::ALL,
            [
                CompressionAlgorithm::Zlib,
                CompressionAlgorithm::Gzip,
                CompressionAlgorithm::RawDeflate,
                CompressionAlgorithm::Zstd,
                CompressionAlgorithm::Base64,
            ]
        );
        assert_eq!(
            CompressionAlgorithm::SCANNABLE,
            [CompressionAlgorithm::Zlib, CompressionAlgorithm::Gzip, CompressionAlgorithm::Zstd]
        );
        assert!(CompressionAlgorithm::Zlib.supports_scan());
        assert!(CompressionAlgorithm::Gzip.supports_scan());
        assert!(CompressionAlgorithm::Zstd.supports_scan());
        assert!(!CompressionAlgorithm::RawDeflate.supports_scan());
        assert!(!CompressionAlgorithm::Base64.supports_scan());

        assert_eq!(CompressionAlgorithm::default(), CompressionAlgorithm::Zlib);
        assert_eq!(CompressionAlgorithm::Zlib.label(), "Zlib");
        assert_eq!(CompressionAlgorithm::Zlib.tag(), "zlib");
        assert_eq!(CompressionAlgorithm::Gzip.label(), "Gzip");
        assert_eq!(CompressionAlgorithm::Gzip.tag(), "gzip");
        assert_eq!(CompressionAlgorithm::RawDeflate.label(), "Raw Deflate");
        assert_eq!(CompressionAlgorithm::RawDeflate.tag(), "deflate");
        assert_eq!(CompressionAlgorithm::Zstd.label(), "Zstd");
        assert_eq!(CompressionAlgorithm::Zstd.tag(), "zstd");
        assert_eq!(CompressionAlgorithm::Base64.label(), "Base64");
        assert_eq!(CompressionAlgorithm::Base64.tag(), "base64");

        for algo in CompressionAlgorithm::ALL {
            assert!(!algo.description().is_empty());
            assert!(!algo.scanning_hint().is_empty());
            let json = serde_json::to_string(&algo).expect("serialize CompressionAlgorithm");
            let parsed: CompressionAlgorithm = serde_json::from_str(&json).expect("deserialize CompressionAlgorithm");
            assert_eq!(parsed, algo);
        }

        assert_eq!(
            CompressionError::PresetDictionaryUnsupported {
                algorithm: CompressionAlgorithm::Zlib
            }
            .to_string(),
            "Zlib streams with a preset dictionary (FDICT=1) are not supported"
        );
        assert_eq!(
            CompressionError::PresetDictionaryUnsupported {
                algorithm: CompressionAlgorithm::Zstd
            }
            .to_string(),
            "Zstd streams requiring a preset dictionary are not supported"
        );
        assert_eq!(
            CompressionError::InputTooShort {
                algorithm: CompressionAlgorithm::Base64
            }
            .to_string(),
            "Slice is too short to contain valid base64 data"
        );
        assert_eq!(
            CompressionError::DecompressionFailed {
                algorithm: CompressionAlgorithm::Base64,
                message: "invalid base64 length".to_string(),
            }
            .to_string(),
            "Base64 decoding error: invalid base64 length"
        );
        assert_eq!(
            CompressionError::Cancelled {
                algorithm: CompressionAlgorithm::Base64
            }
            .to_string(),
            "Base64 decoding cancelled"
        );
    }

    #[test]
    fn formats_utf8_and_binary_previews_safely() {
        // Multi-byte UTF-8 boundary clipped cleanly inside sample
        let utf8 = "こんにちは世界".as_bytes();
        let preview = format_stream_preview(&utf8[..utf8.len() - 1], 100);
        assert_eq!(preview, "こんにちは世…");

        // Long text clipped at STREAM_TEXT_PREVIEW_CHARS without splitting multi-byte chars
        let long_jp = "あ".repeat(60);
        let jp_preview = format_stream_preview(long_jp.as_bytes(), long_jp.len());
        assert_eq!(jp_preview.chars().count(), STREAM_TEXT_PREVIEW_CHARS + 1);
        assert!(jp_preview.ends_with('…'));

        // Control/whitespace normalization
        let multiline = b"hello\r\n  world\t!";
        assert_eq!(format_stream_preview(multiline, multiline.len()), "hello world !");

        // Pure whitespace falls back to hex so table rows don't look blank
        assert_eq!(format_stream_preview(b"    ", 4), "20 20 20 20");
    }

    #[test]
    fn builds_unique_virtual_decompressed_paths_for_each_algorithm() {
        let mut taken: HashSet<PathBuf> = HashSet::new();
        taken.insert(PathBuf::from("/tmp/firmware_zlib_0x1040.bin"));
        taken.insert(PathBuf::from("/tmp/firmware_zlib_0x1040_2.bin"));

        let next_zlib = build_decompressed_document_path_with(CompressionAlgorithm::Zlib, Path::new("/tmp/firmware.bin"), 0x1040, HexCase::Lower, |p| {
            taken.contains(p)
        });
        assert_eq!(next_zlib, PathBuf::from("/tmp/firmware_zlib_0x1040_3.bin"));

        let next_gzip = build_decompressed_document_path_with(CompressionAlgorithm::Gzip, Path::new("/tmp/firmware.bin"), 0x1040, HexCase::Lower, |_| false);
        assert_eq!(next_gzip, PathBuf::from("/tmp/firmware_gzip_0x1040.bin"));

        let next_deflate =
            build_decompressed_document_path_with(CompressionAlgorithm::RawDeflate, Path::new("/tmp/firmware.bin"), 0x1040, HexCase::Lower, |_| {
                false
            });
        assert_eq!(next_deflate, PathBuf::from("/tmp/firmware_deflate_0x1040.bin"));

        let next_zstd = build_decompressed_document_path_with(CompressionAlgorithm::Zstd, Path::new("/tmp/firmware.bin"), 0x1040, HexCase::Lower, |_| false);
        assert_eq!(next_zstd, PathBuf::from("/tmp/firmware_zstd_0x1040.bin"));

        let next_base64 =
            build_decompressed_document_path_with(CompressionAlgorithm::Base64, Path::new("/tmp/firmware.bin"), 0x1040, HexCase::Lower, |_| false);
        assert_eq!(next_base64, PathBuf::from("/tmp/firmware_base64_0x1040.bin"));

        let upper_zstd = build_decompressed_document_path_with(CompressionAlgorithm::Zstd, Path::new("Untitled-1.bin"), 0x2A, HexCase::Upper, |_| false);
        assert_eq!(upper_zstd, PathBuf::from("Untitled-1_zstd_0x2A.bin"));

        let empty_zlib = build_decompressed_document_path_with(CompressionAlgorithm::Zlib, Path::new(""), 0, HexCase::Lower, |_| false);
        assert_eq!(empty_zlib, PathBuf::from("zlib_0x0.bin"));

        let empty_gzip = build_decompressed_document_path_with(CompressionAlgorithm::Gzip, Path::new(""), 0, HexCase::Lower, |_| false);
        assert_eq!(empty_gzip, PathBuf::from("gzip_0x0.bin"));

        let empty_deflate = build_decompressed_document_path_with(CompressionAlgorithm::RawDeflate, Path::new(""), 0, HexCase::Lower, |_| false);
        assert_eq!(empty_deflate, PathBuf::from("deflate_0x0.bin"));

        let empty_zstd = build_decompressed_document_path_with(CompressionAlgorithm::Zstd, Path::new(""), 0, HexCase::Lower, |_| false);
        assert_eq!(empty_zstd, PathBuf::from("zstd_0x0.bin"));

        let empty_base64 = build_decompressed_document_path_with(CompressionAlgorithm::Base64, Path::new(""), 0, HexCase::Lower, |_| false);
        assert_eq!(empty_base64, PathBuf::from("base64_0x0.bin"));
    }

    #[test]
    fn dispatches_scan_and_decompress_for_all_algorithms() {
        use crate::core::address_map::AddressMap;
        use crate::core::format::export_base64;
        use flate2::{
            Compression,
            write::{DeflateEncoder, GzEncoder, ZlibEncoder},
        };
        use std::io::Write as _;

        let zlib_payload = b"dispatched zlib payload";
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(zlib_payload).unwrap();
        let zlib_bytes = encoder.finish().unwrap();

        let gzip_payload = b"dispatched gzip payload";
        let mut gz_encoder = GzEncoder::new(Vec::new(), Compression::default());
        gz_encoder.write_all(gzip_payload).unwrap();
        let gzip_bytes = gz_encoder.finish().unwrap();

        let deflate_payload = b"dispatched raw deflate payload";
        let mut deflate_encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        deflate_encoder.write_all(deflate_payload).unwrap();
        let deflate_bytes = deflate_encoder.finish().unwrap();

        let zstd_payload = b"dispatched zstd payload";
        let zstd_bytes = ::zstd::encode_all(&zstd_payload[..], 3).unwrap();

        let base64_payload = b"dispatched base64 payload";
        let base64_bytes = export_base64(base64_payload, &AddressMap::default()).into_bytes();

        let mut blob = Vec::new();
        let zlib_off = blob.len();
        blob.extend_from_slice(&zlib_bytes);
        let gzip_off = blob.len();
        blob.extend_from_slice(&gzip_bytes);
        let deflate_off = blob.len();
        blob.extend_from_slice(&deflate_bytes);
        let zstd_off = blob.len();
        blob.extend_from_slice(&zstd_bytes);
        let base64_off = blob.len();
        blob.extend_from_slice(&base64_bytes);

        let zlib_matches = find_compressed_streams(CompressionAlgorithm::Zlib, &blob);
        assert_eq!(zlib_matches.len(), 1);
        assert_eq!(zlib_matches[0].algorithm, CompressionAlgorithm::Zlib);
        assert_eq!(zlib_matches[0].offset, zlib_off);
        assert_eq!(decompress_stream_at(CompressionAlgorithm::Zlib, &blob, zlib_off, None).unwrap(), zlib_payload);

        let gzip_matches = find_compressed_streams(CompressionAlgorithm::Gzip, &blob);
        assert_eq!(gzip_matches.len(), 1);
        assert_eq!(gzip_matches[0].algorithm, CompressionAlgorithm::Gzip);
        assert_eq!(gzip_matches[0].offset, gzip_off);
        assert_eq!(gzip_matches[0].compressed_len, gzip_bytes.len());
        assert_eq!(gzip_matches[0].decompressed_len, gzip_payload.len());
        assert_eq!(
            decompress_stream_at(CompressionAlgorithm::Gzip, &blob, gzip_off, Some(gzip_bytes.len())).unwrap(),
            gzip_payload
        );

        assert!(find_compressed_streams(CompressionAlgorithm::RawDeflate, &blob).is_empty());
        assert_eq!(
            decompress_stream_at(CompressionAlgorithm::RawDeflate, &blob, deflate_off, Some(deflate_bytes.len())).unwrap(),
            deflate_payload
        );

        let zstd_matches = find_compressed_streams(CompressionAlgorithm::Zstd, &blob);
        assert_eq!(zstd_matches.len(), 1);
        assert_eq!(zstd_matches[0].algorithm, CompressionAlgorithm::Zstd);
        assert_eq!(zstd_matches[0].offset, zstd_off);
        assert_eq!(decompress_stream_at(CompressionAlgorithm::Zstd, &blob, zstd_off, None).unwrap(), zstd_payload);

        assert!(find_compressed_streams(CompressionAlgorithm::Base64, &blob).is_empty());
        assert_eq!(
            decompress_stream_at(CompressionAlgorithm::Base64, &blob, base64_off, Some(base64_bytes.len())).unwrap(),
            base64_payload
        );
    }
}
