//! Lightweight container header detection for WAV, AIFF, and Sun/NeXT AU audio streams.

use super::{ChannelLayout, MAX_SAMPLE_RATE, MIN_SAMPLE_RATE, SampleFormat};

/// Container format recognized by [`detect_audio_header`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AudioContainer {
    Wav,
    Aiff,
    Au,
}

impl AudioContainer {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Wav => "WAV",
            Self::Aiff => "AIFF",
            Self::Au => "AU",
        }
    }
}

/// Audio parameters extracted from a container header.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DetectedAudioHeader {
    pub container: AudioContainer,
    pub format: SampleFormat,
    pub channels: ChannelLayout,
    pub sample_rate: u32,
    /// Absolute byte offset in `data` where sample payload begins.
    pub data_offset: usize,
    /// Optional length in bytes of the audio payload chunk.
    pub data_len: Option<usize>,
    /// Block alignment in bytes (used by IMA ADPCM WAV blocks).
    pub block_align: Option<usize>,
}

/// Attempts to parse a WAV, AIFF, or AU header starting at `base_offset` within `data`.
pub fn detect_audio_header(data: &[u8], base_offset: usize) -> Option<DetectedAudioHeader> {
    let slice = data.get(base_offset..)?;
    if slice.len() < 12 {
        return None;
    }
    if &slice[0..4] == b"RIFF" && &slice[8..12] == b"WAVE" {
        return detect_wav(slice, base_offset);
    }
    if &slice[0..4] == b"FORM" && (&slice[8..12] == b"AIFF" || &slice[8..12] == b"AIFC") {
        return detect_aiff(slice, base_offset);
    }
    if &slice[0..4] == b".snd" {
        return detect_au(slice, base_offset);
    }
    None
}

fn channel_layout_from_count(channels: u16) -> Option<ChannelLayout> {
    match channels {
        1 => Some(ChannelLayout::Mono),
        2 => Some(ChannelLayout::StereoInterleaved),
        _ => None,
    }
}

fn detect_wav(slice: &[u8], base_offset: usize) -> Option<DetectedAudioHeader> {
    let mut pos = 12usize;
    let mut format: Option<SampleFormat> = None;
    let mut channels: Option<ChannelLayout> = None;
    let mut sample_rate: Option<u32> = None;
    let mut block_align: Option<usize> = None;
    let mut data_offset: Option<usize> = None;
    let mut data_len: Option<usize> = None;

    while pos + 8 <= slice.len() {
        let chunk_id = &slice[pos..pos + 4];
        let chunk_size = u32::from_le_bytes([slice[pos + 4], slice[pos + 5], slice[pos + 6], slice[pos + 7]]) as usize;
        let payload_start = pos + 8;
        let payload_end = payload_start.saturating_add(chunk_size).min(slice.len());
        let payload = &slice[payload_start..payload_end];

        if chunk_id == b"fmt " && payload.len() >= 16 {
            let audio_tag = u16::from_le_bytes([payload[0], payload[1]]);
            let ch_count = u16::from_le_bytes([payload[2], payload[3]]);
            let sr = u32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]);
            let ba = u16::from_le_bytes([payload[12], payload[13]]) as usize;
            let bits = u16::from_le_bytes([payload[14], payload[15]]);

            channels = channel_layout_from_count(ch_count);
            if (MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&sr) {
                sample_rate = Some(sr);
            }
            if ba > 0 {
                block_align = Some(ba);
            }
            format = match (audio_tag, bits) {
                (1, 8) => Some(SampleFormat::U8),
                (1, 16) => Some(SampleFormat::S16Le),
                (1, 24) => Some(SampleFormat::S24Le),
                (1, 32) => Some(SampleFormat::S32Le),
                (2, _) => Some(SampleFormat::MsAdpcmWavBlock),
                (3, 32) => Some(SampleFormat::F32Le),
                (6, 8) => Some(SampleFormat::ALaw),
                (7, 8) => Some(SampleFormat::MuLaw),
                (17, 4) | (17, _) => Some(SampleFormat::ImaAdpcmWavBlock),
                _ => None,
            };
        } else if chunk_id == b"data" {
            data_offset = Some(base_offset.saturating_add(payload_start));
            data_len = Some(chunk_size.min(slice.len().saturating_sub(payload_start)));
            break;
        }

        // RIFF chunks are padded to even byte boundaries.
        let padded = chunk_size.saturating_add(chunk_size & 1);
        let next = payload_start.saturating_add(padded);
        if next <= pos {
            break;
        }
        pos = next;
    }

    Some(DetectedAudioHeader {
        container: AudioContainer::Wav,
        format: format?,
        channels: channels?,
        sample_rate: sample_rate?,
        data_offset: data_offset?,
        data_len,
        block_align,
    })
}

fn decode_ieee_extended_80(bytes: &[u8]) -> Option<u32> {
    if bytes.len() < 10 {
        return None;
    }
    let exp = (((bytes[0] as u16) & 0x7F) << 8) | (bytes[1] as u16);
    let mantissa = u64::from_be_bytes([bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7], bytes[8], bytes[9]]);
    if exp == 0 && mantissa == 0 {
        return None;
    }
    let unbiased = exp as i32 - 16383;
    let shift = 63 - unbiased;
    let value = if (0..64).contains(&shift) {
        mantissa >> shift
    } else if shift < 0 && -shift < 64 {
        mantissa.checked_shl((-shift) as u32)?
    } else {
        return None;
    };
    let sr = u32::try_from(value).ok()?;
    (MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&sr).then_some(sr)
}

fn detect_aiff(slice: &[u8], base_offset: usize) -> Option<DetectedAudioHeader> {
    let mut pos = 12usize;
    let mut format: Option<SampleFormat> = None;
    let mut channels: Option<ChannelLayout> = None;
    let mut sample_rate: Option<u32> = None;
    let mut data_offset: Option<usize> = None;
    let mut data_len: Option<usize> = None;

    while pos + 8 <= slice.len() {
        let chunk_id = &slice[pos..pos + 4];
        let chunk_size = u32::from_be_bytes([slice[pos + 4], slice[pos + 5], slice[pos + 6], slice[pos + 7]]) as usize;
        let payload_start = pos + 8;
        let payload_end = payload_start.saturating_add(chunk_size).min(slice.len());
        let payload = &slice[payload_start..payload_end];

        if chunk_id == b"COMM" && payload.len() >= 18 {
            let ch_count = u16::from_be_bytes([payload[0], payload[1]]);
            let sample_size = u16::from_be_bytes([payload[6], payload[7]]);
            channels = channel_layout_from_count(ch_count);
            sample_rate = decode_ieee_extended_80(&payload[8..18]);
            format = match sample_size {
                8 => Some(SampleFormat::S8),
                16 => Some(SampleFormat::S16Be),
                24 => Some(SampleFormat::S24Be),
                32 => Some(SampleFormat::S32Be),
                _ => None,
            };
        } else if chunk_id == b"SSND" && payload.len() >= 8 {
            let offset_field = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
            let ssnd_start = payload_start.saturating_add(8).saturating_add(offset_field);
            if ssnd_start <= slice.len() {
                data_offset = Some(base_offset.saturating_add(ssnd_start));
                let rem = chunk_size.saturating_sub(8 + offset_field);
                data_len = Some(rem.min(slice.len().saturating_sub(ssnd_start)));
                break;
            }
        }

        let padded = chunk_size.saturating_add(chunk_size & 1);
        let next = payload_start.saturating_add(padded);
        if next <= pos {
            break;
        }
        pos = next;
    }

    Some(DetectedAudioHeader {
        container: AudioContainer::Aiff,
        format: format?,
        channels: channels?,
        sample_rate: sample_rate?,
        data_offset: data_offset?,
        data_len,
        block_align: None,
    })
}

fn detect_au(slice: &[u8], base_offset: usize) -> Option<DetectedAudioHeader> {
    if slice.len() < 24 {
        return None;
    }
    let header_data_offset = u32::from_be_bytes([slice[4], slice[5], slice[6], slice[7]]) as usize;
    let data_size_raw = u32::from_be_bytes([slice[8], slice[9], slice[10], slice[11]]);
    let encoding = u32::from_be_bytes([slice[12], slice[13], slice[14], slice[15]]);
    let sr = u32::from_be_bytes([slice[16], slice[17], slice[18], slice[19]]);
    let ch_count = u32::from_be_bytes([slice[20], slice[21], slice[22], slice[23]]);

    if header_data_offset < 24 || header_data_offset > slice.len() {
        return None;
    }
    if !(MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&sr) {
        return None;
    }
    let channels = match ch_count {
        1 => ChannelLayout::Mono,
        2 => ChannelLayout::StereoInterleaved,
        _ => return None,
    };
    let format = match encoding {
        1 => SampleFormat::MuLaw,
        2 => SampleFormat::S8,
        3 => SampleFormat::S16Be,
        4 => SampleFormat::S24Be,
        5 => SampleFormat::S32Be,
        6 => SampleFormat::F32Be,
        27 => SampleFormat::ALaw,
        _ => return None,
    };
    let data_len = if data_size_raw == u32::MAX {
        None
    } else {
        Some((data_size_raw as usize).min(slice.len().saturating_sub(header_data_offset)))
    };

    Some(DetectedAudioHeader {
        container: AudioContainer::Au,
        format,
        channels,
        sample_rate: sr,
        data_offset: base_offset.saturating_add(header_data_offset),
        data_len,
        block_align: None,
    })
}
