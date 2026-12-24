//! Compact single-row toolbar controls for the bottom audio waveform panel.

use super::AudioWaveformPanel;
use crate::core::audio::{AudioScope, SAMPLE_RATE_PRESETS, SafetyPlaybackMode, SampleFormat};
use crate::service::audio_service::AudioPlaybackState;
use crate::ui::icon::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Disableable, Icon, Selectable as _, Sizable, Size, StyledExt as _, Theme, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;

const VOLUME_PRESETS: &[f32] = &[0.10, 0.25, 0.50, 0.75, 1.00];

fn add_scope_items(menu: PopupMenu, entity: &Entity<AudioWaveformPanel>, current_scope: AudioScope) -> PopupMenu {
    let e1 = entity.clone();
    let e2 = entity.clone();
    let e3 = entity.clone();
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
}

fn add_safety_mode_items(menu: PopupMenu, entity: &Entity<AudioWaveformPanel>, current_mode: SafetyPlaybackMode) -> PopupMenu {
    let e1 = entity.clone();
    let e2 = entity.clone();
    let e3 = entity.clone();
    menu.item(
        PopupMenuItem::new(t!("panel.audio.mode_mute_unsafe").into_owned())
            .checked(current_mode == SafetyPlaybackMode::MuteUnsafe)
            .on_click(move |_, _, cx| {
                e1.update(cx, |this, cx| this.set_safety_mode(SafetyPlaybackMode::MuteUnsafe, cx));
            }),
    )
    .item(
        PopupMenuItem::new(t!("panel.audio.mode_stop_unsafe").into_owned())
            .checked(current_mode == SafetyPlaybackMode::StopAtUnsafe)
            .on_click(move |_, _, cx| {
                e2.update(cx, |this, cx| this.set_safety_mode(SafetyPlaybackMode::StopAtUnsafe, cx));
            }),
    )
    .item(
        PopupMenuItem::new(t!("panel.audio.mode_limiter_only").into_owned())
            .checked(current_mode == SafetyPlaybackMode::AllowAllWithLimiter)
            .on_click(move |_, _, cx| {
                e3.update(cx, |this, cx| this.set_safety_mode(SafetyPlaybackMode::AllowAllWithLimiter, cx));
            }),
    )
}

impl AudioWaveformPanel {
    pub(crate) fn render_toolbar(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let entity = cx.entity().clone();
        let muted = theme.muted_foreground;
        let has_editor = self.editor.is_some();
        let has_analysis = self.analysis.as_ref().is_some_and(|a| a.total_frames > 0);
        let format = self.config.format;
        let is_endian = format.is_endian_sensitive();
        let is_be = format.is_big_endian();
        let current_base = format.base_format();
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
        let is_playing = self.playback_state == AudioPlaybackState::Playing;
        let is_stopped = self.playback_state == AudioPlaybackState::Stopped && !self.is_preparing_playback;
        let is_muted = self.is_muted || self.volume <= 0.001;
        let vol_pct = ((if self.is_muted { 0.0 } else { self.volume }) * 100.0).round() as u32;
        let current_volume = self.volume;
        let current_scope = self.scope;
        let current_mode = self.safety_mode;
        let loop_playback = self.loop_playback;
        let offset_adjust = self.offset_adjust;
        let is_preparing = self.is_preparing_playback;

        let divider = || div().w_px().h(px(14.0)).mx_0p5().flex_shrink_0().bg(theme.border);

        h_flex()
            .w_full()
            .h(px(30.0))
            .px_2()
            .gap_1()
            .overflow_hidden()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.title_bar)
            // Left group: Title, Transport, Safe Nav, Volume
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .flex_shrink_0()
                    .mr_0p5()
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
            .child(
                Button::new("audio-play-pause")
                    .ghost()
                    .with_size(Size::XSmall)
                    .selected(is_playing)
                    .icon(if is_playing { IconName::Pause } else { IconName::Play })
                    .tooltip(if is_playing {
                        t!("panel.audio.pause_tooltip").into_owned()
                    } else {
                        t!("panel.audio.play_tooltip").into_owned()
                    })
                    .disabled(!has_analysis || is_preparing)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_play_pause(cx))),
            )
            .when(!is_stopped, |el| {
                el.child(
                    Button::new("audio-stop")
                        .ghost()
                        .with_size(Size::XSmall)
                        .icon(IconName::Square)
                        .tooltip(t!("panel.audio.stop_tooltip").into_owned())
                        .on_click(cx.listener(|this, _, _, cx| this.stop_playback(cx))),
                )
            })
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
                    .tooltip(t!("panel.audio.next_safe_tooltip").into_owned())
                    .disabled(!has_analysis)
                    .on_click(cx.listener(|this, _, _, cx| this.jump_to_next_safe_span(cx))),
            )
            .child({
                let ent = entity.clone();
                Button::new("audio-volume-dropdown")
                    .ghost()
                    .with_size(Size::XSmall)
                    .dropdown_caret(true)
                    .icon(if is_muted { IconName::VolumeX } else { IconName::Volume2 })
                    .label(format!("{vol_pct}%"))
                    .tooltip(t!("panel.audio.volume_tooltip", percent = vol_pct).into_owned())
                    .dropdown_menu(move |menu, _, _| {
                        let em = ent.clone();
                        let mut menu = menu
                            .item(
                                PopupMenuItem::new(t!("panel.audio.mute_toggle").into_owned())
                                    .checked(is_muted)
                                    .on_click(move |_, _, cx| {
                                        em.update(cx, |this, cx| this.toggle_mute(cx));
                                    }),
                            )
                            .separator();
                        for &preset in VOLUME_PRESETS {
                            let e = ent.clone();
                            let pct = (preset * 100.0).round() as u32;
                            menu = menu.item(
                                PopupMenuItem::new(format!("{pct}%"))
                                    .checked(!is_muted && (current_volume - preset).abs() < 0.01)
                                    .on_click(move |_, _, cx| {
                                        e.update(cx, |this, cx| this.set_volume(preset, cx));
                                    }),
                            );
                        }
                        menu
                    })
            })
            // Compact peak meter & safety muted indicator
            .when(is_playing, |el| {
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
                        .w(px(34.0))
                        .h(px(6.0))
                        .rounded_sm()
                        .bg(theme.border)
                        .overflow_hidden()
                        .flex_shrink_0()
                        .child(div().h_full().w(px(34.0 * peak)).bg(bar_color)),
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
            .child(divider())
            // Center group: Core Decode Parameters
            .child({
                let ent = entity.clone();
                Button::new("audio-format-dropdown")
                    .outline()
                    .with_size(Size::XSmall)
                    .dropdown_caret(true)
                    .label(format.base_label())
                    .tooltip(t!("panel.audio.format_tooltip").into_owned())
                    .disabled(!has_editor)
                    .dropdown_menu(move |menu, _, _| {
                        let add_group =
                            |mut menu: PopupMenu, formats: &[SampleFormat]| {
                                for &fmt in formats {
                                    let e = ent.clone();
                                    menu = menu.item(PopupMenuItem::new(fmt.base_label()).checked(fmt.base_format() == current_base).on_click(
                                        move |_, _, cx| {
                                            e.update(cx, |this, cx| this.set_format(fmt.with_endian(is_be), cx));
                                        },
                                    ));
                                }
                                menu
                            };
                        let menu = menu.label(t!("panel.audio.format_group_pcm").into_owned());
                        let menu = add_group(menu, SampleFormat::LINEAR_PCM_BASE);
                        let menu = menu.separator().label(t!("panel.audio.format_group_g711").into_owned());
                        let menu = add_group(menu, SampleFormat::G711_FORMATS);
                        let menu = menu.separator().label(t!("panel.audio.format_group_adpcm").into_owned());
                        add_group(menu, SampleFormat::ADPCM_FORMATS)
                    })
            })
            .when(is_endian, |el| {
                el.child(
                    Button::new("audio-endian-toggle")
                        .ghost()
                        .with_size(Size::XSmall)
                        .label(if is_be { "BE" } else { "LE" })
                        .tooltip(t!("panel.audio.endian_tooltip").into_owned())
                        .disabled(!has_editor)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_endian(cx))),
                )
            })
            .child(
                Button::new("audio-channels-toggle")
                    .ghost()
                    .with_size(Size::XSmall)
                    .label(channels_label)
                    .tooltip(t!("panel.audio.channels_tooltip").into_owned())
                    .disabled(!has_editor)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_channels(cx))),
            )
            .child({
                let ent = entity.clone();
                let current_sr = self.config.sample_rate;
                Button::new("audio-rate-dropdown")
                    .ghost()
                    .with_size(Size::XSmall)
                    .dropdown_caret(true)
                    .label(sr_label)
                    .tooltip(t!("panel.audio.rate_tooltip").into_owned())
                    .disabled(!has_editor)
                    .dropdown_menu(move |mut menu, _, _| {
                        for &sr in SAMPLE_RATE_PRESETS {
                            let e = ent.clone();
                            menu = menu.item(PopupMenuItem::new(format!("{sr} Hz")).checked(sr == current_sr).on_click(move |_, _, cx| {
                                e.update(cx, |this, cx| this.set_sample_rate(sr, cx));
                            }));
                        }
                        menu
                    })
            })
            .when_some(detected_header, |el, h| {
                el.child(
                    Button::new("audio-detect-header")
                        .outline()
                        .with_size(Size::XSmall)
                        .icon(IconName::Sparkles)
                        .label(h.container.label().to_string())
                        .tooltip(t!("panel.audio.detect_header_tooltip").into_owned())
                        .disabled(!has_editor)
                        .on_click(cx.listener(|this, _, _, cx| this.apply_detected_header(cx))),
                )
            })
            .when(current_scope != AudioScope::WholeFile, |el| {
                let ent = entity.clone();
                el.child(
                    Button::new("audio-scope-chip")
                        .outline()
                        .with_size(Size::XSmall)
                        .dropdown_caret(true)
                        .label(scope_label)
                        .tooltip(t!("panel.audio.scope_tooltip").into_owned())
                        .disabled(!has_editor)
                        .dropdown_menu(move |menu, _, _| add_scope_items(menu, &ent, current_scope)),
                )
            })
            .when(offset_adjust > 0, |el| {
                el.child(
                    Button::new("audio-offset-chip")
                        .outline()
                        .with_size(Size::XSmall)
                        .label(format!("+{offset_adjust}B"))
                        .tooltip(t!("panel.audio.offset_reset_tooltip").into_owned())
                        .disabled(!has_editor)
                        .on_click(cx.listener(|this, _, _, cx| this.reset_offset_adjust(cx))),
                )
            })
            .when(current_mode == SafetyPlaybackMode::AllowAllWithLimiter, |el| {
                let ent = entity.clone();
                el.child(
                    Button::new("audio-unsafe-mode-chip")
                        .outline()
                        .with_size(Size::XSmall)
                        .dropdown_caret(true)
                        .icon(IconName::TriangleAlert)
                        .label(t!("panel.audio.unsafe_playback_chip").into_owned())
                        .tooltip(t!("panel.audio.unsafe_playback_tooltip").into_owned())
                        .dropdown_menu(move |menu, _, _| add_safety_mode_items(menu, &ent, current_mode)),
                )
            })
            // Spacer + status spinner
            .child(div().flex_1().min_w(px(4.0)))
            .when(is_analyzing || is_preparing, |el| {
                el.child(Icon::new(IconName::LoaderCircle).size(px(13.0)).text_color(muted))
            })
            // Right group: Zoom, Options menu, Close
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
                    .icon(IconName::Maximize)
                    .tooltip(t!("panel.audio.fit_tooltip").into_owned())
                    .disabled(!has_analysis)
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_to_fit(cx))),
            )
            .child({
                let ent = entity.clone();
                Button::new("audio-options-menu")
                    .ghost()
                    .with_size(Size::XSmall)
                    .icon(IconName::SlidersHorizontal)
                    .dropdown_caret(true)
                    .tooltip(t!("panel.audio.options_tooltip").into_owned())
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                        let e_safe = ent.clone();
                        let e_loop = ent.clone();
                        let e_inc = ent.clone();
                        let e_dec = ent.clone();
                        let e_rst = ent.clone();
                        let e_exp = ent.clone();

                        let menu = menu
                            .label(t!("panel.audio.menu_playback").into_owned())
                            .item(
                                PopupMenuItem::new(t!("panel.audio.play_safe").into_owned())
                                    .disabled(!has_analysis || is_preparing)
                                    .on_click(move |_, _, cx| {
                                        e_safe.update(cx, |this, cx| this.play_safe_span(cx));
                                    }),
                            )
                            .item(
                                PopupMenuItem::new(t!("panel.audio.loop_playback").into_owned())
                                    .checked(loop_playback)
                                    .on_click(move |_, _, cx| {
                                        e_loop.update(cx, |this, cx| this.toggle_loop(cx));
                                    }),
                            )
                            .separator()
                            .label(t!("panel.audio.menu_safety_mode").into_owned());
                        let menu = add_safety_mode_items(menu, &ent, current_mode)
                            .separator()
                            .label(t!("panel.audio.menu_scope").into_owned());
                        let menu = add_scope_items(menu, &ent, current_scope);
                        menu.separator()
                            .label(t!("panel.audio.menu_offset", bytes = offset_adjust).into_owned())
                            .item(
                                PopupMenuItem::new(t!("panel.audio.offset_inc").into_owned())
                                    .disabled(!has_editor)
                                    .on_click(move |_, _, cx| {
                                        e_inc.update(cx, |this, cx| this.step_offset_adjust(1, cx));
                                    }),
                            )
                            .item(
                                PopupMenuItem::new(t!("panel.audio.offset_dec").into_owned())
                                    .disabled(!has_editor || offset_adjust == 0)
                                    .on_click(move |_, _, cx| {
                                        e_dec.update(cx, |this, cx| this.step_offset_adjust(-1, cx));
                                    }),
                            )
                            .item(
                                PopupMenuItem::new(t!("panel.audio.offset_reset").into_owned())
                                    .disabled(!has_editor || offset_adjust == 0)
                                    .on_click(move |_, _, cx| {
                                        e_rst.update(cx, |this, cx| this.reset_offset_adjust(cx));
                                    }),
                            )
                            .separator()
                            .item(
                                PopupMenuItem::new(t!("panel.audio.export_wav").into_owned())
                                    .disabled(!has_analysis)
                                    .on_click(move |_, window, cx| {
                                        e_exp.update(cx, |this, cx| this.export_wav(window, cx));
                                    }),
                            )
                    })
            })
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
