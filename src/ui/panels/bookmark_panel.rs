use crate::core::bookmark::{BookmarkColor, BookmarkItem};
use crate::core::editor::Editor;
use crate::core::format::{HexCase, format_size_friendly};
use crate::settings::appearance::Appearance;
use crate::settings::language::Language;
use crate::ui::color::BookmarkColorExt;
use crate::ui::i18n::labels::bookmark_color_name;
use crate::ui::icon::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{self, Input, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Disableable, Sizable, Size, StyledExt, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;

actions!(
    bookmark_panel,
    [
        MoveUp,
        MoveDown,
        MoveTop,
        MoveBottom,
        PageUp,
        PageDown,
        SelectCurrent,
        EditComment,
        CancelEdit,
        SaveEdit,
        DeleteSelected,
        Dismiss
    ]
);

const CONTEXT: &str = "BookmarkPanel";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", Dismiss, Some("BookmarkPanel && !CommentEdit && !Input")),
        KeyBinding::new("up", MoveUp, Some("BookmarkPanel && !CommentEdit && !Input")),
        KeyBinding::new("down", MoveDown, Some("BookmarkPanel && !CommentEdit && !Input")),
        KeyBinding::new("k", MoveUp, Some("BookmarkPanel && !CommentEdit && !Input")),
        KeyBinding::new("j", MoveDown, Some("BookmarkPanel && !CommentEdit && !Input")),
        KeyBinding::new("home", MoveTop, Some("BookmarkPanel && !CommentEdit && !Input")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-home", MoveTop, Some("BookmarkPanel && !CommentEdit && !Input")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-home", MoveTop, Some("BookmarkPanel && !CommentEdit && !Input")),
        KeyBinding::new("end", MoveBottom, Some("BookmarkPanel && !CommentEdit && !Input")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-end", MoveBottom, Some("BookmarkPanel && !CommentEdit && !Input")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-end", MoveBottom, Some("BookmarkPanel && !CommentEdit && !Input")),
        KeyBinding::new("pageup", PageUp, Some("BookmarkPanel && !CommentEdit && !Input")),
        KeyBinding::new("pagedown", PageDown, Some("BookmarkPanel && !CommentEdit && !Input")),
        KeyBinding::new("f2", EditComment, Some("BookmarkPanel && !CommentEdit && !Input")),
        KeyBinding::new("enter", SelectCurrent, Some("BookmarkPanel && !CommentEdit && !Input")),
        KeyBinding::new("backspace", DeleteSelected, Some("BookmarkPanel && !CommentEdit && !Input")),
        KeyBinding::new("delete", DeleteSelected, Some("BookmarkPanel && !CommentEdit && !Input")),
        KeyBinding::new("escape", CancelEdit, Some("CommentEdit")),
        KeyBinding::new("enter", SaveEdit, Some("CommentEdit")),
    ]);
}

#[allow(dead_code)]
pub enum BookmarkPanelEvent {
    NavigateTo { offset: usize, size: usize },
    Export,
    Import,
}

/// Formats a bookmark's physical address respecting `HexCase`.
pub(crate) fn format_bookmark_address(address: usize, hex_case: HexCase) -> String {
    hex_case.format_prefixed_pad(address, 8)
}

/// Formats a bookmark's byte size compactly.
fn format_bookmark_size(size: usize) -> String {
    if size < 1024 { format!("{size} B") } else { format_size_friendly(size) }
}

/// Returns the next bookmark ID to select after deleting `deleted_id` from `ids`.
pub(crate) fn next_selection_after_delete(ids: &[&str], deleted_id: &str) -> Option<String> {
    let idx = ids.iter().position(|&id| id == deleted_id)?;
    if idx + 1 < ids.len() {
        Some(ids[idx + 1].to_string())
    } else if idx > 0 {
        Some(ids[idx - 1].to_string())
    } else {
        None
    }
}

/// Returns `true` if a bookmark matches the case-insensitive filter query by comment, color name, or address.
pub(crate) fn bookmark_matches_filter(item: &BookmarkItem, formatted_address: &str, filter: &str) -> bool {
    let query = filter.trim();
    if query.is_empty() {
        return true;
    }
    let query_lower = query.to_lowercase();
    item.comment.to_lowercase().contains(&query_lower)
        || item.color.name().to_lowercase().contains(&query_lower)
        || bookmark_color_name(item.color).to_lowercase().contains(&query_lower)
        || formatted_address.to_lowercase().contains(&query_lower)
}

pub struct BookmarkPanel {
    pub editor: Option<Entity<Editor>>,
    pub focus_handle: FocusHandle,
    pub selected_id: Option<String>,
    pub editing_id: Option<String>,
    pub comment_input: Entity<InputState>,
    filter_input: Entity<InputState>,
    scroll_handle: ScrollHandle,
    pub color_picker_id: Option<String>,
    last_bookmark_version: Option<u64>,
    is_panel_active: bool,
    orientation: crate::core::panel_layout::PanelOrientation,
    needs_editor_sync: bool,
    _editor_subscription: Option<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<BookmarkPanelEvent> for BookmarkPanel {}

impl BookmarkPanel {
    pub fn new(editor: Option<Entity<Editor>>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let comment_input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("panel.bookmark.comment_placeholder").into_owned()));
        let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("panel.bookmark.filter_placeholder").into_owned()));

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(&comment_input, window, |this, _, event: &input::InputEvent, window, cx| {
            if let input::InputEvent::PressEnter { .. } = event {
                this.save_editing_comment(window, cx);
            }
        }));
        subscriptions.push(
            cx.subscribe_in(&filter_input, window, |this, _, event: &input::InputEvent, _window, cx| match event {
                input::InputEvent::Change => {
                    if this.editing_id.is_some() {
                        let visible = this.filtered_bookmarks(cx);
                        let visible_ids: Vec<&str> = visible.iter().map(|b| b.id.as_str()).collect();
                        if should_cancel_editing(this.editing_id.as_deref(), this.is_panel_active, &visible_ids) {
                            this.editing_id = None;
                        }
                    }
                    cx.notify();
                }
                input::InputEvent::Focus | input::InputEvent::Blur => {
                    cx.notify();
                }
                _ => {}
            }),
        );
        subscriptions.push(cx.observe_global::<HexCase>(|this, cx| {
            if this.is_panel_active {
                cx.notify();
            }
        }));
        subscriptions.push(cx.observe_global::<Appearance>(|this, cx| {
            if this.is_panel_active {
                cx.notify();
            }
        }));
        subscriptions.push(cx.observe_global_in::<Language>(window, |this, window, cx| {
            this.comment_input.update(cx, |input, cx| {
                input.set_placeholder(t!("panel.bookmark.comment_placeholder").into_owned(), window, cx);
            });
            this.filter_input.update(cx, |input, cx| {
                input.set_placeholder(t!("panel.bookmark.filter_placeholder").into_owned(), window, cx);
            });
            cx.notify();
        }));

        let mut this = Self {
            editor: None,
            focus_handle,
            selected_id: None,
            editing_id: None,
            comment_input,
            filter_input,
            scroll_handle: ScrollHandle::new(),
            color_picker_id: None,
            last_bookmark_version: None,
            is_panel_active: true,
            orientation: crate::core::panel_layout::PanelOrientation::Vertical,
            needs_editor_sync: false,
            _editor_subscription: None,
            _subscriptions: subscriptions,
        };

        this.set_editor(editor, cx);
        this
    }

    /// Controls whether editor updates sync bookmark selection eagerly or defer until activated.
    pub fn set_panel_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.is_panel_active == active {
            return;
        }
        self.is_panel_active = active;
        if !active && should_cancel_editing(self.editing_id.as_deref(), false, &[]) {
            self.editing_id = None;
            cx.notify();
        } else if active && self.needs_editor_sync {
            self.needs_editor_sync = false;
            if let Some(editor) = self.editor.clone() {
                self.sync_from_editor(&editor, cx);
            }
            cx.notify();
        }
    }

    pub fn set_orientation(&mut self, orientation: crate::core::panel_layout::PanelOrientation, cx: &mut Context<Self>) {
        if self.orientation != orientation {
            self.orientation = orientation;
            cx.notify();
        }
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
        self.selected_id = None;
        self.editing_id = None;
        self.color_picker_id = None;
        self.last_bookmark_version = None;

        if let Some(ed) = &editor {
            self._editor_subscription = Some(cx.observe(ed, |this, editor, cx| {
                if !this.is_panel_active {
                    this.needs_editor_sync = true;
                    return;
                }
                if this.sync_from_editor(&editor, cx) {
                    cx.notify();
                }
            }));
            if self.is_panel_active {
                self.sync_from_editor(ed, cx);
            }
        }
        if self.is_panel_active {
            self.needs_editor_sync = false;
            cx.notify();
        } else {
            self.needs_editor_sync = true;
        }
    }

    fn sync_from_editor(&mut self, editor: &Entity<Editor>, cx: &mut Context<Self>) -> bool {
        let version = editor.read(cx).bookmarks().version();
        let version_changed = self.last_bookmark_version != Some(version);
        self.last_bookmark_version = Some(version);
        let selection_changed = self.sync_selected_from_cursor(editor, cx);
        version_changed || selection_changed
    }

    fn sync_selected_from_cursor(&mut self, editor: &Entity<Editor>, cx: &mut Context<Self>) -> bool {
        if self.editing_id.is_some() {
            return false;
        }
        let ed = editor.read(cx);
        let cursor_offset = ed.cursor.offset;
        let bookmarks = ed.bookmarks();

        let new_id = resolve_bookmark_selection_at_cursor(bookmarks.items(), self.selected_id.as_deref(), cursor_offset);
        if self.selected_id.as_deref() != new_id {
            self.selected_id = new_id.map(str::to_owned);
            true
        } else {
            false
        }
    }

    fn filtered_bookmarks(&self, cx: &App) -> Vec<BookmarkItem> {
        let Some(ed) = &self.editor else {
            return Vec::new();
        };
        let filter = self.filter_input.read(cx).value().to_string();
        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
        let editor = ed.read(cx);
        let address_map = editor.document.read().ok().map(|d| d.address_map.clone()).unwrap_or_default();
        let all = editor.bookmarks().snapshot();
        if filter.trim().is_empty() {
            return all;
        }
        all.into_iter()
            .filter(|item| {
                let addr_str = format_bookmark_address(address_map.offset_to_address(item.offset), hex_case);
                bookmark_matches_filter(item, &addr_str, &filter)
            })
            .collect()
    }

    fn add_bookmark_from_selection(&mut self, cx: &mut Context<Self>) {
        let Some(editor_entity) = &self.editor else { return };
        let (range, _) = {
            let editor = editor_entity.read(cx);
            if let Some(r) = editor.selected_range_or_cursor() {
                (r, editor.total_size())
            } else {
                return;
            }
        };

        let new_item = BookmarkItem::new(range.start, range.len(), BookmarkColor::Yellow, "");
        let mut actual_id = String::new();

        editor_entity.update(cx, |editor, cx| {
            actual_id = editor.bookmarks_mut().add(new_item);
            cx.notify();
        });
        self.notify_document_changed(cx);

        if !actual_id.is_empty() {
            self.selected_id = Some(actual_id);
        }
        cx.notify();
    }

    fn start_editing_comment(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let current_comment = self
            .editor
            .as_ref()
            .and_then(|ed| {
                let editor = ed.read(cx);
                editor.bookmarks().by_id(&id).map(|h| h.comment)
            })
            .unwrap_or_default();

        self.editing_id = Some(id.clone());
        self.selected_id = Some(id);
        self.color_picker_id = None;

        self.comment_input.update(cx, |input, cx| {
            input.set_value(current_comment, window, cx);
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        cx.notify();
    }

    fn notify_document_changed(&self, cx: &mut App) {
        let path = self
            .editor
            .as_ref()
            .and_then(|ed| ed.read(cx).document.read().ok().map(|d| d.path().to_path_buf()));
        if let Some(path) = path {
            let service = crate::app_state::AppState::global(cx).document_service.clone();
            service.notify_document_changed(&path, cx);
        }
    }

    fn save_editing_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing_id) = self.editing_id.take() else { return };
        let new_comment = self.comment_input.read(cx).value().to_string();

        if let Some(ed) = &self.editor {
            ed.update(cx, |editor, cx| {
                editor.bookmarks_mut().update_comment(&editing_id, new_comment);
                cx.notify();
            });
            self.notify_document_changed(cx);
        }
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn cancel_editing_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing_id = None;
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn set_bookmark_color(&mut self, id: &str, color: BookmarkColor, cx: &mut Context<Self>) {
        if let Some(ed) = &self.editor {
            ed.update(cx, |editor, cx| {
                editor.bookmarks_mut().update_color(id, color);
                cx.notify();
            });
            self.notify_document_changed(cx);
        }
        self.color_picker_id = None;
        cx.notify();
    }

    fn delete_bookmark(&mut self, id: &str, cx: &mut Context<Self>) {
        let next_selection = if self.selected_id.as_deref() == Some(id) {
            let current = self.filtered_bookmarks(cx);
            let ids: Vec<&str> = current.iter().map(|b| b.id.as_str()).collect();
            next_selection_after_delete(&ids, id)
        } else {
            self.selected_id.clone()
        };

        if let Some(ed) = &self.editor {
            ed.update(cx, |editor, cx| {
                editor.bookmarks_mut().remove_by_id(id);
                cx.notify();
            });
            self.notify_document_changed(cx);
        }
        self.selected_id = next_selection;
        if self.editing_id.as_deref() == Some(id) {
            self.editing_id = None;
        }
        if self.color_picker_id.as_deref() == Some(id) {
            self.color_picker_id = None;
        }
        cx.notify();
    }

    fn clear_all_bookmarks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor_entity) = &self.editor else { return };
        let count = editor_entity.read(cx).bookmarks().items().len();
        if count == 0 {
            return;
        }

        let title = t!("panel.bookmark.clear_all_title");
        let detail = if count == 1 {
            t!("panel.bookmark.clear_all_detail_one", count = count)
        } else {
            t!("panel.bookmark.clear_all_detail_other", count = count)
        };
        let clear_label = t!("panel.bookmark.clear_all_btn");
        let cancel_label = t!("common.cancel");
        let prompt = window.prompt(PromptLevel::Warning, &title, Some(&detail), &[cancel_label.as_ref(), clear_label.as_ref()], cx);

        let editor_entity = editor_entity.clone();
        let cleared_editor_id = editor_entity.entity_id();
        let doc_path = editor_entity.read(cx).document.read().ok().map(|d| d.path().to_path_buf());
        cx.spawn_in(window, async move |this, window| {
            if let Ok(1) = prompt.await {
                window
                    .update(|_, cx| {
                        editor_entity.update(cx, |editor, cx| {
                            editor.bookmarks_mut().clear_all();
                            cx.notify();
                        });
                        if let Some(ref path) = doc_path {
                            let service = crate::app_state::AppState::global(cx).document_service.clone();
                            service.notify_document_changed(path, cx);
                        }
                        let _ = this.update(cx, |panel, cx| {
                            if should_reset_panel_after_clear(panel.editor.as_ref().map(Entity::entity_id), cleared_editor_id) {
                                panel.selected_id = None;
                                panel.editing_id = None;
                                panel.color_picker_id = None;
                                cx.notify();
                            }
                        });
                    })
                    .ok();
            }
        })
        .detach();
    }

    fn navigate_to_bookmark(&mut self, offset: usize, size: usize, cx: &mut Context<Self>) {
        if let Some(ed) = &self.editor {
            ed.update(cx, |editor, cx| {
                if size > 0 {
                    editor.set_selection_range(offset..offset.saturating_add(size));
                } else {
                    editor.set_cursor_offset(offset);
                }
                cx.notify();
            });
        }
        cx.emit(BookmarkPanelEvent::NavigateTo { offset, size });
        cx.notify();
    }

    fn navigate_list(&mut self, target_index: impl FnOnce(Option<usize>, usize) -> usize, cx: &mut Context<Self>) {
        if self.editing_id.is_some() {
            return;
        }
        let bookmarks = self.filtered_bookmarks(cx);
        if bookmarks.is_empty() {
            return;
        }
        let curr_idx = self.selected_id.as_ref().and_then(|id| bookmarks.iter().position(|h| &h.id == id));
        let next_idx = target_index(curr_idx, bookmarks.len()).min(bookmarks.len() - 1);
        let target_item = &bookmarks[next_idx];
        self.selected_id = Some(target_item.id.clone());
        self.color_picker_id = None;
        let scroll_idx = if self.orientation == crate::core::panel_layout::PanelOrientation::Horizontal {
            next_idx / 2
        } else {
            next_idx
        };
        self.scroll_handle.scroll_to_item(scroll_idx);
        self.navigate_to_bookmark(target_item.offset, target_item.size, cx);
    }

    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing_id.is_none() {
            window.dispatch_action(Box::new(crate::actions::FocusHexView), cx);
        }
    }

    fn move_up(&mut self, _: &MoveUp, _window: &mut Window, cx: &mut Context<Self>) {
        self.navigate_list(|curr, _| curr.map_or(0, |i| i.saturating_sub(1)), cx);
    }

    fn move_down(&mut self, _: &MoveDown, _window: &mut Window, cx: &mut Context<Self>) {
        self.navigate_list(|curr, len| curr.map_or(0, |i| (i + 1).min(len - 1)), cx);
    }

    fn move_top(&mut self, _: &MoveTop, _window: &mut Window, cx: &mut Context<Self>) {
        self.navigate_list(|_, _| 0, cx);
    }

    fn move_bottom(&mut self, _: &MoveBottom, _window: &mut Window, cx: &mut Context<Self>) {
        self.navigate_list(|_, len| len.saturating_sub(1), cx);
    }

    fn page_up(&mut self, _: &PageUp, _window: &mut Window, cx: &mut Context<Self>) {
        self.navigate_list(|curr, _| curr.unwrap_or(0).saturating_sub(10), cx);
    }

    fn page_down(&mut self, _: &PageDown, _window: &mut Window, cx: &mut Context<Self>) {
        self.navigate_list(|curr, len| (curr.unwrap_or(0) + 10).min(len - 1), cx);
    }

    fn select_current(&mut self, _: &SelectCurrent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.editing_id.is_some() {
            return;
        }
        let bookmarks = self.filtered_bookmarks(cx);
        if let Some(item) = self.selected_id.as_ref().and_then(|id| bookmarks.iter().find(|h| &h.id == id)) {
            self.navigate_to_bookmark(item.offset, item.size, cx);
        } else if let Some(first) = bookmarks.first() {
            self.selected_id = Some(first.id.clone());
            self.navigate_to_bookmark(first.offset, first.size, cx);
        }
    }

    fn edit_comment(&mut self, _: &EditComment, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing_id.is_some() {
            return;
        }
        let visible = self.filtered_bookmarks(cx);
        let visible_ids: Vec<&str> = visible.iter().map(|b| b.id.as_str()).collect();
        if let Some(id) = resolve_visible_selected_id(self.selected_id.as_deref(), &visible_ids).map(str::to_string) {
            self.start_editing_comment(id, window, cx);
        }
    }

    fn delete_selected(&mut self, _: &DeleteSelected, _window: &mut Window, cx: &mut Context<Self>) {
        if self.editing_id.is_some() {
            return;
        }
        let visible = self.filtered_bookmarks(cx);
        let visible_ids: Vec<&str> = visible.iter().map(|b| b.id.as_str()).collect();
        if let Some(id) = resolve_visible_selected_id(self.selected_id.as_deref(), &visible_ids).map(str::to_string) {
            self.delete_bookmark(&id, cx);
        }
    }
}

impl Focusable for BookmarkPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for BookmarkPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
        let is_comment_focused = self.comment_input.read(cx).focus_handle(cx).is_focused(window);
        let is_filter_focused = self.filter_input.read(cx).focus_handle(cx).is_focused(window);
        let is_focused = self.focus_handle.is_focused(window) || is_comment_focused || is_filter_focused;
        let filter_query = self.filter_input.read(cx).value().to_string();
        let is_filtering = !filter_query.trim().is_empty();

        let (all_bookmarks, has_editor, address_map, all_visibility) = if let Some(ed) = &self.editor {
            let editor = ed.read(cx);
            let address_map = editor.document.read().ok().map(|d| d.address_map.clone()).unwrap_or_default();
            let bms = editor.bookmarks().snapshot();
            let visibility: Vec<bool> = bms.iter().map(|item| editor.bookmarks().is_item_hidden(item)).collect();
            (bms, true, address_map, visibility)
        } else {
            (Vec::new(), false, crate::core::address_map::AddressMap::default(), Vec::new())
        };

        let total_count = all_bookmarks.len();
        let visible_bookmarks: Vec<(&BookmarkItem, bool)> = all_bookmarks
            .iter()
            .zip(all_visibility.iter().copied())
            .filter(|(item, _)| {
                if !is_filtering {
                    return true;
                }
                let addr_str = format_bookmark_address(address_map.offset_to_address(item.offset), hex_case);
                bookmark_matches_filter(item, &addr_str, &filter_query)
            })
            .collect();

        let is_horizontal = self.orientation == crate::core::panel_layout::PanelOrientation::Horizontal;
        let badge_text = if is_filtering && total_count > 0 {
            format!("{}/{}", visible_bookmarks.len(), total_count)
        } else {
            total_count.to_string()
        };
        let badge = crate::ui::panels::panel_badge(badge_text, &theme).into_any_element();

        let action_items = vec![
            Button::new("add-bm")
                .ghost()
                .icon(IconName::BookmarkPlus)
                .with_size(Size::XSmall)
                .tooltip(t!("panel.bookmark.add_tooltip").into_owned())
                .disabled(!has_editor)
                .on_click(cx.listener(|this, _, _window, cx| {
                    this.add_bookmark_from_selection(cx);
                }))
                .into_any_element(),
            Button::new("import-bm")
                .ghost()
                .icon(IconName::Import)
                .with_size(Size::XSmall)
                .tooltip(t!("panel.bookmark.import_tooltip").into_owned())
                .disabled(!has_editor)
                .on_click(cx.listener(|_, _, _window, cx| {
                    cx.emit(BookmarkPanelEvent::Import);
                }))
                .into_any_element(),
            Button::new("export-bm")
                .ghost()
                .icon(IconName::HardDriveDownload)
                .with_size(Size::XSmall)
                .tooltip(t!("panel.bookmark.export_tooltip").into_owned())
                .disabled(!has_editor || total_count == 0)
                .on_click(cx.listener(|_, _, _window, cx| {
                    cx.emit(BookmarkPanelEvent::Export);
                }))
                .into_any_element(),
            Button::new("clear-bm")
                .ghost()
                .icon(IconName::Eraser)
                .with_size(Size::XSmall)
                .tooltip(t!("panel.bookmark.clear_tooltip").into_owned())
                .disabled(!has_editor || total_count == 0)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.clear_all_bookmarks(window, cx);
                }))
                .into_any_element(),
        ];

        let mut rail_actions_opt: Option<Vec<AnyElement>> = None;
        let mut badge_for_bar: Option<AnyElement> = None;
        let header = if is_horizontal {
            rail_actions_opt = Some(action_items);
            badge_for_bar = Some(badge);
            None
        } else {
            let actions = h_flex().items_center().gap_1().children(action_items).into_any_element();
            Some(crate::ui::panels::panel_header_for(
                crate::core::panel_layout::PanelId::Bookmarks,
                t!("panel.bookmark.header").into_owned(),
                is_focused,
                &theme,
                Some(badge),
                Some(actions),
            ))
        };

        let filter_toolbar: Option<AnyElement> = if !has_editor || all_bookmarks.is_empty() {
            None
        } else {
            let mut chips_row = h_flex().flex_1().min_w_0().items_center().gap_1().flex_wrap();

            for &preset_color in BookmarkColor::ALL_PRESETS {
                let color_count = all_bookmarks.iter().filter(|b| b.color == preset_color).count();
                if color_count == 0 {
                    continue;
                }
                let is_color_hidden = self
                    .editor
                    .as_ref()
                    .map(|ed| ed.read(cx).bookmarks().is_color_hidden(preset_color))
                    .unwrap_or(false);
                let badge_hsla = preset_color.to_badge_hsla();
                let color_label = bookmark_color_name(preset_color);

                let chip = Button::new(SharedString::from(format!("filter-bm-{}", preset_color.name())))
                    .ghost()
                    .with_size(Size::XSmall)
                    .tooltip(if is_color_hidden {
                        t!("panel.bookmark.expand_color_tooltip", color = color_label).into_owned()
                    } else {
                        t!("panel.bookmark.fold_color_tooltip", color = color_label).into_owned()
                    })
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        if let Some(ed) = &this.editor {
                            ed.update(cx, |editor, cx| {
                                editor.bookmarks_mut().toggle_color(preset_color);
                                cx.notify();
                            });
                            this.notify_document_changed(cx);
                            cx.notify();
                        }
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .w(px(8.0))
                                    .h(px(8.0))
                                    .rounded_full()
                                    .bg(if is_color_hidden { badge_hsla.opacity(0.35) } else { badge_hsla }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .when(is_color_hidden, |el| el.line_through().text_color(theme.muted_foreground))
                                    .when(!is_color_hidden, |el| el.text_color(theme.foreground))
                                    .child(color_count.to_string()),
                            ),
                    );

                chips_row = chips_row.child(chip);
            }

            let is_hide_unbookmarked = self.editor.as_ref().map(|ed| ed.read(cx).bookmarks().is_hide_unbookmarked()).unwrap_or(false);

            let filter_actions = h_flex()
                .flex_shrink_0()
                .items_center()
                .gap_0p5()
                .child({
                    let btn = Button::new("toggle-hide-unbookmarked")
                        .icon(IconName::Bookmark)
                        .with_size(Size::XSmall)
                        .tooltip(if is_hide_unbookmarked {
                            t!("panel.bookmark.show_all_data_tooltip").into_owned()
                        } else {
                            t!("panel.bookmark.show_only_bookmarked_tooltip").into_owned()
                        })
                        .on_click(cx.listener(|this, _, _window, cx| {
                            if let Some(ed) = &this.editor {
                                ed.update(cx, |editor, cx| {
                                    editor.bookmarks_mut().toggle_hide_unbookmarked();
                                    cx.notify();
                                });
                                this.notify_document_changed(cx);
                                cx.notify();
                            }
                        }));
                    if is_hide_unbookmarked { btn.primary() } else { btn.ghost() }
                })
                .child(
                    Button::new("expand-all-bm")
                        .ghost()
                        .icon(IconName::Eye)
                        .with_size(Size::XSmall)
                        .tooltip(t!("panel.bookmark.expand_all_tooltip").into_owned())
                        .on_click(cx.listener(|this, _, _window, cx| {
                            if let Some(ed) = &this.editor {
                                ed.update(cx, |editor, cx| {
                                    editor.bookmarks_mut().show_all();
                                    cx.notify();
                                });
                                this.notify_document_changed(cx);
                                cx.notify();
                            }
                        })),
                )
                .child(
                    Button::new("fold-all-bm")
                        .ghost()
                        .icon(IconName::EyeOff)
                        .with_size(Size::XSmall)
                        .tooltip(t!("panel.bookmark.fold_all_tooltip").into_owned())
                        .on_click(cx.listener(|this, _, _window, cx| {
                            if let Some(ed) = &this.editor {
                                ed.update(cx, |editor, cx| {
                                    editor.bookmarks_mut().hide_all();
                                    cx.notify();
                                });
                                this.notify_document_changed(cx);
                                cx.notify();
                            }
                        })),
                );

            if is_horizontal {
                Some(
                    h_flex()
                        .w_full()
                        .flex_shrink_0()
                        .flex_wrap()
                        .gap_x_2()
                        .gap_y_1()
                        .px_2()
                        .py_1()
                        .items_center()
                        .bg(theme.secondary.opacity(0.65))
                        .border_b_1()
                        .border_color(theme.border)
                        .child(
                            div()
                                .w(px(200.0))
                                .min_w(px(120.0))
                                .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                    if event.keystroke.key == "escape" {
                                        this.focus_handle.focus(window, cx);
                                        cx.stop_propagation();
                                    }
                                }))
                                .child(Input::new(&self.filter_input).xsmall().cleanable(true)),
                        )
                        .child(chips_row)
                        .child(filter_actions)
                        .when_some(badge_for_bar, |el, b| el.child(div().flex_shrink_0().child(b)))
                        .into_any_element(),
                )
            } else {
                Some(
                    v_flex()
                        .w_full()
                        .flex_shrink_0()
                        .gap_1p5()
                        .px_2()
                        .py_1p5()
                        .bg(theme.secondary.opacity(0.65))
                        .border_b_1()
                        .border_color(theme.border)
                        .child(
                            div()
                                .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                    if event.keystroke.key == "escape" {
                                        this.focus_handle.focus(window, cx);
                                        cx.stop_propagation();
                                    }
                                }))
                                .child(Input::new(&self.filter_input).small().cleanable(true)),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .gap_1()
                                .child(chips_row)
                                .child(filter_actions),
                        )
                        .into_any_element(),
                )
            }
        };

        // Content body
        let body = if !has_editor {
            crate::ui::panels::panel_empty_state_for(
                self.orientation,
                IconName::Bookmark,
                t!("panel.common.no_active_file").into_owned(),
                Some(t!("panel.bookmark.no_active_file_desc").into_owned()),
                None,
                &theme,
            )
            .into_any_element()
        } else if all_bookmarks.is_empty() {
            crate::ui::panels::panel_empty_state_for(
                self.orientation,
                IconName::Bookmark,
                t!("panel.bookmark.empty_title").into_owned(),
                Some(t!("panel.bookmark.empty_desc").into_owned()),
                None,
                &theme,
            )
            .into_any_element()
        } else if visible_bookmarks.is_empty() {
            crate::ui::panels::panel_empty_state_for(
                self.orientation,
                IconName::Search,
                t!("panel.bookmark.no_match_title").into_owned(),
                Some(t!("panel.bookmark.no_match_desc").into_owned()),
                None,
                &theme,
            )
            .into_any_element()
        } else {
            let mut list = v_flex()
                .id("bookmarks-scroll")
                .flex_1()
                .w_full()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.scroll_handle)
                .gap_1()
                .p_1();

            if is_horizontal {
                for pair in visible_bookmarks.chunks(2) {
                    let mut row = h_flex().w_full().items_start().gap_1p5();
                    for &(item, is_hidden) in pair {
                        row = row.child(div().flex_1().min_w_0().child(self.render_bookmark_item(
                            item,
                            &theme,
                            &address_map,
                            hex_case,
                            is_hidden,
                            is_focused,
                            window,
                            cx,
                        )));
                    }
                    if pair.len() == 1 {
                        row = row.child(div().flex_1().min_w_0());
                    }
                    list = list.child(row);
                }
            } else {
                for (item, is_hidden) in visible_bookmarks {
                    list = list.child(self.render_bookmark_item(item, &theme, &address_map, hex_case, is_hidden, is_focused, window, cx));
                }
            }

            list.into_any_element()
        };

        let root = crate::ui::panels::panel_container(is_focused, &theme)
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
            .on_action(cx.listener(Self::move_up))
            .on_action(cx.listener(Self::move_down))
            .on_action(cx.listener(Self::move_top))
            .on_action(cx.listener(Self::move_bottom))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::select_current))
            .on_action(cx.listener(Self::edit_comment))
            .on_action(cx.listener(Self::delete_selected))
            .on_action(cx.listener(Self::dismiss));

        if is_horizontal {
            let main_col = v_flex()
                .flex_1()
                .w_full()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .children(filter_toolbar)
                .child(body);
            root.child(crate::ui::panels::panel_with_action_rail(
                crate::core::panel_layout::PanelId::Bookmarks,
                &theme,
                main_col,
                rail_actions_opt.unwrap_or_default(),
            ))
        } else {
            root.children(header).children(filter_toolbar).child(body)
        }
    }
}

impl BookmarkPanel {
    #[allow(clippy::too_many_arguments)]
    fn render_bookmark_item(
        &self,
        item: &BookmarkItem,
        theme: &gpui_kit::component::Theme,
        address_map: &crate::core::address_map::AddressMap,
        hex_case: HexCase,
        is_item_hidden: bool,
        is_focused: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let item_id = item.id.clone();
        let is_selected = self.selected_id.as_deref() == Some(&item_id);
        let is_editing = self.editing_id.as_deref() == Some(&item_id);
        let show_color_picker = self.color_picker_id.as_deref() == Some(&item_id);

        let offset = item.offset;
        let size = item.size;
        let badge_color = item.color.to_badge_hsla();
        let formatted_addr = format_bookmark_address(address_map.offset_to_address(item.offset), hex_case);
        let formatted_size = format_bookmark_size(item.size);

        let item_id_edit = item_id.clone();
        let item_id_del = item_id.clone();
        let item_id_color = item_id.clone();
        let item_id_select = item_id.clone();
        let item_id_nav = item_id.clone();
        let item_id_vis = item_id.clone();

        let bg_color = if is_selected {
            crate::theme::selection_background(theme.selection, is_focused)
        } else {
            theme.sidebar
        };

        let mut row_container = v_flex()
            .w_full()
            .rounded_md()
            .border_1()
            .border_color(if is_selected { theme.list_active_border } else { theme.border })
            .bg(bg_color)
            .when(is_item_hidden && !is_selected, |el| el.opacity(0.72))
            .p_2()
            .gap_1p5();

        // 1. Header row: Color Dot + Offset + Size + Action Buttons
        let font_family = cx.global::<Appearance>().font_family.clone();
        let change_color_tooltip = t!("panel.bookmark.change_color_tooltip").into_owned();
        let header_row = h_flex()
            .w_full()
            .min_w_0()
            .justify_between()
            .items_center()
            .gap_1()
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id(SharedString::from(format!("color-badge-{}", item_id)))
                            .w(px(12.0))
                            .h(px(12.0))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(badge_color)
                            .cursor_pointer()
                            .tooltip(move |_window, cx| cx.new(|_| Tooltip::new(change_color_tooltip.clone())).into())
                            .on_click(cx.listener({
                                let item_id = item_id_color.clone();
                                move |this, _, _window, cx| {
                                    if this.color_picker_id.as_deref() == Some(&item_id) {
                                        this.color_picker_id = None;
                                    } else {
                                        this.color_picker_id = Some(item_id.clone());
                                    }
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        h_flex()
                            .id(SharedString::from(format!("nav-link-{}", item_id)))
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_1p5()
                            .cursor_pointer()
                            .on_click(cx.listener({
                                let item_id = item_id_select.clone();
                                move |this, _, window, cx| {
                                    this.focus_handle.focus(window, cx);
                                    this.selected_id = Some(item_id.clone());
                                    this.navigate_to_bookmark(offset, size, cx);
                                }
                            }))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(font_family.clone())
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(if is_item_hidden { theme.muted_foreground } else { theme.foreground })
                                    .child(formatted_addr),
                            )
                            .child(
                                div()
                                    .px_1()
                                    .py_0p5()
                                    .flex_shrink_0()
                                    .rounded_sm()
                                    .bg(theme.secondary)
                                    .text_xs()
                                    .font_family(font_family)
                                    .text_color(theme.muted_foreground)
                                    .child(formatted_size),
                            )
                            .when(is_item_hidden, |el| {
                                el.child(
                                    div()
                                        .px_1()
                                        .py_0p5()
                                        .flex_shrink_0()
                                        .rounded_sm()
                                        .bg(theme.muted)
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(t!("panel.bookmark.folded_badge").into_owned()),
                                )
                            }),
                    ),
            )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_0p5()
                    .child(
                        Button::new(SharedString::from(format!("vis-{}", item_id)))
                            .ghost()
                            .icon(if is_item_hidden { IconName::EyeOff } else { IconName::Eye })
                            .with_size(Size::XSmall)
                            .tooltip(if is_item_hidden {
                                t!("panel.bookmark.expand_item_tooltip").into_owned()
                            } else {
                                t!("panel.bookmark.fold_item_tooltip").into_owned()
                            })
                            .on_click(cx.listener({
                                let item_id = item_id_vis.clone();
                                move |this, _, _window, cx| {
                                    if let Some(ed) = &this.editor {
                                        ed.update(cx, |editor, cx| {
                                            editor.bookmarks_mut().toggle_item_visibility(&item_id);
                                            cx.notify();
                                        });
                                        this.notify_document_changed(cx);
                                        cx.notify();
                                    }
                                }
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("nav-{}", item_id)))
                            .ghost()
                            .icon(IconName::Binoculars)
                            .with_size(Size::XSmall)
                            .tooltip(t!("panel.bookmark.goto_address_tooltip").into_owned())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.focus_handle.focus(window, cx);
                                this.selected_id = Some(item_id_nav.clone());
                                this.navigate_to_bookmark(offset, size, cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("edit-{}", item_id)))
                            .ghost()
                            .icon(IconName::PenLine)
                            .with_size(Size::XSmall)
                            .tooltip(t!("panel.bookmark.edit_comment_tooltip").into_owned())
                            .on_click(cx.listener({
                                let item_id = item_id_edit.clone();
                                move |this, _, window, cx| {
                                    this.start_editing_comment(item_id.clone(), window, cx);
                                }
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("del-{}", item_id)))
                            .ghost()
                            .icon(IconName::BookmarkX)
                            .with_size(Size::XSmall)
                            .tooltip(t!("panel.bookmark.delete_tooltip").into_owned())
                            .on_click(cx.listener({
                                let item_id = item_id_del.clone();
                                move |this, _, _window, cx| {
                                    this.delete_bookmark(&item_id, cx);
                                }
                            })),
                    ),
            );

        row_container = row_container.child(header_row);

        // 2. Optional Color Picker row
        if show_color_picker {
            let mut picker_row = h_flex().flex_wrap().items_center().gap_1().py_1().px_1().bg(theme.muted).rounded_sm();
            for &preset in BookmarkColor::ALL_PRESETS {
                let p_badge = preset.to_badge_hsla();
                let item_id_for_preset = item_id.clone();
                let is_current = item.color == preset;
                let color_name = bookmark_color_name(preset);

                picker_row = picker_row.child(
                    div()
                        .id(SharedString::from(format!("palette-{}-{}", item_id, preset.name())))
                        .w(px(14.0))
                        .h(px(14.0))
                        .rounded_full()
                        .bg(p_badge)
                        .cursor_pointer()
                        .border_1()
                        .border_color(if is_current { theme.foreground } else { hsla(0.0, 0.0, 0.0, 0.0) })
                        .tooltip(move |_window, cx| cx.new(|_| Tooltip::new(color_name.clone())).into())
                        .on_click(cx.listener({
                            let item_id = item_id_for_preset.clone();
                            move |this, _, _window, cx| {
                                this.set_bookmark_color(&item_id, preset, cx);
                            }
                        })),
                );
            }
            row_container = row_container.child(picker_row);
        }

        // 3. Comment Display or Edit Mode
        if is_editing {
            let edit_box = v_flex()
                .key_context("CommentEdit")
                .on_action(cx.listener(|this, _: &CancelEdit, window, cx| {
                    this.cancel_editing_comment(window, cx);
                }))
                .on_action(cx.listener(|this, _: &SaveEdit, window, cx| {
                    this.save_editing_comment(window, cx);
                }))
                .gap_1p5()
                .p_1()
                .bg(theme.background)
                .rounded_sm()
                .child(Input::new(&self.comment_input).cleanable(true))
                .child(
                    h_flex()
                        .justify_end()
                        .gap_1()
                        .child(
                            Button::new("cancel-edit")
                                .ghost()
                                .with_size(Size::XSmall)
                                .label(t!("common.cancel").into_owned())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.cancel_editing_comment(window, cx);
                                })),
                        )
                        .child(
                            Button::new("save-edit")
                                .primary()
                                .with_size(Size::XSmall)
                                .label(t!("common.save").into_owned())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.save_editing_comment(window, cx);
                                })),
                        ),
                );
            row_container = row_container.child(edit_box);
        } else {
            let is_empty_comment = item.comment.trim().is_empty();
            let comment_row = div()
                .id(SharedString::from(format!("comment-row-{}", item_id)))
                .w_full()
                .cursor_pointer()
                .text_xs()
                .when(is_empty_comment, |el| el.italic())
                .text_color(if is_empty_comment { theme.muted_foreground } else { theme.foreground })
                .on_click(cx.listener({
                    let item_id = item_id.clone();
                    move |this, _, window, cx| {
                        this.start_editing_comment(item_id.clone(), window, cx);
                    }
                }))
                .child(if is_empty_comment {
                    SharedString::from(t!("panel.bookmark.no_comment").into_owned())
                } else {
                    SharedString::from(item.comment.clone())
                });

            row_container = row_container.child(comment_row);
        }

        row_container
    }
}

fn bookmark_contains_offset(item: &BookmarkItem, cursor_offset: usize) -> bool {
    if item.size > 0 {
        cursor_offset >= item.offset && cursor_offset < item.offset.saturating_add(item.size)
    } else {
        item.offset == cursor_offset
    }
}

fn resolve_bookmark_selection_at_cursor<'a>(bookmarks: &'a [BookmarkItem], selected_id: Option<&str>, cursor_offset: usize) -> Option<&'a str> {
    // BookmarkStore keeps `items` sorted by `(offset, size)`, so items past `cursor_offset` cannot match.
    let mut first_match: Option<&'a str> = None;
    for item in bookmarks.iter().take_while(|h| h.offset <= cursor_offset) {
        if !bookmark_contains_offset(item, cursor_offset) {
            continue;
        }
        if selected_id == Some(item.id.as_str()) {
            return Some(item.id.as_str());
        }
        if first_match.is_none() {
            first_match = Some(item.id.as_str());
        }
    }
    first_match
}

fn resolve_visible_selected_id<'a>(selected_id: Option<&'a str>, visible_ids: &[&str]) -> Option<&'a str> {
    let id = selected_id?;
    visible_ids.contains(&id).then_some(id)
}

fn should_cancel_editing(editing_id: Option<&str>, is_panel_active: bool, visible_ids: &[&str]) -> bool {
    let Some(id) = editing_id else {
        return false;
    };
    !is_panel_active || !visible_ids.contains(&id)
}

fn should_reset_panel_after_clear(current_editor_id: Option<EntityId>, cleared_editor_id: EntityId) -> bool {
    current_editor_id == Some(cleared_editor_id)
}

#[cfg(test)]
mod tests {
    use super::{bookmark_matches_filter, format_bookmark_address, next_selection_after_delete, resolve_bookmark_selection_at_cursor};
    use crate::core::address_map::AddressMap;
    use crate::core::bookmark::model::{BookmarkColor, BookmarkItem};
    use crate::core::format::HexCase;

    #[test]
    fn test_bookmark_navigation_indices() {
        let count = 15;
        let move_up = |curr: Option<usize>| match curr {
            Some(idx) => idx.saturating_sub(1),
            None => 0,
        };
        assert_eq!(move_up(Some(5)), 4);
        assert_eq!(move_up(Some(0)), 0);

        let move_down = |curr: Option<usize>| match curr {
            Some(idx) => (idx + 1).min(count - 1),
            None => 0,
        };
        assert_eq!(move_down(Some(5)), 6);
        assert_eq!(move_down(Some(14)), 14);

        let page_up = |curr: usize| curr.saturating_sub(10);
        let page_down = |curr: usize| (curr + 10).min(count - 1);
        assert_eq!(page_up(12), 2);
        assert_eq!(page_up(4), 0);
        assert_eq!(page_down(2), 12);
        assert_eq!(page_down(10), 14);
    }

    #[test]
    fn test_bookmark_address_mapping_display() {
        let map = AddressMap::default();
        assert_eq!(format_bookmark_address(map.offset_to_address(42), HexCase::Upper), "0x0000002A");
        assert_eq!(format_bookmark_address(map.offset_to_address(42), HexCase::Lower), "0x0000002a");
    }

    #[test]
    fn test_next_selection_after_delete() {
        let ids = ["a", "b", "c"];
        assert_eq!(next_selection_after_delete(&ids, "a"), Some("b".to_string()));
        assert_eq!(next_selection_after_delete(&ids, "b"), Some("c".to_string()));
        assert_eq!(next_selection_after_delete(&ids, "c"), Some("b".to_string()));
        assert_eq!(next_selection_after_delete(&["only"], "only"), None);
        assert_eq!(next_selection_after_delete(&ids, "missing"), None);
    }

    #[test]
    fn test_bookmark_matches_filter() {
        let item = BookmarkItem::new(0x40, 16, BookmarkColor::Red, "ELF Header Magic");
        let addr = format_bookmark_address(0x40, HexCase::Upper);

        assert!(bookmark_matches_filter(&item, &addr, ""));
        assert!(bookmark_matches_filter(&item, &addr, "elf"));
        assert!(bookmark_matches_filter(&item, &addr, "RED"));
        assert!(bookmark_matches_filter(&item, &addr, "0x00000040"));
        assert!(!bookmark_matches_filter(&item, &addr, "payload"));
    }

    #[test]
    fn test_resolve_bookmark_selection_at_cursor() {
        fn mk(id: &str, offset: usize, size: usize) -> BookmarkItem {
            let mut item = BookmarkItem::new(offset, size, BookmarkColor::Yellow, id);
            item.id = id.to_string();
            item
        }

        let empty: [BookmarkItem; 0] = [];
        assert_eq!(resolve_bookmark_selection_at_cursor(&empty, Some("a"), 10), None);

        // Sorted by (offset, size) like BookmarkStore.items
        let items = vec![mk("outer", 10, 30), mk("inner", 20, 5), mk("point", 50, 0), mk("later", 60, 10)];

        assert_eq!(resolve_bookmark_selection_at_cursor(&items, None, 5), None);
        assert_eq!(resolve_bookmark_selection_at_cursor(&items, None, 15), Some("outer"));
        // Preserves currently selected overlapping bookmark when it still contains the cursor
        assert_eq!(resolve_bookmark_selection_at_cursor(&items, Some("inner"), 22), Some("inner"));
        // Falls back to first enclosing bookmark once cursor leaves the selected inner bookmark
        assert_eq!(resolve_bookmark_selection_at_cursor(&items, Some("inner"), 26), Some("outer"));
        // Exclusive upper bound
        assert_eq!(resolve_bookmark_selection_at_cursor(&items, None, 40), None);
        // Zero-size bookmark matches exact offset
        assert_eq!(resolve_bookmark_selection_at_cursor(&items, None, 50), Some("point"));
        assert_eq!(resolve_bookmark_selection_at_cursor(&items, None, 51), None);
    }

    #[test]
    fn test_resolve_visible_selected_id_returns_none_when_filtered_out() {
        use super::resolve_visible_selected_id;

        assert_eq!(resolve_visible_selected_id(Some("a"), &["a", "b"]), Some("a"));
        assert_eq!(resolve_visible_selected_id(Some("c"), &["a", "b"]), None);
        assert_eq!(resolve_visible_selected_id(None, &["a", "b"]), None);
    }

    #[test]
    fn test_should_cancel_editing_when_filtered_out_or_inactive() {
        use super::should_cancel_editing;

        assert!(!should_cancel_editing(None, false, &[]));
        assert!(!should_cancel_editing(Some("a"), true, &["a", "b"]));
        assert!(should_cancel_editing(Some("c"), true, &["a", "b"]));
        assert!(should_cancel_editing(Some("a"), false, &["a", "b"]));
    }

    #[test]
    fn test_should_reset_panel_after_clear_checks_matching_editor_id() {
        use super::should_reset_panel_after_clear;
        use gpui_kit::EntityId;

        let id1 = EntityId::from(1u64);
        let id2 = EntityId::from(2u64);
        assert!(should_reset_panel_after_clear(Some(id1), id1));
        assert!(!should_reset_panel_after_clear(Some(id2), id1));
        assert!(!should_reset_panel_after_clear(None, id1));
    }
}
