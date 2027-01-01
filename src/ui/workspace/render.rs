use super::activity_bar::{panel_icon, panel_title};
use super::{ActivePalette, Workspace};
use crate::core::panel_layout::{DockArea, PanelId};
use crate::ui::components::EventInterceptionExt;
use crate::ui::icon::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::{ActiveTheme, Icon, Sizable as _, Size, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .id("workspace")
            .key_context("Workspace")
            .on_action(cx.listener(Self::on_action_focus_hex_view))
            .on_action(cx.listener(Self::on_action_toggle_left_panel))
            .on_action(cx.listener(Self::on_action_toggle_bottom_panel))
            .on_action(cx.listener(Self::on_action_toggle_bottom_panel_maximized))
            .on_action(cx.listener(Self::on_action_toggle_right_panel))
            .on_action(cx.listener(Self::on_action_reset_panel_layout))
            .on_action(cx.listener(Self::on_action_move_panel_to_dock))
            .on_action(cx.listener(Self::on_action_reorder_panel_in_dock))
            .on_action(cx.listener(Self::on_action_toggle_panel_visibility))
            .on_action(cx.listener(Self::on_action_new_file))
            .on_action(cx.listener(Self::on_action_new_empty_file))
            .on_action(cx.listener(Self::on_action_new_scratchpad))
            .on_action(cx.listener(Self::on_action_open_scratchpad_dialog))
            .on_action(cx.listener(Self::on_action_open_scratchpad_file))
            .on_action(cx.listener(Self::on_action_reveal_scratches_in_explorer))
            .on_action(cx.listener(Self::on_action_export_scratchpad_as))
            .on_action(cx.listener(Self::on_action_delete_current_scratchpad))
            .on_action(cx.listener(Self::on_action_quick_open))
            .on_action(cx.listener(Self::on_action_open_scratchpad_palette))
            .on_action(cx.listener(Self::on_action_toggle_scratchpad_mode))
            .on_action(cx.listener(Self::on_action_navigate_to_offset))
            .on_action(cx.listener(Self::on_action_open_file))
            .on_action(cx.listener(Self::on_action_save))
            .on_action(cx.listener(Self::on_action_save_as))
            .on_action(cx.listener(Self::on_action_toggle_read_only))
            .on_action(cx.listener(Self::on_action_close_active_panel))
            .on_action(cx.listener(Self::on_action_open_file_dialog))
            .on_action(cx.listener(Self::on_action_quit))
            .on_action(cx.listener(Self::on_action_select_all))
            .on_action(cx.listener(Self::on_action_go_to_beginning))
            .on_action(cx.listener(Self::on_action_go_to_end))
            .on_action(cx.listener(Self::on_action_navigate_back))
            .on_action(cx.listener(Self::on_action_navigate_forward))
            .on_action(cx.listener(Self::on_action_toggle_edit_column))
            .on_action(cx.listener(Self::on_action_toggle_goto_address))
            .on_action(cx.listener(Self::on_action_toggle_search))
            .on_action(cx.listener(Self::on_action_toggle_replace))
            .on_action(cx.listener(Self::on_action_toggle_search_panel))
            .on_action(cx.listener(Self::on_action_search_next))
            .on_action(cx.listener(Self::on_action_search_prev))
            .on_action(cx.listener(Self::on_action_undo))
            .on_action(cx.listener(Self::on_action_redo))
            .on_action(cx.listener(Self::on_action_cut))
            .on_action(cx.listener(Self::on_action_copy))
            .on_action(cx.listener(Self::on_action_paste))
            .on_action(cx.listener(Self::on_action_copy_as_hexdump))
            .on_action(cx.listener(Self::on_action_copy_as_cpp_array))
            .on_action(cx.listener(Self::on_action_copy_as_hex_stream))
            .on_action(cx.listener(Self::on_action_copy_as_hex_spaces))
            .on_action(cx.listener(Self::on_action_copy_as_printable_text))
            .on_action(cx.listener(Self::on_action_copy_as_base64))
            .on_action(cx.listener(Self::on_action_copy_as_escaped_string))
            .on_action(cx.listener(Self::on_action_copy_as_binary))
            .on_action(cx.listener(Self::on_action_copy_as_rust_array))
            .on_action(cx.listener(Self::on_action_copy_as_json_array))
            .on_action(cx.listener(Self::on_action_bookmark_red))
            .on_action(cx.listener(Self::on_action_bookmark_orange))
            .on_action(cx.listener(Self::on_action_bookmark_yellow))
            .on_action(cx.listener(Self::on_action_bookmark_green))
            .on_action(cx.listener(Self::on_action_bookmark_cyan))
            .on_action(cx.listener(Self::on_action_bookmark_blue))
            .on_action(cx.listener(Self::on_action_bookmark_purple))
            .on_action(cx.listener(Self::on_action_bookmark_pink))
            .on_action(cx.listener(Self::on_action_clear_bookmark))
            .on_action(cx.listener(Self::on_action_clear_all_bookmarks))
            .on_action(cx.listener(Self::on_action_add_custom_break))
            .on_action(cx.listener(Self::on_action_remove_custom_break_backward))
            .on_action(cx.listener(Self::on_action_remove_custom_break_forward))
            .on_action(cx.listener(Self::on_action_remove_custom_breaks_in_range))
            .on_action(cx.listener(Self::on_action_join_line))
            .on_action(cx.listener(Self::on_action_clear_all_custom_breaks))
            .on_action(cx.listener(Self::on_action_show_all_bookmarks))
            .on_action(cx.listener(Self::on_action_hide_all_bookmarks))
            .on_action(cx.listener(Self::on_action_toggle_hide_unbookmarked))
            .on_action(cx.listener(Self::on_action_unfold_bookmark_at_cursor))
            .on_action(cx.listener(Self::on_action_toggle_bookmark_red))
            .on_action(cx.listener(Self::on_action_toggle_bookmark_orange))
            .on_action(cx.listener(Self::on_action_toggle_bookmark_yellow))
            .on_action(cx.listener(Self::on_action_toggle_bookmark_green))
            .on_action(cx.listener(Self::on_action_toggle_bookmark_cyan))
            .on_action(cx.listener(Self::on_action_toggle_bookmark_blue))
            .on_action(cx.listener(Self::on_action_toggle_bookmark_purple))
            .on_action(cx.listener(Self::on_action_toggle_bookmark_pink))
            .on_action(cx.listener(Self::on_action_show_only_bookmark_red))
            .on_action(cx.listener(Self::on_action_show_only_bookmark_orange))
            .on_action(cx.listener(Self::on_action_show_only_bookmark_yellow))
            .on_action(cx.listener(Self::on_action_show_only_bookmark_green))
            .on_action(cx.listener(Self::on_action_show_only_bookmark_cyan))
            .on_action(cx.listener(Self::on_action_show_only_bookmark_blue))
            .on_action(cx.listener(Self::on_action_show_only_bookmark_purple))
            .on_action(cx.listener(Self::on_action_show_only_bookmark_pink))
            .on_action(cx.listener(Self::on_action_set_encoding))
            .on_action(cx.listener(Self::on_action_set_encoding_ascii))
            .on_action(cx.listener(Self::on_action_set_encoding_utf8))
            .on_action(cx.listener(Self::on_action_set_encoding_utf16le))
            .on_action(cx.listener(Self::on_action_set_encoding_utf16be))
            .on_action(cx.listener(Self::on_action_set_radix_hex))
            .on_action(cx.listener(Self::on_action_set_radix_signed_dec))
            .on_action(cx.listener(Self::on_action_set_radix_dec))
            .on_action(cx.listener(Self::on_action_set_radix_oct))
            .on_action(cx.listener(Self::on_action_set_radix_bin))
            .on_action(cx.listener(Self::on_action_set_group_size_1))
            .on_action(cx.listener(Self::on_action_set_group_size_2))
            .on_action(cx.listener(Self::on_action_set_group_size_4))
            .on_action(cx.listener(Self::on_action_set_group_size_8))
            .on_action(cx.listener(Self::on_action_set_byte_order_le))
            .on_action(cx.listener(Self::on_action_set_byte_order_be))
            .on_action(cx.listener(Self::on_action_toggle_byte_order))
            .on_action(cx.listener(Self::on_action_open_diff))
            .on_action(cx.listener(Self::on_action_select_for_compare))
            .on_action(cx.listener(Self::on_action_compare_with_active_file))
            .on_action(cx.listener(Self::on_action_compare_open_files))
            .on_action(cx.listener(Self::on_action_compare_visible_panes))
            .on_action(cx.listener(Self::on_action_swap_diff_files))
            .on_action(cx.listener(Self::on_action_refresh_diff))
            .on_action(cx.listener(Self::on_action_export_diff_html))
            .on_action(cx.listener(Self::on_action_next_difference))
            .on_action(cx.listener(Self::on_action_prev_difference))
            .on_action(cx.listener(Self::on_action_next_unsaved_change))
            .on_action(cx.listener(Self::on_action_prev_unsaved_change))
            .on_action(cx.listener(Self::on_action_toggle_sync_scroll))
            .on_action(cx.listener(Self::on_action_open_settings))
            .on_action(cx.listener(Self::on_action_open_about))
            .on_action(cx.listener(Self::on_action_open_visual_map))
            .on_action(cx.listener(Self::on_action_show_files_tab))
            .on_action(cx.listener(Self::on_action_show_search_tab))
            .on_action(cx.listener(Self::on_action_show_strings_tab))
            .on_action(cx.listener(Self::on_action_show_compression_tab))
            .on_action(cx.listener(Self::on_action_decompress_selection))
            .on_action(cx.listener(Self::on_action_show_structure_tab))
            .on_action(cx.listener(Self::on_action_show_inspector_tab))
            .on_action(cx.listener(Self::on_action_show_checksum_tab))
            .on_action(cx.listener(Self::on_action_show_bookmarks_tab))
            .on_action(cx.listener(Self::on_action_export_bookmarks))
            .on_action(cx.listener(Self::on_action_import_bookmarks))
            .on_action(cx.listener(Self::on_action_show_patterns_tab))
            .on_action(cx.listener(Self::on_action_show_yara_tab))
            .on_action(cx.listener(Self::on_action_show_scratchpad_tab))
            .on_action(cx.listener(Self::on_action_add_selection_to_patterns))
            .on_action(cx.listener(Self::on_action_export_patterns))
            .on_action(cx.listener(Self::on_action_import_patterns))
            .on_action(cx.listener(Self::on_action_import_hex_or_mot))
            .on_action(cx.listener(Self::on_action_import_base64))
            .on_action(cx.listener(Self::on_action_export_base64))
            .on_action(cx.listener(Self::on_action_export_motorola_srec))
            .on_action(cx.listener(Self::on_action_export_intel_hex))
            .on_action(cx.listener(Self::on_action_export_raw_binary))
            .on_action(cx.listener(Self::on_action_load_structure_definition))
            .on_action(cx.listener(Self::on_action_load_structure_definition_from_history))
            .on_action(cx.listener(Self::on_action_remove_structure_definition_from_history))
            .on_action(cx.listener(Self::on_action_remove_file_from_history))
            .on_action(cx.listener(Self::on_action_clear_structure_definition))
            .on_action(cx.listener(Self::on_action_toggle_inline_structure_view))
            .on_action(cx.listener(Self::on_action_expand_all_structure))
            .on_action(cx.listener(Self::on_action_collapse_all_structure))
            .on_action(cx.listener(Self::on_action_open_folder))
            .on_action(cx.listener(Self::on_action_close_folder))
            .on_action(cx.listener(Self::on_action_activate_next_tab))
            .on_action(cx.listener(Self::on_action_activate_previous_tab))
            .on_action(cx.listener(Self::on_action_activate_tab))
            .on_action(cx.listener(Self::on_action_close_other_tabs))
            .on_action(cx.listener(Self::on_action_close_tabs_to_right))
            .on_action(cx.listener(Self::on_action_close_saved_tabs))
            .on_action(cx.listener(Self::on_action_close_all_tabs))
            .on_action(cx.listener(Self::on_action_copy_path))
            .on_action(cx.listener(Self::on_action_copy_file_name))
            .on_action(cx.listener(Self::on_action_reveal_in_explorer))
            .on_action(cx.listener(Self::on_action_split_right))
            .on_action(cx.listener(Self::on_action_split_down))
            .on_action(cx.listener(Self::on_action_focus_next_pane))
            .on_action(cx.listener(Self::on_action_focus_prev_pane))
            .drag_over::<ExternalPaths>(|style, _paths, _window, cx| {
                let theme = cx.theme();
                style.border_2().border_color(theme.drag_border).bg(theme.drop_target)
            })
            .on_drop(cx.listener(move |this, external_paths: &ExternalPaths, window, cx| {
                for path in external_paths.paths() {
                    if path.is_file() {
                        let action = crate::actions::OpenFile::new(path.to_string_lossy().to_string());
                        this.on_action_open_file(&action, window, cx);
                    } else if path.is_dir() {
                        this.panels.file_tree.update(cx, |ft, cx| {
                            ft.set_root_path(path.clone(), cx);
                        });
                        this.activate_panel(PanelId::Files, window, cx);
                    }
                }
                cx.notify();
            }))
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(self.title_bar.clone())
            .child({
                let dragged_panel = super::activity_bar::active_panel_drag(cx);
                let show_right_rail = !self.panel_layout.right.panels.is_empty() || dragged_panel.is_some();
                let center_content = if self.pane_tree.read(cx).is_empty() {
                    super::welcome::render_welcome_screen(self.recent_file_history.entries(), cx)
                } else {
                    self.pane_tree.clone().into_any_element()
                };

                let border_color = theme.border;
                let sidebar_bg = theme.sidebar;
                let primary_color = theme.primary;
                let fg_color = theme.foreground;
                let muted_fg = theme.muted_foreground;
                let hover_bg = theme.sidebar_accent.opacity(0.65);

                let center_column = if let Some(active_bottom) = self.panel_layout.visible_panel(DockArea::Bottom) {
                    let bottom_panels = self.panel_layout.bottom.panels.clone();
                    let bottom_height = self.panel_layout.bottom.size;
                    let is_maximized = self.panel_layout.bottom.maximized;
                    let (_, min_h, max_h) = DockArea::Bottom.size_bounds();

                    let tab_strip = h_flex()
                        .id("bottom-dock-tab-strip")
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .overflow_x_scroll()
                        .items_center()
                        .drag_over::<super::activity_bar::PanelDrag>(|style, _, _, cx| style.bg(cx.theme().drop_target.opacity(0.45)))
                        .on_drop(cx.listener(|this, drag: &super::activity_bar::PanelDrag, window, cx| {
                            super::activity_bar::clear_active_panel_drag();
                            this.move_panel_to_dock(drag.panel, DockArea::Bottom, None, window, cx);
                        }))
                        .children(bottom_panels.into_iter().enumerate().map(|(idx, panel)| {
                            let is_active = panel == active_bottom;
                            let is_being_dragged = dragged_panel == Some(panel);
                            let icon = panel_icon(panel);
                            let label = panel_title(panel);
                            div()
                                .id(("bottom-dock-tab", panel as u32))
                                .relative()
                                .h_full()
                                .px_2p5()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .cursor_pointer()
                                .flex_shrink_0()
                                .text_xs()
                                .when(is_being_dragged, |el| el.opacity(0.35))
                                .when(is_active, |el| el.text_color(fg_color).font_medium())
                                .when(!is_active, |el| el.text_color(muted_fg).hover(move |s| s.text_color(fg_color).bg(hover_bg)))
                                .when(is_active, |el| {
                                    el.child(div().absolute().bottom_0().left_0().right_0().h(px(2.0)).bg(primary_color))
                                })
                                .on_drag(super::activity_bar::PanelDrag { panel }, move |_, _, _, cx| {
                                    cx.new(|_| super::activity_bar::PanelDragPreview::new(panel))
                                })
                                .drag_over::<super::activity_bar::PanelDrag>(move |style, drag, _, cx| {
                                    if drag.panel == panel {
                                        style
                                    } else {
                                        style.border_l_2().border_color(cx.theme().drag_border)
                                    }
                                })
                                .on_drop(cx.listener(move |this, drag: &super::activity_bar::PanelDrag, window, cx| {
                                    super::activity_bar::clear_active_panel_drag();
                                    this.move_panel_to_dock(drag.panel, DockArea::Bottom, Some(idx), window, cx);
                                }))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.activate_panel(panel, window, cx);
                                }))
                                .child(Icon::new(icon).size(px(13.0)))
                                .child(label)
                                .context_menu(move |menu, _, cx| crate::ui::panels::build_panel_dock_context_menu(menu, panel, cx))
                        }));

                    let maximize_tooltip = if is_maximized {
                        rust_i18n::t!("panel.dock.restore_tooltip").into_owned()
                    } else {
                        rust_i18n::t!("panel.dock.maximize_tooltip").into_owned()
                    };
                    let close_tooltip = rust_i18n::t!("panel.dock.close_tooltip").into_owned();

                    let header_bar = h_flex()
                        .w_full()
                        .h(px(28.0))
                        .flex_shrink_0()
                        .items_center()
                        .justify_between()
                        .pr_1()
                        .bg(sidebar_bg)
                        .border_b_1()
                        .border_color(border_color)
                        .child(tab_strip)
                        .child(
                            h_flex()
                                .flex_shrink_0()
                                .items_center()
                                .gap_0p5()
                                .child(
                                    Button::new("bottom-dock-maximize")
                                        .ghost()
                                        .with_size(Size::XSmall)
                                        .icon(if is_maximized { IconName::Minimize } else { IconName::Maximize })
                                        .tooltip(maximize_tooltip)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.on_action_toggle_bottom_panel_maximized(&crate::actions::ToggleBottomPanelMaximized, window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("bottom-dock-close")
                                        .ghost()
                                        .with_size(Size::XSmall)
                                        .icon(IconName::Close)
                                        .tooltip(close_tooltip)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.set_dock_visible(DockArea::Bottom, false, window, cx);
                                        })),
                                ),
                        );

                    let bottom_dock_view = v_flex()
                        .size_full()
                        .min_w_0()
                        .min_h_0()
                        .overflow_hidden()
                        .border_t_1()
                        .border_color(border_color)
                        .child(header_bar)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .min_h_0()
                                .overflow_hidden()
                                .child(self.panels.render_panel(active_bottom)),
                        );

                    if is_maximized {
                        bottom_dock_view.into_any_element()
                    } else {
                        let view = cx.entity().clone();
                        v_resizable("workspace-bottom-resize")
                            .with_state(&self.bottom_dock_resizable_state)
                            .on_resize(move |state, _window, cx| {
                                let sizes = state.read(cx).sizes();
                                if let Some(bottom_size) = sizes.last() {
                                    let h = bottom_size.as_f32();
                                    view.update(cx, |this, cx| {
                                        if this.panel_layout.set_dock_size(DockArea::Bottom, h) {
                                            let snapshot = this.panel_layout.clone();
                                            cx.set_global(snapshot);
                                            crate::settings::save_current(cx);
                                        }
                                    });
                                }
                            })
                            .child(resizable_panel().child(center_content))
                            .child(
                                resizable_panel()
                                    .size(px(bottom_height))
                                    .size_range(px(min_h)..px(max_h))
                                    .flex_none()
                                    .child(bottom_dock_view),
                            )
                            .into_any_element()
                    }
                } else {
                    center_content
                };

                let center_and_right = if let Some(active_right) = self.panel_layout.visible_panel(DockArea::Right) {
                    let right_width = self.panel_layout.right.size;
                    let (_, min_w, max_w) = DockArea::Right.size_bounds();
                    let view = cx.entity().clone();

                    h_resizable("workspace-right-resize")
                        .with_state(&self.right_dock_resizable_state)
                        .on_resize(move |state, _window, cx| {
                            let sizes = state.read(cx).sizes();
                            if let Some(right_size) = sizes.last() {
                                let w = right_size.as_f32();
                                view.update(cx, |this, cx| {
                                    if this.panel_layout.set_dock_size(DockArea::Right, w) {
                                        let snapshot = this.panel_layout.clone();
                                        cx.set_global(snapshot);
                                        if active_right == PanelId::Scratchpad && cx.has_global::<crate::settings::ScratchpadSettings>() {
                                            cx.update_global::<crate::settings::ScratchpadSettings, _>(|settings, _| {
                                                settings.set_panel_width(w);
                                            });
                                        }
                                        crate::settings::save_current(cx);
                                    }
                                });
                            }
                        })
                        .child(resizable_panel().child(center_column))
                        .child(
                            resizable_panel()
                                .size(px(right_width))
                                .size_range(px(min_w)..px(max_w))
                                .flex_none()
                                .child(
                                    div()
                                        .size_full()
                                        .min_w_0()
                                        .min_h_0()
                                        .overflow_hidden()
                                        .border_l_1()
                                        .border_color(border_color)
                                        .child(self.panels.render_panel(active_right)),
                                ),
                        )
                        .into_any_element()
                } else {
                    center_column
                };

                let main_layout = if let Some(active_left) = self.panel_layout.visible_panel(DockArea::Left) {
                    let left_width = self.panel_layout.left.size;
                    let (_, min_w, max_w) = DockArea::Left.size_bounds();
                    let view = cx.entity().clone();

                    h_resizable("workspace-left-resize")
                        .with_state(&self.left_dock_resizable_state)
                        .on_resize(move |state, _window, cx| {
                            let sizes = state.read(cx).sizes();
                            if let Some(left_size) = sizes.first() {
                                let w = left_size.as_f32();
                                view.update(cx, |this, cx| {
                                    if this.panel_layout.set_dock_size(DockArea::Left, w) {
                                        let snapshot = this.panel_layout.clone();
                                        cx.set_global(snapshot);
                                        if active_left == PanelId::Scratchpad && cx.has_global::<crate::settings::ScratchpadSettings>() {
                                            cx.update_global::<crate::settings::ScratchpadSettings, _>(|settings, _| {
                                                settings.set_panel_width(w);
                                            });
                                        }
                                        crate::settings::save_current(cx);
                                    }
                                });
                            }
                        })
                        .child(
                            resizable_panel()
                                .size(px(left_width))
                                .size_range(px(min_w)..px(max_w))
                                .flex_none()
                                .child(
                                    div()
                                        .size_full()
                                        .min_w_0()
                                        .min_h_0()
                                        .overflow_hidden()
                                        .border_r_1()
                                        .border_color(border_color)
                                        .child(self.panels.render_panel(active_left)),
                                ),
                        )
                        .child(resizable_panel().child(center_and_right))
                        .into_any_element()
                } else {
                    center_and_right
                };

                div()
                    .track_focus(&self.focus_handle)
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.left_rail.clone())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .size_full()
                            .min_w_0()
                            .min_h_0()
                            .overflow_hidden()
                            .child(main_layout),
                    )
                    .when(show_right_rail, |el| el.child(self.right_rail.clone()))
            })
            .child(self.status_bar.clone())
            .when_some(self.active_palette.clone(), |el, palette| {
                let content = match palette {
                    ActivePalette::QuickOpen(modal) => modal.into_any_element(),
                    ActivePalette::CommandPalette(modal) => modal.into_any_element(),
                };
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(theme.overlay)
                        .flex()
                        .items_start()
                        .justify_center()
                        .pt(px(80.0))
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                this.close_active_palette(window, cx);
                            }),
                        )
                        .block_scroll()
                        .child(content),
                )
            })
    }
}
