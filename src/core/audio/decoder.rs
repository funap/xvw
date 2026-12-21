//! Audio decoders for linear PCM, G.711 log-PCM (μ-law / A-law), and IMA ADPCM formats.

use super::{AudioDecodeConfig, ChannelLayout, SampleFormat};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};

/// Default safety cap on decoded samples per channel for full-range in-memory decode (e.g. export).
pub const DEFAULT_MAX_DECODE_FRAMES: usize = 30 * 60 * 48_000 / 3; // ~28.8M frames

/// Standard IMA/DVI ADPCM step size table (89 entries).
pub const IMA_STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230,
    253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327,
    3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794,
    32767,
];

/// Standard IMA/DVI ADPCM index adjustment table (16 entries).
pub const IMA_INDEX_TABLE: [i32; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];

/// Decodes a single ITU-T G.711 μ-law byte to normalized `f32`.
#[inline]
pub fn decode_mulaw_i16(byte: u8) -> i16 {
    let mut b = !byte;
    let sign = (b & 0x80) != 0;
    b &= 0x7F;
    let exponent = ((b >> 4) & 0x07) as i32;
    let mantissa = (b & 0x0F) as i32;
    let sample = (((mantissa << 3) + 0x84) << exponent) - 0x84;
    let signed = if sign { -sample } else { sample };
    signed.clamp(i16::MIN as i32, i16::MAX as i32) as i16
}

/// Decodes a single ITU-T G.711 A-law byte to signed 16-bit PCM.
#[inline]
pub fn decode_alaw_i16(byte: u8) -> i16 {
    let mut b = byte ^ 0x55;
    let sign = (b & 0x80) != 0;
    b &= 0x7F;
    let exponent = ((b >> 4) & 0x07) as i32;
    let mantissa = (b & 0x0F) as i32;
    let sample = if exponent == 0 {
        (mantissa << 4) + 8
    } else {
        ((mantissa << 4) + 0x108) << (exponent - 1)
    };
    let signed = if sign { sample } else { -sample };
    signed.clamp(i16::MIN as i32, i16::MAX as i32) as i16
}

/// Per-channel state for IMA ADPCM decoding.
#[derive(Clone, Copy, Debug, Default)]
pub struct ImaAdpcmState {
    pub predictor: i32,
    pub step_index: i32,
}

impl ImaAdpcmState {
    /// Creates an initialized state with predictor and step index clamped to valid ranges.
    #[inline]
    pub fn new(predictor: i32, step_index: i32) -> Self {
        Self {
            predictor: predictor.clamp(-32768, 32767),
            step_index: step_index.clamp(0, 88),
        }
    }

    /// Decodes a single 4-bit IMA ADPCM nibble and updates predictor & step index.
    #[inline]
    pub fn decode_nibble(&mut self, nibble: u8) -> f32 {
        let code = nibble & 0x0F;
        let step = IMA_STEP_TABLE[self.step_index.clamp(0, 88) as usize];
        let mut diff = step >> 3;
        if (code & 0x04) != 0 {
            diff += step;
        }
        if (code & 0x02) != 0 {
            diff += step >> 1;
        }
        if (code & 0x01) != 0 {
            diff += step >> 2;
        }
        if (code & 0x08) != 0 {
            self.predictor -= diff;
        } else {
            self.predictor += diff;
        }
        self.predictor = self.predictor.clamp(-32768, 32767);
        self.step_index = (self.step_index + IMA_INDEX_TABLE[code as usize]).clamp(0, 88);
        self.predictor as f32 / 32768.0
    }
}

/// Standard MS ADPCM adaptation table (16 entries).
pub const MS_ADPCM_ADAPTATION_TABLE: [i32; 16] = [230, 230, 230, 230, 307, 409, 512, 614, 768, 614, 512, 409, 307, 230, 230, 230];
/// Standard MS ADPCM 7 predictor coefficient pairs (`coeff1`, `coeff2` scaled by 256).
pub const MS_ADPCM_COEFFS: [(i32, i32); 7] = [(256, 0), (512, -256), (0, 0), (192, 64), (240, 0), (460, -208), (392, -232)];

/// Standard OKI / Dialogic VOX ADPCM step table (49 entries, 12-bit signed).
pub const OKI_STEP_TABLE: [i32; 49] = [
    16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408,
    449, 494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552,
];
/// OKI ADPCM step-index delta table (indexed by magnitude bits `0..8`).
pub const OKI_INDEX_DELTA: [i32; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];

/// Standard PlayStation SPU ADPCM 5 filter coefficient pairs (scaled by 64).
pub const PSX_SPU_FILTERS: [(i32, i32); 5] = [(0, 0), (60, 0), (115, -52), (98, -55), (122, -60)];

/// Per-channel state for OKI/Dialogic VOX 4-bit ADPCM decoding.
#[derive(Clone, Copy, Debug, Default)]
pub struct OkiAdpcmState {
    pub predictor: i32,
    pub step_index: i32,
}

impl OkiAdpcmState {
    #[inline]
    pub fn decode_nibble(&mut self, nibble: u8) -> f32 {
        let code = nibble & 0x0F;
        let step = OKI_STEP_TABLE[self.step_index.clamp(0, 48) as usize];
        let mut diff = step >> 3;
        if (code & 0x04) != 0 {
            diff += step;
        }
        if (code & 0x02) != 0 {
            diff += step >> 1;
        }
        if (code & 0x01) != 0 {
            diff += step >> 2;
        }
        if (code & 0x08) != 0 {
            self.predictor -= diff;
        } else {
            self.predictor += diff;
        }
        self.predictor = self.predictor.clamp(-2048, 2047);
        self.step_index = (self.step_index + OKI_INDEX_DELTA[(code & 0x07) as usize]).clamp(0, 48);
        self.predictor as f32 / 2048.0
    }
}

/// Decodes a single linear or G.711 PCM sample from `bytes` (length must be >= `bytes_per_sample`).
///
/// IEEE 754 `F32` values are preserved verbatim (including `NaN`, `Inf`, and out-of-range amplitudes)
/// so the safety analyzer can accurately detect corrupted floating-point regions.
#[inline]
pub fn decode_single_pcm_sample(format: SampleFormat, bytes: &[u8]) -> f32 {
    match format {
        SampleFormat::U8 => (bytes[0] as f32 - 128.0) / 128.0,
        SampleFormat::S8 => (bytes[0] as i8) as f32 / 128.0,
        SampleFormat::S16Le => i16::from_le_bytes([bytes[0], bytes[1]]) as f32 / 32768.0,
        SampleFormat::S16Be => i16::from_be_bytes([bytes[0], bytes[1]]) as f32 / 32768.0,
        SampleFormat::U16Le => (u16::from_le_bytes([bytes[0], bytes[1]]) as f32 - 32768.0) / 32768.0,
        SampleFormat::U16Be => (u16::from_be_bytes([bytes[0], bytes[1]]) as f32 - 32768.0) / 32768.0,
        SampleFormat::S24Le => {
            let raw = (bytes[0] as i32) | ((bytes[1] as i32) << 8) | ((bytes[2] as i32) << 16);
            let extended = (raw << 8) >> 8;
            extended as f32 / 8_388_608.0
        }
        SampleFormat::S24Be => {
            let raw = ((bytes[0] as i32) << 16) | ((bytes[1] as i32) << 8) | (bytes[2] as i32);
            let extended = (raw << 8) >> 8;
            extended as f32 / 8_388_608.0
        }
        SampleFormat::S32Le => i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32 / 2_147_483_648.0,
        SampleFormat::S32Be => i32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32 / 2_147_483_648.0,
        SampleFormat::F32Le => f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
        SampleFormat::F32Be => f32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
        SampleFormat::MuLaw => decode_mulaw_i16(bytes[0]) as f32 / 32768.0,
        SampleFormat::ALaw => decode_alaw_i16(bytes[0]) as f32 / 32768.0,
        SampleFormat::ImaAdpcmRawLsn
        | SampleFormat::ImaAdpcmRawMsn
        | SampleFormat::ImaAdpcmWavBlock
        | SampleFormat::MsAdpcmWavBlock
        | SampleFormat::OkiAdpcm
        | SampleFormat::PsxSpuAdpcm => 0.0,
    }
}

/// Streaming decoder that decodes an arbitrary audio slice in bounded chunks without allocating
/// the full decoded waveform in memory.
pub struct StreamingDecoder<'a> {
    data: &'a [u8],
    format: SampleFormat,
    channels: usize,
    ima_block_align: usize,
    byte_pos: usize,
    ima_states: [ImaAdpcmState; 2],
    oki_states: [OkiAdpcmState; 2],
    psx_hist: [(i32, i32); 2],
    // For raw IMA / OKI ADPCM sub-byte state
    pending_nibbles: [f32; 2],
    pending_count: usize,
    // For block-based ADPCM decoding (IMA WAV, MS ADPCM WAV, PSX SPU)
    block_frame_buffer: Vec<f32>,
    block_frame_pos: usize,
}

impl<'a> StreamingDecoder<'a> {
    /// Creates a new streaming decoder over `data` (already sliced to the active audio range).
    pub fn new(data: &'a [u8], config: &AudioDecodeConfig) -> Self {
        let channels = config.channels.channel_count();
        let min_block = 4 * channels;
        Self {
            data,
            format: config.format,
            channels,
            ima_block_align: config.ima_block_align.max(min_block),
            byte_pos: 0,
            ima_states: [ImaAdpcmState::default(); 2],
            oki_states: [OkiAdpcmState::default(); 2],
            psx_hist: [(0, 0); 2],
            pending_nibbles: [0.0; 2],
            pending_count: 0,
            block_frame_buffer: Vec::new(),
            block_frame_pos: 0,
        }
    }

    /// Reads up to `max_frames` interleaved frames into `out`, returning the number of frames written.
    /// Returns `0` at end of input.
    pub fn read_frames(&mut self, out: &mut Vec<f32>, max_frames: usize) -> usize {
        out.clear();
        if max_frames == 0 {
            return 0;
        }
        let ch = self.channels;
        if let Some(bps) = self.format.bytes_per_sample() {
            let frame_bytes = bps * ch;
            let remaining = self.data.len().saturating_sub(self.byte_pos);
            let frames = (remaining / frame_bytes).min(max_frames);
            out.reserve(frames * ch);
            for _ in 0..frames {
                for _ in 0..ch {
                    let s = decode_single_pcm_sample(self.format, &self.data[self.byte_pos..self.byte_pos + bps]);
                    out.push(s);
                    self.byte_pos += bps;
                }
            }
            return frames;
        }

        match self.format {
            SampleFormat::ImaAdpcmRawLsn | SampleFormat::ImaAdpcmRawMsn => {
                let lsn_first = self.format == SampleFormat::ImaAdpcmRawLsn;
                let mut frames_written = 0;
                out.reserve(max_frames * ch);
                while frames_written < max_frames {
                    if ch == 1 {
                        if self.pending_count == 0 {
                            let Some(&byte) = self.data.get(self.byte_pos) else {
                                break;
                            };
                            self.byte_pos += 1;
                            let (n0, n1) = if lsn_first {
                                (byte & 0x0F, (byte >> 4) & 0x0F)
                            } else {
                                ((byte >> 4) & 0x0F, byte & 0x0F)
                            };
                            self.pending_nibbles[0] = self.ima_states[0].decode_nibble(n0);
                            self.pending_nibbles[1] = self.ima_states[0].decode_nibble(n1);
                            self.pending_count = 2;
                        }
                        let idx = 2 - self.pending_count;
                        out.push(self.pending_nibbles[idx]);
                        self.pending_count -= 1;
                        frames_written += 1;
                    } else {
                        let Some(&byte) = self.data.get(self.byte_pos) else {
                            break;
                        };
                        self.byte_pos += 1;
                        let (n0, n1) = if lsn_first {
                            (byte & 0x0F, (byte >> 4) & 0x0F)
                        } else {
                            ((byte >> 4) & 0x0F, byte & 0x0F)
                        };
                        out.push(self.ima_states[0].decode_nibble(n0));
                        out.push(self.ima_states[1].decode_nibble(n1));
                        frames_written += 1;
                    }
                }
                frames_written
            }
            SampleFormat::OkiAdpcm => {
                let mut frames_written = 0;
                out.reserve(max_frames * ch);
                while frames_written < max_frames {
                    if ch == 1 {
                        if self.pending_count == 0 {
                            let Some(&byte) = self.data.get(self.byte_pos) else {
                                break;
                            };
                            self.byte_pos += 1;
                            self.pending_nibbles[0] = self.oki_states[0].decode_nibble((byte >> 4) & 0x0F);
                            self.pending_nibbles[1] = self.oki_states[0].decode_nibble(byte & 0x0F);
                            self.pending_count = 2;
                        }
                        let idx = 2 - self.pending_count;
                        out.push(self.pending_nibbles[idx]);
                        self.pending_count -= 1;
                        frames_written += 1;
                    } else {
                        let Some(&byte) = self.data.get(self.byte_pos) else {
                            break;
                        };
                        self.byte_pos += 1;
                        out.push(self.oki_states[0].decode_nibble((byte >> 4) & 0x0F));
                        out.push(self.oki_states[1].decode_nibble(byte & 0x0F));
                        frames_written += 1;
                    }
                }
                frames_written
            }
            SampleFormat::ImaAdpcmWavBlock | SampleFormat::MsAdpcmWavBlock | SampleFormat::PsxSpuAdpcm => {
                let mut frames_written = 0;
                out.reserve(max_frames * ch);
                while frames_written < max_frames {
                    let avail = (self.block_frame_buffer.len() / ch).saturating_sub(self.block_frame_pos);
                    if avail == 0 {
                        let ok = match self.format {
                            SampleFormat::ImaAdpcmWavBlock => self.decode_next_ima_wav_block(),
                            SampleFormat::MsAdpcmWavBlock => self.decode_next_ms_adpcm_block(),
                            SampleFormat::PsxSpuAdpcm => self.decode_next_psx_spu_block(),
                            _ => false,
                        };
                        if !ok {
                            break;
                        }
                        continue;
                    }
                    let take = avail.min(max_frames - frames_written);
                    let start = self.block_frame_pos * ch;
                    let end = start + take * ch;
                    out.extend_from_slice(&self.block_frame_buffer[start..end]);
                    self.block_frame_pos += take;
                    frames_written += take;
                }
                frames_written
            }
            _ => 0,
        }
    }

    fn decode_next_ms_adpcm_block(&mut self) -> bool {
        let ch = self.channels;
        let header_bytes = 7 * ch;
        let remaining = self.data.len().saturating_sub(self.byte_pos);
        if remaining < header_bytes {
            return false;
        }
        let block_len = remaining.min(self.ima_block_align.max(header_bytes));
        let block = &self.data[self.byte_pos..self.byte_pos + block_len];
        self.byte_pos += block_len;

        self.block_frame_buffer.clear();
        self.block_frame_pos = 0;

        let mut predictor_idx = [0usize; 2];
        let mut delta = [16i32; 2];
        let mut samp1 = [0i32; 2];
        let mut samp2 = [0i32; 2];

        let mut off = 0usize;
        for pred in predictor_idx.iter_mut().take(ch) {
            *pred = (block[off] as usize).min(MS_ADPCM_COEFFS.len() - 1);
            off += 1;
        }
        for d in delta.iter_mut().take(ch) {
            *d = (i16::from_le_bytes([block[off], block[off + 1]]) as i32).max(16);
            off += 2;
        }
        for s1 in samp1.iter_mut().take(ch) {
            *s1 = i16::from_le_bytes([block[off], block[off + 1]]) as i32;
            off += 2;
        }
        for s2 in samp2.iter_mut().take(ch) {
            *s2 = i16::from_le_bytes([block[off], block[off + 1]]) as i32;
            off += 2;
        }

        // First output sample2, then sample1 per channel.
        for &s in samp2.iter().take(ch) {
            self.block_frame_buffer.push(s as f32 / 32768.0);
        }
        for &s in samp1.iter().take(ch) {
            self.block_frame_buffer.push(s as f32 / 32768.0);
        }

        let mut decode_ms_nibble = |c: usize, nibble: u8| -> f32 {
            let signed = if (nibble & 0x08) != 0 { nibble as i32 - 16 } else { nibble as i32 };
            let (c1, c2) = MS_ADPCM_COEFFS[predictor_idx[c]];
            let pred = ((samp1[c] * c1) + (samp2[c] * c2)) / 256;
            let sample = (pred + signed * delta[c]).clamp(-32768, 32767);
            samp2[c] = samp1[c];
            samp1[c] = sample;
            delta[c] = ((MS_ADPCM_ADAPTATION_TABLE[(nibble & 0x0F) as usize] * delta[c]) / 256).max(16);
            sample as f32 / 32768.0
        };

        let payload = &block[header_bytes..];
        if ch == 1 {
            for &byte in payload {
                self.block_frame_buffer.push(decode_ms_nibble(0, (byte >> 4) & 0x0F));
                self.block_frame_buffer.push(decode_ms_nibble(0, byte & 0x0F));
            }
        } else {
            for &byte in payload {
                self.block_frame_buffer.push(decode_ms_nibble(0, (byte >> 4) & 0x0F));
                self.block_frame_buffer.push(decode_ms_nibble(1, byte & 0x0F));
            }
        }
        true
    }

    fn decode_next_psx_spu_block(&mut self) -> bool {
        let ch = self.channels;
        if self.data.len().saturating_sub(self.byte_pos) < 16 * ch {
            return false;
        }
        self.block_frame_buffer.clear();
        self.block_frame_pos = 0;

        let mut decoded_ch = [[0.0f32; 28]; 2];
        for (c, out_ch) in decoded_ch.iter_mut().enumerate().take(ch) {
            let block = &self.data[self.byte_pos..self.byte_pos + 16];
            self.byte_pos += 16;
            let shift = (block[0] & 0x0F).min(12) as i32;
            let filter = ((block[0] >> 4) & 0x07).min(4) as usize;
            let (f0, f1) = PSX_SPU_FILTERS[filter];
            let (mut s1, mut s2) = self.psx_hist[c];

            for i in 0..14 {
                let byte = block[2 + i];
                for (j, nibble) in [(byte & 0x0F), (byte >> 4) & 0x0F].into_iter().enumerate() {
                    let raw = (nibble as i8) << 4;
                    let signed = ((raw as i32) << 8) >> shift;
                    let sample = (signed + ((s1 * f0 + s2 * f1 + 32) >> 6)).clamp(-32768, 32767);
                    s2 = s1;
                    s1 = sample;
                    out_ch[i * 2 + j] = sample as f32 / 32768.0;
                }
            }
            self.psx_hist[c] = (s1, s2);
        }

        for i in 0..28 {
            for out_ch in decoded_ch.iter().take(ch) {
                self.block_frame_buffer.push(out_ch[i]);
            }
        }
        true
    }

    fn decode_next_ima_wav_block(&mut self) -> bool {
        let ch = self.channels;
        let header_bytes = 4 * ch;
        let remaining = self.data.len().saturating_sub(self.byte_pos);
        if remaining < header_bytes {
            return false;
        }
        let block_len = remaining.min(self.ima_block_align);
        let block = &self.data[self.byte_pos..self.byte_pos + block_len];
        self.byte_pos += block_len;

        self.block_frame_buffer.clear();
        self.block_frame_pos = 0;

        let mut states = [ImaAdpcmState::default(); 2];
        for (c, state) in states.iter_mut().enumerate().take(ch) {
            let off = c * 4;
            let predictor = i16::from_le_bytes([block[off], block[off + 1]]) as i32;
            let step_index = block[off + 2] as i32;
            *state = ImaAdpcmState::new(predictor, step_index);
            self.block_frame_buffer.push(state.predictor as f32 / 32768.0);
        }

        let payload = &block[header_bytes..];
        if ch == 1 {
            for &byte in payload {
                self.block_frame_buffer.push(states[0].decode_nibble(byte & 0x0F));
                self.block_frame_buffer.push(states[0].decode_nibble((byte >> 4) & 0x0F));
            }
        } else {
            // Stereo IMA ADPCM WAV interleaves 4-byte (8-sample) chunks per channel.
            let chunk_stride = 4 * ch;
            let mut pos = 0;
            while pos + chunk_stride <= payload.len() {
                let mut left = [0.0f32; 8];
                let mut right = [0.0f32; 8];
                for i in 0..4 {
                    let lb = payload[pos + i];
                    left[i * 2] = states[0].decode_nibble(lb & 0x0F);
                    left[i * 2 + 1] = states[0].decode_nibble((lb >> 4) & 0x0F);
                    let rb = payload[pos + 4 + i];
                    right[i * 2] = states[1].decode_nibble(rb & 0x0F);
                    right[i * 2 + 1] = states[1].decode_nibble((rb >> 4) & 0x0F);
                }
                for i in 0..8 {
                    self.block_frame_buffer.push(left[i]);
                    self.block_frame_buffer.push(right[i]);
                }
                pos += chunk_stride;
            }
        }
        true
    }
}

/// Decodes a range of frames directly for fixed-width linear/log PCM formats (stateless random access).
/// Returns `None` for stateful ADPCM formats or empty slices.
pub fn decode_pcm_frame_range(data: &[u8], config: &AudioDecodeConfig, start_frame: usize, frame_count: usize) -> Option<Vec<f32>> {
    let bps = config.format.bytes_per_sample()?;
    let ch = config.channels.channel_count();
    let frame_bytes = bps * ch;
    let range = config.effective_byte_range(data.len());
    let active = &data[range];
    let total_frames = active.len() / frame_bytes;
    if start_frame >= total_frames || frame_count == 0 {
        return Some(Vec::new());
    }
    let end_frame = start_frame.saturating_add(frame_count).min(total_frames);
    let mut out = Vec::with_capacity((end_frame - start_frame) * ch);
    for frame in start_frame..end_frame {
        let base = frame * frame_bytes;
        for c in 0..ch {
            let off = base + c * bps;
            out.push(decode_single_pcm_sample(config.format, &active[off..off + bps]));
        }
    }
    Some(out)
}

/// Decodes up to `max_frames` interleaved `f32` frames from `data` according to `config`.
/// Returns `None` if cancelled.
pub fn decode_to_interleaved_f32_cancellable(data: &[u8], config: &AudioDecodeConfig, max_frames: usize, cancel: Option<&AtomicBool>) -> Option<Vec<f32>> {
    let cfg = config.sanitized();
    let byte_range = cfg.effective_byte_range(data.len());
    let active = &data[byte_range];
    if active.is_empty() || max_frames == 0 {
        return Some(Vec::new());
    }
    let ch = cfg.channels.channel_count();
    let estimated = cfg.estimate_total_frames(active.len()).min(max_frames);
    let mut result = Vec::with_capacity(estimated.saturating_mul(ch).min(4 * 1024 * 1024));
    let mut decoder = StreamingDecoder::new(active, &cfg);
    let mut chunk = Vec::with_capacity(4096 * ch);
    let mut total = 0usize;
    while total < max_frames {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return None;
        }
        let want = (max_frames - total).min(4096);
        let read = decoder.read_frames(&mut chunk, want);
        if read == 0 {
            break;
        }
        result.extend_from_slice(&chunk);
        total += read;
    }
    Some(result)
}

/// Decoded hover inspection details for a single audio frame.
#[derive(Clone, Debug, PartialEq)]
pub struct InspectedSample {
    pub frame: usize,
    pub byte_range: Range<usize>,
    pub values: [f32; 2],
    pub channel_count: usize,
    pub peak_dbfs: f32,
}

/// Inspects a single frame for hover readouts.
///
/// For fixed-width PCM, decodes the exact sample(s). For ADPCM, reports the byte range and
/// returns `values` from the provided envelope bucket (or zero if unavailable).
pub fn inspect_sample_at_frame(data: &[u8], config: &AudioDecodeConfig, frame: usize) -> Option<InspectedSample> {
    let cfg = config.sanitized();
    let byte_range = cfg.effective_byte_range(data.len());
    if byte_range.is_empty() {
        return None;
    }
    let ch = cfg.channels.channel_count();
    let start_byte = cfg.frame_to_byte_offset(frame);
    if start_byte >= byte_range.end {
        return None;
    }
    if let Some(bps) = cfg.format.bytes_per_sample() {
        let end_byte = start_byte.saturating_add(bps * ch);
        if end_byte > byte_range.end {
            return None;
        }
        let mut values = [0.0f32; 2];
        for (c, val) in values.iter_mut().enumerate().take(ch) {
            let off = start_byte + c * bps;
            *val = decode_single_pcm_sample(cfg.format, &data[off..off + bps]);
        }
        let peak = values[..ch].iter().fold(0.0f32, |acc, &v| if v.is_finite() { acc.max(v.abs()) } else { acc });
        let peak_dbfs = if peak > 1e-6 { 20.0 * peak.log10() } else { -120.0 };
        Some(InspectedSample {
            frame,
            byte_range: start_byte..end_byte,
            values,
            channel_count: ch,
            peak_dbfs,
        })
    } else {
        let end_byte = cfg.frame_to_byte_offset(frame.saturating_add(1)).max(start_byte + 1).min(byte_range.end);
        Some(InspectedSample {
            frame,
            byte_range: start_byte..end_byte,
            values: [0.0; 2],
            channel_count: ch,
            peak_dbfs: -120.0,
        })
    }
}

/// Ensures `ChannelLayout` is re-used consistently in callers.
#[allow(dead_code)]
pub(crate) fn _check_channel_count(layout: ChannelLayout) -> usize {
    layout.channel_count()
}
