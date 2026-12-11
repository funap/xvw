use super::{
    CompressedStreamMatch, CompressionAlgorithm, CompressionError, CompressionScanResult, MAX_INITIAL_DECOMPRESS_RESERVE, ProbeOutcome,
    STREAM_PREVIEW_SAMPLE_BYTES, is_cancelled,
};
use crate::core::new_file::MAX_BUFFER_SIZE;
use bstr::ByteSlice as _;
use flate2::{Crc, Decompress, FlushDecompress, Status};
use std::ops::Range;
use std::sync::atomic::AtomicBool;

/// RFC 1952 Gzip header magic bytes (`ID1 = 0x1F`, `ID2 = 0x8B`).
pub const GZIP_MAGIC: [u8; 2] = [0x1F, 0x8B];

/// Minimum possible byte length for a valid RFC 1952 Gzip member:
/// 10-byte fixed header + 2-byte empty deflate block + 8-byte CRC-32/ISIZE trailer.
pub const MIN_GZIP_STREAM_LEN: usize = 20;

const GZIP_FLG_FHCRC: u8 = 0x02;
const GZIP_FLG_FEXTRA: u8 = 0x04;
const GZIP_FLG_FNAME: u8 = 0x08;
const GZIP_FLG_FCOMMENT: u8 = 0x10;
const GZIP_FLG_RESERVED_MASK: u8 = 0xE0;

const GZIP_DEFLATE_MAGIC: [u8; 3] = [0x1F, 0x8B, 0x08];
const GZIP_TRAILER_LEN: usize = 8;
/// Match `miniz_oxide`'s 32 KiB sliding window dictionary so large streams drain in fewer calls.
const SCAN_SCRATCH_LEN: usize = 32 * 1024;
const GZIP_SCAN_CHUNK_BYTES: usize = 256 * 1024;
/// Minimum compressed bytes for a stored (`BTYPE = 0`) deflate block + 8-byte gzip trailer:
/// 1-byte block header + 4-byte `LEN`/`NLEN` + 8-byte CRC-32/ISIZE trailer.
const MIN_STORED_DEFLATE_WITH_TRAILER_LEN: usize = 13;

/// Returns `true` if `slice` starts with a valid RFC 1952 fixed 10-byte gzip header
/// (`ID1 == 0x1F`, `ID2 == 0x8B`, `CM == 8`, and reserved `FLG` bits 5..7 == 0).
#[inline]
pub const fn is_valid_gzip_header(slice: &[u8]) -> bool {
    slice.len() >= 10 && slice[0] == GZIP_MAGIC[0] && slice[1] == GZIP_MAGIC[1] && slice[2] == 0x08 && (slice[3] & GZIP_FLG_RESERVED_MASK) == 0
}

#[derive(Default)]
struct NulSearchCache {
    entries: [Option<(usize, Option<usize>)>; 2],
    next_slot: usize,
}

impl NulSearchCache {
    fn insert(&mut self, from: usize, nul_pos: Option<usize>) {
        self.entries[self.next_slot] = Some((from, nul_pos));
        self.next_slot = (self.next_slot + 1) % self.entries.len();
    }
}

enum NulSearchResult {
    Found(usize),
    NotFound,
    Cancelled,
}

fn find_nul_cached(data: &[u8], abs_pos: usize, end: usize, cache: &mut NulSearchCache, cancel: Option<&AtomicBool>) -> NulSearchResult {
    for &(cached_from, cached_nul) in cache.entries.iter().flatten() {
        if abs_pos >= cached_from {
            match cached_nul {
                None => return NulSearchResult::NotFound,
                Some(nul_pos) if abs_pos <= nul_pos => return NulSearchResult::Found(nul_pos),
                Some(_) => {}
            }
        }
    }

    let mut scan = abs_pos;
    while scan < end {
        if is_cancelled(cancel) {
            return NulSearchResult::Cancelled;
        }
        let chunk_end = scan.saturating_add(GZIP_SCAN_CHUNK_BYTES).min(end);
        if let Some(rel) = data[scan..chunk_end].find_byte(0) {
            let nul_pos = scan + rel;
            cache.insert(abs_pos, Some(nul_pos));
            return NulSearchResult::Found(nul_pos);
        }
        scan = chunk_end;
    }

    cache.insert(abs_pos, None);
    NulSearchResult::NotFound
}

enum HeaderScanOutcome {
    Valid(usize),
    Invalid,
    Cancelled,
}

fn parse_gzip_header_for_scan(data: &[u8], offset: usize, end: usize, nul_cache: &mut NulSearchCache, cancel: Option<&AtomicBool>) -> HeaderScanOutcome {
    let slice = &data[offset..end];
    if !is_valid_gzip_header(slice) {
        return HeaderScanOutcome::Invalid;
    }

    let flg = slice[3];
    let mut pos = offset + 10;

    // Parse optional header fields in strict RFC 1952 Section 2.3.1 order:
    // FEXTRA -> FNAME -> FCOMMENT -> FHCRC.
    if (flg & GZIP_FLG_FEXTRA) != 0 {
        let Some(xlen_end) = pos.checked_add(2).filter(|&e| e <= end) else {
            return HeaderScanOutcome::Invalid;
        };
        let xlen = u16::from_le_bytes([data[pos], data[pos + 1]]) as usize;
        let Some(extra_end) = xlen_end.checked_add(xlen).filter(|&e| e <= end) else {
            return HeaderScanOutcome::Invalid;
        };
        pos = extra_end;
    }

    if (flg & GZIP_FLG_FNAME) != 0 {
        match find_nul_cached(data, pos, end, nul_cache, cancel) {
            NulSearchResult::Found(nul_pos) => pos = nul_pos + 1,
            NulSearchResult::NotFound => return HeaderScanOutcome::Invalid,
            NulSearchResult::Cancelled => return HeaderScanOutcome::Cancelled,
        }
    }

    if (flg & GZIP_FLG_FCOMMENT) != 0 {
        match find_nul_cached(data, pos, end, nul_cache, cancel) {
            NulSearchResult::Found(nul_pos) => pos = nul_pos + 1,
            NulSearchResult::NotFound => return HeaderScanOutcome::Invalid,
            NulSearchResult::Cancelled => return HeaderScanOutcome::Cancelled,
        }
    }

    if (flg & GZIP_FLG_FHCRC) != 0 {
        let Some(hcrc_end) = pos.checked_add(2).filter(|&e| e <= end) else {
            return HeaderScanOutcome::Invalid;
        };
        let mut hcrc = Crc::new();
        let mut crc_pos = offset;
        while crc_pos < pos {
            if is_cancelled(cancel) {
                return HeaderScanOutcome::Cancelled;
            }
            let chunk_end = crc_pos.saturating_add(GZIP_SCAN_CHUNK_BYTES).min(pos);
            hcrc.update(&data[crc_pos..chunk_end]);
            crc_pos = chunk_end;
        }
        let expected_crc16 = u16::from_le_bytes([data[pos], data[pos + 1]]);
        let actual_crc16 = (hcrc.sum() & 0xFFFF) as u16;
        if actual_crc16 != expected_crc16 {
            return HeaderScanOutcome::Invalid;
        }
        pos = hcrc_end;
    }

    HeaderScanOutcome::Valid(pos - offset)
}

#[inline]
const fn has_decompressable_deflate_prefix(deflate_slice: &[u8]) -> bool {
    if deflate_slice.len() < super::deflate::MIN_RAW_DEFLATE_STREAM_LEN + GZIP_TRAILER_LEN {
        return false;
    }

    let block_hdr = deflate_slice[0];
    let bfinal = block_hdr & 0x01;
    let btype = (block_hdr >> 1) & 0b11;
    match btype {
        // Stored / uncompressed block (RFC 1951 Section 3.2.4): LEN must equal !NLEN and fit with trailer.
        0 => {
            if deflate_slice.len() < MIN_STORED_DEFLATE_WITH_TRAILER_LEN {
                return false;
            }
            let len = u16::from_le_bytes([deflate_slice[1], deflate_slice[2]]);
            let nlen = u16::from_le_bytes([deflate_slice[3], deflate_slice[4]]);
            if len != !nlen {
                return false;
            }
            // Final zero-length stored block produces an empty payload, which we always skip.
            if bfinal == 1 && len == 0 {
                return false;
            }
            deflate_slice.len() >= MIN_STORED_DEFLATE_WITH_TRAILER_LEN + len as usize
        }
        // Fixed Huffman block: always enters the decompressor.
        1 => true,
        // Dynamic Huffman block (RFC 1951 Section 3.2.7): HLIT <= 29 (257..=286), HDIST <= 29 (1..=30).
        2 => {
            let hlit = block_hdr >> 3;
            let hdist = deflate_slice[1] & 0x1F;
            hlit <= 29 && hdist <= 29
        }
        // Reserved `BTYPE == 0b11` is always invalid.
        _ => false,
    }
}

struct GzipProbeState {
    decompress: Decompress,
    scratch: Vec<u8>,
}

impl GzipProbeState {
    fn new() -> Self {
        Self {
            decompress: Decompress::new(false),
            scratch: vec![0u8; SCAN_SCRATCH_LEN],
        }
    }
}

/// Finds all complete, non-empty, CRC-32 & ISIZE verified RFC 1952 Gzip streams in `data`.
#[allow(dead_code)]
pub fn find_gzip_streams(data: &[u8]) -> Vec<CompressedStreamMatch> {
    find_gzip_streams_segmented(data, &[], usize::MAX, None).matches
}

/// Finds non-empty RFC 1952 Gzip streams in `data` while capping returned matches at `max_results`.
#[allow(dead_code)]
pub fn find_gzip_streams_limited(data: &[u8], max_results: usize) -> CompressionScanResult {
    find_gzip_streams_segmented(data, &[], max_results, None)
}

/// Finds non-empty RFC 1952 Gzip streams across `ranges` while capping returned matches at `max_results`
/// and honoring optional cooperative cancellation.
///
/// If `ranges` is empty, the entire `data` slice is scanned as one contiguous buffer.
/// When `ranges` are provided, each range is scanned independently so streams cannot falsely span address gaps.
pub fn find_gzip_streams_segmented(data: &[u8], ranges: &[Range<usize>], max_results: usize, cancel: Option<&AtomicBool>) -> CompressionScanResult {
    if max_results == 0 || data.len() < MIN_GZIP_STREAM_LEN {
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
    let mut probe_state: Option<GzipProbeState> = None;
    let mut cancelled = false;

    let default_range = 0..data.len();
    let effective_ranges = if ranges.is_empty() { std::slice::from_ref(&default_range) } else { ranges };

    for range in effective_ranges {
        let start = range.start.min(data.len());
        let end = range.end.min(data.len());
        if end.saturating_sub(start) < MIN_GZIP_STREAM_LEN {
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
    probe_state: &mut Option<GzipProbeState>,
    matches: &mut Vec<CompressedStreamMatch>,
) -> bool {
    let mut nul_cache = NulSearchCache::default();
    let mut cursor = start;
    while cursor + MIN_GZIP_STREAM_LEN <= end {
        if is_cancelled(cancel) {
            return true;
        }

        let chunk_end = cursor.saturating_add(GZIP_SCAN_CHUNK_BYTES).min(end);
        let Some(rel) = data[cursor..chunk_end].find(GZIP_DEFLATE_MAGIC) else {
            if chunk_end == end {
                break;
            }
            // Overlap by `GZIP_DEFLATE_MAGIC.len() - 1` bytes so a magic straddling `chunk_end` is never missed.
            cursor = chunk_end.saturating_sub(GZIP_DEFLATE_MAGIC.len() - 1);
            continue;
        };

        let offset = cursor + rel;
        if offset + MIN_GZIP_STREAM_LEN > end {
            break;
        }

        let deflate_start = match parse_gzip_header_for_scan(data, offset, end, &mut nul_cache, cancel) {
            HeaderScanOutcome::Valid(start_rel) => start_rel,
            HeaderScanOutcome::Invalid => {
                cursor = offset + 1;
                continue;
            }
            HeaderScanOutcome::Cancelled => return true,
        };

        let slice = &data[offset..end];
        if !has_decompressable_deflate_prefix(&slice[deflate_start..]) {
            cursor = offset + 1;
            continue;
        }

        let state = probe_state.get_or_insert_with(GzipProbeState::new);
        match try_probe_gzip_at(offset, slice, deflate_start, state, cancel) {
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

fn try_probe_gzip_at(offset: usize, slice: &[u8], deflate_start: usize, state: &mut GzipProbeState, cancel: Option<&AtomicBool>) -> ProbeOutcome {
    state.decompress.reset(false);
    let deflate_slice = &slice[deflate_start..];
    let mut in_pos = 0usize;
    let mut crc = Crc::new();
    let mut sample = [0u8; STREAM_PREVIEW_SAMPLE_BYTES];
    let mut sample_len = 0usize;

    loop {
        if is_cancelled(cancel) {
            return ProbeOutcome::Cancelled;
        }

        let before_in = state.decompress.total_in();
        let before_out = state.decompress.total_out();
        let had_input = in_pos < deflate_slice.len();

        // Always stream with `FlushDecompress::None`: `miniz_oxide` returns `MZError::Buf` under
        // `FlushDecompress::Finish` whenever remaining decompressed output exceeds a single scratch
        // slice (e.g. highly-compressible streams >32 KiB), whereas `None` drains cleanly and
        // still emits `Status::StreamEnd` once the final deflate block completes.
        let Ok(status) = state.decompress.decompress(&deflate_slice[in_pos..], &mut state.scratch, FlushDecompress::None) else {
            return ProbeOutcome::NoMatch;
        };
        let consumed = (state.decompress.total_in() - before_in) as usize;
        let produced = (state.decompress.total_out() - before_out) as usize;
        in_pos += consumed;

        if state.decompress.total_out() > MAX_BUFFER_SIZE as u64 {
            return ProbeOutcome::NoMatch;
        }

        if produced > 0 {
            let chunk = &state.scratch[..produced];
            crc.update(chunk);
            if sample_len < STREAM_PREVIEW_SAMPLE_BYTES {
                let take = produced.min(STREAM_PREVIEW_SAMPLE_BYTES - sample_len);
                sample[sample_len..sample_len + take].copy_from_slice(&chunk[..take]);
                sample_len += take;
            }
        }

        match status {
            Status::StreamEnd => {
                let Ok(deflate_consumed) = usize::try_from(state.decompress.total_in()) else {
                    return ProbeOutcome::NoMatch;
                };
                let Ok(decompressed_len) = usize::try_from(state.decompress.total_out()) else {
                    return ProbeOutcome::NoMatch;
                };
                if decompressed_len == 0 {
                    return ProbeOutcome::NoMatch;
                }

                let Some(trailer_start) = deflate_start.checked_add(deflate_consumed) else {
                    return ProbeOutcome::NoMatch;
                };
                let Some(trailer_end) = trailer_start.checked_add(GZIP_TRAILER_LEN).filter(|&e| e <= slice.len()) else {
                    return ProbeOutcome::NoMatch;
                };
                if trailer_end < MIN_GZIP_STREAM_LEN {
                    return ProbeOutcome::NoMatch;
                }

                let expected_crc32 = u32::from_le_bytes([
                    slice[trailer_start],
                    slice[trailer_start + 1],
                    slice[trailer_start + 2],
                    slice[trailer_start + 3],
                ]);
                if crc.sum() != expected_crc32 {
                    return ProbeOutcome::NoMatch;
                }

                let expected_isize = u32::from_le_bytes([
                    slice[trailer_start + 4],
                    slice[trailer_start + 5],
                    slice[trailer_start + 6],
                    slice[trailer_start + 7],
                ]);
                if crc.amount() != expected_isize {
                    return ProbeOutcome::NoMatch;
                }

                return ProbeOutcome::Match(CompressedStreamMatch::from_sample(
                    CompressionAlgorithm::Gzip,
                    offset,
                    trailer_end,
                    decompressed_len,
                    &sample[..sample_len],
                ));
            }
            Status::Ok => {
                if consumed == 0 && produced == 0 {
                    return ProbeOutcome::NoMatch;
                }
            }
            Status::BufError => {
                if !had_input || (consumed == 0 && produced == 0) {
                    return ProbeOutcome::NoMatch;
                }
            }
        }
    }
}

/// Decompresses the RFC 1952 Gzip stream (including optional concatenated members) starting at `offset` in `data`.
#[allow(dead_code)]
pub fn decompress_gzip_at(data: &[u8], offset: usize, max_compressed_len: Option<usize>) -> Result<Vec<u8>, CompressionError> {
    decompress_gzip_at_cancellable(data, offset, max_compressed_len, None, None)
}

/// Decompresses the RFC 1952 Gzip stream starting at `offset` in `data` with an optional
/// output-size hint and cooperative cancellation flag.
pub fn decompress_gzip_at_cancellable(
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

    if slice.len() < MIN_GZIP_STREAM_LEN {
        return Err(CompressionError::InputTooShort {
            algorithm: CompressionAlgorithm::Gzip,
        });
    }
    if !is_valid_gzip_header(slice) {
        return Err(CompressionError::InvalidHeader {
            algorithm: CompressionAlgorithm::Gzip,
            offset,
        });
    }

    let initial_cap = expected_decompressed_len.unwrap_or(0).min(MAX_INITIAL_DECOMPRESS_RESERVE).min(MAX_BUFFER_SIZE);
    let mut output = Vec::with_capacity(initial_cap);
    let mut member_start = 0usize;

    loop {
        if is_cancelled(cancel) {
            return Err(CompressionError::Cancelled {
                algorithm: CompressionAlgorithm::Gzip,
            });
        }

        if slice.len().saturating_sub(member_start) < MIN_GZIP_STREAM_LEN {
            return Err(CompressionError::TruncatedStream {
                algorithm: CompressionAlgorithm::Gzip,
            });
        }

        let flg = slice[member_start + 3];
        let mut pos = member_start + 10;

        // Parse optional header fields in strict RFC 1952 Section 2.3.1 order:
        // FEXTRA -> FNAME -> FCOMMENT -> FHCRC.
        if (flg & GZIP_FLG_FEXTRA) != 0 {
            let Some(xlen_end) = pos.checked_add(2).filter(|&e| e <= slice.len()) else {
                return Err(CompressionError::TruncatedStream {
                    algorithm: CompressionAlgorithm::Gzip,
                });
            };
            let xlen = u16::from_le_bytes([slice[pos], slice[pos + 1]]) as usize;
            pos = xlen_end
                .checked_add(xlen)
                .filter(|&e| e <= slice.len())
                .ok_or(CompressionError::TruncatedStream {
                    algorithm: CompressionAlgorithm::Gzip,
                })?;
        }

        if (flg & GZIP_FLG_FNAME) != 0 {
            let Some(nul_rel) = slice[pos..].find_byte(0) else {
                return Err(CompressionError::TruncatedStream {
                    algorithm: CompressionAlgorithm::Gzip,
                });
            };
            pos += nul_rel + 1;
        }

        if (flg & GZIP_FLG_FCOMMENT) != 0 {
            let Some(nul_rel) = slice[pos..].find_byte(0) else {
                return Err(CompressionError::TruncatedStream {
                    algorithm: CompressionAlgorithm::Gzip,
                });
            };
            pos += nul_rel + 1;
        }

        if (flg & GZIP_FLG_FHCRC) != 0 {
            let Some(hcrc_end) = pos.checked_add(2).filter(|&e| e <= slice.len()) else {
                return Err(CompressionError::TruncatedStream {
                    algorithm: CompressionAlgorithm::Gzip,
                });
            };
            let mut hcrc = Crc::new();
            hcrc.update(&slice[member_start..pos]);
            let expected_crc16 = u16::from_le_bytes([slice[pos], slice[pos + 1]]);
            let actual_crc16 = (hcrc.sum() & 0xFFFF) as u16;
            if actual_crc16 != expected_crc16 {
                return Err(CompressionError::DecompressionFailed {
                    algorithm: CompressionAlgorithm::Gzip,
                    detail: super::CompressionFailureDetail::GzipHeaderCrc16Mismatch {
                        expected: expected_crc16,
                        actual: actual_crc16,
                    },
                });
            }
            pos = hcrc_end;
        }

        if slice.len().saturating_sub(pos) < super::deflate::MIN_RAW_DEFLATE_STREAM_LEN {
            return Err(CompressionError::TruncatedStream {
                algorithm: CompressionAlgorithm::Gzip,
            });
        }

        let mut crc = Crc::new();
        let deflate_consumed =
            super::deflate::decompress_raw_deflate_stream_into(&slice[pos..], CompressionAlgorithm::Gzip, &mut output, |chunk| crc.update(chunk), cancel)?;

        let trailer_start = pos + deflate_consumed;
        let Some(trailer_end) = trailer_start.checked_add(8).filter(|&e| e <= slice.len()) else {
            return Err(CompressionError::TruncatedStream {
                algorithm: CompressionAlgorithm::Gzip,
            });
        };

        let expected_crc32 = u32::from_le_bytes([
            slice[trailer_start],
            slice[trailer_start + 1],
            slice[trailer_start + 2],
            slice[trailer_start + 3],
        ]);
        let actual_crc32 = crc.sum();
        if actual_crc32 != expected_crc32 {
            return Err(CompressionError::DecompressionFailed {
                algorithm: CompressionAlgorithm::Gzip,
                detail: super::CompressionFailureDetail::GzipCrc32Mismatch {
                    expected: expected_crc32,
                    actual: actual_crc32,
                },
            });
        }

        let expected_isize = u32::from_le_bytes([
            slice[trailer_start + 4],
            slice[trailer_start + 5],
            slice[trailer_start + 6],
            slice[trailer_start + 7],
        ]);
        let actual_isize = crc.amount();
        if actual_isize != expected_isize {
            return Err(CompressionError::DecompressionFailed {
                algorithm: CompressionAlgorithm::Gzip,
                detail: super::CompressionFailureDetail::GzipIsizeMismatch {
                    expected: expected_isize,
                    actual: actual_isize,
                },
            });
        }

        member_start = trailer_end;
        if member_start >= slice.len() || !is_valid_gzip_header(&slice[member_start..]) {
            break;
        }
    }

    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, GzBuilder, write::GzEncoder};
    use std::io::Write as _;

    fn compress_gzip(data: &[u8], level: Compression) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), level);
        encoder.write_all(data).expect("gzip encode write");
        encoder.finish().expect("gzip encode finish")
    }

    fn compress_gzip_with_headers(data: &[u8], extra: Option<&[u8]>, filename: Option<&str>, comment: Option<&str>, fhcrc: bool) -> Vec<u8> {
        let mut builder = GzBuilder::new();
        if let Some(extra) = extra {
            builder = builder.extra(extra);
        }
        if let Some(filename) = filename {
            builder = builder.filename(filename);
        }
        if let Some(comment) = comment {
            builder = builder.comment(comment);
        }
        let mut raw = builder.write(Vec::new(), Compression::default());
        raw.write_all(data).expect("gzip builder write");
        let mut encoded = raw.finish().expect("gzip builder finish");
        if fhcrc {
            // Compute where the header ends (right before deflate body) by scanning the fields we just wrote.
            let mut hdr_end = 10usize;
            if let Some(extra) = extra {
                hdr_end += 2 + extra.len();
            }
            if let Some(filename) = filename {
                hdr_end += filename.len() + 1;
            }
            if let Some(comment) = comment {
                hdr_end += comment.len() + 1;
            }
            encoded[3] |= GZIP_FLG_FHCRC;
            let mut hcrc = Crc::new();
            hcrc.update(&encoded[..hdr_end]);
            let crc16 = ((hcrc.sum() & 0xFFFF) as u16).to_le_bytes();
            encoded.splice(hdr_end..hdr_end, crc16);
        }
        encoded
    }

    #[test]
    fn validates_rfc1952_headers() {
        assert!(is_valid_gzip_header(&[0x1F, 0x8B, 0x08, 0x00, 0, 0, 0, 0, 0, 0xFF]));
        assert!(is_valid_gzip_header(&[0x1F, 0x8B, 0x08, 0x1F, 0, 0, 0, 0, 0, 0x03]));

        // Too short
        assert!(!is_valid_gzip_header(&[0x1F, 0x8B, 0x08, 0x00, 0, 0, 0, 0, 0]));
        // Wrong magic
        assert!(!is_valid_gzip_header(&[0x1F, 0x8A, 0x08, 0x00, 0, 0, 0, 0, 0, 0]));
        // Wrong compression method (CM != 8)
        assert!(!is_valid_gzip_header(&[0x1F, 0x8B, 0x09, 0x00, 0, 0, 0, 0, 0, 0]));
        // Reserved FLG bits set
        assert!(!is_valid_gzip_header(&[0x1F, 0x8B, 0x08, 0x20, 0, 0, 0, 0, 0, 0]));
        assert!(!is_valid_gzip_header(&[0x1F, 0x8B, 0x08, 0x80, 0, 0, 0, 0, 0, 0]));
    }

    #[test]
    fn decompresses_all_levels_and_multi_chunk_payloads() {
        let mut large_payload = Vec::with_capacity(50_000);
        for i in 0..50_000usize {
            large_payload.push(b'A' + (i % 26) as u8);
        }

        for level in [Compression::none(), Compression::fast(), Compression::default(), Compression::best()] {
            let compressed = compress_gzip(&large_payload, level);
            let mut blob = vec![0xDE, 0xAD, 0xBE, 0xEF];
            let offset = blob.len();
            blob.extend_from_slice(&compressed);
            blob.extend_from_slice(&[0xCA, 0xFE]);

            let restored = decompress_gzip_at(&blob, offset, Some(compressed.len())).unwrap();
            assert_eq!(restored, large_payload, "failed for compression level {level:?}");

            let restored_unbounded = decompress_gzip_at(&blob, offset, None).unwrap();
            assert_eq!(restored_unbounded, large_payload, "failed unbounded for level {level:?}");
        }
    }

    #[test]
    fn handles_highly_compressible_and_empty_payloads() {
        let zero_payload = vec![0u8; 128 * 1024];
        let compressed = compress_gzip(&zero_payload, Compression::best());
        assert!(compressed.len() < 1024);

        assert_eq!(decompress_gzip_at(&compressed, 0, Some(compressed.len())).unwrap(), zero_payload);
        assert_eq!(decompress_gzip_at(&compressed, 0, None).unwrap(), zero_payload);

        let empty = compress_gzip(b"", Compression::default());
        assert!(empty.len() >= MIN_GZIP_STREAM_LEN);
        assert_eq!(decompress_gzip_at(&empty, 0, Some(empty.len())).unwrap(), b"");
    }

    #[test]
    fn parses_optional_headers_extra_name_comment_and_fhcrc() {
        let payload = b"gzip payload with all optional RFC 1952 headers";
        let gz = compress_gzip_with_headers(payload, Some(b"EX\x01\x02"), Some("sample.bin"), Some("header comment"), true);

        assert_eq!(decompress_gzip_at(&gz, 0, Some(gz.len())).unwrap(), payload);

        // Corrupted FHCRC byte -> DecompressionFailed
        let mut bad_hcrc = gz.clone();
        // Header length: 10 + (2 + 4) + (10 + 1) + (14 + 1) = 42; FHCRC is at [42..44]
        bad_hcrc[42] ^= 0x01;
        assert!(matches!(
            decompress_gzip_at(&bad_hcrc, 0, Some(bad_hcrc.len())),
            Err(CompressionError::DecompressionFailed {
                algorithm: CompressionAlgorithm::Gzip,
                ..
            })
        ));

        // Truncated inside FEXTRA -> TruncatedStream
        let mut truncated_extra = vec![0x1F, 0x8B, 0x08, GZIP_FLG_FEXTRA, 0, 0, 0, 0, 0, 0, 0xFF, 0x00];
        truncated_extra.resize(MIN_GZIP_STREAM_LEN, 0);
        assert_eq!(
            decompress_gzip_at(&truncated_extra, 0, None),
            Err(CompressionError::TruncatedStream {
                algorithm: CompressionAlgorithm::Gzip
            })
        );

        // Truncated inside FNAME (missing NUL terminator) -> TruncatedStream
        let mut truncated_name = vec![0x1F, 0x8B, 0x08, GZIP_FLG_FNAME, 0, 0, 0, 0, 0, 0];
        truncated_name.extend_from_slice(b"unterminated_filename");
        assert_eq!(
            decompress_gzip_at(&truncated_name, 0, None),
            Err(CompressionError::TruncatedStream {
                algorithm: CompressionAlgorithm::Gzip
            })
        );

        // Truncated inside FCOMMENT (missing NUL terminator) -> TruncatedStream
        let mut truncated_comment = vec![0x1F, 0x8B, 0x08, GZIP_FLG_FCOMMENT, 0, 0, 0, 0, 0, 0];
        truncated_comment.extend_from_slice(b"unterminated_comment");
        assert_eq!(
            decompress_gzip_at(&truncated_comment, 0, None),
            Err(CompressionError::TruncatedStream {
                algorithm: CompressionAlgorithm::Gzip
            })
        );
    }

    #[test]
    fn handles_concatenated_members_and_ignores_non_gzip_trailing_bytes() {
        let part1 = b"first gzip member ";
        let part2 = b"second gzip member";
        let gz1 = compress_gzip(part1, Compression::default());
        let gz2 = compress_gzip(part2, Compression::best());

        let mut combined = Vec::new();
        combined.extend_from_slice(&gz1);
        combined.extend_from_slice(&gz2);

        let mut expected = Vec::new();
        expected.extend_from_slice(part1);
        expected.extend_from_slice(part2);

        assert_eq!(decompress_gzip_at(&combined, 0, Some(combined.len())).unwrap(), expected);

        // Trailing non-gzip padding bytes are ignored cleanly once the member finishes
        let mut with_padding = combined.clone();
        with_padding.extend_from_slice(&[0x00, 0x11, 0x22, 0x33, 0x44]);
        assert_eq!(decompress_gzip_at(&with_padding, 0, Some(with_padding.len())).unwrap(), expected);

        // Truncated second member must still fail
        let truncated_second = &combined[..combined.len() - 1];
        assert_eq!(
            decompress_gzip_at(truncated_second, 0, Some(truncated_second.len())),
            Err(CompressionError::TruncatedStream {
                algorithm: CompressionAlgorithm::Gzip
            })
        );
    }

    #[test]
    fn rejects_corrupted_crc_isize_payload_truncated_and_invalid_inputs() {
        let payload = b"integrity verified gzip payload";
        let compressed = compress_gzip(payload, Compression::default());

        // Offset out of bounds
        assert_eq!(
            decompress_gzip_at(&compressed, compressed.len(), None),
            Err(CompressionError::OffsetOutOfBounds {
                offset: compressed.len(),
                len: compressed.len(),
            })
        );

        // Input too short
        assert_eq!(
            decompress_gzip_at(&compressed[..MIN_GZIP_STREAM_LEN - 1], 0, None),
            Err(CompressionError::InputTooShort {
                algorithm: CompressionAlgorithm::Gzip
            })
        );

        // Invalid header
        let mut bad_header = compressed.clone();
        bad_header[1] = 0x00;
        assert_eq!(
            decompress_gzip_at(&bad_header, 0, None),
            Err(CompressionError::InvalidHeader {
                algorithm: CompressionAlgorithm::Gzip,
                offset: 0,
            })
        );

        // Corrupted CRC-32 trailer byte
        let mut bad_crc = compressed.clone();
        bad_crc[compressed.len() - 8] ^= 0x01;
        assert!(matches!(
            decompress_gzip_at(&bad_crc, 0, None),
            Err(CompressionError::DecompressionFailed {
                algorithm: CompressionAlgorithm::Gzip,
                ..
            })
        ));

        // Corrupted ISIZE trailer byte
        let mut bad_isize = compressed.clone();
        bad_isize[compressed.len() - 1] ^= 0x01;
        assert!(matches!(
            decompress_gzip_at(&bad_isize, 0, None),
            Err(CompressionError::DecompressionFailed {
                algorithm: CompressionAlgorithm::Gzip,
                ..
            })
        ));

        // Corrupted deflate payload byte
        let mut bad_deflate = compressed.clone();
        bad_deflate[11] ^= 0xFF;
        assert!(matches!(
            decompress_gzip_at(&bad_deflate, 0, None),
            Err(CompressionError::DecompressionFailed {
                algorithm: CompressionAlgorithm::Gzip,
                ..
            })
        ));

        // Truncated by 1 byte (inside ISIZE trailer)
        assert_eq!(
            decompress_gzip_at(&compressed[..compressed.len() - 1], 0, None),
            Err(CompressionError::TruncatedStream {
                algorithm: CompressionAlgorithm::Gzip
            })
        );
        assert_eq!(
            decompress_gzip_at(&compressed, 0, Some(compressed.len() - 1)),
            Err(CompressionError::TruncatedStream {
                algorithm: CompressionAlgorithm::Gzip
            })
        );
    }

    #[test]
    fn honors_cooperative_cancellation() {
        let payload = b"cancellable gzip stream payload";
        let compressed = compress_gzip(payload, Compression::default());
        let cancel = AtomicBool::new(true);

        let err = decompress_gzip_at_cancellable(&compressed, 0, Some(compressed.len()), Some(payload.len()), Some(&cancel)).unwrap_err();
        assert_eq!(
            err,
            CompressionError::Cancelled {
                algorithm: CompressionAlgorithm::Gzip
            }
        );
    }

    #[test]
    fn prefilter_rejects_invalid_stored_and_dynamic_block_headers() {
        // Too short for deflate + 8-byte trailer
        assert!(!has_decompressable_deflate_prefix(&[0x03, 0x00, 0, 0, 0, 0, 0, 0, 0]));
        // BTYPE=0 with mismatched LEN/NLEN (0x0005 vs 0x0000)
        assert!(!has_decompressable_deflate_prefix(&[
            0x01, 0x05, 0x00, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        ]));
        // BTYPE=0 with BFINAL=1 and LEN=0 (valid empty stream -> skipped)
        assert!(!has_decompressable_deflate_prefix(&[0x01, 0x00, 0x00, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0]));
        // BTYPE=0 with valid LEN=1, NLEN=0xFFFE, and enough trailing bytes
        assert!(has_decompressable_deflate_prefix(&[0x01, 0x01, 0x00, 0xFE, 0xFF, b'A', 0, 0, 0, 0, 0, 0, 0, 0]));
        // BTYPE=0 with valid LEN=10 but truncated slice (< 13 + 10 = 23 bytes)
        assert!(!has_decompressable_deflate_prefix(&[0x01, 0x0A, 0x00, 0xF5, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        // BTYPE=2 with HLIT=30 (0b11110 << 3 | 0b100 = 0xF4) -> invalid (> 29)
        assert!(!has_decompressable_deflate_prefix(&[0xF4, 0x00, 0, 0, 0, 0, 0, 0, 0, 0]));
        // BTYPE=2 with HDIST=30 (0x1E) -> invalid (> 29)
        assert!(!has_decompressable_deflate_prefix(&[0x04, 0x1E, 0, 0, 0, 0, 0, 0, 0, 0]));
        // BTYPE=2 with HLIT=29 and HDIST=29 -> accepted by prefilter
        assert!(has_decompressable_deflate_prefix(&[(29 << 3) | 0b100, 29, 0, 0, 0, 0, 0, 0, 0, 0]));
        // Reserved BTYPE=0b11 -> invalid
        assert!(!has_decompressable_deflate_prefix(&[0x06, 0x00, 0, 0, 0, 0, 0, 0, 0, 0]));
    }

    #[test]
    fn finds_embedded_and_adjacent_gzip_streams_with_exact_bounds() {
        let payload1 = b"Hello embedded gzip stream number one!";
        let payload2 = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x10";
        let compressed1 = compress_gzip(payload1, Compression::default());
        let compressed2 = compress_gzip(payload2, Compression::best());

        let mut blob = vec![0xDE, 0xAD, 0xBE, 0xEF];
        let offset1 = blob.len();
        blob.extend_from_slice(&compressed1);
        // Back-to-back stream with zero padding between members
        let offset2 = blob.len();
        blob.extend_from_slice(&compressed2);
        blob.extend_from_slice(&[0xFF, 0x00, 0x12, 0x34, 0x1F, 0x8B, 0x08, 0x00]);

        let matches = find_gzip_streams(&blob);
        assert_eq!(matches.len(), 2);

        assert_eq!(matches[0].algorithm, CompressionAlgorithm::Gzip);
        assert_eq!(matches[0].offset, offset1);
        assert_eq!(matches[0].compressed_len, compressed1.len());
        assert_eq!(matches[0].decompressed_len, payload1.len());
        assert_eq!(matches[0].format_preview(), "Hello embedded gzip stream number one!");

        assert_eq!(matches[1].algorithm, CompressionAlgorithm::Gzip);
        assert_eq!(matches[1].offset, offset2);
        assert_eq!(matches[1].compressed_len, compressed2.len());
        assert_eq!(matches[1].decompressed_len, payload2.len());
        let preview2 = matches[1].format_preview();
        assert!(preview2.starts_with("89 50 4E 47"));
        assert!(preview2.ends_with('…'));

        assert_eq!(decompress_gzip_at(&blob, offset1, Some(matches[0].compressed_len)).unwrap(), payload1);
        assert_eq!(decompress_gzip_at(&blob, offset2, Some(matches[1].compressed_len)).unwrap(), payload2);
    }

    #[test]
    fn handles_multi_chunk_streams_and_all_compression_levels() {
        // Larger than SCAN_SCRATCH_LEN (32 KiB) and 65535-byte single stored deflate block limit
        let mut large_payload = Vec::with_capacity(70_000);
        for i in 0..70_000usize {
            large_payload.push(b'A' + ((i * 7 + (i >> 5)) % 26) as u8);
        }

        for level in [Compression::none(), Compression::fast(), Compression::default(), Compression::best()] {
            let compressed = compress_gzip(&large_payload, level);
            let mut data = vec![0x11, 0x22, 0x33];
            data.extend_from_slice(&compressed);
            data.extend_from_slice(&[0x44, 0x55]);

            let matches = find_gzip_streams(&data);
            assert_eq!(matches.len(), 1, "failed for compression level {level:?}");
            assert_eq!(matches[0].offset, 3);
            assert_eq!(matches[0].compressed_len, compressed.len());
            assert_eq!(matches[0].decompressed_len, large_payload.len());

            let restored = decompress_gzip_at_cancellable(&data, 3, Some(matches[0].compressed_len), Some(matches[0].decompressed_len), None).unwrap();
            assert_eq!(restored, large_payload);
        }
    }

    #[test]
    fn handles_highly_compressible_streams_exceeding_internal_window() {
        let zero_payload = vec![0u8; 128 * 1024];
        let compressed = compress_gzip(&zero_payload, Compression::best());
        assert!(compressed.len() < 1024);

        // Case 1: Stream ends cleanly at exact EOF (zero trailing bytes)
        let eof_matches = find_gzip_streams(&compressed);
        assert_eq!(eof_matches.len(), 1);
        assert_eq!(eof_matches[0].offset, 0);
        assert_eq!(eof_matches[0].compressed_len, compressed.len());
        assert_eq!(eof_matches[0].decompressed_len, zero_payload.len());
        assert_eq!(decompress_gzip_at(&compressed, 0, Some(compressed.len())).unwrap(), zero_payload);

        // Case 2: Preceded by bogus magic, followed immediately by another valid stream + bogus trailer
        let trailing_payload = b"stream right after 128 KiB zeros";
        let trailing_compressed = compress_gzip(trailing_payload, Compression::default());
        let mut blob = vec![0xAB, 0xCD, 0x1F, 0x8B, 0x08, 0x00];
        let zero_offset = blob.len();
        blob.extend_from_slice(&compressed);
        let second_offset = blob.len();
        blob.extend_from_slice(&trailing_compressed);
        blob.extend_from_slice(&[0xAB, 0xCD, 0x1F, 0x8B, 0x08, 0x00]);

        let matches = find_gzip_streams(&blob);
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

        assert_eq!(decompress_gzip_at(&blob, zero_offset, Some(compressed.len())).unwrap(), zero_payload);
        assert_eq!(
            decompress_gzip_at(&blob, second_offset, Some(trailing_compressed.len())).unwrap(),
            trailing_payload
        );

        // Case 3: Truncating even 1 byte (inside ISIZE trailer after >32 KiB output) must still fail
        assert!(find_gzip_streams(&compressed[..compressed.len() - 1]).is_empty());
    }

    #[test]
    fn scans_streams_with_optional_headers_and_rejects_bad_fhcrc() {
        let payload = b"gzip payload with optional RFC 1952 header fields";
        let valid_with_headers = compress_gzip_with_headers(payload, Some(b"EX\x01\x02"), Some("sample.bin"), Some("header comment"), true);

        // Include repeated zero-free FNAME+FCOMMENT false headers before the valid stream to exercise NulSearchCache
        let mut blob = Vec::new();
        for _ in 0..16 {
            blob.extend_from_slice(&[0x1F, 0x8B, 0x08, GZIP_FLG_FNAME | GZIP_FLG_FCOMMENT, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66]);
            blob.extend_from_slice(b"non_null_terminated_noise");
        }
        let valid_offset = blob.len();
        blob.extend_from_slice(&valid_with_headers);

        // Also append a stream with corrupted FHCRC
        let mut bad_hcrc = valid_with_headers.clone();
        bad_hcrc[42] ^= 0x01;
        blob.extend_from_slice(&bad_hcrc);

        let matches = find_gzip_streams(&blob);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].offset, valid_offset);
        assert_eq!(matches[0].compressed_len, valid_with_headers.len());
        assert_eq!(matches[0].decompressed_len, payload.len());
        assert_eq!(decompress_gzip_at(&blob, valid_offset, Some(matches[0].compressed_len)).unwrap(), payload);
    }

    #[test]
    fn finds_magic_straddling_simd_chunk_boundary() {
        let payload = b"boundary straddling gzip stream";
        let compressed = compress_gzip(payload, Compression::default());

        for offset_from_boundary in [2usize, 1usize] {
            let boundary_offset = GZIP_SCAN_CHUNK_BYTES - offset_from_boundary;
            let mut blob = vec![0xAA; boundary_offset];
            blob.extend_from_slice(&compressed);
            blob.extend_from_slice(&[0xBB; 32]);

            let matches = find_gzip_streams(&blob);
            assert_eq!(matches.len(), 1, "failed for offset_from_boundary={offset_from_boundary}");
            assert_eq!(matches[0].offset, boundary_offset);
            assert_eq!(matches[0].compressed_len, compressed.len());
            assert_eq!(matches[0].decompressed_len, payload.len());
        }
    }

    #[test]
    fn rejects_corrupted_crc_isize_payload_and_truncated_streams_on_scan() {
        let compressed = compress_gzip(b"integrity verified gzip payload", Compression::default());

        // Corrupted CRC-32 trailer byte
        let mut bad_crc = compressed.clone();
        bad_crc[compressed.len() - 8] ^= 0x01;
        assert!(find_gzip_streams(&bad_crc).is_empty());

        // Corrupted ISIZE trailer byte
        let mut bad_isize = compressed.clone();
        bad_isize[compressed.len() - 1] ^= 0x01;
        assert!(find_gzip_streams(&bad_isize).is_empty());

        // Corrupted deflate payload byte
        let mut bad_deflate = compressed.clone();
        bad_deflate[11] ^= 0xFF;
        assert!(find_gzip_streams(&bad_deflate).is_empty());

        // Truncated by 1 byte
        assert!(find_gzip_streams(&compressed[..compressed.len() - 1]).is_empty());
    }

    #[test]
    fn skips_empty_zero_byte_gzip_streams_on_scan() {
        let empty = compress_gzip(b"", Compression::default());
        let one_byte = compress_gzip(b"x", Compression::default());
        let large = compress_gzip(b"abcdefghij", Compression::default());

        let mut blob = Vec::new();
        blob.extend_from_slice(&empty);
        let one_off = blob.len();
        blob.extend_from_slice(&one_byte);
        let large_off = blob.len();
        blob.extend_from_slice(&large);

        let matches = find_gzip_streams(&blob);
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].offset, one_off);
        assert_eq!(matches[0].decompressed_len, 1);
        assert_eq!(matches[1].offset, large_off);
        assert_eq!(matches[1].decompressed_len, 10);
    }

    #[test]
    fn respects_max_results_exact_count_and_segmented_boundaries() {
        let s1 = compress_gzip(b"segment one", Compression::default());
        let s2 = compress_gzip(b"segment two", Compression::default());
        let s3 = compress_gzip(b"segment three", Compression::default());

        let mut blob = Vec::new();
        blob.extend_from_slice(&s1);
        let off2 = blob.len();
        blob.extend_from_slice(&s2);
        let off3 = blob.len();
        blob.extend_from_slice(&s3);

        // Truncated to 2 when 3 exist
        let limited = find_gzip_streams_limited(&blob, 2);
        assert!(limited.is_truncated);
        assert!(!limited.cancelled);
        assert_eq!(limited.matches.len(), 2);

        // Exact limit match across multiple segments must NOT report `is_truncated = true`,
        // and stream `s2` split across the segment gap must NOT match.
        let split_point = off2 + s2.len() / 2;
        let ranges = vec![0..split_point, split_point..blob.len()];
        let exact = find_gzip_streams_segmented(&blob, &ranges, 2, None);
        assert!(!exact.is_truncated);
        assert_eq!(exact.matches.len(), 2);
        assert_eq!(exact.matches[0].offset, 0);
        assert_eq!(exact.matches[1].offset, off3);

        // Limit = 1 with 1 match in segment 0 and 1 match in segment 1 MUST report `is_truncated = true`
        let cross_seg_truncated = find_gzip_streams_segmented(&blob, &ranges, 1, None);
        assert!(cross_seg_truncated.is_truncated);
        assert_eq!(cross_seg_truncated.matches.len(), 1);
        assert_eq!(cross_seg_truncated.matches[0].offset, 0);
    }

    #[test]
    fn honors_cooperative_cancellation_for_scan() {
        let payload = b"cancellable gzip stream payload";
        let compressed = compress_gzip(payload, Compression::default());
        let cancel = AtomicBool::new(true);

        let scan = find_gzip_streams_segmented(&compressed, &[], 10, Some(&cancel));
        assert!(scan.cancelled);
        assert!(!scan.is_truncated);
        assert!(scan.matches.is_empty());
    }
}
