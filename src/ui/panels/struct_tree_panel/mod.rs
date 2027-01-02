mod model;
mod table;

#[cfg(test)]
mod tests;

use crate::core::editor::Editor;
use crate::core::format::format_size_friendly;
use crate::core::radix::{DisplayRadix, HexCase};
use crate::core::structure::protobuf::decoder::ProtobufParseConfig;
use crate::core::structure::protobuf::schema::ProtoSchema;
use crate::core::structure::protobuf::wire::ProtobufDecodeType;
use crate::core::structure::{
    ParseResult, ParsedField, StructureYamlIncludeOffsets, StructureYamlShaThreshold, YamlExportOptions, format_parse_result_as_text,
    format_parse_result_as_yaml_with_options,
};
use crate::settings::language::Language;
use crate::ui::icon::IconName;
use gpui_kit::component::input::{self, Input, InputState};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::table::{DataTable, TableEvent, TableState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, WindowExt as _, button::Button, button::ButtonVariants as _, h_flex,
    toolbar::Toolbar, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use schemars::JsonSchema;
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

actions!(
    struct_tree_panel,
    [MoveUp, MoveDown, MoveTop, MoveBottom, PageUp, PageDown, ToggleExpand, Expand, Collapse, Dismiss]
);

#[derive(Clone, PartialEq, Deserialize, JsonSchema, Action)]
#[action(namespace = struct_tree_panel)]
pub struct CopyFieldValue {
    pub value: String,
}

#[derive(Clone, PartialEq, Deserialize, JsonSchema, Action)]
#[action(namespace = struct_tree_panel)]
pub struct CopyFieldName {
    pub name: String,
}

#[derive(Clone, PartialEq, Deserialize, JsonSchema, Action)]
#[action(namespace = struct_tree_panel)]
pub struct CopyFieldOffset {
    pub offset: String,
}

#[derive(Clone, PartialEq, Deserialize, JsonSchema, Action)]
#[action(namespace = struct_tree_panel)]
pub struct SetProtobufFieldType {
    pub field_number_path: String,
    pub decode_type: String,
}

#[derive(Clone, PartialEq, Deserialize, JsonSchema, Action)]
#[action(namespace = struct_tree_panel)]
pub struct ResetProtobufFieldType {
    pub field_number_path: String,
}

#[derive(Clone, PartialEq, Deserialize, JsonSchema, Action)]
#[action(namespace = struct_tree_panel)]
pub struct SelectProtobufRootMessage {
    pub message_name: String,
}

#[derive(Clone, PartialEq, Action)]
#[action(namespace = struct_tree_panel, no_json)]
pub struct GoToFieldOffset {
    pub offset: usize,
    pub size: usize,
}

const CONTEXT: &str = "StructTreePanel";

use model::{
    DEFAULT_PROTO_OFFSET_INPUT, ParseNoticeKey, ParseSyncKey, ProtoDraftFields, StructureExportStatus, build_parse_notice_key, decode_field_number_path,
    default_yaml_export_file_name, handle_editor_without_proto_config, parse_protobuf_range_inputs, path_from_string_file_name, resolve_field_at_path,
};
pub use model::{FlattenedField, StructColumn, StructTreePanelEvent, StructureMode};
pub use table::StructTreeTableDelegate;

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", Dismiss, Some("StructTreePanel")),
        KeyBinding::new("escape", Dismiss, Some("StructTreePanel > DataTable")),
        KeyBinding::new("up", MoveUp, Some("StructTreePanel && !Input")),
        KeyBinding::new("down", MoveDown, Some("StructTreePanel && !Input")),
        KeyBinding::new("k", MoveUp, Some("StructTreePanel && !Input")),
        KeyBinding::new("j", MoveDown, Some("StructTreePanel && !Input")),
        KeyBinding::new("home", MoveTop, Some("StructTreePanel && !Input")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-home", MoveTop, Some("StructTreePanel && !Input")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-home", MoveTop, Some("StructTreePanel && !Input")),
        KeyBinding::new("end", MoveBottom, Some("StructTreePanel && !Input")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-end", MoveBottom, Some("StructTreePanel && !Input")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-end", MoveBottom, Some("StructTreePanel && !Input")),
        KeyBinding::new("pageup", PageUp, Some("StructTreePanel && !Input")),
        KeyBinding::new("pagedown", PageDown, Some("StructTreePanel && !Input")),
        KeyBinding::new("space", ToggleExpand, Some("StructTreePanel && !Input")),
        KeyBinding::new("enter", ToggleExpand, Some("StructTreePanel && !Input")),
        KeyBinding::new("right", Expand, Some("StructTreePanel && !Input")),
        KeyBinding::new("left", Collapse, Some("StructTreePanel && !Input")),
        KeyBinding::new("l", Expand, Some("StructTreePanel && !Input")),
        KeyBinding::new("h", Collapse, Some("StructTreePanel && !Input")),
        // When DataTable has focus within StructTreePanel, override navigation for tree actions
        KeyBinding::new("space", ToggleExpand, Some("StructTreePanel > DataTable")),
        KeyBinding::new("enter", ToggleExpand, Some("StructTreePanel > DataTable")),
        KeyBinding::new("right", Expand, Some("StructTreePanel > DataTable")),
        KeyBinding::new("left", Collapse, Some("StructTreePanel > DataTable")),
        KeyBinding::new("l", Expand, Some("StructTreePanel > DataTable")),
        KeyBinding::new("h", Collapse, Some("StructTreePanel > DataTable")),
    ]);
}

pub struct StructTreePanel {
    pub parse_result: Option<std::sync::Arc<ParseResult>>,
    pub flattened_fields: Vec<FlattenedField>,
    pub expanded_paths: HashSet<Vec<usize>>,
    pub editor: Option<Entity<Editor>>,
    pub table_state: Entity<TableState<StructTreeTableDelegate>>,
    pub focus_handle: FocusHandle,
    pub selected_index: Option<usize>,
    pub recent_definition_paths: Vec<PathBuf>,
    visible_columns: Vec<StructColumn>,
    column_widths: HashMap<StructColumn, Pixels>,
    value_radix: DisplayRadix,
    mode: StructureMode,
    proto_offset_input: Entity<InputState>,
    proto_length_input: Entity<InputState>,
    pending_proto_offset_text: Option<String>,
    pending_proto_length_text: Option<String>,
    proto_input_error: Option<String>,
    proto_schema: Option<Arc<ProtoSchema>>,
    proto_schema_path: Option<PathBuf>,
    proto_root_message: Option<String>,
    proto_type_overrides: BTreeMap<Vec<u32>, ProtobufDecodeType>,
    pending_auto_expand_field_path: Option<Vec<u32>>,
    had_editor_proto_config: bool,
    last_parse_id: Option<ParseSyncKey>,
    last_selection_cursor: Option<usize>,
    last_selection_scan_len: usize,
    export_status: StructureExportStatus,
    export_request_id: u64,
    dismissed_parse_notice_key: Option<ParseNoticeKey>,
    is_panel_active: bool,
    orientation: crate::core::panel_layout::PanelOrientation,
    needs_editor_sync: bool,
    _table_subscription: Option<Subscription>,
    _editor_subscription: Option<Subscription>,
    _hex_case_subscription: Subscription,
    _language_subscription: Subscription,
    _input_subscriptions: Vec<Subscription>,
}

impl EventEmitter<StructTreePanelEvent> for StructTreePanel {}

impl StructTreePanel {
    pub fn new(
        parse_result: Option<std::sync::Arc<crate::core::structure::types::ParseResult>>,
        editor: Option<Entity<Editor>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mode = if parse_result.as_ref().is_some_and(|r| r.protobuf_meta.is_some()) {
            StructureMode::Protobuf
        } else {
            StructureMode::Kaitai
        };
        let expanded_paths = HashSet::new();
        let mut flattened = Vec::new();
        if let Some(ref res) = parse_result {
            Self::flatten_fields(res.fields.iter(), 0, &[], &expanded_paths, &mut flattened, 0);
        }
        let focus_handle = cx.focus_handle();
        let visible_columns = vec![
            StructColumn::Field,
            StructColumn::Address,
            StructColumn::Type,
            StructColumn::Size,
            StructColumn::Value,
        ];
        let address_map = editor
            .as_ref()
            .and_then(|ed| ed.read(cx).document.read().ok().map(|doc| doc.address_map.clone()))
            .unwrap_or_default();
        let delegate = StructTreeTableDelegate {
            panel: cx.entity().downgrade(),
            flattened_fields: flattened.clone(),
            parse_result: parse_result.clone(),
            address_map,
            value_radix: DisplayRadix::Decimal,
            selected_index: None,
            visible_columns: visible_columns.clone(),
            column_widths: HashMap::new(),
            focus_handle: focus_handle.clone(),
        };
        let table_state = cx.new(|cx| {
            TableState::new(delegate, window, cx)
                .row_selectable(true)
                .col_selectable(false)
                .col_resizable(true)
                .col_movable(false)
                .loop_selection(false)
        });

        let table_subscription = cx.subscribe_in(&table_state, window, |this, _, event: &TableEvent, _window, cx| match event {
            TableEvent::SelectRow(row_ix) => {
                let row_ix = *row_ix;
                if this.selected_index != Some(row_ix) {
                    this.select_item(row_ix, cx);
                }
            }
            TableEvent::DoubleClickedRow(row_ix) => {
                let row_ix = *row_ix;
                this.select_item(row_ix, cx);
                if let Some(field) = this.flattened_fields.get(row_ix)
                    && field.has_children
                {
                    this.toggle_collapse_at(row_ix, cx);
                }
            }
            TableEvent::ColumnWidthsChanged(widths) => {
                for (ix, &width) in widths.iter().enumerate() {
                    if let Some(&col) = this.visible_columns.get(ix) {
                        this.column_widths.insert(col, width);
                    }
                }
            }
            _ => {}
        });

        let proto_offset_input = cx.new(|cx| InputState::new(window, cx).placeholder("0x0"));
        if !DEFAULT_PROTO_OFFSET_INPUT.is_empty() {
            proto_offset_input.update(cx, |input, cx| {
                input.set_value(DEFAULT_PROTO_OFFSET_INPUT.to_string(), window, cx);
            });
        }
        let proto_length_input = cx.new(|cx| InputState::new(window, cx).placeholder("EOF"));

        let offset_sub = cx.subscribe_in(&proto_offset_input, window, |this, _, event: &input::InputEvent, _window, cx| match event {
            input::InputEvent::PressEnter { .. } => {
                this.trigger_protobuf_parse(cx);
            }
            input::InputEvent::Change if this.proto_input_error.is_some() => {
                this.proto_input_error = None;
                cx.notify();
            }
            _ => {}
        });

        let length_sub = cx.subscribe_in(&proto_length_input, window, |this, _, event: &input::InputEvent, _window, cx| match event {
            input::InputEvent::PressEnter { .. } => {
                this.trigger_protobuf_parse(cx);
            }
            input::InputEvent::Change if this.proto_input_error.is_some() => {
                this.proto_input_error = None;
                cx.notify();
            }
            _ => {}
        });

        let hex_case_subscription = cx.observe_global::<crate::core::radix::HexCase>(|this, cx| {
            this.sync_table_state(cx);
            cx.notify();
        });

        let language_subscription = cx.observe_global::<Language>(|this, cx| {
            this.sync_table_state(cx);
            cx.notify();
        });

        let mut this = Self {
            parse_result,
            flattened_fields: flattened,
            expanded_paths,
            editor: editor.clone(),
            table_state,
            focus_handle,
            selected_index: None,
            recent_definition_paths: Vec::new(),
            visible_columns,
            column_widths: HashMap::new(),
            value_radix: DisplayRadix::Decimal,
            mode,
            proto_offset_input,
            proto_length_input,
            pending_proto_offset_text: None,
            pending_proto_length_text: None,
            proto_input_error: None,
            proto_schema: None,
            proto_schema_path: None,
            proto_root_message: None,
            proto_type_overrides: BTreeMap::new(),
            pending_auto_expand_field_path: None,
            had_editor_proto_config: false,
            last_parse_id: None,
            last_selection_cursor: None,
            last_selection_scan_len: 0,
            export_status: StructureExportStatus::default(),
            export_request_id: 0,
            dismissed_parse_notice_key: None,
            is_panel_active: true,
            orientation: crate::core::panel_layout::PanelOrientation::Vertical,
            needs_editor_sync: false,
            _table_subscription: Some(table_subscription),
            _editor_subscription: None,
            _hex_case_subscription: hex_case_subscription,
            _language_subscription: language_subscription,
            _input_subscriptions: vec![offset_sub, length_sub],
        };

        if let Some(ed) = editor {
            this.sync_editor_structure_mode(&ed, cx);
            this._editor_subscription = Some(Self::subscribe_editor(&ed, cx));
            this.sync_fields(&ed, cx);
        }

        this
    }

    fn subscribe_editor(ed: &Entity<Editor>, cx: &mut Context<Self>) -> Subscription {
        cx.observe(ed, |this, editor, cx| {
            if !this.is_panel_active {
                this.needs_editor_sync = true;
                return;
            }
            this.sync_fields(&editor, cx);
        })
    }

    pub fn set_orientation(&mut self, orientation: crate::core::panel_layout::PanelOrientation, cx: &mut Context<Self>) {
        if self.orientation != orientation {
            self.orientation = orientation;
            cx.notify();
        }
    }

    /// Controls whether this panel tracks editor updates eagerly or defers sync until activated.
    pub fn set_panel_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.is_panel_active == active {
            return;
        }
        self.is_panel_active = active;
        if active && self.needs_editor_sync {
            self.needs_editor_sync = false;
            if let Some(editor) = self.editor.clone() {
                self.sync_fields(&editor, cx);
            }
            cx.notify();
        }
    }

    fn clear_proto_panel_state(&mut self) {
        let mut fields = ProtoDraftFields {
            schema: self.proto_schema.take(),
            schema_path: self.proto_schema_path.take(),
            root_message: self.proto_root_message.take(),
            type_overrides: std::mem::take(&mut self.proto_type_overrides),
            input_error: self.proto_input_error.take(),
            pending_auto_expand_field_path: self.pending_auto_expand_field_path.take(),
            pending_offset_text: self.pending_proto_offset_text.take(),
            pending_length_text: self.pending_proto_length_text.take(),
        };
        handle_editor_without_proto_config(&mut self.had_editor_proto_config, &mut fields);
        self.proto_schema = fields.schema;
        self.proto_schema_path = fields.schema_path;
        self.proto_root_message = fields.root_message;
        self.proto_type_overrides = fields.type_overrides;
        self.proto_input_error = fields.input_error;
        self.pending_auto_expand_field_path = fields.pending_auto_expand_field_path;
        self.pending_proto_offset_text = fields.pending_offset_text;
        self.pending_proto_length_text = fields.pending_length_text;
    }

    pub fn set_editor(&mut self, editor: Option<Entity<Editor>>, cx: &mut Context<Self>) {
        let same_editor = match (&self.editor, &editor) {
            (Some(current), Some(next)) => current.entity_id() == next.entity_id(),
            (None, None) => true,
            _ => false,
        };
        if same_editor {
            return;
        }

        self._editor_subscription = None;
        self.editor = editor.clone();

        if let Some(ed) = &editor {
            self.sync_editor_structure_mode(ed, cx);
            self._editor_subscription = Some(Self::subscribe_editor(ed, cx));
            if self.is_panel_active {
                self.needs_editor_sync = false;
                self.sync_fields(ed, cx);
            } else {
                self.needs_editor_sync = true;
            }
        } else {
            self.clear_proto_panel_state();
            self.needs_editor_sync = false;
            self.last_parse_id = None;
            self.dismissed_parse_notice_key = None;
            self.set_parse_result(None, cx);
        }
        if self.is_panel_active {
            cx.notify();
        }
    }

    fn sync_editor_structure_mode(&mut self, editor: &Entity<Editor>, cx: &App) {
        let ed = editor.read(cx);
        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
        if let Some(cfg) = ed.protobuf_config() {
            self.mode = StructureMode::Protobuf;
            self.had_editor_proto_config = true;
            self.proto_schema = cfg.schema.clone();
            self.proto_schema_path = cfg.schema.as_ref().map(|s| PathBuf::from(&s.source_name));
            self.proto_root_message = cfg.root_message.clone();
            self.proto_type_overrides = cfg.type_overrides.clone();
            self.proto_input_error = None;
            let addr = ed.offset_to_address(cfg.start_offset);
            self.pending_proto_offset_text = Some(hex_case.format_prefixed(addr));
            self.pending_proto_length_text = Some(cfg.length.map(|l| l.to_string()).unwrap_or_default());
        } else {
            let has_ksy_def = ed.ksy_definition().is_some();
            self.clear_proto_panel_state();
            if has_ksy_def {
                self.mode = StructureMode::Kaitai;
            }
        }
    }

    /// Updates the recent structure definition paths displayed in the empty state.
    pub fn set_definition_history(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if self.recent_definition_paths == paths {
            return;
        }

        self.recent_definition_paths = paths.to_vec();
        cx.notify();
    }

    fn is_result_for_mode(result: &ParseResult, mode: StructureMode) -> bool {
        match mode {
            StructureMode::Kaitai => result.protobuf_meta.is_none(),
            StructureMode::Protobuf => result.protobuf_meta.is_some(),
        }
    }

    fn visible_parse_result(&self) -> Option<&Arc<ParseResult>> {
        self.parse_result.as_ref().filter(|res| Self::is_result_for_mode(res, self.mode))
    }

    fn sync_fields(&mut self, editor: &Entity<Editor>, cx: &mut Context<Self>) {
        let (current_parse_key, cursor_offset, has_proto_cfg, has_ksy_def) = {
            let editor_lock = editor.read(cx);
            let doc_version = editor_lock.document.read().ok().map(|d| d.history().version()).unwrap_or(0);
            let is_parsing = editor_lock.structure.is_parsing();
            let is_finalizing = editor_lock.structure.is_finalizing();
            let progress_offset = editor_lock.structure.progress_offset;
            let generation = editor_lock.structure.generation;
            let selection_len = editor_lock.selection_range().filter(|r| r.start < r.end).map(|r| r.len());
            let parse_result_key = editor_lock.parse_result().map(|r| {
                (
                    r.definition_id.clone(),
                    r.total_parsed_bytes,
                    r.fields.len(),
                    doc_version,
                    generation,
                    is_parsing,
                    Arc::as_ptr(&r) as usize,
                )
            });
            let key = ParseSyncKey::from_state(parse_result_key, generation, is_parsing, is_finalizing, progress_offset, selection_len);
            (
                key,
                editor_lock.cursor.offset,
                editor_lock.protobuf_config().is_some(),
                editor_lock.ksy_definition().is_some(),
            )
        };

        if has_proto_cfg {
            self.had_editor_proto_config = true;
        } else if self.had_editor_proto_config {
            self.clear_proto_panel_state();
            if has_ksy_def {
                self.mode = StructureMode::Kaitai;
            }
        }

        if self.last_parse_id.as_ref() != Some(&current_parse_key) {
            let parse_res_changed = self.last_parse_id.as_ref().map(|k| &k.parse_result_key) != Some(&current_parse_key.parse_result_key);
            if parse_res_changed {
                let parse_res = editor.read(cx).parse_result();
                let is_protobuf = parse_res.as_ref().is_some_and(|r| r.protobuf_meta.is_some());
                let can_append = !is_protobuf
                    && match (
                        self.last_parse_id.as_ref().and_then(|k| k.parse_result_key.as_ref()),
                        current_parse_key.parse_result_key.as_ref(),
                        &self.parse_result,
                    ) {
                        (Some(previous), Some(current), Some(existing)) => {
                            previous.3 == current.3 && previous.4 == current.4 && current.2 >= previous.2 && existing.fields.len() == previous.2
                        }
                        _ => false,
                    };
                if can_append {
                    let previous_field_count = self
                        .last_parse_id
                        .as_ref()
                        .and_then(|k| k.parse_result_key.as_ref())
                        .map(|parse_id| parse_id.2)
                        .unwrap_or(0);
                    let old = std::mem::replace(&mut self.parse_result, parse_res);
                    if let Some(old) = old {
                        Self::release_parse_result_in_background(old, cx);
                    }
                    if let Some(ref res) = self.parse_result
                        && current_parse_key.parse_result_key.as_ref().map(|parse_id| parse_id.2).unwrap_or(0) > previous_field_count
                        && Self::is_result_for_mode(res, self.mode)
                    {
                        Self::flatten_fields(
                            res.fields.iter_from(previous_field_count),
                            0,
                            &[],
                            &self.expanded_paths,
                            &mut self.flattened_fields,
                            previous_field_count,
                        );
                    }
                    self.sync_table_state(cx);
                } else {
                    self.set_parse_result(parse_res, cx);
                }
            }
            self.last_parse_id = Some(current_parse_key);
            cx.notify();
        }

        self.sync_selected_index_from_cursor(cursor_offset, cx);
    }

    fn sync_selected_index_from_cursor(&mut self, cursor_offset: usize, cx: &mut Context<Self>) {
        if self.flattened_fields.is_empty() {
            self.last_selection_cursor = Some(cursor_offset);
            self.last_selection_scan_len = 0;
            return;
        }

        // If current selected item already covers cursor_offset (or was just selected internally), keep it
        if let Some(curr_idx) = self.selected_index
            && let Some(field) = self.flattened_fields.get(curr_idx)
        {
            let end = field.offset + field.size;
            let matches = if field.size > 0 {
                cursor_offset >= field.offset && cursor_offset < end
            } else {
                cursor_offset == field.offset
            };
            if matches || self.last_selection_cursor == Some(cursor_offset) {
                self.last_selection_cursor = Some(cursor_offset);
                self.last_selection_scan_len = self.flattened_fields.len();
                return;
            }
        }

        let cursor_changed = self.last_selection_cursor != Some(cursor_offset);
        let scan_start = if !cursor_changed && self.selected_index.is_none() && self.last_selection_scan_len <= self.flattened_fields.len() {
            self.last_selection_scan_len
        } else {
            0
        };
        if scan_start == self.flattened_fields.len() {
            return;
        }

        let mut best_match: Option<(usize, bool, usize, usize)> = None; // (index, is_leaf, depth, size)
        for (i, field) in self.flattened_fields.iter().enumerate().skip(scan_start) {
            let end = field.offset + field.size;
            let matches = if field.size > 0 {
                cursor_offset >= field.offset && cursor_offset < end
            } else {
                cursor_offset == field.offset
            };

            if matches {
                let is_leaf = !field.has_children;
                match best_match {
                    None => {
                        best_match = Some((i, is_leaf, field.depth, field.size));
                    }
                    Some((_, best_is_leaf, best_depth, best_size)) => {
                        // Prefer leaf nodes over container nodes, then deeper nodes, then smaller size
                        if (is_leaf && !best_is_leaf)
                            || (is_leaf == best_is_leaf && field.depth > best_depth)
                            || (is_leaf == best_is_leaf && field.depth == best_depth && field.size < best_size)
                        {
                            best_match = Some((i, is_leaf, field.depth, field.size));
                        }
                    }
                }
            }
        }

        self.last_selection_cursor = Some(cursor_offset);
        self.last_selection_scan_len = self.flattened_fields.len();
        if let Some((idx, _, _, _)) = best_match
            && self.selected_index != Some(idx)
        {
            self.selected_index = Some(idx);
            let table_state = self.table_state.clone();
            cx.defer(move |cx| {
                table_state.update(cx, |table, cx| {
                    table.delegate_mut().selected_index = Some(idx);
                    if table.selected_row() != Some(idx) {
                        table.set_selected_row(idx, cx);
                        table.scroll_to_row(idx, cx);
                    }
                });
            });
            cx.notify();
        } else if best_match.is_none() && self.selected_index.is_some() {
            self.selected_index = None;
            let table_state = self.table_state.clone();
            cx.defer(move |cx| {
                table_state.update(cx, |table, cx| {
                    table.delegate_mut().selected_index = None;
                    table.clear_selection(cx);
                });
            });
        }
    }

    pub fn set_parse_result(&mut self, parse_result: Option<std::sync::Arc<crate::core::structure::types::ParseResult>>, cx: &mut Context<Self>) {
        let preserve_expanded = match (&self.parse_result, &parse_result) {
            (Some(old), Some(next)) => match (&old.protobuf_meta, &next.protobuf_meta) {
                (Some(old_meta), Some(next_meta)) => old_meta.start_offset == next_meta.start_offset && old_meta.range_end_offset == next_meta.range_end_offset,
                _ => false,
            },
            _ => false,
        };

        let old_expanded_paths = if preserve_expanded {
            HashSet::new()
        } else {
            std::mem::take(&mut self.expanded_paths)
        };
        let old_flattened_fields = std::mem::take(&mut self.flattened_fields);
        let old_parse_result = std::mem::replace(&mut self.parse_result, parse_result);
        self.export_status = StructureExportStatus::default();
        self.export_request_id = self.export_request_id.wrapping_add(1);

        if let Some(expand_field_path) = self.pending_auto_expand_field_path.take()
            && let Some(meta) = self.parse_result.as_ref().and_then(|res| res.protobuf_meta.as_ref())
        {
            for (tree_path, field_meta) in &meta.fields_by_tree_path {
                if !field_meta.is_packed_element && field_meta.field_number_path == expand_field_path {
                    self.expanded_paths.insert(tree_path.clone());
                }
            }
        }

        if old_parse_result.is_some() || !old_flattened_fields.is_empty() || !old_expanded_paths.is_empty() {
            cx.background_executor()
                .spawn(async move {
                    drop((old_parse_result, old_flattened_fields, old_expanded_paths));
                })
                .detach();
        }
        self.rebuild_flattened();
        self.selected_index = None;
        self.last_selection_cursor = None;
        self.last_selection_scan_len = 0;
        self.sync_table_state(cx);
        cx.notify();
    }

    fn release_parse_result_in_background(result: std::sync::Arc<crate::core::structure::types::ParseResult>, cx: &mut Context<Self>) {
        cx.background_executor()
            .spawn(async move {
                drop(result);
            })
            .detach();
    }

    fn can_export_result(&self) -> bool {
        self.visible_parse_result().is_some_and(|result| !result.fields.is_empty())
    }

    fn export_is_busy(&self) -> bool {
        matches!(self.export_status, StructureExportStatus::Copying | StructureExportStatus::Exporting)
    }

    fn copy_structure_result(&mut self, _: &crate::actions::CopyStructureResult, window: &mut Window, cx: &mut Context<Self>) {
        if self.export_is_busy() || !self.can_export_result() {
            return;
        }

        let Some(parse_result) = self.visible_parse_result().cloned() else {
            return;
        };
        let request_id = self.export_request_id.wrapping_add(1);
        self.export_request_id = request_id;
        self.export_status = StructureExportStatus::Copying;
        cx.notify();

        let field_count = parse_result.fields.len();
        let task = cx.background_executor().spawn(async move { format_parse_result_as_text(&parse_result) });
        let view = cx.entity().clone();
        cx.spawn_in(window, async move |_, window| {
            let text = task.await;
            let _ = window.update(|window, cx| {
                let applied = view.update(cx, |this, cx| {
                    if this.export_request_id != request_id {
                        return false;
                    }
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    this.export_status = StructureExportStatus::Success(t!("panel.struct_tree.copied_root_fields", count = field_count).into_owned());
                    cx.notify();
                    true
                });
                if applied {
                    window.push_notification(
                        gpui_kit::component::notification::Notification::success(t!("panel.struct_tree.copied_analysis").into_owned()),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    fn copy_field_value(&mut self, action: &CopyFieldValue, window: &mut Window, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(action.value.clone()));
        window.push_notification(crate::ui::notification::info(t!("panel.struct_tree.copied_field_value").into_owned()), cx);
    }

    fn copy_field_name(&mut self, action: &CopyFieldName, window: &mut Window, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(action.name.clone()));
        window.push_notification(crate::ui::notification::info(t!("panel.struct_tree.copied_field_name").into_owned()), cx);
    }

    fn copy_field_offset(&mut self, action: &CopyFieldOffset, window: &mut Window, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(action.offset.clone()));
        window.push_notification(crate::ui::notification::info(t!("panel.struct_tree.copied_field_offset").into_owned()), cx);
    }

    fn export_structure_yaml(&mut self, _: &crate::actions::ExportStructureYaml, window: &mut Window, cx: &mut Context<Self>) {
        if self.export_is_busy() || !self.can_export_result() {
            return;
        }

        let Some(parse_result) = self.visible_parse_result().cloned() else {
            return;
        };
        let (parent_dir, target_file_name) = self
            .editor
            .as_ref()
            .and_then(|ed| {
                let doc = ed.read(cx).document.read().ok()?;
                let path = doc.path();
                let dir = path.parent().filter(|p| p.exists()).map(|p| p.to_path_buf());
                let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                Some((dir, file_name))
            })
            .unwrap_or((None, None));

        let parent_dir = parent_dir.unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")));
        let default_file_name = default_yaml_export_file_name(target_file_name.as_deref(), &parse_result.definition_id);

        let prompt = cx.prompt_for_new_path(&parent_dir, Some(&default_file_name));

        let threshold = cx.global::<StructureYamlShaThreshold>().0;
        let include_offsets = cx.global::<StructureYamlIncludeOffsets>().0;
        let request_id = self.export_request_id.wrapping_add(1);
        self.export_request_id = request_id;
        self.export_status = StructureExportStatus::Exporting;
        cx.notify();

        let executor = cx.background_executor().clone();
        let view = cx.entity().clone();
        cx.spawn_in(window, async move |_, window| {
            let selected_path = prompt.await.ok().and_then(|result| result.ok()).flatten();
            let Some(mut path) = selected_path else {
                let _ = window.update(|_, cx| {
                    view.update(cx, |this, cx| {
                        if this.export_request_id == request_id {
                            this.export_status = StructureExportStatus::Idle;
                            cx.notify();
                        }
                    });
                });
                return;
            };

            let export_task = executor.spawn(async move {
                if path.extension().is_none() {
                    path.set_extension("yaml");
                }

                let options = YamlExportOptions {
                    binary_sha256_threshold: threshold,
                    include_offsets,
                };
                let yaml = format_parse_result_as_yaml_with_options(&parse_result, options).map_err(|error| error.to_string())?;
                std::fs::write(&path, yaml).map_err(|error| format!("{}: {error}", path.display()))?;
                Ok::<PathBuf, String>(path)
            });
            let result = export_task.await;

            let _ = window.update(|window, cx| {
                let applied = view.update(cx, |this, cx| {
                    if this.export_request_id != request_id {
                        return false;
                    }
                    match &result {
                        Ok(path) => {
                            this.export_status =
                                StructureExportStatus::Success(t!("panel.struct_tree.exported_yaml_status", path = path.display()).into_owned());
                        }
                        Err(error) => {
                            this.export_status = StructureExportStatus::Error(t!("panel.struct_tree.exported_yaml_error", detail = error).into_owned());
                        }
                    }
                    cx.notify();
                    true
                });

                if applied {
                    match &result {
                        Ok(path) => window.push_notification(
                            crate::ui::notification::success(t!("panel.struct_tree.exported_yaml_notify", path = path.display()).into_owned()),
                            cx,
                        ),
                        Err(error) => window.push_notification(crate::ui::notification::error(error.clone()), cx),
                    }
                }
            });
        })
        .detach();
    }

    fn on_action_copy_structure_result(&mut self, action: &crate::actions::CopyStructureResult, window: &mut Window, cx: &mut Context<Self>) {
        self.copy_structure_result(action, window, cx);
    }

    fn on_action_export_structure_yaml(&mut self, action: &crate::actions::ExportStructureYaml, window: &mut Window, cx: &mut Context<Self>) {
        self.export_structure_yaml(action, window, cx);
    }

    fn rebuild_flattened(&mut self) {
        let mut flattened = Vec::new();
        if let Some(ref res) = self.parse_result
            && Self::is_result_for_mode(res, self.mode)
        {
            Self::flatten_fields(res.fields.iter(), 0, &[], &self.expanded_paths, &mut flattened, 0);
        }
        let old = std::mem::replace(&mut self.flattened_fields, flattened);
        if !old.is_empty() {
            crate::core::dealloc::discard_in_background(old);
        }
        self.last_selection_cursor = None;
        self.last_selection_scan_len = 0;
    }

    fn flatten_fields<'a, I>(
        fields: I,
        depth: usize,
        parent_path: &[usize],
        expanded_paths: &HashSet<Vec<usize>>,
        results: &mut Vec<FlattenedField>,
        index_offset: usize,
    ) where
        I: IntoIterator<Item = &'a ParsedField>,
    {
        struct Frame<I> {
            iter: I,
            depth: usize,
            parent_path: Vec<usize>,
            next_index: usize,
        }

        let mut stack: Vec<Frame<std::vec::IntoIter<&'a ParsedField>>> = vec![Frame {
            iter: fields.into_iter().collect::<Vec<_>>().into_iter(),
            depth,
            parent_path: parent_path.to_vec(),
            next_index: index_offset,
        }];

        while let Some(frame) = stack.last_mut() {
            let Some(field) = frame.iter.next() else {
                stack.pop();
                continue;
            };

            let mut current_path = frame.parent_path.clone();
            current_path.push(frame.next_index);
            frame.next_index += 1;

            let has_children = !field.children.is_empty();
            let is_collapsed = !expanded_paths.contains(&current_path);

            results.push(FlattenedField {
                path: current_path.clone(),
                offset: field.offset,
                size: field.size,
                depth: frame.depth,
                has_children,
                is_collapsed,
            });

            if has_children && !is_collapsed {
                let next_depth = frame.depth + 1;
                let children: Vec<&'a ParsedField> = field.children.iter().collect();
                stack.push(Frame {
                    iter: children.into_iter(),
                    depth: next_depth,
                    parent_path: current_path,
                    next_index: 0,
                });
            }
        }
    }

    pub fn field_at_path<'a>(&'a self, path: &[usize]) -> Option<&'a ParsedField> {
        resolve_field_at_path(&self.parse_result, path)
    }

    #[allow(dead_code)]
    pub fn get_field_at_path<'a>(&'a self, path: &[usize]) -> Option<&'a ParsedField> {
        self.field_at_path(path)
    }

    fn find_first_leaf_offset(field: &ParsedField) -> usize {
        let mut current = field;
        while let Some(first_child) = current.children.first() {
            current = first_child;
        }
        current.offset
    }

    fn select_item(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.flattened_fields.len() {
            return;
        }

        self.selected_index = Some(idx);
        let table_state = self.table_state.clone();
        cx.defer(move |cx| {
            table_state.update(cx, |table, cx| {
                table.delegate_mut().selected_index = Some(idx);
                if table.selected_row() != Some(idx) {
                    table.set_selected_row(idx, cx);
                    table.scroll_to_row(idx, cx);
                }
            });
        });

        let item = &self.flattened_fields[idx];
        let offset = if item.size == 0 && item.has_children {
            if let Some(parsed_field) = self.field_at_path(&item.path) {
                Self::find_first_leaf_offset(parsed_field)
            } else {
                item.offset
            }
        } else {
            item.offset
        };

        let mut nav_offset = offset;
        self.last_selection_cursor = Some(offset);
        self.last_selection_scan_len = self.flattened_fields.len();

        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, cx| {
                let total = editor.total_size();
                if total > 0 && item.size > 0 {
                    let start = item.offset.min(total.saturating_sub(1));
                    let end = (item.offset + item.size.saturating_sub(1)).min(total.saturating_sub(1));
                    editor.set_selection_range(start..end.saturating_add(1));
                    editor.cursor.offset = start;
                    nav_offset = start;
                } else {
                    let clamped = offset.min(total);
                    editor.set_cursor_offset_exact(clamped);
                    nav_offset = clamped;
                }
                cx.notify();
            });
        }

        self.last_selection_cursor = Some(nav_offset);
        self.last_selection_scan_len = self.flattened_fields.len();

        cx.emit(StructTreePanelEvent::NavigateTo {
            offset: nav_offset,
            size: item.size,
        });
        cx.notify();
    }

    fn toggle_collapse_at(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(field) = self.flattened_fields.get(idx) {
            if !field.has_children {
                return;
            }

            let path = field.path.clone();
            if self.expanded_paths.contains(&path) {
                self.expanded_paths.remove(&path);
            } else {
                self.expanded_paths.insert(path);
            }

            self.rebuild_flattened();

            // Maintain selection index if possible by path
            if idx < self.flattened_fields.len() {
                self.selected_index = Some(idx);
            } else if !self.flattened_fields.is_empty() {
                self.selected_index = Some(self.flattened_fields.len() - 1);
            }

            self.sync_table_state(cx);
            cx.notify();
        }
    }

    fn move_up(&mut self, _: &MoveUp, _window: &mut Window, cx: &mut Context<Self>) {
        if self.flattened_fields.is_empty() {
            return;
        }

        let next_idx = match self.selected_index {
            Some(idx) => idx.saturating_sub(1),
            None => 0,
        };

        self.select_item(next_idx, cx);
    }

    fn move_down(&mut self, _: &MoveDown, _window: &mut Window, cx: &mut Context<Self>) {
        if self.flattened_fields.is_empty() {
            return;
        }

        let last_idx = self.flattened_fields.len().saturating_sub(1);
        let next_idx = match self.selected_index {
            Some(idx) => (idx + 1).min(last_idx),
            None => 0,
        };

        self.select_item(next_idx, cx);
    }

    fn move_top(&mut self, _: &MoveTop, _window: &mut Window, cx: &mut Context<Self>) {
        if self.flattened_fields.is_empty() {
            return;
        }
        self.select_item(0, cx);
    }

    fn move_bottom(&mut self, _: &MoveBottom, _window: &mut Window, cx: &mut Context<Self>) {
        if self.flattened_fields.is_empty() {
            return;
        }
        let last_idx = self.flattened_fields.len().saturating_sub(1);
        self.select_item(last_idx, cx);
    }

    fn page_up(&mut self, _: &PageUp, _window: &mut Window, cx: &mut Context<Self>) {
        if self.flattened_fields.is_empty() {
            return;
        }
        let current = self.selected_index.unwrap_or(0);
        let next_idx = current.saturating_sub(10);
        self.select_item(next_idx, cx);
    }

    fn page_down(&mut self, _: &PageDown, _window: &mut Window, cx: &mut Context<Self>) {
        if self.flattened_fields.is_empty() {
            return;
        }
        let current = self.selected_index.unwrap_or(0);
        let last_idx = self.flattened_fields.len().saturating_sub(1);
        let next_idx = (current + 10).min(last_idx);
        self.select_item(next_idx, cx);
    }

    fn toggle_expand(&mut self, _: &ToggleExpand, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(idx) = self.selected_index {
            self.toggle_collapse_at(idx, cx);
        }
    }

    fn expand(&mut self, _: &Expand, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(idx) = self.selected_index
            && let Some(field) = self.flattened_fields.get(idx)
            && field.has_children
            && field.is_collapsed
        {
            self.toggle_collapse_at(idx, cx);
        }
    }

    fn collapse(&mut self, _: &Collapse, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(idx) = self.selected_index
            && let Some(field) = self.flattened_fields.get(idx)
        {
            if field.has_children && !field.is_collapsed {
                self.toggle_collapse_at(idx, cx);
            } else if field.depth > 0 {
                // Move to parent field
                let target_depth = field.depth - 1;
                for p_idx in (0..idx).rev() {
                    if self.flattened_fields[p_idx].depth == target_depth {
                        self.select_item(p_idx, cx);
                        break;
                    }
                }
            }
        }
    }

    pub fn collapse_all(&mut self, cx: &mut Context<Self>) {
        let old_expanded = std::mem::take(&mut self.expanded_paths);
        if !old_expanded.is_empty() {
            crate::core::dealloc::discard_in_background(old_expanded);
        }
        self.rebuild_flattened();
        self.selected_index = self.selected_index.map(|idx| idx.min(self.flattened_fields.len().saturating_sub(1)));
        self.sync_table_state(cx);
        cx.notify();
    }

    pub fn expand_all(&mut self, cx: &mut Context<Self>) {
        let selected_path = self.selected_index.and_then(|idx| self.flattened_fields.get(idx)).map(|f| f.path.clone());
        if let Some(res) = self.visible_parse_result().cloned() {
            let mut stack: Vec<(Vec<usize>, &ParsedField)> = res.fields.iter().enumerate().map(|(idx, field)| (vec![idx], field)).collect();
            stack.reverse();
            while let Some((path, field)) = stack.pop() {
                if !field.children.is_empty() {
                    self.expanded_paths.insert(path.clone());
                    for (child_idx, child) in field.children.iter().enumerate().rev() {
                        let mut child_path = path.clone();
                        child_path.push(child_idx);
                        stack.push((child_path, child));
                    }
                }
            }
        }
        self.rebuild_flattened();
        if let Some(path) = selected_path {
            self.selected_index = self.flattened_fields.iter().position(|f| f.path == path);
        }
        self.sync_table_state(cx);
        cx.notify();
    }

    fn on_action_go_to_field_offset(&mut self, action: &GoToFieldOffset, _window: &mut Window, cx: &mut Context<Self>) {
        let offset = action.offset;
        let size = action.size.max(1);
        if let Some(editor) = &self.editor {
            editor.update(cx, |ed, cx| {
                ed.go_to_range(offset..offset.saturating_add(size));
                cx.notify();
            });
        }
        cx.emit(StructTreePanelEvent::NavigateTo { offset, size });
        cx.emit(StructTreePanelEvent::FocusEditor);
    }

    fn dismiss(&mut self, _: &Dismiss, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(StructTreePanelEvent::FocusEditor);
    }

    fn on_action_expand_all(&mut self, _: &crate::actions::ExpandAllStructure, _window: &mut Window, cx: &mut Context<Self>) {
        self.expand_all(cx);
    }

    fn on_action_collapse_all(&mut self, _: &crate::actions::CollapseAllStructure, _window: &mut Window, cx: &mut Context<Self>) {
        self.collapse_all(cx);
    }

    fn toggle_column(&mut self, col: StructColumn, cx: &mut Context<Self>) {
        if let Some(pos) = self.visible_columns.iter().position(|&c| c == col) {
            self.visible_columns.remove(pos);
        } else {
            let all = [
                StructColumn::Field,
                StructColumn::Address,
                StructColumn::Type,
                StructColumn::Size,
                StructColumn::Value,
            ];
            let mut new_cols = Vec::new();
            for c in all {
                if self.visible_columns.contains(&c) || c == col {
                    new_cols.push(c);
                }
            }
            self.visible_columns = new_cols;
        }
        self.sync_table_state(cx);
        cx.notify();
    }

    fn on_action_toggle_structure_address_column(&mut self, _: &crate::actions::ToggleStructureAddressColumn, _window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_column(StructColumn::Address, cx);
    }

    fn on_action_toggle_structure_type_column(&mut self, _: &crate::actions::ToggleStructureTypeColumn, _window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_column(StructColumn::Type, cx);
    }

    fn on_action_toggle_structure_size_column(&mut self, _: &crate::actions::ToggleStructureSizeColumn, _window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_column(StructColumn::Size, cx);
    }

    fn on_action_toggle_structure_value_column(&mut self, _: &crate::actions::ToggleStructureValueColumn, _window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_column(StructColumn::Value, cx);
    }

    fn set_value_radix(&mut self, radix: DisplayRadix, cx: &mut Context<Self>) {
        if self.value_radix == radix {
            return;
        }

        self.value_radix = radix;
        self.sync_table_state(cx);
        cx.notify();
    }

    fn on_action_set_value_radix_hex(&mut self, _: &crate::actions::SetRadixHex, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_value_radix(DisplayRadix::Hexadecimal, cx);
    }

    fn on_action_set_value_radix_dec(&mut self, _: &crate::actions::SetRadixDec, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_value_radix(DisplayRadix::Decimal, cx);
    }

    fn on_action_set_value_radix_oct(&mut self, _: &crate::actions::SetRadixOct, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_value_radix(DisplayRadix::Octal, cx);
    }

    fn on_action_set_value_radix_bin(&mut self, _: &crate::actions::SetRadixBin, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_value_radix(DisplayRadix::Binary, cx);
    }

    fn current_address_map(&self, cx: &App) -> crate::core::address_map::AddressMap {
        self.editor
            .as_ref()
            .and_then(|ed| ed.read(cx).document.read().ok().map(|doc| doc.address_map.clone()))
            .unwrap_or_default()
    }

    fn sync_table_state(&mut self, cx: &mut Context<Self>) {
        let flattened_fields = self.flattened_fields.clone();
        let parse_result = self.visible_parse_result().cloned();
        let address_map = self.current_address_map(cx);
        let value_radix = self.value_radix;
        let selected_index = self.selected_index;
        let visible_columns = self.visible_columns.clone();
        let column_widths = self.column_widths.clone();
        let table_state = self.table_state.clone();

        cx.defer(move |cx| {
            table_state.update(cx, |table, cx| {
                let delegate = table.delegate_mut();
                let old_fields = std::mem::replace(&mut delegate.flattened_fields, flattened_fields);
                let old_parse = std::mem::replace(&mut delegate.parse_result, parse_result);
                if !old_fields.is_empty() || old_parse.is_some() {
                    crate::core::dealloc::discard_in_background((old_fields, old_parse));
                }
                delegate.address_map = address_map;
                delegate.value_radix = value_radix;
                delegate.selected_index = selected_index;
                delegate.visible_columns = visible_columns;
                delegate.column_widths = column_widths;
                table.refresh(cx);
                if let Some(idx) = selected_index {
                    if table.selected_row() != Some(idx) {
                        table.set_selected_row(idx, cx);
                        table.scroll_to_row(idx, cx);
                    }
                } else {
                    table.clear_selection(cx);
                }
            });
        });
    }

    fn set_mode(&mut self, mode: StructureMode, cx: &mut Context<Self>) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.selected_index = None;
        self.rebuild_flattened();
        self.sync_table_state(cx);
        cx.notify();
    }

    pub fn apply_loaded_proto_schema(&mut self, path: PathBuf, schema: Arc<ProtoSchema>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(offset_text) = self.pending_proto_offset_text.take() {
            self.proto_offset_input.update(cx, |input, cx| {
                input.set_value(offset_text, window, cx);
            });
        }
        if let Some(length_text) = self.pending_proto_length_text.take() {
            self.proto_length_input.update(cx, |input, cx| {
                input.set_value(length_text, window, cx);
            });
        }
        self.proto_schema = Some(schema.clone());
        self.proto_schema_path = Some(path);
        self.proto_root_message = schema.default_root_message().map(str::to_string);
        self.proto_input_error = None;
        self.mode = StructureMode::Protobuf;
        if self.editor.is_some() {
            self.trigger_protobuf_parse(cx);
        } else {
            self.rebuild_flattened();
            self.sync_table_state(cx);
            cx.notify();
        }
    }

    fn unload_proto_schema(&mut self, cx: &mut Context<Self>) {
        self.proto_schema = None;
        self.proto_schema_path = None;
        self.proto_root_message = None;
        let should_reparse = self.editor.as_ref().is_some_and(|ed| ed.read(cx).protobuf_config().is_some());
        if should_reparse {
            self.trigger_protobuf_parse(cx);
        } else {
            cx.notify();
        }
    }

    fn fill_range_from_cursor_or_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
        let (offset_text, length_text) = {
            let ed = editor.read(cx);
            if let Some(sel) = ed.selection_range().filter(|range| range.start < range.end) {
                let addr = ed.offset_to_address(sel.start);
                (hex_case.format_prefixed(addr), (sel.end - sel.start).to_string())
            } else {
                (hex_case.format_prefixed(ed.cursor_address()), String::new())
            }
        };
        self.proto_offset_input.update(cx, |input, cx| {
            input.set_value(offset_text, window, cx);
        });
        self.proto_length_input.update(cx, |input, cx| {
            input.set_value(length_text, window, cx);
        });
        self.proto_input_error = None;
        cx.notify();
    }

    fn trigger_protobuf_parse(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.clone() else {
            return;
        };
        let offset_str = self
            .pending_proto_offset_text
            .clone()
            .unwrap_or_else(|| self.proto_offset_input.read(cx).value().to_string());
        let length_str = self
            .pending_proto_length_text
            .clone()
            .unwrap_or_else(|| self.proto_length_input.read(cx).value().to_string());

        let range_result = {
            let ed = editor.read(cx);
            let doc_len = ed.total_size();
            parse_protobuf_range_inputs(&offset_str, &length_str, doc_len, |addr| ed.address_to_offset(addr))
        };

        let (start_offset, length) = match range_result {
            Ok(parsed) => parsed,
            Err(msg) => {
                self.proto_input_error = Some(msg);
                cx.notify();
                return;
            }
        };

        self.proto_input_error = None;
        let config = Arc::new(ProtobufParseConfig {
            start_offset,
            length,
            type_overrides: self.proto_type_overrides.clone(),
            schema: self.proto_schema.clone(),
            root_message: self.proto_root_message.clone(),
        });

        let service = crate::app_state::AppState::global(cx).structure_service.clone();
        service.start_protobuf_parse(&editor, config, cx);
    }

    fn on_action_set_protobuf_field_type(&mut self, action: &SetProtobufFieldType, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = decode_field_number_path(&action.field_number_path) else {
            return;
        };
        let Some(decode_type) = ProtobufDecodeType::from_action_key(&action.decode_type) else {
            return;
        };
        self.proto_type_overrides.insert(path.clone(), decode_type);
        if matches!(decode_type, ProtobufDecodeType::Message | ProtobufDecodeType::Packed(_)) {
            self.pending_auto_expand_field_path = Some(path);
        }
        self.trigger_protobuf_parse(cx);
    }

    fn on_action_reset_protobuf_field_type(&mut self, action: &ResetProtobufFieldType, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = decode_field_number_path(&action.field_number_path) else {
            return;
        };
        self.proto_type_overrides.remove(&path);
        self.trigger_protobuf_parse(cx);
    }

    fn on_action_select_protobuf_root_message(&mut self, action: &SelectProtobufRootMessage, _window: &mut Window, cx: &mut Context<Self>) {
        self.proto_root_message = Some(action.message_name.clone());
        self.trigger_protobuf_parse(cx);
    }

    fn render_mode_selector(&self, theme: &gpui_kit::component::Theme, cx: &mut Context<Self>) -> Div {
        let pills = h_flex()
            .p_0p5()
            .rounded_md()
            .bg(theme.muted)
            .items_center()
            .gap_0p5()
            .children(StructureMode::ALL.into_iter().map(|mode| {
                let is_active = self.mode == mode;
                let pill_id = match mode {
                    StructureMode::Kaitai => "seg_struct_mode_kaitai",
                    StructureMode::Protobuf => "seg_struct_mode_protobuf",
                };
                let tooltip_text = mode.description();
                div()
                    .id(pill_id)
                    .flex_1()
                    .flex()
                    .justify_center()
                    .px_2()
                    .py_0p5()
                    .rounded_sm()
                    .text_xs()
                    .cursor_pointer()
                    .when(is_active, |el| el.bg(theme.background).text_color(theme.foreground).font_semibold().shadow_xs())
                    .when(!is_active, |el| el.text_color(theme.muted_foreground).hover(|h| h.text_color(theme.foreground)))
                    .tooltip(move |window, cx| Tooltip::new(tooltip_text.clone()).build(window, cx))
                    .child(mode.label())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.set_mode(mode, cx);
                        }),
                    )
            }));

        h_flex()
            .w_full()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .child(div().w_full().child(pills))
    }

    fn render_protobuf_controls(&self, theme: &gpui_kit::component::Theme, has_active_editor: bool, is_parsing: bool, cx: &mut Context<Self>) -> Div {
        let has_selection = self
            .editor
            .as_ref()
            .is_some_and(|ed| ed.read(cx).selection_range().is_some_and(|r| r.start < r.end));
        let fill_label = if has_selection {
            t!("panel.struct_tree.proto_sel_btn").into_owned()
        } else {
            t!("panel.struct_tree.proto_cursor_btn").into_owned()
        };
        let controls_disabled = !has_active_editor || is_parsing;

        let range_row = h_flex()
            .w_full()
            .items_center()
            .gap_1p5()
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .whitespace_nowrap()
                    .child(t!("panel.struct_tree.proto_offset_label").into_owned()),
            )
            .child(
                div().flex_1().min_w(px(64.0)).child(
                    Input::new(&self.proto_offset_input)
                        .with_size(gpui_kit::component::Size::XSmall)
                        .disabled(controls_disabled),
                ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .whitespace_nowrap()
                    .child(t!("panel.struct_tree.proto_len_label").into_owned()),
            )
            .child(
                div().w(px(60.0)).child(
                    Input::new(&self.proto_length_input)
                        .with_size(gpui_kit::component::Size::XSmall)
                        .disabled(controls_disabled),
                ),
            )
            .child(
                Button::new("proto-fill-range-btn")
                    .outline()
                    .with_size(gpui_kit::component::Size::XSmall)
                    .disabled(controls_disabled)
                    .label(fill_label)
                    .tooltip(t!("panel.struct_tree.proto_fill_tooltip").into_owned())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.fill_range_from_cursor_or_selection(window, cx);
                    })),
            );

        let schema_controls = if let Some(schema) = &self.proto_schema {
            let schema_name = self
                .proto_schema_path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path_from_string_file_name(&schema.source_name));
            let schema_tooltip = self
                .proto_schema_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| schema.source_name.clone());

            h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .justify_end()
                .gap_1()
                .child(
                    div()
                        .id("proto-loaded-schema-label")
                        .flex_1()
                        .min_w_0()
                        .px_1p5()
                        .py_0p5()
                        .rounded_sm()
                        .bg(theme.secondary)
                        .text_xs()
                        .text_color(theme.foreground)
                        .truncate()
                        .whitespace_nowrap()
                        .tooltip(move |window, cx| Tooltip::new(schema_tooltip.clone()).build(window, cx))
                        .child(schema_name),
                )
                .child(
                    Button::new("proto-replace-schema-btn")
                        .ghost()
                        .icon(IconName::FolderOpen)
                        .with_size(gpui_kit::component::Size::XSmall)
                        .disabled(controls_disabled)
                        .tooltip(t!("panel.struct_tree.proto_load_another_tooltip").into_owned())
                        .on_click(cx.listener(|_, _, window, cx| {
                            window.dispatch_action(Box::new(crate::actions::LoadProtobufSchema), cx);
                        })),
                )
                .child(
                    Button::new("proto-unload-schema-btn")
                        .ghost()
                        .icon(IconName::Close)
                        .with_size(gpui_kit::component::Size::XSmall)
                        .disabled(is_parsing)
                        .tooltip(t!("panel.struct_tree.proto_unload_tooltip").into_owned())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.unload_proto_schema(cx);
                        })),
                )
                .into_any_element()
        } else {
            h_flex()
                .flex_1()
                .min_w_0()
                .justify_end()
                .child(
                    Button::new("proto-load-schema-btn")
                        .outline()
                        .with_size(gpui_kit::component::Size::XSmall)
                        .disabled(controls_disabled)
                        .icon(IconName::FolderOpen)
                        .label(t!("panel.struct_tree.proto_load_btn").into_owned())
                        .tooltip(t!("panel.struct_tree.proto_load_tooltip").into_owned())
                        .on_click(cx.listener(|_, _, window, cx| {
                            window.dispatch_action(Box::new(crate::actions::LoadProtobufSchema), cx);
                        })),
                )
                .into_any_element()
        };

        let action_row = h_flex()
            .w_full()
            .items_center()
            .gap_1p5()
            .child(
                Button::new("proto-analyze-btn")
                    .primary()
                    .with_size(gpui_kit::component::Size::XSmall)
                    .disabled(controls_disabled)
                    .label(t!("panel.struct_tree.proto_analyze_btn").into_owned())
                    .tooltip(t!("panel.struct_tree.proto_analyze_tooltip").into_owned())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.trigger_protobuf_parse(cx);
                    })),
            )
            .child(schema_controls);

        let root_row = self.proto_schema.as_ref().filter(|s| !s.all_messages.is_empty()).map(|schema| {
            let active_root = self.proto_root_message.as_deref().or_else(|| schema.default_root_message()).map(str::to_string);
            let active_label = active_root
                .as_deref()
                .map(|fqdn| {
                    schema
                        .messages
                        .get(fqdn)
                        .map(|m| m.short_name.clone())
                        .unwrap_or_else(|| fqdn.rsplit('.').next().unwrap_or(fqdn).to_string())
                })
                .unwrap_or_else(|| t!("panel.struct_tree.proto_select_message").into_owned());

            let top_level_set: HashSet<&str> = schema.top_level_messages.iter().map(String::as_str).collect();
            let top_level_items: Vec<(String, String)> = schema
                .top_level_messages
                .iter()
                .map(|fqdn| {
                    let short = schema.messages.get(fqdn).map(|m| m.short_name.clone()).unwrap_or_else(|| fqdn.clone());
                    (fqdn.clone(), short)
                })
                .collect();
            let nested_items: Vec<(String, String)> = schema
                .all_messages
                .iter()
                .filter(|fqdn| !top_level_set.contains(fqdn.as_str()))
                .map(|fqdn| (fqdn.clone(), fqdn.clone()))
                .collect();
            let context_focus = self.focus_handle.clone();

            h_flex()
                .w_full()
                .items_center()
                .gap_1p5()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .whitespace_nowrap()
                        .child(t!("panel.struct_tree.proto_root_label").into_owned()),
                )
                .child(
                    Button::new("proto-root-msg-btn")
                        .outline()
                        .with_size(gpui_kit::component::Size::XSmall)
                        .flex_1()
                        .min_w_0()
                        .disabled(controls_disabled)
                        .label(format!("{active_label} ▾"))
                        .tooltip(t!("panel.struct_tree.proto_root_tooltip").into_owned())
                        .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _window, _cx| {
                            let mut menu = menu.action_context(context_focus.clone());
                            for (fqdn, label) in &top_level_items {
                                let is_active = active_root.as_deref() == Some(fqdn.as_str());
                                menu = menu.menu_with_check(label.clone(), is_active, Box::new(SelectProtobufRootMessage { message_name: fqdn.clone() }));
                            }
                            if !top_level_items.is_empty() && !nested_items.is_empty() {
                                menu = menu.separator();
                            }
                            for (fqdn, label) in &nested_items {
                                let is_active = active_root.as_deref() == Some(fqdn.as_str());
                                menu = menu.menu_with_check(label.clone(), is_active, Box::new(SelectProtobufRootMessage { message_name: fqdn.clone() }));
                            }
                            menu
                        }),
                )
        });

        v_flex()
            .w_full()
            .px_2()
            .py_1p5()
            .gap_1p5()
            .border_b_1()
            .border_color(theme.border)
            .child(range_row)
            .child(action_row)
            .when_some(root_row, |el, row| el.child(row))
    }
}

/// Formats structure parse errors for the notice banner, mapping buffer offsets through `address_map`.
pub(super) fn format_parse_error_banner(
    errors: &[crate::core::structure::ParseError],
    address_map: &crate::core::address_map::AddressMap,
    hex_case: HexCase,
) -> Option<(String, String)> {
    let first = errors.first()?;
    let first_msg = crate::ui::i18n::errors::format_parse_error(first);
    let summary = if errors.len() > 1 {
        t!("panel.struct_tree.errors_more", first = &first_msg, count = errors.len() - 1).into_owned()
    } else {
        first_msg
    };
    let full_details = errors
        .iter()
        .map(|err| {
            let addr = address_map.offset_to_address(err.offset);
            format!("@{}: {}", hex_case.format_prefixed(addr), crate::ui::i18n::errors::format_parse_error(err))
        })
        .collect::<Vec<_>>()
        .join("\n");
    Some((summary, full_details))
}

impl Render for StructTreePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(offset_text) = self.pending_proto_offset_text.take() {
            self.proto_offset_input.update(cx, |input, cx| {
                input.set_value(offset_text, window, cx);
            });
        }
        if let Some(length_text) = self.pending_proto_length_text.take() {
            self.proto_length_input.update(cx, |input, cx| {
                input.set_value(length_text, window, cx);
            });
        }

        let visible_result = self.visible_parse_result().cloned();
        let is_parsing = self.editor.as_ref().is_some_and(|ed| {
            let ed = ed.read(cx);
            ed.structure.is_parsing()
                && match self.mode {
                    StructureMode::Kaitai => ed.ksy_definition().is_some(),
                    StructureMode::Protobuf => ed.protobuf_config().is_some(),
                }
        });
        let is_empty = self.flattened_fields.is_empty() && visible_result.as_ref().is_none_or(|result| result.fields.is_empty());
        let show_parsing_placeholder = is_parsing && self.flattened_fields.is_empty();
        let is_input_focused =
            self.proto_offset_input.read(cx).focus_handle(cx).is_focused(window) || self.proto_length_input.read(cx).focus_handle(cx).is_focused(window);
        let is_table_focused = self.table_state.read(cx).focus_handle(cx).is_focused(window);
        let is_focused = self.focus_handle.is_focused(window) || is_input_focused || is_table_focused;
        let theme = cx.theme().clone();
        let has_active_editor = self.editor.is_some();
        let parse_progress = self.editor.as_ref().and_then(|editor| {
            let editor = editor.read(cx);
            if editor.structure.is_idle() {
                return None;
            }
            let mode_matches = match self.mode {
                StructureMode::Kaitai => editor.ksy_definition().is_some(),
                StructureMode::Protobuf => editor.protobuf_config().is_some(),
            };
            if !mode_matches {
                return None;
            }

            let total_bytes = if editor.structure.total_size > 0 {
                editor.structure.total_size
            } else {
                editor.total_size()
            };
            let progress = if total_bytes > 0 {
                (editor.structure.progress_offset as f32 / total_bytes as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            Some((progress, editor.structure.progress_offset, total_bytes, editor.structure.is_finalizing()))
        });

        let has_structure = visible_result.as_ref().is_some_and(|result| !result.fields.is_empty()) || !self.flattened_fields.is_empty();
        let can_clear_protobuf = visible_result.is_some() || self.had_editor_proto_config;
        let export_is_busy = self.export_is_busy();
        let definition_badge = visible_result.as_ref().map(|result| {
            crate::ui::panels::panel_badge(result.definition_id.clone(), &theme)
                .max_w(px(110.0))
                .truncate()
                .into_any_element()
        });

        let header_actions = match self.mode {
            StructureMode::Kaitai => {
                if has_structure {
                    Some(
                        Button::new("clear-structure-btn")
                            .ghost()
                            .icon(IconName::Eraser)
                            .with_size(gpui_kit::component::Size::XSmall)
                            .disabled(export_is_busy)
                            .tooltip(t!("panel.struct_tree.clear_definition_tooltip").into_owned())
                            .on_click(cx.listener(|_, _, window, cx| {
                                window.dispatch_action(Box::new(crate::actions::ClearStructureDefinition), cx);
                            }))
                            .into_any_element(),
                    )
                } else if has_active_editor {
                    let shortcut = if cfg!(target_os = "macos") { "⌘⇧K" } else { "Ctrl+Shift+K" };
                    Some(
                        Button::new("load-structure-header-btn")
                            .ghost()
                            .icon(IconName::FolderOpen)
                            .with_size(gpui_kit::component::Size::XSmall)
                            .tooltip(t!("panel.struct_tree.load_definition_tooltip", shortcut = shortcut).into_owned())
                            .on_click(cx.listener(|_, _, window, cx| {
                                window.dispatch_action(Box::new(crate::actions::LoadStructureDefinition), cx);
                            }))
                            .into_any_element(),
                    )
                } else {
                    None
                }
            }
            StructureMode::Protobuf => {
                if can_clear_protobuf {
                    Some(
                        Button::new("clear-protobuf-btn")
                            .ghost()
                            .icon(IconName::Eraser)
                            .with_size(gpui_kit::component::Size::XSmall)
                            .disabled(export_is_busy)
                            .tooltip(t!("panel.struct_tree.clear_protobuf_tooltip").into_owned())
                            .on_click(cx.listener(|_, _, window, cx| {
                                window.dispatch_action(Box::new(crate::actions::ClearStructureDefinition), cx);
                            }))
                            .into_any_element(),
                    )
                } else if has_active_editor {
                    Some(
                        Button::new("load-proto-header-btn")
                            .ghost()
                            .icon(IconName::FolderOpen)
                            .with_size(gpui_kit::component::Size::XSmall)
                            .tooltip(t!("panel.struct_tree.load_proto_header_tooltip").into_owned())
                            .on_click(cx.listener(|_, _, window, cx| {
                                window.dispatch_action(Box::new(crate::actions::LoadProtobufSchema), cx);
                            }))
                            .into_any_element(),
                    )
                } else {
                    None
                }
            }
        };

        let is_horizontal = self.orientation == crate::core::panel_layout::PanelOrientation::Horizontal;

        let address_map = self.current_address_map(cx);
        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
        let parse_notice_banner: Option<AnyElement> = if self.mode == StructureMode::Protobuf
            && let Some(ref error) = self.proto_input_error
        {
            let full_details = error.clone();
            let close_btn = crate::ui::panels::panel_banner_close_button(
                "dismiss-struct-parse-notice",
                cx.listener(|this, _, _, cx| {
                    this.proto_input_error = None;
                    cx.notify();
                }),
            );
            Some(
                h_flex()
                    .w_full()
                    .flex_shrink_0()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .bg(theme.secondary)
                    .border_b_1()
                    .border_color(theme.border)
                    .text_xs()
                    .text_color(theme.danger)
                    .child(
                        h_flex()
                            .id("protobuf-notice-banner")
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_1()
                            .tooltip(move |window, cx| Tooltip::new(full_details.clone()).build(window, cx))
                            .child(Icon::new(IconName::TriangleAlert).size(px(13.0)).flex_shrink_0())
                            .child(div().flex_1().min_w_0().truncate().child(error.clone())),
                    )
                    .child(div().flex_shrink_0().child(close_btn))
                    .into_any_element(),
            )
        } else if let Some(res) = visible_result.as_ref()
            && let Some((summary, full_details)) = format_parse_error_banner(&res.errors, &address_map, hex_case)
        {
            let structure_generation = self.editor.as_ref().map(|ed| ed.read(cx).structure.generation).unwrap_or(0);
            let notice_key = build_parse_notice_key(
                self.editor.as_ref().map(Entity::entity_id),
                self.mode,
                structure_generation,
                &full_details,
                res.errors.len(),
            );
            (self.dismissed_parse_notice_key != Some(notice_key)).then(|| {
                let dismiss_key = notice_key;
                let close_btn = crate::ui::panels::panel_banner_close_button(
                    "dismiss-struct-parse-notice",
                    cx.listener(move |this, _, _, cx| {
                        this.dismissed_parse_notice_key = Some(dismiss_key);
                        cx.notify();
                    }),
                );
                h_flex()
                    .w_full()
                    .flex_shrink_0()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .bg(theme.secondary)
                    .border_b_1()
                    .border_color(theme.border)
                    .text_xs()
                    .text_color(theme.warning)
                    .child(
                        h_flex()
                            .id("protobuf-notice-banner")
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_1()
                            .tooltip(move |window, cx| Tooltip::new(full_details.clone()).build(window, cx))
                            .child(Icon::new(IconName::TriangleAlert).size(px(13.0)).flex_shrink_0())
                            .child(div().flex_1().min_w_0().truncate().child(summary)),
                    )
                    .child(div().flex_shrink_0().child(close_btn))
                    .into_any_element()
            })
        } else {
            None
        };

        let export_feedback_banner: Option<AnyElement> = {
            let feedback = match &self.export_status {
                StructureExportStatus::Idle => None,
                StructureExportStatus::Copying => Some((
                    IconName::LoaderCircle,
                    t!("panel.struct_tree.preparing_text").into_owned(),
                    theme.secondary_foreground,
                    false,
                )),
                StructureExportStatus::Exporting => Some((
                    IconName::LoaderCircle,
                    t!("panel.struct_tree.preparing_yaml").into_owned(),
                    theme.secondary_foreground,
                    false,
                )),
                StructureExportStatus::Success(message) => Some((IconName::Check, message.clone(), theme.success, true)),
                StructureExportStatus::Error(message) => Some((IconName::TriangleAlert, message.clone(), theme.danger, true)),
            };
            feedback.map(|(icon, message, color, dismissible)| {
                let mut bar = h_flex()
                    .w_full()
                    .flex_shrink_0()
                    .items_center()
                    .gap_1()
                    .px_3()
                    .py_1()
                    .bg(theme.secondary)
                    .text_xs()
                    .text_color(color)
                    .child(Icon::new(icon).size(px(13.0)).flex_shrink_0())
                    .child(div().flex_1().min_w_0().truncate().child(message));
                if dismissible {
                    bar = bar.child(div().flex_shrink_0().child(crate::ui::panels::panel_banner_close_button(
                        "dismiss-struct-export-feedback",
                        cx.listener(|this, _, _, cx| {
                            this.export_status = StructureExportStatus::Idle;
                            cx.notify();
                        }),
                    )));
                }
                bar.into_any_element()
            })
        };

        let body_content: AnyElement = if show_parsing_placeholder {
            let (title, subtitle) = match self.mode {
                StructureMode::Kaitai => (
                    t!("panel.struct_tree.parsing_title").into_owned(),
                    t!("panel.struct_tree.parsing_subtitle").into_owned(),
                ),
                StructureMode::Protobuf => (
                    t!("panel.struct_tree.decoding_title").into_owned(),
                    t!("panel.struct_tree.decoding_subtitle").into_owned(),
                ),
            };
            crate::ui::panels::panel_empty_state_for(self.orientation, IconName::LoaderCircle, title, Some(subtitle), None, &theme).into_any_element()
        } else if is_empty {
            match self.mode {
                StructureMode::Protobuf => {
                    if !has_active_editor {
                        crate::ui::panels::panel_empty_state_for(
                            self.orientation,
                            IconName::File,
                            t!("panel.struct_tree.no_file_title").into_owned(),
                            Some(t!("panel.struct_tree.no_file_proto_desc").into_owned()),
                            None,
                            &theme,
                        )
                        .into_any_element()
                    } else {
                        let proto_actions = h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("empty-proto-analyze-btn")
                                    .label(t!("panel.struct_tree.proto_analyze_btn").into_owned())
                                    .primary()
                                    .with_size(gpui_kit::component::Size::Small)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.trigger_protobuf_parse(cx);
                                    })),
                            )
                            .child(
                                Button::new("empty-proto-load-btn")
                                    .label(if self.proto_schema.is_some() {
                                        t!("panel.struct_tree.proto_change_btn").into_owned()
                                    } else {
                                        t!("panel.struct_tree.proto_load_btn").into_owned()
                                    })
                                    .outline()
                                    .with_size(gpui_kit::component::Size::Small)
                                    .on_click(cx.listener(|_, _, window, cx| {
                                        window.dispatch_action(Box::new(crate::actions::LoadProtobufSchema), cx);
                                    })),
                            )
                            .into_any_element();
                        let desc = if visible_result.is_some() {
                            t!("panel.struct_tree.no_proto_range_desc").into_owned()
                        } else {
                            t!("panel.struct_tree.no_proto_initial_desc").into_owned()
                        };
                        crate::ui::panels::panel_empty_state_for(
                            self.orientation,
                            IconName::Braces,
                            t!("panel.struct_tree.no_proto_title").into_owned(),
                            Some(desc),
                            Some(proto_actions),
                            &theme,
                        )
                        .into_any_element()
                    }
                }
                StructureMode::Kaitai => {
                    let has_recents = !self.recent_definition_paths.is_empty();
                    let recent_buttons: Vec<AnyElement> = if has_recents {
                        self.recent_definition_paths
                            .iter()
                            .enumerate()
                            .map(|(index, path)| {
                                let path = path.to_string_lossy().into_owned();
                                let label = path_from_string_file_name(&path);
                                let tooltip_path = path.clone();
                                let load_path = path.clone();
                                let remove_path = path.clone();

                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        h_flex()
                                            .id(("recent-definition-item", index))
                                            .flex_1()
                                            .min_w_0()
                                            .h_5()
                                            .items_center()
                                            .gap_1()
                                            .px_1()
                                            .when(has_active_editor, |el| {
                                                el.cursor_pointer().hover(|style| style.bg(theme.list_hover)).on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.focus_handle.focus(window, cx);
                                                        window.dispatch_action(
                                                            Box::new(crate::actions::LoadStructureDefinitionFromHistory { path: load_path.clone() }),
                                                            cx,
                                                        );
                                                    },
                                                ))
                                            })
                                            .when(!has_active_editor, |el| el.opacity(0.55))
                                            .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tooltip_path.clone()).build(window, cx))
                                            .child(Icon::new(IconName::FileCode).with_size(gpui_kit::component::Size::XSmall))
                                            .child(div().flex_1().min_w_0().text_xs().truncate().whitespace_nowrap().child(label)),
                                    )
                                    .child(
                                        Button::new(SharedString::from(format!("remove-recent-definition-{index}")))
                                            .ghost()
                                            .icon(IconName::Close)
                                            .with_size(gpui_kit::component::Size::XSmall)
                                            .tooltip(t!("panel.common.remove_from_recents").into_owned())
                                            .on_click(cx.listener(move |_, _, window, cx| {
                                                window.dispatch_action(
                                                    Box::new(crate::actions::RemoveStructureDefinitionFromHistory { path: remove_path.clone() }),
                                                    cx,
                                                );
                                            })),
                                    )
                                    .into_any_element()
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };

                    if is_horizontal && has_recents {
                        let (icon, title, desc, cta): (IconName, String, String, Option<AnyElement>) = if !has_active_editor {
                            (
                                IconName::File,
                                t!("panel.struct_tree.no_file_title").into_owned(),
                                t!("panel.struct_tree.no_file_kaitai_desc").into_owned(),
                                None,
                            )
                        } else {
                            let load_btn = Button::new("load-ksy-btn")
                                .label(t!("panel.struct_tree.load_definition_btn").into_owned())
                                .primary()
                                .with_size(gpui_kit::component::Size::Small)
                                .on_click(cx.listener(|_, _, window, cx| {
                                    window.dispatch_action(Box::new(crate::actions::LoadStructureDefinition), cx);
                                }))
                                .into_any_element();
                            (
                                IconName::Braces,
                                t!("panel.struct_tree.no_structure_title").into_owned(),
                                t!("panel.struct_tree.no_structure_desc").into_owned(),
                                Some(load_btn),
                            )
                        };

                        div()
                            .flex()
                            .flex_row()
                            .size_full()
                            .min_w_0()
                            .min_h_0()
                            .child(
                                v_flex()
                                    .w(px(260.0))
                                    .flex_shrink_0()
                                    .h_full()
                                    .items_center()
                                    .justify_center()
                                    .px_3()
                                    .py_2()
                                    .gap_2()
                                    .child(Icon::new(icon).size(px(20.0)).text_color(theme.muted_foreground))
                                    .child(div().text_xs().font_medium().text_color(theme.foreground).child(title))
                                    .child(div().text_xs().text_center().text_color(theme.muted_foreground).child(desc))
                                    .children(cta),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .border_l_1()
                                    .border_color(theme.border)
                                    .px_2()
                                    .py_1p5()
                                    .gap_1()
                                    .child(
                                        div()
                                            .px_1()
                                            .flex_shrink_0()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(theme.muted_foreground)
                                            .child(t!("panel.common.recents").into_owned()),
                                    )
                                    .child(
                                        v_flex()
                                            .id("recent-definitions-scroll")
                                            .flex_1()
                                            .min_h_0()
                                            .w_full()
                                            .overflow_y_scroll()
                                            .gap_0p5()
                                            .children(recent_buttons),
                                    ),
                            )
                            .into_any_element()
                    } else {
                        let recent_section = has_recents.then(|| {
                            h_flex()
                                .w_full()
                                .justify_start()
                                .child(
                                    v_flex()
                                        .w(relative(0.95))
                                        .mt_4()
                                        .pt_3()
                                        .border_t_1()
                                        .border_color(theme.border)
                                        .items_start()
                                        .gap_1()
                                        .child(
                                            div()
                                                .px_1()
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(theme.muted_foreground)
                                                .child(t!("panel.common.recents").into_owned()),
                                        )
                                        .child(
                                            v_flex()
                                                .id("recent-definitions-scroll")
                                                .w_full()
                                                .max_h(px(360.0))
                                                .overflow_y_scroll()
                                                .gap_1()
                                                .children(recent_buttons),
                                        ),
                                )
                                .into_any_element()
                        });

                        if !has_active_editor {
                            crate::ui::panels::panel_empty_state_for(
                                self.orientation,
                                IconName::File,
                                t!("panel.struct_tree.no_file_title").into_owned(),
                                Some(t!("panel.struct_tree.no_file_kaitai_desc").into_owned()),
                                recent_section,
                                &theme,
                            )
                            .into_any_element()
                        } else {
                            let load_btn = Button::new("load-ksy-btn")
                                .label(t!("panel.struct_tree.load_definition_btn").into_owned())
                                .primary()
                                .with_size(gpui_kit::component::Size::Small)
                                .on_click(cx.listener(|_, _, window, cx| {
                                    window.dispatch_action(Box::new(crate::actions::LoadStructureDefinition), cx);
                                }))
                                .into_any_element();

                            let mut load_actions = v_flex().w_full().items_center().child(load_btn);
                            if let Some(recent_section) = recent_section {
                                load_actions = load_actions.child(recent_section);
                            }

                            crate::ui::panels::panel_empty_state_for(
                                self.orientation,
                                IconName::Braces,
                                t!("panel.struct_tree.no_structure_title").into_owned(),
                                Some(t!("panel.struct_tree.no_structure_desc").into_owned()),
                                Some(load_actions.into_any_element()),
                                &theme,
                            )
                            .into_any_element()
                        }
                    }
                }
            }
        } else {
            div()
                .size_full()
                .child(DataTable::new(&self.table_state).bordered(false))
                .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        this.dismiss(&Dismiss, window, cx);
                        cx.stop_propagation();
                    }
                }))
                .into_any_element()
        };

        let root = crate::ui::panels::panel_container(is_focused, &theme)
            .id("struct-tree-view")
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::move_up))
            .on_action(cx.listener(Self::move_down))
            .on_action(cx.listener(Self::move_top))
            .on_action(cx.listener(Self::move_bottom))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::toggle_expand))
            .on_action(cx.listener(Self::expand))
            .on_action(cx.listener(Self::collapse))
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(|this, _: &gpui_kit::base::actions::Cancel, window, cx| {
                this.dismiss(&Dismiss, window, cx);
            }))
            .on_action(cx.listener(Self::on_action_expand_all))
            .on_action(cx.listener(Self::on_action_collapse_all))
            .on_action(cx.listener(Self::on_action_toggle_structure_address_column))
            .on_action(cx.listener(Self::on_action_toggle_structure_type_column))
            .on_action(cx.listener(Self::on_action_toggle_structure_size_column))
            .on_action(cx.listener(Self::on_action_toggle_structure_value_column))
            .on_action(cx.listener(Self::on_action_set_value_radix_hex))
            .on_action(cx.listener(Self::on_action_set_value_radix_dec))
            .on_action(cx.listener(Self::on_action_set_value_radix_oct))
            .on_action(cx.listener(Self::on_action_set_value_radix_bin))
            .on_action(cx.listener(Self::copy_field_value))
            .on_action(cx.listener(Self::copy_field_name))
            .on_action(cx.listener(Self::copy_field_offset))
            .on_action(cx.listener(Self::on_action_copy_structure_result))
            .on_action(cx.listener(Self::on_action_export_structure_yaml))
            .on_action(cx.listener(Self::on_action_set_protobuf_field_type))
            .on_action(cx.listener(Self::on_action_reset_protobuf_field_type))
            .on_action(cx.listener(Self::on_action_select_protobuf_root_message))
            .on_action(cx.listener(Self::on_action_go_to_field_offset))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if !this.proto_offset_input.read(cx).focus_handle(cx).is_focused(window)
                        && !this.proto_length_input.read(cx).focus_handle(cx).is_focused(window)
                    {
                        this.focus_handle.focus(window, cx);
                    }
                }),
            );

        if is_horizontal {
            let compact_pills =
                h_flex()
                    .p_0p5()
                    .rounded_md()
                    .bg(theme.muted)
                    .items_center()
                    .flex_shrink_0()
                    .gap_0p5()
                    .children(StructureMode::ALL.into_iter().map(|mode| {
                        let is_active = self.mode == mode;
                        let pill_id = match mode {
                            StructureMode::Kaitai => "seg_struct_mode_kaitai",
                            StructureMode::Protobuf => "seg_struct_mode_protobuf",
                        };
                        let tooltip_text = mode.description();
                        div()
                            .id(pill_id)
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .text_xs()
                            .whitespace_nowrap()
                            .cursor_pointer()
                            .when(is_active, |el| el.bg(theme.background).text_color(theme.foreground).font_semibold().shadow_xs())
                            .when(!is_active, |el| el.text_color(theme.muted_foreground).hover(|h| h.text_color(theme.foreground)))
                            .tooltip(move |window, cx| Tooltip::new(tooltip_text.clone()).build(window, cx))
                            .child(mode.label())
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    this.set_mode(mode, cx);
                                }),
                            )
                    }));

            let mut top_bar = h_flex()
                .w_full()
                .flex_wrap()
                .flex_shrink_0()
                .px_2()
                .py_1()
                .gap_x_2()
                .gap_y_1()
                .items_center()
                .border_b_1()
                .border_color(theme.border)
                .child(compact_pills);

            if self.mode == StructureMode::Kaitai {
                if let Some(badge) = definition_badge {
                    top_bar = top_bar.child(badge);
                }
            } else {
                let controls_disabled = !has_active_editor || is_parsing;
                let has_selection = self
                    .editor
                    .as_ref()
                    .is_some_and(|ed| ed.read(cx).selection_range().is_some_and(|r| r.start < r.end));
                let fill_label = if has_selection {
                    t!("panel.struct_tree.proto_sel_btn").into_owned()
                } else {
                    t!("panel.struct_tree.proto_cursor_btn").into_owned()
                };

                top_bar = top_bar
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .whitespace_nowrap()
                            .child(t!("panel.struct_tree.proto_offset_label").into_owned()),
                    )
                    .child(
                        div().w(px(76.0)).child(
                            Input::new(&self.proto_offset_input)
                                .with_size(gpui_kit::component::Size::XSmall)
                                .disabled(controls_disabled),
                        ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .whitespace_nowrap()
                            .child(t!("panel.struct_tree.proto_len_label").into_owned()),
                    )
                    .child(
                        div().w(px(58.0)).child(
                            Input::new(&self.proto_length_input)
                                .with_size(gpui_kit::component::Size::XSmall)
                                .disabled(controls_disabled),
                        ),
                    )
                    .child(
                        Button::new("proto-fill-range-btn")
                            .outline()
                            .with_size(gpui_kit::component::Size::XSmall)
                            .disabled(controls_disabled)
                            .label(fill_label)
                            .tooltip(t!("panel.struct_tree.proto_fill_tooltip").into_owned())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.fill_range_from_cursor_or_selection(window, cx);
                            })),
                    )
                    .child(
                        Button::new("proto-analyze-btn")
                            .primary()
                            .with_size(gpui_kit::component::Size::XSmall)
                            .disabled(controls_disabled)
                            .label(t!("panel.struct_tree.proto_analyze_btn").into_owned())
                            .tooltip(t!("panel.struct_tree.proto_analyze_tooltip").into_owned())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.trigger_protobuf_parse(cx);
                            })),
                    );

                if let Some(schema) = &self.proto_schema {
                    let schema_name = self
                        .proto_schema_path
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path_from_string_file_name(&schema.source_name));
                    let schema_tooltip = self
                        .proto_schema_path
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| schema.source_name.clone());
                    top_bar = top_bar
                        .child(
                            div()
                                .id("proto-loaded-schema-label")
                                .max_w(px(140.0))
                                .px_1p5()
                                .py_0p5()
                                .rounded_sm()
                                .bg(theme.secondary)
                                .text_xs()
                                .text_color(theme.foreground)
                                .truncate()
                                .whitespace_nowrap()
                                .tooltip(move |window, cx| Tooltip::new(schema_tooltip.clone()).build(window, cx))
                                .child(schema_name),
                        )
                        .child(
                            Button::new("proto-replace-schema-btn")
                                .ghost()
                                .icon(IconName::FolderOpen)
                                .with_size(gpui_kit::component::Size::XSmall)
                                .disabled(controls_disabled)
                                .tooltip(t!("panel.struct_tree.proto_load_another_tooltip").into_owned())
                                .on_click(cx.listener(|_, _, window, cx| {
                                    window.dispatch_action(Box::new(crate::actions::LoadProtobufSchema), cx);
                                })),
                        )
                        .child(
                            Button::new("proto-unload-schema-btn")
                                .ghost()
                                .icon(IconName::Close)
                                .with_size(gpui_kit::component::Size::XSmall)
                                .disabled(is_parsing)
                                .tooltip(t!("panel.struct_tree.proto_unload_tooltip").into_owned())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.unload_proto_schema(cx);
                                })),
                        );

                    if !schema.all_messages.is_empty() {
                        let active_root = self.proto_root_message.as_deref().or_else(|| schema.default_root_message()).map(str::to_string);
                        let active_label = active_root
                            .as_deref()
                            .map(|fqdn| {
                                schema
                                    .messages
                                    .get(fqdn)
                                    .map(|m| m.short_name.clone())
                                    .unwrap_or_else(|| fqdn.rsplit('.').next().unwrap_or(fqdn).to_string())
                            })
                            .unwrap_or_else(|| t!("panel.struct_tree.proto_select_message").into_owned());
                        let top_level_set: HashSet<&str> = schema.top_level_messages.iter().map(String::as_str).collect();
                        let top_level_items: Vec<(String, String)> = schema
                            .top_level_messages
                            .iter()
                            .map(|fqdn| {
                                let short = schema.messages.get(fqdn).map(|m| m.short_name.clone()).unwrap_or_else(|| fqdn.clone());
                                (fqdn.clone(), short)
                            })
                            .collect();
                        let nested_items: Vec<(String, String)> = schema
                            .all_messages
                            .iter()
                            .filter(|fqdn| !top_level_set.contains(fqdn.as_str()))
                            .map(|fqdn| (fqdn.clone(), fqdn.clone()))
                            .collect();
                        let context_focus = self.focus_handle.clone();
                        top_bar = top_bar.child(
                            Button::new("proto-root-msg-btn")
                                .outline()
                                .with_size(gpui_kit::component::Size::XSmall)
                                .disabled(controls_disabled)
                                .label(format!("{active_label} ▾"))
                                .tooltip(t!("panel.struct_tree.proto_root_tooltip").into_owned())
                                .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _window, _cx| {
                                    let mut menu = menu.action_context(context_focus.clone());
                                    for (fqdn, label) in &top_level_items {
                                        let is_active = active_root.as_deref() == Some(fqdn.as_str());
                                        menu =
                                            menu.menu_with_check(label.clone(), is_active, Box::new(SelectProtobufRootMessage { message_name: fqdn.clone() }));
                                    }
                                    if !top_level_items.is_empty() && !nested_items.is_empty() {
                                        menu = menu.separator();
                                    }
                                    for (fqdn, label) in &nested_items {
                                        let is_active = active_root.as_deref() == Some(fqdn.as_str());
                                        menu =
                                            menu.menu_with_check(label.clone(), is_active, Box::new(SelectProtobufRootMessage { message_name: fqdn.clone() }));
                                    }
                                    menu
                                }),
                        );
                    }
                } else {
                    top_bar = top_bar.child(
                        Button::new("proto-load-schema-btn")
                            .outline()
                            .with_size(gpui_kit::component::Size::XSmall)
                            .disabled(controls_disabled)
                            .icon(IconName::FolderOpen)
                            .label(t!("panel.struct_tree.proto_load_btn").into_owned())
                            .tooltip(t!("panel.struct_tree.proto_load_tooltip").into_owned())
                            .on_click(cx.listener(|_, _, window, cx| {
                                window.dispatch_action(Box::new(crate::actions::LoadProtobufSchema), cx);
                            })),
                    );
                }
            }

            let mut rail_actions: Vec<AnyElement> = Vec::new();
            match self.mode {
                StructureMode::Kaitai => {
                    if has_structure {
                        rail_actions.push(
                            Button::new("clear-structure-btn")
                                .ghost()
                                .icon(IconName::Eraser)
                                .with_size(gpui_kit::component::Size::XSmall)
                                .disabled(export_is_busy)
                                .tooltip(t!("panel.struct_tree.clear_definition_tooltip").into_owned())
                                .on_click(cx.listener(|_, _, window, cx| {
                                    window.dispatch_action(Box::new(crate::actions::ClearStructureDefinition), cx);
                                }))
                                .into_any_element(),
                        );
                    } else if has_active_editor {
                        let shortcut = if cfg!(target_os = "macos") { "⌘⇧K" } else { "Ctrl+Shift+K" };
                        rail_actions.push(
                            Button::new("load-structure-header-btn")
                                .ghost()
                                .icon(IconName::FolderOpen)
                                .with_size(gpui_kit::component::Size::XSmall)
                                .tooltip(t!("panel.struct_tree.load_definition_tooltip", shortcut = shortcut).into_owned())
                                .on_click(cx.listener(|_, _, window, cx| {
                                    window.dispatch_action(Box::new(crate::actions::LoadStructureDefinition), cx);
                                }))
                                .into_any_element(),
                        );
                    }
                }
                StructureMode::Protobuf => {
                    if can_clear_protobuf {
                        rail_actions.push(
                            Button::new("clear-protobuf-btn")
                                .ghost()
                                .icon(IconName::Eraser)
                                .with_size(gpui_kit::component::Size::XSmall)
                                .disabled(export_is_busy)
                                .tooltip(t!("panel.struct_tree.clear_protobuf_tooltip").into_owned())
                                .on_click(cx.listener(|_, _, window, cx| {
                                    window.dispatch_action(Box::new(crate::actions::ClearStructureDefinition), cx);
                                }))
                                .into_any_element(),
                        );
                    } else if has_active_editor {
                        rail_actions.push(
                            Button::new("load-proto-header-btn")
                                .ghost()
                                .icon(IconName::FolderOpen)
                                .with_size(gpui_kit::component::Size::XSmall)
                                .tooltip(t!("panel.struct_tree.load_proto_header_tooltip").into_owned())
                                .on_click(cx.listener(|_, _, window, cx| {
                                    window.dispatch_action(Box::new(crate::actions::LoadProtobufSchema), cx);
                                }))
                                .into_any_element(),
                        );
                    }
                }
            }

            if has_structure {
                if !rail_actions.is_empty() {
                    rail_actions.push(div().w_4().h(px(1.0)).my_0p5().bg(theme.border).into_any_element());
                }
                rail_actions.push(
                    Button::new("copy-structure-result-btn")
                        .ghost()
                        .with_size(gpui_kit::component::Size::XSmall)
                        .icon(IconName::Copy)
                        .disabled(export_is_busy)
                        .tooltip(t!("panel.struct_tree.copy_analysis").into_owned())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.copy_structure_result(&crate::actions::CopyStructureResult, window, cx);
                        }))
                        .into_any_element(),
                );
                rail_actions.push(
                    Button::new("export-structure-yaml-btn")
                        .ghost()
                        .with_size(gpui_kit::component::Size::XSmall)
                        .icon(IconName::HardDriveDownload)
                        .disabled(export_is_busy)
                        .tooltip(t!("panel.struct_tree.export_yaml").into_owned())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.export_structure_yaml(&crate::actions::ExportStructureYaml, window, cx);
                        }))
                        .into_any_element(),
                );
                rail_actions.push(
                    Button::new("expand-all-struct-btn")
                        .ghost()
                        .with_size(gpui_kit::component::Size::XSmall)
                        .icon(IconName::ListTree)
                        .tooltip(t!("panel.struct_tree.expand_all_tooltip").into_owned())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.expand_all(cx);
                        }))
                        .into_any_element(),
                );
                rail_actions.push(
                    Button::new("collapse-all-struct-btn")
                        .ghost()
                        .with_size(gpui_kit::component::Size::XSmall)
                        .icon(IconName::Minimize)
                        .tooltip(t!("panel.struct_tree.collapse_all_tooltip").into_owned())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.collapse_all(cx);
                        }))
                        .into_any_element(),
                );
            }

            let main_col = v_flex()
                .flex_1()
                .w_full()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .child(top_bar)
                .children(parse_notice_banner)
                .children(export_feedback_banner)
                .when_some(parse_progress, |el, (progress, parsed_bytes, total_bytes, is_finalizing)| {
                    el.child(
                        div()
                            .id("structure-parse-progress")
                            .h(px(3.0))
                            .w_full()
                            .overflow_hidden()
                            .bg(theme.secondary)
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(progress))
                                    .bg(if is_finalizing { theme.warning } else { theme.progress_bar }),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .px_2()
                            .py_0p5()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(if is_finalizing {
                                t!("panel.struct_tree.finalizing_index").into_owned()
                            } else if self.mode == StructureMode::Protobuf {
                                t!("panel.struct_tree.decoding_protobuf").into_owned()
                            } else {
                                t!("panel.struct_tree.analyzing_binary").into_owned()
                            })
                            .child(format!("{} / {}", format_size_friendly(parsed_bytes), format_size_friendly(total_bytes))),
                    )
                })
                .child(div().flex_1().min_h_0().w_full().overflow_hidden().child(body_content));

            root.child(crate::ui::panels::panel_with_action_rail(
                crate::core::panel_layout::PanelId::Structure,
                &theme,
                main_col,
                rail_actions,
            ))
        } else {
            let mode_selector = self.render_mode_selector(&theme, cx);
            let protobuf_controls = if self.mode == StructureMode::Protobuf {
                Some(self.render_protobuf_controls(&theme, has_active_editor, is_parsing, cx))
            } else {
                None
            };
            let structure_toolbar = if has_structure {
                Some(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py_1()
                        .border_b_1()
                        .border_color(theme.border)
                        .child(
                            Toolbar::new("structure-toolbar")
                                .with_size(gpui_kit::component::Size::XSmall)
                                .child(
                                    Button::new("copy-structure-result-btn")
                                        .ghost()
                                        .icon(IconName::Copy)
                                        .disabled(export_is_busy)
                                        .tooltip(t!("panel.struct_tree.copy_analysis").into_owned())
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.copy_structure_result(&crate::actions::CopyStructureResult, window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("export-structure-yaml-btn")
                                        .ghost()
                                        .icon(IconName::HardDriveDownload)
                                        .disabled(export_is_busy)
                                        .tooltip(t!("panel.struct_tree.export_yaml").into_owned())
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.export_structure_yaml(&crate::actions::ExportStructureYaml, window, cx);
                                        })),
                                )
                                .content(div().w(px(1.0)).h(px(12.0)).mx_0p5().bg(theme.border))
                                .child(
                                    Button::new("expand-all-struct-btn")
                                        .ghost()
                                        .icon(IconName::ListTree)
                                        .tooltip(t!("panel.struct_tree.expand_all_tooltip").into_owned())
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.expand_all(cx);
                                        })),
                                )
                                .child(
                                    Button::new("collapse-all-struct-btn")
                                        .ghost()
                                        .icon(IconName::Minimize)
                                        .tooltip(t!("panel.struct_tree.collapse_all_tooltip").into_owned())
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.collapse_all(cx);
                                        })),
                                ),
                        )
                        .into_any_element(),
                )
            } else {
                None
            };

            let header = crate::ui::panels::panel_header_for(
                crate::core::panel_layout::PanelId::Structure,
                t!("panel.struct_tree.header").into_owned(),
                is_focused,
                &theme,
                definition_badge,
                header_actions,
            );
            root.child(header)
                .child(mode_selector)
                .when_some(protobuf_controls, |el, controls| el.child(controls))
                .children(parse_notice_banner)
                .when_some(structure_toolbar, |el, toolbar| el.child(toolbar))
                .children(export_feedback_banner)
                .when_some(parse_progress, |el, (progress, parsed_bytes, total_bytes, is_finalizing)| {
                    el.child(
                        div()
                            .id("structure-parse-progress")
                            .h(px(3.0))
                            .w_full()
                            .overflow_hidden()
                            .bg(theme.secondary)
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(progress))
                                    .bg(if is_finalizing { theme.warning } else { theme.progress_bar }),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .px_3()
                            .py_1()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(if is_finalizing {
                                t!("panel.struct_tree.finalizing_index").into_owned()
                            } else if self.mode == StructureMode::Protobuf {
                                t!("panel.struct_tree.decoding_protobuf").into_owned()
                            } else {
                                t!("panel.struct_tree.analyzing_binary").into_owned()
                            })
                            .child(format!("{} / {}", format_size_friendly(parsed_bytes), format_size_friendly(total_bytes))),
                    )
                })
                .child(div().flex_1().min_h_0().w_full().overflow_hidden().child(body_content))
        }
    }
}

impl Focusable for StructTreePanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
