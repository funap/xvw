//! `gpui_kit::component::color_picker::ColorPicker` helpers for background and text colors in `PatternPanel`.

use super::PatternPanel;
use crate::core::color::RgbaColor;
use crate::core::pattern::{PatternColor, PatternPaletteColor};
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Sizable, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;

/// Maximum number of featured swatches matching `gpui_kit`'s `w_72` popover row width.
const FEATURED_COLOR_COUNT: usize = 12;

/// Identifies whether a color picker edits background color or text color.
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

/// Curated featured swatches displayed at the top of `gpui_kit::component::color_picker::ColorPicker`.
pub fn featured_colors_for(target: ColorTarget) -> Vec<Hsla> {
    PatternPaletteColor::ALL_PRESETS
        .iter()
        .take(FEATURED_COLOR_COUNT)
        .map(|&preset| {
            let rgba = if target.is_background() { preset.to_bg_rgba() } else { preset.to_fg_rgba() };
            Hsla::from(rgba)
        })
        .collect()
}

/// Converts a `PatternColor` into the initial `Hsla` value shown in `ColorPickerState`.
pub fn picker_hsla_for(target: ColorTarget, color: PatternColor) -> Option<Hsla> {
    let rgba = if target.is_background() { color.resolve_bg()? } else { color.resolve_fg()? };
    Some(Hsla::from(rgba))
}

/// Converts a committed `ColorPickerEvent::Change` value back into a persisted `PatternColor`.
pub fn pattern_color_from_picker(target: ColorTarget, color: Option<Hsla>) -> PatternColor {
    let Some(hsla) = color else {
        return PatternColor::None;
    };
    let rgba = RgbaColor::from(hsla);
    if rgba.a == 0 {
        return PatternColor::None;
    }
    if target.is_background() {
        if let Some(&preset) = PatternPaletteColor::ALL_PRESETS.iter().find(|&&p| p.to_bg_rgba() == rgba) {
            return PatternColor::Preset(preset);
        }
        PatternColor::Custom(rgba)
    } else {
        let opaque = RgbaColor::rgb(rgba.r, rgba.g, rgba.b);
        if let Some(&preset) = PatternPaletteColor::ALL_PRESETS.iter().find(|&&p| p.to_fg_rgba() == opaque) {
            return PatternColor::Preset(preset);
        }
        PatternColor::Custom(opaque)
    }
}

/// Returns the popover anchor matching the panel's dock orientation.
pub fn color_picker_anchor(orientation: crate::core::panel_layout::PanelOrientation) -> Anchor {
    match orientation {
        crate::core::panel_layout::PanelOrientation::Horizontal => Anchor::BottomLeft,
        crate::core::panel_layout::PanelOrientation::Vertical => Anchor::TopLeft,
    }
}

/// Renders a compact color row powered by `gpui_kit::component::color_picker::ColorPicker`
/// along with a hex readout and a "None" clear toggle.
pub fn render_color_picker_row(
    target: ColorTarget,
    label: String,
    current: PatternColor,
    picker_state: &Entity<ColorPickerState>,
    orientation: crate::core::panel_layout::PanelOrientation,
    cx: &mut Context<PatternPanel>,
) -> impl IntoElement {
    let theme = cx.theme().clone();
    let prefix = target.id_prefix();
    let is_none = current.is_none();

    let none_tip: SharedString = if target.is_background() {
        t!("panel.pattern.color_none_bg_tooltip").into_owned().into()
    } else {
        t!("panel.pattern.color_none_fg_tooltip").into_owned().into()
    };

    let hex_label = if is_none {
        t!("panel.pattern.color_none").into_owned()
    } else {
        current.to_hex_input()
    };

    h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap_2()
        .child(div().text_xs().text_color(theme.muted_foreground).child(label.clone()))
        .child(
            h_flex()
                .items_center()
                .gap_1p5()
                .child(
                    ColorPicker::new(picker_state)
                        .small()
                        .featured_colors(featured_colors_for(target))
                        .anchor(color_picker_anchor(orientation))
                        .accessibility_label(label),
                )
                .child(div().w(px(64.0)).truncate().text_xs().text_color(theme.muted_foreground).child(hex_label))
                .child(
                    div()
                        .id(SharedString::from(format!("{prefix}-none")))
                        .h(px(20.0))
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
                            this.clear_draft_color(target, window, cx);
                        }))
                        .child(t!("panel.pattern.color_none").into_owned()),
                ),
        )
}
