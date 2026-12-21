//! Low-level GPUI custom element rendering the waveform image buffer, overlays, and horizontal scrollbar.

use super::AudioWaveformPanel;
use super::cache::WaveformCacheKey;
use crate::core::audio::{AudioAnalysisResult, AudioDecodeConfig, WaveformPalette, WaveformRenderParams, decode_pcm_frame_range, render_waveform_bgra};
use crate::core::color::RgbaColor;
use crate::ui::components::scrollbar::{
    SCROLLBAR_MIN_THUMB_LENGTH, SCROLLBAR_THUMB_INSET, SCROLLBAR_THUMB_RADIUS, scrollbar_thumb_color, scrollbar_track_color,
};
use gpui_kit::component::{ActiveTheme, Theme};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::ops::Range;
use std::sync::{Arc, RwLock};

/// Height of the bottom horizontal scrollbar strip inside the waveform canvas.
pub const H_SCROLLBAR_HEIGHT: f32 = 12.0;

fn hsla_to_rgba_color(hsla: Hsla) -> RgbaColor {
    let rgb = hsla.to_rgb();
    RgbaColor::new(
        (rgb.r * 255.0).clamp(0.0, 255.0) as u8,
        (rgb.g * 255.0).clamp(0.0, 255.0) as u8,
        (rgb.b * 255.0).clamp(0.0, 255.0) as u8,
        (rgb.a * 255.0).clamp(0.0, 255.0) as u8,
    )
}

pub(crate) fn waveform_palette_from_theme(theme: &Theme) -> WaveformPalette {
    let is_dark = theme.is_dark();
    let safe = RgbaColor::rgb(52, 199, 123);
    let caution = RgbaColor::rgb(240, 180, 60);
    let danger = RgbaColor::rgb(235, 87, 87);
    let bg = hsla_to_rgba_color(theme.background);
    let primary = hsla_to_rgba_color(theme.primary);
    let wave_rms = if is_dark {
        RgbaColor::rgb(primary.r.saturating_add(55), primary.g.saturating_add(55), primary.b.saturating_add(55))
    } else {
        primary
    };
    let wave_peak = if is_dark {
        primary
    } else {
        RgbaColor::new(primary.r, primary.g, primary.b, 200)
    };
    WaveformPalette {
        background: bg,
        lane_divider: hsla_to_rgba_color(theme.border),
        zero_line: hsla_to_rgba_color(theme.border.opacity(0.65)),
        wave_peak,
        wave_rms,
        wave_caution: caution,
        wave_unsafe: danger,
        safety_safe: safe,
        safety_caution: caution,
        safety_unsafe: danger,
        tint_caution: RgbaColor::new(caution.r, caution.g, caution.b, if is_dark { 24 } else { 20 }),
        tint_unsafe: RgbaColor::new(danger.r, danger.g, danger.b, if is_dark { 36 } else { 26 }),
    }
}

/// Geometry of the horizontal scrollbar thumb inside the waveform canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HorizontalScrollbarGeometry {
    pub thumb_left: f32,
    pub thumb_width: f32,
    pub max_thumb_left: f32,
    pub max_scroll_frame: f64,
}

/// Computes horizontal scrollbar thumb geometry. Returns `None` when the full waveform fits.
pub fn calc_horizontal_scrollbar(width: f32, view_start_frame: f64, visible_frames: f64, total_frames: usize) -> Option<HorizontalScrollbarGeometry> {
    if width <= 0.0 || total_frames == 0 || visible_frames <= 0.0 {
        return None;
    }
    let total = total_frames as f64;
    if visible_frames >= total {
        return None;
    }
    let max_scroll = (total - visible_frames).max(0.0);
    let ratio = (visible_frames / total).clamp(0.0, 1.0);
    let min_thumb = f64::from(f32::from(SCROLLBAR_MIN_THUMB_LENGTH)).min(width as f64);
    let thumb_w = (width as f64 * ratio).clamp(min_thumb, width as f64) as f32;
    let max_thumb_left = (width - thumb_w).max(0.0);
    let scroll_ratio = if max_scroll > 0.0 {
        (view_start_frame / max_scroll).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let thumb_left = (scroll_ratio * max_thumb_left as f64) as f32;
    Some(HorizontalScrollbarGeometry {
        thumb_left,
        thumb_width: thumb_w,
        max_thumb_left,
        max_scroll_frame: max_scroll,
    })
}

pub(crate) struct WaveformElement {
    pub(crate) panel: WeakEntity<AudioWaveformPanel>,
    pub(crate) document: Arc<RwLock<crate::core::document::Document>>,
    pub(crate) analysis: Arc<AudioAnalysisResult>,
    pub(crate) analysis_id: u64,
    pub(crate) config: AudioDecodeConfig,
    pub(crate) state_id: usize,
    pub(crate) view_start_frame: f64,
    pub(crate) frames_per_pixel: f64,
    pub(crate) vertical_gain: f32,
    pub(crate) cursor_byte: Option<usize>,
    pub(crate) selection_bytes: Option<Range<usize>>,
    pub(crate) viewport_bytes: Option<Range<usize>>,
    pub(crate) hovered_frame: Option<usize>,
    pub(crate) playhead_frame: Option<usize>,
    pub(crate) is_safety_muted: bool,
    pub(crate) is_dragging_scrollbar: bool,
    pub(crate) scrollbar_hovered: bool,
}

impl Element for WaveformElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(panel) = self.panel.upgrade() {
            panel.read(cx).last_bounds.set(Some(bounds));
        }

        let theme = cx.theme();
        let total_w = bounds.size.width.as_f32().max(0.0);
        let total_h = bounds.size.height.as_f32().max(0.0);
        let total_frames = self.analysis.total_frames;
        let visible_frames = total_w as f64 * self.frames_per_pixel;
        let show_scrollbar = calc_horizontal_scrollbar(total_w, self.view_start_frame, visible_frames, total_frames).is_some();
        let wave_h = if show_scrollbar { (total_h - H_SCROLLBAR_HEIGHT).max(0.0) } else { total_h };
        if total_w <= 1.0 || wave_h <= 1.0 {
            return;
        }

        let scale_factor = window.scale_factor();
        let phys_w = (total_w * scale_factor).round().max(1.0) as usize;
        let phys_h = (wave_h * scale_factor).round().max(1.0) as usize;
        let phys_fpp = self.frames_per_pixel / scale_factor as f64;

        let mut cached_image = None;
        if let Some(panel) = self.panel.upgrade() {
            let panel_ref = panel.read(cx);
            let cache_key = WaveformCacheKey::new(
                self.config,
                self.state_id,
                self.analysis_id,
                self.view_start_frame,
                self.frames_per_pixel,
                total_w,
                wave_h,
                scale_factor,
                self.vertical_gain,
                theme.is_dark(),
            );
            let mut cache = panel_ref.cached_image.borrow_mut();
            if let Some((img, key)) = &*cache
                && key == &cache_key
            {
                cached_image = Some(img.clone());
            }

            if cached_image.is_none() {
                let palette = waveform_palette_from_theme(theme);
                let visible_pcm = if phys_fpp <= (1.0 / 1.5) && self.config.format.supports_random_access() {
                    let s = (self.view_start_frame.max(0.0).floor() as usize).saturating_sub(2);
                    let count = (visible_frames.ceil() as usize).saturating_add(4);
                    self.document
                        .read()
                        .ok()
                        .and_then(|doc| decode_pcm_frame_range(doc.buffer().data(), &self.config, s, count).map(|vals| (s, vals)))
                } else {
                    None
                };

                let (vis_start, vis_slice) = match &visible_pcm {
                    Some((s, v)) => (*s, Some(v.as_slice())),
                    None => (0, None),
                };
                let pixels = render_waveform_bgra(&WaveformRenderParams {
                    width: phys_w,
                    height: phys_h,
                    scale_factor,
                    view_start_frame: self.view_start_frame,
                    frames_per_pixel: phys_fpp,
                    envelope: &self.analysis.envelope,
                    safety: &self.analysis.safety,
                    palette,
                    visible_samples: vis_slice,
                    visible_samples_start_frame: vis_start,
                    vertical_gain: self.vertical_gain,
                });

                if let Some(rgba_img) = image::RgbaImage::from_raw(phys_w as u32, phys_h as u32, pixels) {
                    let frame = image::Frame::new(rgba_img);
                    let render_img = Arc::new(RenderImage::new(vec![frame]));
                    *cache = Some((render_img.clone(), cache_key));
                    cached_image = Some(render_img);
                }
            }
        }

        let wave_bounds = Bounds::new(bounds.origin, size(px(total_w), px(wave_h)));
        if let Some(img) = cached_image {
            window.paint_image(wave_bounds, wave_bounds, Corners::default(), img, 0, false).ok();
        }

        let byte_range = &self.analysis.byte_range;
        let frame_to_x = |frame: f64| -> f32 { ((frame - self.view_start_frame) / self.frames_per_pixel) as f32 };
        let mut paint_range = |range: &Range<usize>, color: Hsla, border: Option<Hsla>| {
            if range.end <= byte_range.start || range.start >= byte_range.end {
                return;
            }
            let rs = range.start.max(byte_range.start);
            let re = range.end.min(byte_range.end);
            let fs = self.config.byte_offset_to_frame(rs) as f64;
            let fe = self.config.byte_offset_to_frame(re).max(self.config.byte_offset_to_frame(rs) + 1) as f64;
            let x0 = frame_to_x(fs).clamp(0.0, total_w);
            let x1 = frame_to_x(fe).clamp(0.0, total_w);
            let w = (x1 - x0).max(2.0).min(total_w - x0);
            if w > 0.0 && x0 < total_w {
                let b = Bounds::new(point(bounds.origin.x + px(x0), bounds.origin.y), size(px(w), px(wave_h)));
                window.paint_quad(fill(b, color));
                if let Some(bc) = border {
                    window.paint_quad(outline(b, bc, BorderStyle::Solid).border_widths(Edges {
                        top: px(0.0),
                        bottom: px(0.0),
                        left: px(1.0),
                        right: px(1.0),
                    }));
                }
            }
        };

        // HexView visible viewport overlay
        if let Some(vp) = &self.viewport_bytes {
            paint_range(vp, theme.primary.opacity(0.08), Some(theme.primary.opacity(0.45)));
        }

        // HexView selection overlay
        if let Some(sel) = &self.selection_bytes
            && sel.start < sel.end
        {
            paint_range(sel, theme.selection, None);
        }

        // Hover crosshair
        if let Some(hf) = self.hovered_frame {
            let hx = frame_to_x(hf as f64);
            if (0.0..=total_w).contains(&hx) {
                window.paint_quad(fill(
                    Bounds::new(point(bounds.origin.x + px(hx), bounds.origin.y), size(px(1.0), px(wave_h))),
                    theme.foreground.opacity(0.45),
                ));
            }
        }

        // HexView cursor marker
        if let Some(cb) = self.cursor_byte
            && cb >= byte_range.start
            && cb <= byte_range.end
        {
            let cf = self.config.byte_offset_to_frame(cb) as f64;
            let cx_pos = frame_to_x(cf);
            if (0.0..=total_w).contains(&cx_pos) {
                window.paint_quad(fill(
                    Bounds::new(point(bounds.origin.x + px(cx_pos), bounds.origin.y), size(px(1.5), px(wave_h))),
                    theme.caret,
                ));
            }
        }

        // Live playback playhead
        if let Some(pf) = self.playhead_frame {
            let px_pos = frame_to_x(pf as f64);
            if (0.0..=total_w).contains(&px_pos) {
                let ph_color = if self.is_safety_muted {
                    Hsla::from(Rgba {
                        r: 0.92,
                        g: 0.34,
                        b: 0.34,
                        a: 0.95,
                    })
                } else {
                    Hsla::from(Rgba {
                        r: 0.20,
                        g: 0.78,
                        b: 0.48,
                        a: 0.95,
                    })
                };
                window.paint_quad(fill(
                    Bounds::new(point(bounds.origin.x + px(px_pos), bounds.origin.y), size(px(2.0), px(wave_h))),
                    ph_color,
                ));
            }
        }

        // Horizontal scrollbar
        if let Some(geom) = calc_horizontal_scrollbar(total_w, self.view_start_frame, visible_frames, total_frames) {
            let track_y = bounds.origin.y + px(wave_h);
            let track_bounds = Bounds::new(point(bounds.origin.x, track_y), size(px(total_w), px(H_SCROLLBAR_HEIGHT)));
            window.paint_quad(fill(
                track_bounds,
                scrollbar_track_color(self.scrollbar_hovered, self.is_dragging_scrollbar, theme),
            ));

            let inset = f32::from(SCROLLBAR_THUMB_INSET);
            let thumb_bounds = Bounds::new(
                point(bounds.origin.x + px(geom.thumb_left), track_y + px(inset)),
                size(px(geom.thumb_width), px((H_SCROLLBAR_HEIGHT - inset * 2.0).max(2.0))),
            );
            window.paint_quad(
                fill(thumb_bounds, scrollbar_thumb_color(self.scrollbar_hovered, self.is_dragging_scrollbar, theme))
                    .corner_radii(Corners::all(SCROLLBAR_THUMB_RADIUS)),
            );
        }

        if self.is_dragging_scrollbar {
            let panel_weak = self.panel.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _window, cx| {
                if !phase.bubble() {
                    return;
                }
                if let Some(panel) = panel_weak.upgrade() {
                    panel.update(cx, |this, cx| {
                        if !event.dragging() {
                            this.is_dragging_scrollbar = false;
                            cx.notify();
                        } else {
                            this.update_scrollbar_drag(f32::from(event.position.x), cx);
                        }
                    });
                }
            });
            let panel_weak = self.panel.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _window, cx| {
                if !phase.bubble() || event.button != MouseButton::Left {
                    return;
                }
                if let Some(panel) = panel_weak.upgrade() {
                    panel.update(cx, |this, cx| {
                        if this.is_dragging_scrollbar {
                            this.is_dragging_scrollbar = false;
                            cx.notify();
                        }
                    });
                }
            });
        }
    }
}
