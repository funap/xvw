use crate::core::editor::Editor;
use crate::core::encoding::Encoding;
use crate::core::format::HexCase;
use crate::core::search::{SearchMode, SearchParseError, TextSearchFlags, compile_search};
use crate::settings::SearchSettings;
use crate::settings::appearance::Appearance;
use crate::settings::language::Language;
use crate::ui::icon::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{self, Input, InputState};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::table::{Column, DataTable, TableDelegate, TableEvent, TableState};
use gpui_kit::component::{ActiveTheme as _, Disableable, Sizable, Size, StyledExt, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub trait SearchModeExt {
    fn placeholder(&self) -> String;
}

impl SearchModeExt for SearchMode {
    fn placeholder(&self) -> String {
        match self {
            SearchMode::Hex => t!("panel.search.placeholder_hex").into_owned(),
            SearchMode::Text => t!("panel.search.placeholder_text").into_owned(),
        }
    }
}

actions!(search_panel, [FocusTable, ClearResults, ConfirmSelect, DismissTable]);

#[derive(Clone, PartialEq, Action)]
#[action(namespace = search_panel, no_json)]
struct CopyAddress {
    value: String,
}

#[derive(Clone, PartialEq, Action)]
#[action(namespace = search_panel, no_json)]
struct CopyValue {
    value: String,
}

#[derive(Clone, PartialEq, Action)]
#[action(namespace = search_panel, no_json)]
struct CopyText {
    value: String,
}

const CONTEXT: &str = "SearchPanel";
pub const MAX_SEARCH_RESULTS: usize = crate::settings::DEFAULT_SEARCH_MAX_RESULTS;

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", DismissTable, Some("SearchPanel")),
        KeyBinding::new("escape", DismissTable, Some("SearchPanel > DataTable")),
        KeyBinding::new("enter", ConfirmSelect, Some("SearchPanel > DataTable")),
        KeyBinding::new("down", FocusTable, Some("SearchPanel > Input")),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchResultItem {
    pub offset: usize,
    pub len: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchPanelEvent {
    NavigateTo { offset: usize, len: usize },
    FocusEditor,
    OpenSettings(crate::ui::views::settings_view::SettingsTarget),
}

pub struct SearchTableDelegate {
    results: Arc<[SearchResultItem]>,
    editor: Option<Entity<Editor>>,
    selected_index: Option<usize>,
    focus_handle: FocusHandle,
}

impl TableDelegate for SearchTableDelegate {
    fn columns_count(&self, _cx: &App) -> usize {
        3
    }

    fn rows_count(&self, _cx: &App) -> usize {
        self.results.len()
    }

    fn column(&self, col_ix: usize, _cx: &App) -> Column {
        match col_ix {
            0 => Column::new("address", t!("panel.common.col_address").into_owned())
                .width(px(88.0))
                .min_width(px(50.0))
                .resizable(true),
            1 => Column::new("hex", t!("panel.common.col_hex").into_owned())
                .width(px(180.0))
                .min_width(px(80.0))
                .resizable(true),
            2 => Column::new("text", t!("panel.common.col_text").into_owned())
                .width(px(140.0))
                .min_width(px(60.0))
                .resizable(true),
            _ => Column::default(),
        }
    }

    fn fit_column(&mut self, col_ix: usize, _window: &mut Window, cx: &mut Context<TableState<Self>>) -> Option<Pixels> {
        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
        let max_len = if let Some(ed) = &self.editor {
            let ed_ref = ed.read(cx);
            let encoding = ed_ref.options.encoding;
            let doc = ed_ref.document.read().ok();
            self.results
                .iter()
                .take(128)
                .map(|item| match col_ix {
                    0 => {
                        let addr = doc.as_ref().map(|d| d.address_map.offset_to_address(item.offset)).unwrap_or(item.offset);
                        hex_case.format_prefixed_pad(addr, 8).chars().count()
                    }
                    1 => {
                        if let Some(d) = doc.as_ref() {
                            let seg_end = d.address_map.segment_at_offset(item.offset).map(|s| s.end_buffer_offset());
                            format_row_hex_preview(Some(d.buffer().data()), seg_end, item.offset, item.len, hex_case)
                                .chars()
                                .count()
                        } else {
                            0
                        }
                    }
                    2 => {
                        if let Some(d) = doc.as_ref() {
                            let seg_end = d.address_map.segment_at_offset(item.offset).map(|s| s.end_buffer_offset());
                            format_row_text_preview(Some(d.buffer().data()), seg_end, item.offset, item.len, encoding)
                                .chars()
                                .count()
                        } else {
                            0
                        }
                    }
                    _ => 0,
                })
                .max()
                .unwrap_or(0)
        } else {
            0
        };

        Some(px(max_len as f32 * 7.5 + 24.0))
    }

    fn context_menu(&mut self, row_ix: usize, menu: PopupMenu, _window: &mut Window, cx: &mut Context<TableState<Self>>) -> PopupMenu {
        let Some(item) = self.results.get(row_ix) else {
            return menu;
        };
        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
        let offset = item.offset;
        let match_len = item.len;
        let (offset_value, preview_hex, preview_text) = if let Some(ed) = &self.editor {
            let ed_ref = ed.read(cx);
            let encoding = ed_ref.options.encoding;
            if let Ok(doc) = ed_ref.document.read() {
                let addr = doc.address_map.offset_to_address(offset);
                let seg_end = doc.address_map.segment_at_offset(offset).map(|s| s.end_buffer_offset());
                let (hex, text) = format_row_previews_in_segment(Some(doc.buffer().data()), seg_end, offset, match_len, encoding, hex_case);
                (hex_case.format_prefixed_pad(addr, 8), hex, text)
            } else {
                (hex_case.format_prefixed_pad(offset, 8), String::new(), String::new())
            }
        } else {
            (hex_case.format_prefixed_pad(offset, 8), String::new(), String::new())
        };

        let hex_empty = preview_hex.is_empty();
        let text_empty = preview_text.is_empty();

        menu.action_context(self.focus_handle.clone())
            .menu_with_icon(
                t!("panel.common.copy_address").into_owned(),
                IconName::Hash,
                Box::new(CopyAddress { value: offset_value }),
            )
            .menu_with_icon_and_disabled(
                t!("panel.search.menu_copy_hex").into_owned(),
                IconName::Binary,
                Box::new(CopyValue { value: preview_hex }),
                hex_empty,
            )
            .menu_with_icon_and_disabled(
                t!("panel.search.menu_copy_text").into_owned(),
                IconName::TextInitial,
                Box::new(CopyText { value: preview_text }),
                text_empty,
            )
    }

    fn render_td(&mut self, row_ix: usize, col_ix: usize, window: &mut Window, cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        let Some(item) = self.results.get(row_ix) else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
        let font_family = cx.global::<Appearance>().font_family.clone();
        let offset = item.offset;
        let match_len = item.len;
        let is_selected = self.selected_index == Some(row_ix);
        let is_focused = self.focus_handle.contains_focused(window, cx);

        match col_ix {
            0 => {
                let addr = self
                    .editor
                    .as_ref()
                    .and_then(|ed| ed.read(cx).document.read().ok().map(|d| d.address_map.offset_to_address(offset)))
                    .unwrap_or(offset);
                let offset_value = hex_case.format_prefixed_pad(addr, 8);
                div()
                    .text_xs()
                    .font_family(font_family)
                    .font_semibold()
                    .text_color(if is_selected && is_focused {
                        theme.accent_foreground
                    } else {
                        theme.muted_foreground
                    })
                    .child(offset_value)
                    .into_any_element()
            }
            1 => {
                let preview_hex = self
                    .editor
                    .as_ref()
                    .and_then(|ed| {
                        let ed_ref = ed.read(cx);
                        let doc = ed_ref.document.read().ok()?;
                        let seg_end = doc.address_map.segment_at_offset(offset).map(|s| s.end_buffer_offset());
                        Some(format_row_hex_preview(Some(doc.buffer().data()), seg_end, offset, match_len, hex_case))
                    })
                    .unwrap_or_default();
                div()
                    .text_xs()
                    .font_family(font_family)
                    .text_color(theme.muted_foreground)
                    .child(preview_hex)
                    .into_any_element()
            }
            2 => {
                let preview_text = self
                    .editor
                    .as_ref()
                    .and_then(|ed| {
                        let ed_ref = ed.read(cx);
                        let encoding = ed_ref.options.encoding;
                        let doc = ed_ref.document.read().ok()?;
                        let seg_end = doc.address_map.segment_at_offset(offset).map(|s| s.end_buffer_offset());
                        Some(format_row_text_preview(Some(doc.buffer().data()), seg_end, offset, match_len, encoding))
                    })
                    .unwrap_or_default();
                div()
                    .text_xs()
                    .font_family(font_family)
                    .text_color(theme.foreground)
                    .child(preview_text)
                    .into_any_element()
            }
            _ => div().into_any_element(),
        }
    }
}

pub struct SearchPanel {
    pub editor: Option<Entity<Editor>>,
    pub focus_handle: FocusHandle,
    pub table_state: Entity<TableState<SearchTableDelegate>>,
    pub input: Entity<InputState>,
    pub mode: SearchMode,
    pub flags: TextSearchFlags,
    pub is_searching: bool,
    pub results: Arc<[SearchResultItem]>,
    pub is_truncated: bool,
    dismissed_stale_content_state: Option<ContentStateKey>,
    truncation_notice_dismissed: bool,
    scan_max_results: usize,
    pub selected_index: Option<usize>,
    pub last_query: String,
    pub error_message: Option<SearchParseError>,
    pub search_task: Option<Task<()>>,
    cancel_flag: Option<Arc<AtomicBool>>,
    search_content_state: Option<ContentStateKey>,
    is_panel_active: bool,
    needs_editor_sync: bool,
    orientation: crate::core::panel_layout::PanelOrientation,
    _table_subscription: Option<Subscription>,
    _input_subscription: Option<Subscription>,
    _editor_subscription: Option<Subscription>,
    _hex_case_subscription: Subscription,
    _language_subscription: Subscription,
    _search_settings_subscription: Subscription,
}

impl Drop for SearchPanel {
    fn drop(&mut self) {
        self.cancel_active_task();
    }
}

impl EventEmitter<SearchPanelEvent> for SearchPanel {}

impl SearchPanel {
    pub fn new(editor: Option<Entity<Editor>>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let delegate = SearchTableDelegate {
            results: Arc::from([]),
            editor: None,
            selected_index: None,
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
                if this.selected_index != Some(*row_ix) {
                    this.select_item(*row_ix, cx);
                }
            }
            TableEvent::DoubleClickedRow(row_ix) => {
                this.select_item(*row_ix, cx);
                cx.emit(SearchPanelEvent::FocusEditor);
            }
            _ => {}
        });

        let input = cx.new(|cx| InputState::new(window, cx).placeholder(SearchMode::Hex.placeholder()));

        let input_sub = cx.subscribe_in(&input, window, |this, _, event: &input::InputEvent, _window, cx| match event {
            input::InputEvent::PressEnter { .. } => {
                this.trigger_search(cx);
            }
            input::InputEvent::Change => {
                this.error_message = None;
                cx.notify();
            }
            _ => {}
        });

        let hex_case_sub = cx.observe_global::<HexCase>(|this, cx| {
            this.table_state.update(cx, |table, cx| {
                table.refresh(cx);
            });
            cx.notify();
        });

        let language_sub = cx.observe_global_in::<Language>(window, |this, window, cx| {
            let placeholder = this.mode.placeholder();
            this.input.update(cx, |input, cx| {
                input.set_placeholder(placeholder, window, cx);
            });
            this.table_state.update(cx, |table, cx| {
                table.refresh(cx);
            });
            cx.notify();
        });

        let search_settings_sub = cx.observe_global::<SearchSettings>(|this, cx| {
            if this.mode != SearchMode::Text || (!this.is_searching && this.results.is_empty() && this.last_query.is_empty()) {
                let case_insensitive = SearchSettings::case_insensitive_from(cx);
                if this.flags.case_insensitive != case_insensitive {
                    this.flags.case_insensitive = case_insensitive;
                    cx.notify();
                }
            }
        });

        let mut this = Self {
            editor: None,
            focus_handle,
            table_state,
            input,
            mode: SearchMode::Hex,
            flags: TextSearchFlags {
                case_insensitive: SearchSettings::case_insensitive_from(cx),
                ..TextSearchFlags::default()
            },
            is_searching: false,
            results: Arc::from([]),
            is_truncated: false,
            dismissed_stale_content_state: None,
            truncation_notice_dismissed: false,
            scan_max_results: MAX_SEARCH_RESULTS,
            selected_index: None,
            last_query: String::new(),
            error_message: None,
            search_task: None,
            cancel_flag: None,
            search_content_state: None,
            is_panel_active: true,
            needs_editor_sync: false,
            orientation: crate::core::panel_layout::PanelOrientation::Vertical,
            _table_subscription: Some(table_subscription),
            _input_subscription: Some(input_sub),
            _editor_subscription: None,
            _hex_case_subscription: hex_case_sub,
            _language_subscription: language_sub,
            _search_settings_subscription: search_settings_sub,
        };

        this.set_editor(editor, cx);
        this
    }

    pub fn set_orientation(&mut self, orientation: crate::core::panel_layout::PanelOrientation, cx: &mut Context<Self>) {
        if self.orientation != orientation {
            self.orientation = orientation;
            cx.notify();
        }
    }

    fn current_content_state(&self, cx: &App) -> Option<ContentStateKey> {
        let ed_ref = self.editor.as_ref()?.read(cx);
        let encoding = ed_ref.options.encoding;
        let doc = ed_ref.document.read().ok()?;
        Some(content_state_key(doc.history().state_id(), doc.buffer().len(), self.mode, encoding))
    }

    fn is_results_stale(&self, cx: &App) -> bool {
        if self.results.is_empty() && self.last_query.is_empty() {
            return false;
        }
        match (self.search_content_state, self.current_content_state(cx)) {
            (Some(searched), Some(current)) => searched != current,
            _ => false,
        }
    }

    /// Controls whether editor cursor updates sync search selection immediately or defer until activated.
    pub fn set_panel_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.is_panel_active == active {
            return;
        }
        self.is_panel_active = active;
        if active && self.needs_editor_sync {
            self.needs_editor_sync = false;
            if let Some(editor) = self.editor.clone() {
                self.sync_selected_index_from_editor(&editor, cx);
            }
            cx.notify();
        }
    }

    fn cancel_active_task(&mut self) {
        if let Some(flag) = self.cancel_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.search_task = None;
    }

    fn replace_results(&mut self, next: Arc<[SearchResultItem]>) {
        let old = std::mem::replace(&mut self.results, next);
        if !old.is_empty() {
            crate::core::dealloc::discard_in_background(old);
        }
    }

    pub fn cancel_search(&mut self, cx: &mut Context<Self>) {
        if !self.is_searching {
            return;
        }
        self.cancel_active_task();
        self.is_searching = false;
        self.last_query.clear();
        self.search_content_state = None;
        if let Some(ed) = &self.editor {
            ed.update(cx, |editor, cx| {
                editor.search_state_mut().clear();
                cx.notify();
            });
        }
        cx.notify();
    }

    pub fn set_editor(&mut self, editor: Option<Entity<Editor>>, cx: &mut Context<Self>) {
        let same_editor = match (&self.editor, &editor) {
            (Some(current), Some(next)) => current.entity_id() == next.entity_id(),
            (None, None) => true,
            _ => false,
        };
        if same_editor && self._editor_subscription.is_some() == editor.is_some() {
            return;
        }

        self._editor_subscription = None;
        self.cancel_active_task();
        self.editor = editor.clone();
        self.replace_results(Arc::from([]));
        self.is_truncated = false;
        self.dismissed_stale_content_state = None;
        self.truncation_notice_dismissed = false;
        self.selected_index = None;
        self.is_searching = false;
        self.last_query.clear();
        self.error_message = None;
        self.search_content_state = None;
        self.needs_editor_sync = false;
        self.flags.case_insensitive = SearchSettings::case_insensitive_from(cx);
        self.sync_table_state(cx);

        if let Some(ed) = &editor {
            self._editor_subscription = Some(cx.observe(ed, |this, ed, cx| {
                let is_stale = this.is_results_stale(cx);
                let cleared_stale_dismissal = update_dismissed_stale_state(is_stale, &mut this.dismissed_stale_content_state, this.is_panel_active);
                if !this.is_panel_active {
                    this.needs_editor_sync = true;
                    return;
                }
                let selection_changed = this.sync_selected_index_from_editor(&ed, cx);
                if selection_changed || is_stale || cleared_stale_dismissal {
                    cx.notify();
                }
            }));
        }
        if self.is_panel_active {
            cx.notify();
        } else {
            self.needs_editor_sync = true;
        }
    }

    pub fn set_mode(&mut self, mode: SearchMode, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode != mode {
            self.mode = mode;
            self.input.update(cx, |input, cx| {
                input.set_placeholder(mode.placeholder(), window, cx);
            });
            self.clear_results(cx);
        }
    }

    fn toggle_case_insensitive(&mut self, cx: &mut Context<Self>) {
        self.flags.case_insensitive = !self.flags.case_insensitive;
        SearchSettings::persist_case_insensitive(self.flags.case_insensitive, cx);
        self.error_message = None;
        if (!self.last_query.is_empty() || self.is_searching) && !self.input.read(cx).value().trim().is_empty() {
            self.trigger_search(cx);
        } else {
            cx.notify();
        }
    }

    fn toggle_regex(&mut self, cx: &mut Context<Self>) {
        self.flags.regex = !self.flags.regex;
        self.error_message = None;
        if (!self.last_query.is_empty() || self.is_searching) && !self.input.read(cx).value().trim().is_empty() {
            self.trigger_search(cx);
        } else {
            cx.notify();
        }
    }

    pub fn trigger_search(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value().to_string();
        if query.trim().is_empty() {
            self.clear_results(cx);
            return;
        }

        let Some(editor_entity) = self.editor.clone() else {
            return;
        };

        let mode = self.mode;
        let flags = self.flags;
        let encoding = editor_entity.read(cx).options.encoding;

        if let Err(err) = compile_search(&query, mode, encoding, flags) {
            self.clear_results(cx);
            self.last_query = query;
            self.error_message = Some(err);
            cx.notify();
            return;
        }

        self.cancel_active_task();
        self.last_query = query.clone();
        self.error_message = None;
        self.is_searching = true;
        self.results = Arc::from([]);
        self.is_truncated = false;
        self.dismissed_stale_content_state = None;
        self.truncation_notice_dismissed = false;
        self.selected_index = None;
        self.search_content_state = self.current_content_state(cx);
        self.sync_table_state(cx);

        // Update editor search query so visible ranges in HexView are highlighted
        let launch_editor_id = editor_entity.entity_id();
        let launch_generation = editor_entity.update(cx, |editor, cx| {
            editor.search_state_mut().set_query_mode_and_flags(query.clone(), mode, flags);
            cx.notify();
            editor.search_state.generation
        });

        let (buffer_data, segment_ranges) = {
            let editor = editor_entity.read(cx);
            let doc = editor.document.read().expect("document read lock");
            (doc.buffer().clone(), doc.address_map.segment_ranges())
        };

        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel_flag = Some(cancel.clone());
        let cancel_for_check = cancel.clone();
        let max_results = crate::settings::ScanLimitsSettings::search_max_results_from(cx);
        self.scan_max_results = max_results;

        let task = cx.spawn(async move |this, cx| {
            let search_task = cx.update(|cx| {
                let service = crate::app_state::AppState::global(cx).search_service.clone();
                service.search_with_limit(
                    crate::service::search_service::LimitedSearchQuery {
                        buffer: buffer_data,
                        query,
                        mode,
                        encoding,
                        flags,
                        segments: segment_ranges,
                        max_results,
                        cancel: Some(cancel),
                    },
                    cx,
                )
            });

            let result = search_task.await;
            if cancel_for_check.load(Ordering::Relaxed) {
                return;
            }

            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| {
                    if this.editor.as_ref().map(Entity::entity_id) != Some(launch_editor_id) {
                        return;
                    }
                    this.is_searching = false;
                    this.cancel_flag = None;
                    match result {
                        Ok(output) => {
                            let items: Arc<[SearchResultItem]> = output
                                .ranges
                                .iter()
                                .map(|r| SearchResultItem { offset: r.start, len: r.len() })
                                .collect::<Vec<_>>()
                                .into();
                            this.error_message = None;
                            this.is_truncated = output.truncated;
                            this.replace_results(items);
                            if !this.results.is_empty() {
                                this.selected_index = Some(0);
                            }
                            this.sync_table_state(cx);
                            if let Some(ed) = &this.editor {
                                ed.update(cx, |editor, cx| {
                                    editor.search_state_mut().set_result_ranges_with_overview(
                                        output.ranges,
                                        output.overview_tail_ranges,
                                        launch_generation,
                                        !output.truncated,
                                    );
                                    cx.notify();
                                });
                            }
                        }
                        Err(err) => {
                            this.error_message = Some(err);
                            this.replace_results(Arc::from([]));
                            this.is_truncated = false;
                            this.selected_index = None;
                            this.sync_table_state(cx);
                        }
                    }
                    cx.notify();
                });
            }
        });

        self.search_task = Some(task);
        cx.notify();
    }

    pub fn select_item(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.results.len() {
            self.selected_index = Some(index);
            let item = self.results[index];
            let offset = item.offset;
            let len = item.len;

            let table_state = self.table_state.clone();
            cx.defer(move |cx| {
                table_state.update(cx, |table, cx| {
                    if index >= table.delegate().results.len() {
                        return;
                    }
                    table.delegate_mut().selected_index = Some(index);
                    if table.selected_row() != Some(index) {
                        table.set_selected_row(index, cx);
                        table.scroll_to_row(index, cx);
                    }
                });
            });

            if let Some(ed) = &self.editor {
                ed.update(cx, |editor, cx| {
                    if len > 0 {
                        editor.set_selection_range(offset..offset.saturating_add(len));
                    } else {
                        editor.set_cursor_offset(offset);
                    }
                    editor.search_state.current_result_index = Some(index);
                    cx.notify();
                });
            }

            cx.emit(SearchPanelEvent::NavigateTo { offset, len });
            cx.notify();
        }
    }

    fn focus_table(&mut self, _: &FocusTable, window: &mut Window, cx: &mut Context<Self>) {
        if !self.results.is_empty() {
            let focus_handle = self.table_state.read(cx).focus_handle(cx);
            focus_handle.focus(window, cx);
        }
    }

    fn confirm_select(&mut self, _: &ConfirmSelect, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(idx) = self.selected_index {
            self.select_item(idx, cx);
            cx.emit(SearchPanelEvent::FocusEditor);
        }
    }

    fn dismiss_table(&mut self, _: &DismissTable, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(SearchPanelEvent::FocusEditor);
    }

    fn clear_results_action(&mut self, _: &ClearResults, _: &mut Window, cx: &mut Context<Self>) {
        self.clear_results(cx);
    }

    fn clear_results(&mut self, cx: &mut Context<Self>) {
        self.cancel_active_task();
        self.is_searching = false;
        self.replace_results(Arc::from([]));
        self.is_truncated = false;
        self.dismissed_stale_content_state = None;
        self.truncation_notice_dismissed = false;
        self.selected_index = None;
        self.last_query.clear();
        self.error_message = None;
        self.search_content_state = None;
        self.sync_table_state(cx);
        if let Some(ed) = &self.editor {
            ed.update(cx, |ed, cx| {
                ed.search_state_mut().clear();
                cx.notify();
            });
        }
        cx.notify();
    }

    fn sync_table_state(&mut self, cx: &mut Context<Self>) {
        let results = Arc::clone(&self.results);
        let editor = self.editor.clone();
        let selected_index = self.selected_index;

        self.table_state.update(cx, |table, cx| {
            let delegate = table.delegate_mut();
            let old = std::mem::replace(&mut delegate.results, results);
            if !old.is_empty() {
                crate::core::dealloc::discard_in_background(old);
            }
            delegate.editor = editor;
            delegate.selected_index = selected_index;
            table.refresh(cx);
            if let Some(idx) = selected_index {
                table.set_selected_row(idx, cx);
                table.scroll_to_row(idx, cx);
            } else {
                table.clear_selection(cx);
            }
        });
    }

    fn copy_address(&mut self, action: &CopyAddress, window: &mut Window, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(action.value.clone()));
        window.push_notification(Notification::info(t!("panel.common.copied_address", addr = &action.value).into_owned()), cx);
    }

    fn copy_value(&mut self, action: &CopyValue, window: &mut Window, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(action.value.clone()));
        window.push_notification(Notification::info(t!("panel.search.copied_hex").into_owned()), cx);
    }

    fn copy_text(&mut self, action: &CopyText, window: &mut Window, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(action.value.clone()));
        window.push_notification(Notification::info(t!("panel.search.copied_text").into_owned()), cx);
    }

    fn sync_selected_index_from_editor(&mut self, editor: &Entity<Editor>, cx: &mut Context<Self>) -> bool {
        if self.results.is_empty() {
            return false;
        }
        let editor_ref = editor.read(cx);
        let found_index = find_matching_result_index(&self.results, editor_ref.selection_range().map(|range| range.start), editor_ref.cursor.offset);

        if self.selected_index == found_index {
            return false;
        }

        self.selected_index = found_index;
        self.table_state.update(cx, |table, cx| {
            table.delegate_mut().selected_index = found_index;
            if let Some(idx) = found_index {
                if table.selected_row() != Some(idx) {
                    table.set_selected_row(idx, cx);
                    table.scroll_to_row(idx, cx);
                }
            } else {
                table.clear_selection(cx);
            }
        });
        true
    }
}

fn find_matching_result_index(results: &[SearchResultItem], selection_start: Option<usize>, cursor_offset: usize) -> Option<usize> {
    if results.is_empty() {
        return None;
    }
    let lookup = |offset: usize| -> Option<usize> {
        match results.binary_search_by_key(&offset, |item| item.offset) {
            Ok(exact) => Some(exact),
            Err(insert_idx) => {
                if insert_idx > 0 {
                    let prev_idx = insert_idx - 1;
                    let item = results[prev_idx];
                    let effective_len = item.len.max(1);
                    if offset < item.offset.saturating_add(effective_len) {
                        Some(prev_idx)
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
        }
    };

    selection_start.and_then(lookup).or_else(|| lookup(cursor_offset))
}

type ContentStateKey = (usize, usize, Option<Encoding>);

fn content_state_key(state_id: usize, byte_len: usize, mode: SearchMode, encoding: Encoding) -> ContentStateKey {
    let text_encoding = (mode == SearchMode::Text).then_some(encoding);
    (state_id, byte_len, text_encoding)
}

fn update_dismissed_stale_state(is_stale: bool, dismissed: &mut Option<ContentStateKey>, _is_panel_active: bool) -> bool {
    if !is_stale {
        return dismissed.take().is_some();
    }
    false
}

fn preview_slice_bounds(data_len: usize, segment_end: Option<usize>, offset: usize, match_len: usize) -> (usize, usize) {
    let snippet_len = match_len.clamp(4, 16);
    let max_end = segment_end.map_or(data_len, |seg| seg.min(data_len));
    let end = offset.saturating_add(snippet_len).min(max_end);
    (offset, end)
}

fn format_row_hex_preview(buffer_data: Option<&[u8]>, segment_end: Option<usize>, offset: usize, match_len: usize, hex_case: HexCase) -> String {
    let Some(data) = buffer_data else {
        return String::new();
    };
    let (start, end) = preview_slice_bounds(data.len(), segment_end, offset, match_len);
    let slice = if start < end { &data[start..end] } else { &[] };
    let digits = hex_case.digits();
    let mut hex = String::with_capacity(slice.len() * 3);
    for (i, &b) in slice.iter().enumerate() {
        if i > 0 {
            hex.push(' ');
        }
        hex.push(digits[(b >> 4) as usize] as char);
        hex.push(digits[(b & 0x0F) as usize] as char);
    }
    hex
}

fn format_row_text_preview(buffer_data: Option<&[u8]>, segment_end: Option<usize>, offset: usize, match_len: usize, encoding: Encoding) -> String {
    let Some(data) = buffer_data else {
        return String::new();
    };
    let (start, end) = preview_slice_bounds(data.len(), segment_end, offset, match_len);
    if start < end {
        encoding.format_preview(&data[..end], start, end - start)
    } else {
        String::new()
    }
}

fn format_row_previews_in_segment(
    buffer_data: Option<&[u8]>,
    segment_end: Option<usize>,
    offset: usize,
    match_len: usize,
    encoding: Encoding,
    hex_case: HexCase,
) -> (String, String) {
    (
        format_row_hex_preview(buffer_data, segment_end, offset, match_len, hex_case),
        format_row_text_preview(buffer_data, segment_end, offset, match_len, encoding),
    )
}

#[cfg(test)]
fn format_row_previews(buffer_data: Option<&[u8]>, offset: usize, match_len: usize, encoding: Encoding, hex_case: HexCase) -> (String, String) {
    format_row_previews_in_segment(buffer_data, None, offset, match_len, encoding, hex_case)
}

impl Render for SearchPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let is_input_focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        let is_table_focused = self.table_state.read(cx).focus_handle(cx).is_focused(window);
        let is_focused = self.focus_handle.contains_focused(window, cx) || is_input_focused || is_table_focused;
        let has_editor = self.editor.is_some();
        let is_query_empty = self.input.read(cx).value().trim().is_empty();
        let count = self.results.len();

        let badge = if self.is_searching {
            Some(crate::ui::panels::panel_badge(t!("panel.common.scanning").into_owned(), theme).into_any_element())
        } else if self.error_message.is_some() {
            Some(crate::ui::panels::panel_badge(t!("panel.common.error_badge").into_owned(), theme).into_any_element())
        } else if self.is_truncated {
            if let Some(idx) = self.selected_index {
                Some(
                    crate::ui::panels::panel_badge(
                        t!("panel.search.matches_truncated_selected", current = idx + 1, max = self.scan_max_results).into_owned(),
                        theme,
                    )
                    .into_any_element(),
                )
            } else {
                Some(crate::ui::panels::panel_badge(t!("panel.search.matches_truncated", max = self.scan_max_results).into_owned(), theme).into_any_element())
            }
        } else if count > 0 {
            if let Some(idx) = self.selected_index {
                Some(
                    crate::ui::panels::panel_badge(t!("panel.search.matches_selected", current = idx + 1, total = count).into_owned(), theme)
                        .into_any_element(),
                )
            } else {
                let text = if count == 1 {
                    t!("panel.search.matches_count_one", count = count).into_owned()
                } else {
                    t!("panel.search.matches_count_other", count = count).into_owned()
                };
                Some(crate::ui::panels::panel_badge(text, theme).into_any_element())
            }
        } else if !self.last_query.is_empty() {
            Some(crate::ui::panels::panel_badge(t!("panel.search.matches_zero").into_owned(), theme).into_any_element())
        } else {
            None
        };

        let actions = Button::new("clear-search")
            .ghost()
            .icon(IconName::Eraser)
            .with_size(Size::XSmall)
            .tooltip(t!("panel.common.clear_results").into_owned())
            .disabled(!has_editor || (self.results.is_empty() && self.last_query.is_empty() && self.error_message.is_none() && !self.is_searching))
            .on_click(cx.listener(|this, _, _window, cx| {
                this.clear_results(cx);
            }));

        let action_button = if self.is_searching {
            Button::new("cancel_scan_btn")
                .label(t!("common.cancel").into_owned())
                .danger()
                .with_size(Size::Small)
                .tooltip(t!("panel.search.cancel_tooltip").into_owned())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.cancel_search(cx);
                }))
        } else {
            Button::new("scan_btn")
                .label(t!("panel.search.find_all").into_owned())
                .primary()
                .with_size(Size::Small)
                .disabled(!has_editor || is_query_empty)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.trigger_search(cx);
                }))
        };

        let is_horizontal = self.orientation == crate::core::panel_layout::PanelOrientation::Horizontal;

        let mode_toggles = h_flex()
            .gap_1()
            .items_center()
            .when(!is_horizontal, |el| el.flex_wrap())
            .flex_shrink_0()
            .child(
                if self.mode == SearchMode::Hex {
                    Button::new("mode_hex")
                        .label(t!("panel.search.mode_hex").into_owned())
                        .primary()
                        .with_size(Size::XSmall)
                } else {
                    Button::new("mode_hex")
                        .label(t!("panel.search.mode_hex").into_owned())
                        .ghost()
                        .with_size(Size::XSmall)
                }
                .tooltip(t!("panel.search.mode_hex_tooltip").into_owned())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.set_mode(SearchMode::Hex, window, cx);
                })),
            )
            .child(
                if self.mode == SearchMode::Text {
                    Button::new("mode_text")
                        .label(t!("panel.search.mode_text").into_owned())
                        .primary()
                        .with_size(Size::XSmall)
                } else {
                    Button::new("mode_text")
                        .label(t!("panel.search.mode_text").into_owned())
                        .ghost()
                        .with_size(Size::XSmall)
                }
                .tooltip(t!("panel.search.mode_text_tooltip").into_owned())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.set_mode(SearchMode::Text, window, cx);
                })),
            )
            .when(self.mode == SearchMode::Text, |el| {
                let match_case = !self.flags.case_insensitive;
                let regex_enabled = self.flags.regex;
                el.child(div().w(px(4.0)))
                    .child(
                        if match_case {
                            Button::new("panel_match_case").label("Aa").primary().with_size(Size::XSmall)
                        } else {
                            Button::new("panel_match_case").label("Aa").ghost().with_size(Size::XSmall)
                        }
                        .tooltip(if match_case {
                            t!("panel.search.match_case_on").into_owned()
                        } else {
                            t!("panel.search.match_case_off").into_owned()
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_case_insensitive(cx);
                        })),
                    )
                    .child(
                        if regex_enabled {
                            Button::new("panel_regex").label(".*").primary().with_size(Size::XSmall)
                        } else {
                            Button::new("panel_regex").label(".*").ghost().with_size(Size::XSmall)
                        }
                        .tooltip(t!("panel.search.regex_tooltip").into_owned())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_regex(cx);
                        })),
                    )
            });

        let search_input = div()
            .flex_1()
            .min_w_0()
            .child(Input::new(&self.input).prefix(IconName::Search).cleanable(true).with_size(Size::Small));

        let (header_opt, search_controls): (Option<AnyElement>, AnyElement) = if is_horizontal {
            let bar = h_flex()
                .id("search-horizontal-toolbar")
                .w_full()
                .min_w_0()
                .overflow_hidden()
                .px_2()
                .py_1()
                .gap_1p5()
                .items_center()
                .flex_shrink_0()
                .bg(theme.sidebar)
                .border_b_1()
                .border_color(theme.border)
                .child(mode_toggles)
                .child(search_input)
                .child(div().flex_shrink_0().child(action_button))
                .when_some(badge, |el, b| el.child(div().flex_shrink_0().child(b)))
                .child(div().flex_shrink_0().child(actions))
                .context_menu(|menu, _, cx| crate::ui::panels::build_panel_dock_context_menu(menu, crate::core::panel_layout::PanelId::Search, cx))
                .into_any_element();
            (None, bar)
        } else {
            let header = crate::ui::panels::panel_header_for(
                crate::core::panel_layout::PanelId::Search,
                t!("panel.search.header").into_owned(),
                is_focused,
                theme,
                badge,
                Some(actions.into_any_element()),
            );
            let controls = v_flex()
                .p_2()
                .gap_2()
                .border_b_1()
                .border_color(theme.border)
                .child(mode_toggles)
                .child(h_flex().w_full().gap_1p5().items_center().child(search_input).child(action_button))
                .into_any_element();
            (Some(header), controls)
        };

        let current_state = self.current_content_state(cx);
        let is_stale = !self.is_searching && self.is_results_stale(cx);
        if !is_stale {
            self.dismissed_stale_content_state = None;
        }
        let stale_notice = (is_stale && self.dismissed_stale_content_state != current_state).then(|| {
            let dismissed_state = current_state;
            h_flex()
                .w_full()
                .flex_shrink_0()
                .justify_between()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .bg(theme.secondary)
                .border_b_1()
                .border_color(theme.border)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(theme.warning)
                        .child(t!("panel.search.stale_notice").into_owned()),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap_1()
                        .child(
                            Button::new("rescan-stale-search")
                                .label(t!("panel.search.rescan_btn").into_owned())
                                .ghost()
                                .with_size(Size::XSmall)
                                .disabled(is_query_empty)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.trigger_search(cx);
                                })),
                        )
                        .child(crate::ui::panels::panel_banner_close_button(
                            "dismiss-search-stale-notice",
                            cx.listener(move |this, _, _, cx| {
                                this.dismissed_stale_content_state = dismissed_state;
                                cx.notify();
                            }),
                        )),
                )
        });

        let truncation_notice = (self.is_truncated && !self.truncation_notice_dismissed).then(|| {
            let settings_btn = crate::ui::panels::panel_banner_settings_button(
                "search-truncation-settings",
                t!("panel.common.open_limit_settings_tooltip").into_owned(),
                cx.listener(|_, _, _, cx| {
                    cx.emit(SearchPanelEvent::OpenSettings(
                        crate::ui::views::settings_view::SettingsTarget::SearchMaxResults,
                    ));
                }),
            )
            .into_any_element();
            let close_btn = crate::ui::panels::panel_banner_close_button(
                "dismiss-search-truncation-notice",
                cx.listener(|this, _, _, cx| {
                    this.truncation_notice_dismissed = true;
                    cx.notify();
                }),
            )
            .into_any_element();
            crate::ui::panels::panel_warning_banner(
                t!("panel.search.truncated_notice", max = self.scan_max_results).into_owned(),
                theme,
                Some(settings_btn),
                Some(close_btn),
            )
        });

        let body = if !has_editor {
            crate::ui::panels::panel_empty_state_for(
                self.orientation,
                IconName::Search,
                t!("panel.common.no_active_file").into_owned(),
                Some(t!("panel.search.no_active_file_desc").into_owned()),
                None,
                theme,
            )
            .into_any_element()
        } else if self.is_searching {
            let cancel_btn = Button::new("empty_cancel_scan")
                .label(t!("panel.common.cancel_search").into_owned())
                .ghost()
                .with_size(Size::Small)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.cancel_search(cx);
                }));
            crate::ui::panels::panel_empty_state_for(
                self.orientation,
                IconName::LoaderCircle,
                t!("panel.search.searching_title").into_owned(),
                Some(t!("panel.search.searching_desc").into_owned()),
                Some(cancel_btn.into_any_element()),
                theme,
            )
            .into_any_element()
        } else if let Some(err) = &self.error_message {
            crate::ui::panels::panel_empty_state_for(
                self.orientation,
                IconName::CircleAlert,
                t!("panel.search.invalid_pattern_title").into_owned(),
                Some(crate::ui::i18n::errors::format_search_parse_error(err)),
                None,
                theme,
            )
            .into_any_element()
        } else if self.results.is_empty() {
            let message = if self.last_query.is_empty() {
                t!("panel.search.no_results_initial").into_owned()
            } else {
                t!("panel.search.no_results_not_found").into_owned()
            };
            v_flex()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .children(stale_notice)
                .child(div().flex_1().min_h_0().w_full().child(crate::ui::panels::panel_empty_state_for(
                    self.orientation,
                    IconName::Search,
                    t!("panel.search.no_results_title").into_owned(),
                    Some(message),
                    None,
                    theme,
                )))
                .into_any_element()
        } else {
            v_flex()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .children(stale_notice)
                .children(truncation_notice)
                .child(DataTable::new(&self.table_state).bordered(false))
                .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        this.dismiss_table(&DismissTable, window, cx);
                        cx.stop_propagation();
                    }
                }))
                .into_any_element()
        };

        crate::ui::panels::panel_container(is_focused, theme)
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if !this.focus_handle.contains_focused(window, cx) {
                        this.focus_handle.focus(window, cx);
                    }
                }),
            )
            .on_action(cx.listener(Self::focus_table))
            .on_action(cx.listener(Self::confirm_select))
            .on_action(cx.listener(Self::dismiss_table))
            .on_action(cx.listener(|this, _: &gpui_kit::base::actions::Cancel, window, cx| {
                this.dismiss_table(&DismissTable, window, cx);
            }))
            .on_action(cx.listener(Self::clear_results_action))
            .on_action(cx.listener(Self::copy_address))
            .on_action(cx.listener(Self::copy_value))
            .on_action(cx.listener(Self::copy_text))
            .children(header_opt)
            .child(search_controls)
            .child(body)
    }
}

impl Focusable for SearchPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::format_row_previews;
    use crate::core::encoding::Encoding;
    use crate::core::format::HexCase;

    #[test]
    fn test_format_row_previews_respects_hex_case() {
        let data = b"Hello, World!\x00\x01\x02\x03";
        let (hex_upper, text_upper) = format_row_previews(Some(data), 0, 5, Encoding::Ascii, HexCase::Upper);
        assert_eq!(hex_upper, "48 65 6C 6C 6F");
        assert_eq!(text_upper, "Hello");

        let (hex_lower, text_lower) = format_row_previews(Some(data), 0, 5, Encoding::Ascii, HexCase::Lower);
        assert_eq!(hex_lower, "48 65 6c 6c 6f");
        assert_eq!(text_lower, "Hello");
    }

    #[test]
    fn test_navigation_index_calculations() {
        let results_len = 25;
        // move_up
        let prev_idx = |current: Option<usize>| match current {
            Some(0) | None => results_len - 1,
            Some(idx) => idx - 1,
        };
        assert_eq!(prev_idx(Some(5)), 4);
        assert_eq!(prev_idx(Some(0)), 24);
        assert_eq!(prev_idx(None), 24);

        // move_down
        let next_idx = |current: Option<usize>| match current {
            Some(idx) if idx + 1 < results_len => idx + 1,
            _ => 0,
        };
        assert_eq!(next_idx(Some(5)), 6);
        assert_eq!(next_idx(Some(24)), 0);
        assert_eq!(next_idx(None), 0);

        // page_up & page_down
        let page_size = 10;
        let page_up_idx = |current: usize| current.saturating_sub(page_size);
        let page_down_idx = |current: usize| (current + page_size).min(results_len - 1);
        assert_eq!(page_up_idx(15), 5);
        assert_eq!(page_up_idx(4), 0);
        assert_eq!(page_down_idx(5), 15);
        assert_eq!(page_down_idx(20), 24);
    }

    #[test]
    fn test_search_panel_event_focus_editor() {
        let event = super::SearchPanelEvent::FocusEditor;
        assert_eq!(event, super::SearchPanelEvent::FocusEditor);
        assert_eq!(
            super::SearchPanelEvent::OpenSettings(crate::ui::views::settings_view::SettingsTarget::SearchMaxResults),
            super::SearchPanelEvent::OpenSettings(crate::ui::views::settings_view::SettingsTarget::SearchMaxResults),
        );

        let parent_ctx = gpui_kit::KeyContext::try_from("SearchPanel").unwrap();
        let child_ctx = gpui_kit::KeyContext::try_from("DataTable").unwrap();
        let contexts = vec![parent_ctx, child_ctx];

        let pred_and = gpui_kit::KeyBindingContextPredicate::parse("SearchPanel && DataTable").unwrap();
        assert!(!pred_and.eval(&contexts), "SearchPanel && DataTable should NOT match across separate elements!");

        let pred_desc = gpui_kit::KeyBindingContextPredicate::parse("SearchPanel > DataTable").unwrap();
        assert!(
            pred_desc.eval(&contexts),
            "SearchPanel > DataTable MUST match when DataTable is child of SearchPanel!"
        );
        assert_eq!(
            pred_desc.depth_of(&contexts),
            Some(2),
            "Depth of SearchPanel > DataTable should be 2 (the DataTable depth)"
        );

        let table_only = gpui_kit::KeyBindingContextPredicate::parse("DataTable").unwrap();
        assert_eq!(table_only.depth_of(&contexts), Some(2));
    }

    #[test]
    fn test_find_matching_result_index_variable_lengths() {
        use super::{SearchResultItem, find_matching_result_index};

        let results = [
            SearchResultItem { offset: 0x10, len: 4 },
            SearchResultItem { offset: 0x40, len: 2 },
            SearchResultItem { offset: 0x80, len: 6 },
        ];

        assert_eq!(find_matching_result_index(&[], None, 0x10), None);
        assert_eq!(find_matching_result_index(&results, None, 0x10), Some(0));
        assert_eq!(find_matching_result_index(&results, None, 0x13), Some(0));
        assert_eq!(find_matching_result_index(&results, None, 0x14), None);
        assert_eq!(find_matching_result_index(&results, Some(0x41), 0x80), Some(1));
        assert_eq!(find_matching_result_index(&results, None, 0x42), None);
        assert_eq!(find_matching_result_index(&results, Some(0x20), 0x85), Some(2));
    }

    #[test]
    fn test_text_search_content_state_includes_encoding() {
        use super::content_state_key;
        use crate::core::search::SearchMode;

        let utf8 = content_state_key(1, 100, SearchMode::Text, Encoding::Utf8);
        let utf16 = content_state_key(1, 100, SearchMode::Text, Encoding::Utf16Le);
        assert_ne!(utf8, utf16);

        let hex_utf8 = content_state_key(1, 100, SearchMode::Hex, Encoding::Utf8);
        let hex_utf16 = content_state_key(1, 100, SearchMode::Hex, Encoding::Utf16Le);
        assert_eq!(hex_utf8, hex_utf16);
    }

    #[test]
    fn test_hidden_non_stale_transition_clears_dismissed_stale_state() {
        use super::update_dismissed_stale_state;

        let mut dismissed = Some((2, 100, None));
        let cleared = update_dismissed_stale_state(false, &mut dismissed, false);
        assert!(cleared);
        assert_eq!(dismissed, None);
    }

    #[test]
    fn test_format_row_previews_does_not_bleed_across_sparse_segment_gap() {
        use super::format_row_previews_in_segment;

        let data = [0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF];
        let (hex, _text) = format_row_previews_in_segment(Some(&data), Some(2), 0, 2, Encoding::Ascii, HexCase::Upper);
        assert_eq!(hex, "AA BB");
    }

    #[test]
    fn test_search_state_rejects_stale_launch_generation_after_encoding_change() {
        use crate::core::buffer::Buffer;
        use crate::core::document::Document;
        use crate::core::editor::Editor;
        use crate::core::search::{SearchMode, TextSearchFlags};
        use std::path::PathBuf;
        use std::sync::{Arc, RwLock};

        let doc = Arc::new(RwLock::new(Document::new(PathBuf::from("test.bin"), Buffer::new(b"hello world".to_vec()))));
        let mut editor = Editor::new(doc);
        editor
            .search_state_mut()
            .set_query_mode_and_flags("hello".to_string(), SearchMode::Text, TextSearchFlags::default());
        let launch_gen = editor.search_state.generation;
        editor.set_encoding(Encoding::Utf16Le);
        assert_ne!(editor.search_state.generation, launch_gen);
        editor
            .search_state_mut()
            .set_result_ranges_with_overview(vec![0..5, 6..11], vec![], launch_gen, true);
        assert!(editor.search_state.result_ranges.is_empty());
    }
}
