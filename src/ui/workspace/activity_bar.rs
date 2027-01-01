use std::sync::Mutex;

use crate::core::panel_layout::{DockArea, PanelId, PanelLayoutSettings};
use crate::ui::icon::IconName;
use crate::ui::panels::build_panel_dock_context_menu;
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme, Icon, StyledExt as _};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, EventEmitter, InteractiveElement as _, IntoElement, ParentElement, Render, StatefulInteractiveElement as _,
    Styled, Window, div, px,
};

static ACTIVE_PANEL_DRAG: Mutex<Option<PanelId>> = Mutex::new(None);

/// Drag payload for moving or reordering a dockable panel across rails and Bottom dock tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelDrag {
    pub panel: PanelId,
}

/// Visual preview pill displayed while dragging a panel icon or tab.
pub struct PanelDragPreview {
    panel: PanelId,
}

impl PanelDragPreview {
    pub fn new(panel: PanelId) -> Self {
        if let Ok(mut guard) = ACTIVE_PANEL_DRAG.lock() {
            *guard = Some(panel);
        }
        Self { panel }
    }
}

impl Drop for PanelDragPreview {
    fn drop(&mut self) {
        if let Ok(mut guard) = ACTIVE_PANEL_DRAG.lock()
            && *guard == Some(self.panel)
        {
            *guard = None;
        }
    }
}

impl Render for PanelDragPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .flex()
            .items_center()
            .gap_1p5()
            .px_2p5()
            .py_1()
            .rounded_md()
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow_md()
            .text_xs()
            .font_medium()
            .text_color(theme.foreground)
            .child(Icon::new(panel_icon(self.panel)).size(px(14.0)).text_color(theme.foreground))
            .child(panel_title(self.panel))
    }
}

/// Returns the currently dragged panel iff a `PanelDrag` (not e.g. `TabDrag`) is active.
pub fn active_panel_drag(cx: &App) -> Option<PanelId> {
    if !cx.has_active_drag() {
        return None;
    }
    ACTIVE_PANEL_DRAG.lock().ok().and_then(|guard| *guard)
}

/// Clears the active panel drag marker (e.g. immediately on drop).
pub fn clear_active_panel_drag() {
    if let Ok(mut guard) = ACTIVE_PANEL_DRAG.lock() {
        *guard = None;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RailKind {
    LeftAndBottom,
    Right,
}

/// Returns the icon associated with a dockable tool panel.
pub fn panel_icon(panel: PanelId) -> IconName {
    match panel {
        PanelId::Files => IconName::Files,
        PanelId::Search => IconName::Search,
        PanelId::Strings => IconName::SearchText,
        PanelId::Compression => IconName::PackageSearch,
        PanelId::Yara => IconName::Yara,
        PanelId::Structure => IconName::Braces,
        PanelId::Inspector => IconName::Binary,
        PanelId::Map => IconName::Map,
        PanelId::Checksum => IconName::Hash,
        PanelId::Bookmarks => IconName::Bookmark,
        PanelId::Patterns => IconName::Highlighter,
        PanelId::Scratchpad => IconName::BookOpen,
    }
}

/// Returns the descriptive tooltip label (including shortcut hints where defined) for a panel icon.
pub fn panel_tooltip(panel: PanelId, is_macos: bool) -> String {
    match panel {
        PanelId::Files => rust_i18n::t!("activity_bar.files").into_owned(),
        PanelId::Search => rust_i18n::t!("activity_bar.search", shortcut = if is_macos { "⇧⌘F" } else { "Ctrl+Shift+F" }).into_owned(),
        PanelId::Strings => rust_i18n::t!("activity_bar.strings").into_owned(),
        PanelId::Compression => rust_i18n::t!("activity_bar.compression").into_owned(),
        PanelId::Structure => rust_i18n::t!("activity_bar.structure").into_owned(),
        PanelId::Inspector => rust_i18n::t!("activity_bar.inspector").into_owned(),
        PanelId::Map => rust_i18n::t!("activity_bar.map").into_owned(),
        PanelId::Checksum => rust_i18n::t!("activity_bar.checksum").into_owned(),
        PanelId::Bookmarks => rust_i18n::t!("activity_bar.bookmarks").into_owned(),
        PanelId::Patterns => rust_i18n::t!("activity_bar.patterns").into_owned(),
        PanelId::Yara => rust_i18n::t!("activity_bar.yara").into_owned(),
        PanelId::Scratchpad => rust_i18n::t!("activity_bar.scratchpad").into_owned(),
    }
}

/// Returns a concise display title for a panel (used in Bottom dock tabs and drag previews).
pub fn panel_title(panel: PanelId) -> String {
    match panel {
        PanelId::Files => rust_i18n::t!("menu.view.panel_files").into_owned(),
        PanelId::Search => rust_i18n::t!("menu.view.panel_search").into_owned(),
        PanelId::Strings => rust_i18n::t!("menu.view.panel_strings").into_owned(),
        PanelId::Compression => rust_i18n::t!("menu.view.panel_compression").into_owned(),
        PanelId::Yara => rust_i18n::t!("menu.view.panel_yara").into_owned(),
        PanelId::Structure => rust_i18n::t!("menu.view.panel_structure").into_owned(),
        PanelId::Inspector => rust_i18n::t!("menu.view.panel_inspector").into_owned(),
        PanelId::Map => rust_i18n::t!("menu.view.panel_visual_map").into_owned(),
        PanelId::Checksum => rust_i18n::t!("menu.view.panel_checksum").into_owned(),
        PanelId::Bookmarks => rust_i18n::t!("menu.view.panel_bookmarks").into_owned(),
        PanelId::Patterns => rust_i18n::t!("menu.view.panel_patterns").into_owned(),
        PanelId::Scratchpad => rust_i18n::t!("menu.view.panel_scratchpad").into_owned(),
    }
}

pub enum DockRailEvent {
    TogglePanel(PanelId),
    MovePanel {
        panel: PanelId,
        target_area: DockArea,
        target_index: Option<usize>,
    },
}

pub struct DockRail {
    kind: RailKind,
    layout: PanelLayoutSettings,
}

impl EventEmitter<DockRailEvent> for DockRail {}

impl DockRail {
    pub fn new(kind: RailKind, layout: PanelLayoutSettings, _cx: &mut Context<Self>) -> Self {
        Self { kind, layout }
    }

    pub fn set_layout(&mut self, layout: PanelLayoutSettings, cx: &mut Context<Self>) {
        if self.layout != layout {
            self.layout = layout;
            cx.notify();
        }
    }

    fn render_icon(&self, panel: PanelId, area: DockArea, index: usize, dragged: Option<PanelId>, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let is_active = self.layout.is_panel_visible(panel);
        let is_being_dragged = dragged == Some(panel);
        let active_bg = theme.sidebar_accent.opacity(0.8);
        let hover_bg = theme.sidebar_accent.opacity(0.65);
        let indicator_color = theme.sidebar_primary;
        let fg = theme.foreground;
        let muted = theme.muted_foreground;
        let is_macos = cfg!(target_os = "macos");
        let tooltip: gpui_kit::SharedString = panel_tooltip(panel, is_macos).into();
        let icon = panel_icon(panel);

        div()
            .id(("dock-rail-item", panel as u32))
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .relative()
            .when(is_being_dragged, |el| el.opacity(0.35))
            .drag_over::<PanelDrag>(move |style, drag, _, cx| {
                if drag.panel == panel {
                    style
                } else {
                    style.border_t_2().border_color(cx.theme().drag_border)
                }
            })
            .on_drop(cx.listener(move |_, drag: &PanelDrag, _, cx| {
                clear_active_panel_drag();
                cx.emit(DockRailEvent::MovePanel {
                    panel: drag.panel,
                    target_area: area,
                    target_index: Some(index),
                });
            }))
            .when(is_active, |this| match area {
                DockArea::Left => this.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(6.0))
                        .bottom(px(6.0))
                        .w(px(2.5))
                        .rounded_r_full()
                        .bg(indicator_color),
                ),
                DockArea::Bottom => this.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left(px(8.0))
                        .right(px(8.0))
                        .h(px(2.5))
                        .rounded_t_full()
                        .bg(indicator_color),
                ),
                DockArea::Right => this.child(
                    div()
                        .absolute()
                        .right_0()
                        .top(px(6.0))
                        .bottom(px(6.0))
                        .w(px(2.5))
                        .rounded_l_full()
                        .bg(indicator_color),
                ),
            })
            .child(
                div()
                    .id(("dock-rail-btn", panel as u32))
                    .cursor_pointer()
                    .w(px(34.0))
                    .h(px(34.0))
                    .rounded_md()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(if is_active { fg } else { muted })
                    .when(is_active, |this| this.bg(active_bg))
                    .hover(move |style| style.text_color(fg).bg(if is_active { active_bg } else { hover_bg }))
                    .tooltip(move |_window, cx| cx.new(|_| Tooltip::new(tooltip.clone())).into())
                    .on_drag(PanelDrag { panel }, move |_, _, _, cx| cx.new(|_| PanelDragPreview::new(panel)))
                    .on_click(cx.listener(move |_, _, _window, cx| {
                        cx.emit(DockRailEvent::TogglePanel(panel));
                    }))
                    .child(Icon::new(icon).size(px(20.0)))
                    .context_menu(move |menu, _, cx| build_panel_dock_context_menu(menu, panel, cx)),
            )
    }

    fn render_empty_drop_zone(&self, area: DockArea, icon: IconName, label: String, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let border_color = theme.border;
        let muted = theme.muted_foreground;
        div()
            .id(("dock-drop-zone", area as u32))
            .w(px(36.0))
            .min_h(px(56.0))
            .py_2()
            .px_0p5()
            .rounded_md()
            .border_1()
            .border_dashed()
            .border_color(border_color)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .text_color(muted)
            .drag_over::<PanelDrag>(|style, _, _, cx| {
                let theme = cx.theme();
                style.bg(theme.drop_target).border_color(theme.drag_border).text_color(theme.foreground)
            })
            .on_drop(cx.listener(move |_, drag: &PanelDrag, _, cx| {
                clear_active_panel_drag();
                cx.emit(DockRailEvent::MovePanel {
                    panel: drag.panel,
                    target_area: area,
                    target_index: None,
                });
            }))
            .child(Icon::new(icon).size(px(16.0)))
            .child(div().text_xs().child(label))
            .into_any_element()
    }
}

impl Render for DockRail {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let bg_color = theme.sidebar;
        let border_color = theme.border;
        let dragged = active_panel_drag(cx);
        let is_dragging = dragged.is_some();

        match self.kind {
            RailKind::LeftAndBottom => {
                let left_panels = self.layout.left.panels.clone();
                let bottom_panels = self.layout.bottom.panels.clone();
                let has_bottom = !bottom_panels.is_empty();

                let left_items: Vec<AnyElement> = left_panels
                    .into_iter()
                    .enumerate()
                    .map(|(idx, panel)| self.render_icon(panel, DockArea::Left, idx, dragged, cx).into_any_element())
                    .collect();
                let bottom_items: Vec<AnyElement> = bottom_panels
                    .into_iter()
                    .enumerate()
                    .map(|(idx, panel)| self.render_icon(panel, DockArea::Bottom, idx, dragged, cx).into_any_element())
                    .collect();

                let left_drop_tail = is_dragging.then(|| {
                    self.render_empty_drop_zone(DockArea::Left, IconName::PanelLeft, rust_i18n::t!("activity_bar.drop_left").into_owned(), cx)
                });
                let bottom_drop_zone = is_dragging.then(|| {
                    self.render_empty_drop_zone(
                        DockArea::Bottom,
                        IconName::PanelBottom,
                        rust_i18n::t!("activity_bar.drop_bottom").into_owned(),
                        cx,
                    )
                });

                div()
                    .id("left-dock-rail")
                    .flex()
                    .flex_col()
                    .w(px(44.0))
                    .flex_shrink_0()
                    .h_full()
                    .bg(bg_color)
                    .border_r_1()
                    .border_color(border_color)
                    .items_center()
                    .py_2()
                    .child(
                        div()
                            .id("left-dock-rail-items")
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .overflow_y_scroll()
                            .gap_1()
                            .items_center()
                            .drag_over::<PanelDrag>(|style, _, _, cx| style.bg(cx.theme().drop_target.opacity(0.45)))
                            .on_drop(cx.listener(|_, drag: &PanelDrag, _, cx| {
                                clear_active_panel_drag();
                                cx.emit(DockRailEvent::MovePanel {
                                    panel: drag.panel,
                                    target_area: DockArea::Left,
                                    target_index: None,
                                });
                            }))
                            .children(left_items)
                            .children(left_drop_tail),
                    )
                    .when(has_bottom || is_dragging, |el| {
                        el.child(div().w(px(20.0)).h_px().my_1p5().flex_shrink_0().bg(border_color)).child(
                            div()
                                .id("bottom-dock-rail-items")
                                .flex()
                                .flex_col()
                                .flex_shrink_0()
                                .w_full()
                                .gap_1()
                                .items_center()
                                .drag_over::<PanelDrag>(|style, _, _, cx| style.bg(cx.theme().drop_target.opacity(0.45)))
                                .on_drop(cx.listener(|_, drag: &PanelDrag, _, cx| {
                                    clear_active_panel_drag();
                                    cx.emit(DockRailEvent::MovePanel {
                                        panel: drag.panel,
                                        target_area: DockArea::Bottom,
                                        target_index: None,
                                    });
                                }))
                                .children(bottom_items)
                                .children(bottom_drop_zone),
                        )
                    })
            }
            RailKind::Right => {
                let right_panels = self.layout.right.panels.clone();
                let right_items: Vec<AnyElement> = right_panels
                    .into_iter()
                    .enumerate()
                    .map(|(idx, panel)| self.render_icon(panel, DockArea::Right, idx, dragged, cx).into_any_element())
                    .collect();
                let right_drop_zone = is_dragging.then(|| {
                    self.render_empty_drop_zone(
                        DockArea::Right,
                        IconName::PanelRight,
                        rust_i18n::t!("activity_bar.drop_right").into_owned(),
                        cx,
                    )
                });

                div()
                    .id("right-dock-rail")
                    .flex()
                    .flex_col()
                    .w(px(44.0))
                    .flex_shrink_0()
                    .h_full()
                    .bg(bg_color)
                    .border_l_1()
                    .border_color(border_color)
                    .items_center()
                    .py_2()
                    .child(
                        div()
                            .id("right-dock-rail-items")
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .overflow_y_scroll()
                            .gap_1()
                            .items_center()
                            .drag_over::<PanelDrag>(|style, _, _, cx| style.bg(cx.theme().drop_target.opacity(0.45)))
                            .on_drop(cx.listener(|_, drag: &PanelDrag, _, cx| {
                                clear_active_panel_drag();
                                cx.emit(DockRailEvent::MovePanel {
                                    panel: drag.panel,
                                    target_area: DockArea::Right,
                                    target_index: None,
                                });
                            }))
                            .children(right_items)
                            .children(right_drop_zone),
                    )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{panel_title, panel_tooltip};
    use crate::core::panel_layout::PanelId;

    #[test]
    fn test_panel_tooltips_and_titles_are_non_empty_and_platform_aware() {
        for panel in PanelId::ALL {
            assert!(!panel_tooltip(panel, true).is_empty());
            assert!(!panel_tooltip(panel, false).is_empty());
            assert!(!panel_title(panel).is_empty());
        }
        assert!(panel_tooltip(PanelId::Search, true).contains("⌘"));
        assert!(panel_tooltip(PanelId::Search, false).contains("Ctrl"));
        assert!(panel_tooltip(PanelId::Compression, false).contains("Gzip"));
    }
}
