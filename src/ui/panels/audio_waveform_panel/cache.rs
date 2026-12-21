//! Cache key and container for pre-rendered waveform GPU images.

use crate::core::audio::AudioDecodeConfig;
use gpui_kit::RenderImage;
use std::sync::Arc;

/// Type-safe cache key for rendered audio waveform raster images.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WaveformCacheKey {
    pub config: AudioDecodeConfig,
    pub state_id: usize,
    pub analysis_id: u64,
    pub view_start_frame_bits: u64,
    pub frames_per_pixel_bits: u64,
    pub width_bits: u32,
    pub height_bits: u32,
    pub scale_factor_bits: u32,
    pub vertical_gain_bits: u32,
    pub is_dark: bool,
}

impl WaveformCacheKey {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        config: AudioDecodeConfig,
        state_id: usize,
        analysis_id: u64,
        view_start_frame: f64,
        frames_per_pixel: f64,
        width: f32,
        height: f32,
        scale_factor: f32,
        vertical_gain: f32,
        is_dark: bool,
    ) -> Self {
        Self {
            config,
            state_id,
            analysis_id,
            view_start_frame_bits: view_start_frame.to_bits(),
            frames_per_pixel_bits: frames_per_pixel.to_bits(),
            width_bits: width.to_bits(),
            height_bits: height.to_bits(),
            scale_factor_bits: scale_factor.to_bits(),
            vertical_gain_bits: vertical_gain.to_bits(),
            is_dark,
        }
    }
}

pub type CachedWaveformImage = (Arc<RenderImage>, WaveformCacheKey);
