//! Pure BGRA waveform rasterizer with safety ribbon, peak/RMS bars, and zoomed-in polyline mode.
//!
//! Pixel ordering is `[B, G, R, A]`, matching GPUI `RenderImage` / `VisualMap` conventions.

use super::envelope::AudioEnvelope;
use super::safety::{AudioSafetyMap, SafetyLevel};
use crate::core::color::RgbaColor;

/// Height in physical pixels of the top safety status ribbon (scaled by caller).
pub const SAFETY_RIBBON_BASE_HEIGHT: usize = 5;

/// Theme-derived color palette for waveform rasterization.
#[derive(Clone, Copy, Debug)]
pub struct WaveformPalette {
    pub background: RgbaColor,
    pub lane_divider: RgbaColor,
    pub zero_line: RgbaColor,
    pub wave_peak: RgbaColor,
    pub wave_rms: RgbaColor,
    pub wave_caution: RgbaColor,
    pub wave_unsafe: RgbaColor,
    pub safety_safe: RgbaColor,
    pub safety_caution: RgbaColor,
    pub safety_unsafe: RgbaColor,
    pub tint_caution: RgbaColor,
    pub tint_unsafe: RgbaColor,
}

impl Default for WaveformPalette {
    fn default() -> Self {
        Self {
            background: RgbaColor::rgb(24, 26, 31),
            lane_divider: RgbaColor::rgb(52, 56, 66),
            zero_line: RgbaColor::rgb(68, 74, 88),
            wave_peak: RgbaColor::rgb(78, 161, 243),
            wave_rms: RgbaColor::rgb(142, 202, 255),
            wave_caution: RgbaColor::rgb(240, 180, 60),
            wave_unsafe: RgbaColor::rgb(235, 87, 87),
            safety_safe: RgbaColor::rgb(52, 199, 123),
            safety_caution: RgbaColor::rgb(240, 180, 60),
            safety_unsafe: RgbaColor::rgb(235, 87, 87),
            tint_caution: RgbaColor::new(240, 180, 60, 26),
            tint_unsafe: RgbaColor::new(235, 87, 87, 36),
        }
    }
}

/// Parameters controlling a single BGRA waveform render pass.
pub struct WaveformRenderParams<'a> {
    pub width: usize,
    pub height: usize,
    pub scale_factor: f32,
    pub view_start_frame: f64,
    pub frames_per_pixel: f64,
    pub envelope: &'a AudioEnvelope,
    pub safety: &'a AudioSafetyMap,
    pub palette: WaveformPalette,
    /// Optional exact interleaved samples starting at `visible_samples_start_frame` for zoomed-in polyline mode.
    pub visible_samples: Option<&'a [f32]>,
    pub visible_samples_start_frame: usize,
    /// Vertical amplitude gain multiplier (default `1.0`).
    pub vertical_gain: f32,
}

#[inline]
fn to_bgra(c: RgbaColor) -> [u8; 4] {
    [c.b, c.g, c.r, c.a]
}

#[inline]
fn blend_bgra(dst: &mut [u8], src: RgbaColor) {
    let a = src.a as u32;
    if a == 0 {
        return;
    }
    if a == 255 {
        dst[0] = src.b;
        dst[1] = src.g;
        dst[2] = src.r;
        dst[3] = 255;
        return;
    }
    let inv = 255 - a;
    dst[0] = ((src.b as u32 * a + dst[0] as u32 * inv) / 255) as u8;
    dst[1] = ((src.g as u32 * a + dst[1] as u32 * inv) / 255) as u8;
    dst[2] = ((src.r as u32 * a + dst[2] as u32 * inv) / 255) as u8;
    dst[3] = 255;
}

#[inline]
fn set_pixel(buf: &mut [u8], width: usize, height: usize, x: isize, y: isize, color: [u8; 4]) {
    if x < 0 || y < 0 {
        return;
    }
    let ux = x as usize;
    let uy = y as usize;
    if ux >= width || uy >= height {
        return;
    }
    let idx = (uy * width + ux) * 4;
    buf[idx..idx + 4].copy_from_slice(&color);
}

#[inline]
fn blend_pixel(buf: &mut [u8], width: usize, height: usize, x: isize, y: isize, color: RgbaColor) {
    if x < 0 || y < 0 {
        return;
    }
    let ux = x as usize;
    let uy = y as usize;
    if ux >= width || uy >= height {
        return;
    }
    let idx = (uy * width + ux) * 4;
    blend_bgra(&mut buf[idx..idx + 4], color);
}

fn draw_line(buf: &mut [u8], size: (usize, usize), p0: (isize, isize), p1: (isize, isize), color: [u8; 4]) {
    let (width, height) = size;
    let (mut x0, mut y0) = p0;
    let (x1, y1) = p1;
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        set_pixel(buf, width, height, x0, y0, color);
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

/// Renders the waveform and safety ribbon into a `width * height * 4` BGRA buffer.
pub fn render_waveform_bgra(params: &WaveformRenderParams<'_>) -> Vec<u8> {
    let width = params.width;
    let height = params.height;
    if width == 0 || height == 0 {
        return Vec::new();
    }

    let bg = to_bgra(params.palette.background);
    let mut buf = vec![0u8; width * height * 4];
    for px in buf.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&bg);
    }

    let total_frames = params.envelope.total_frames;
    let channels = params.envelope.channels.clamp(1, 2);
    let ribbon_h = ((SAFETY_RIBBON_BASE_HEIGHT as f32 * params.scale_factor).round() as usize).clamp(3, height / 4 + 1);
    let body_top = ribbon_h;
    let body_h = height.saturating_sub(body_top);
    if body_h == 0 || total_frames == 0 || params.frames_per_pixel <= 0.0 {
        return buf;
    }

    let lane_h = body_h / channels;
    let gain = params.vertical_gain.clamp(0.1, 16.0);

    // Draw safety ribbon + background safety tint per column.
    let mut column_levels = vec![SafetyLevel::Safe; width];
    for (x, level_slot) in column_levels.iter_mut().enumerate() {
        let f_start_raw = params.view_start_frame + x as f64 * params.frames_per_pixel;
        let f_end_raw = f_start_raw + params.frames_per_pixel;
        if f_start_raw >= total_frames as f64 || f_end_raw <= 0.0 {
            continue;
        }
        let s = (f_start_raw.max(0.0).floor() as usize).min(total_frames.saturating_sub(1));
        let e = (f_end_raw.ceil() as usize).clamp(s + 1, total_frames);
        let level = params.safety.worst_level_in_range(s, e);
        *level_slot = level;

        let ribbon_color = to_bgra(match level {
            SafetyLevel::Safe => params.palette.safety_safe,
            SafetyLevel::Caution => params.palette.safety_caution,
            SafetyLevel::Unsafe => params.palette.safety_unsafe,
        });
        for y in 0..ribbon_h {
            let idx = (y * width + x) * 4;
            buf[idx..idx + 4].copy_from_slice(&ribbon_color);
        }

        let tint = match level {
            SafetyLevel::Safe => None,
            SafetyLevel::Caution => Some(params.palette.tint_caution),
            SafetyLevel::Unsafe => Some(params.palette.tint_unsafe),
        };
        if let Some(tint_color) = tint {
            for y in body_top..height {
                blend_pixel(&mut buf, width, height, x as isize, y as isize, tint_color);
            }
        }
    }

    // Channel lane dividers & zero lines.
    let divider_color = to_bgra(params.palette.lane_divider);
    let zero_color = to_bgra(params.palette.zero_line);
    for ch in 0..channels {
        let lane_top = body_top + ch * lane_h;
        if ch > 0 {
            for x in 0..width {
                let idx = (lane_top * width + x) * 4;
                buf[idx..idx + 4].copy_from_slice(&divider_color);
            }
        }
        let center_y = lane_top + lane_h / 2;
        if center_y < height {
            for x in 0..width {
                let idx = (center_y * width + x) * 4;
                buf[idx..idx + 4].copy_from_slice(&zero_color);
            }
        }
    }

    let sample_to_y = |sample: f32, lane_top: usize| -> isize {
        let half = (lane_h as f32 * 0.45).max(1.0);
        let center = lane_top as f32 + lane_h as f32 * 0.5;
        let clamped = if sample.is_finite() { (sample * gain).clamp(-1.0, 1.0) } else { 0.0 };
        (center - clamped * half).round() as isize
    };

    // High-zoom exact polyline mode when caller provides visible PCM samples.
    let px_per_frame = 1.0 / params.frames_per_pixel;
    if px_per_frame >= 1.5
        && let Some(samples) = params.visible_samples
        && !samples.is_empty()
    {
        let vis_count = samples.len() / channels;
        for ch in 0..channels {
            let lane_top = body_top + ch * lane_h;
            let mut prev: Option<(isize, isize)> = None;
            for i in 0..vis_count {
                let frame = params.visible_samples_start_frame + i;
                let x = ((frame as f64 - params.view_start_frame) * px_per_frame).round() as isize;
                let s = samples[i * channels + ch];
                let col_idx = x.clamp(0, width.saturating_sub(1) as isize) as usize;
                let color = if !s.is_finite() {
                    to_bgra(params.palette.wave_unsafe)
                } else {
                    match column_levels[col_idx] {
                        SafetyLevel::Safe => to_bgra(params.palette.wave_rms),
                        SafetyLevel::Caution => to_bgra(params.palette.wave_caution),
                        SafetyLevel::Unsafe => to_bgra(params.palette.wave_unsafe),
                    }
                };
                if !s.is_finite() {
                    // Draw vertical hazard marker for non-finite float samples.
                    let top = lane_top as isize + 2;
                    let bot = (lane_top + lane_h.saturating_sub(2)) as isize;
                    for y in top..=bot {
                        set_pixel(&mut buf, width, height, x, y, color);
                    }
                    prev = None;
                    continue;
                }
                let y = sample_to_y(s, lane_top);
                if let Some((px0, py0)) = prev
                    && (px0 >= -16 && px0 <= width as isize + 16 || x >= -16 && x <= width as isize + 16)
                {
                    draw_line(&mut buf, (width, height), (px0, py0), (x, y), color);
                }
                // Highlight individual sample points when zoomed in enough.
                if px_per_frame >= 5.0 {
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            set_pixel(&mut buf, width, height, x + dx, y + dy, color);
                        }
                    }
                } else {
                    set_pixel(&mut buf, width, height, x, y, color);
                }
                prev = Some((x, y));
            }
        }
        return buf;
    }

    // Standard min/max peak + inner RMS bar mode.
    for (x, &level) in column_levels.iter().enumerate() {
        let f_start_raw = params.view_start_frame + x as f64 * params.frames_per_pixel;
        let f_end_raw = f_start_raw + params.frames_per_pixel;
        if f_start_raw >= total_frames as f64 || f_end_raw <= 0.0 {
            continue;
        }
        let s = (f_start_raw.max(0.0).floor() as usize).min(total_frames.saturating_sub(1));
        let e = (f_end_raw.ceil() as usize).clamp(s + 1, total_frames);

        for ch in 0..channels {
            let lane_top = body_top + ch * lane_h;
            let Some(bucket) = params.envelope.aggregate_range(ch, s, e) else {
                continue;
            };
            let (peak_color, rms_color) = if bucket.has_non_finite {
                (to_bgra(params.palette.wave_unsafe), to_bgra(params.palette.wave_unsafe))
            } else {
                match level {
                    SafetyLevel::Safe => (to_bgra(params.palette.wave_peak), to_bgra(params.palette.wave_rms)),
                    SafetyLevel::Caution => (to_bgra(params.palette.wave_caution), to_bgra(params.palette.wave_caution)),
                    SafetyLevel::Unsafe => (to_bgra(params.palette.wave_unsafe), to_bgra(params.palette.wave_unsafe)),
                }
            };

            if bucket.has_non_finite {
                let top = lane_top as isize + 2;
                let bot = (lane_top + lane_h.saturating_sub(2)) as isize;
                for y in top..=bot {
                    set_pixel(&mut buf, width, height, x as isize, y, peak_color);
                }
                continue;
            }

            let y_top = sample_to_y(bucket.max, lane_top);
            let y_bot = sample_to_y(bucket.min, lane_top);
            let (min_y, max_y) = (y_top.min(y_bot), y_top.max(y_bot));
            for y in min_y..=max_y {
                set_pixel(&mut buf, width, height, x as isize, y, peak_color);
            }

            let y_rms_top = sample_to_y(bucket.rms, lane_top);
            let y_rms_bot = sample_to_y(-bucket.rms, lane_top);
            let (r_min, r_max) = (y_rms_top.min(y_rms_bot), y_rms_top.max(y_rms_bot));
            for y in r_min..=r_max {
                set_pixel(&mut buf, width, height, x as isize, y, rms_color);
            }
        }
    }

    buf
}
