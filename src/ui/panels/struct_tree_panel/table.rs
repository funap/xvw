use super::model::{
    AUTOFIT_HORIZONTAL_PADDING, AUTOFIT_MAX_WIDTH, AUTOFIT_MIN_WIDTH, COLUMN_GAP, FlattenedField, StructColumn, StructValueStyle, TREE_INDENT_WIDTH,
    TREE_INDICATOR_WIDTH, categorize_field_value, encode_field_number_path, estimated_text_width, format_child_count, resolve_field_at_path, value_text,
};
use super::{CopyFieldName, CopyFieldOffset, CopyFieldValue, ResetProtobufFieldType, SetProtobufFieldType, StructTreePanel};
use crate::core::address_map::AddressMap;
use crate::core::format::format_with_commas;
use crate::core::radix::{DisplayRadix, HexCase};
use crate::core::structure::protobuf::decoder::ProtobufFieldMeta;
use crate::core::structure::protobuf::wire::{PackedElementType, ProtobufDecodeType, WireType};
use crate::core::structure::{ParseResult, ParsedField};
use crate::settings::appearance::Appearance;
use crate::ui::i18n::labels::display_radix_label;
use crate::ui::icon::IconName;
use crate::ui::views::hex_view::paint::DescriptionPalette;
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu};
use gpui_kit::component::table::{Column, TableDelegate, TableState};
use gpui_kit::component::{Sizable as _, StyledExt as _, button::Button, button::ButtonVariants as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use std::collections::HashMap;

pub struct StructTreeTableDelegate {
    pub(super) panel: WeakEntity<StructTreePanel>,
    pub(super) flattened_fields: Vec<FlattenedField>,
    pub(super) parse_result: Option<std::sync::Arc<ParseResult>>,
    pub(super) address_map: AddressMap,
    pub(super) value_radix: DisplayRadix,
    pub(super) selected_index: Option<usize>,
    pub(super) visible_columns: Vec<StructColumn>,
    pub(super) column_widths: HashMap<StructColumn, Pixels>,
    pub(super) focus_handle: FocusHandle,
}

impl StructTreeTableDelegate {
    #[inline]
    fn display_address(&self, buffer_offset: usize) -> usize {
        self.address_map.offset_to_address(buffer_offset)
    }

    fn field_at_path<'a>(&'a self, path: &[usize]) -> Option<&'a ParsedField> {
        resolve_field_at_path(&self.parse_result, path)
    }

    fn protobuf_field_meta(&self, path: &[usize]) -> Option<&ProtobufFieldMeta> {
        self.parse_result
            .as_ref()
            .and_then(|res| res.protobuf_meta.as_ref())
            .and_then(|meta| meta.fields_by_tree_path.get(path))
            .filter(|meta| !meta.is_packed_element && meta.wire_type != WireType::SGroup)
    }
}

fn build_decode_type_menu(
    menu: PopupMenu,
    meta: &ProtobufFieldMeta,
    context_focus: FocusHandle,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let path_key = encode_field_number_path(&meta.field_number_path);
    let mut menu = menu.action_context(context_focus.clone());

    for opt in ProtobufDecodeType::options_for_wire(meta.wire_type) {
        let is_checked = meta.active_decode_type == *opt;
        menu = menu.menu_with_check(
            opt.label(),
            is_checked,
            Box::new(SetProtobufFieldType {
                field_number_path: path_key.clone(),
                decode_type: opt.action_key().to_string(),
            }),
        );
    }

    if meta.wire_type == WireType::Len {
        let active = meta.active_decode_type;
        let path_for_sub = path_key.clone();
        let context_focus_sub = context_focus;
        menu = menu.separator().submenu(
            t!("panel.struct_tree.menu_packed_repeated").into_owned(),
            window,
            cx,
            move |sub, _window, _cx| {
                let mut sub = sub.action_context(context_focus_sub.clone());
                for elem in PackedElementType::ALL {
                    let is_checked = active == ProtobufDecodeType::Packed(elem);
                    sub = sub.menu_with_check(
                        elem.packed_label(),
                        is_checked,
                        Box::new(SetProtobufFieldType {
                            field_number_path: path_for_sub.clone(),
                            decode_type: elem.action_key().to_string(),
                        }),
                    );
                }
                sub
            },
        );
    }

    if meta.is_overridden {
        let reset_label = if meta.has_schema_type {
            t!("panel.struct_tree.menu_reset_schema").into_owned()
        } else {
            t!("panel.struct_tree.menu_reset_default").into_owned()
        };
        menu = menu
            .separator()
            .menu(reset_label, Box::new(ResetProtobufFieldType { field_number_path: path_key }));
    }

    menu
}

impl TableDelegate for StructTreeTableDelegate {
    fn columns_count(&self, _cx: &App) -> usize {
        self.visible_columns.len()
    }

    fn rows_count(&self, _cx: &App) -> usize {
        self.flattened_fields.len()
    }

    fn column(&self, col_ix: usize, _cx: &App) -> Column {
        let Some(col) = self.visible_columns.get(col_ix) else {
            return Column::default();
        };

        let width = self.column_widths.get(col).copied().unwrap_or_else(|| col.default_width());
        Column::new(col.key(), col.name()).width(width).min_width(col.min_width()).resizable(true)
    }

    fn fit_column(&mut self, col_ix: usize, _window: &mut Window, _cx: &mut Context<TableState<Self>>) -> Option<Pixels> {
        let col = self.visible_columns.get(col_ix)?;
        let col_name = col.name();
        let mut max_width = estimated_text_width(&col_name);
        if *col == StructColumn::Field {
            max_width += TREE_INDICATOR_WIDTH + COLUMN_GAP;
        }

        let hex_case = _cx.try_global::<HexCase>().copied().unwrap_or_default();
        for field in self.flattened_fields.iter().take(128) {
            let Some(parsed_field) = self.field_at_path(&field.path) else {
                continue;
            };

            let text = match col {
                StructColumn::Field => parsed_field.id.clone(),
                StructColumn::Address => hex_case.format_prefixed(self.display_address(parsed_field.offset)),
                StructColumn::Type => {
                    if parsed_field.field_type.is_empty() {
                        if field.has_children { "struct".to_string() } else { "value".to_string() }
                    } else {
                        parsed_field.field_type.clone()
                    }
                }
                StructColumn::Size => format!("{} B", format_with_commas(field.size)),
                StructColumn::Value => value_text(parsed_field, self.value_radix, hex_case),
            };
            let mut text_width = estimated_text_width(&text);
            if *col == StructColumn::Field {
                text_width += field.depth as f32 * TREE_INDENT_WIDTH + TREE_INDICATOR_WIDTH + COLUMN_GAP;
            }
            max_width = max_width.max(text_width);
        }

        let width = (max_width + AUTOFIT_HORIZONTAL_PADDING).clamp(AUTOFIT_MIN_WIDTH, AUTOFIT_MAX_WIDTH);
        self.column_widths.insert(*col, px(width));
        Some(px(width))
    }

    fn render_th(&mut self, col_ix: usize, _window: &mut Window, _cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        let col = self.visible_columns.get(col_ix);
        let name = col.map(|c| c.name()).unwrap_or_default();
        let is_address_visible = self.visible_columns.contains(&StructColumn::Address);
        let is_type_visible = self.visible_columns.contains(&StructColumn::Type);
        let is_size_visible = self.visible_columns.contains(&StructColumn::Size);
        let is_value_visible = self.visible_columns.contains(&StructColumn::Value);
        let value_radix = self.value_radix;
        let context_focus = self.focus_handle.clone();

        let header_content = if col == Some(&StructColumn::Field) {
            h_flex()
                .size_full()
                .items_center()
                .gap_1()
                .child(div().flex_shrink_0().w(px(TREE_INDICATOR_WIDTH)).h(px(TREE_INDICATOR_WIDTH)))
                .child(div().flex_1().min_w_0().truncate().whitespace_nowrap().child(name))
                .into_any_element()
        } else {
            div().size_full().child(name).into_any_element()
        };

        div().size_full().child(header_content).context_menu(move |menu, window, cx| {
            menu.action_context(context_focus.clone())
                .label(t!("panel.struct_tree.menu_visible_columns").into_owned())
                .separator()
                .menu_with_check(
                    t!("panel.common.col_address").into_owned(),
                    is_address_visible,
                    Box::new(crate::actions::ToggleStructureAddressColumn),
                )
                .menu_with_check(
                    t!("panel.common.col_type").into_owned(),
                    is_type_visible,
                    Box::new(crate::actions::ToggleStructureTypeColumn),
                )
                .menu_with_check(
                    t!("panel.common.col_size").into_owned(),
                    is_size_visible,
                    Box::new(crate::actions::ToggleStructureSizeColumn),
                )
                .menu_with_check(
                    t!("panel.common.col_value").into_owned(),
                    is_value_visible,
                    Box::new(crate::actions::ToggleStructureValueColumn),
                )
                .separator()
                .submenu(t!("panel.struct_tree.menu_value_format").into_owned(), window, cx, move |menu, _window, _cx| {
                    menu.menu_with_check(
                        display_radix_label(DisplayRadix::Hexadecimal),
                        value_radix == DisplayRadix::Hexadecimal,
                        Box::new(crate::actions::SetRadixHex),
                    )
                    .menu_with_check(
                        t!("labels.radix.dec").into_owned(),
                        value_radix == DisplayRadix::Decimal,
                        Box::new(crate::actions::SetRadixDec),
                    )
                    .menu_with_check(
                        display_radix_label(DisplayRadix::Octal),
                        value_radix == DisplayRadix::Octal,
                        Box::new(crate::actions::SetRadixOct),
                    )
                    .menu_with_check(
                        display_radix_label(DisplayRadix::Binary),
                        value_radix == DisplayRadix::Binary,
                        Box::new(crate::actions::SetRadixBin),
                    )
                })
        })
    }

    fn context_menu(&mut self, row_ix: usize, menu: PopupMenu, window: &mut Window, cx: &mut Context<TableState<Self>>) -> PopupMenu {
        let Some(field) = self.flattened_fields.get(row_ix) else {
            return menu;
        };
        let Some(parsed_field) = self.field_at_path(&field.path) else {
            return menu;
        };
        let pb_meta = self.protobuf_field_meta(&field.path).cloned();
        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
        let field_id = parsed_field.id.clone();
        let field_addr = self.display_address(parsed_field.offset);
        let field_offset = parsed_field.offset;
        let field_size = parsed_field.size;
        let field_value = value_text(parsed_field, self.value_radix, hex_case);
        let value_radix = self.value_radix;
        let offset_hex = hex_case.format_prefixed_pad(field_addr, 8);
        let context_focus = self.focus_handle.clone();
        let format_focus = context_focus.clone();

        let value_format_submenu = PopupMenu::build(window, cx, move |menu, _window, _cx| {
            menu.action_context(format_focus.clone())
                .menu_with_check(
                    display_radix_label(DisplayRadix::Hexadecimal),
                    value_radix == DisplayRadix::Hexadecimal,
                    Box::new(crate::actions::SetRadixHex),
                )
                .menu_with_check(
                    t!("labels.radix.dec").into_owned(),
                    value_radix == DisplayRadix::Decimal,
                    Box::new(crate::actions::SetRadixDec),
                )
                .menu_with_check(
                    display_radix_label(DisplayRadix::Octal),
                    value_radix == DisplayRadix::Octal,
                    Box::new(crate::actions::SetRadixOct),
                )
                .menu_with_check(
                    display_radix_label(DisplayRadix::Binary),
                    value_radix == DisplayRadix::Binary,
                    Box::new(crate::actions::SetRadixBin),
                )
        });

        let can_expand_all = self.flattened_fields.iter().any(|f| f.has_children && f.is_collapsed);
        let can_collapse_all = self.flattened_fields.iter().any(|f| f.has_children && !f.is_collapsed);
        let copy_value_disabled = field_value.is_empty();

        let mut popup = menu
            .action_context(context_focus.clone())
            .menu_with_icon(
                t!("panel.struct_tree.menu_goto_offset", offset = &offset_hex).into_owned(),
                IconName::ChevronRight,
                Box::new(super::GoToFieldOffset {
                    offset: field_offset,
                    size: field_size,
                }),
            )
            .separator()
            .menu_with_icon_and_disabled(
                t!("panel.struct_tree.menu_copy_value", value = &field_value).into_owned(),
                IconName::Copy,
                Box::new(CopyFieldValue { value: field_value }),
                copy_value_disabled,
            )
            .menu_with_icon(
                t!("panel.struct_tree.menu_copy_field_name", name = &field_id).into_owned(),
                IconName::Copy,
                Box::new(CopyFieldName { name: field_id }),
            )
            .menu_with_icon(
                t!("panel.struct_tree.menu_copy_offset", offset = &offset_hex).into_owned(),
                IconName::Hash,
                Box::new(CopyFieldOffset { offset: offset_hex }),
            )
            .separator()
            .item(gpui_kit::component::menu::PopupMenuItem::submenu(
                t!("panel.struct_tree.menu_value_format").into_owned(),
                value_format_submenu,
            ));

        if let Some(meta) = pb_meta {
            let decode_submenu = PopupMenu::build(window, cx, move |menu, window, cx| {
                build_decode_type_menu(menu, &meta, context_focus.clone(), window, cx)
            });
            popup = popup.item(gpui_kit::component::menu::PopupMenuItem::submenu(
                t!("panel.struct_tree.menu_decode_as").into_owned(),
                decode_submenu,
            ));
        }

        popup
            .separator()
            .menu_with_icon(
                t!("panel.struct_tree.copy_analysis").into_owned(),
                IconName::Copy,
                Box::new(crate::actions::CopyStructureResult),
            )
            .menu_with_icon(
                t!("panel.struct_tree.export_yaml").into_owned(),
                IconName::HardDriveDownload,
                Box::new(crate::actions::ExportStructureYaml),
            )
            .separator()
            .menu_with_icon_and_disabled(
                t!("panel.struct_tree.menu_expand_all").into_owned(),
                IconName::ChevronDown,
                Box::new(crate::actions::ExpandAllStructure),
                !can_expand_all,
            )
            .menu_with_icon_and_disabled(
                t!("panel.struct_tree.menu_collapse_all").into_owned(),
                IconName::ChevronUp,
                Box::new(crate::actions::CollapseAllStructure),
                !can_collapse_all,
            )
    }

    fn render_td(&mut self, row_ix: usize, col_ix: usize, _window: &mut Window, cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        let Some(field) = self.flattened_fields.get(row_ix) else {
            return div().into_any_element();
        };
        let Some(parsed_field) = self.field_at_path(&field.path) else {
            return div().into_any_element();
        };
        let Some(col) = self.visible_columns.get(col_ix) else {
            return div().into_any_element();
        };

        let theme = cx.theme();
        let palette = DescriptionPalette::from_theme(theme);
        let font_family = cx.global::<Appearance>().font_family.clone();
        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
        let is_selected = self.selected_index == Some(row_ix);

        match col {
            StructColumn::Field => {
                let id = SharedString::from(parsed_field.id.clone());
                let chevron_symbol = if field.has_children {
                    if field.is_collapsed { "▶" } else { "▼" }
                } else {
                    " "
                };
                let has_children = field.has_children;
                let depth = field.depth;
                let panel = self.panel.clone();

                h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .w(px(TREE_INDENT_WIDTH * depth as f32 + TREE_INDICATOR_WIDTH))
                            .h(px(TREE_INDICATOR_WIDTH))
                            .items_center()
                            .justify_end()
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .w(px(TREE_INDICATOR_WIDTH))
                                    .h(px(TREE_INDICATOR_WIDTH))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .when(has_children, |this| {
                                        this.cursor_pointer().on_mouse_down(MouseButton::Left, move |_event, _window, cx| {
                                            cx.stop_propagation();
                                            if let Some(panel) = panel.upgrade() {
                                                cx.defer(move |cx| {
                                                    panel.update(cx, |this, cx| {
                                                        this.toggle_collapse_at(row_ix, cx);
                                                    });
                                                });
                                            }
                                        })
                                    })
                                    .child(chevron_symbol),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .whitespace_nowrap()
                            .text_sm()
                            .font_medium()
                            .text_color(palette.field_id)
                            .child(id),
                    )
                    .into_any_element()
            }
            StructColumn::Address => {
                let field_addr = self.display_address(parsed_field.offset);
                div()
                    .text_xs()
                    .font_family(font_family)
                    .text_color(if is_selected { theme.accent_foreground } else { theme.muted_foreground })
                    .truncate()
                    .whitespace_nowrap()
                    .child(hex_case.format_prefixed(field_addr))
                    .into_any_element()
            }
            StructColumn::Type => {
                let type_name = if parsed_field.field_type.is_empty() {
                    if field.has_children { "struct" } else { "value" }
                } else {
                    parsed_field.field_type.as_str()
                };
                if let Some(meta) = self.protobuf_field_meta(&field.path).cloned() {
                    let context_focus = self.focus_handle.clone();
                    let type_color = if meta.is_overridden { theme.primary } else { palette.type_name };
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .items_center()
                        .child(
                            Button::new(("proto-type-btn", row_ix))
                                .ghost()
                                .with_size(gpui_kit::component::Size::XSmall)
                                .h(px(20.0))
                                .px_1()
                                .font_family(font_family)
                                .text_xs()
                                .text_color(type_color)
                                .label(format!("{type_name} ▾"))
                                .tooltip(t!("panel.struct_tree.choose_decode_type_tooltip").into_owned())
                                .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, window, cx| {
                                    build_decode_type_menu(menu, &meta, context_focus.clone(), window, cx)
                                }),
                        )
                        .into_any_element()
                } else {
                    let type_label = SharedString::from(type_name.to_string());
                    div()
                        .text_xs()
                        .font_family(font_family)
                        .text_color(palette.type_name)
                        .truncate()
                        .whitespace_nowrap()
                        .child(type_label)
                        .into_any_element()
                }
            }
            StructColumn::Size => div()
                .text_xs()
                .font_family(font_family)
                .text_color(palette.number_value)
                .truncate()
                .whitespace_nowrap()
                .child(format!("{} B", format_with_commas(field.size)))
                .into_any_element(),
            StructColumn::Value => match categorize_field_value(parsed_field, self.value_radix, hex_case) {
                StructValueStyle::StructSummary(count) => {
                    let text = format_child_count(count);
                    div()
                        .text_xs()
                        .font_family(font_family)
                        .text_color(theme.muted_foreground)
                        .truncate()
                        .whitespace_nowrap()
                        .child(text)
                        .into_any_element()
                }
                StructValueStyle::Enum { value, label } => h_flex()
                    .items_center()
                    .text_xs()
                    .font_family(font_family)
                    .truncate()
                    .whitespace_nowrap()
                    .min_w_0()
                    .child(div().text_color(palette.number_value).child(value))
                    .child(div().text_color(palette.punctuation).child(" ("))
                    .child(div().text_color(palette.enum_label).child(label))
                    .child(div().text_color(palette.punctuation).child(")"))
                    .into_any_element(),
                StructValueStyle::Number(val_str) => div()
                    .text_xs()
                    .font_family(font_family)
                    .text_color(palette.number_value)
                    .truncate()
                    .whitespace_nowrap()
                    .child(val_str)
                    .into_any_element(),
                StructValueStyle::String(val_str) => div()
                    .text_xs()
                    .font_family(font_family)
                    .text_color(palette.string_value)
                    .truncate()
                    .whitespace_nowrap()
                    .child(val_str)
                    .into_any_element(),
                StructValueStyle::Bytes(val_str) => div()
                    .text_xs()
                    .font_family(font_family)
                    .text_color(palette.bytes_value)
                    .truncate()
                    .whitespace_nowrap()
                    .child(val_str)
                    .into_any_element(),
            },
        }
    }
}
