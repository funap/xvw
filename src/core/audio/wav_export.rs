//! Pure RIFF WAVE PCM16 encoder for exporting decoded audio ranges safely.

use super::ChannelLayout;
use super::dsp::soft_limit;

/// Encodes interleaved `f32` frames into a standard 44-byte header RIFF WAVE PCM16 byte vector.
///
/// Non-finite samples (`NaN`/`Inf`) are always replaced with `0`. When `apply_safety_limiter`
/// is `true`, samples pass through the `-3 dBFS` soft limiter before 16-bit quantization.
pub fn encode_pcm16_wav(interleaved_f32: &[f32], channels: ChannelLayout, sample_rate: u32, apply_safety_limiter: bool) -> Vec<u8> {
    let ch = channels.channel_count() as u16;
    let sr = sample_rate.max(1);
    let sample_count = interleaved_f32.len();
    let data_bytes = (sample_count.saturating_mul(2)).min(u32::MAX as usize) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let block_align = ch * 2;
    let byte_rate = sr.saturating_mul(block_align as u32);

    let mut out = Vec::with_capacity(44 + sample_count * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM format tag
    out.extend_from_slice(&ch.to_le_bytes());
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());

    let writable_samples = (data_bytes / 2) as usize;
    for &raw in interleaved_f32.iter().take(writable_samples) {
        let s = if !raw.is_finite() {
            0.0
        } else if apply_safety_limiter {
            soft_limit(raw)
        } else {
            raw.clamp(-1.0, 1.0)
        };
        let q = (s * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
        out.extend_from_slice(&q.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::audio::{AudioContainer, AudioDecodeConfig, SampleFormat, decode_to_interleaved_f32_cancellable, detect_audio_header};

    #[test]
    fn encode_pcm16_wav_roundtrips_and_sanitizes_non_finite() {
        let samples = [0.0f32, 0.5, -0.5, f32::NAN, f32::INFINITY, 5.0];
        let wav = encode_pcm16_wav(&samples, ChannelLayout::StereoInterleaved, 48_000, true);
        assert_eq!(wav.len(), 44 + samples.len() * 2);

        let header = detect_audio_header(&wav, 0).expect("valid WAV header");
        assert_eq!(header.container, AudioContainer::Wav);
        assert_eq!(header.format, SampleFormat::S16Le);
        assert_eq!(header.channels, ChannelLayout::StereoInterleaved);
        assert_eq!(header.sample_rate, 48_000);
        assert_eq!(header.data_offset, 44);
        assert_eq!(header.data_len, Some(12));

        let cfg = AudioDecodeConfig {
            format: header.format,
            channels: header.channels,
            sample_rate: header.sample_rate,
            start_offset: header.data_offset,
            byte_len: header.data_len,
            ima_block_align: 256,
        };
        let decoded = decode_to_interleaved_f32_cancellable(&wav, &cfg, 16, None).unwrap();
        assert_eq!(decoded.len(), 6);
        assert!((decoded[0]).abs() < 1e-4);
        assert!(decoded[1] > 0.3 && decoded[1] < 0.71);
        assert!(decoded[2] < -0.3 && decoded[2] > -0.71);
        assert_eq!(decoded[3], 0.0, "NaN must export as 0");
        assert_eq!(decoded[4], 0.0, "Inf must export as 0");
        assert!(decoded[5] <= 0.71, "limiter must cap extreme float");
    }
}
