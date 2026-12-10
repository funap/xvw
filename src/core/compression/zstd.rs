use super::{
    CompressedStreamMatch, CompressionAlgorithm, CompressionError, CompressionScanResult, MAX_INITIAL_DECOMPRESS_RESERVE, ProbeOutcome,
    STREAM_PREVIEW_SAMPLE_BYTES, is_cancelled,
};
use crate::core::new_file::MAX_BUFFER_SIZE;
use bstr::ByteSlice as _;
use std::ops::Range;
use std::sync::atomic::AtomicBool;
use zstd::stream::raw::{DParameter, Decoder, Operation as _};

/// RFC 8878 Zstandard frame magic number (`0xFD2FB528` in little-endian byte order).
pub const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];

/// Minimum possible compressed byte length for a valid RFC 8878 Zstandard frame:
/// 4-byte magic + 1-byte Frame_Header_Descriptor + 1-byte Window_Descriptor (or 1-byte FCS) + 3-byte Block_Header.
pub const MIN_ZSTD_STREAM_LEN: usize = 9;

/// Maximum uncompressed block size allowed by RFC 8878 Section 3.1.1.2 (128 KiB).
const ZSTD_MAX_BLOCK_SIZE: usize = 128 * 1024;
/// Maximum window log accepted (`2^27 = 128 MiB`), matching libzstd's default safe bound.
const ZSTD_WINDOW_LOG_MAX: u32 = 27;
const ZSTD_WINDOW_SIZE_MAX: u64 = 1u64 << ZSTD_WINDOW_LOG_MAX;

const SCAN_SCRATCH_LEN: usize = 128 * 1024;
const DECOMPRESS_SCRATCH_LEN: usize = 128 * 1024;
const ZSTD_SCAN_CHUNK_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ZstdHeaderCheck {
    TooShort,
    InvalidHeader,
    PresetDictionary,
    OutputLimitExceeded,
    Truncated,
    Valid {
        header_len: usize,
        has_checksum: bool,
        content_size: Option<u64>,
        window_size: Option<u64>,
    },
}

fn inspect_zstd_header(slice: &[u8]) -> ZstdHeaderCheck {
    if slice.len() < MIN_ZSTD_STREAM_LEN {
        return ZstdHeaderCheck::TooShort;
    }
    if slice[..4] != ZSTD_MAGIC {
        return ZstdHeaderCheck::InvalidHeader;
    }

    let fhd = slice[4];
    // Bit 3 of Frame_Header_Descriptor is reserved and must be 0 per RFC 8878 Section 3.1.1.1.1.
    if (fhd & 0x08) != 0 {
        return ZstdHeaderCheck::InvalidHeader;
    }

    let fcs_flag = fhd >> 6;
    let single_segment = (fhd & 0x20) != 0;
    let has_checksum = (fhd & 0x04) != 0;
    let did_flag = fhd & 0x03;

    let window_len = usize::from(!single_segment);
    let did_len = match did_flag {
        0 => 0,
        1 => 1,
        2 => 2,
        _ => 4,
    };
    let fcs_len = match fcs_flag {
        0 => usize::from(single_segment),
        1 => 2,
        2 => 4,
        _ => 8,
    };

    let header_len = 5 + window_len + did_len + fcs_len;
    let min_frame_len = header_len + 3 + if has_checksum { 4 } else { 0 };
    if slice.len() < header_len {
        return ZstdHeaderCheck::Truncated;
    }

    let window_size = if !single_segment {
        let wd = slice[5];
        let window_log = 10 + u32::from(wd >> 3);
        let mantissa = u64::from(wd & 0x07);
        let window_base = 1u64 << window_log;
        let window_add = (window_base >> 3) * mantissa;
        Some(window_base + window_add)
    } else {
        None
    };

    if did_len > 0 {
        let did_start = 5 + window_len;
        let mut dict_id = 0u32;
        for (idx, &byte) in slice[did_start..did_start + did_len].iter().enumerate() {
            dict_id |= u32::from(byte) << (idx * 8);
        }
        // RFC 8878 Section 3.1.1.1.3: a Dictionary_ID value of 0 means no dictionary.
        if dict_id != 0 {
            return ZstdHeaderCheck::PresetDictionary;
        }
    }

    let content_size = if fcs_len > 0 {
        let fcs_start = 5 + window_len + did_len;
        let mut fcs = 0u64;
        for (idx, &byte) in slice[fcs_start..fcs_start + fcs_len].iter().enumerate() {
            fcs |= u64::from(byte) << (idx * 8);
        }
        // RFC 8878 Section 3.1.1.1.4: 2-byte FCS encodes values 256..=65791.
        if fcs_len == 2 {
            fcs += 256;
        }
        if fcs > MAX_BUFFER_SIZE as u64 {
            return ZstdHeaderCheck::OutputLimitExceeded;
        }
        Some(fcs)
    } else {
        None
    };

    if slice.len() < min_frame_len {
        return ZstdHeaderCheck::Truncated;
    }

    ZstdHeaderCheck::Valid {
        header_len,
        has_checksum,
        content_size,
        window_size,
    }
}

#[inline]
fn has_decompressable_zstd_prefix(slice: &[u8]) -> bool {
    let ZstdHeaderCheck::Valid {
        header_len,
        has_checksum,
        content_size,
        window_size,
    } = inspect_zstd_header(slice)
    else {
        return false;
    };

    // Scanner skips empty 0-byte streams, matching zlib behavior.
    if content_size == Some(0) {
        return false;
    }
    if window_size.is_some_and(|size| size > ZSTD_WINDOW_SIZE_MAX) {
        return false;
    }

    let bh = u32::from_le_bytes([slice[header_len], slice[header_len + 1], slice[header_len + 2], 0]);
    let last_block = (bh & 0x01) != 0;
    let block_type = (bh >> 1) & 0b11;
    let block_size = (bh >> 3) as usize;

    // Reserved block type 3 or block size > 128 KiB is always invalid.
    if block_type == 3 || block_size > ZSTD_MAX_BLOCK_SIZE {
        return false;
    }
    // Single empty block produces 0 decompressed bytes, which the scanner skips.
    if last_block && block_size == 0 {
        return false;
    }

    let payload_bytes = match block_type {
        // Raw_Block / Compressed_Block store `block_size` bytes; RLE_Block stores 1 repeated byte.
        0 | 2 => block_size,
        1 => 1,
        _ => return false,
    };

    let min_needed = header_len + 3 + payload_bytes + if has_checksum { 4 } else { 0 };
    slice.len() >= min_needed
}

struct ZstdProbeState {
    decoder: Decoder<'static>,
    scratch: Vec<u8>,
}

impl ZstdProbeState {
    fn new() -> Option<Self> {
        let mut decoder = Decoder::new().ok()?;
        decoder.set_parameter(DParameter::WindowLogMax(ZSTD_WINDOW_LOG_MAX)).ok()?;
        Some(Self {
            decoder,
            scratch: vec![0u8; SCAN_SCRATCH_LEN],
        })
    }
}

/// Finds all complete, non-empty Zstandard frames in `data`.
#[allow(dead_code)]
pub fn find_zstd_streams(data: &[u8]) -> Vec<CompressedStreamMatch> {
    find_zstd_streams_segmented(data, &[], usize::MAX, None).matches
}

/// Finds non-empty Zstandard frames in `data` while capping returned matches at `max_results`.
#[allow(dead_code)]
pub fn find_zstd_streams_limited(data: &[u8], max_results: usize) -> CompressionScanResult {
    find_zstd_streams_segmented(data, &[], max_results, None)
}

/// Finds non-empty Zstandard frames across `ranges` while capping returned matches at `max_results`
/// and honoring optional cooperative cancellation.
///
/// If `ranges` is empty, the entire `data` slice is scanned as one contiguous buffer.
/// When `ranges` are provided, each range is scanned independently so frames cannot falsely span address gaps.
pub fn find_zstd_streams_segmented(data: &[u8], ranges: &[Range<usize>], max_results: usize, cancel: Option<&AtomicBool>) -> CompressionScanResult {
    if max_results == 0 || data.len() < MIN_ZSTD_STREAM_LEN {
        return CompressionScanResult {
            matches: Vec::new(),
            is_truncated: false,
            cancelled: false,
        };
    }

    let scan_limit = if max_results == usize::MAX {
        None
    } else {
        Some(max_results.saturating_add(1))
    };

    let mut matches = Vec::new();
    let mut probe_state: Option<ZstdProbeState> = None;
    let mut cancelled = false;

    let default_range = 0..data.len();
    let effective_ranges = if ranges.is_empty() { std::slice::from_ref(&default_range) } else { ranges };

    for range in effective_ranges {
        let start = range.start.min(data.len());
        let end = range.end.min(data.len());
        if end.saturating_sub(start) < MIN_ZSTD_STREAM_LEN {
            continue;
        }

        if scan_segment(data, start, end, scan_limit, cancel, &mut probe_state, &mut matches) {
            cancelled = true;
            break;
        }

        if let Some(limit) = scan_limit
            && matches.len() >= limit
        {
            break;
        }
    }

    let is_truncated = if !cancelled && max_results != usize::MAX && matches.len() > max_results {
        matches.truncate(max_results);
        true
    } else {
        false
    };

    CompressionScanResult {
        matches,
        is_truncated,
        cancelled,
    }
}

/// Scans `data[start..end]` using chunked SIMD magic search, pushing verified matches into `matches`
/// and returning `true` if cancelled.
fn scan_segment(
    data: &[u8],
    start: usize,
    end: usize,
    scan_limit: Option<usize>,
    cancel: Option<&AtomicBool>,
    probe_state: &mut Option<ZstdProbeState>,
    matches: &mut Vec<CompressedStreamMatch>,
) -> bool {
    let mut cursor = start;
    while cursor + MIN_ZSTD_STREAM_LEN <= end {
        if is_cancelled(cancel) {
            return true;
        }

        let chunk_end = cursor.saturating_add(ZSTD_SCAN_CHUNK_BYTES).min(end);
        let Some(rel) = data[cursor..chunk_end].find(ZSTD_MAGIC) else {
            if chunk_end == end {
                break;
            }
            // Overlap by `ZSTD_MAGIC.len() - 1` bytes so a magic straddling `chunk_end` is never missed.
            cursor = chunk_end.saturating_sub(ZSTD_MAGIC.len() - 1);
            continue;
        };

        let offset = cursor + rel;
        if offset + MIN_ZSTD_STREAM_LEN > end {
            break;
        }

        let slice = &data[offset..end];
        if !has_decompressable_zstd_prefix(slice) {
            cursor = offset + 1;
            continue;
        }

        if probe_state.is_none() {
            *probe_state = ZstdProbeState::new();
        }
        let Some(state) = probe_state.as_mut() else {
            return false;
        };

        match try_probe_zstd_at(offset, slice, state, cancel) {
            ProbeOutcome::Match(matched) => {
                let advance = matched.compressed_len;
                matches.push(matched);
                if let Some(limit) = scan_limit
                    && matches.len() >= limit
                {
                    return false;
                }
                cursor = offset + advance;
            }
            ProbeOutcome::NoMatch => {
                cursor = offset + 1;
            }
            ProbeOutcome::Cancelled => return true,
        }
    }

    false
}

fn try_probe_zstd_at(offset: usize, slice: &[u8], state: &mut ZstdProbeState, cancel: Option<&AtomicBool>) -> ProbeOutcome {
    if state.decoder.reinit().is_err() {
        return ProbeOutcome::NoMatch;
    }

    let mut in_pos = 0usize;
    let mut total_out = 0u64;
    let mut sample = [0u8; STREAM_PREVIEW_SAMPLE_BYTES];
    let mut sample_len = 0usize;

    loop {
        if is_cancelled(cancel) {
            return ProbeOutcome::Cancelled;
        }

        let Ok(status) = state.decoder.run_on_buffers(&slice[in_pos..], &mut state.scratch) else {
            return ProbeOutcome::NoMatch;
        };
        in_pos += status.bytes_read;
        total_out = total_out.saturating_add(status.bytes_written as u64);

        if sample_len < STREAM_PREVIEW_SAMPLE_BYTES && status.bytes_written > 0 {
            let take = status.bytes_written.min(STREAM_PREVIEW_SAMPLE_BYTES - sample_len);
            sample[sample_len..sample_len + take].copy_from_slice(&state.scratch[..take]);
            sample_len += take;
        }

        if total_out > MAX_BUFFER_SIZE as u64 {
            return ProbeOutcome::NoMatch;
        }

        if status.remaining == 0 {
            let Ok(decompressed_len) = usize::try_from(total_out) else {
                return ProbeOutcome::NoMatch;
            };
            if in_pos < MIN_ZSTD_STREAM_LEN || decompressed_len == 0 {
                return ProbeOutcome::NoMatch;
            }
            return ProbeOutcome::Match(CompressedStreamMatch::from_sample(
                CompressionAlgorithm::Zstd,
                offset,
                in_pos,
                decompressed_len,
                &sample[..sample_len],
            ));
        }

        if status.bytes_read == 0 && status.bytes_written == 0 {
            return ProbeOutcome::NoMatch;
        }
    }
}

/// Decompresses the Zstandard frame starting at `offset` in `data`.
///
/// When `max_compressed_len` is `Some(len)`, input is bounded to `[offset..offset + len]`
/// clamped to `data.len()`. Rejects invalid headers, preset dictionary frames,
/// truncated frames, checksum mismatches, and outputs exceeding [`MAX_BUFFER_SIZE`].
#[allow(dead_code)]
pub fn decompress_zstd_at(data: &[u8], offset: usize, max_compressed_len: Option<usize>) -> Result<Vec<u8>, CompressionError> {
    decompress_zstd_at_cancellable(data, offset, max_compressed_len, None, None)
}

/// Decompresses the Zstandard frame starting at `offset` in `data` with an optional output-size hint
/// and cooperative cancellation flag.
pub fn decompress_zstd_at_cancellable(
    data: &[u8],
    offset: usize,
    max_compressed_len: Option<usize>,
    expected_decompressed_len: Option<usize>,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<u8>, CompressionError> {
    if offset >= data.len() {
        return Err(CompressionError::OffsetOutOfBounds { offset, len: data.len() });
    }

    let end = match max_compressed_len {
        Some(len) => offset.saturating_add(len).min(data.len()),
        None => data.len(),
    };
    let slice = &data[offset..end];

    let content_size = match inspect_zstd_header(slice) {
        ZstdHeaderCheck::TooShort => {
            return Err(CompressionError::InputTooShort {
                algorithm: CompressionAlgorithm::Zstd,
            });
        }
        ZstdHeaderCheck::InvalidHeader => {
            return Err(CompressionError::InvalidHeader {
                algorithm: CompressionAlgorithm::Zstd,
                offset,
            });
        }
        ZstdHeaderCheck::PresetDictionary => {
            return Err(CompressionError::PresetDictionaryUnsupported {
                algorithm: CompressionAlgorithm::Zstd,
            });
        }
        ZstdHeaderCheck::OutputLimitExceeded => {
            return Err(CompressionError::OutputLimitExceeded { max_bytes: MAX_BUFFER_SIZE });
        }
        ZstdHeaderCheck::Truncated => {
            return Err(CompressionError::TruncatedStream {
                algorithm: CompressionAlgorithm::Zstd,
            });
        }
        ZstdHeaderCheck::Valid { content_size, .. } => content_size,
    };

    let mut decoder = Decoder::new().map_err(|err| CompressionError::DecompressionFailed {
        algorithm: CompressionAlgorithm::Zstd,
        detail: super::CompressionFailureDetail::Backend(err.to_string()),
    })?;
    decoder
        .set_parameter(DParameter::WindowLogMax(ZSTD_WINDOW_LOG_MAX))
        .map_err(|err| CompressionError::DecompressionFailed {
            algorithm: CompressionAlgorithm::Zstd,
            detail: super::CompressionFailureDetail::Backend(err.to_string()),
        })?;

    let mut scratch = vec![0u8; DECOMPRESS_SCRATCH_LEN];
    let initial_cap = expected_decompressed_len
        .or_else(|| content_size.and_then(|size| usize::try_from(size).ok()))
        .unwrap_or(0)
        .min(MAX_INITIAL_DECOMPRESS_RESERVE)
        .min(MAX_BUFFER_SIZE);
    let mut output = Vec::with_capacity(initial_cap);
    let mut in_pos = 0usize;

    loop {
        if is_cancelled(cancel) {
            return Err(CompressionError::Cancelled {
                algorithm: CompressionAlgorithm::Zstd,
            });
        }

        let status = decoder
            .run_on_buffers(&slice[in_pos..], &mut scratch)
            .map_err(|err| CompressionError::DecompressionFailed {
                algorithm: CompressionAlgorithm::Zstd,
                detail: super::CompressionFailureDetail::Backend(err.to_string()),
            })?;
        in_pos += status.bytes_read;

        output
            .len()
            .checked_add(status.bytes_written)
            .filter(|&len| len <= MAX_BUFFER_SIZE)
            .ok_or(CompressionError::OutputLimitExceeded { max_bytes: MAX_BUFFER_SIZE })?;

        if status.bytes_written > 0 {
            output.extend_from_slice(&scratch[..status.bytes_written]);
        }

        if status.remaining == 0 {
            return Ok(output);
        }

        if status.bytes_read == 0 && status.bytes_written == 0 {
            return Err(CompressionError::TruncatedStream {
                algorithm: CompressionAlgorithm::Zstd,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn compress_zstd(data: &[u8], level: i32, with_checksum: bool, with_content_size: bool) -> Vec<u8> {
        let mut encoder = ::zstd::stream::write::Encoder::new(Vec::new(), level).expect("zstd encoder new");
        encoder.include_checksum(with_checksum).expect("zstd checksum flag");
        encoder.include_contentsize(with_content_size).expect("zstd content size flag");
        if with_content_size {
            encoder.set_pledged_src_size(Some(data.len() as u64)).expect("zstd pledged src size");
        }
        encoder.write_all(data).expect("zstd encode write");
        encoder.finish().expect("zstd encode finish")
    }

    #[test]
    fn validates_zstd_headers_and_prefilter() {
        // Too short
        assert_eq!(inspect_zstd_header(&[0x28, 0xB5, 0x2F, 0xFD, 0x20]), ZstdHeaderCheck::TooShort);

        // Wrong magic (including skippable frame 0x184D2A50)
        assert_eq!(
            inspect_zstd_header(&[0x50, 0x2A, 0x4D, 0x18, 0x04, 0x00, 0x00, 0x00, 0x00]),
            ZstdHeaderCheck::InvalidHeader
        );

        // Reserved FHD bit 3 set (0x08)
        assert_eq!(
            inspect_zstd_header(&[0x28, 0xB5, 0x2F, 0xFD, 0x08, 0x00, 0x01, 0x00, 0x00]),
            ZstdHeaderCheck::InvalidHeader
        );

        // Dictionary_ID = 0 (2-byte DID) is treated as no dictionary per RFC 8878
        assert!(matches!(
            inspect_zstd_header(&[0x28, 0xB5, 0x2F, 0xFD, 0x22, 0x00, 0x00, 0x04, 0x21, 0x00, 0x00, b'A']),
            ZstdHeaderCheck::Valid { header_len: 8, .. }
        ));

        // Non-zero Dictionary_ID -> PresetDictionary
        assert_eq!(
            inspect_zstd_header(&[0x28, 0xB5, 0x2F, 0xFD, 0x21, 0x01, 0x04, 0x21, 0x00, 0x00, b'A']),
            ZstdHeaderCheck::PresetDictionary
        );

        // 2-byte FCS adds 256 per RFC 8878: FHD = 0x60 (fcs_flag=1, single_segment=1), FCS=[0x00, 0x00] => 256
        assert!(matches!(
            inspect_zstd_header(&[0x28, 0xB5, 0x2F, 0xFD, 0x60, 0x00, 0x00, 0x01, 0x00, 0x00]),
            ZstdHeaderCheck::Valid {
                header_len: 7,
                content_size: Some(256),
                ..
            }
        ));

        // 8-byte FCS exceeding MAX_BUFFER_SIZE -> OutputLimitExceeded
        assert_eq!(
            inspect_zstd_header(&[0x28, 0xB5, 0x2F, 0xFD, 0xE0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00]),
            ZstdHeaderCheck::OutputLimitExceeded
        );

        // Prefilter rejects reserved block type 3 (`0b11 << 1 = 0x06`), oversized block (> 128 KiB),
        // empty final block, and missing checksum bytes.
        assert!(!has_decompressable_zstd_prefix(&[0x28, 0xB5, 0x2F, 0xFD, 0x20, 0x04, 0x07, 0x00, 0x00, 0x00]));
        let oversized_bh = ((ZSTD_MAX_BLOCK_SIZE as u32 + 1) << 3) | 0x01;
        let oversized = [
            0x28,
            0xB5,
            0x2F,
            0xFD,
            0x00,
            0x00,
            oversized_bh as u8,
            (oversized_bh >> 8) as u8,
            (oversized_bh >> 16) as u8,
        ];
        assert!(!has_decompressable_zstd_prefix(&oversized));
        assert!(!has_decompressable_zstd_prefix(&[0x28, 0xB5, 0x2F, 0xFD, 0x20, 0x00, 0x01, 0x00, 0x00]));
        // Valid 1-byte Raw block with checksum flag set (0x24), but missing 4-byte checksum trailer
        assert!(!has_decompressable_zstd_prefix(&[0x28, 0xB5, 0x2F, 0xFD, 0x24, 0x01, 0x09, 0x00, 0x00, b'A']));
    }

    #[test]
    fn finds_embedded_and_adjacent_zstd_streams_with_exact_bounds() {
        let payload1 = b"Hello embedded zstd stream number one!";
        let payload2 = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x10";
        let payload3 = b"RLE/Raw short zstd";
        let compressed1 = compress_zstd(payload1, 3, true, true);
        let compressed2 = compress_zstd(payload2, 9, false, false);
        let compressed3 = compress_zstd(payload3, 1, false, true);

        let mut blob = vec![0xDE, 0xAD, 0xBE, 0xEF];
        let offset1 = blob.len();
        blob.extend_from_slice(&compressed1);
        // Back-to-back streams with zero padding between frames, preceded by bogus magic
        let offset2 = blob.len();
        blob.extend_from_slice(&compressed2);
        let offset3 = blob.len();
        blob.extend_from_slice(&compressed3);
        blob.extend_from_slice(&ZSTD_MAGIC);
        blob.extend_from_slice(&[0xFF, 0x00, 0x12, 0x34, 0x56]);

        let matches = find_zstd_streams(&blob);
        assert_eq!(matches.len(), 3);

        assert_eq!(matches[0].algorithm, CompressionAlgorithm::Zstd);
        assert_eq!(matches[0].offset, offset1);
        assert_eq!(matches[0].compressed_len, compressed1.len());
        assert_eq!(matches[0].decompressed_len, payload1.len());
        assert_eq!(matches[0].format_preview(), "Hello embedded zstd stream number one!");

        assert_eq!(matches[1].algorithm, CompressionAlgorithm::Zstd);
        assert_eq!(matches[1].offset, offset2);
        assert_eq!(matches[1].compressed_len, compressed2.len());
        assert_eq!(matches[1].decompressed_len, payload2.len());
        let preview2 = matches[1].format_preview();
        assert!(preview2.starts_with("89 50 4E 47"));
        assert!(preview2.ends_with('…'));

        assert_eq!(matches[2].algorithm, CompressionAlgorithm::Zstd);
        assert_eq!(matches[2].offset, offset3);
        assert_eq!(matches[2].compressed_len, compressed3.len());
        assert_eq!(matches[2].decompressed_len, payload3.len());

        assert_eq!(decompress_zstd_at(&blob, offset1, Some(matches[0].compressed_len)).unwrap(), payload1);
        assert_eq!(decompress_zstd_at(&blob, offset2, None).unwrap(), payload2);
        assert_eq!(decompress_zstd_at(&blob, offset3, Some(matches[2].compressed_len)).unwrap(), payload3);
    }

    #[test]
    fn handles_multi_chunk_streams_and_multiple_compression_levels() {
        // Larger than SCAN_SCRATCH_LEN / DECOMPRESS_SCRATCH_LEN (128 KiB)
        let mut large_payload = Vec::with_capacity(200_000);
        for i in 0..200_000usize {
            large_payload.push(b'A' + ((i * 7 + (i >> 5)) % 26) as u8);
        }

        for level in [1, 3, 9] {
            let compressed = compress_zstd(&large_payload, level, true, true);
            let mut data = vec![0x11, 0x22, 0x33];
            data.extend_from_slice(&compressed);
            data.extend_from_slice(&[0x44, 0x55]);

            let matches = find_zstd_streams(&data);
            assert_eq!(matches.len(), 1, "failed for zstd compression level {level}");
            assert_eq!(matches[0].offset, 3);
            assert_eq!(matches[0].compressed_len, compressed.len());
            assert_eq!(matches[0].decompressed_len, large_payload.len());

            let restored = decompress_zstd_at_cancellable(&data, 3, Some(matches[0].compressed_len), Some(matches[0].decompressed_len), None).unwrap();
            assert_eq!(restored, large_payload);
        }
    }

    #[test]
    fn handles_highly_compressible_streams_exceeding_scratch_buffer() {
        // Highly compressible payload exceeds 128 KiB scratch buffer while occupying tiny compressed input.
        let zero_payload = vec![0u8; 256 * 1024];
        let compressed = compress_zstd(&zero_payload, 3, true, true);
        assert!(compressed.len() < 1024);

        // Case 1: Stream ends cleanly at exact EOF
        let eof_matches = find_zstd_streams(&compressed);
        assert_eq!(eof_matches.len(), 1);
        assert_eq!(eof_matches[0].offset, 0);
        assert_eq!(eof_matches[0].compressed_len, compressed.len());
        assert_eq!(eof_matches[0].decompressed_len, zero_payload.len());
        assert_eq!(decompress_zstd_at(&compressed, 0, Some(compressed.len())).unwrap(), zero_payload);
        assert_eq!(decompress_zstd_at(&compressed, 0, None).unwrap(), zero_payload);

        // Case 2: Preceded by junk magic, followed immediately by another valid frame + bogus trailer
        let trailing_payload = b"stream right after 256 KiB zeros";
        let trailing_compressed = compress_zstd(trailing_payload, 3, true, true);
        let mut blob = vec![0x28, 0xB5, 0x2F, 0xFD, 0x20, 0x01, 0xFF];
        let zero_offset = blob.len();
        blob.extend_from_slice(&compressed);
        let second_offset = blob.len();
        blob.extend_from_slice(&trailing_compressed);
        blob.extend_from_slice(&[0x28, 0xB5, 0x2F, 0xFD, 0x20, 0x05, 0x00]);

        let matches = find_zstd_streams(&blob);
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].offset, zero_offset);
        assert_eq!(matches[0].compressed_len, compressed.len());
        assert_eq!(matches[0].decompressed_len, zero_payload.len());
        let preview0 = matches[0].format_preview();
        assert!(preview0.starts_with("00 00 00 00"));
        assert!(preview0.ends_with('…'));

        assert_eq!(matches[1].offset, second_offset);
        assert_eq!(matches[1].compressed_len, trailing_compressed.len());
        assert_eq!(matches[1].decompressed_len, trailing_payload.len());

        assert_eq!(decompress_zstd_at(&blob, zero_offset, Some(compressed.len())).unwrap(), zero_payload);
        assert_eq!(decompress_zstd_at(&blob, zero_offset, None).unwrap(), zero_payload);
        assert_eq!(decompress_zstd_at(&blob, second_offset, None).unwrap(), trailing_payload);

        // Case 3: Truncating even 1 byte (inside checksum trailer) must still fail
        assert!(find_zstd_streams(&compressed[..compressed.len() - 1]).is_empty());
        assert_eq!(
            decompress_zstd_at(&compressed[..compressed.len() - 1], 0, None),
            Err(CompressionError::TruncatedStream {
                algorithm: CompressionAlgorithm::Zstd
            })
        );
        assert_eq!(
            decompress_zstd_at(&blob, zero_offset, Some(compressed.len() - 1)),
            Err(CompressionError::TruncatedStream {
                algorithm: CompressionAlgorithm::Zstd
            })
        );
    }

    #[test]
    fn finds_magic_straddling_simd_chunk_boundary() {
        let payload = b"boundary straddling zstd stream";
        let compressed = compress_zstd(payload, 3, true, true);

        let boundary_offset = ZSTD_SCAN_CHUNK_BYTES - 2;
        let mut blob = vec![0xAA; boundary_offset];
        blob.extend_from_slice(&compressed);
        blob.extend_from_slice(&[0xBB; 32]);

        let matches = find_zstd_streams(&blob);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].offset, boundary_offset);
        assert_eq!(matches[0].compressed_len, compressed.len());
        assert_eq!(matches[0].decompressed_len, payload.len());
    }

    #[test]
    fn rejects_corrupted_checksum_truncated_skippable_and_dict_frames() {
        let compressed = compress_zstd(b"integrity verified zstd payload", 3, true, true);

        // Corrupted XXH64 checksum byte
        let mut bad_checksum = compressed.clone();
        *bad_checksum.last_mut().unwrap() ^= 0x01;
        assert!(find_zstd_streams(&bad_checksum).is_empty());
        assert!(matches!(
            decompress_zstd_at(&bad_checksum, 0, None),
            Err(CompressionError::DecompressionFailed {
                algorithm: CompressionAlgorithm::Zstd,
                ..
            })
        ));

        // Truncated by 1 byte
        let truncated = &compressed[..compressed.len() - 1];
        assert!(find_zstd_streams(truncated).is_empty());
        assert_eq!(
            decompress_zstd_at(truncated, 0, None),
            Err(CompressionError::TruncatedStream {
                algorithm: CompressionAlgorithm::Zstd
            })
        );

        // Corrupted block payload byte
        let mut bad_block = compressed.clone();
        bad_block[7] ^= 0xFF;
        assert!(find_zstd_streams(&bad_block).is_empty());

        // Skippable frame (`0x184D2A50`, length 4, payload 4 bytes)
        let skippable = [0x50, 0x2A, 0x4D, 0x18, 0x04, 0x00, 0x00, 0x00, 1, 2, 3, 4];
        assert!(find_zstd_streams(&skippable).is_empty());
        assert_eq!(
            decompress_zstd_at(&skippable, 0, None),
            Err(CompressionError::InvalidHeader {
                algorithm: CompressionAlgorithm::Zstd,
                offset: 0
            })
        );

        // Frame header requesting Dictionary_ID = 1 (DID_flag = 1, single_segment = 1 => FHD = 0x21)
        let dict_frame = [0x28, 0xB5, 0x2F, 0xFD, 0x21, 0x01, 0x00, 0x09, 0x00, 0x00, b'A'];
        assert!(find_zstd_streams(&dict_frame).is_empty());
        assert_eq!(
            decompress_zstd_at(&dict_frame, 0, None),
            Err(CompressionError::PresetDictionaryUnsupported {
                algorithm: CompressionAlgorithm::Zstd
            })
        );
    }

    #[test]
    fn skips_empty_zero_byte_zstd_frames_on_scan() {
        let empty = compress_zstd(b"", 3, false, true);
        let one_byte = compress_zstd(b"x", 3, false, true);
        let large = compress_zstd(b"abcdefghij", 3, false, true);

        let mut blob = Vec::new();
        blob.extend_from_slice(&empty);
        let one_off = blob.len();
        blob.extend_from_slice(&one_byte);
        let large_off = blob.len();
        blob.extend_from_slice(&large);

        let matches = find_zstd_streams(&blob);
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].offset, one_off);
        assert_eq!(matches[0].decompressed_len, 1);
        assert_eq!(matches[1].offset, large_off);
        assert_eq!(matches[1].decompressed_len, 10);

        // Direct decompression of the empty frame still succeeds with empty output
        assert_eq!(decompress_zstd_at(&blob, 0, Some(empty.len())).unwrap(), b"");
    }

    #[test]
    fn respects_max_results_exact_count_and_segmented_boundaries() {
        let s1 = compress_zstd(b"segment one", 3, true, true);
        let s2 = compress_zstd(b"segment two", 3, true, true);
        let s3 = compress_zstd(b"segment three", 3, true, true);

        let mut blob = Vec::new();
        blob.extend_from_slice(&s1);
        let off2 = blob.len();
        blob.extend_from_slice(&s2);
        let off3 = blob.len();
        blob.extend_from_slice(&s3);

        // Truncated to 2 when 3 exist
        let limited = find_zstd_streams_limited(&blob, 2);
        assert!(limited.is_truncated);
        assert!(!limited.cancelled);
        assert_eq!(limited.matches.len(), 2);

        // Exact limit match across multiple segments must NOT report `is_truncated = true`
        let split_point = off2 + s2.len() / 2;
        let ranges = vec![0..split_point, split_point..blob.len()];
        let exact = find_zstd_streams_segmented(&blob, &ranges, 2, None);
        assert!(!exact.is_truncated);
        assert_eq!(exact.matches.len(), 2);
        assert_eq!(exact.matches[0].offset, 0);
        assert_eq!(exact.matches[1].offset, off3);

        // Limit = 1 with 1 match in segment 0 and 1 match in segment 1 MUST report `is_truncated = true`
        let cross_seg_truncated = find_zstd_streams_segmented(&blob, &ranges, 1, None);
        assert!(cross_seg_truncated.is_truncated);
        assert_eq!(cross_seg_truncated.matches.len(), 1);
        assert_eq!(cross_seg_truncated.matches[0].offset, 0);
    }

    #[test]
    fn honors_cooperative_cancellation_for_scan_and_decompress() {
        let payload = b"cancellable zstd stream payload";
        let compressed = compress_zstd(payload, 3, true, true);
        let cancel = AtomicBool::new(true);

        let scan = find_zstd_streams_segmented(&compressed, &[], 10, Some(&cancel));
        assert!(scan.cancelled);
        assert!(!scan.is_truncated);
        assert!(scan.matches.is_empty());

        let decomp = decompress_zstd_at_cancellable(&compressed, 0, Some(compressed.len()), Some(payload.len()), Some(&cancel));
        assert_eq!(
            decomp,
            Err(CompressionError::Cancelled {
                algorithm: CompressionAlgorithm::Zstd
            })
        );
    }
}
