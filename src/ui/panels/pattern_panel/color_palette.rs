//! Color palette picker widget helper for background and text colors in `PatternPanel`.

use super::PatternPanel;
use super::model::pattern_palette_color_name;
use crate::core::pattern::{PatternColor, PatternPaletteColor};
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Sizable, Size, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;

/// Identifies whether a palette picker edits background color or text color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorTarget {
    Background,
    Foreground,
}

impl ColorTarget {
    pub fn id_prefix(self) -> &'static str {
        match self {
            Self::Background => "pat-bg",
            Self::Foreground => "pat-fg",
        }
    }

    pub fn is_background(self) -> bool {
        matches!(self, Self::Background)
    }
}

/// Renders a compact color palette section containing:
/// - "None" (clear/auto) option
/// - Curated 14-color swatch palette
/// - Custom `#RRGGBB` / `#RRGGBBAA` hex input + Apply button
pub fn render_color_palette_section(
    target: ColorTarget,
    label: String,
    current: PatternColor,
    hex_input: &Entity<InputState>,
    cx: &mut Context<PatternPanel>,
) -> impl IntoElement {
    let theme = cx.theme().clone();
    let prefix = target.id_prefix();
    let is_none = current.is_none();

    let mut swatches = h_flex().items_center().gap_1().flex_wrap();

    // "None" (unspecified / auto) button
    let none_tip: SharedString = if target.is_background() {
        t!("panel.pattern.color_none_bg_tooltip").into_owned().into()
    } else {
        t!("panel.pattern.color_none_fg_tooltip").into_owned().into()
    };
    swatches = swatches.child(
        div()
            .id(SharedString::from(format!("{prefix}-none")))
            .h(px(18.0))
            .px_1p5()
            .rounded_sm()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .text_xs()
            .bg(if is_none { theme.primary.opacity(0.2) } else { theme.secondary })
            .text_color(if is_none { theme.foreground } else { theme.muted_foreground })
            .border_1()
            .border_color(if is_none { theme.primary } else { theme.border })
            .tooltip(move |_window, cx| cx.new(|_| Tooltip::new(none_tip.clone())).into())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.set_draft_color(target, PatternColor::None, window, cx);
            }))
            .child(t!("panel.pattern.color_none").into_owned()),
    );

    // Preset swatches
    for &preset in PatternPaletteColor::ALL_PRESETS {
        let is_selected = current == PatternColor::Preset(preset);
        let swatch_hsla: Hsla = preset.to_swatch_rgba().into();
        let tip: SharedString = pattern_palette_color_name(preset).into();
        swatches = swatches.child(
            div()
                .id(SharedString::from(format!("{prefix}-{}", preset.key())))
                .w(px(16.0))
                .h(px(16.0))
                .rounded_full()
                .bg(swatch_hsla)
                .cursor_pointer()
                .border_2()
                .border_color(if is_selected { theme.foreground } else { theme.border.opacity(0.6) })
                .tooltip(move |_window, cx| cx.new(|_| Tooltip::new(tip.clone())).into())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_draft_color(target, PatternColor::Preset(preset), window, cx);
                })),
        );
    }

    let custom_row = h_flex()
        .items_center()
        .gap_1()
        .child(div().w(px(108.0)).child(Input::new(hex_input).xsmall().cleanable(true)))
        .child(
            Button::new(SharedString::from(format!("{prefix}-apply-hex")))
                .outline()
                .with_size(Size::XSmall)
                .label(t!("panel.pattern.apply_color").into_owned())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.apply_draft_custom_hex(target, window, cx);
                })),
        );

    v_flex()
        .gap_1()
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .child(div().text_xs().text_color(theme.muted_foreground).child(label))
                .when_some(current.swatch_rgba(), |el, rgba| {
                    let preview: Hsla = rgba.into();
                    el.child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .child(div().w(px(10.0)).h(px(10.0)).rounded_sm().bg(preview).border_1().border_color(theme.border))
                            .child(div().text_xs().text_color(theme.muted_foreground).child(current.to_hex_input())),
                    )
                }),
        )
        .child(swatches)
        .child(custom_row)
}
