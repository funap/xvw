//! Compact header/toolbar controls for the bottom audio waveform panel.

use super::AudioWaveformPanel;
use crate::core::audio::{AudioScope, SAMPLE_RATE_PRESETS, SampleFormat};
use crate::settings::appearance::Appearance;
use crate::ui::icon::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Disableable, Icon, Selectable as _, Sizable, Size, StyledExt as _, Theme, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;

impl AudioWaveformPanel {
    pub(crate) fn render_toolbar(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let entity = cx.entity().clone();
        let font_family = cx.global::<Appearance>().font_family.clone();
        let muted = theme.muted_foreground;
        let has_editor = self.editor.is_some();
        let has_analysis = self.analysis.as_ref().is_some_and(|a| a.total_frames > 0);
        let format = self.config.format;
        let is_endian = format.is_endian_sensitive();
        let is_be = format.is_big_endian();
        let channels_label = self.config.channels.short_label();
        let sr_label = if self.config.sample_rate.is_multiple_of(1000) {
            format!("{}kHz", self.config.sample_rate / 1000)
        } else {
            format!("{:.3}kHz", self.config.sample_rate as f32 / 1000.0)
        };
        let scope_label = match self.scope {
            AudioScope::WholeFile => t!("panel.audio.scope_file").into_owned(),
            AudioScope::Selection => t!("panel.audio.scope_selection").into_owned(),
            AudioScope::FromCursor => t!("panel.audio.scope_cursor").into_owned(),
        };
        let detected_header = self.analysis.as_ref().and_then(|a| a.detected_header);
        let is_analyzing = self.is_analyzing;

        let divider = || div().w_px().h(px(14.0)).mx_0p5().flex_shrink_0().bg(theme.border);

        h_flex()
            .w_full()
            .min_h(px(30.0))
            .px_2()
            .py_0p5()
            .gap_1()
            .flex_wrap()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.title_bar)
            // Left title
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .flex_shrink_0()
                    .mr_1()
                    .child(Icon::new(IconName::AudioWaveform).size(px(14.0)).text_color(theme.primary))
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .child(t!("panel.audio.title").into_owned()),
                    ),
            )
            .child(divider())
            // Scope selector
            .child({
                let ent = entity.clone();
                let current_scope = self.scope;
                Button::new("audio-scope-dropdown")
                    .ghost()
                    .with_size(Size::XSmall)
                    .label(scope_label)
                    .tooltip(t!("panel.audio.scope_tooltip").into_owned())
                    .disabled(!has_editor)
                    .dropdown_menu(move |menu, _, _| {
                        let e1 = ent.clone();
                        let e2 = ent.clone();
                        let e3 = ent.clone();
                        menu.item(
                            PopupMenuItem::new(t!("panel.audio.scope_file").into_owned())
                                .checked(current_scope == AudioScope::WholeFile)
                                .on_click(move |_, _, cx| {
                                    e1.update(cx, |this, cx| this.set_scope(AudioScope::WholeFile, cx));
                                }),
                        )
                        .item(
                            PopupMenuItem::new(t!("panel.audio.scope_selection").into_owned())
                                .checked(current_scope == AudioScope::Selection)
                                .on_click(move |_, _, cx| {
                                    e2.update(cx, |this, cx| this.set_scope(AudioScope::Selection, cx));
                                }),
                        )
                        .item(
                            PopupMenuItem::new(t!("panel.audio.scope_cursor").into_owned())
                                .checked(current_scope == AudioScope::FromCursor)
                                .on_click(move |_, _, cx| {
                                    e3.update(cx, |this, cx| this.set_scope(AudioScope::FromCursor, cx));
                                }),
                        )
                    })
            })
            // Format selector
            .child({
                let ent = entity.clone();
                Button::new("audio-format-dropdown")
                    .outline()
                    .with_size(Size::XSmall)
                    .label(format.short_label())
                    .tooltip(t!("panel.audio.format_tooltip").into_owned())
                    .disabled(!has_editor)
                    .dropdown_menu(move |mut menu, _, _| {
                        for &fmt in SampleFormat::ALL {
                            let e = ent.clone();
                            menu = menu.item(PopupMenuItem::new(fmt.short_label()).checked(fmt == format).on_click(move |_, _, cx| {
                                e.update(cx, |this, cx| this.set_format(fmt, cx));
                            }));
                        }
                        menu
                    })
            })
            // Endian toggle
            .child(
                Button::new("audio-endian-toggle")
                    .ghost()
                    .with_size(Size::XSmall)
                    .label(if is_be { "BE" } else { "LE" })
                    .tooltip(t!("panel.audio.endian_tooltip").into_owned())
                    .disabled(!has_editor || !is_endian)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_endian(cx))),
            )
            // Channel toggle
            .child(
                Button::new("audio-channels-toggle")
                    .ghost()
                    .with_size(Size::XSmall)
                    .label(channels_label)
                    .tooltip(t!("panel.audio.channels_tooltip").into_owned())
                    .disabled(!has_editor)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_channels(cx))),
            )
            // Sample rate selector
            .child({
                let ent = entity.clone();
                let current_sr = self.config.sample_rate;
                Button::new("audio-rate-dropdown")
                    .ghost()
                    .with_size(Size::XSmall)
                    .label(sr_label)
                    .tooltip(t!("panel.audio.rate_tooltip").into_owned())
                    .disabled(!has_editor)
                    .dropdown_menu(move |mut menu, _, _| {
                        for &sr in SAMPLE_RATE_PRESETS {
                            let e = ent.clone();
                            let label = if sr % 1000 == 0 { format!("{} Hz", sr) } else { format!("{sr} Hz") };
                            menu = menu.item(PopupMenuItem::new(label).checked(sr == current_sr).on_click(move |_, _, cx| {
                                e.update(cx, |this, cx| this.set_sample_rate(sr, cx));
                            }));
                        }
                        menu
                    })
            })
            .child(divider())
            // Alignment byte offset stepper
            .child(
                h_flex()
                    .gap_0p5()
                    .items_center()
                    .flex_shrink_0()
                    .child(div().text_xs().text_color(muted).child(t!("panel.audio.offset_label").into_owned()))
                    .child(
                        Button::new("audio-offset-dec")
                            .ghost()
                            .with_size(Size::XSmall)
                            .label("-")
                            .tooltip(t!("panel.audio.offset_dec_tooltip").into_owned())
                            .disabled(!has_editor || self.offset_adjust == 0)
                            .on_click(cx.listener(|this, _, _, cx| this.step_offset_adjust(-1, cx))),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_family(font_family)
                            .text_color(theme.foreground)
                            .min_w(px(28.0))
                            .text_center()
                            .child(format!("+{}", self.offset_adjust)),
                    )
                    .child(
                        Button::new("audio-offset-inc")
                            .ghost()
                            .with_size(Size::XSmall)
                            .label("+")
                            .tooltip(t!("panel.audio.offset_inc_tooltip").into_owned())
                            .disabled(!has_editor)
                            .on_click(cx.listener(|this, _, _, cx| this.step_offset_adjust(1, cx))),
                    ),
            )
            // Detect Header button
            .child(
                Button::new("audio-detect-header")
                    .ghost()
                    .with_size(Size::XSmall)
                    .icon(IconName::Sparkles)
                    .label(match detected_header {
                        Some(h) => h.container.label().to_string(),
                        None => t!("panel.audio.detect_header").into_owned(),
                    })
                    .tooltip(t!("panel.audio.detect_header_tooltip").into_owned())
                    .disabled(!has_editor || detected_header.is_none())
                    .on_click(cx.listener(|this, _, _, cx| this.apply_detected_header(cx))),
            )
            .child(divider())
            // Zoom controls
            .child(
                Button::new("audio-zoom-out")
                    .ghost()
                    .with_size(Size::XSmall)
                    .icon(IconName::ZoomOut)
                    .tooltip(t!("panel.audio.zoom_out_tooltip").into_owned())
                    .disabled(!has_analysis)
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_by(2.0, None, cx))),
            )
            .child(
                Button::new("audio-zoom-in")
                    .ghost()
                    .with_size(Size::XSmall)
                    .icon(IconName::ZoomIn)
                    .tooltip(t!("panel.audio.zoom_in_tooltip").into_owned())
                    .disabled(!has_analysis)
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_by(0.5, None, cx))),
            )
            .child(
                Button::new("audio-zoom-fit")
                    .ghost()
                    .with_size(Size::XSmall)
                    .label(t!("panel.audio.fit").into_owned())
                    .tooltip(t!("panel.audio.fit_tooltip").into_owned())
                    .disabled(!has_analysis)
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_to_fit(cx))),
            )
            .child(divider())
            // Safe span navigation
            .child(
                Button::new("audio-prev-safe")
                    .ghost()
                    .with_size(Size::XSmall)
                    .icon(IconName::ChevronLeft)
                    .tooltip(t!("panel.audio.prev_safe_tooltip").into_owned())
                    .disabled(!has_analysis)
                    .on_click(cx.listener(|this, _, _, cx| this.jump_to_prev_safe_span(cx))),
            )
            .child(
                Button::new("audio-next-safe")
                    .ghost()
                    .with_size(Size::XSmall)
                    .icon(IconName::ChevronRight)
                    .label(t!("panel.audio.safe_span").into_owned())
                    .tooltip(t!("panel.audio.next_safe_tooltip").into_owned())
                    .disabled(!has_analysis)
                    .on_click(cx.listener(|this, _, _, cx| this.jump_to_next_safe_span(cx))),
            )
            .child(divider())
            // Playback controls
            .child({
                let is_playing = self.playback_state == crate::service::audio_service::AudioPlaybackState::Playing;
                Button::new("audio-play-pause")
                    .ghost()
                    .with_size(Size::XSmall)
                    .icon(if is_playing { IconName::Pause } else { IconName::Play })
                    .tooltip(if is_playing {
                        t!("panel.audio.pause_tooltip").into_owned()
                    } else {
                        t!("panel.audio.play_tooltip").into_owned()
                    })
                    .disabled(!has_analysis || self.is_preparing_playback)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_play_pause(cx)))
            })
            .child(
                Button::new("audio-stop")
                    .ghost()
                    .with_size(Size::XSmall)
                    .icon(IconName::Square)
                    .tooltip(t!("panel.audio.stop_tooltip").into_owned())
                    .disabled(self.playback_state == crate::service::audio_service::AudioPlaybackState::Stopped && !self.is_preparing_playback)
                    .on_click(cx.listener(|this, _, _, cx| this.stop_playback(cx))),
            )
            .child(
                Button::new("audio-play-safe")
                    .ghost()
                    .with_size(Size::XSmall)
                    .icon(IconName::ShieldCheck)
                    .label(t!("panel.audio.play_safe").into_owned())
                    .tooltip(t!("panel.audio.play_safe_tooltip").into_owned())
                    .disabled(!has_analysis || self.is_preparing_playback)
                    .on_click(cx.listener(|this, _, _, cx| this.play_safe_span(cx))),
            )
            .child(
                Button::new("audio-loop-toggle")
                    .ghost()
                    .with_size(Size::XSmall)
                    .selected(self.loop_playback)
                    .icon(IconName::Repeat)
                    .tooltip(t!("panel.audio.loop_tooltip").into_owned())
                    .disabled(!has_analysis)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_loop(cx))),
            )
            .child({
                let ent = entity.clone();
                let current_mode = self.safety_mode;
                let mode_label = match current_mode {
                    crate::core::audio::SafetyPlaybackMode::MuteUnsafe => t!("panel.audio.mode_mute_unsafe").into_owned(),
                    crate::core::audio::SafetyPlaybackMode::StopAtUnsafe => t!("panel.audio.mode_stop_unsafe").into_owned(),
                    crate::core::audio::SafetyPlaybackMode::AllowAllWithLimiter => t!("panel.audio.mode_limiter_only").into_owned(),
                };
                Button::new("audio-safety-mode")
                    .ghost()
                    .with_size(Size::XSmall)
                    .label(mode_label)
                    .tooltip(t!("panel.audio.safety_mode_tooltip").into_owned())
                    .dropdown_menu(move |menu, _, _| {
                        let e1 = ent.clone();
                        let e2 = ent.clone();
                        let e3 = ent.clone();
                        menu.item(
                            PopupMenuItem::new(t!("panel.audio.mode_mute_unsafe").into_owned())
                                .checked(current_mode == crate::core::audio::SafetyPlaybackMode::MuteUnsafe)
                                .on_click(move |_, _, cx| {
                                    e1.update(cx, |this, cx| this.set_safety_mode(crate::core::audio::SafetyPlaybackMode::MuteUnsafe, cx));
                                }),
                        )
                        .item(
                            PopupMenuItem::new(t!("panel.audio.mode_stop_unsafe").into_owned())
                                .checked(current_mode == crate::core::audio::SafetyPlaybackMode::StopAtUnsafe)
                                .on_click(move |_, _, cx| {
                                    e2.update(cx, |this, cx| this.set_safety_mode(crate::core::audio::SafetyPlaybackMode::StopAtUnsafe, cx));
                                }),
                        )
                        .item(
                            PopupMenuItem::new(t!("panel.audio.mode_limiter_only").into_owned())
                                .checked(current_mode == crate::core::audio::SafetyPlaybackMode::AllowAllWithLimiter)
                                .on_click(move |_, _, cx| {
                                    e3.update(cx, |this, cx| {
                                        this.set_safety_mode(crate::core::audio::SafetyPlaybackMode::AllowAllWithLimiter, cx)
                                    });
                                }),
                        )
                    })
            })
            // Volume controls
            .child(
                h_flex()
                    .gap_0p5()
                    .items_center()
                    .flex_shrink_0()
                    .child(
                        Button::new("audio-mute-toggle")
                            .ghost()
                            .with_size(Size::XSmall)
                            .icon(if self.is_muted || self.volume <= 0.001 {
                                IconName::VolumeX
                            } else {
                                IconName::Volume2
                            })
                            .tooltip(t!("panel.audio.volume_tooltip").into_owned())
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_mute(cx))),
                    )
                    .child(
                        Button::new("audio-vol-dec")
                            .ghost()
                            .with_size(Size::XSmall)
                            .label("-")
                            .disabled(self.volume <= 0.01)
                            .on_click(cx.listener(|this, _, _, cx| this.step_volume(-0.1, cx))),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.foreground)
                            .min_w(px(30.0))
                            .text_center()
                            .child(format!("{}%", ((if self.is_muted { 0.0 } else { self.volume }) * 100.0).round() as u32)),
                    )
                    .child(
                        Button::new("audio-vol-inc")
                            .ghost()
                            .with_size(Size::XSmall)
                            .label("+")
                            .disabled(self.volume >= 0.99)
                            .on_click(cx.listener(|this, _, _, cx| this.step_volume(0.1, cx))),
                    ),
            )
            // Compact peak meter & safety muted indicator
            .when(self.playback_state == crate::service::audio_service::AudioPlaybackState::Playing, |el| {
                let peak = self.live_peak_l.max(self.live_peak_r).clamp(0.0, 1.0);
                let bar_color = if peak > 0.65 {
                    Hsla::from(Rgba {
                        r: 0.92,
                        g: 0.34,
                        b: 0.34,
                        a: 1.0,
                    })
                } else {
                    Hsla::from(Rgba {
                        r: 0.20,
                        g: 0.78,
                        b: 0.48,
                        a: 1.0,
                    })
                };
                el.child(
                    div()
                        .w(px(38.0))
                        .h(px(6.0))
                        .rounded_sm()
                        .bg(theme.border)
                        .overflow_hidden()
                        .flex_shrink_0()
                        .child(div().h_full().w(px(38.0 * peak)).bg(bar_color)),
                )
            })
            .when(self.is_safety_muted, |el| {
                el.child(
                    div()
                        .px_1p5()
                        .py(px(1.0))
                        .rounded_sm()
                        .bg(Hsla::from(Rgba {
                            r: 0.92,
                            g: 0.34,
                            b: 0.34,
                            a: 0.18,
                        }))
                        .text_xs()
                        .font_semibold()
                        .text_color(Hsla::from(Rgba {
                            r: 0.92,
                            g: 0.34,
                            b: 0.34,
                            a: 1.0,
                        }))
                        .flex_shrink_0()
                        .child(t!("panel.audio.safety_muted").into_owned()),
                )
            })
            // Spacer + status spinner + WAV export + close button
            .child(div().flex_1().min_w(px(8.0)))
            .when(is_analyzing || self.is_preparing_playback, |el| {
                el.child(Icon::new(IconName::LoaderCircle).size(px(13.0)).text_color(muted))
            })
            .child(
                Button::new("audio-export-wav")
                    .ghost()
                    .with_size(Size::XSmall)
                    .icon(IconName::HardDriveDownload)
                    .tooltip(t!("panel.audio.export_wav_tooltip").into_owned())
                    .disabled(!has_analysis)
                    .on_click(cx.listener(|this, _, window, cx| this.export_wav(window, cx))),
            )
            .child(
                Button::new("audio-close-panel")
                    .ghost()
                    .with_size(Size::XSmall)
                    .icon(IconName::Close)
                    .tooltip(t!("panel.audio.close_tooltip").into_owned())
                    .on_click(cx.listener(|this, _, _, cx| {
                        let _ = this;
                        cx.emit(super::AudioWaveformPanelEvent::RequestClose);
                    })),
            )
            .into_any_element()
    }
}
