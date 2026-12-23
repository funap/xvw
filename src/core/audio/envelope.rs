//! Streaming min/max/RMS waveform envelope builder coupled with windowed safety analysis.

use super::AudioDecodeConfig;
use super::decoder::StreamingDecoder;
use super::header::{DetectedAudioHeader, detect_audio_header};
use super::safety::{AudioSafetyMap, SafetyWindow, SafetyWindowAccumulator, recommended_window_frames};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Default target number of envelope buckets across the analyzed range.
pub const DEFAULT_TARGET_BUCKETS: usize = 4096;

/// Summary of decoded amplitude values over a contiguous span of frames for one channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PeakBucket {
    pub min: f32,
    pub max: f32,
    pub rms: f32,
    pub has_non_finite: bool,
}

impl Default for PeakBucket {
    fn default() -> Self {
        Self {
            min: 0.0,
            max: 0.0,
            rms: 0.0,
            has_non_finite: false,
        }
    }
}

/// Channel-major min/max/RMS envelope pyramid base layer.
#[derive(Clone, Debug, Default)]
pub struct AudioEnvelope {
    pub channels: usize,
    pub total_frames: usize,
    pub frames_per_bucket: usize,
    /// Outer index = channel (`0..channels`), inner index = bucket index.
    pub buckets: Vec<Vec<PeakBucket>>,
}

impl AudioEnvelope {
    /// Aggregates envelope buckets covering `[start_frame, end_frame)` for `channel`.
    pub fn aggregate_range(&self, channel: usize, start_frame: usize, end_frame: usize) -> Option<PeakBucket> {
        let ch_buckets = self.buckets.get(channel)?;
        if ch_buckets.is_empty() || self.frames_per_bucket == 0 || start_frame >= end_frame || start_frame >= self.total_frames {
            return None;
        }
        let first = (start_frame / self.frames_per_bucket).min(ch_buckets.len() - 1);
        let last = ((end_frame.saturating_sub(1)) / self.frames_per_bucket).min(ch_buckets.len() - 1);
        let mut min_v = f32::INFINITY;
        let mut max_v = f32::NEG_INFINITY;
        let mut rms_sq_sum = 0.0f64;
        let mut count = 0usize;
        let mut has_non_finite = false;

        for b in &ch_buckets[first..=last] {
            if b.has_non_finite {
                has_non_finite = true;
            }
            if b.min.is_finite() && b.min < min_v {
                min_v = b.min;
            }
            if b.max.is_finite() && b.max > max_v {
                max_v = b.max;
            }
            if b.rms.is_finite() {
                rms_sq_sum += (b.rms as f64) * (b.rms as f64);
                count += 1;
            }
        }
        if !min_v.is_finite() {
            min_v = 0.0;
        }
        if !max_v.is_finite() {
            max_v = 0.0;
        }
        let rms = if count > 0 { (rms_sq_sum / count as f64).sqrt() as f32 } else { 0.0 };
        Some(PeakBucket {
            min: min_v,
            max: max_v,
            rms,
            has_non_finite,
        })
    }
}

/// Complete result of a single background analysis pass.
#[derive(Clone, Debug)]
pub struct AudioAnalysisResult {
    pub envelope: Arc<AudioEnvelope>,
    pub safety: Arc<AudioSafetyMap>,
    pub total_frames: usize,
    pub byte_range: Range<usize>,
    #[allow(dead_code)]
    pub config: AudioDecodeConfig,
    pub detected_header: Option<DetectedAudioHeader>,
}

struct BucketAccumulator {
    min: f32,
    max: f32,
    sum_sq: f64,
    count: usize,
    has_non_finite: bool,
}

impl Default for BucketAccumulator {
    fn default() -> Self {
        Self {
            min: f32::INFINITY,
            max: f32::NEG_INFINITY,
            sum_sq: 0.0,
            count: 0,
            has_non_finite: false,
        }
    }
}

impl BucketAccumulator {
    #[inline]
    fn push(&mut self, sample: f32) {
        if !sample.is_finite() {
            self.has_non_finite = true;
            return;
        }
        if sample < self.min {
            self.min = sample;
        }
        if sample > self.max {
            self.max = sample;
        }
        self.sum_sq += (sample as f64) * (sample as f64);
        self.count += 1;
    }

    #[inline]
    fn finish(&mut self) -> PeakBucket {
        let out = if self.count == 0 {
            PeakBucket {
                min: 0.0,
                max: 0.0,
                rms: 0.0,
                has_non_finite: self.has_non_finite,
            }
        } else {
            PeakBucket {
                min: self.min,
                max: self.max,
                rms: (self.sum_sq / self.count as f64).sqrt() as f32,
                has_non_finite: self.has_non_finite,
            }
        };
        *self = Self::default();
        out
    }
}

/// Runs a single streaming pass over `config.effective_byte_range(data.len())` to build both the
/// [`AudioEnvelope`] and [`AudioSafetyMap`]. Returns `None` if `cancel` is triggered.
pub fn build_analysis_cancellable(data: &[u8], config: &AudioDecodeConfig, target_buckets: usize, cancel: Option<&AtomicBool>) -> Option<AudioAnalysisResult> {
    let cfg = config.sanitized();
    let byte_range = cfg.effective_byte_range(data.len());
    let detected_header = detect_audio_header(data, byte_range.start).or_else(|| detect_audio_header(data, 0));
    let active = &data[byte_range.clone()];
    let ch = cfg.channels.channel_count();
    let estimated_frames = cfg.estimate_total_frames(active.len());

    if active.is_empty() || estimated_frames == 0 {
        return Some(AudioAnalysisResult {
            envelope: Arc::new(AudioEnvelope {
                channels: ch,
                total_frames: 0,
                frames_per_bucket: 1,
                buckets: (0..ch).map(|_| Vec::new()).collect(),
            }),
            safety: Arc::new(AudioSafetyMap::default()),
            total_frames: 0,
            byte_range,
            config: cfg,
            detected_header,
        });
    }

    let target = target_buckets.max(64);
    let frames_per_bucket = estimated_frames.div_ceil(target).max(1);
    let window_frames = recommended_window_frames(cfg.sample_rate);

    let mut bucket_acc = [BucketAccumulator::default(), BucketAccumulator::default()];
    let mut bucket_fill = 0usize;
    let mut buckets: Vec<Vec<PeakBucket>> = (0..ch)
        .map(|_| Vec::with_capacity(estimated_frames.div_ceil(frames_per_bucket).min(target + 16)))
        .collect();

    let mut safety_acc = SafetyWindowAccumulator::new(ch, cfg.sample_rate, 0);
    let mut safety_windows: Vec<SafetyWindow> = Vec::with_capacity(estimated_frames.div_ceil(window_frames));

    let mut decoder = StreamingDecoder::new(active, &cfg);
    let mut chunk = Vec::with_capacity(4096 * ch);
    let mut total_frames = 0usize;

    loop {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return None;
        }
        let read = decoder.read_frames(&mut chunk, 4096);
        if read == 0 {
            break;
        }
        for frame_idx in 0..read {
            let frame_slice = &chunk[frame_idx * ch..(frame_idx + 1) * ch];
            for (c, &sample) in frame_slice.iter().enumerate() {
                bucket_acc[c].push(sample);
            }
            bucket_fill += 1;
            if bucket_fill >= frames_per_bucket {
                for (c, ch_buckets) in buckets.iter_mut().enumerate().take(ch) {
                    ch_buckets.push(bucket_acc[c].finish());
                }
                bucket_fill = 0;
            }

            safety_acc.push_frame(frame_slice);
            total_frames += 1;
            if safety_acc.frame_count() >= window_frames {
                safety_windows.push(safety_acc.finish(total_frames));
            }
        }
    }

    if bucket_fill > 0 {
        for (c, ch_buckets) in buckets.iter_mut().enumerate().take(ch) {
            ch_buckets.push(bucket_acc[c].finish());
        }
    }
    if safety_acc.frame_count() > 0 {
        safety_windows.push(safety_acc.finish(total_frames));
    }

    let safety = AudioSafetyMap::from_windows(window_frames, total_frames, safety_windows, &cfg);
    Some(AudioAnalysisResult {
        envelope: Arc::new(AudioEnvelope {
            channels: ch,
            total_frames,
            frames_per_bucket,
            buckets,
        }),
        safety: Arc::new(safety),
        total_frames,
        byte_range,
        config: cfg,
        detected_header,
    })
}
