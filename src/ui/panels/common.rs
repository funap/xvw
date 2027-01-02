use crate::actions::{MovePanelToDock, ReorderPanelInDock, ResetPanelLayout, TogglePanelVisibility};
use crate::core::panel_layout::{DockArea, PanelId, PanelLayoutSettings, PanelOrientation};
use crate::ui::icon::IconName;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu};
use gpui_kit::component::{
    Icon, Sizable as _, Size, StyledExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    theme::Theme,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, Hsla, InteractiveElement as _, IntoElement, ParentElement, SharedString, StatefulInteractiveElement as _,
    Styled, Window, div, px,
};

/// Appends dock placement, reorder, visibility, and reset actions for `panel` to a popup menu.
pub fn build_panel_dock_context_menu(menu: PopupMenu, panel: PanelId, cx: &App) -> PopupMenu {
    let layout = cx.try_global::<PanelLayoutSettings>().cloned().unwrap_or_default();
    let current_area = layout.dock_of(panel);
    let can_move_up = layout.can_move_up(panel);
    let can_move_down = layout.can_move_down(panel);
    let is_visible = layout.is_panel_visible(panel);

    menu.menu_with_icon_and_disabled(
        rust_i18n::t!("activity_bar.menu_move_left").into_owned(),
        IconName::PanelLeft,
        Box::new(MovePanelToDock { panel, dock: DockArea::Left }),
        current_area == DockArea::Left,
    )
    .menu_with_icon_and_disabled(
        rust_i18n::t!("activity_bar.menu_move_bottom").into_owned(),
        IconName::PanelBottom,
        Box::new(MovePanelToDock { panel, dock: DockArea::Bottom }),
        current_area == DockArea::Bottom,
    )
    .menu_with_icon_and_disabled(
        rust_i18n::t!("activity_bar.menu_move_right").into_owned(),
        IconName::PanelRight,
        Box::new(MovePanelToDock { panel, dock: DockArea::Right }),
        current_area == DockArea::Right,
    )
    .separator()
    .menu_with_icon_and_disabled(
        rust_i18n::t!("activity_bar.menu_move_up").into_owned(),
        IconName::ChevronUp,
        Box::new(ReorderPanelInDock { panel, delta: -1 }),
        !can_move_up,
    )
    .menu_with_icon_and_disabled(
        rust_i18n::t!("activity_bar.menu_move_down").into_owned(),
        IconName::ChevronDown,
        Box::new(ReorderPanelInDock { panel, delta: 1 }),
        !can_move_down,
    )
    .separator()
    .menu(
        if is_visible {
            rust_i18n::t!("activity_bar.menu_hide_panel").into_owned()
        } else {
            rust_i18n::t!("activity_bar.menu_show_panel").into_owned()
        },
        Box::new(TogglePanelVisibility { panel }),
    )
    .menu(rust_i18n::t!("activity_bar.menu_reset_layout").into_owned(), Box::new(ResetPanelLayout))
}

/// Returns the header text color based on the focus state.
/// When focused, it returns `theme.foreground`. When not focused, it returns `theme.muted_foreground`.
pub fn header_text_color(focused: bool, theme: &Theme) -> Hsla {
    if focused { theme.foreground } else { theme.muted_foreground }
}

/// Creates a standardized panel container div with sizing and background.
pub fn panel_container(_is_focused: bool, theme: &Theme) -> Div {
    v_flex().size_full().min_w_0().min_h_0().overflow_hidden().bg(theme.sidebar)
}

/// Creates a standardized panel header toolbar with fixed height, border, and truncating title.
pub fn panel_header(title: impl Into<SharedString>, is_focused: bool, theme: &Theme, badge: Option<AnyElement>, actions: Option<AnyElement>) -> Div {
    let mut title_part = h_flex().flex_1().min_w_0().items_center().gap_2().child(
        div()
            .min_w_0()
            .truncate()
            .whitespace_nowrap()
            .text_xs()
            .font_semibold()
            .text_color(header_text_color(is_focused, theme))
            .child(title.into()),
    );

    if let Some(b) = badge {
        title_part = title_part.child(div().flex_shrink_0().child(b));
    }

    let mut header = h_flex()
        .justify_between()
        .items_center()
        .gap_2()
        .h(px(34.0))
        .flex_shrink_0()
        .px_3()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.sidebar)
        .child(title_part);

    if let Some(act) = actions {
        header = header.child(div().flex_shrink_0().child(act));
    }

    header
}

/// Creates a standardized panel header with the shared dock movement context menu attached.
pub fn panel_header_for(
    panel: PanelId,
    title: impl Into<SharedString>,
    is_focused: bool,
    theme: &Theme,
    badge: Option<AnyElement>,
    actions: Option<AnyElement>,
) -> AnyElement {
    panel_header(title, is_focused, theme, badge, actions)
        .id(("panel-header", panel as u32))
        .context_menu(move |menu, _, cx| build_panel_dock_context_menu(menu, panel, cx))
        .into_any_element()
}

/// Creates a standardized count/status badge for panel headers.
pub fn panel_badge(count_or_text: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .px_1p5()
        .py_0p5()
        .rounded_sm()
        .bg(theme.secondary)
        .whitespace_nowrap()
        .text_xs()
        .text_color(theme.muted_foreground)
        .child(count_or_text.into())
}

/// Creates a slim vertical action rail placed on the right edge of a bottom-docked panel,
/// preserving horizontal width while adding zero vertical height.
pub fn panel_action_rail(panel: PanelId, theme: &Theme, actions: impl IntoIterator<Item = AnyElement>) -> AnyElement {
    v_flex()
        .id(("panel-action-rail", panel as u32))
        .flex_shrink_0()
        .h_full()
        .min_h_0()
        .overflow_y_scroll()
        .px_1()
        .py_1()
        .gap_1()
        .items_center()
        .border_l_1()
        .border_color(theme.border)
        .bg(theme.sidebar)
        .children(actions)
        .context_menu(move |menu, _, cx| build_panel_dock_context_menu(menu, panel, cx))
        .into_any_element()
}

/// Lays out a bottom-docked panel's main content beside its right-edge action rail
/// in a full-size horizontal flex row with stretched cross-axis alignment.
///
/// Uses `div().flex().flex_row()` instead of `h_flex()` because `h_flex()` applies
/// `items_center()`, which collapses child columns without an explicit `h_full()`
/// to their intrinsic height (vertically centering them and collapsing virtualized
/// trees/tables to zero height).
pub fn panel_with_action_rail(panel: PanelId, theme: &Theme, content: impl IntoElement, actions: impl IntoIterator<Item = AnyElement>) -> Div {
    let rail = panel_action_rail(panel, theme, actions);
    div()
        .flex()
        .flex_row()
        .size_full()
        .min_w_0()
        .min_h_0()
        .overflow_hidden()
        .child(v_flex().flex_1().min_w_0().h_full().min_h_0().overflow_hidden().child(content))
        .child(rail)
}

/// Creates a standardized empty / blank state layout adapted to dock orientation.
pub fn panel_empty_state_for(
    orientation: PanelOrientation,
    icon: IconName,
    title: impl Into<SharedString>,
    description: Option<impl Into<SharedString>>,
    action: Option<AnyElement>,
    theme: &Theme,
) -> Div {
    match orientation {
        PanelOrientation::Vertical => {
            let mut container = v_flex()
                .flex_1()
                .size_full()
                .min_w_0()
                .min_h_0()
                .pt_6()
                .pb_3()
                .items_center()
                .px_4()
                .gap_2()
                .child(Icon::new(icon).size(px(28.0)).text_color(theme.muted_foreground))
                .child(div().text_xs().font_medium().text_color(theme.foreground).child(title.into()));

            if let Some(desc) = description {
                container = container.child(div().text_xs().text_center().text_color(theme.muted_foreground).child(desc.into()));
            }

            if let Some(act) = action {
                container = container.child(div().mt_2().w_full().child(act));
            }

            container
        }
        PanelOrientation::Horizontal => {
            let mut text_col = v_flex()
                .min_w_0()
                .gap_0p5()
                .child(div().text_xs().font_medium().text_color(theme.foreground).child(title.into()));

            if let Some(desc) = description {
                text_col = text_col.child(div().text_xs().text_color(theme.muted_foreground).child(desc.into()));
            }

            let mut container = h_flex()
                .flex_1()
                .size_full()
                .min_w_0()
                .min_h_0()
                .px_4()
                .py_2()
                .items_center()
                .justify_center()
                .gap_3()
                .child(Icon::new(icon).size(px(20.0)).flex_shrink_0().text_color(theme.muted_foreground))
                .child(text_col);

            if let Some(act) = action {
                container = container.child(div().flex_shrink_0().ml_1().child(act));
            }

            container
        }
    }
}

/// Creates a standardized section header inside panel bodies.
pub fn panel_section_header(label: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .mt_3()
        .mb_1()
        .px_3()
        .text_xs()
        .font_semibold()
        .text_color(theme.muted_foreground)
        .child(label.into())
}

/// Creates a compact section header for multi-column bottom-dock layouts.
pub fn panel_section_header_compact(label: impl Into<SharedString>, first: bool, theme: &Theme) -> Div {
    div()
        .when(!first, |d| d.mt_2())
        .mb_0p5()
        .px_2()
        .text_xs()
        .font_semibold()
        .text_color(theme.muted_foreground)
        .child(label.into())
}

/// Creates a standardized warning notice banner for panel bodies (e.g., truncated result limits).
pub fn panel_warning_banner(message: impl Into<SharedString>, theme: &Theme, action: Option<AnyElement>, close: Option<AnyElement>) -> Div {
    let mut bar = h_flex()
        .w_full()
        .flex_shrink_0()
        .px_2()
        .py_1()
        .gap_1p5()
        .items_center()
        .bg(theme.warning.opacity(0.16))
        .border_b_1()
        .border_color(theme.warning.opacity(0.4))
        .child(Icon::new(IconName::TriangleAlert).size(px(13.0)).flex_shrink_0().text_color(theme.warning))
        .child(div().flex_1().min_w_0().text_xs().text_color(theme.foreground).child(message.into()));

    if let Some(act) = action {
        bar = bar.child(div().flex_shrink_0().child(act));
    }

    if let Some(btn) = close {
        bar = bar.child(div().flex_shrink_0().child(btn));
    }

    bar
}

/// Creates a standardized compact settings-jump icon button for panel warning banners.
pub fn panel_banner_settings_button(
    id: impl Into<ElementId>,
    tooltip: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    Button::new(id)
        .icon(IconName::Settings)
        .ghost()
        .with_size(Size::XSmall)
        .tooltip(tooltip.into())
        .on_click(on_click)
}

/// Creates a standardized compact close (`×`) button for dismissible panel banners.
pub fn panel_banner_close_button(id: impl Into<ElementId>, on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Button {
    Button::new(id)
        .icon(IconName::Close)
        .ghost()
        .with_size(Size::XSmall)
        .tooltip(rust_i18n::t!("common.close").into_owned())
        .on_click(on_click)
}
