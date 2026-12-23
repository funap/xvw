//! Pure audio decoding, safety analysis, envelope generation, and waveform rendering logic.
//!
//! Kept completely independent of GPUI, Tokio, audio hardware, and filesystem I/O so it can
//! be deterministically unit-tested headlessly.

pub mod decoder;
pub mod dsp;
pub mod envelope;
pub mod header;
pub mod render;
pub mod safety;
pub mod wav_export;

#[cfg(test)]
mod tests;

pub use decoder::{decode_pcm_frame_range, decode_to_interleaved_f32_cancellable, inspect_sample_at_frame};
pub use dsp::{DEFAULT_PLAYBACK_VOLUME, PlaybackSource, SafetyPlaybackMode};
pub use envelope::{AudioAnalysisResult, build_analysis_cancellable};
#[cfg(test)]
pub use header::{AudioContainer, detect_audio_header};
pub use render::{WaveformPalette, WaveformRenderParams, render_waveform_bgra};
#[cfg(test)]
pub use safety::{AudioSafetyMap, SafetyWindow};
pub use safety::{SafeSpan, SafetyLevel, SafetyReason};
pub use wav_export::encode_pcm16_wav;

use serde::{Deserialize, Serialize};
use std::ops::Range;

/// Minimum allowed sample rate in Hz.
pub const MIN_SAMPLE_RATE: u32 = 1_000;
/// Maximum allowed sample rate in Hz.
pub const MAX_SAMPLE_RATE: u32 = 384_000;
/// Default sample rate in Hz.
pub const DEFAULT_SAMPLE_RATE: u32 = 44_100;
/// Default IMA ADPCM WAV block alignment in bytes.
pub const DEFAULT_IMA_BLOCK_ALIGN: usize = 256;
/// Common sample rate presets for quick selection in the UI.
pub const SAMPLE_RATE_PRESETS: &[u32] = &[8_000, 11_025, 16_000, 22_050, 32_000, 44_100, 48_000, 96_000];

/// Supported audio sample encodings for waveform decoding.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize, Default)]
pub enum SampleFormat {
    U8,
    S8,
    #[default]
    S16Le,
    S16Be,
    U16Le,
    U16Be,
    S24Le,
    S24Be,
    S32Le,
    S32Be,
    F32Le,
    F32Be,
    MuLaw,
    ALaw,
    ImaAdpcmRawLsn,
    ImaAdpcmRawMsn,
    ImaAdpcmWavBlock,
    MsAdpcmWavBlock,
    OkiAdpcm,
    PsxSpuAdpcm,
}

impl SampleFormat {
    /// All formats shown in UI selectors in display order.
    #[cfg(test)]
    pub const ALL: &'static [SampleFormat] = &[
        Self::U8,
        Self::S8,
        Self::S16Le,
        Self::S16Be,
        Self::U16Le,
        Self::U16Be,
        Self::S24Le,
        Self::S24Be,
        Self::S32Le,
        Self::S32Be,
        Self::F32Le,
        Self::F32Be,
        Self::MuLaw,
        Self::ALaw,
        Self::ImaAdpcmRawLsn,
        Self::ImaAdpcmRawMsn,
        Self::ImaAdpcmWavBlock,
        Self::MsAdpcmWavBlock,
        Self::OkiAdpcm,
        Self::PsxSpuAdpcm,
    ];

    /// Linear PCM base formats (endian-normalized to LE for grouped UI menus).
    pub const LINEAR_PCM_BASE: &'static [SampleFormat] = &[Self::U8, Self::S8, Self::S16Le, Self::U16Le, Self::S24Le, Self::S32Le, Self::F32Le];
    /// G.711 logarithmic PCM formats.
    pub const G711_FORMATS: &'static [SampleFormat] = &[Self::MuLaw, Self::ALaw];
    /// Stateful ADPCM formats.
    pub const ADPCM_FORMATS: &'static [SampleFormat] = &[
        Self::ImaAdpcmRawLsn,
        Self::ImaAdpcmRawMsn,
        Self::ImaAdpcmWavBlock,
        Self::MsAdpcmWavBlock,
        Self::OkiAdpcm,
        Self::PsxSpuAdpcm,
    ];

    /// Normalizes endian-sensitive formats to their little-endian representative.
    pub const fn base_format(self) -> Self {
        self.with_endian(false)
    }

    /// Compact endian-independent label for grouped UI menus and toolbar chips.
    pub const fn base_label(self) -> &'static str {
        match self {
            Self::U8 => "U8",
            Self::S8 => "S8",
            Self::S16Le | Self::S16Be => "S16",
            Self::U16Le | Self::U16Be => "U16",
            Self::S24Le | Self::S24Be => "S24",
            Self::S32Le | Self::S32Be => "S32",
            Self::F32Le | Self::F32Be => "F32",
            _ => self.short_label(),
        }
    }

    /// Compact ASCII label suitable for toolbars and dropdowns.
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::U8 => "U8",
            Self::S8 => "S8",
            Self::S16Le => "S16 LE",
            Self::S16Be => "S16 BE",
            Self::U16Le => "U16 LE",
            Self::U16Be => "U16 BE",
            Self::S24Le => "S24 LE",
            Self::S24Be => "S24 BE",
            Self::S32Le => "S32 LE",
            Self::S32Be => "S32 BE",
            Self::F32Le => "F32 LE",
            Self::F32Be => "F32 BE",
            Self::MuLaw => "μ-law",
            Self::ALaw => "A-law",
            Self::ImaAdpcmRawLsn => "IMA ADPCM (LSN)",
            Self::ImaAdpcmRawMsn => "IMA ADPCM (MSN)",
            Self::ImaAdpcmWavBlock => "IMA ADPCM (WAV)",
            Self::MsAdpcmWavBlock => "MS ADPCM (WAV)",
            Self::OkiAdpcm => "OKI / VOX ADPCM",
            Self::PsxSpuAdpcm => "PSX SPU ADPCM",
        }
    }

    /// Returns whether this format has separate little-endian and big-endian variants.
    pub const fn is_endian_sensitive(self) -> bool {
        matches!(
            self,
            Self::S16Le | Self::S16Be | Self::U16Le | Self::U16Be | Self::S24Le | Self::S24Be | Self::S32Le | Self::S32Be | Self::F32Le | Self::F32Be
        )
    }

    /// Returns `true` for big-endian PCM variants.
    pub const fn is_big_endian(self) -> bool {
        matches!(self, Self::S16Be | Self::U16Be | Self::S24Be | Self::S32Be | Self::F32Be)
    }

    /// Returns the counterpart of this format with the requested endianness, if applicable.
    pub const fn with_endian(self, is_big_endian: bool) -> Self {
        match (self, is_big_endian) {
            (Self::S16Le | Self::S16Be, false) => Self::S16Le,
            (Self::S16Le | Self::S16Be, true) => Self::S16Be,
            (Self::U16Le | Self::U16Be, false) => Self::U16Le,
            (Self::U16Le | Self::U16Be, true) => Self::U16Be,
            (Self::S24Le | Self::S24Be, false) => Self::S24Le,
            (Self::S24Le | Self::S24Be, true) => Self::S24Be,
            (Self::S32Le | Self::S32Be, false) => Self::S32Le,
            (Self::S32Le | Self::S32Be, true) => Self::S32Be,
            (Self::F32Le | Self::F32Be, false) => Self::F32Le,
            (Self::F32Le | Self::F32Be, true) => Self::F32Be,
            (other, _) => other,
        }
    }

    /// Returns `true` for ADPCM codecs (stateful compression).
    #[allow(dead_code)]
    pub const fn is_adpcm(self) -> bool {
        matches!(
            self,
            Self::ImaAdpcmRawLsn | Self::ImaAdpcmRawMsn | Self::ImaAdpcmWavBlock | Self::MsAdpcmWavBlock | Self::OkiAdpcm | Self::PsxSpuAdpcm
        )
    }

    /// Fixed bytes per single sample for linear/log PCM formats, or `None` for ADPCM.
    pub const fn bytes_per_sample(self) -> Option<usize> {
        match self {
            Self::U8 | Self::S8 | Self::MuLaw | Self::ALaw => Some(1),
            Self::S16Le | Self::S16Be | Self::U16Le | Self::U16Be => Some(2),
            Self::S24Le | Self::S24Be => Some(3),
            Self::S32Le | Self::S32Be | Self::F32Le | Self::F32Be => Some(4),
            Self::ImaAdpcmRawLsn | Self::ImaAdpcmRawMsn | Self::ImaAdpcmWavBlock | Self::MsAdpcmWavBlock | Self::OkiAdpcm | Self::PsxSpuAdpcm => None,
        }
    }

    /// Byte step for frame alignment adjustments (1 byte for sub-byte/ADPCM streams).
    pub const fn frame_alignment_step(self, channels: ChannelLayout) -> usize {
        match self.bytes_per_sample() {
            Some(bps) => bps * channels.channel_count(),
            None => 1,
        }
    }

    /// Whether random-access decoding of an arbitrary frame slice is exact and stateless.
    pub const fn supports_random_access(self) -> bool {
        self.bytes_per_sample().is_some()
    }
}

/// Channel interleaving layout.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize, Default)]
pub enum ChannelLayout {
    #[default]
    Mono,
    StereoInterleaved,
}

impl ChannelLayout {
    pub const fn channel_count(self) -> usize {
        match self {
            Self::Mono => 1,
            Self::StereoInterleaved => 2,
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Mono => "1ch",
            Self::StereoInterleaved => "2ch",
        }
    }

    pub const fn toggle(self) -> Self {
        match self {
            Self::Mono => Self::StereoInterleaved,
            Self::StereoInterleaved => Self::Mono,
        }
    }
}

/// Byte range scope interpreted as audio.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize, Default)]
pub enum AudioScope {
    #[default]
    WholeFile,
    Selection,
    FromCursor,
}

/// Complete configuration describing how to decode a byte slice as audio.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct AudioDecodeConfig {
    pub format: SampleFormat,
    pub channels: ChannelLayout,
    pub sample_rate: u32,
    pub start_offset: usize,
    pub byte_len: Option<usize>,
    pub ima_block_align: usize,
}

impl Default for AudioDecodeConfig {
    fn default() -> Self {
        Self {
            format: SampleFormat::S16Le,
            channels: ChannelLayout::Mono,
            sample_rate: DEFAULT_SAMPLE_RATE,
            start_offset: 0,
            byte_len: None,
            ima_block_align: DEFAULT_IMA_BLOCK_ALIGN,
        }
    }
}

impl AudioDecodeConfig {
    /// Clamps sample rate and block align into valid operational bounds.
    pub fn sanitized(mut self) -> Self {
        self.sample_rate = self.sample_rate.clamp(MIN_SAMPLE_RATE, MAX_SAMPLE_RATE);
        let min_block = 4 * self.channels.channel_count();
        self.ima_block_align = self.ima_block_align.max(min_block);
        self
    }

    /// Computes the clamped byte range within a buffer of length `buffer_len`.
    pub fn effective_byte_range(&self, buffer_len: usize) -> Range<usize> {
        let start = self.start_offset.min(buffer_len);
        let end = match self.byte_len {
            Some(len) => start.saturating_add(len).min(buffer_len),
            None => buffer_len,
        };
        start..end
    }

    /// Number of decoded frames per IMA WAV block given current `channels` and `ima_block_align`.
    pub fn ima_wav_frames_per_block(&self) -> usize {
        let ch = self.channels.channel_count();
        let min_block = 4 * ch;
        let block_align = self.ima_block_align.max(min_block);
        let data_bytes = block_align.saturating_sub(min_block);
        if ch == 1 {
            1 + data_bytes * 2
        } else {
            // Stereo IMA WAV interleaves 4-byte (8-sample) chunks per channel.
            let chunk_bytes = 4 * ch;
            1 + (data_bytes / chunk_bytes) * 8
        }
    }

    /// Estimates the total number of frames produced from `byte_len` bytes.
    pub fn estimate_total_frames(&self, byte_len: usize) -> usize {
        let ch = self.channels.channel_count();
        match self.format.bytes_per_sample() {
            Some(bps) => byte_len / (bps * ch),
            None => match self.format {
                SampleFormat::ImaAdpcmRawLsn | SampleFormat::ImaAdpcmRawMsn | SampleFormat::OkiAdpcm => (byte_len.saturating_mul(2)) / ch,
                SampleFormat::PsxSpuAdpcm => (byte_len / 16).saturating_mul(28) / ch,
                SampleFormat::MsAdpcmWavBlock => {
                    let header_bytes = 7 * ch;
                    let block_align = self.ima_block_align.max(header_bytes);
                    let fpb = 2 + (block_align - header_bytes) * 2 / ch;
                    let full_blocks = byte_len / block_align;
                    let rem = byte_len % block_align;
                    let frames_rem = if rem >= header_bytes { 2 + (rem - header_bytes) * 2 / ch } else { 0 };
                    full_blocks.saturating_mul(fpb).saturating_add(frames_rem)
                }
                SampleFormat::ImaAdpcmWavBlock => {
                    let min_block = 4 * ch;
                    let block_align = self.ima_block_align.max(min_block);
                    let full_blocks = byte_len / block_align;
                    let rem = byte_len % block_align;
                    let frames_full = full_blocks.saturating_mul(self.ima_wav_frames_per_block());
                    let frames_rem = if rem >= min_block {
                        let data_bytes = rem - min_block;
                        if ch == 1 { 1 + data_bytes * 2 } else { 1 + (data_bytes / (4 * ch)) * 8 }
                    } else {
                        0
                    };
                    frames_full.saturating_add(frames_rem)
                }
                _ => 0,
            },
        }
    }

    /// Converts a frame index (0-based from `start_offset`) to an absolute buffer byte offset.
    pub fn frame_to_byte_offset(&self, frame: usize) -> usize {
        let ch = self.channels.channel_count();
        let rel = match self.format.bytes_per_sample() {
            Some(bps) => frame.saturating_mul(bps * ch),
            None => match self.format {
                SampleFormat::ImaAdpcmRawLsn | SampleFormat::ImaAdpcmRawMsn | SampleFormat::OkiAdpcm => (frame.saturating_mul(ch)) / 2,
                SampleFormat::PsxSpuAdpcm => {
                    let block_idx = (frame.saturating_mul(ch)) / 28;
                    block_idx.saturating_mul(16)
                }
                SampleFormat::MsAdpcmWavBlock => {
                    let header_bytes = 7 * ch;
                    let block_align = self.ima_block_align.max(header_bytes);
                    let fpb = (2 + (block_align - header_bytes) * 2 / ch).max(1);
                    let block_idx = frame / fpb;
                    let frame_in_block = frame % fpb;
                    let block_start = block_idx.saturating_mul(block_align);
                    if frame_in_block < 2 {
                        block_start
                    } else {
                        block_start
                            .saturating_add(header_bytes)
                            .saturating_add(((frame_in_block - 2).saturating_mul(ch)) / 2)
                    }
                }
                SampleFormat::ImaAdpcmWavBlock => {
                    let min_block = 4 * ch;
                    let block_align = self.ima_block_align.max(min_block);
                    let fpb = self.ima_wav_frames_per_block().max(1);
                    let block_idx = frame / fpb;
                    let frame_in_block = frame % fpb;
                    let block_start = block_idx.saturating_mul(block_align);
                    if frame_in_block == 0 {
                        block_start
                    } else if ch == 1 {
                        block_start.saturating_add(min_block).saturating_add((frame_in_block - 1) / 2)
                    } else {
                        let word_idx = (frame_in_block - 1) / 8;
                        block_start.saturating_add(min_block).saturating_add(word_idx.saturating_mul(8))
                    }
                }
                _ => 0,
            },
        };
        self.start_offset.saturating_add(rel)
    }

    /// Converts an absolute buffer byte offset to a 0-based frame index relative to `start_offset`.
    pub fn byte_offset_to_frame(&self, byte_offset: usize) -> usize {
        if byte_offset <= self.start_offset {
            return 0;
        }
        let rel = byte_offset - self.start_offset;
        self.estimate_total_frames(rel)
    }

    /// Duration in seconds represented by `frames` samples per channel.
    pub fn frame_duration_secs(&self, frames: usize) -> f64 {
        let sr = self.sample_rate.max(1) as f64;
        frames as f64 / sr
    }
}

/// Formats a duration in seconds as `mm:ss.mmm` (or `hh:mm:ss.mmm` for >= 1 hour).
pub fn format_duration(secs: f64) -> String {
    let clamped = if secs.is_finite() && secs >= 0.0 { secs } else { 0.0 };
    let total_ms = (clamped * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_s = total_ms / 1000;
    let s = total_s % 60;
    let total_m = total_s / 60;
    let m = total_m % 60;
    let h = total_m / 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}.{ms:03}")
    } else {
        format!("{m:02}:{s:02}.{ms:03}")
    }
}
