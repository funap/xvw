use super::{CompressionAlgorithm, CompressionError, MAX_INITIAL_DECOMPRESS_RESERVE, is_cancelled};
use crate::core::new_file::MAX_BUFFER_SIZE;
use flate2::Crc;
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

/// Returns `true` if `slice` starts with a valid RFC 1952 fixed 10-byte gzip header
/// (`ID1 == 0x1F`, `ID2 == 0x8B`, `CM == 8`, and reserved `FLG` bits 5..7 == 0).
#[inline]
pub const fn is_valid_gzip_header(slice: &[u8]) -> bool {
    slice.len() >= 10 && slice[0] == GZIP_MAGIC[0] && slice[1] == GZIP_MAGIC[1] && slice[2] == 0x08 && (slice[3] & GZIP_FLG_RESERVED_MASK) == 0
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
            let Some(nul_rel) = slice[pos..].iter().position(|&b| b == 0) else {
                return Err(CompressionError::TruncatedStream {
                    algorithm: CompressionAlgorithm::Gzip,
                });
            };
            pos += nul_rel + 1;
        }

        if (flg & GZIP_FLG_FCOMMENT) != 0 {
            let Some(nul_rel) = slice[pos..].iter().position(|&b| b == 0) else {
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
                    message: format!("gzip header CRC-16 mismatch: expected 0x{expected_crc16:04X}, got 0x{actual_crc16:04X}"),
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
                message: format!("gzip CRC-32 mismatch: expected 0x{expected_crc32:08X}, got 0x{actual_crc32:08X}"),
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
                message: format!("gzip ISIZE mismatch: expected {expected_isize}, got {actual_isize}"),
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
}
