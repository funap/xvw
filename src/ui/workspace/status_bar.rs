use crate::actions::*;
use crate::app_state::InsertModeState;
use crate::core::changes::{ChangeKind, CursorChangeHint, UnsavedChangeSummary};
use crate::core::editor::Editor;
use crate::core::encoding::Encoding;
use crate::core::format::{HexCase, classify_text_repr, decode_uint_value_with_case, format_binary_repr, format_size_friendly};
use crate::core::radix::{ByteGroupSize, DisplayRadix};
use crate::settings::appearance::Appearance;
use crate::ui::i18n::errors::format_text_repr;
use crate::ui::icon::IconName;
use crate::ui::views::diff_view::{DiffSide, DiffView};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::status_bar::StatusBar as KitStatusBar;
use gpui_kit::component::{ActiveTheme, Sizable as _, Size, StyledExt, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::*;

#[derive(Clone, PartialEq, Action)]
#[action(namespace = status_bar, no_json)]
struct CopyStatusText {
    value: String,
    description: String,
}

pub enum StatusBarEvent {
    #[allow(dead_code)]
    ToggleLeftPanel,
}

pub struct StatusBar {
    focus_handle: FocusHandle,
    active_editor: Option<WeakEntity<Editor>>,
    editor_subscription: Option<Subscription>,
    active_diff_view: Option<WeakEntity<DiffView>>,
    diff_subscription: Option<Subscription>,
    _insert_mode_subscription: Subscription,
    _hex_case_subscription: Subscription,
    _unsaved_markers_subscription: Subscription,
    _language_subscription: Subscription,
}

/// Resolves the encoding shown in the status bar, giving precedence to an active diff tab
/// over any fallback background editor.
pub(crate) fn resolve_status_bar_encoding(diff_encoding: Option<Encoding>, editor_encoding: Option<Encoding>) -> Option<Encoding> {
    diff_encoding.or(editor_encoding)
}

fn format_unsaved_byte_count(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

pub(crate) fn format_unsaved_summary_parts(summary: UnsavedChangeSummary) -> Vec<(ChangeKind, String)> {
    let mut parts = Vec::new();
    if summary.modified_bytes > 0 {
        parts.push((ChangeKind::Modified, format!("~{}", format_unsaved_byte_count(summary.modified_bytes))));
    }
    if summary.inserted_bytes > 0 {
        parts.push((ChangeKind::Inserted, format!("+{}", format_unsaved_byte_count(summary.inserted_bytes))));
    }
    if summary.deleted_bytes > 0 {
        parts.push((ChangeKind::Deleted, format!("-{}", format_unsaved_byte_count(summary.deleted_bytes))));
    }
    parts
}

fn format_hex_byte(byte: u8, hex_case: HexCase) -> String {
    match hex_case {
        HexCase::Lower => format!("{byte:02x}"),
        HexCase::Upper => format!("{byte:02X}"),
    }
}

fn format_hex_bytes(bytes: &[u8], hex_case: HexCase) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(3));
    for (idx, &byte) in bytes.iter().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        out.push_str(&format_hex_byte(byte, hex_case));
    }
    out
}

pub(crate) fn format_unsaved_cursor_hint(hint: &CursorChangeHint, hex_case: HexCase) -> (ChangeKind, String) {
    match hint {
        CursorChangeHint::Modified { saved_bytes } => {
            let text = match saved_bytes.len() {
                0 => rust_i18n::t!("status_bar.hint_modified").into_owned(),
                1 => rust_i18n::t!("status_bar.hint_was_single", hex = format_hex_byte(saved_bytes[0], hex_case)).into_owned(),
                2..=4 => rust_i18n::t!("status_bar.hint_was_multi", bytes = format_hex_bytes(saved_bytes, hex_case)).into_owned(),
                n => rust_i18n::t!(
                    "status_bar.hint_was_truncated",
                    bytes = format_hex_bytes(&saved_bytes[..4], hex_case),
                    count = n
                )
                .into_owned(),
            };
            (ChangeKind::Modified, text)
        }
        CursorChangeHint::Inserted => (ChangeKind::Inserted, rust_i18n::t!("status_bar.hint_inserted").into_owned()),
        CursorChangeHint::Deleted { saved_bytes } => {
            let text = match saved_bytes.len() {
                0 => rust_i18n::t!("status_bar.hint_deleted").into_owned(),
                1 => rust_i18n::t!("status_bar.hint_deleted_single", hex = format_hex_byte(saved_bytes[0], hex_case)).into_owned(),
                2..=4 => rust_i18n::t!(
                    "status_bar.hint_deleted_multi",
                    bytes = format_hex_bytes(saved_bytes, hex_case),
                    count = saved_bytes.len()
                )
                .into_owned(),
                n => rust_i18n::t!("status_bar.hint_deleted_count", count = n).into_owned(),
            };
            (ChangeKind::Deleted, text)
        }
    }
}

impl EventEmitter<StatusBarEvent> for StatusBar {}

impl StatusBar {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let _insert_mode_subscription = cx.observe_global::<InsertModeState>(|_, cx| {
            cx.notify();
        });
        let _hex_case_subscription = cx.observe_global::<HexCase>(|_, cx| {
            cx.notify();
        });
        let _unsaved_markers_subscription = cx.observe_global::<crate::settings::ShowUnsavedChangeMarkers>(|_, cx| {
            cx.notify();
        });
        let _language_subscription = cx.observe_global::<crate::settings::language::Language>(|_, cx| {
            cx.notify();
        });
        Self {
            focus_handle,
            active_editor: None,
            editor_subscription: None,
            active_diff_view: None,
            diff_subscription: None,
            _insert_mode_subscription,
            _hex_case_subscription,
            _unsaved_markers_subscription,
            _language_subscription,
        }
    }

    pub fn set_active_editor(&mut self, editor: Option<Entity<Editor>>, cx: &mut Context<Self>) {
        self.editor_subscription = None;
        self.active_editor = editor.as_ref().map(|e| e.downgrade());
        if let Some(editor) = editor {
            self.editor_subscription = Some(cx.observe(&editor, |_, _, cx| {
                cx.notify();
            }));
        }
        cx.notify();
    }

    /// Sets the currently active diff view so the status bar reflects and updates with its encoding.
    pub fn set_active_diff_view(&mut self, diff_view: Option<Entity<DiffView>>, cx: &mut Context<Self>) {
        self.diff_subscription = None;
        self.active_diff_view = diff_view.as_ref().map(|d| d.downgrade());
        if let Some(diff_view) = diff_view {
            self.diff_subscription = Some(cx.observe(&diff_view, |_, _, cx| {
                cx.notify();
            }));
        }
        cx.notify();
    }

    fn on_copy_status_text(&mut self, action: &CopyStatusText, window: &mut Window, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(action.value.clone()));
        window.push_notification(
            Notification::info(rust_i18n::t!("status_bar.copied_item", desc = action.description).into_owned()),
            cx,
        );
    }
}

impl Render for StatusBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let unsaved_colors = crate::ui::views::hex_view::paint::UnsavedChangeColors::from_theme(theme);
        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
        let insert_mode_enabled = InsertModeState::is_enabled(cx);
        let active_diff_view = self.active_diff_view.as_ref().and_then(|d| d.upgrade());
        let active_editor = active_diff_view
            .as_ref()
            .map(|d| d.read(cx).active_side_editor())
            .or_else(|| self.active_editor.as_ref().and_then(|e| e.upgrade()));
        let has_editor = active_editor.is_some();
        let is_diff_primary = active_diff_view.is_some();
        let active_diff_side = active_diff_view.as_ref().map(|d| d.read(cx).active_side());

        let (total_size, cursor_addr) = if let Some(editor) = &active_editor {
            let editor = editor.read(cx);
            (Some(editor.total_size()), editor.cursor_address())
        } else {
            (None, 0)
        };

        let (current_byte_info, raw_byte_val, unsaved_summary, cursor_change_hint_display) = if let Some(editor) = &active_editor {
            let editor = editor.read(cx);
            let doc = editor.document.read().ok();

            let target = if editor.has_selection() {
                if let Some(range) = editor.selected_range_or_cursor() {
                    let len = range.len();
                    if len <= 8 { Some((range.start, len)) } else { None }
                } else {
                    Some((editor.cursor.offset, editor.options.group_size.byte_count().min(8)))
                }
            } else {
                Some((editor.cursor.offset, editor.options.group_size.byte_count().min(8)))
            };

            let hint_target = if editor.has_selection() {
                editor
                    .selected_range_or_cursor()
                    .map(|range| (range.start, range.len().min(8)))
                    .unwrap_or_else(|| (editor.cursor.offset, editor.options.group_size.byte_count().min(8)))
            } else if insert_mode_enabled {
                (editor.insert_cursor_offset(), 1)
            } else {
                (editor.cursor.offset, editor.options.group_size.byte_count().min(8))
            };

            if let Some(d) = doc.as_ref() {
                let summary = d.unsaved_changes().summary();
                let hint_display = d
                    .unsaved_changes()
                    .cursor_change_hint(hint_target.0, hint_target.1, d.buffer().data())
                    .map(|hint| format_unsaved_cursor_hint(&hint, hex_case));
                let val_pair = if let Some((offset, len)) = target {
                    let slice = d.buffer().get_range(offset, len);
                    if slice.len() == len && len > 0 {
                        let (uint_val, hex_str) = decode_uint_value_with_case(slice, editor.options.is_big_endian, hex_case);
                        let text_repr = format_text_repr(classify_text_repr(slice, editor.options.encoding));
                        let bin_repr = format_binary_repr(uint_val, len);
                        let display_str =
                            rust_i18n::t!("status_bar.val_display", hex = hex_str, uint = uint_val, text = text_repr, bin = bin_repr).into_owned();
                        let copy_str = format!("{} ({})", hex_str, uint_val);
                        (Some(display_str), Some(copy_str))
                    } else {
                        (None, None)
                    }
                } else {
                    (None, None)
                };
                (val_pair.0, val_pair.1, summary, hint_display)
            } else {
                (None, None, UnsavedChangeSummary::default(), None)
            }
        } else {
            (None, None, UnsavedChangeSummary::default(), None)
        };
        let unsaved_summary_parts = format_unsaved_summary_parts(unsaved_summary);

        let position_info = active_editor.as_ref().map(|editor| {
            let editor = editor.read(cx);
            if editor.has_selection() {
                if let Some(range) = editor.selected_range_or_cursor() {
                    let len = range.len();
                    let end_inclusive = range.end.saturating_sub(1);
                    let start_addr = editor.offset_to_address(range.start);
                    let end_addr = editor.offset_to_address(end_inclusive);
                    let byte_word = if len == 1 {
                        rust_i18n::t!("status_bar.byte_one")
                    } else {
                        rust_i18n::t!("status_bar.byte_other")
                    };
                    let text = format!(
                        "{} - {} ({} | {} {})",
                        hex_case.format_prefixed(start_addr),
                        hex_case.format_prefixed(end_addr),
                        hex_case.format_prefixed(len),
                        len,
                        byte_word
                    );
                    let copy_val = format!("{}..{}", hex_case.format_prefixed(start_addr), hex_case.format_prefixed(end_addr));
                    (text, copy_val)
                } else {
                    let cur_addr = editor.cursor_address();
                    (
                        format!("{} ({})", hex_case.format_prefixed(cur_addr), cur_addr),
                        hex_case.format_prefixed(cur_addr),
                    )
                }
            } else {
                let cur_addr = editor.cursor_address();
                (
                    format!("{} ({})", hex_case.format_prefixed(cur_addr), cur_addr),
                    hex_case.format_prefixed(cur_addr),
                )
            }
        });

        let is_read_only = active_editor.as_ref().map(|e| e.read(cx).is_read_only()).unwrap_or(false);
        let file_mode_label = if is_read_only {
            rust_i18n::t!("common.read_only").into_owned()
        } else {
            rust_i18n::t!("common.writable").into_owned()
        };
        let file_mode_icon = if is_read_only { IconName::PenOff } else { IconName::PenLine };
        let insert_mode = InsertModeState::is_enabled(cx);
        let edit_mode_label = if insert_mode {
            rust_i18n::t!("common.insert").into_owned()
        } else {
            rust_i18n::t!("common.overwrite").into_owned()
        };

        let current_radix = active_editor.as_ref().map(|e| e.read(cx).options.radix);
        let current_group_size = active_editor.as_ref().map(|e| e.read(cx).options.group_size);
        let current_big_endian = active_editor.as_ref().map(|e| e.read(cx).options.is_big_endian);

        let radix_badge_info = current_radix.map(|r| r.short_label());

        let grouping_badge_info = active_editor.as_ref().map(|editor| {
            let editor = editor.read(cx);
            let group_str = editor.options.group_size.short_label();
            let endian_str = if editor.options.group_size.byte_count() > 1 {
                if editor.options.is_big_endian { " BE" } else { " LE" }
            } else {
                ""
            };
            format!("{}{}", group_str, endian_str)
        });

        let current_encoding = resolve_status_bar_encoding(
            active_diff_view.as_ref().map(|d| d.read(cx).encoding()),
            active_editor.as_ref().map(|e| e.read(cx).options.encoding),
        );
        let encoding_info = current_encoding.map(Encoding::label);

        let status_focus_handle = self.focus_handle.clone();

        let left_section = div()
            .flex()
            .items_center()
            .min_w_0()
            .gap_2()
            .text_xs()
            .when_some(active_diff_side, |el, side| {
                let side_label = match side {
                    DiffSide::Left => rust_i18n::t!("status_bar.diff_side_left").into_owned(),
                    DiffSide::Right => rust_i18n::t!("status_bar.diff_side_right").into_owned(),
                };
                el.child(
                    div()
                        .id("status-diff-side")
                        .flex_shrink_0()
                        .px_1p5()
                        .py(px(1.0))
                        .rounded_sm()
                        .bg(theme.primary.opacity(0.14))
                        .text_color(theme.primary)
                        .font_medium()
                        .whitespace_nowrap()
                        .child(side_label),
                )
            })
            .when_some(position_info, |el, (position_text, position_copy_val)| {
                let focus_for_menu = status_focus_handle.clone();
                let copy_str_click = position_copy_val.clone();
                let offset_hex = hex_case.format_prefixed(cursor_addr);
                let offset_dec = format!("{}", cursor_addr);
                let pos_str = position_copy_val;
                el.child(
                    div()
                        .id("status-position")
                        .flex_shrink_0()
                        .font_medium()
                        .text_color(theme.foreground)
                        .cursor_pointer()
                        .hover(|s| s.text_color(theme.primary))
                        .tooltip(|_window, cx| {
                            cx.new(|_| gpui_kit::component::tooltip::Tooltip::new(rust_i18n::t!("status_bar.tooltip_position").into_owned()))
                                .into()
                        })
                        .on_click(move |_, window, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy_str_click.clone()));
                            window.push_notification(
                                Notification::info(rust_i18n::t!("status_bar.copied_address", addr = copy_str_click).into_owned()),
                                cx,
                            );
                        })
                        .context_menu(move |menu, _window, _cx| {
                            let off_h = offset_hex.clone();
                            let off_d = offset_dec.clone();
                            let p_str = pos_str.clone();
                            menu.action_context(focus_for_menu.clone())
                                .menu_with_icon(
                                    rust_i18n::t!("menu.go.go_to_address").into_owned(),
                                    IconName::Search,
                                    Box::new(ToggleGoToAddress),
                                )
                                .separator()
                                .menu_with_icon(
                                    rust_i18n::t!("menu.go.go_to_beginning").into_owned(),
                                    IconName::ChevronUp,
                                    Box::new(GoToBeginning),
                                )
                                .menu_with_icon(rust_i18n::t!("menu.go.go_to_end").into_owned(), IconName::ChevronDown, Box::new(GoToEnd))
                                .separator()
                                .menu_with_icon(
                                    rust_i18n::t!("status_bar.copy_address", addr = p_str).into_owned(),
                                    IconName::Copy,
                                    Box::new(CopyStatusText {
                                        description: rust_i18n::t!("status_bar.desc_address", addr = p_str).into_owned(),
                                        value: p_str,
                                    }),
                                )
                                .menu_with_icon(
                                    rust_i18n::t!("status_bar.copy_hex_address", addr = off_h).into_owned(),
                                    IconName::Hash,
                                    Box::new(CopyStatusText {
                                        description: rust_i18n::t!("status_bar.desc_hex_address", addr = off_h).into_owned(),
                                        value: off_h,
                                    }),
                                )
                                .menu_with_icon(
                                    rust_i18n::t!("status_bar.copy_dec_address", addr = off_d).into_owned(),
                                    IconName::Hash,
                                    Box::new(CopyStatusText {
                                        description: rust_i18n::t!("status_bar.desc_dec_address", addr = off_d).into_owned(),
                                        value: off_d,
                                    }),
                                )
                        })
                        .child(position_text),
                )
            })
            .when(!has_editor, |el| {
                let label = if is_diff_primary {
                    rust_i18n::t!("status_bar.diff_view").into_owned()
                } else {
                    rust_i18n::t!("status_bar.ready").into_owned()
                };
                el.child(div().text_color(theme.muted_foreground).child(label))
            })
            .when_some(current_byte_info, |el, val_str| {
                let raw_copy = raw_byte_val.unwrap_or_default();
                el.child(div().w_px().h_3().bg(theme.border).flex_shrink_0()).child(
                    div()
                        .id("status-val-pill")
                        .min_w_0()
                        .truncate()
                        .whitespace_nowrap()
                        .text_color(theme.muted_foreground)
                        .cursor_pointer()
                        .hover(|s| s.text_color(theme.foreground))
                        .tooltip(|_window, cx| {
                            cx.new(|_| gpui_kit::component::tooltip::Tooltip::new(rust_i18n::t!("status_bar.tooltip_value").into_owned()))
                                .into()
                        })
                        .on_click(move |_, window, cx| {
                            if !raw_copy.is_empty() {
                                cx.write_to_clipboard(ClipboardItem::new_string(raw_copy.clone()));
                                window.push_notification(Notification::info(rust_i18n::t!("status_bar.copied_value", val = raw_copy).into_owned()), cx);
                            }
                        })
                        .child(val_str),
                )
            })
            .when_some(cursor_change_hint_display, |el, (kind, hint_text)| {
                el.child(div().w_px().h_3().bg(theme.border).flex_shrink_0()).child(
                    div()
                        .id("status-unsaved-hint")
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .text_color(unsaved_colors.color_for(kind))
                        .child(hint_text),
                )
            });

        let right_section = div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap_2()
            .text_xs()
            .when(!unsaved_summary_parts.is_empty(), |el| {
                let next_shortcut = crate::ui::menus::shortcut_for_action::<NextUnsavedChange>().unwrap_or("Alt+F5");
                let tooltip_text: SharedString = rust_i18n::t!(
                    "status_bar.tooltip_unsaved",
                    modified = unsaved_summary.modified_bytes,
                    inserted = unsaved_summary.inserted_bytes,
                    deleted = unsaved_summary.deleted_bytes,
                    shortcut = next_shortcut
                )
                .into_owned()
                .into();
                let mut pill = div()
                    .id("status-unsaved-changes-pill")
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .px_2()
                    .py_0p5()
                    .rounded_sm()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.muted))
                    .tooltip(move |_window, cx| cx.new(|_| gpui_kit::component::tooltip::Tooltip::new(tooltip_text.clone())).into())
                    .on_click(|_, window, cx| {
                        window.dispatch_action(Box::new(NextUnsavedChange), cx);
                    })
                    .context_menu(move |menu, _window, cx| {
                        let show_markers = cx
                            .try_global::<crate::settings::ShowUnsavedChangeMarkers>()
                            .map(|s| s.0)
                            .unwrap_or(crate::settings::DEFAULT_SHOW_UNSAVED_CHANGE_MARKERS);
                        menu.menu_with_icon(
                            rust_i18n::t!("menu.go.next_unsaved_change").into_owned(),
                            IconName::ChevronDown,
                            Box::new(NextUnsavedChange),
                        )
                        .menu_with_icon(
                            rust_i18n::t!("menu.go.previous_unsaved_change").into_owned(),
                            IconName::ChevronUp,
                            Box::new(PrevUnsavedChange),
                        )
                        .separator()
                        .menu_with_check(
                            rust_i18n::t!("menu.view.show_unsaved_change_markers").into_owned(),
                            show_markers,
                            Box::new(ToggleUnsavedChangeMarkers),
                        )
                    });
                for (kind, text) in unsaved_summary_parts {
                    pill = pill.child(div().whitespace_nowrap().text_color(unsaved_colors.color_for(kind)).child(text));
                }
                el.child(pill)
            })
            .when_some(total_size, |el, size| {
                el.child(
                    div()
                        .id("status-size-pill")
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .cursor_pointer()
                        .text_color(theme.muted_foreground)
                        .hover(|s| s.bg(theme.muted).text_color(theme.foreground))
                        .tooltip(|_window, cx| {
                            cx.new(|_| gpui_kit::component::tooltip::Tooltip::new(rust_i18n::t!("status_bar.tooltip_size").into_owned()))
                                .into()
                        })
                        .on_click(move |_, window, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(size.to_string()));
                            window.push_notification(Notification::info(rust_i18n::t!("status_bar.copied_size", size = size).into_owned()), cx);
                        })
                        .child(rust_i18n::t!("status_bar.size_label", size = format_size_friendly(size)).into_owned()),
                )
            })
            .when(has_editor, |el| {
                let edit_mode_btn = Button::new("status-edit-mode-btn")
                    .label(edit_mode_label)
                    .ghost()
                    .with_size(Size::XSmall)
                    .when(insert_mode, |btn| btn.text_color(theme.warning))
                    .tooltip(if insert_mode {
                        rust_i18n::t!("status_bar.tooltip_insert_mode").into_owned()
                    } else {
                        rust_i18n::t!("status_bar.tooltip_overwrite_mode").into_owned()
                    })
                    .on_click(cx.listener(|_, _, window, cx| {
                        window.dispatch_action(Box::new(ToggleInsertMode), cx);
                    }));

                el.child(
                    Button::new("status-file-mode-btn")
                        .icon(file_mode_icon)
                        .label(file_mode_label)
                        .ghost()
                        .with_size(Size::XSmall)
                        .tooltip(if is_read_only {
                            rust_i18n::t!("status_bar.tooltip_read_only").into_owned()
                        } else {
                            rust_i18n::t!("status_bar.tooltip_writable").into_owned()
                        })
                        .on_click(cx.listener(|_, _, window, cx| {
                            window.dispatch_action(Box::new(ToggleReadOnly), cx);
                        })),
                )
                .child(div().w_px().h_3().bg(theme.border))
                .child(edit_mode_btn)
            })
            .when_some(radix_badge_info, |el, radix_label| {
                el.child(div().w_px().h_3().bg(theme.border)).child(
                    Button::new("status-radix-btn")
                        .label(radix_label)
                        .ghost()
                        .with_size(Size::XSmall)
                        .tooltip(rust_i18n::t!("status_bar.tooltip_radix").into_owned())
                        .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _window, _cx| {
                            menu.menu_with_check(
                                crate::ui::i18n::labels::display_radix_label(DisplayRadix::Hexadecimal),
                                current_radix == Some(DisplayRadix::Hexadecimal),
                                Box::new(SetRadixHex),
                            )
                            .menu_with_check(
                                crate::ui::i18n::labels::display_radix_label(DisplayRadix::SignedDecimal),
                                current_radix == Some(DisplayRadix::SignedDecimal),
                                Box::new(SetRadixSignedDec),
                            )
                            .menu_with_check(
                                crate::ui::i18n::labels::display_radix_label(DisplayRadix::Decimal),
                                current_radix == Some(DisplayRadix::Decimal),
                                Box::new(SetRadixDec),
                            )
                            .menu_with_check(
                                crate::ui::i18n::labels::display_radix_label(DisplayRadix::Octal),
                                current_radix == Some(DisplayRadix::Octal),
                                Box::new(SetRadixOct),
                            )
                            .menu_with_check(
                                crate::ui::i18n::labels::display_radix_label(DisplayRadix::Binary),
                                current_radix == Some(DisplayRadix::Binary),
                                Box::new(SetRadixBin),
                            )
                        }),
                )
            })
            .when_some(grouping_badge_info, |el, grouping_label| {
                el.child(div().w_px().h_3().bg(theme.border)).child(
                    Button::new("status-grouping-btn")
                        .label(grouping_label)
                        .ghost()
                        .with_size(Size::XSmall)
                        .tooltip(rust_i18n::t!("status_bar.tooltip_grouping").into_owned())
                        .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, window, cx| {
                            menu.menu_with_check(
                                crate::ui::i18n::labels::byte_group_size_label(ByteGroupSize::One),
                                current_group_size == Some(ByteGroupSize::One),
                                Box::new(SetGroupSize1),
                            )
                            .menu_with_check(
                                crate::ui::i18n::labels::byte_group_size_label(ByteGroupSize::Two),
                                current_group_size == Some(ByteGroupSize::Two),
                                Box::new(SetGroupSize2),
                            )
                            .menu_with_check(
                                crate::ui::i18n::labels::byte_group_size_label(ByteGroupSize::Four),
                                current_group_size == Some(ByteGroupSize::Four),
                                Box::new(SetGroupSize4),
                            )
                            .menu_with_check(
                                crate::ui::i18n::labels::byte_group_size_label(ByteGroupSize::Eight),
                                current_group_size == Some(ByteGroupSize::Eight),
                                Box::new(SetGroupSize8),
                            )
                            .separator()
                            .submenu(rust_i18n::t!("menu.view.byte_order").into_owned(), window, cx, move |menu, _window, _cx| {
                                menu.menu_with_check(
                                    crate::ui::i18n::labels::byte_order_label(crate::core::radix::ByteOrder::LittleEndian),
                                    current_big_endian == Some(false),
                                    Box::new(SetByteOrderLittleEndian),
                                )
                                .menu_with_check(
                                    crate::ui::i18n::labels::byte_order_label(crate::core::radix::ByteOrder::BigEndian),
                                    current_big_endian == Some(true),
                                    Box::new(SetByteOrderBigEndian),
                                )
                            })
                        }),
                )
            })
            .when_some(encoding_info, |el, enc| {
                el.when(has_editor, |d| d.child(div().w_px().h_3().bg(theme.border))).child(
                    Button::new("status-encoding-btn")
                        .label(enc)
                        .ghost()
                        .with_size(Size::XSmall)
                        .tooltip(rust_i18n::t!("status_bar.tooltip_encoding").into_owned())
                        .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, window, cx| {
                            let menu = Encoding::primary_encodings().iter().copied().fold(menu, |menu, encoding| {
                                menu.menu_with_check(encoding.label(), Some(encoding) == current_encoding, Box::new(SetEncoding { encoding }))
                            });
                            let menu = menu.separator();
                            Encoding::secondary_categories().iter().fold(menu, |menu, (cat, encs)| {
                                menu.submenu(crate::ui::i18n::labels::encoding_category_label(*cat), window, cx, move |menu, _window, _cx| {
                                    encs.iter().copied().fold(menu, |menu, encoding| {
                                        menu.menu_with_check(encoding.label(), Some(encoding) == current_encoding, Box::new(SetEncoding { encoding }))
                                    })
                                })
                            })
                        }),
                )
            });

        div()
            .id("status-bar-container")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_copy_status_text))
            .w_full()
            .context_menu(move |menu, window, cx| {
                let menu = menu.action_context(status_focus_handle.clone());
                let menu = if has_editor {
                    menu.menu_with_icon(rust_i18n::t!("status_bar.find_ellipsis").into_owned(), IconName::Search, Box::new(ToggleSearch))
                        .menu_with_check(rust_i18n::t!("common.read_only").into_owned(), is_read_only, Box::new(ToggleReadOnly))
                        .separator()
                        .submenu(rust_i18n::t!("menu.view.radix").into_owned(), window, cx, move |menu, _window, _cx| {
                            menu.menu_with_check(
                                crate::ui::i18n::labels::display_radix_label(DisplayRadix::Hexadecimal),
                                current_radix == Some(DisplayRadix::Hexadecimal),
                                Box::new(SetRadixHex),
                            )
                            .menu_with_check(
                                crate::ui::i18n::labels::display_radix_label(DisplayRadix::SignedDecimal),
                                current_radix == Some(DisplayRadix::SignedDecimal),
                                Box::new(SetRadixSignedDec),
                            )
                            .menu_with_check(
                                crate::ui::i18n::labels::display_radix_label(DisplayRadix::Decimal),
                                current_radix == Some(DisplayRadix::Decimal),
                                Box::new(SetRadixDec),
                            )
                            .menu_with_check(
                                crate::ui::i18n::labels::display_radix_label(DisplayRadix::Octal),
                                current_radix == Some(DisplayRadix::Octal),
                                Box::new(SetRadixOct),
                            )
                            .menu_with_check(
                                crate::ui::i18n::labels::display_radix_label(DisplayRadix::Binary),
                                current_radix == Some(DisplayRadix::Binary),
                                Box::new(SetRadixBin),
                            )
                        })
                        .submenu(rust_i18n::t!("menu.view.grouping").into_owned(), window, cx, move |menu, _window, _cx| {
                            menu.menu_with_check(
                                crate::ui::i18n::labels::byte_group_size_label(ByteGroupSize::One),
                                current_group_size == Some(ByteGroupSize::One),
                                Box::new(SetGroupSize1),
                            )
                            .menu_with_check(
                                crate::ui::i18n::labels::byte_group_size_label(ByteGroupSize::Two),
                                current_group_size == Some(ByteGroupSize::Two),
                                Box::new(SetGroupSize2),
                            )
                            .menu_with_check(
                                crate::ui::i18n::labels::byte_group_size_label(ByteGroupSize::Four),
                                current_group_size == Some(ByteGroupSize::Four),
                                Box::new(SetGroupSize4),
                            )
                            .menu_with_check(
                                crate::ui::i18n::labels::byte_group_size_label(ByteGroupSize::Eight),
                                current_group_size == Some(ByteGroupSize::Eight),
                                Box::new(SetGroupSize8),
                            )
                        })
                        .submenu(rust_i18n::t!("menu.view.byte_order").into_owned(), window, cx, move |menu, _window, _cx| {
                            menu.menu_with_check(
                                crate::ui::i18n::labels::byte_order_label(crate::core::radix::ByteOrder::LittleEndian),
                                current_big_endian == Some(false),
                                Box::new(SetByteOrderLittleEndian),
                            )
                            .menu_with_check(
                                crate::ui::i18n::labels::byte_order_label(crate::core::radix::ByteOrder::BigEndian),
                                current_big_endian == Some(true),
                                Box::new(SetByteOrderBigEndian),
                            )
                        })
                        .submenu(rust_i18n::t!("menu.view.encoding").into_owned(), window, cx, move |menu, window, cx| {
                            let menu = Encoding::primary_encodings().iter().copied().fold(menu, |menu, encoding| {
                                menu.menu_with_check(encoding.label(), Some(encoding) == current_encoding, Box::new(SetEncoding { encoding }))
                            });
                            let menu = menu.separator();
                            Encoding::secondary_categories().iter().fold(menu, |menu, (cat, encs)| {
                                menu.submenu(crate::ui::i18n::labels::encoding_category_label(*cat), window, cx, move |menu, _window, _cx| {
                                    encs.iter().copied().fold(menu, |menu, encoding| {
                                        menu.menu_with_check(encoding.label(), Some(encoding) == current_encoding, Box::new(SetEncoding { encoding }))
                                    })
                                })
                            })
                        })
                        .separator()
                } else {
                    menu
                };
                menu.menu_with_icon(
                    rust_i18n::t!("menu.view.toggle_left_panel").into_owned(),
                    IconName::PanelLeft,
                    Box::new(ToggleLeftPanel),
                )
                .menu_with_icon(
                    rust_i18n::t!("status_bar.toggle_bottom_panel").into_owned(),
                    IconName::PanelBottom,
                    Box::new(ToggleBottomPanel),
                )
                .menu_with_icon(
                    rust_i18n::t!("status_bar.toggle_right_panel").into_owned(),
                    IconName::PanelRight,
                    Box::new(ToggleRightPanel),
                )
            })
            .child(
                KitStatusBar::new()
                    .font_family(cx.global::<Appearance>().font_family.clone())
                    .left(left_section)
                    .right(right_section),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ChangeKind, CursorChangeHint, Encoding, HexCase, UnsavedChangeSummary, format_unsaved_cursor_hint, format_unsaved_summary_parts,
        resolve_status_bar_encoding,
    };

    #[test]
    fn test_resolve_status_bar_encoding_prefers_active_diff() {
        assert_eq!(
            resolve_status_bar_encoding(Some(Encoding::ShiftJis), Some(Encoding::Ascii)),
            Some(Encoding::ShiftJis)
        );
        assert_eq!(resolve_status_bar_encoding(Some(Encoding::Utf8), None), Some(Encoding::Utf8));
    }

    #[test]
    fn test_resolve_status_bar_encoding_falls_back_to_editor_or_none() {
        assert_eq!(resolve_status_bar_encoding(None, Some(Encoding::Utf16Le)), Some(Encoding::Utf16Le));
        assert_eq!(resolve_status_bar_encoding(None, None), None);
    }

    #[test]
    fn test_format_unsaved_summary_parts_empty_and_mixed() {
        assert!(format_unsaved_summary_parts(UnsavedChangeSummary::default()).is_empty());

        let parts = format_unsaved_summary_parts(UnsavedChangeSummary {
            hunk_count: 3,
            cluster_count: 2,
            modified_bytes: 12,
            inserted_bytes: 4,
            deleted_bytes: 0,
        });
        assert_eq!(
            parts,
            vec![(ChangeKind::Modified, "~12 B".to_string()), (ChangeKind::Inserted, "+4 B".to_string()),]
        );

        let large_parts = format_unsaved_summary_parts(UnsavedChangeSummary {
            hunk_count: 3,
            cluster_count: 3,
            modified_bytes: 1024,
            inserted_bytes: 2,
            deleted_bytes: 1536,
        });
        assert_eq!(
            large_parts,
            vec![
                (ChangeKind::Modified, "~1.0 KB".to_string()),
                (ChangeKind::Inserted, "+2 B".to_string()),
                (ChangeKind::Deleted, "-1.5 KB".to_string()),
            ]
        );
    }

    #[test]
    fn test_format_unsaved_cursor_hint_variants_and_hex_case() {
        assert_eq!(
            format_unsaved_cursor_hint(&CursorChangeHint::Modified { saved_bytes: vec![0x0a] }, HexCase::Lower),
            (ChangeKind::Modified, "was 0x0a".to_string())
        );
        assert_eq!(
            format_unsaved_cursor_hint(&CursorChangeHint::Modified { saved_bytes: vec![0x0a] }, HexCase::Upper),
            (ChangeKind::Modified, "was 0x0A".to_string())
        );
        assert_eq!(
            format_unsaved_cursor_hint(
                &CursorChangeHint::Modified {
                    saved_bytes: vec![0x0a, 0x1b, 0x2c, 0x3d]
                },
                HexCase::Upper
            ),
            (ChangeKind::Modified, "was 0A 1B 2C 3D".to_string())
        );
        assert_eq!(
            format_unsaved_cursor_hint(
                &CursorChangeHint::Modified {
                    saved_bytes: vec![0x0a, 0x1b, 0x2c, 0x3d, 0x4e, 0x5f]
                },
                HexCase::Lower
            ),
            (ChangeKind::Modified, "was 0a 1b 2c 3d... (6 B)".to_string())
        );
        assert_eq!(
            format_unsaved_cursor_hint(&CursorChangeHint::Inserted, HexCase::Lower),
            (ChangeKind::Inserted, "inserted".to_string())
        );
        assert_eq!(
            format_unsaved_cursor_hint(&CursorChangeHint::Deleted { saved_bytes: vec![0xff] }, HexCase::Lower),
            (ChangeKind::Deleted, "deleted 0xff".to_string())
        );
        assert_eq!(
            format_unsaved_cursor_hint(&CursorChangeHint::Deleted { saved_bytes: vec![0xde, 0xad] }, HexCase::Upper),
            (ChangeKind::Deleted, "deleted DE AD (2 B)".to_string())
        );
        assert_eq!(
            format_unsaved_cursor_hint(
                &CursorChangeHint::Deleted {
                    saved_bytes: vec![1, 2, 3, 4, 5]
                },
                HexCase::Lower
            ),
            (ChangeKind::Deleted, "deleted 5 B".to_string())
        );
    }
}
