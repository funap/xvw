use super::{CompressionAlgorithm, CompressionError, MAX_INITIAL_DECOMPRESS_RESERVE, is_cancelled};
use crate::core::new_file::MAX_BUFFER_SIZE;
use flate2::{Decompress, FlushDecompress, Status};
use std::sync::atomic::AtomicBool;

/// Minimum possible compressed byte length for a valid RFC 1951 raw Deflate stream
/// (2-byte empty fixed-Huffman final block `0x03 0x00`).
pub const MIN_RAW_DEFLATE_STREAM_LEN: usize = 2;

/// Match `miniz_oxide`'s 32 KiB sliding window dictionary so large streams drain in fewer calls.
const DECOMPRESS_SCRATCH_LEN: usize = 32 * 1024;

/// Decompresses a raw RFC 1951 Deflate stream starting at the beginning of `slice`, appending output
/// bytes to `output`, invoking `on_chunk` for each produced slice, and returning the exact number of
/// compressed input bytes consumed when the final deflate block ends.
pub(crate) fn decompress_raw_deflate_stream_into(
    slice: &[u8],
    algorithm: CompressionAlgorithm,
    output: &mut Vec<u8>,
    mut on_chunk: impl FnMut(&[u8]),
    cancel: Option<&AtomicBool>,
) -> Result<usize, CompressionError> {
    let mut decompress = Decompress::new(false);
    let mut scratch = vec![0u8; DECOMPRESS_SCRATCH_LEN];
    let mut in_pos = 0usize;

    loop {
        if is_cancelled(cancel) {
            return Err(CompressionError::Cancelled { algorithm });
        }

        let before_in = decompress.total_in();
        let before_out = decompress.total_out();
        let had_input = in_pos < slice.len();

        // Always stream with `FlushDecompress::None`: `miniz_oxide` returns `MZError::Buf` under
        // `FlushDecompress::Finish` whenever remaining decompressed output exceeds a single scratch
        // slice (e.g. highly-compressible streams >32 KiB), whereas `None` drains cleanly and
        // still emits `Status::StreamEnd` once the final deflate block completes.
        let status = decompress
            .decompress(&slice[in_pos..], &mut scratch, FlushDecompress::None)
            .map_err(|err| CompressionError::DecompressionFailed {
                algorithm,
                detail: super::CompressionFailureDetail::Backend(err.to_string()),
            })?;
        let consumed = (decompress.total_in() - before_in) as usize;
        let produced = (decompress.total_out() - before_out) as usize;
        in_pos += consumed;

        output
            .len()
            .checked_add(produced)
            .filter(|&len| len <= MAX_BUFFER_SIZE)
            .ok_or(CompressionError::OutputLimitExceeded { max_bytes: MAX_BUFFER_SIZE })?;

        if produced > 0 {
            let chunk = &scratch[..produced];
            output.extend_from_slice(chunk);
            on_chunk(chunk);
        }

        match status {
            Status::StreamEnd => {
                let total_in = usize::try_from(decompress.total_in()).map_err(|_| CompressionError::DecompressionFailed {
                    algorithm,
                    detail: super::CompressionFailureDetail::StreamLengthOverflow,
                })?;
                return Ok(total_in);
            }
            Status::Ok => {
                if consumed == 0 && produced == 0 {
                    return Err(CompressionError::TruncatedStream { algorithm });
                }
            }
            Status::BufError => {
                if !had_input || (consumed == 0 && produced == 0) {
                    return Err(CompressionError::TruncatedStream { algorithm });
                }
            }
        }
    }
}

/// Decompresses the raw RFC 1951 Deflate stream starting at `offset` in `data`.
#[allow(dead_code)]
pub fn decompress_raw_deflate_at(data: &[u8], offset: usize, max_compressed_len: Option<usize>) -> Result<Vec<u8>, CompressionError> {
    decompress_raw_deflate_at_cancellable(data, offset, max_compressed_len, None, None)
}

/// Decompresses the raw RFC 1951 Deflate stream starting at `offset` in `data` with an optional
/// output-size hint and cooperative cancellation flag.
pub fn decompress_raw_deflate_at_cancellable(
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

    if slice.len() < MIN_RAW_DEFLATE_STREAM_LEN {
        return Err(CompressionError::InputTooShort {
            algorithm: CompressionAlgorithm::RawDeflate,
        });
    }

    let initial_cap = expected_decompressed_len.unwrap_or(0).min(MAX_INITIAL_DECOMPRESS_RESERVE).min(MAX_BUFFER_SIZE);
    let mut output = Vec::with_capacity(initial_cap);
    decompress_raw_deflate_stream_into(slice, CompressionAlgorithm::RawDeflate, &mut output, |_| {}, cancel)?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::DeflateEncoder};
    use std::io::Write as _;

    fn compress_deflate(data: &[u8], level: Compression) -> Vec<u8> {
        let mut encoder = DeflateEncoder::new(Vec::new(), level);
        encoder.write_all(data).expect("deflate encode write");
        encoder.finish().expect("deflate encode finish")
    }

    #[test]
    fn decompresses_all_levels_and_multi_chunk_payloads() {
        let mut large_payload = Vec::with_capacity(50_000);
        for i in 0..50_000usize {
            large_payload.push(b'A' + (i % 26) as u8);
        }

        for level in [Compression::none(), Compression::fast(), Compression::default(), Compression::best()] {
            let compressed = compress_deflate(&large_payload, level);
            let mut blob = vec![0xDE, 0xAD, 0xBE, 0xEF];
            let offset = blob.len();
            blob.extend_from_slice(&compressed);
            blob.extend_from_slice(&[0xCA, 0xFE]);

            let restored = decompress_raw_deflate_at(&blob, offset, Some(compressed.len())).unwrap();
            assert_eq!(restored, large_payload, "failed for compression level {level:?}");

            let restored_unbounded = decompress_raw_deflate_at(&blob, offset, None).unwrap();
            assert_eq!(restored_unbounded, large_payload, "failed unbounded for level {level:?}");
        }
    }

    #[test]
    fn handles_highly_compressible_streams_exceeding_scratch_window() {
        let zero_payload = vec![0u8; 128 * 1024];
        let compressed = compress_deflate(&zero_payload, Compression::best());
        assert!(compressed.len() < 1024);

        // Exact EOF without trailing bytes
        assert_eq!(decompress_raw_deflate_at(&compressed, 0, Some(compressed.len())).unwrap(), zero_payload);
        assert_eq!(decompress_raw_deflate_at(&compressed, 0, None).unwrap(), zero_payload);

        // Preceded and followed by arbitrary junk bytes
        let mut blob = vec![0x11, 0x22, 0x33];
        let offset = blob.len();
        blob.extend_from_slice(&compressed);
        blob.extend_from_slice(&[0x44, 0x55, 0x66]);

        assert_eq!(decompress_raw_deflate_at(&blob, offset, Some(compressed.len())).unwrap(), zero_payload);
        assert_eq!(decompress_raw_deflate_at(&blob, offset, None).unwrap(), zero_payload);
    }

    #[test]
    fn handles_empty_payload() {
        let empty = compress_deflate(b"", Compression::default());
        assert!(empty.len() >= MIN_RAW_DEFLATE_STREAM_LEN);
        assert_eq!(decompress_raw_deflate_at(&empty, 0, Some(empty.len())).unwrap(), b"");
    }

    #[test]
    fn rejects_invalid_truncated_short_and_out_of_bounds_inputs() {
        let compressed = compress_deflate(b"raw deflate error handling test payload", Compression::default());

        // Offset out of bounds
        assert_eq!(
            decompress_raw_deflate_at(&compressed, compressed.len(), None),
            Err(CompressionError::OffsetOutOfBounds {
                offset: compressed.len(),
                len: compressed.len(),
            })
        );

        // Input too short (1 byte)
        assert_eq!(
            decompress_raw_deflate_at(&[0x03], 0, None),
            Err(CompressionError::InputTooShort {
                algorithm: CompressionAlgorithm::RawDeflate
            })
        );
        assert_eq!(
            decompress_raw_deflate_at(&compressed, 0, Some(1)),
            Err(CompressionError::InputTooShort {
                algorithm: CompressionAlgorithm::RawDeflate
            })
        );

        // Truncated by 1 byte
        assert_eq!(
            decompress_raw_deflate_at(&compressed[..compressed.len() - 1], 0, None),
            Err(CompressionError::TruncatedStream {
                algorithm: CompressionAlgorithm::RawDeflate
            })
        );
        assert_eq!(
            decompress_raw_deflate_at(&compressed, 0, Some(compressed.len() - 1)),
            Err(CompressionError::TruncatedStream {
                algorithm: CompressionAlgorithm::RawDeflate
            })
        );

        // Reserved BTYPE=0b11 block header (0x06) -> DecompressionFailed
        assert!(matches!(
            decompress_raw_deflate_at(&[0x06, 0x00, 0x00], 0, None),
            Err(CompressionError::DecompressionFailed {
                algorithm: CompressionAlgorithm::RawDeflate,
                ..
            })
        ));

        // Stored block (BFINAL=1, BTYPE=00) with invalid NLEN != !LEN -> DecompressionFailed on all backends
        assert!(matches!(
            decompress_raw_deflate_at(&[0x01, 0x05, 0x00, 0x00, 0x00], 0, None),
            Err(CompressionError::DecompressionFailed {
                algorithm: CompressionAlgorithm::RawDeflate,
                ..
            })
        ));

        // Dynamic Huffman block (BFINAL=1, BTYPE=10) with corrupted code-length table header
        assert!(matches!(
            decompress_raw_deflate_at(&[0x05, 0xFF, 0xFF, 0xFF, 0xFF], 0, None),
            Err(CompressionError::DecompressionFailed {
                algorithm: CompressionAlgorithm::RawDeflate,
                ..
            })
        ));
    }

    #[test]
    fn honors_cooperative_cancellation() {
        let payload = b"cancellable raw deflate payload";
        let compressed = compress_deflate(payload, Compression::default());
        let cancel = AtomicBool::new(true);

        let err = decompress_raw_deflate_at_cancellable(&compressed, 0, Some(compressed.len()), Some(payload.len()), Some(&cancel)).unwrap_err();
        assert_eq!(
            err,
            CompressionError::Cancelled {
                algorithm: CompressionAlgorithm::RawDeflate
            }
        );
    }
}
