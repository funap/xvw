use std::ops::Range;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{self, Input, InputState};
use gpui_kit::component::{ActiveTheme as _, Disableable, Icon, Sizable, Size, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::fill::{FillParseError, FillPattern, RandomMode, SequentialWidth, parse_pattern_hex, parse_pattern_text, parse_step_val, parse_u64_val};
use crate::core::format::HexCase;
use crate::core::new_file::{FillByteError, parse_fill_byte};
use crate::core::radix::ByteOrder;
use crate::settings::appearance::Appearance;
use crate::ui::i18n::errors::{format_fill_byte_error, format_fill_parse_error};
use crate::ui::icon::IconName;

pub fn init(_cx: &mut App) {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FillTab {
    #[default]
    SingleByte,
    Pattern,
    Sequential,
    Random,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PatternFormat {
    #[default]
    Hex,
    Text,
}

pub enum FillSelectionModalEvent {
    Submit(FillPattern),
}

pub struct FillSelectionModal {
    pub focus_handle: FocusHandle,
    pub range: Range<usize>,
    pub active_tab: FillTab,

    // Single Byte
    pub byte_input: Entity<InputState>,
    pub parsed_byte: Result<u8, FillByteError>,

    // Pattern
    pub pattern_format: PatternFormat,
    pub pattern_input: Entity<InputState>,
    pub parsed_pattern: Result<Vec<u8>, FillParseError>,

    // Sequential
    pub seq_width: SequentialWidth,
    pub seq_order: ByteOrder,
    pub seq_start_input: Entity<InputState>,
    pub seq_step_input: Entity<InputState>,
    pub parsed_seq_start: Result<u64, FillParseError>,
    pub parsed_seq_step: Result<u64, FillParseError>,

    // Random
    pub random_mode: RandomMode,
    pub random_preview_sample: Vec<u8>,
}

impl EventEmitter<FillSelectionModalEvent> for FillSelectionModal {}

impl FillSelectionModal {
    pub fn new(range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 1. Single byte input
        let byte_input = cx.new(|cx| InputState::new(window, cx).placeholder("0x00, 0xFF, 0x90, 255, ' '..."));
        byte_input.update(cx, |input, cx| {
            input.set_value("0x00", window, cx);
        });

        // 2. Pattern input
        let pattern_input = cx.new(|cx| InputState::new(window, cx).placeholder("DE AD BE EF, deadbeef..."));
        pattern_input.update(cx, |input, cx| {
            input.set_value("DE AD BE EF", window, cx);
        });

        // 3. Sequential inputs
        let seq_start_input = cx.new(|cx| InputState::new(window, cx).placeholder("0, 0x00, 0x1000..."));
        let seq_step_input = cx.new(|cx| InputState::new(window, cx).placeholder("1, 2, -1, 0x10..."));
        seq_start_input.update(cx, |input, cx| {
            input.set_value("0", window, cx);
        });
        seq_step_input.update(cx, |input, cx| {
            input.set_value("1", window, cx);
        });

        let focus_handle = cx.focus_handle();

        let this = Self {
            focus_handle,
            range,
            active_tab: FillTab::SingleByte,

            byte_input: byte_input.clone(),
            parsed_byte: parse_fill_byte("0x00"),

            pattern_format: PatternFormat::Hex,
            pattern_input: pattern_input.clone(),
            parsed_pattern: parse_pattern_hex("DE AD BE EF"),

            seq_width: SequentialWidth::U8,
            seq_order: ByteOrder::LittleEndian,
            seq_start_input: seq_start_input.clone(),
            seq_step_input: seq_step_input.clone(),
            parsed_seq_start: parse_u64_val("0"),
            parsed_seq_step: parse_step_val("1"),

            random_mode: RandomMode::Pseudo,
            random_preview_sample: FillPattern::Random { mode: RandomMode::Pseudo }.generate(16),
        };

        // Subscribe to byte input changes & Enter submit
        cx.subscribe(&byte_input, |this, input, event: &input::InputEvent, cx| match event {
            input::InputEvent::Change => {
                let val = input.read(cx).value().to_string();
                this.parsed_byte = parse_fill_byte(&val);
                cx.notify();
            }
            input::InputEvent::PressEnter { .. } => {
                this.try_submit(cx);
            }
            _ => {}
        })
        .detach();

        // Subscribe to pattern input changes & Enter submit
        cx.subscribe(&pattern_input, |this, _input, event: &input::InputEvent, cx| match event {
            input::InputEvent::Change => {
                this.reparse_pattern(cx);
            }
            input::InputEvent::PressEnter { .. } => {
                this.try_submit(cx);
            }
            _ => {}
        })
        .detach();

        // Subscribe to sequential start input changes & Enter submit
        cx.subscribe(&seq_start_input, |this, input, event: &input::InputEvent, cx| match event {
            input::InputEvent::Change => {
                let val = input.read(cx).value().to_string();
                this.parsed_seq_start = parse_u64_val(&val);
                cx.notify();
            }
            input::InputEvent::PressEnter { .. } => {
                this.try_submit(cx);
            }
            _ => {}
        })
        .detach();

        // Subscribe to sequential step input changes & Enter submit
        cx.subscribe(&seq_step_input, |this, input, event: &input::InputEvent, cx| match event {
            input::InputEvent::Change => {
                let val = input.read(cx).value().to_string();
                this.parsed_seq_step = parse_step_val(&val);
                cx.notify();
            }
            input::InputEvent::PressEnter { .. } => {
                this.try_submit(cx);
            }
            _ => {}
        })
        .detach();

        this
    }

    fn try_submit(&mut self, cx: &mut Context<Self>) {
        if let Some(pattern) = self.current_fill_pattern() {
            cx.emit(FillSelectionModalEvent::Submit(pattern));
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        match self.active_tab {
            FillTab::SingleByte => {
                self.byte_input.update(cx, |input, cx| {
                    input.focus(window, cx);
                    input.select_all(window, cx);
                });
            }
            FillTab::Pattern => {
                self.pattern_input.update(cx, |input, cx| {
                    input.focus(window, cx);
                    input.select_all(window, cx);
                });
            }
            FillTab::Sequential => {
                self.seq_start_input.update(cx, |input, cx| {
                    input.focus(window, cx);
                    input.select_all(window, cx);
                });
            }
            FillTab::Random => {
                self.focus_handle.focus(window, cx);
            }
        }
    }

    fn reparse_pattern(&mut self, cx: &mut Context<Self>) {
        let val = self.pattern_input.read(cx).value().to_string();
        self.parsed_pattern = match self.pattern_format {
            PatternFormat::Hex => parse_pattern_hex(&val),
            PatternFormat::Text => parse_pattern_text(&val),
        };
        cx.notify();
    }

    pub fn set_single_byte_preset(&mut self, preset: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.byte_input.update(cx, |input, cx| {
            input.set_value(preset, window, cx);
        });
        self.parsed_byte = parse_fill_byte(preset);
        cx.notify();
    }

    pub fn set_pattern_preset(&mut self, preset: &'static str, format: PatternFormat, window: &mut Window, cx: &mut Context<Self>) {
        self.pattern_format = format;
        self.pattern_input.update(cx, |input, cx| {
            input.set_value(preset, window, cx);
        });
        self.parsed_pattern = match format {
            PatternFormat::Hex => parse_pattern_hex(preset),
            PatternFormat::Text => parse_pattern_text(preset),
        };
        cx.notify();
    }

    pub fn set_seq_preset(&mut self, start: &'static str, step: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.seq_start_input.update(cx, |input, cx| {
            input.set_value(start, window, cx);
        });
        self.seq_step_input.update(cx, |input, cx| {
            input.set_value(step, window, cx);
        });
        self.parsed_seq_start = parse_u64_val(start);
        self.parsed_seq_step = parse_step_val(step);
        cx.notify();
    }

    fn regenerate_random_preview(&mut self) {
        self.random_preview_sample = FillPattern::Random { mode: self.random_mode }.generate(16);
    }

    fn is_current_valid(&self) -> bool {
        match self.active_tab {
            FillTab::SingleByte => self.parsed_byte.is_ok(),
            FillTab::Pattern => self.parsed_pattern.as_ref().is_ok_and(|p| !p.is_empty()),
            FillTab::Sequential => self.parsed_seq_start.is_ok() && self.parsed_seq_step.is_ok(),
            FillTab::Random => true,
        }
    }

    fn current_error_message(&self) -> Option<String> {
        match self.active_tab {
            FillTab::SingleByte => self.parsed_byte.as_ref().err().map(|e| format_fill_byte_error(*e)),
            FillTab::Pattern => self.parsed_pattern.as_ref().err().map(format_fill_parse_error),
            FillTab::Sequential => self
                .parsed_seq_start
                .as_ref()
                .err()
                .map(format_fill_parse_error)
                .or_else(|| self.parsed_seq_step.as_ref().err().map(format_fill_parse_error)),
            FillTab::Random => None,
        }
    }

    pub fn current_fill_pattern(&self) -> Option<FillPattern> {
        if !self.is_current_valid() {
            return None;
        }

        match self.active_tab {
            FillTab::SingleByte => self.parsed_byte.as_ref().ok().map(|&b| FillPattern::SingleByte(b)),
            FillTab::Pattern => self.parsed_pattern.as_ref().ok().map(|p| FillPattern::Pattern(p.clone())),
            FillTab::Sequential => {
                let start = *self.parsed_seq_start.as_ref().ok()?;
                let step = *self.parsed_seq_step.as_ref().ok()?;
                Some(FillPattern::Sequential {
                    width: self.seq_width,
                    start,
                    step,
                    byte_order: self.seq_order,
                })
            }
            FillTab::Random => Some(FillPattern::Random { mode: self.random_mode }),
        }
    }

    fn render_tab_buttons(&self, theme: &gpui_kit::component::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let tab_item = |tab: FillTab, id: &'static str, label: String, cx: &mut Context<Self>| {
            let is_active = self.active_tab == tab;
            let theme = theme.clone();
            div()
                .id(ElementId::Name(format!("tab-btn-{id}").into()))
                .flex_1()
                .py_1p5()
                .px_2()
                .rounded_md()
                .text_xs()
                .font_weight(if is_active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                .text_align(TextAlign::Center)
                .cursor_pointer()
                .when(is_active, |el| el.bg(theme.primary).text_color(theme.primary_foreground))
                .when(!is_active, |el| {
                    el.bg(theme.muted)
                        .text_color(theme.foreground)
                        .hover(|h| h.bg(theme.accent).text_color(theme.accent_foreground))
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        this.active_tab = tab;
                        if tab == FillTab::Random {
                            this.regenerate_random_preview();
                        }
                        this.focus(window, cx);
                        cx.notify();
                    }),
                )
                .child(label)
        };

        h_flex()
            .gap_1p5()
            .p_1()
            .bg(theme.tab_bar)
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .child(tab_item(
                FillTab::SingleByte,
                "single-byte",
                rust_i18n::t!("dialog.fill_selection.tab_single_byte").into_owned(),
                cx,
            ))
            .child(tab_item(
                FillTab::Pattern,
                "pattern",
                rust_i18n::t!("dialog.fill_selection.tab_pattern").into_owned(),
                cx,
            ))
            .child(tab_item(
                FillTab::Sequential,
                "sequential",
                rust_i18n::t!("dialog.fill_selection.tab_sequential").into_owned(),
                cx,
            ))
            .child(tab_item(
                FillTab::Random,
                "random",
                rust_i18n::t!("dialog.fill_selection.tab_random").into_owned(),
                cx,
            ))
    }

    fn render_single_byte_section(&self, theme: &gpui_kit::component::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
        let (preview_text, preview_color) = match &self.parsed_byte {
            Ok(b) => {
                let ascii = if b.is_ascii_graphic() || *b == b' ' {
                    format!("'{}'", *b as char)
                } else {
                    rust_i18n::t!("dialog.fill_selection.non_printable").into_owned()
                };
                (
                    rust_i18n::t!(
                        "dialog.fill_selection.single_byte_preview",
                        hex = hex_case.format_prefixed_pad(*b as usize, 2),
                        dec = b,
                        bin = format!("0b{b:08b}"),
                        ascii = ascii
                    )
                    .into_owned(),
                    theme.muted_foreground,
                )
            }
            Err(e) => (
                rust_i18n::t!("dialog.fill_selection.error_prefix", detail = format_fill_byte_error(*e)).into_owned(),
                theme.danger,
            ),
        };
        let current_byte = self.parsed_byte.as_ref().ok().copied();

        let preset_btn = |id: &'static str, label: String, preset: &'static str, expected: u8, cx: &mut Context<Self>| {
            let is_active = current_byte == Some(expected);
            Button::new(id)
                .label(label)
                .with_size(Size::XSmall)
                .when(is_active, |b| b.primary())
                .when(!is_active, |b| b.ghost())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_single_byte_preset(preset, window, cx);
                }))
        };

        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .child(rust_i18n::t!("dialog.fill_selection.byte_value").into_owned()),
                    )
                    .child(div().text_xs().text_color(preview_color).child(preview_text)),
            )
            .child(Input::new(&self.byte_input).cleanable(true))
            .child(
                h_flex()
                    .gap_1()
                    .flex_wrap()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .mr_1()
                            .child(rust_i18n::t!("common.presets").into_owned()),
                    )
                    .child(preset_btn(
                        "fill-00",
                        rust_i18n::t!("dialog.fill_selection.preset_zeros").into_owned(),
                        "0x00",
                        0x00,
                        cx,
                    ))
                    .child(preset_btn(
                        "fill-ff",
                        rust_i18n::t!("dialog.fill_selection.preset_ones").into_owned(),
                        "0xFF",
                        0xFF,
                        cx,
                    ))
                    .child(preset_btn(
                        "fill-90",
                        rust_i18n::t!("dialog.fill_selection.preset_nop").into_owned(),
                        "0x90",
                        0x90,
                        cx,
                    ))
                    .child(preset_btn(
                        "fill-20",
                        rust_i18n::t!("dialog.fill_selection.preset_spaces").into_owned(),
                        "0x20",
                        0x20,
                        cx,
                    )),
            )
    }

    fn render_pattern_section(&self, theme: &gpui_kit::component::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let is_hex = self.pattern_format == PatternFormat::Hex;
        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();

        let (preview_text, preview_color) = match &self.parsed_pattern {
            Ok(bytes) => {
                let hex_repr: Vec<String> = bytes.iter().take(8).map(|b| hex_case.format_byte(*b)).collect();
                let dots = if bytes.len() > 8 { "..." } else { "" };
                (
                    rust_i18n::t!(
                        "dialog.fill_selection.pattern_length_preview",
                        len = bytes.len(),
                        bytes = format!("{}{dots}", hex_repr.join(" "))
                    )
                    .into_owned(),
                    theme.muted_foreground,
                )
            }
            Err(e) => (
                rust_i18n::t!("dialog.fill_selection.error_prefix", detail = format_fill_parse_error(e)).into_owned(),
                theme.danger,
            ),
        };

        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(rust_i18n::t!("dialog.fill_selection.format_label").into_owned()),
                            )
                            .child(
                                Button::new("format-hex")
                                    .label(rust_i18n::t!("dialog.fill_selection.format_hex").into_owned())
                                    .with_size(Size::XSmall)
                                    .when(is_hex, |b| b.primary())
                                    .when(!is_hex, |b| b.ghost())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.pattern_format = PatternFormat::Hex;
                                        this.pattern_input.update(cx, |input, cx| {
                                            if input.value() == "NULL" {
                                                input.set_value("DE AD BE EF", window, cx);
                                            }
                                            input.set_placeholder("DE AD BE EF, deadbeef...", window, cx);
                                            input.focus(window, cx);
                                            input.select_all(window, cx);
                                        });
                                        this.reparse_pattern(cx);
                                    })),
                            )
                            .child(
                                Button::new("format-text")
                                    .label(rust_i18n::t!("dialog.fill_selection.format_text").into_owned())
                                    .with_size(Size::XSmall)
                                    .when(!is_hex, |b| b.primary())
                                    .when(is_hex, |b| b.ghost())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.pattern_format = PatternFormat::Text;
                                        this.pattern_input.update(cx, |input, cx| {
                                            if input.value() == "DE AD BE EF" {
                                                input.set_value("NULL", window, cx);
                                            }
                                            input.set_placeholder("NULL, TEST, text...", window, cx);
                                            input.focus(window, cx);
                                            input.select_all(window, cx);
                                        });
                                        this.reparse_pattern(cx);
                                    })),
                            ),
                    )
                    .child(div().text_xs().text_color(preview_color).child(preview_text)),
            )
            .child(Input::new(&self.pattern_input).cleanable(true))
            .child(
                h_flex()
                    .gap_1()
                    .flex_wrap()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .mr_1()
                            .child(rust_i18n::t!("common.presets").into_owned()),
                    )
                    .when(is_hex, |el| {
                        el.child(
                            Button::new("pat-zeros")
                                .label("00 00 00 00")
                                .ghost()
                                .with_size(Size::XSmall)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_pattern_preset("00 00 00 00", PatternFormat::Hex, window, cx);
                                })),
                        )
                        .child(
                            Button::new("pat-ff")
                                .label("FF FF FF FF")
                                .ghost()
                                .with_size(Size::XSmall)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_pattern_preset("FF FF FF FF", PatternFormat::Hex, window, cx);
                                })),
                        )
                        .child(
                            Button::new("pat-00ff")
                                .label("00 FF")
                                .ghost()
                                .with_size(Size::XSmall)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_pattern_preset("00 FF", PatternFormat::Hex, window, cx);
                                })),
                        )
                        .child(
                            Button::new("pat-55aa")
                                .label("55 AA")
                                .ghost()
                                .with_size(Size::XSmall)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_pattern_preset("55 AA", PatternFormat::Hex, window, cx);
                                })),
                        )
                        .child(
                            Button::new("pat-deadbeef")
                                .label("DE AD BE EF")
                                .ghost()
                                .with_size(Size::XSmall)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_pattern_preset("DE AD BE EF", PatternFormat::Hex, window, cx);
                                })),
                        )
                    })
                    .when(!is_hex, |el| {
                        el.child(
                            Button::new("pat-null")
                                .label("NULL")
                                .ghost()
                                .with_size(Size::XSmall)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_pattern_preset("NULL", PatternFormat::Text, window, cx);
                                })),
                        )
                        .child(
                            Button::new("pat-test")
                                .label("TEST")
                                .ghost()
                                .with_size(Size::XSmall)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_pattern_preset("TEST", PatternFormat::Text, window, cx);
                                })),
                        )
                        .child(
                            Button::new("pat-debug")
                                .label("DEBUG")
                                .ghost()
                                .with_size(Size::XSmall)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_pattern_preset("DEBUG", PatternFormat::Text, window, cx);
                                })),
                        )
                        .child(
                            Button::new("pat-abcd")
                                .label("ABCD")
                                .ghost()
                                .with_size(Size::XSmall)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_pattern_preset("ABCD", PatternFormat::Text, window, cx);
                                })),
                        )
                        .child(
                            Button::new("pat-divider")
                                .label("----")
                                .ghost()
                                .with_size(Size::XSmall)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_pattern_preset("----", PatternFormat::Text, window, cx);
                                })),
                        )
                    }),
            )
    }

    fn render_sequential_section(&self, theme: &gpui_kit::component::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let width_btn = |w: SequentialWidth, cx: &mut Context<Self>| {
            let is_sel = self.seq_width == w;
            Button::new(ElementId::Name(format!("width-{}", w.byte_size()).into()))
                .label(crate::ui::i18n::labels::sequential_width_label(w))
                .with_size(Size::XSmall)
                .when(is_sel, |b| b.primary())
                .when(!is_sel, |b| b.ghost())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.seq_width = w;
                    cx.notify();
                }))
        };

        let order_btn = |order: ByteOrder, label: &'static str, cx: &mut Context<Self>| {
            let is_sel = self.seq_order == order;
            Button::new(ElementId::Name(format!("order-{label}").into()))
                .label(label)
                .with_size(Size::XSmall)
                .when(is_sel, |b| b.primary())
                .when(!is_sel, |b| b.ghost())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.seq_order = order;
                    cx.notify();
                }))
        };

        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(rust_i18n::t!("dialog.fill_selection.width_label").into_owned()),
                            )
                            .child(width_btn(SequentialWidth::U8, cx))
                            .child(width_btn(SequentialWidth::U16, cx))
                            .child(width_btn(SequentialWidth::U32, cx))
                            .child(width_btn(SequentialWidth::U64, cx)),
                    )
                    .when(self.seq_width != SequentialWidth::U8, |el| {
                        el.child(
                            h_flex()
                                .gap_1p5()
                                .items_center()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(rust_i18n::t!("dialog.fill_selection.endian_label").into_owned()),
                                )
                                .child(order_btn(ByteOrder::LittleEndian, "LE", cx))
                                .child(order_btn(ByteOrder::BigEndian, "BE", cx)),
                        )
                    }),
            )
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(rust_i18n::t!("dialog.fill_selection.start_value").into_owned()),
                            )
                            .child(Input::new(&self.seq_start_input).cleanable(true)),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(rust_i18n::t!("dialog.fill_selection.step_increment").into_owned()),
                            )
                            .child(Input::new(&self.seq_step_input).cleanable(true)),
                    ),
            )
            .child(
                h_flex()
                    .gap_1()
                    .flex_wrap()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .mr_1()
                            .child(rust_i18n::t!("common.presets").into_owned()),
                    )
                    .child(
                        Button::new("seq-p1")
                            .label(rust_i18n::t!("dialog.fill_selection.preset_asc").into_owned())
                            .ghost()
                            .with_size(Size::XSmall)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_seq_preset("0", "1", window, cx);
                            })),
                    )
                    .child(
                        Button::new("seq-m1")
                            .label(rust_i18n::t!("dialog.fill_selection.preset_desc").into_owned())
                            .ghost()
                            .with_size(Size::XSmall)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_seq_preset("255", "-1", window, cx);
                            })),
                    )
                    .child(
                        Button::new("seq-p2")
                            .label(rust_i18n::t!("dialog.fill_selection.preset_even").into_owned())
                            .ghost()
                            .with_size(Size::XSmall)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_seq_preset("0", "2", window, cx);
                            })),
                    )
                    .child(
                        Button::new("seq-p16")
                            .label(rust_i18n::t!("dialog.fill_selection.preset_step16").into_owned())
                            .ghost()
                            .with_size(Size::XSmall)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_seq_preset("0", "16", window, cx);
                            })),
                    ),
            )
    }

    fn render_random_section(&self, theme: &gpui_kit::component::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let is_pseudo = self.random_mode == RandomMode::Pseudo;

        let mode_btn = |mode: RandomMode, id: &'static str, label: String, cx: &mut Context<Self>| {
            let is_sel = self.random_mode == mode;
            Button::new(ElementId::Name(format!("rand-{id}").into()))
                .label(label)
                .with_size(Size::Small)
                .when(is_sel, |b| b.primary())
                .when(!is_sel, |b| b.ghost())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.random_mode = mode;
                    this.regenerate_random_preview();
                    cx.notify();
                }))
        };

        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(rust_i18n::t!("dialog.fill_selection.generator_mode").into_owned()),
                            )
                            .child(mode_btn(
                                RandomMode::Pseudo,
                                "pseudo",
                                crate::ui::i18n::labels::random_mode_label(RandomMode::Pseudo),
                                cx,
                            ))
                            .child(mode_btn(
                                RandomMode::Cryptographic,
                                "crypto",
                                crate::ui::i18n::labels::random_mode_label(RandomMode::Cryptographic),
                                cx,
                            )),
                    )
                    .child(
                        Button::new("refresh-sample")
                            .label(rust_i18n::t!("dialog.fill_selection.new_sample").into_owned())
                            .ghost()
                            .with_size(Size::XSmall)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.regenerate_random_preview();
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .p_2p5()
                    .rounded_md()
                    .bg(theme.muted)
                    .border_1()
                    .border_color(theme.border)
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .when(is_pseudo, |el| el.child(rust_i18n::t!("dialog.fill_selection.pseudo_desc").into_owned()))
                    .when(!is_pseudo, |el| el.child(rust_i18n::t!("dialog.fill_selection.crypto_desc").into_owned())),
            )
    }

    fn render_preview_error(&self, theme: &gpui_kit::component::Theme, error: &str) -> impl IntoElement {
        let is_random = self.active_tab == FillTab::Random;
        let title = if is_random {
            rust_i18n::t!("dialog.fill_selection.sample_output").into_owned()
        } else {
            rust_i18n::t!("dialog.fill_selection.fill_preview").into_owned()
        };
        let icon = if is_random { IconName::Sparkles } else { IconName::Eye };

        v_flex()
            .h(px(126.0))
            .justify_between()
            .p_3()
            .rounded_md()
            .bg(theme.muted)
            .border_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(Icon::new(icon).size_3p5().text_color(theme.muted_foreground))
                            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).child(title)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.danger)
                            .child(rust_i18n::t!("dialog.fill_selection.invalid_input").into_owned()),
                    ),
            )
            .child(
                div()
                    .p_2()
                    .rounded_md()
                    .bg(theme.tab_bar)
                    .border_1()
                    .border_color(theme.border)
                    .text_xs()
                    .text_color(theme.danger)
                    .child(rust_i18n::t!("dialog.fill_selection.error_prefix", detail = error).into_owned()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(rust_i18n::t!("dialog.fill_selection.check_input").into_owned()),
            )
    }

    fn render_preview(&self, theme: &gpui_kit::component::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let font_family = cx.global::<Appearance>().font_family.clone();
        let total_len = self.range.len();

        let pattern_res = match self.active_tab {
            FillTab::SingleByte => match &self.parsed_byte {
                Ok(b) => Ok(FillPattern::SingleByte(*b)),
                Err(e) => Err(format_fill_byte_error(*e)),
            },
            FillTab::Pattern => match &self.parsed_pattern {
                Ok(bytes) => {
                    if bytes.is_empty() {
                        Err(rust_i18n::t!("dialog.fill_selection.pattern_empty").into_owned())
                    } else {
                        Ok(FillPattern::Pattern(bytes.clone()))
                    }
                }
                Err(e) => Err(format_fill_parse_error(e)),
            },
            FillTab::Sequential => {
                let start = match &self.parsed_seq_start {
                    Ok(s) => *s,
                    Err(e) => return self.render_preview_error(theme, &format_fill_parse_error(e)).into_any_element(),
                };
                let step = match &self.parsed_seq_step {
                    Ok(st) => *st,
                    Err(e) => return self.render_preview_error(theme, &format_fill_parse_error(e)).into_any_element(),
                };
                Ok(FillPattern::Sequential {
                    width: self.seq_width,
                    start,
                    step,
                    byte_order: self.seq_order,
                })
            }
            FillTab::Random => Ok(FillPattern::Random { mode: self.random_mode }),
        };

        let pattern = match pattern_res {
            Ok(p) => p,
            Err(e) => return self.render_preview_error(theme, &e).into_any_element(),
        };

        if total_len == 0 {
            return self
                .render_preview_error(theme, &rust_i18n::t!("dialog.fill_selection.no_bytes_selected"))
                .into_any_element();
        }

        let preview_len = total_len.min(16);
        let sample_bytes: Vec<u8> = if self.active_tab == FillTab::Random {
            self.random_preview_sample[..preview_len.min(self.random_preview_sample.len())].to_vec()
        } else {
            pattern.generate(preview_len)
        };

        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
        let mut hex_parts = Vec::with_capacity(preview_len + 1);
        let mut text_parts = Vec::with_capacity(preview_len + 1);

        for (i, &b) in sample_bytes.iter().enumerate() {
            if i == 8 {
                hex_parts.push(String::new());
                text_parts.push(" ".to_string());
            }
            hex_parts.push(hex_case.format_byte(b));
            let ch = if b.is_ascii_graphic() || b == b' ' { b as char } else { '.' };
            text_parts.push(ch.to_string());
        }

        let has_more = total_len > 16;
        let hex_display = if has_more {
            format!("{} ...", hex_parts.join(" "))
        } else {
            hex_parts.join(" ")
        };

        let text_display = if has_more {
            format!("{} ...", text_parts.concat())
        } else {
            text_parts.concat()
        };

        let is_random = self.active_tab == FillTab::Random;
        let title = if is_random {
            rust_i18n::t!("dialog.fill_selection.sample_output").into_owned()
        } else {
            rust_i18n::t!("dialog.fill_selection.fill_preview").into_owned()
        };
        let icon = if is_random { IconName::Sparkles } else { IconName::Eye };

        let range_info = if is_random {
            if total_len <= 16 {
                rust_i18n::t!("dialog.fill_selection.sample_bytes", total = total_len).into_owned()
            } else {
                rust_i18n::t!("dialog.fill_selection.sample_first_16", total = total_len).into_owned()
            }
        } else if total_len <= 16 {
            rust_i18n::t!(
                "dialog.fill_selection.preview_bytes",
                total = total_len,
                hex = hex_case.format_prefixed(total_len)
            )
            .into_owned()
        } else {
            rust_i18n::t!(
                "dialog.fill_selection.preview_first_16",
                total = total_len,
                hex = hex_case.format_prefixed(total_len)
            )
            .into_owned()
        };

        let note = match &pattern {
            FillPattern::SingleByte(b) => {
                let ascii_repr = if b.is_ascii_graphic() || *b == b' ' {
                    format!(" ('{}')", *b as char)
                } else {
                    String::new()
                };
                rust_i18n::t!(
                    "dialog.fill_selection.note_single_byte",
                    total = total_len,
                    hex = hex_case.format_prefixed_pad(*b as usize, 2),
                    ascii = ascii_repr
                )
                .into_owned()
            }
            FillPattern::Pattern(bytes) => rust_i18n::t!("dialog.fill_selection.note_pattern", pat_len = bytes.len(), total = total_len).into_owned(),
            FillPattern::Sequential {
                width,
                start,
                step,
                byte_order,
            } => {
                let order_str = if *width == SequentialWidth::U8 {
                    ""
                } else if !byte_order.is_big_endian() {
                    ", LE"
                } else {
                    ", BE"
                };
                rust_i18n::t!(
                    "dialog.fill_selection.note_sequential",
                    width = crate::ui::i18n::labels::sequential_width_label(*width),
                    start = start,
                    step = format_sequential_step(*step),
                    order = order_str
                )
                .into_owned()
            }
            FillPattern::Random { mode } => {
                rust_i18n::t!("dialog.fill_selection.note_random", mode = crate::ui::i18n::labels::random_mode_label(*mode)).into_owned()
            }
        };

        v_flex()
            .h(px(126.0))
            .justify_between()
            .p_3()
            .rounded_md()
            .bg(theme.muted)
            .border_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(Icon::new(icon).size_3p5().text_color(theme.muted_foreground))
                            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).child(title)),
                    )
                    .child(div().text_xs().text_color(theme.muted_foreground).child(range_info)),
            )
            .child(
                v_flex()
                    .p_2()
                    .rounded_md()
                    .bg(theme.tab_bar)
                    .border_1()
                    .border_color(theme.border)
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .w(px(38.0))
                                    .font_family(font_family.clone())
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("HEX"),
                            )
                            .child(div().font_family(font_family.clone()).text_xs().text_color(theme.foreground).child(hex_display)),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .w(px(38.0))
                                    .font_family(font_family.clone())
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("TEXT"),
                            )
                            .child(div().font_family(font_family).text_xs().text_color(theme.foreground).child(text_display)),
                    ),
            )
            .child(div().text_xs().text_color(theme.muted_foreground).child(note))
            .into_any_element()
    }
}

impl Render for FillSelectionModal {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();

        v_flex()
            .track_focus(&self.focus_handle)
            .gap_3()
            .child(self.render_tab_buttons(&theme, cx))
            .child(div().h(px(148.0)).child(match self.active_tab {
                FillTab::SingleByte => self.render_single_byte_section(&theme, cx).into_any_element(),
                FillTab::Pattern => self.render_pattern_section(&theme, cx).into_any_element(),
                FillTab::Sequential => self.render_sequential_section(&theme, cx).into_any_element(),
                FillTab::Random => self.render_random_section(&theme, cx).into_any_element(),
            }))
            .child(self.render_preview(&theme, cx))
    }
}

/// Formats a sequential fill step (stored as two's-complement `u64`) as a signed string (e.g. `+1`, `-1`).
pub(crate) fn format_sequential_step(step: u64) -> String {
    format!("{:+}", step as i64)
}

/// Formats a byte range and length for display in the Fill Selection dialog.
pub fn format_range_summary(range: &Range<usize>, hex_case: HexCase) -> String {
    let range_len = range.len();
    rust_i18n::t!(
        "dialog.fill_selection.range_summary",
        start = hex_case.format_prefixed_pad(range.start, 8),
        end = hex_case.format_prefixed_pad(range.end, 8),
        count = range_len,
        hex_len = hex_case.format_prefixed(range_len)
    )
    .into_owned()
}

/// Displays the Fill Selection dialog.
pub fn open_fill_selection_dialog(range: Range<usize>, window: &mut Window, cx: &mut App, on_confirm: impl Fn(FillPattern, &mut Window, &mut App) + 'static) {
    if window.has_active_dialog(cx) {
        return;
    }

    let on_confirm = std::rc::Rc::new(on_confirm);
    let view = cx.new(|cx| FillSelectionModal::new(range.clone(), window, cx));

    // Focus and select byte input initially so user can type immediately
    view.update(cx, |v, cx| {
        v.byte_input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    });

    // Submit when Enter is pressed inside any Input field
    let on_confirm_for_enter = on_confirm.clone();
    window
        .subscribe(&view, cx, move |_, event: &FillSelectionModalEvent, window, cx| {
            let FillSelectionModalEvent::Submit(pattern) = event;
            let pattern = pattern.clone();
            window.close_dialog(cx);
            on_confirm_for_enter(pattern, window, cx);
        })
        .detach();

    let on_confirm_for_click = on_confirm.clone();
    let on_confirm_for_ok = on_confirm.clone();
    let view_for_dialog = view.clone();
    let view_for_content = view.clone();
    let view_for_ok = view.clone();

    let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
    let range_str = format_range_summary(&range, hex_case);

    window.open_dialog(cx, move |dialog, _window, cx| {
        let theme = cx.theme();
        let is_valid = view_for_dialog.read(cx).is_current_valid();
        let error_msg = view_for_dialog.read(cx).current_error_message();

        let on_confirm_btn = on_confirm_for_click.clone();
        let view_btn = view_for_dialog.clone();

        dialog
            .w(px(520.0))
            .title(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Icon::new(IconName::Replace).size(px(18.0)).text_color(theme.primary))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_sm()
                            .child(rust_i18n::t!("dialog.fill_selection.title").into_owned()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .px_2()
                            .py_0p5()
                            .rounded_md()
                            .bg(theme.muted)
                            .text_color(theme.muted_foreground)
                            .child(range_str.clone()),
                    ),
            )
            .content({
                let view = view_for_content.clone();
                move |content, _window, _cx| content.child(view.clone())
            })
            .footer(
                DialogFooter::new()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_xs().text_color(theme.danger).child(error_msg.unwrap_or_default())),
                    )
                    .child(
                        Button::new("cancel-btn")
                            .label(rust_i18n::t!("common.cancel").into_owned())
                            .ghost()
                            .with_size(Size::Small)
                            .on_click(|_, window, cx| {
                                window.close_dialog(cx);
                            }),
                    )
                    .child(
                        Button::new("fill-btn")
                            .label(rust_i18n::t!("common.fill").into_owned())
                            .primary()
                            .with_size(Size::Small)
                            .disabled(!is_valid)
                            .on_click(move |_, window, cx| {
                                let pattern = match view_btn.read(cx).current_fill_pattern() {
                                    Some(p) => p,
                                    None => return,
                                };
                                window.close_dialog(cx);
                                on_confirm_btn(pattern, window, cx);
                            }),
                    ),
            )
            .on_ok({
                let on_confirm_ok = on_confirm_for_ok.clone();
                let view_ok = view_for_ok.clone();
                move |_, window, cx| {
                    if let Some(pattern) = view_ok.read(cx).current_fill_pattern() {
                        on_confirm_ok(pattern, window, cx);
                        true
                    } else {
                        false
                    }
                }
            })
    });
}

#[cfg(test)]
mod tests {
    use super::{format_range_summary, format_sequential_step};
    use crate::core::fill::parse_step_val;
    use crate::core::format::HexCase;

    #[test]
    fn test_fill_selection_format_range_str() {
        let range = 0..16;
        let lower = format_range_summary(&range, HexCase::Lower);
        let upper = format_range_summary(&range, HexCase::Upper);
        assert_eq!(lower, "0x00000000 .. 0x00000010 (16 bytes / 0x10)");
        assert_eq!(upper, "0x00000000 .. 0x00000010 (16 bytes / 0x10)");

        let range_ab = 0xab..0xcd;
        assert_eq!(format_range_summary(&range_ab, HexCase::Lower), "0x000000ab .. 0x000000cd (34 bytes / 0x22)");
        assert_eq!(format_range_summary(&range_ab, HexCase::Upper), "0x000000AB .. 0x000000CD (34 bytes / 0x22)");
    }

    #[test]
    fn test_format_sequential_step() {
        assert_eq!(format_sequential_step(0), "+0");
        assert_eq!(format_sequential_step(1), "+1");
        assert_eq!(format_sequential_step(parse_step_val("-1").unwrap()), "-1");
        assert_eq!(format_sequential_step(parse_step_val("-16").unwrap()), "-16");
    }
}
