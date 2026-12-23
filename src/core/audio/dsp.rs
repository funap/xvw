//! Pure, hardware-independent DSP protection chain and streaming playback processor.
//!
//! Protects listeners and audio hardware from malformed floats (`NaN`/`Inf`), DC pops,
//! full-scale clipping, and harsh raw/misaligned binary noise.

use super::safety::{AudioSafetyMap, SafetyLevel};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Hard output limiter ceiling: `-3 dBFS` (`10^(-3/20) ≈ 0.7071`).
pub const LIMITER_CEILING: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// Conservative default master volume (`25%` ≈ `-12 dB`).
pub const DEFAULT_PLAYBACK_VOLUME: f32 = 0.25;
/// Smooth fade duration in milliseconds for start, pause, stop, and safety-mute transitions.
pub const FADE_DURATION_MS: f32 = 8.0;

/// Behavior when playback encounters an `Unsafe` window.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize, Default)]
pub enum SafetyPlaybackMode {
    /// Automatically fade-mute through `Unsafe` regions and resume smoothly on safe audio.
    #[default]
    MuteUnsafe,
    /// Automatically stop playback upon entering an `Unsafe` region.
    StopAtUnsafe,
    /// Play all samples while still enforcing NaN sanitization, DC blocking, and the `-3 dBFS` limiter.
    AllowAllWithLimiter,
}

impl SafetyPlaybackMode {
    #[allow(dead_code)]
    pub const ALL: &'static [SafetyPlaybackMode] = &[Self::MuteUnsafe, Self::StopAtUnsafe, Self::AllowAllWithLimiter];
}

/// First-order high-pass DC blocker (~15 Hz cutoff) preventing pops from large DC offsets.
#[derive(Clone, Copy, Debug)]
pub struct DcBlocker {
    coeff: f32,
    prev_in: [f32; 2],
    prev_out: [f32; 2],
}

impl DcBlocker {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(1_000) as f32;
        let coeff = (1.0 - (2.0 * std::f32::consts::PI * 15.0) / sr).clamp(0.90, 0.9995);
        Self {
            coeff,
            prev_in: [0.0; 2],
            prev_out: [0.0; 2],
        }
    }

    #[inline]
    pub fn reset(&mut self) {
        self.prev_in = [0.0; 2];
        self.prev_out = [0.0; 2];
    }

    #[inline]
    pub fn process(&mut self, channel: usize, x: f32) -> f32 {
        let c = channel.min(1);
        let safe_x = if x.is_finite() { x } else { 0.0 };
        let y = safe_x - self.prev_in[c] + self.coeff * self.prev_out[c];
        self.prev_in[c] = safe_x;
        self.prev_out[c] = if y.is_finite() { y } else { 0.0 };
        self.prev_out[c]
    }
}

/// Sanitizes non-finite samples and applies smooth `tanh` soft clipping bounded at `-3 dBFS`.
#[inline]
pub fn soft_limit(sample: f32) -> f32 {
    if !sample.is_finite() {
        return 0.0;
    }
    let shaped = (sample / LIMITER_CEILING).tanh() * LIMITER_CEILING;
    shaped.clamp(-LIMITER_CEILING, LIMITER_CEILING)
}

/// Decoded interleaved playback buffer paired with its safety map and source rate.
#[derive(Clone, Debug)]
pub struct PlaybackSource {
    /// Interleaved `f32` samples (`frames * channels`).
    pub samples: Arc<[f32]>,
    pub channels: usize,
    pub sample_rate: u32,
    pub total_frames: usize,
    /// Absolute frame offset of `samples[0]` relative to the analyzed `AudioSafetyMap`.
    pub base_frame_offset: usize,
    pub safety: Arc<AudioSafetyMap>,
}

/// Output metrics from a single [`PlaybackProcessor::render_stereo`] call.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ProcessOutput {
    pub frames_written: usize,
    pub source_frame: usize,
    pub finished: bool,
    pub is_safety_muted: bool,
    pub peak_l: f32,
    pub peak_r: f32,
}

/// Stateful stereo renderer that resamples, enforces safety rules, DC-blocks, fades, and limits.
pub struct PlaybackProcessor {
    source: PlaybackSource,
    output_sample_rate: u32,
    start_frame: usize,
    end_frame: usize,
    /// Current fractional frame position relative to `source.samples` (`0.0..source.total_frames`).
    phase: f64,
    volume: f32,
    looping: bool,
    safety_mode: SafetyPlaybackMode,
    dc_blocker: DcBlocker,
    ramp_gain: f32,
    ramp_step: f32,
    is_safety_muted: bool,
    finished: bool,
}

impl PlaybackProcessor {
    pub fn new(
        source: PlaybackSource,
        output_sample_rate: u32,
        start_rel_frame: usize,
        end_rel_frame: usize,
        volume: f32,
        looping: bool,
        safety_mode: SafetyPlaybackMode,
    ) -> Self {
        let out_sr = output_sample_rate.max(1_000);
        let max_frame = source.total_frames;
        let s = start_rel_frame.min(max_frame);
        let e = end_rel_frame.clamp(s, max_frame);
        let fade_frames = ((out_sr as f32 * FADE_DURATION_MS) / 1000.0).max(16.0);
        Self {
            source,
            output_sample_rate: out_sr,
            start_frame: s,
            end_frame: e,
            phase: s as f64,
            volume: volume.clamp(0.0, 1.0),
            looping,
            safety_mode,
            dc_blocker: DcBlocker::new(out_sr),
            ramp_gain: 0.0,
            ramp_step: 1.0 / fade_frames,
            is_safety_muted: false,
            finished: s >= e,
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
    }

    pub fn set_looping(&mut self, looping: bool) {
        self.looping = looping;
    }

    pub fn set_safety_mode(&mut self, mode: SafetyPlaybackMode) {
        self.safety_mode = mode;
    }

    /// Reads an interpolated stereo sample pair from `source.samples` at fractional `pos`.
    fn sample_stereo_at(&self, pos: f64) -> (f32, f32) {
        let ch = self.source.channels.max(1);
        let total = self.source.total_frames;
        if total == 0 {
            return (0.0, 0.0);
        }
        let i0 = (pos.floor() as usize).min(total - 1);
        let i1 = (i0 + 1).min(total - 1);
        let frac = (pos - i0 as f64).clamp(0.0, 1.0) as f32;
        let sanitize = |v: f32| if v.is_finite() { v } else { 0.0 };

        let l0 = sanitize(self.source.samples[i0 * ch]);
        let l1 = sanitize(self.source.samples[i1 * ch]);
        let l = l0 + (l1 - l0) * frac;

        let r = if ch >= 2 {
            let r0 = sanitize(self.source.samples[i0 * ch + 1]);
            let r1 = sanitize(self.source.samples[i1 * ch + 1]);
            r0 + (r1 - r0) * frac
        } else {
            l
        };
        (l, r)
    }

    /// Renders `out_stereo.len() / 2` interleaved stereo frames into `out_stereo`.
    pub fn render_stereo(&mut self, out_stereo: &mut [f32]) -> ProcessOutput {
        let num_frames = out_stereo.len() / 2;
        let step = self.source.sample_rate.max(1) as f64 / self.output_sample_rate as f64;
        let mut peak_l = 0.0f32;
        let mut peak_r = 0.0f32;
        let mut written = 0usize;

        for i in 0..num_frames {
            if self.finished {
                out_stereo[i * 2] = 0.0;
                out_stereo[i * 2 + 1] = 0.0;
                continue;
            }

            if self.phase >= self.end_frame as f64 {
                if self.looping && self.end_frame > self.start_frame {
                    self.phase = self.start_frame as f64;
                    self.dc_blocker.reset();
                } else {
                    self.finished = true;
                    out_stereo[i * 2] = 0.0;
                    out_stereo[i * 2 + 1] = 0.0;
                    continue;
                }
            }

            let cur_rel = self.phase.floor() as usize;
            let abs_frame = self.source.base_frame_offset.saturating_add(cur_rel);
            let level = self.source.safety.level_at_frame(abs_frame);

            let safety_mute = match self.safety_mode {
                SafetyPlaybackMode::MuteUnsafe => level == SafetyLevel::Unsafe,
                SafetyPlaybackMode::StopAtUnsafe => {
                    if level == SafetyLevel::Unsafe {
                        self.finished = true;
                        self.is_safety_muted = true;
                        out_stereo[i * 2] = 0.0;
                        out_stereo[i * 2 + 1] = 0.0;
                        continue;
                    }
                    false
                }
                SafetyPlaybackMode::AllowAllWithLimiter => false,
            };
            self.is_safety_muted = safety_mute;

            let target_gain = if safety_mute { 0.0 } else { 1.0 };
            if self.ramp_gain < target_gain {
                self.ramp_gain = (self.ramp_gain + self.ramp_step).min(target_gain);
            } else if self.ramp_gain > target_gain {
                self.ramp_gain = (self.ramp_gain - self.ramp_step).max(target_gain);
            }

            let (raw_l, raw_r) = self.sample_stereo_at(self.phase);
            let dc_l = self.dc_blocker.process(0, raw_l);
            let dc_r = self.dc_blocker.process(1, raw_r);
            let gain = self.volume * self.ramp_gain;
            let out_l = soft_limit(dc_l * gain);
            let out_r = soft_limit(dc_r * gain);

            out_stereo[i * 2] = out_l;
            out_stereo[i * 2 + 1] = out_r;
            peak_l = peak_l.max(out_l.abs());
            peak_r = peak_r.max(out_r.abs());

            self.phase += step;
            written += 1;
        }

        let current_abs = self
            .source
            .base_frame_offset
            .saturating_add((self.phase.floor() as usize).min(self.source.total_frames));

        ProcessOutput {
            frames_written: written,
            source_frame: current_abs,
            finished: self.finished,
            is_safety_muted: self.is_safety_muted,
            peak_l,
            peak_r,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::audio::{AudioDecodeConfig, SafetyReason, SafetyWindow};

    fn make_source(samples: Vec<f32>, sample_rate: u32, level: SafetyLevel) -> PlaybackSource {
        let total = samples.len();
        let cfg = AudioDecodeConfig {
            sample_rate,
            ..Default::default()
        };
        let win = SafetyWindow {
            start_frame: 0,
            end_frame: total,
            level,
            reason: if level == SafetyLevel::Unsafe {
                SafetyReason::HarshNoiseOrMisaligned
            } else {
                SafetyReason::Clean
            },
            rms: 0.3,
            peak: 0.5,
            dc_offset: 0.0,
            lag1_corr: 0.9,
            clip_ratio: 0.0,
            impossible_zc_ratio: 0.0,
        };
        let safety = Arc::new(AudioSafetyMap::from_windows(total.max(1), total, vec![win], &cfg));
        PlaybackSource {
            samples: samples.into(),
            channels: 1,
            sample_rate,
            total_frames: total,
            base_frame_offset: 0,
            safety,
        }
    }

    #[test]
    fn soft_limiter_sanitizes_and_clamps_ceiling() {
        assert_eq!(soft_limit(f32::NAN), 0.0);
        assert_eq!(soft_limit(f32::INFINITY), 0.0);
        assert_eq!(soft_limit(f32::NEG_INFINITY), 0.0);
        assert!(soft_limit(100.0) <= LIMITER_CEILING);
        assert!(soft_limit(-100.0) >= -LIMITER_CEILING);
    }

    #[test]
    fn dc_blocker_attenuates_constant_offset() {
        let mut dc = DcBlocker::new(44_100);
        let mut last = 1.0f32;
        for _ in 0..8000 {
            last = dc.process(0, 0.8);
        }
        assert!(last.abs() < 0.05, "DC offset should decay, got {last}");
    }

    #[test]
    fn mute_unsafe_and_stop_at_unsafe_behave_safely() {
        let src = make_source(vec![0.5; 2000], 44_100, SafetyLevel::Unsafe);
        let mut out = vec![0.0f32; 1024];

        let mut mute_proc = PlaybackProcessor::new(src.clone(), 44_100, 0, 2000, 1.0, false, SafetyPlaybackMode::MuteUnsafe);
        let res = mute_proc.render_stereo(&mut out);
        assert!(res.is_safety_muted);
        assert!(out.iter().all(|&s| s.abs() < 1e-6), "unsafe window must stay muted");

        let mut stop_proc = PlaybackProcessor::new(src, 44_100, 0, 2000, 1.0, false, SafetyPlaybackMode::StopAtUnsafe);
        let res_stop = stop_proc.render_stereo(&mut out);
        assert!(res_stop.finished);
        assert!(res_stop.is_safety_muted);
        assert_eq!(res_stop.frames_written, 0);
    }

    #[test]
    fn resampling_advances_at_expected_ratio() {
        let src = make_source(vec![0.0; 24_000], 24_000, SafetyLevel::Safe);
        let mut proc = PlaybackProcessor::new(src, 48_000, 0, 24_000, 0.5, false, SafetyPlaybackMode::MuteUnsafe);
        let mut out = vec![0.0f32; 2000]; // 1000 stereo output frames = 500 source frames
        let res = proc.render_stereo(&mut out);
        assert!((res.source_frame as isize - 500).abs() <= 2);
        assert!(!res.finished);
    }
}
