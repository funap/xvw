//! Bottom dock panel for decoding, visualizing, and safely inspecting raw binary data as audio waveforms.

pub mod cache;
pub mod element;
#[cfg(test)]
mod tests;
pub mod toolbar;

use self::cache::CachedWaveformImage;
use self::element::{H_SCROLLBAR_HEIGHT, WaveformElement, calc_horizontal_scrollbar};
use crate::app_state::AppState;
use crate::core::audio::{
    AudioAnalysisResult, AudioDecodeConfig, AudioScope, DEFAULT_PLAYBACK_VOLUME, PlaybackSource, SafeSpan, SafetyLevel, SafetyPlaybackMode, SafetyReason,
    SampleFormat, build_analysis_cancellable, decode_pcm_frame_range, decode_to_interleaved_f32_cancellable, encode_pcm16_wav,
    envelope::DEFAULT_TARGET_BUCKETS, format_duration, inspect_sample_at_frame,
};
use crate::core::dealloc::discard_in_background;
use crate::core::editor::Editor;
use crate::core::format::HexCase;
use crate::service::audio_service::{AudioPlaybackState, AudioService};
use crate::settings::appearance::Appearance;
use crate::settings::language::Language;
use crate::ui::icon::IconName;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme, Icon, StyledExt as _, WindowExt as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const CONTEXT: &str = "AudioWaveformPanel";
const MIN_FRAMES_PER_PIXEL: f64 = 1.0 / 32.0;
const MAX_PLAYBACK_DURATION_SECS: usize = 5 * 60;
const PLAYBACK_POLL_INTERVAL_MS: u64 = 33;

actions!(
    audio_waveform_panel,
    [Dismiss, TogglePlayback, PrevSafeSpan, NextSafeSpan, ZoomFit, ZoomIn, ZoomOut]
);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", Dismiss, Some("AudioWaveformPanel && !Input")),
        KeyBinding::new("space", TogglePlayback, Some("AudioWaveformPanel && !Input")),
        KeyBinding::new("[", PrevSafeSpan, Some("AudioWaveformPanel && !Input")),
        KeyBinding::new("]", NextSafeSpan, Some("AudioWaveformPanel && !Input")),
        KeyBinding::new("0", ZoomFit, Some("AudioWaveformPanel && !Input")),
        KeyBinding::new("=", ZoomIn, Some("AudioWaveformPanel && !Input")),
        KeyBinding::new("-", ZoomOut, Some("AudioWaveformPanel && !Input")),
    ]);
}

/// Events emitted by [`AudioWaveformPanel`] to coordinate with `Workspace` and `HexView`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioWaveformPanelEvent {
    NavigateTo { offset: usize },
    SelectRange { range: Range<usize> },
    RequestClose,
}

impl EventEmitter<AudioWaveformPanelEvent> for AudioWaveformPanel {}

/// Pure helper computing clamped `(view_start_frame, frames_per_pixel)` after zooming around `anchor_ratio`.
pub(crate) fn compute_zoom(current_start: f64, current_fpp: f64, factor: f64, anchor_ratio: f64, viewport_width: f64, total_frames: usize) -> (f64, f64) {
    if viewport_width <= 0.0 || total_frames == 0 {
        return (0.0, current_fpp.max(MIN_FRAMES_PER_PIXEL));
    }
    let total = total_frames as f64;
    let max_fpp = (total / viewport_width).max(MIN_FRAMES_PER_PIXEL);
    let new_fpp = (current_fpp * factor).clamp(MIN_FRAMES_PER_PIXEL, max_fpp);
    let anchor = anchor_ratio.clamp(0.0, 1.0);
    let anchor_frame = current_start + anchor * viewport_width * current_fpp;
    let new_visible = viewport_width * new_fpp;
    let max_start = (total - new_visible).max(0.0);
    let new_start = (anchor_frame - anchor * new_visible).clamp(0.0, max_start);
    (new_start, new_fpp)
}

/// Pure helper converting an X pixel coordinate inside the waveform canvas to a clamped frame index.
pub(crate) fn frame_from_x(x_rel: f32, view_start_frame: f64, frames_per_pixel: f64, total_frames: usize) -> Option<usize> {
    if total_frames == 0 || frames_per_pixel <= 0.0 {
        return None;
    }
    let raw = view_start_frame + x_rel.max(0.0) as f64 * frames_per_pixel;
    let idx = raw.floor() as isize;
    Some(idx.clamp(0, total_frames.saturating_sub(1) as isize) as usize)
}

/// Resizable bottom panel displaying decoded PCM/ADPCM waveforms and safety analysis bands.
pub struct AudioWaveformPanel {
    editor: Option<Entity<Editor>>,
    focus_handle: FocusHandle,
    config: AudioDecodeConfig,
    scope: AudioScope,
    offset_adjust: usize,
    base_scope_start: usize,
    base_scope_len: Option<usize>,
    last_state_id: usize,
    analysis: Option<Arc<AudioAnalysisResult>>,
    analysis_id: u64,
    analysis_generation: usize,
    analysis_task: Option<Task<()>>,
    analysis_cancel: Option<Arc<AtomicBool>>,
    is_analyzing: bool,
    view_start_frame: f64,
    frames_per_pixel: f64,
    vertical_gain: f32,
    hovered_frame: Option<usize>,
    is_dragging_selection: bool,
    drag_anchor_byte: Option<usize>,
    is_dragging_scrollbar: bool,
    scrollbar_hovered: bool,
    scrollbar_drag_start_x: f32,
    scrollbar_drag_start_frame: f64,
    last_bounds: Cell<Option<Bounds<Pixels>>>,
    cached_image: RefCell<Option<CachedWaveformImage>>,
    is_panel_active: bool,
    needs_analysis: bool,
    audio_service: Option<AudioService>,
    playback_state: AudioPlaybackState,
    playhead_frame: Option<usize>,
    is_safety_muted: bool,
    live_peak_l: f32,
    live_peak_r: f32,
    volume: f32,
    is_muted: bool,
    loop_playback: bool,
    safety_mode: SafetyPlaybackMode,
    playback_error: Option<String>,
    is_preparing_playback: bool,
    playback_generation: usize,
    playback_prepare_task: Option<Task<()>>,
    playback_prepare_cancel: Option<Arc<AtomicBool>>,
    playback_poll_task: Option<Task<()>>,
    _editor_subscription: Option<Subscription>,
    _hex_case_subscription: Subscription,
    _language_subscription: Subscription,
}

impl Drop for AudioWaveformPanel {
    fn drop(&mut self) {
        if let Some(cancel) = self.analysis_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        if let Some(cancel) = self.playback_prepare_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        if let Some(service) = self.audio_service.take() {
            service.stop();
        }
        if let Some(analysis) = self.analysis.take() {
            discard_in_background(analysis);
        }
    }
}

impl AudioWaveformPanel {
    pub fn new(editor: Option<Entity<Editor>>, cx: &mut Context<Self>) -> Self {
        let is_big_endian = editor.as_ref().map(|ed| ed.read(cx).options.is_big_endian).unwrap_or(false);
        let config = AudioDecodeConfig {
            format: if is_big_endian { SampleFormat::S16Be } else { SampleFormat::S16Le },
            ..Default::default()
        };
        let audio_service = cx.try_global::<AppState>().map(|s| s.audio_service.clone());
        let _editor_subscription = editor.as_ref().map(|ed| Self::subscribe_editor(ed, cx));
        let _hex_case_subscription = cx.observe_global::<HexCase>(|_, cx| cx.notify());
        let _language_subscription = cx.observe_global::<Language>(|_, cx| cx.notify());

        Self {
            editor,
            focus_handle: cx.focus_handle(),
            config,
            scope: AudioScope::WholeFile,
            offset_adjust: 0,
            base_scope_start: 0,
            base_scope_len: None,
            last_state_id: 0,
            analysis: None,
            analysis_id: 0,
            analysis_generation: 0,
            analysis_task: None,
            analysis_cancel: None,
            is_analyzing: false,
            view_start_frame: 0.0,
            frames_per_pixel: 1.0,
            vertical_gain: 1.0,
            hovered_frame: None,
            is_dragging_selection: false,
            drag_anchor_byte: None,
            is_dragging_scrollbar: false,
            scrollbar_hovered: false,
            scrollbar_drag_start_x: 0.0,
            scrollbar_drag_start_frame: 0.0,
            last_bounds: Cell::new(None),
            cached_image: RefCell::new(None),
            is_panel_active: false,
            needs_analysis: true,
            audio_service,
            playback_state: AudioPlaybackState::Stopped,
            playhead_frame: None,
            is_safety_muted: false,
            live_peak_l: 0.0,
            live_peak_r: 0.0,
            volume: DEFAULT_PLAYBACK_VOLUME,
            is_muted: false,
            loop_playback: false,
            safety_mode: SafetyPlaybackMode::MuteUnsafe,
            playback_error: None,
            is_preparing_playback: false,
            playback_generation: 0,
            playback_prepare_task: None,
            playback_prepare_cancel: None,
            playback_poll_task: None,
            _editor_subscription,
            _hex_case_subscription,
            _language_subscription,
        }
    }

    pub fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }

    fn subscribe_editor(ed: &Entity<Editor>, cx: &mut Context<Self>) -> Subscription {
        cx.observe(ed, |this, ed, cx| {
            let state_id = ed.read(cx).document.read().ok().map(|d| d.history().state_id()).unwrap_or(0);
            if state_id != this.last_state_id {
                this.last_state_id = state_id;
                this.stop_playback_silent();
                if this.is_panel_active {
                    this.schedule_analysis(false, cx);
                } else {
                    this.needs_analysis = true;
                }
            } else if this.is_panel_active {
                cx.notify();
            }
        })
    }

    pub fn set_panel_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.is_panel_active == active {
            return;
        }
        self.is_panel_active = active;
        if !active {
            self.stop_playback_silent();
        } else if self.needs_analysis || self.analysis.is_none() {
            self.sync_scope_from_editor(cx);
            self.schedule_analysis(true, cx);
        }
    }

    pub fn set_editor(&mut self, editor: Option<Entity<Editor>>, cx: &mut Context<Self>) {
        let same = match (&self.editor, &editor) {
            (Some(a), Some(b)) => a.entity_id() == b.entity_id(),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.stop_playback_silent();
        self.cancel_analysis();
        self._editor_subscription = editor.as_ref().map(|ed| Self::subscribe_editor(ed, cx));
        self.editor = editor.clone();
        self.hovered_frame = None;
        self.offset_adjust = 0;
        self.cached_image.borrow_mut().take();
        if let Some(old) = self.analysis.take() {
            discard_in_background(old);
        }
        if let Some(ed) = &editor {
            let ed_ref = ed.read(cx);
            self.last_state_id = ed_ref.document.read().ok().map(|d| d.history().state_id()).unwrap_or(0);
            self.config.format = self.config.format.with_endian(ed_ref.options.is_big_endian);
            self.sync_scope_from_editor(cx);
        } else {
            self.last_state_id = 0;
            self.base_scope_start = 0;
            self.base_scope_len = None;
        }
        if self.is_panel_active {
            self.schedule_analysis(true, cx);
        } else {
            self.needs_analysis = true;
            cx.notify();
        }
    }

    /// Configures the panel from the active editor's selection (or whole file if empty) and starts analysis.
    pub fn inspect_selection(&mut self, cx: &mut Context<Self>) {
        let has_selection = self.editor.as_ref().and_then(|ed| ed.read(cx).selection_range()).is_some_and(|r| !r.is_empty());
        self.scope = if has_selection { AudioScope::Selection } else { AudioScope::WholeFile };
        self.offset_adjust = 0;
        self.sync_scope_from_editor(cx);
        self.schedule_analysis(true, cx);
    }

    fn sync_scope_from_editor(&mut self, cx: &App) {
        let Some(ed) = &self.editor else {
            self.base_scope_start = 0;
            self.base_scope_len = None;
            return;
        };
        let ed_ref = ed.read(cx);
        match self.scope {
            AudioScope::WholeFile => {
                self.base_scope_start = 0;
                self.base_scope_len = None;
            }
            AudioScope::Selection => {
                if let Some(sel) = ed_ref.selection_range()
                    && !sel.is_empty()
                {
                    self.base_scope_start = sel.start;
                    self.base_scope_len = Some(sel.len());
                } else {
                    self.base_scope_start = 0;
                    self.base_scope_len = None;
                }
            }
            AudioScope::FromCursor => {
                self.base_scope_start = ed_ref.cursor.offset;
                self.base_scope_len = None;
            }
        }
        self.config.start_offset = self.base_scope_start.saturating_add(self.offset_adjust);
        self.config.byte_len = self.base_scope_len.map(|l| l.saturating_sub(self.offset_adjust));
    }

    fn cancel_analysis(&mut self) {
        if let Some(cancel) = self.analysis_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.analysis_task = None;
        self.is_analyzing = false;
    }

    pub(crate) fn schedule_analysis(&mut self, fit_after: bool, cx: &mut Context<Self>) {
        self.stop_playback_silent();
        self.cancel_analysis();
        self.needs_analysis = false;

        let Some(ed) = &self.editor else {
            if let Some(old) = self.analysis.take() {
                discard_in_background(old);
            }
            self.cached_image.borrow_mut().take();
            cx.notify();
            return;
        };

        let buffer = match ed.read(cx).document.read() {
            Ok(doc) => doc.buffer().clone(),
            Err(_) => return,
        };
        let config = self.config.sanitized();
        let cancel = Arc::new(AtomicBool::new(false));
        self.analysis_cancel = Some(Arc::clone(&cancel));
        self.analysis_generation = self.analysis_generation.wrapping_add(1);
        let generation = self.analysis_generation;
        self.is_analyzing = true;
        cx.notify();

        let bg = cx
            .background_executor()
            .spawn(async move { build_analysis_cancellable(buffer.data(), &config, DEFAULT_TARGET_BUCKETS, Some(&cancel)) });

        self.analysis_task = Some(cx.spawn(async move |this, cx| {
            let result = bg.await;
            let _ = this.update(cx, |this, cx| {
                if this.analysis_generation != generation {
                    if let Some(res) = result {
                        discard_in_background(res);
                    }
                    return;
                }
                this.is_analyzing = false;
                this.analysis_cancel = None;
                if let Some(res) = result {
                    let old = this.analysis.replace(Arc::new(res));
                    if let Some(old) = old {
                        discard_in_background(old);
                    }
                    this.analysis_id = this.analysis_id.wrapping_add(1);
                    this.cached_image.borrow_mut().take();
                    if fit_after {
                        this.zoom_to_fit_inner();
                    } else {
                        this.clamp_view_start();
                    }
                }
                cx.notify();
            });
        }));
    }

    pub(crate) fn set_scope(&mut self, scope: AudioScope, cx: &mut Context<Self>) {
        if self.scope == scope && scope == AudioScope::WholeFile {
            return;
        }
        self.scope = scope;
        self.offset_adjust = 0;
        self.sync_scope_from_editor(cx);
        self.schedule_analysis(true, cx);
    }

    pub(crate) fn set_format(&mut self, format: SampleFormat, cx: &mut Context<Self>) {
        if self.config.format == format {
            return;
        }
        self.config.format = format;
        self.cached_image.borrow_mut().take();
        self.schedule_analysis(false, cx);
    }

    pub(crate) fn toggle_endian(&mut self, cx: &mut Context<Self>) {
        let next = self.config.format.with_endian(!self.config.format.is_big_endian());
        if next != self.config.format {
            self.set_format(next, cx);
        }
    }

    pub(crate) fn toggle_channels(&mut self, cx: &mut Context<Self>) {
        self.config.channels = self.config.channels.toggle();
        self.cached_image.borrow_mut().take();
        self.schedule_analysis(false, cx);
    }

    pub(crate) fn set_sample_rate(&mut self, sample_rate: u32, cx: &mut Context<Self>) {
        if self.config.sample_rate == sample_rate {
            return;
        }
        self.config.sample_rate = sample_rate;
        self.config = self.config.sanitized();
        self.schedule_analysis(false, cx);
    }

    pub(crate) fn step_offset_adjust(&mut self, delta: isize, cx: &mut Context<Self>) {
        let next = if delta < 0 {
            self.offset_adjust.saturating_sub((-delta) as usize)
        } else {
            self.offset_adjust.saturating_add(delta as usize)
        };
        if next == self.offset_adjust {
            return;
        }
        self.offset_adjust = next;
        self.config.start_offset = self.base_scope_start.saturating_add(self.offset_adjust);
        self.config.byte_len = self.base_scope_len.map(|l| l.saturating_sub(self.offset_adjust));
        self.schedule_analysis(false, cx);
    }

    pub(crate) fn reset_offset_adjust(&mut self, cx: &mut Context<Self>) {
        if self.offset_adjust == 0 {
            return;
        }
        self.offset_adjust = 0;
        self.config.start_offset = self.base_scope_start;
        self.config.byte_len = self.base_scope_len;
        self.schedule_analysis(false, cx);
    }

    pub(crate) fn apply_detected_header(&mut self, cx: &mut Context<Self>) {
        let Some(header) = self.analysis.as_ref().and_then(|a| a.detected_header) else {
            return;
        };
        self.config.format = header.format;
        self.config.channels = header.channels;
        self.config.sample_rate = header.sample_rate;
        self.base_scope_start = header.data_offset;
        self.base_scope_len = header.data_len;
        self.offset_adjust = 0;
        self.config.start_offset = header.data_offset;
        self.config.byte_len = header.data_len;
        if let Some(ba) = header.block_align {
            self.config.ima_block_align = ba;
        }
        self.scope = AudioScope::Selection;
        self.schedule_analysis(true, cx);
    }

    fn viewport_width(&self) -> f64 {
        self.last_bounds
            .get()
            .map(|b| f32::from(b.size.width) as f64)
            .filter(|&w| w > 1.0)
            .unwrap_or(800.0)
    }

    fn zoom_to_fit_inner(&mut self) {
        let total = self.analysis.as_ref().map(|a| a.total_frames).unwrap_or(0);
        let vw = self.viewport_width();
        self.view_start_frame = 0.0;
        self.frames_per_pixel = if total > 0 { (total as f64 / vw).max(MIN_FRAMES_PER_PIXEL) } else { 1.0 };
        self.cached_image.borrow_mut().take();
    }

    fn clamp_view_start(&mut self) {
        let total = self.analysis.as_ref().map(|a| a.total_frames).unwrap_or(0) as f64;
        let visible = self.viewport_width() * self.frames_per_pixel;
        let max_start = (total - visible).max(0.0);
        self.view_start_frame = self.view_start_frame.clamp(0.0, max_start);
    }

    pub(crate) fn zoom_to_fit(&mut self, cx: &mut Context<Self>) {
        self.zoom_to_fit_inner();
        cx.notify();
    }

    pub(crate) fn zoom_by(&mut self, factor: f64, anchor_ratio: Option<f64>, cx: &mut Context<Self>) {
        let Some(analysis) = &self.analysis else { return };
        let (ns, nf) = compute_zoom(
            self.view_start_frame,
            self.frames_per_pixel,
            factor,
            anchor_ratio.unwrap_or(0.5),
            self.viewport_width(),
            analysis.total_frames,
        );
        self.view_start_frame = ns;
        self.frames_per_pixel = nf;
        self.cached_image.borrow_mut().take();
        cx.notify();
    }

    fn center_on_span(&mut self, span: SafeSpan, cx: &mut Context<Self>) {
        let Some(analysis) = &self.analysis else { return };
        let vw = self.viewport_width();
        let visible = vw * self.frames_per_pixel;
        let center = (span.start_frame + span.end_frame) as f64 * 0.5;
        let max_start = (analysis.total_frames as f64 - visible).max(0.0);
        self.view_start_frame = (center - visible * 0.5).clamp(0.0, max_start);
        self.cached_image.borrow_mut().take();
        cx.emit(AudioWaveformPanelEvent::SelectRange {
            range: span.start_byte..span.end_byte.max(span.start_byte.saturating_add(1)),
        });
        cx.notify();
    }

    fn current_anchor_frame(&self, cx: &App) -> usize {
        if let Some(hf) = self.hovered_frame {
            return hf;
        }
        if let Some(ed) = &self.editor {
            return self.config.byte_offset_to_frame(ed.read(cx).cursor.offset);
        }
        self.view_start_frame.max(0.0) as usize
    }

    pub(crate) fn jump_to_next_safe_span(&mut self, cx: &mut Context<Self>) {
        let anchor = self.current_anchor_frame(cx);
        let span = self.analysis.as_ref().and_then(|a| a.safety.next_safe_span(anchor));
        if let Some(s) = span {
            self.center_on_span(s, cx);
        }
    }

    pub(crate) fn jump_to_prev_safe_span(&mut self, cx: &mut Context<Self>) {
        let anchor = self.current_anchor_frame(cx);
        let span = self.analysis.as_ref().and_then(|a| a.safety.prev_safe_span(anchor));
        if let Some(s) = span {
            self.center_on_span(s, cx);
        }
    }

    pub(crate) fn update_scrollbar_drag(&mut self, current_x: f32, cx: &mut Context<Self>) {
        let (Some(bounds), Some(analysis)) = (self.last_bounds.get(), self.analysis.as_ref()) else {
            return;
        };
        let total_w = f32::from(bounds.size.width);
        let visible_frames = total_w as f64 * self.frames_per_pixel;
        let Some(geom) = calc_horizontal_scrollbar(total_w, self.view_start_frame, visible_frames, analysis.total_frames) else {
            return;
        };
        if geom.max_thumb_left <= 0.0 {
            return;
        }
        let delta_x = current_x - self.scrollbar_drag_start_x;
        let delta_frames = (delta_x as f64 / geom.max_thumb_left as f64) * geom.max_scroll_frame;
        let next_start = (self.scrollbar_drag_start_frame + delta_frames).clamp(0.0, geom.max_scroll_frame);
        if (next_start - self.view_start_frame).abs() > 1e-4 {
            self.view_start_frame = next_start;
            self.cached_image.borrow_mut().take();
            cx.notify();
        }
    }

    fn on_scroll(&mut self, event: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(bounds) = self.last_bounds.get() else { return };
        let Some(analysis) = &self.analysis else { return };
        if analysis.total_frames == 0 {
            return;
        }
        let delta = event.delta.pixel_delta(px(24.0));
        if event.modifiers.platform || event.modifiers.control {
            let dy = delta.y.as_f32();
            if dy.abs() > 0.1 {
                let x_rel = (f32::from(event.position.x) - f32::from(bounds.origin.x)).max(0.0);
                let w = f32::from(bounds.size.width).max(1.0);
                let factor = if dy > 0.0 { 0.8 } else { 1.25 };
                self.zoom_by(factor, Some((x_rel / w) as f64), cx);
            }
            return;
        }

        let pan_px = if delta.x.as_f32().abs() > delta.y.as_f32().abs() {
            -delta.x.as_f32()
        } else {
            -delta.y.as_f32()
        };
        if pan_px.abs() > 0.1 {
            let visible = f32::from(bounds.size.width) as f64 * self.frames_per_pixel;
            let max_start = (analysis.total_frames as f64 - visible).max(0.0);
            let next = (self.view_start_frame + pan_px as f64 * self.frames_per_pixel).clamp(0.0, max_start);
            if (next - self.view_start_frame).abs() > 1e-4 {
                self.view_start_frame = next;
                self.cached_image.borrow_mut().take();
                cx.notify();
            }
        }
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
        let (Some(bounds), Some(analysis)) = (self.last_bounds.get(), self.analysis.as_ref()) else {
            return;
        };
        let total_w = f32::from(bounds.size.width);
        let total_h = f32::from(bounds.size.height);
        let x_rel = f32::from(event.position.x) - f32::from(bounds.origin.x);
        let y_rel = f32::from(event.position.y) - f32::from(bounds.origin.y);
        let visible_frames = total_w as f64 * self.frames_per_pixel;

        if let Some(geom) = calc_horizontal_scrollbar(total_w, self.view_start_frame, visible_frames, analysis.total_frames)
            && y_rel >= total_h - H_SCROLLBAR_HEIGHT
        {
            if x_rel >= geom.thumb_left && x_rel <= geom.thumb_left + geom.thumb_width {
                self.is_dragging_scrollbar = true;
                self.scrollbar_drag_start_x = f32::from(event.position.x);
                self.scrollbar_drag_start_frame = self.view_start_frame;
            } else if geom.max_thumb_left > 0.0 {
                let target_left = (x_rel - geom.thumb_width * 0.5).clamp(0.0, geom.max_thumb_left);
                self.view_start_frame = (target_left as f64 / geom.max_thumb_left as f64) * geom.max_scroll_frame;
                self.is_dragging_scrollbar = true;
                self.scrollbar_drag_start_x = f32::from(event.position.x);
                self.scrollbar_drag_start_frame = self.view_start_frame;
                self.cached_image.borrow_mut().take();
            }
            cx.notify();
            return;
        }

        if let Some(frame) = frame_from_x(x_rel, self.view_start_frame, self.frames_per_pixel, analysis.total_frames) {
            let total_frames = analysis.total_frames;
            let byte = self.config.frame_to_byte_offset(frame).min(analysis.byte_range.end.saturating_sub(1));
            self.is_dragging_selection = true;
            self.drag_anchor_byte = Some(byte);
            cx.emit(AudioWaveformPanelEvent::NavigateTo { offset: byte });
            if self.playback_state == AudioPlaybackState::Playing {
                self.start_playback_range(frame, total_frames, cx);
            } else if self.playback_state == AudioPlaybackState::Paused {
                self.stop_playback_silent();
            }
            cx.notify();
        }
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let (Some(bounds), Some(analysis)) = (self.last_bounds.get(), self.analysis.as_ref()) else {
            return;
        };
        let total_w = f32::from(bounds.size.width);
        let total_h = f32::from(bounds.size.height);
        let x_rel = f32::from(event.position.x) - f32::from(bounds.origin.x);
        let y_rel = f32::from(event.position.y) - f32::from(bounds.origin.y);
        let visible_frames = total_w as f64 * self.frames_per_pixel;
        let has_sb = calc_horizontal_scrollbar(total_w, self.view_start_frame, visible_frames, analysis.total_frames).is_some();
        let sb_hover = has_sb && bounds.contains(&event.position) && y_rel >= total_h - H_SCROLLBAR_HEIGHT;
        let mut changed = false;
        if sb_hover != self.scrollbar_hovered {
            self.scrollbar_hovered = sb_hover;
            changed = true;
        }

        if bounds.contains(&event.position) {
            let hf = frame_from_x(x_rel, self.view_start_frame, self.frames_per_pixel, analysis.total_frames);
            if hf != self.hovered_frame {
                self.hovered_frame = hf;
                changed = true;
            }
            if self.is_dragging_selection
                && event.dragging()
                && let (Some(anchor), Some(frame)) = (self.drag_anchor_byte, hf)
            {
                let byte = self.config.frame_to_byte_offset(frame).min(analysis.byte_range.end);
                let step = self.config.format.frame_alignment_step(self.config.channels).max(1);
                let (s, e) = if byte >= anchor {
                    (anchor, byte.saturating_add(step).min(analysis.byte_range.end))
                } else {
                    (byte, anchor.saturating_add(step).min(analysis.byte_range.end))
                };
                if e > s {
                    cx.emit(AudioWaveformPanelEvent::SelectRange { range: s..e });
                }
            }
        } else if self.hovered_frame.take().is_some() {
            changed = true;
        }

        if changed {
            cx.notify();
        }
    }

    fn on_mouse_up(&mut self, _event: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        self.is_dragging_selection = false;
        self.drag_anchor_byte = None;
        if self.is_dragging_scrollbar {
            self.is_dragging_scrollbar = false;
            cx.notify();
        }
    }

    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        window.dispatch_action(Box::new(crate::actions::FocusHexView), cx);
    }

    fn effective_volume(&self) -> f32 {
        if self.is_muted { 0.0 } else { self.volume }
    }

    fn stop_playback_silent(&mut self) {
        self.playback_generation = self.playback_generation.wrapping_add(1);
        if let Some(cancel) = self.playback_prepare_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.playback_prepare_task = None;
        self.playback_poll_task = None;
        self.is_preparing_playback = false;
        if let Some(service) = &self.audio_service {
            service.stop();
        }
        self.playback_state = AudioPlaybackState::Stopped;
        self.playhead_frame = None;
        self.is_safety_muted = false;
        self.live_peak_l = 0.0;
        self.live_peak_r = 0.0;
        self.playback_error = None;
    }

    pub(crate) fn stop_playback(&mut self, cx: &mut Context<Self>) {
        self.stop_playback_silent();
        cx.notify();
    }

    pub(crate) fn toggle_play_pause(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.audio_service.clone() else {
            return;
        };
        match self.playback_state {
            AudioPlaybackState::Playing => {
                service.pause();
                self.playback_state = AudioPlaybackState::Paused;
                self.playback_poll_task = None;
                self.live_peak_l = 0.0;
                self.live_peak_r = 0.0;
                cx.notify();
            }
            AudioPlaybackState::Paused => {
                service.resume();
                self.playback_state = AudioPlaybackState::Playing;
                self.spawn_playback_poll(cx);
                cx.notify();
            }
            AudioPlaybackState::Stopped => {
                let Some(analysis) = self.analysis.clone() else {
                    return;
                };
                if analysis.total_frames == 0 {
                    return;
                }
                let (start_frame, end_frame) = self
                    .editor
                    .as_ref()
                    .and_then(|ed| ed.read(cx).selection_range())
                    .filter(|r| !r.is_empty() && r.end > analysis.byte_range.start && r.start < analysis.byte_range.end)
                    .map(|r| {
                        let s = self.config.byte_offset_to_frame(r.start.max(analysis.byte_range.start));
                        let e = self.config.byte_offset_to_frame(r.end.min(analysis.byte_range.end)).max(s + 1);
                        (s.min(analysis.total_frames), e.min(analysis.total_frames))
                    })
                    .unwrap_or_else(|| {
                        let cursor_frame = self
                            .editor
                            .as_ref()
                            .map(|ed| self.config.byte_offset_to_frame(ed.read(cx).cursor.offset))
                            .unwrap_or(0);
                        let s = if cursor_frame < analysis.total_frames { cursor_frame } else { 0 };
                        (s, analysis.total_frames)
                    });
                self.start_playback_range(start_frame, end_frame, cx);
            }
        }
    }

    pub(crate) fn play_safe_span(&mut self, cx: &mut Context<Self>) {
        let anchor = self.current_anchor_frame(cx);
        let span = self
            .analysis
            .as_ref()
            .and_then(|a| a.safety.safe_span_containing(anchor).or_else(|| a.safety.next_safe_span(anchor)));
        if let Some(s) = span {
            self.center_on_span(s, cx);
            self.start_playback_range(s.start_frame, s.end_frame, cx);
        }
    }

    fn start_playback_range(&mut self, start_frame: usize, end_frame: usize, cx: &mut Context<Self>) {
        let (Some(ed), Some(analysis), Some(service)) = (self.editor.as_ref(), self.analysis.clone(), self.audio_service.clone()) else {
            return;
        };
        if start_frame >= end_frame || analysis.total_frames == 0 {
            return;
        }
        let buffer = match ed.read(cx).document.read() {
            Ok(doc) => doc.buffer().clone(),
            Err(_) => return,
        };
        self.stop_playback_silent();
        let generation = self.playback_generation;
        let cancel = Arc::new(AtomicBool::new(false));
        self.playback_prepare_cancel = Some(Arc::clone(&cancel));
        self.is_preparing_playback = true;

        let config = self.config.sanitized();
        let max_frames = (config.sample_rate as usize).saturating_mul(MAX_PLAYBACK_DURATION_SECS).max(1);
        let clamped_end = end_frame.min(analysis.total_frames).min(start_frame.saturating_add(max_frames));
        let channels = config.channels.channel_count();
        let sample_rate = config.sample_rate;
        let safety = Arc::clone(&analysis.safety);
        let volume = self.effective_volume();
        let looping = self.loop_playback;
        let safety_mode = self.safety_mode;

        let bg = cx.background_executor().spawn(async move {
            if config.format.supports_random_access() {
                let count = clamped_end.saturating_sub(start_frame);
                let samples = decode_pcm_frame_range(buffer.data(), &config, start_frame, count)?;
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                let frames = samples.len() / channels;
                Some((
                    PlaybackSource {
                        samples: samples.into(),
                        channels,
                        sample_rate,
                        total_frames: frames,
                        base_frame_offset: start_frame,
                        safety,
                    },
                    0usize,
                    frames,
                ))
            } else {
                let limit = clamped_end.min(max_frames);
                let samples = decode_to_interleaved_f32_cancellable(buffer.data(), &config, limit, Some(&cancel))?;
                let frames = samples.len() / channels;
                let s = start_frame.min(frames);
                let e = clamped_end.min(frames);
                Some((
                    PlaybackSource {
                        samples: samples.into(),
                        channels,
                        sample_rate,
                        total_frames: frames,
                        base_frame_offset: 0,
                        safety,
                    },
                    s,
                    e,
                ))
            }
        });

        self.playback_prepare_task = Some(cx.spawn(async move |this, cx| {
            let decoded = bg.await;
            let _ = this.update(cx, |this, cx| {
                if this.playback_generation != generation {
                    return;
                }
                this.is_preparing_playback = false;
                this.playback_prepare_cancel = None;
                if let Some((source, rel_start, rel_end)) = decoded
                    && rel_start < rel_end
                {
                    this.playhead_frame = Some(source.base_frame_offset.saturating_add(rel_start));
                    this.playback_state = AudioPlaybackState::Playing;
                    this.playback_error = None;
                    service.play(source, rel_start, rel_end, volume, looping, safety_mode);
                    this.spawn_playback_poll(cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn spawn_playback_poll(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.audio_service.clone() else {
            return;
        };
        let generation = self.playback_generation;
        self.playback_poll_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(PLAYBACK_POLL_INTERVAL_MS)).await;
                let keep_polling = this
                    .update(cx, |this, cx| {
                        if this.playback_generation != generation {
                            return false;
                        }
                        let snap = service.snapshot();
                        this.playback_state = snap.state;
                        this.is_safety_muted = snap.is_safety_muted;
                        this.live_peak_l = snap.peak_l;
                        this.live_peak_r = snap.peak_r;
                        this.playback_error = snap.last_error;
                        match snap.state {
                            AudioPlaybackState::Playing => {
                                this.playhead_frame = Some(snap.current_frame);
                                cx.notify();
                                true
                            }
                            AudioPlaybackState::Paused => {
                                this.playhead_frame = Some(snap.current_frame);
                                cx.notify();
                                false
                            }
                            AudioPlaybackState::Stopped => {
                                this.playhead_frame = None;
                                this.live_peak_l = 0.0;
                                this.live_peak_r = 0.0;
                                cx.notify();
                                false
                            }
                        }
                    })
                    .unwrap_or(false);
                if !keep_polling {
                    break;
                }
            }
        }));
    }

    pub(crate) fn toggle_loop(&mut self, cx: &mut Context<Self>) {
        self.loop_playback = !self.loop_playback;
        if let Some(service) = &self.audio_service {
            service.set_looping(self.loop_playback);
        }
        cx.notify();
    }

    pub(crate) fn set_safety_mode(&mut self, mode: SafetyPlaybackMode, cx: &mut Context<Self>) {
        if self.safety_mode == mode {
            return;
        }
        self.safety_mode = mode;
        if let Some(service) = &self.audio_service {
            service.set_safety_mode(mode);
        }
        cx.notify();
    }

    pub(crate) fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        self.is_muted = !self.is_muted;
        if let Some(service) = &self.audio_service {
            service.set_volume(self.effective_volume());
        }
        cx.notify();
    }

    pub(crate) fn set_volume(&mut self, volume: f32, cx: &mut Context<Self>) {
        let clamped = volume.clamp(0.0, 1.0);
        self.volume = clamped;
        self.is_muted = clamped <= 0.001;
        if let Some(service) = &self.audio_service {
            service.set_volume(self.effective_volume());
        }
        cx.notify();
    }

    pub(crate) fn export_wav(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = &self.editor else {
            return;
        };
        let (buffer, parent_dir, default_name) = {
            let Ok(doc) = ed.read(cx).document.read() else {
                return;
            };
            let path = doc.path();
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(|p| p.to_path_buf())
                .or_else(dirs::download_dir)
                .unwrap_or_else(|| std::path::PathBuf::from("."));
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("audio");
            (doc.buffer().clone(), parent, format!("{stem}.wav"))
        };
        let config = self.config.sanitized();
        let prompt = cx.prompt_for_new_path(&parent_dir, Some(&default_name));

        cx.spawn_in(window, async move |_, window| {
            let Some(out_path) = prompt.await.ok().and_then(|r| r.ok()).flatten() else {
                return;
            };
            let max_frames = crate::core::audio::decoder::DEFAULT_MAX_DECODE_FRAMES;
            let write_task = window
                .update(|_, cx| {
                    cx.background_executor().spawn(async move {
                        let samples =
                            decode_to_interleaved_f32_cancellable(buffer.data(), &config, max_frames, None).ok_or_else(|| "decode cancelled".to_string())?;
                        let wav_bytes = encode_pcm16_wav(&samples, config.channels, config.sample_rate, true);
                        std::fs::write(&out_path, wav_bytes).map_err(|e| e.to_string())?;
                        Ok::<String, String>(out_path.display().to_string())
                    })
                })
                .ok();
            let Some(write_task) = write_task else {
                return;
            };
            match write_task.await {
                Ok(path_str) => {
                    let msg = t!("panel.audio.export_wav_success", path = path_str).into_owned();
                    let _ = window.update(|window, cx| {
                        window.push_notification(Notification::success(msg), cx);
                    });
                }
                Err(detail) => {
                    let msg = t!("panel.audio.export_wav_failed", detail = detail).into_owned();
                    let _ = window.update(|window, cx| {
                        window.push_notification(Notification::error(msg), cx);
                    });
                }
            }
        })
        .detach();
    }

    fn render_footer(&self, theme: &gpui_kit::component::Theme, cx: &App) -> AnyElement {
        let font_family = cx.global::<Appearance>().font_family.clone();
        let hex_case = *cx.global::<HexCase>();
        let muted = theme.muted_foreground;

        let Some(analysis) = &self.analysis else {
            return h_flex()
                .w_full()
                .h(px(22.0))
                .px_2()
                .items_center()
                .border_t_1()
                .border_color(theme.border)
                .bg(theme.sidebar)
                .text_xs()
                .text_color(muted)
                .child(t!("panel.audio.no_data").into_owned())
                .into_any_element();
        };

        let safe_pct = (analysis.safety.safe_ratio * 100.0).round() as u32;
        let caution_pct = (analysis.safety.caution_ratio * 100.0).round() as u32;
        let unsafe_pct = (analysis.safety.unsafe_ratio * 100.0).round() as u32;
        let dur = format_duration(self.config.frame_duration_secs(analysis.total_frames));

        let hover_details = self.hovered_frame.and_then(|frame| {
            let ed = self.editor.as_ref()?.read(cx);
            let doc = ed.document.read().ok()?;
            let info = inspect_sample_at_frame(doc.buffer().data(), &self.config, frame)?;
            let phys = doc.address_map.offset_to_address(info.byte_range.start);
            let addr_str = hex_case.format_prefixed_pad(phys, 8);
            let time_str = format_duration(self.config.frame_duration_secs(frame));
            let raw_bytes: Vec<String> = doc
                .buffer()
                .get_range(info.byte_range.start, info.byte_range.len().min(8))
                .iter()
                .map(|b| hex_case.format_byte(*b))
                .collect();
            let val_str = if self.config.format.supports_random_access() {
                if info.channel_count == 2 {
                    format!("{:+.3} / {:+.3} ({:.1} dB)", info.values[0], info.values[1], info.peak_dbfs)
                } else {
                    format!("{:+.3} ({:.1} dB)", info.values[0], info.peak_dbfs)
                }
            } else {
                format!("frame {frame}")
            };
            let win = analysis.safety.window_at_frame(frame);
            let (level, reason) = win.map(|w| (w.level, w.reason)).unwrap_or((SafetyLevel::Safe, SafetyReason::Clean));
            Some((addr_str, time_str, raw_bytes.join(" "), val_str, level, reason))
        });

        let summary_color = |r: f32, g: f32, b: f32| Hsla::from(Rgba { r, g, b, a: 1.0 });

        h_flex()
            .w_full()
            .h(px(22.0))
            .px_2()
            .gap_3()
            .items_center()
            .overflow_hidden()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .text_xs()
            .font_family(font_family)
            .child(match hover_details {
                Some((addr, time, hex, val, level, reason)) => {
                    let (badge_label, badge_color) = match level {
                        SafetyLevel::Safe => (t!("panel.audio.safety_safe").into_owned(), summary_color(0.20, 0.78, 0.48)),
                        SafetyLevel::Caution => (t!("panel.audio.safety_caution").into_owned(), summary_color(0.94, 0.70, 0.24)),
                        SafetyLevel::Unsafe => (t!("panel.audio.safety_unsafe").into_owned(), summary_color(0.92, 0.34, 0.34)),
                    };
                    let reason_text = match reason {
                        SafetyReason::Clean => t!("panel.audio.reason.clean").into_owned(),
                        SafetyReason::Silent => t!("panel.audio.reason.silent").into_owned(),
                        SafetyReason::NonFiniteFloat => t!("panel.audio.reason.non_finite").into_owned(),
                        SafetyReason::OutOfRangeFloat => t!("panel.audio.reason.out_of_range").into_owned(),
                        SafetyReason::SevereClipping => t!("panel.audio.reason.severe_clipping").into_owned(),
                        SafetyReason::HarshNoiseOrMisaligned => t!("panel.audio.reason.harsh_noise").into_owned(),
                        SafetyReason::ModerateClipping => t!("panel.audio.reason.moderate_clipping").into_owned(),
                        SafetyReason::HighDcOffset => t!("panel.audio.reason.high_dc").into_owned(),
                        SafetyReason::LowCorrelationNoise => t!("panel.audio.reason.low_corr").into_owned(),
                        SafetyReason::ImpossibleZeroCrossing => t!("panel.audio.reason.impossible_zc").into_owned(),
                    };
                    h_flex()
                        .gap_2p5()
                        .items_center()
                        .truncate()
                        .child(div().text_color(theme.foreground).child(addr))
                        .child(div().text_color(muted).child(time))
                        .child(div().text_color(muted).child(hex))
                        .child(div().text_color(theme.foreground).child(val))
                        .child(div().font_semibold().text_color(badge_color).child(format!("{badge_label}: {reason_text}")))
                        .into_any_element()
                }
                None => div()
                    .text_color(muted)
                    .child(
                        t!(
                            "panel.audio.summary",
                            frames = crate::core::format::format_with_commas(analysis.total_frames),
                            duration = dur
                        )
                        .into_owned(),
                    )
                    .into_any_element(),
            })
            .child(div().flex_1())
            .child(
                h_flex()
                    .gap_2()
                    .flex_shrink_0()
                    .child(
                        div()
                            .text_color(summary_color(0.20, 0.78, 0.48))
                            .child(format!("{} {safe_pct}%", t!("panel.audio.safety_safe"))),
                    )
                    .child(
                        div()
                            .text_color(summary_color(0.94, 0.70, 0.24))
                            .child(format!("{} {caution_pct}%", t!("panel.audio.safety_caution"))),
                    )
                    .child(
                        div()
                            .text_color(summary_color(0.92, 0.34, 0.34))
                            .child(format!("{} {unsafe_pct}%", t!("panel.audio.safety_unsafe"))),
                    ),
            )
            .into_any_element()
    }
}

impl Render for AudioWaveformPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let is_focused = self.focus_handle.is_focused(window);
        let toolbar = self.render_toolbar(&theme, cx);
        let footer = self.render_footer(&theme, cx);

        let body: AnyElement = match (&self.editor, &self.analysis) {
            (None, _) => div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .gap_2()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(Icon::new(IconName::AudioWaveform).size(px(16.0)))
                .child(t!("panel.common.no_active_file").into_owned())
                .into_any_element(),
            (Some(_), None) => div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(t!("panel.audio.analyzing").into_owned())
                .into_any_element(),
            (Some(ed), Some(analysis)) if analysis.total_frames == 0 => {
                let _ = ed;
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(t!("panel.audio.no_data").into_owned())
                    .into_any_element()
            }
            (Some(ed), Some(analysis)) => {
                let ed_ref = ed.read(cx);
                let cursor_byte = Some(ed_ref.cursor.offset);
                let selection_bytes = ed_ref.selection_range();
                let viewport_bytes = ed_ref.viewport_byte_range.clone();
                let state_id = ed_ref.document.read().ok().map(|d| d.history().state_id()).unwrap_or(0);
                let doc = ed_ref.document.clone();
                div()
                    .id("audio-waveform-canvas")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .relative()
                    .cursor_crosshair()
                    .on_scroll(cx.listener(Self::on_scroll))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
                    .on_mouse_move(cx.listener(Self::on_mouse_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
                    .child(WaveformElement {
                        panel: cx.entity().downgrade(),
                        document: doc,
                        analysis: Arc::clone(analysis),
                        analysis_id: self.analysis_id,
                        config: self.config,
                        state_id,
                        view_start_frame: self.view_start_frame,
                        frames_per_pixel: self.frames_per_pixel,
                        vertical_gain: self.vertical_gain,
                        cursor_byte,
                        selection_bytes,
                        viewport_bytes,
                        hovered_frame: self.hovered_frame,
                        playhead_frame: self.playhead_frame,
                        is_safety_muted: self.is_safety_muted,
                        is_dragging_scrollbar: self.is_dragging_scrollbar,
                        scrollbar_hovered: self.scrollbar_hovered,
                    })
                    .into_any_element()
            }
        };

        let error_banner = self.playback_error.clone().map(|err| {
            h_flex()
                .w_full()
                .px_2()
                .py_0p5()
                .gap_1p5()
                .items_center()
                .bg(Hsla::from(Rgba {
                    r: 0.92,
                    g: 0.34,
                    b: 0.34,
                    a: 0.14,
                }))
                .border_t_1()
                .border_color(Hsla::from(Rgba {
                    r: 0.92,
                    g: 0.34,
                    b: 0.34,
                    a: 0.45,
                }))
                .text_xs()
                .text_color(Hsla::from(Rgba {
                    r: 0.92,
                    g: 0.34,
                    b: 0.34,
                    a: 1.0,
                }))
                .child(Icon::new(IconName::TriangleAlert).size(px(12.0)))
                .child(div().truncate().child(t!("panel.audio.playback_error", detail = err).into_owned()))
        });

        div()
            .id("audio-waveform-panel")
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(|this, _: &TogglePlayback, _, cx| {
                this.toggle_play_pause(cx);
            }))
            .on_action(cx.listener(|this, _: &PrevSafeSpan, _, cx| {
                this.jump_to_prev_safe_span(cx);
            }))
            .on_action(cx.listener(|this, _: &NextSafeSpan, _, cx| {
                this.jump_to_next_safe_span(cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomFit, _, cx| {
                this.zoom_to_fit(cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| {
                this.zoom_by(0.5, None, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| {
                this.zoom_by(2.0, None, cx);
            }))
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(theme.background)
            .border_t_1()
            .border_color(if is_focused { theme.primary } else { theme.border })
            .child(toolbar)
            .child(body)
            .when_some(error_banner, |el, banner| el.child(banner))
            .child(footer)
    }
}
