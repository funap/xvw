//! Windowed audio safety classification to guard against playing raw code, compressed blobs,
//! misaligned PCM, wrong-endian samples, or corrupted floating-point values.

use super::AudioDecodeConfig;
use serde::{Deserialize, Serialize};

/// Classification of how safe a decoded window is to play through audio hardware.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize, Default)]
pub enum SafetyLevel {
    #[default]
    Safe,
    Caution,
    Unsafe,
}

/// Specific diagnostic reason behind a window's [`SafetyLevel`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize, Default)]
pub enum SafetyReason {
    #[default]
    Clean,
    Silent,
    NonFiniteFloat,
    OutOfRangeFloat,
    SevereClipping,
    HarshNoiseOrMisaligned,
    ModerateClipping,
    HighDcOffset,
    LowCorrelationNoise,
}

impl SafetyReason {
    /// Short key suffix used for i18n lookup (`panel.audio.reason.<key>`).
    #[cfg(test)]
    pub const fn i18n_key(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::Silent => "silent",
            Self::NonFiniteFloat => "non_finite",
            Self::OutOfRangeFloat => "out_of_range",
            Self::SevereClipping => "severe_clipping",
            Self::HarshNoiseOrMisaligned => "harsh_noise",
            Self::ModerateClipping => "moderate_clipping",
            Self::HighDcOffset => "high_dc",
            Self::LowCorrelationNoise => "low_corr",
        }
    }
}

/// Analyzed metrics and classification for a single window of frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SafetyWindow {
    pub start_frame: usize,
    pub end_frame: usize,
    pub level: SafetyLevel,
    pub reason: SafetyReason,
    pub rms: f32,
    pub peak: f32,
    pub dc_offset: f32,
    pub lag1_corr: f32,
    pub clip_ratio: f32,
}

/// Contiguous frame/byte span considered safe to audition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SafeSpan {
    pub start_frame: usize,
    pub end_frame: usize,
    pub start_byte: usize,
    pub end_byte: usize,
    /// `true` when at least one window in the span contains non-silent signal energy.
    pub has_signal: bool,
}

/// Summary map of per-window safety classifications across an analyzed audio range.
#[derive(Clone, Debug, Default)]
pub struct AudioSafetyMap {
    pub window_frames: usize,
    pub total_frames: usize,
    pub windows: Vec<SafetyWindow>,
    pub safe_spans: Vec<SafeSpan>,
    pub safe_ratio: f32,
    pub caution_ratio: f32,
    pub unsafe_ratio: f32,
}

impl AudioSafetyMap {
    /// Builds an [`AudioSafetyMap`] from finished windows and computes merged safe spans & ratios.
    pub fn from_windows(window_frames: usize, total_frames: usize, windows: Vec<SafetyWindow>, config: &AudioDecodeConfig) -> Self {
        let mut safe_frames = 0usize;
        let mut caution_frames = 0usize;
        let mut unsafe_frames = 0usize;
        let mut safe_spans: Vec<SafeSpan> = Vec::new();

        for w in &windows {
            let len = w.end_frame.saturating_sub(w.start_frame);
            match w.level {
                SafetyLevel::Safe => {
                    safe_frames += len;
                    let is_signal = w.reason != SafetyReason::Silent;
                    if let Some(last) = safe_spans.last_mut()
                        && last.end_frame == w.start_frame
                    {
                        last.end_frame = w.end_frame;
                        last.end_byte = config.frame_to_byte_offset(w.end_frame);
                        last.has_signal |= is_signal;
                    } else {
                        safe_spans.push(SafeSpan {
                            start_frame: w.start_frame,
                            end_frame: w.end_frame,
                            start_byte: config.frame_to_byte_offset(w.start_frame),
                            end_byte: config.frame_to_byte_offset(w.end_frame),
                            has_signal: is_signal,
                        });
                    }
                }
                SafetyLevel::Caution => caution_frames += len,
                SafetyLevel::Unsafe => unsafe_frames += len,
            }
        }

        let denom = total_frames.max(1) as f32;
        Self {
            window_frames: window_frames.max(1),
            total_frames,
            windows,
            safe_spans,
            safe_ratio: safe_frames as f32 / denom,
            caution_ratio: caution_frames as f32 / denom,
            unsafe_ratio: unsafe_frames as f32 / denom,
        }
    }

    /// Returns the window covering `frame`, if present.
    #[inline]
    pub fn window_at_frame(&self, frame: usize) -> Option<&SafetyWindow> {
        if self.windows.is_empty() || frame >= self.total_frames {
            return None;
        }
        let idx = (frame / self.window_frames).min(self.windows.len() - 1);
        let w = &self.windows[idx];
        if frame >= w.start_frame && frame < w.end_frame {
            Some(w)
        } else {
            self.windows.iter().find(|win| frame >= win.start_frame && frame < win.end_frame)
        }
    }

    /// Returns the safety level covering `frame`.
    #[inline]
    pub fn level_at_frame(&self, frame: usize) -> SafetyLevel {
        self.window_at_frame(frame).map_or(SafetyLevel::Safe, |w| w.level)
    }

    /// Returns the safe span containing `frame`, if any.
    pub fn safe_span_containing(&self, frame: usize) -> Option<SafeSpan> {
        self.safe_spans.iter().copied().find(|s| frame >= s.start_frame && frame < s.end_frame)
    }

    /// Finds the next safe span starting after `frame`, preferring non-silent spans.
    pub fn next_safe_span(&self, frame: usize) -> Option<SafeSpan> {
        self.safe_spans
            .iter()
            .copied()
            .find(|s| s.start_frame > frame && s.has_signal)
            .or_else(|| self.safe_spans.iter().copied().find(|s| s.start_frame > frame))
            .or_else(|| self.safe_spans.iter().copied().find(|s| s.has_signal))
            .or_else(|| self.safe_spans.first().copied())
    }

    /// Finds the previous safe span starting before `frame`, preferring non-silent spans.
    pub fn prev_safe_span(&self, frame: usize) -> Option<SafeSpan> {
        self.safe_spans
            .iter()
            .copied()
            .rev()
            .find(|s| s.start_frame < frame && s.has_signal)
            .or_else(|| self.safe_spans.iter().copied().rev().find(|s| s.start_frame < frame))
            .or_else(|| self.safe_spans.iter().copied().rev().find(|s| s.has_signal))
            .or_else(|| self.safe_spans.last().copied())
    }

    /// Returns the worst safety level across `[start_frame, end_frame)`.
    pub fn worst_level_in_range(&self, start_frame: usize, end_frame: usize) -> SafetyLevel {
        if self.windows.is_empty() || start_frame >= end_frame {
            return SafetyLevel::Safe;
        }
        let first_idx = (start_frame / self.window_frames).min(self.windows.len() - 1);
        let last_idx = ((end_frame.saturating_sub(1)) / self.window_frames).min(self.windows.len() - 1);
        let mut worst = SafetyLevel::Safe;
        for w in &self.windows[first_idx..=last_idx] {
            if w.level > worst {
                worst = w.level;
            }
            if worst == SafetyLevel::Unsafe {
                break;
            }
        }
        worst
    }
}

/// Streaming accumulator for computing a [`SafetyWindow`] across interleaved channel frames.
pub struct SafetyWindowAccumulator {
    channels: usize,
    start_frame: usize,
    frame_count: usize,
    sample_count: usize,
    has_non_finite: bool,
    peak: f64,
    sum: f64,
    sum_sq: f64,
    min_val: f64,
    max_val: f64,
    clip_count: usize,
    prev_sample: [Option<f64>; 2],
    pair_count: usize,
    diff_sq_sum: f64,
    lag1_xy_sum: f64,
    lag1_x_sum: f64,
    lag1_y_sum: f64,
    lag1_x2_sum: f64,
    lag1_y2_sum: f64,
}

impl SafetyWindowAccumulator {
    pub fn new(channels: usize, start_frame: usize) -> Self {
        Self {
            channels: channels.clamp(1, 2),
            start_frame,
            frame_count: 0,
            sample_count: 0,
            has_non_finite: false,
            peak: 0.0,
            sum: 0.0,
            sum_sq: 0.0,
            min_val: f64::INFINITY,
            max_val: f64::NEG_INFINITY,
            clip_count: 0,
            prev_sample: [None; 2],
            pair_count: 0,
            diff_sq_sum: 0.0,
            lag1_xy_sum: 0.0,
            lag1_x_sum: 0.0,
            lag1_y_sum: 0.0,
            lag1_x2_sum: 0.0,
            lag1_y2_sum: 0.0,
        }
    }

    pub fn push_frame(&mut self, frame: &[f32]) {
        self.frame_count += 1;
        for (c, &raw) in frame.iter().enumerate().take(self.channels) {
            self.sample_count += 1;
            if !raw.is_finite() {
                self.has_non_finite = true;
                self.prev_sample[c] = None;
                continue;
            }
            let v = raw as f64;
            let abs_v = v.abs();
            if abs_v > self.peak {
                self.peak = abs_v;
            }
            if v < self.min_val {
                self.min_val = v;
            }
            if v > self.max_val {
                self.max_val = v;
            }
            self.sum += v;
            self.sum_sq += v * v;
            if abs_v >= 0.995 {
                self.clip_count += 1;
            }
            if let Some(prev) = self.prev_sample[c] {
                let d = v - prev;
                self.diff_sq_sum += d * d;
                self.lag1_xy_sum += prev * v;
                self.lag1_x_sum += prev;
                self.lag1_y_sum += v;
                self.lag1_x2_sum += prev * prev;
                self.lag1_y2_sum += v * v;
                self.pair_count += 1;
            }
            self.prev_sample[c] = Some(v);
        }
    }

    pub fn frame_count(&self) -> usize {
        self.frame_count
    }

    pub fn finish(&mut self, next_start_frame: usize) -> SafetyWindow {
        let start_frame = self.start_frame;
        let end_frame = start_frame + self.frame_count;
        let n = self.sample_count.max(1) as f64;
        let dc_offset = (self.sum / n) as f32;
        let rms = (self.sum_sq / n).sqrt() as f32;
        let peak = self.peak as f32;
        let p2p = if self.max_val >= self.min_val {
            (self.max_val - self.min_val) as f32
        } else {
            0.0
        };
        let clip_ratio = self.clip_count as f32 / n as f32;

        let (lag1_corr, diff_rms) = if self.pair_count > 1 {
            let p = self.pair_count as f64;
            let cov = self.lag1_xy_sum - (self.lag1_x_sum * self.lag1_y_sum) / p;
            let var_x = (self.lag1_x2_sum - (self.lag1_x_sum * self.lag1_x_sum) / p).max(0.0);
            let var_y = (self.lag1_y2_sum - (self.lag1_y_sum * self.lag1_y_sum) / p).max(0.0);
            let denom = (var_x * var_y).sqrt();
            let corr = if denom > 1e-12 { (cov / denom).clamp(-1.0, 1.0) } else { 1.0 };
            let dr = (self.diff_sq_sum / p).sqrt();
            (corr as f32, dr as f32)
        } else {
            (1.0, 0.0)
        };

        let (level, reason) = classify_metrics(self.has_non_finite, rms, peak, p2p, dc_offset, lag1_corr, diff_rms, clip_ratio);

        // Reset for next window reuse
        *self = Self::new(self.channels, next_start_frame);

        SafetyWindow {
            start_frame,
            end_frame,
            level,
            reason,
            rms,
            peak,
            dc_offset,
            lag1_corr,
            clip_ratio,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn classify_metrics(
    has_non_finite: bool,
    rms: f32,
    peak: f32,
    peak_to_peak: f32,
    dc_offset: f32,
    lag1_corr: f32,
    diff_rms: f32,
    clip_ratio: f32,
) -> (SafetyLevel, SafetyReason) {
    if has_non_finite {
        return (SafetyLevel::Unsafe, SafetyReason::NonFiniteFloat);
    }
    if peak > 1.5 {
        return (SafetyLevel::Unsafe, SafetyReason::OutOfRangeFloat);
    }
    if peak < 0.002 && peak_to_peak < 0.002 {
        return (SafetyLevel::Safe, SafetyReason::Silent);
    }
    // Constant or near-constant signal with large DC offset (e.g. ASCII spaces/text).
    if peak_to_peak < 0.02 && dc_offset.abs() > 0.5 {
        return (SafetyLevel::Caution, SafetyReason::HighDcOffset);
    }
    let step_ratio = if rms > 1e-5 { diff_rms / rms } else { 0.0 };
    if (rms > 0.25 && lag1_corr < 0.15) || (step_ratio > 1.35 && rms > 0.22) {
        return (SafetyLevel::Unsafe, SafetyReason::HarshNoiseOrMisaligned);
    }
    if clip_ratio > 0.25 && rms > 0.50 {
        return (SafetyLevel::Unsafe, SafetyReason::SevereClipping);
    }
    if clip_ratio > 0.05 {
        return (SafetyLevel::Caution, SafetyReason::ModerateClipping);
    }
    if dc_offset.abs() > 0.30 {
        return (SafetyLevel::Caution, SafetyReason::HighDcOffset);
    }
    if rms > 0.15 && lag1_corr < 0.25 {
        return (SafetyLevel::Caution, SafetyReason::LowCorrelationNoise);
    }
    (SafetyLevel::Safe, SafetyReason::Clean)
}

/// Computes an appropriate safety window length in frames (~20ms, clamped to `[256, 2048]`).
pub fn recommended_window_frames(sample_rate: u32) -> usize {
    let target = (sample_rate as usize / 50).clamp(256, 2048);
    target.next_power_of_two().clamp(256, 2048)
}
