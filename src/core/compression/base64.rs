use super::{CANCEL_CHECK_INTERVAL_MASK, CompressionAlgorithm, CompressionError, MAX_INITIAL_DECOMPRESS_RESERVE, is_cancelled};
use crate::core::new_file::MAX_BUFFER_SIZE;
use std::sync::atomic::AtomicBool;

/// Minimum possible encoded byte length for a valid Base64 sequence
/// (2 unpadded symbols representing 1 decoded byte, e.g. `Zg`).
pub const MIN_BASE64_STREAM_LEN: usize = 2;

#[inline]
const fn decode_base64_byte(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

/// Decodes the RFC 4648 Base64 byte sequence starting at `offset` in `data`.
#[allow(dead_code)]
pub fn decompress_base64_at(data: &[u8], offset: usize, max_compressed_len: Option<usize>) -> Result<Vec<u8>, CompressionError> {
    decompress_base64_at_cancellable(data, offset, max_compressed_len, None, None)
}

/// Decodes the RFC 4648 Base64 byte sequence starting at `offset` in `data` with an optional
/// output-size hint and cooperative cancellation flag.
///
/// Supports both standard (`+`, `/`) and URL-safe (`-`, `_`) alphabets, optional ASCII whitespace
/// and line wrapping, and both padded (`=`) and unpadded inputs.
pub fn decompress_base64_at_cancellable(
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

    if slice.len() < MIN_BASE64_STREAM_LEN {
        return Err(CompressionError::InputTooShort {
            algorithm: CompressionAlgorithm::Base64,
        });
    }

    decompress_base64_slice_with_limit(slice, expected_decompressed_len, MAX_BUFFER_SIZE, cancel)
}

fn decompress_base64_slice_with_limit(
    slice: &[u8],
    expected_decompressed_len: Option<usize>,
    max_output_bytes: usize,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<u8>, CompressionError> {
    let initial_cap = expected_decompressed_len
        .unwrap_or_else(|| (slice.len() / 4).saturating_mul(3).saturating_add(2))
        .min(MAX_INITIAL_DECOMPRESS_RESERVE)
        .min(max_output_bytes);
    let mut output = Vec::with_capacity(initial_cap);

    let mut quantum = [0u8; 4];
    let mut quantum_len = 0usize;
    let mut total_data_symbols = 0usize;
    let mut padding_count = 0usize;
    let mut seen_padding = false;

    for (rel_idx, &byte) in slice.iter().enumerate() {
        if (rel_idx & CANCEL_CHECK_INTERVAL_MASK) == 0 && is_cancelled(cancel) {
            return Err(CompressionError::Cancelled {
                algorithm: CompressionAlgorithm::Base64,
            });
        }

        if byte.is_ascii_whitespace() {
            continue;
        }

        if byte == b'=' {
            seen_padding = true;
            padding_count += 1;
            if padding_count > 2 {
                return Err(CompressionError::DecompressionFailed {
                    algorithm: CompressionAlgorithm::Base64,
                    detail: super::CompressionFailureDetail::Base64InvalidPadding,
                });
            }
            continue;
        }

        if seen_padding {
            return Err(CompressionError::DecompressionFailed {
                algorithm: CompressionAlgorithm::Base64,
                detail: super::CompressionFailureDetail::Base64UnexpectedAfterPadding,
            });
        }

        let Some(val) = decode_base64_byte(byte) else {
            return Err(CompressionError::DecompressionFailed {
                algorithm: CompressionAlgorithm::Base64,
                detail: super::CompressionFailureDetail::Base64InvalidByte { byte, offset: rel_idx },
            });
        };

        quantum[quantum_len] = val;
        quantum_len += 1;
        total_data_symbols += 1;

        if quantum_len == 4 {
            output
                .len()
                .checked_add(3)
                .filter(|&len| len <= max_output_bytes)
                .ok_or(CompressionError::OutputLimitExceeded { max_bytes: max_output_bytes })?;
            output.push((quantum[0] << 2) | (quantum[1] >> 4));
            output.push(((quantum[1] & 0x0F) << 4) | (quantum[2] >> 2));
            output.push(((quantum[2] & 0x03) << 6) | quantum[3]);
            quantum_len = 0;
        }
    }

    if total_data_symbols == 0 && padding_count == 0 {
        return Err(CompressionError::DecompressionFailed {
            algorithm: CompressionAlgorithm::Base64,
            detail: super::CompressionFailureDetail::Base64EmptyInput,
        });
    }

    if padding_count > 0 && quantum_len + padding_count != 4 {
        return Err(CompressionError::DecompressionFailed {
            algorithm: CompressionAlgorithm::Base64,
            detail: super::CompressionFailureDetail::Base64InvalidPadding,
        });
    }

    match quantum_len {
        0 => {}
        1 => {
            return Err(CompressionError::DecompressionFailed {
                algorithm: CompressionAlgorithm::Base64,
                detail: super::CompressionFailureDetail::Base64InvalidLength,
            });
        }
        2 => {
            output
                .len()
                .checked_add(1)
                .filter(|&len| len <= max_output_bytes)
                .ok_or(CompressionError::OutputLimitExceeded { max_bytes: max_output_bytes })?;
            output.push((quantum[0] << 2) | (quantum[1] >> 4));
        }
        3 => {
            output
                .len()
                .checked_add(2)
                .filter(|&len| len <= max_output_bytes)
                .ok_or(CompressionError::OutputLimitExceeded { max_bytes: max_output_bytes })?;
            output.push((quantum[0] << 2) | (quantum[1] >> 4));
            output.push(((quantum[1] & 0x0F) << 4) | (quantum[2] >> 2));
        }
        _ => unreachable!("quantum_len is always 0..=3"),
    }

    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::address_map::AddressMap;
    use crate::core::format::export_base64;

    #[test]
    fn decodes_rfc_4648_padded_and_unpadded_vectors() {
        assert_eq!(decompress_base64_at(b"Zg==", 0, None).unwrap(), b"f");
        assert_eq!(decompress_base64_at(b"Zm8=", 0, None).unwrap(), b"fo");
        assert_eq!(decompress_base64_at(b"Zm9v", 0, None).unwrap(), b"foo");
        assert_eq!(decompress_base64_at(b"Zm9vYg==", 0, None).unwrap(), b"foob");
        assert_eq!(decompress_base64_at(b"Zm9vYmE=", 0, None).unwrap(), b"fooba");
        assert_eq!(decompress_base64_at(b"Zm9vYmFy", 0, None).unwrap(), b"foobar");

        assert_eq!(decompress_base64_at(b"Zg", 0, None).unwrap(), b"f");
        assert_eq!(decompress_base64_at(b"Zm8", 0, None).unwrap(), b"fo");
        assert_eq!(decompress_base64_at(b"Zm9vYg", 0, None).unwrap(), b"foob");
        assert_eq!(decompress_base64_at(b"Zm9vYmE", 0, None).unwrap(), b"fooba");
    }

    #[test]
    fn decodes_standard_and_url_safe_alphabets_with_whitespace() {
        let sample = [0xFB, 0xFF, 0xFE];
        assert_eq!(decompress_base64_at(b"+//+", 0, None).unwrap(), sample);
        assert_eq!(decompress_base64_at(b"-__-", 0, None).unwrap(), sample);

        let wrapped = b"  Zm9v\r\n\t YmFy\n  ";
        assert_eq!(decompress_base64_at(wrapped, 0, None).unwrap(), b"foobar");

        let trailing_after_pad = b"Zg== \r\n\t";
        assert_eq!(decompress_base64_at(trailing_after_pad, 0, None).unwrap(), b"f");

        let space_between_pad = b"Zg= =";
        assert_eq!(decompress_base64_at(space_between_pad, 0, None).unwrap(), b"f");
    }

    #[test]
    fn decodes_embedded_slice_and_unbounded_eof() {
        let encoded = b"Zm9vYmFy";
        let mut blob = vec![0xDE, 0xAD, 0xBE, 0xEF];
        let offset = blob.len();
        blob.extend_from_slice(encoded);
        blob.extend_from_slice(&[0xCA, 0xFE]);

        assert_eq!(decompress_base64_at(&blob, offset, Some(encoded.len())).unwrap(), b"foobar");

        let mut eof_blob = vec![0xDE, 0xAD];
        let eof_offset = eof_blob.len();
        eof_blob.extend_from_slice(encoded);
        assert_eq!(decompress_base64_at(&eof_blob, eof_offset, None).unwrap(), b"foobar");
    }

    #[test]
    fn roundtrips_large_multi_chunk_binary_payload() {
        let payload: Vec<u8> = (0..40_000usize).map(|i| (i % 256) as u8).collect();
        let encoded = export_base64(&payload, &AddressMap::default(), &crate::core::format::HexFormatOptions::default()).into_bytes();

        let decoded = decompress_base64_at(&encoded, 0, Some(encoded.len())).unwrap();
        assert_eq!(decoded, payload);
    }

    #[test]
    fn rejects_invalid_short_out_of_bounds_and_malformed_inputs() {
        let valid = b"Zm9v";

        assert_eq!(
            decompress_base64_at(valid, valid.len(), None),
            Err(CompressionError::OffsetOutOfBounds {
                offset: valid.len(),
                len: valid.len(),
            })
        );

        assert_eq!(
            decompress_base64_at(b"", 0, None),
            Err(CompressionError::OffsetOutOfBounds { offset: 0, len: 0 })
        );

        assert_eq!(
            decompress_base64_at(b"Z", 0, None),
            Err(CompressionError::InputTooShort {
                algorithm: CompressionAlgorithm::Base64,
            })
        );
        assert_eq!(
            decompress_base64_at(valid, 0, Some(0)),
            Err(CompressionError::InputTooShort {
                algorithm: CompressionAlgorithm::Base64,
            })
        );
        assert_eq!(
            decompress_base64_at(valid, 0, Some(1)),
            Err(CompressionError::InputTooShort {
                algorithm: CompressionAlgorithm::Base64,
            })
        );

        assert_eq!(
            decompress_base64_at(b"   \r\n\t  ", 0, None),
            Err(CompressionError::DecompressionFailed {
                algorithm: CompressionAlgorithm::Base64,
                detail: super::super::CompressionFailureDetail::Base64EmptyInput,
            })
        );

        assert_eq!(
            decompress_base64_at(b"Zm9v!", 0, None),
            Err(CompressionError::DecompressionFailed {
                algorithm: CompressionAlgorithm::Base64,
                detail: super::super::CompressionFailureDetail::Base64InvalidByte { byte: b'!', offset: 4 },
            })
        );

        assert_eq!(
            decompress_base64_at(b"Zm\xFFv", 0, None),
            Err(CompressionError::DecompressionFailed {
                algorithm: CompressionAlgorithm::Base64,
                detail: super::super::CompressionFailureDetail::Base64InvalidByte { byte: 0xFF, offset: 2 },
            })
        );

        for invalid_len in [b"Z   ".as_slice(), b"Zm9vY".as_slice()] {
            assert_eq!(
                decompress_base64_at(invalid_len, 0, None),
                Err(CompressionError::DecompressionFailed {
                    algorithm: CompressionAlgorithm::Base64,
                    detail: super::super::CompressionFailureDetail::Base64InvalidLength,
                })
            );
        }

        for invalid_pad in [
            b"==".as_slice(),
            b"===".as_slice(),
            b"Z==".as_slice(),
            b"Zg=".as_slice(),
            b"Zm8==".as_slice(),
            b"Zm9v=".as_slice(),
            b"Zm9v==".as_slice(),
        ] {
            assert_eq!(
                decompress_base64_at(invalid_pad, 0, None),
                Err(CompressionError::DecompressionFailed {
                    algorithm: CompressionAlgorithm::Base64,
                    detail: super::super::CompressionFailureDetail::Base64InvalidPadding,
                }),
                "expected invalid padding error for {:?}",
                String::from_utf8_lossy(invalid_pad)
            );
        }

        for after_pad in [b"Zm=v".as_slice(), b"Zm8=A".as_slice()] {
            assert_eq!(
                decompress_base64_at(after_pad, 0, None),
                Err(CompressionError::DecompressionFailed {
                    algorithm: CompressionAlgorithm::Base64,
                    detail: super::super::CompressionFailureDetail::Base64UnexpectedAfterPadding,
                })
            );
        }
    }

    #[test]
    fn enforces_output_limit_for_full_and_remainder_quanta() {
        // Exact fit: 3 bytes -> limit 3 succeeds
        assert_eq!(decompress_base64_slice_with_limit(b"Zm9v", None, 3, None).unwrap(), b"foo");
        // Full 4-char quantum (3 bytes) exceeds limit 2
        assert_eq!(
            decompress_base64_slice_with_limit(b"Zm9v", None, 2, None),
            Err(CompressionError::OutputLimitExceeded { max_bytes: 2 })
        );
        // 1-byte remainder (quantum_len == 2): limit 3 succeeds for "Zm9vZg==", limit 3 fails for "Zm9vZm9vZg==" (7 bytes > 6)
        assert_eq!(decompress_base64_slice_with_limit(b"Zg==", None, 1, None).unwrap(), b"f");
        assert_eq!(
            decompress_base64_slice_with_limit(b"Zm9vZg==", None, 3, None),
            Err(CompressionError::OutputLimitExceeded { max_bytes: 3 })
        );
        // 2-byte remainder (quantum_len == 3): limit 2 succeeds for "Zm8=", limit 4 fails for "Zm9vZm8=" (5 bytes > 4)
        assert_eq!(decompress_base64_slice_with_limit(b"Zm8=", None, 2, None).unwrap(), b"fo");
        assert_eq!(
            decompress_base64_slice_with_limit(b"Zm9vZm8=", None, 4, None),
            Err(CompressionError::OutputLimitExceeded { max_bytes: 4 })
        );
    }

    #[test]
    fn honors_cooperative_cancellation() {
        let cancel = AtomicBool::new(true);
        let err = decompress_base64_at_cancellable(b"Zm9vYmFy", 0, Some(8), Some(6), Some(&cancel)).unwrap_err();
        assert_eq!(
            err,
            CompressionError::Cancelled {
                algorithm: CompressionAlgorithm::Base64,
            }
        );
    }
}
