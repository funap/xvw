//! Pattern Matching sidebar panel for managing persistent binary/text/regex highlight
//! and logical line-break rules grouped into toggleable profiles.

mod color_palette;
pub mod model;
#[cfg(test)]
mod tests;

use self::color_palette::{ColorTarget, pattern_color_from_picker, picker_hsla_for, render_color_picker_row};
use self::model::{
    MAX_SELECTION_PATTERN_BYTES, PatternFormDraft, RuleValidationCache, format_pattern_encoding_label, format_pattern_rule_tooltip,
    format_selection_bytes_as_hex, pattern_line_break_label, pattern_mode_badge, pattern_mode_label, pattern_rule_matches_filter,
    reconcile_form_draft_after_group_delete, should_show_breaks_truncated_banner, validate_pattern_query,
};
use crate::app_state::AppState;
use crate::core::editor::Editor;
use crate::core::encoding::Encoding;
use crate::core::pattern::{
    MAX_PATTERN_LINE_BREAKS, PatternCollection, PatternColor, PatternGroup, PatternLineBreak, PatternMode, PatternRule, generate_rule_id,
};
use crate::service::PatternRegistry;
use crate::settings::appearance::Appearance;
use crate::settings::language::Language;
use crate::ui::i18n::errors::format_search_parse_error;
use crate::ui::icon::IconName;
use crate::ui::notification;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::color_picker::{ColorPickerEvent, ColorPickerState};
use gpui_kit::component::input::{self, Input, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Disableable, Icon, Selectable as _, Sizable, Size, StyledExt, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

actions!(pattern_panel, [CancelEdit, Dismiss]);

const CONTEXT: &str = "PatternPanel";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", Dismiss, Some("PatternPanel && !PatternFormEdit && !GroupRename && !Input")),
        KeyBinding::new("escape", CancelEdit, Some("PatternFormEdit")),
        KeyBinding::new("escape", CancelEdit, Some("GroupRename")),
    ]);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PatternPanelEvent {
    NavigateTo { offset: usize, len: usize },
    Export,
    Import,
}

struct GroupRenameSession {
    group_id: String,
    input: Entity<InputState>,
    _subscription: Subscription,
}

type EditorPatternSnap = (Encoding, bool, bool, u64);

fn editor_pattern_snap(editor: &Entity<Editor>, cx: &App) -> EditorPatternSnap {
    let ed = editor.read(cx);
    let st = &ed.pattern_state;
    (ed.options.encoding, st.breaks_truncated, st.is_scanning_breaks, st.generation)
}

pub struct PatternPanel {
    pub editor: Option<Entity<Editor>>,
    pub focus_handle: FocusHandle,
    filter_input: Entity<InputState>,
    // Rule inline editor state
    form_draft: Option<PatternFormDraft>,
    name_input: Entity<InputState>,
    query_input: Entity<InputState>,
    bg_color_picker: Entity<ColorPickerState>,
    fg_color_picker: Entity<ColorPickerState>,
    validation_cache: RuleValidationCache,
    // Scoped inline group rename session (fresh InputState instance per edited group)
    group_rename: Option<GroupRenameSession>,
    // Single-shot next/prev jump background task
    jump_task: Option<Task<()>>,
    jump_cancel: Option<Arc<AtomicBool>>,
    jump_generation: u64,
    dismissed_breaks_truncated: HashMap<EntityId, u64>,
    last_editor_pattern_snap: Option<EditorPatternSnap>,
    is_panel_active: bool,
    orientation: crate::core::panel_layout::PanelOrientation,
    _editor_subscription: Option<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl Drop for PatternPanel {
    fn drop(&mut self) {
        if let Some(cancel) = self.jump_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

impl EventEmitter<PatternPanelEvent> for PatternPanel {}

impl PatternPanel {
    pub fn new(editor: Option<Entity<Editor>>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("panel.pattern.filter_placeholder").into_owned()));
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("panel.pattern.name_placeholder").into_owned()));
        let query_input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("panel.pattern.query_placeholder_hex").into_owned()));
        let bg_color_picker = cx.new(|cx| ColorPickerState::new(window, cx));
        let fg_color_picker = cx.new(|cx| ColorPickerState::new(window, cx));

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(&filter_input, window, |_this, _, event: &input::InputEvent, _window, cx| {
            if matches!(event, input::InputEvent::Change | input::InputEvent::Focus | input::InputEvent::Blur) {
                cx.notify();
            }
        }));
        subscriptions.push(
            cx.subscribe_in(&name_input, window, |this, _, event: &input::InputEvent, window, cx| match event {
                input::InputEvent::PressEnter { .. } => this.save_form(window, cx),
                input::InputEvent::Focus | input::InputEvent::Blur => cx.notify(),
                _ => {}
            }),
        );
        subscriptions.push(
            cx.subscribe_in(&query_input, window, |this, _, event: &input::InputEvent, window, cx| match event {
                input::InputEvent::Change | input::InputEvent::Focus | input::InputEvent::Blur => cx.notify(),
                input::InputEvent::PressEnter { .. } => this.save_form(window, cx),
            }),
        );
        subscriptions.push(cx.subscribe_in(&bg_color_picker, window, |this, _, event: &ColorPickerEvent, _window, cx| {
            let ColorPickerEvent::Change(color) = event;
            this.handle_color_picker_change(ColorTarget::Background, *color, cx);
        }));
        subscriptions.push(cx.subscribe_in(&fg_color_picker, window, |this, _, event: &ColorPickerEvent, _window, cx| {
            let ColorPickerEvent::Change(color) = event;
            this.handle_color_picker_change(ColorTarget::Foreground, *color, cx);
        }));
        subscriptions.push(cx.observe_global::<PatternRegistry>(|this, cx| {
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
            this.filter_input.update(cx, |input, cx| {
                input.set_placeholder(t!("panel.pattern.filter_placeholder").into_owned(), window, cx);
            });
            this.name_input.update(cx, |input, cx| {
                input.set_placeholder(t!("panel.pattern.name_placeholder").into_owned(), window, cx);
            });
            if let Some(session) = &this.group_rename {
                session.input.update(cx, |input, cx| {
                    input.set_placeholder(t!("panel.pattern.group_name_placeholder").into_owned(), window, cx);
                });
            }
            if let Some(draft) = &this.form_draft {
                let mode = draft.mode;
                this.update_query_placeholder(mode, window, cx);
            }
            cx.notify();
        }));

        let mut panel = Self {
            editor: None,
            focus_handle,
            filter_input,
            form_draft: None,
            name_input,
            query_input,
            bg_color_picker,
            fg_color_picker,
            validation_cache: RuleValidationCache::default(),
            group_rename: None,
            jump_task: None,
            jump_cancel: None,
            jump_generation: 0,
            dismissed_breaks_truncated: HashMap::new(),
            last_editor_pattern_snap: None,
            is_panel_active: false,
            orientation: crate::core::panel_layout::PanelOrientation::Vertical,
            _editor_subscription: None,
            _subscriptions: subscriptions,
        };
        panel.set_editor(editor, cx);
        panel
    }

    pub fn set_editor(&mut self, editor: Option<Entity<Editor>>, cx: &mut Context<Self>) {
        let same_editor = match (&self.editor, &editor) {
            (Some(a), Some(b)) => a.entity_id() == b.entity_id(),
            (None, None) => true,
            _ => false,
        };
        if same_editor {
            return;
        }
        self.editor = editor.clone();
        if let Some(cancel) = self.jump_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.jump_generation = self.jump_generation.wrapping_add(1);
        self.jump_task = None;
        self.last_editor_pattern_snap = editor.as_ref().map(|ed| editor_pattern_snap(ed, cx));
        self._editor_subscription = editor.map(|ed| {
            cx.observe(&ed, |this, ed, cx| {
                let snap = editor_pattern_snap(&ed, cx);
                if this.last_editor_pattern_snap == Some(snap) {
                    return;
                }
                this.last_editor_pattern_snap = Some(snap);
                if this.is_panel_active {
                    cx.notify();
                }
            })
        });
        cx.notify();
    }

    pub fn set_panel_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.is_panel_active != active {
            self.is_panel_active = active;
            if active {
                cx.notify();
            }
        }
    }

    pub fn set_orientation(&mut self, orientation: crate::core::panel_layout::PanelOrientation, cx: &mut Context<Self>) {
        if self.orientation != orientation {
            self.orientation = orientation;
            cx.notify();
        }
    }

    /// Opens the inline creation form pre-populated with `bytes` formatted as a Hex pattern.
    pub fn start_new_pattern_from_bytes(&mut self, bytes: &[u8], window: &mut Window, cx: &mut Context<Self>) {
        let hex_query = format_selection_bytes_as_hex(bytes, MAX_SELECTION_PATTERN_BYTES);
        let group_id = self.default_group_id(cx);
        let draft = PatternFormDraft::new_rule(group_id);
        self.open_form_with_values(draft, String::new(), hex_query, window, cx);
        self.name_input.update(cx, |input, cx| {
            input.focus(window, cx);
        });
    }

    fn current_encoding(&self, cx: &App) -> Encoding {
        self.editor
            .as_ref()
            .map(|ed| ed.read(cx).options.encoding)
            .unwrap_or_else(|| cx.try_global::<Encoding>().copied().unwrap_or_default())
    }

    fn collection<'a>(&self, cx: &'a App) -> &'a PatternCollection {
        cx.global::<PatternRegistry>().collection_ref()
    }

    fn default_group_id(&self, cx: &mut Context<Self>) -> String {
        if let Some(reg) = cx.try_global::<PatternRegistry>()
            && let Some(first) = reg.collection.groups.first()
        {
            return first.id.clone();
        }
        PatternRegistry::mutate(cx, |col| col.ensure_default_group())
    }

    fn update_query_placeholder(&self, mode: PatternMode, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = match mode {
            PatternMode::Hex => t!("panel.pattern.query_placeholder_hex").into_owned(),
            PatternMode::Text => t!("panel.pattern.query_placeholder_text").into_owned(),
            PatternMode::Regex => t!("panel.pattern.query_placeholder_regex").into_owned(),
        };
        self.query_input.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx);
        });
    }

    fn sync_color_picker(picker: &Entity<ColorPickerState>, target: ColorTarget, color: PatternColor, window: &mut Window, cx: &mut Context<Self>) {
        picker.update(cx, |state, cx| {
            state.set_open(false, cx);
            if let Some(hsla) = picker_hsla_for(target, color) {
                state.set_value(hsla, window, cx);
            } else {
                state.clear_value(window, cx);
            }
        });
    }

    fn close_color_pickers(&self, cx: &mut Context<Self>) {
        self.bg_color_picker.update(cx, |state, cx| state.set_open(false, cx));
        self.fg_color_picker.update(cx, |state, cx| state.set_open(false, cx));
    }

    fn open_form_with_values(&mut self, draft: PatternFormDraft, name: String, query: String, window: &mut Window, cx: &mut Context<Self>) {
        self.group_rename = None;
        let bg_color = draft.bg_color;
        let fg_color = draft.fg_color;
        let mode = draft.mode;
        self.form_draft = Some(draft);
        self.name_input.update(cx, |input, cx| input.set_value(name, window, cx));
        self.query_input.update(cx, |input, cx| input.set_value(query, window, cx));
        Self::sync_color_picker(&self.bg_color_picker, ColorTarget::Background, bg_color, window, cx);
        Self::sync_color_picker(&self.fg_color_picker, ColorTarget::Foreground, fg_color, window, cx);
        self.update_query_placeholder(mode, window, cx);
        cx.notify();
    }

    fn start_new_pattern(&mut self, group_id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let gid = group_id.unwrap_or_else(|| self.default_group_id(cx));
        let draft = PatternFormDraft::new_rule(gid);
        self.open_form_with_values(draft, String::new(), String::new(), window, cx);
        self.query_input.update(cx, |input, cx| input.focus(window, cx));
    }

    fn start_edit_rule(&mut self, group_id: &str, rule: &PatternRule, window: &mut Window, cx: &mut Context<Self>) {
        let draft = PatternFormDraft::from_rule(group_id.to_string(), rule);
        self.open_form_with_values(draft, rule.name.clone(), rule.query.clone(), window, cx);
        self.query_input.update(cx, |input, cx| input.focus(window, cx));
    }

    fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_color_pickers(cx);
        self.form_draft = None;
        self.group_rename = None;
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn set_draft_encoding(&mut self, encoding: Option<Encoding>, cx: &mut Context<Self>) {
        if let Some(d) = self.form_draft.as_mut() {
            d.encoding = encoding;
        }
        cx.notify();
    }

    fn delete_editing_rule(&mut self, rule_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_color_pickers(cx);
        self.form_draft = None;
        PatternRegistry::mutate(cx, |col| {
            col.remove_rule(rule_id);
        });
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn handle_color_picker_change(&mut self, target: ColorTarget, color: Option<Hsla>, cx: &mut Context<Self>) {
        let Some(draft) = self.form_draft.as_mut() else {
            return;
        };
        let resolved = pattern_color_from_picker(target, color);
        match target {
            ColorTarget::Background => draft.bg_color = resolved,
            ColorTarget::Foreground => draft.fg_color = resolved,
        }
        cx.notify();
    }

    pub(super) fn clear_draft_color(&mut self, target: ColorTarget, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.form_draft.as_mut() else {
            return;
        };
        match target {
            ColorTarget::Background => {
                draft.bg_color = PatternColor::None;
                self.bg_color_picker.update(cx, |state, cx| {
                    state.set_open(false, cx);
                    state.clear_value(window, cx);
                });
            }
            ColorTarget::Foreground => {
                draft.fg_color = PatternColor::None;
                self.fg_color_picker.update(cx, |state, cx| {
                    state.set_open(false, cx);
                    state.clear_value(window, cx);
                });
            }
        }
        cx.notify();
    }

    fn save_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.form_draft.clone() else {
            return;
        };
        let name = self.name_input.read(cx).value().trim().to_string();
        let query = self.query_input.read(cx).value().to_string();
        let effective_enc = draft.encoding.unwrap_or_else(|| self.current_encoding(cx));

        if let Err(err) = validate_pattern_query(draft.mode, &query, draft.case_insensitive, effective_enc) {
            window.push_notification(notification::warning(format_search_parse_error(&err)), cx);
            return;
        }

        let rule_id = draft.editing_rule_id.clone().unwrap_or_else(generate_rule_id);
        let rule = PatternRule {
            id: rule_id,
            name,
            enabled: draft.enabled,
            mode: draft.mode,
            query,
            case_insensitive: draft.case_insensitive,
            encoding: draft.encoding,
            bg_color: draft.bg_color,
            fg_color: draft.fg_color,
            line_break: draft.line_break,
        };

        let is_edit = draft.editing_rule_id.is_some();
        let target_group = draft.group_id.clone();
        PatternRegistry::mutate(cx, |col| {
            if is_edit {
                col.update_rule(rule, Some(&target_group));
            } else {
                col.add_rule(Some(&target_group), rule);
            }
        });

        self.close_color_pickers(cx);
        self.form_draft = None;
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn add_new_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let default_name = t!("panel.pattern.new_group_default").into_owned();
        let gid = PatternRegistry::mutate(cx, |col| col.add_group(default_name.clone()));
        self.start_rename_group(&gid, &default_name, window, cx);
    }

    fn start_rename_group(&mut self, group_id: &str, current_name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_color_pickers(cx);
        self.form_draft = None;
        let target_gid = group_id.to_string();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("panel.pattern.group_name_placeholder").into_owned()));
        let sub_gid = target_gid.clone();
        let subscription = cx.subscribe_in(&input, window, move |this, _, event: &input::InputEvent, window, cx| {
            if let input::InputEvent::PressEnter { .. } = event {
                this.commit_group_rename(Some(&sub_gid), window, cx);
            }
        });
        input.update(cx, |state, cx| {
            state.set_value(current_name.to_string(), window, cx);
            state.focus(window, cx);
        });
        self.group_rename = Some(GroupRenameSession {
            group_id: target_gid,
            input,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn commit_group_rename(&mut self, expected_group_id: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(expected) = expected_group_id
            && self.group_rename.as_ref().is_none_or(|s| s.group_id != expected)
        {
            return;
        }
        let Some(session) = self.group_rename.take() else {
            return;
        };
        let new_name = session.input.read(cx).value().trim().to_string();
        if !new_name.is_empty() {
            PatternRegistry::mutate(cx, |col| {
                col.rename_group(&session.group_id, new_name);
            });
        }
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    /// Executes a single-shot background next or previous match jump for `rule` from the editor cursor.
    fn jump_rule_match(&mut self, rule: PatternRule, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.clone() else {
            return;
        };
        let editor_id = editor.entity_id();
        let Some((buffer, segments, encoding, anchor_offset)) = ({
            let ed = editor.read(cx);
            let doc = ed.document.read().ok();
            doc.map(|d| {
                let anchor = if forward {
                    ed.selection_range()
                        .map(|r| r.start.saturating_add(1))
                        .unwrap_or_else(|| ed.cursor.offset.saturating_add(1))
                } else {
                    ed.selection_range().map(|r| r.start).unwrap_or(ed.cursor.offset)
                };
                (d.buffer().clone(), d.address_map.segment_ranges(), ed.options.encoding, anchor)
            })
        }) else {
            return;
        };

        if let Some(prev_cancel) = self.jump_cancel.take() {
            prev_cancel.store(true, Ordering::Relaxed);
        }
        self.jump_generation = self.jump_generation.wrapping_add(1);
        let jump_gen = self.jump_generation;
        let cancel = Arc::new(AtomicBool::new(false));
        self.jump_cancel = Some(cancel.clone());

        let pattern_service = AppState::global(cx).pattern_service.clone();
        let search_task = if forward {
            pattern_service.find_next_match(buffer, segments, rule.clone(), encoding, anchor_offset, cancel.clone(), cx)
        } else {
            pattern_service.find_prev_match(buffer, segments, rule.clone(), encoding, anchor_offset, cancel.clone(), cx)
        };

        let rule_label = rule.display_name().to_string();
        self.jump_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = search_task.await;
            let _ = this.update_in(cx, |panel, window, cx| {
                if panel.jump_generation != jump_gen || cancel.load(Ordering::Relaxed) {
                    return;
                }
                panel.jump_task = None;
                panel.jump_cancel = None;
                if panel.editor.as_ref().map(Entity::entity_id) != Some(editor_id) {
                    return;
                }
                match result {
                    Ok(Some((range, wrapped))) => {
                        if let Some(ed) = &panel.editor {
                            ed.update(cx, |ed, cx| {
                                ed.go_to_range(range.clone());
                                cx.notify();
                            });
                        }
                        cx.emit(PatternPanelEvent::NavigateTo {
                            offset: range.start,
                            len: range.end.saturating_sub(range.start),
                        });
                        if wrapped {
                            window.push_notification(notification::info(t!("panel.pattern.notify_wrapped", name = rule_label).into_owned()), cx);
                        }
                    }
                    Ok(None) => {
                        window.push_notification(notification::info(t!("panel.pattern.notify_not_found", name = rule_label).into_owned()), cx);
                    }
                    Err(err) => {
                        window.push_notification(notification::warning(format_search_parse_error(&err)), cx);
                    }
                }
            });
        }));
    }

    fn render_editor_form(&mut self, draft: &PatternFormDraft, groups: &[PatternGroup], cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let query_text = self.query_input.read(cx).value().to_string();
        let effective_enc = draft.encoding.unwrap_or_else(|| self.current_encoding(cx));
        let validation_err = if query_text.is_empty() {
            None
        } else {
            self.validation_cache
                .validate(draft.mode, &query_text, draft.case_insensitive, effective_enc)
                .err()
                .map(|e| format_search_parse_error(&e))
        };
        let can_save = !query_text.is_empty() && validation_err.is_none();

        let preview_bg = draft.bg_color.resolve_bg().map(Hsla::from);
        let preview_fg = draft.fg_color.resolve_fg().map(Hsla::from).unwrap_or(theme.foreground);

        // Mode pills
        let mut mode_row = h_flex().items_center().gap_1().flex_wrap();
        for mode in [PatternMode::Hex, PatternMode::Text, PatternMode::Regex] {
            let is_active = draft.mode == mode;
            mode_row = mode_row.child(
                Button::new(SharedString::from(format!("pat-mode-{}", pattern_mode_badge(mode))))
                    .with_size(Size::XSmall)
                    .when(is_active, |b| b.primary())
                    .when(!is_active, |b| b.outline())
                    .label(pattern_mode_label(mode))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(d) = this.form_draft.as_mut() {
                            d.mode = mode;
                        }
                        this.update_query_placeholder(mode, window, cx);
                        cx.notify();
                    })),
            );
        }

        if draft.mode != PatternMode::Hex {
            let match_case = !draft.case_insensitive;
            mode_row =
                mode_row
                    .child(
                        Button::new("pat-case-toggle")
                            .with_size(Size::XSmall)
                            .when(match_case, |b| b.primary())
                            .when(!match_case, |b| b.outline())
                            .label("Aa")
                            .tooltip(if match_case {
                                t!("panel.search.match_case_on").into_owned()
                            } else {
                                t!("panel.search.match_case_off").into_owned()
                            })
                            .on_click(cx.listener(|this, _, _window, cx| {
                                if let Some(d) = this.form_draft.as_mut() {
                                    d.case_insensitive = !d.case_insensitive;
                                }
                                cx.notify();
                            })),
                    )
                    .child({
                        let current_encoding = draft.encoding;
                        let encoding_anchor = if self.orientation == crate::core::panel_layout::PanelOrientation::Horizontal {
                            Anchor::BottomLeft
                        } else {
                            Anchor::TopLeft
                        };
                        let panel_weak = cx.entity().downgrade();
                        Button::new("pat-encoding-dropdown")
                            .outline()
                            .dropdown_caret(true)
                            .with_size(Size::XSmall)
                            .label(format_pattern_encoding_label(current_encoding))
                            .tooltip(t!("panel.pattern.encoding_tooltip").into_owned())
                            .dropdown_menu_with_anchor(encoding_anchor, move |menu, window, cx| {
                                let panel_auto = panel_weak.clone();
                                let menu = menu
                                    .item(
                                        PopupMenuItem::new(t!("panel.pattern.encoding_auto").into_owned())
                                            .checked(current_encoding.is_none())
                                            .on_click(move |_, _, cx| {
                                                if let Some(panel) = panel_auto.upgrade() {
                                                    panel.update(cx, |this, cx| {
                                                        this.set_draft_encoding(None, cx);
                                                    });
                                                }
                                            }),
                                    )
                                    .separator();
                                let menu = Encoding::primary_encodings().iter().copied().fold(menu, |menu, encoding| {
                                    let panel = panel_weak.clone();
                                    menu.item(
                                        PopupMenuItem::new(encoding.label())
                                            .checked(current_encoding == Some(encoding))
                                            .on_click(move |_, _, cx| {
                                                if let Some(panel) = panel.upgrade() {
                                                    panel.update(cx, |this, cx| {
                                                        this.set_draft_encoding(Some(encoding), cx);
                                                    });
                                                }
                                            }),
                                    )
                                });
                                let menu = menu.separator();
                                Encoding::secondary_categories().iter().fold(menu, |menu, (cat, encs)| {
                                    let panel_cat = panel_weak.clone();
                                    menu.submenu(crate::ui::i18n::labels::encoding_category_label(*cat), window, cx, move |menu, _window, _cx| {
                                        encs.iter().copied().fold(menu, |menu, encoding| {
                                            let panel = panel_cat.clone();
                                            menu.item(PopupMenuItem::new(encoding.label()).checked(current_encoding == Some(encoding)).on_click(
                                                move |_, _, cx| {
                                                    if let Some(panel) = panel.upgrade() {
                                                        panel.update(cx, |this, cx| {
                                                            this.set_draft_encoding(Some(encoding), cx);
                                                        });
                                                    }
                                                },
                                            ))
                                        })
                                    })
                                })
                            })
                    });
        }

        // Group selector (only shown when multiple groups exist)
        let group_selector = if groups.len() > 1 {
            let mut row = h_flex().items_center().gap_1().flex_wrap();
            for group in groups {
                let is_sel = group.id == draft.group_id;
                let gid = group.id.clone();
                row = row.child(
                    Button::new(SharedString::from(format!("pat-grp-pick-{}", group.id)))
                        .with_size(Size::XSmall)
                        .when(is_sel, |b| b.primary())
                        .when(!is_sel, |b| b.outline())
                        .label(group.name.clone())
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            if let Some(d) = this.form_draft.as_mut() {
                                d.group_id = gid.clone();
                            }
                            cx.notify();
                        })),
                );
            }
            Some(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(t!("panel.pattern.field_group").into_owned()),
                    )
                    .child(row),
            )
        } else {
            None
        };

        // Line break selector pills (None / Before / After / Both)
        let mut lb_row = h_flex().items_center().gap_1().flex_wrap();
        for &lb in PatternLineBreak::ALL {
            let is_active = draft.line_break == lb;
            lb_row = lb_row.child(
                Button::new(SharedString::from(format!("pat-lb-{lb:?}")))
                    .with_size(Size::XSmall)
                    .when(is_active, |b| b.primary())
                    .when(!is_active, |b| b.outline())
                    .label(pattern_line_break_label(lb))
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        if let Some(d) = this.form_draft.as_mut() {
                            d.line_break = lb;
                        }
                        cx.notify();
                    })),
            );
        }

        let is_editing = draft.editing_rule_id.is_some();
        let save_label = if is_editing {
            t!("panel.pattern.save_button").into_owned()
        } else {
            t!("panel.pattern.add_button").into_owned()
        };

        v_flex()
            .id("pattern-editor-form")
            .key_context("PatternFormEdit")
            .on_action(cx.listener(|this, _: &CancelEdit, window, cx| {
                this.cancel_edit(window, cx);
            }))
            .p_2()
            .gap_2()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_xs().font_semibold().text_color(theme.foreground).child(if is_editing {
                        t!("panel.pattern.form_title_edit").into_owned()
                    } else {
                        t!("panel.pattern.form_title_new").into_owned()
                    }))
                    .child(
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .border_1()
                            .border_color(theme.border)
                            .when_some(preview_bg, |el, bg| el.bg(bg))
                            .text_xs()
                            .font_semibold()
                            .text_color(preview_fg)
                            .child("AA 55  Abc"),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(t!("panel.pattern.field_name").into_owned()),
                    )
                    .child(Input::new(&self.name_input).xsmall().cleanable(true)),
            )
            .when_some(group_selector, |el, sel| el.child(sel))
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(t!("panel.pattern.field_pattern").into_owned()),
                    )
                    .child(mode_row)
                    .child(Input::new(&self.query_input).xsmall().cleanable(true))
                    .when_some(validation_err, |el, msg| el.child(div().text_xs().text_color(theme.danger).child(msg))),
            )
            .child(
                v_flex()
                    .gap_1p5()
                    .child(render_color_picker_row(
                        ColorTarget::Background,
                        t!("panel.pattern.field_bg_color").into_owned(),
                        draft.bg_color,
                        &self.bg_color_picker,
                        self.orientation,
                        cx,
                    ))
                    .child(render_color_picker_row(
                        ColorTarget::Foreground,
                        t!("panel.pattern.field_fg_color").into_owned(),
                        draft.fg_color,
                        &self.fg_color_picker,
                        self.orientation,
                        cx,
                    )),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(t!("panel.pattern.field_line_break").into_owned()),
                    )
                    .child(lb_row),
            )
            .child({
                let editing_rule_id = draft.editing_rule_id.clone();
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_1p5()
                    .pt_1()
                    .when_some(editing_rule_id, |el, rid| {
                        el.child(
                            Button::new("pat-form-delete")
                                .danger()
                                .icon(IconName::Delete)
                                .with_size(Size::XSmall)
                                .label(t!("common.delete").into_owned())
                                .tooltip(t!("panel.pattern.delete_tooltip").into_owned())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.delete_editing_rule(&rid, window, cx);
                                })),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        Button::new("pat-form-cancel")
                            .ghost()
                            .with_size(Size::XSmall)
                            .label(t!("panel.pattern.cancel_button").into_owned())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cancel_edit(window, cx);
                            })),
                    )
                    .child(
                        Button::new("pat-form-save")
                            .primary()
                            .with_size(Size::XSmall)
                            .disabled(!can_save)
                            .label(save_label)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_form(window, cx);
                            })),
                    )
            })
    }

    #[allow(clippy::too_many_arguments)]
    fn render_rule_row(
        &mut self,
        group: &PatternGroup,
        rule: &PatternRule,
        rule_idx: usize,
        group_rule_count: usize,
        master_enabled: bool,
        has_editor: bool,
        editor_encoding: Encoding,
        groups: &[PatternGroup],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        let is_horizontal = self.orientation == crate::core::panel_layout::PanelOrientation::Horizontal;
        let rule_id = rule.id.clone();
        let group_id = group.id.clone();
        let effectively_active = master_enabled && group.enabled && rule.enabled;

        let is_editing_this = self.form_draft.as_ref().and_then(|d| d.editing_rule_id.as_deref()) == Some(rule.id.as_str());

        let effective_enc = rule.encoding.unwrap_or(editor_encoding);
        let syntax_error = self
            .validation_cache
            .validate(rule.mode, &rule.query, rule.case_insensitive, effective_enc)
            .err()
            .map(|e| format_search_parse_error(&e));

        let badge_bg = rule.bg_color.resolve_bg().map(Hsla::from);
        let badge_fg = rule.fg_color.resolve_fg().map(Hsla::from).unwrap_or(theme.foreground);
        let break_before = rule.line_break.breaks_before();
        let break_after = rule.line_break.breaks_after();
        let break_mark_color = if badge_bg.is_none() && rule.fg_color == PatternColor::None {
            theme.primary
        } else {
            badge_fg
        };
        let swatch_tooltip: Option<SharedString> = rule
            .line_break
            .is_enabled()
            .then(|| format!("{}: {}", t!("panel.pattern.field_line_break"), pattern_line_break_label(rule.line_break)).into());
        let rule_tooltip: SharedString = format_pattern_rule_tooltip(rule).into();

        let rule_for_prev = rule.clone();
        let rule_for_next = rule.clone();
        let rule_for_edit = rule.clone();

        let top_row = h_flex()
            .when(is_horizontal, |el| el.flex_1())
            .when(!is_horizontal, |el| el.w_full())
            .min_w_0()
            .items_center()
            .gap_1p5()
            .child(
                Switch::new(SharedString::from(format!("pat-sw-{}", rule.id)))
                    .xsmall()
                    .checked(rule.enabled)
                    .on_change(cx.listener({
                        let rid = rule_id.clone();
                        move |_, _, _, cx| {
                            PatternRegistry::mutate(cx, |col| {
                                col.toggle_rule(&rid);
                            });
                        }
                    })),
            )
            .child(
                h_flex()
                    .id(SharedString::from(format!("pat-swatch-{}", rule.id)))
                    .px_1()
                    .gap_0p5()
                    .flex_shrink_0()
                    .rounded_sm()
                    .border_1()
                    .border_color(theme.border)
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .when_some(badge_bg, |el, bg| el.bg(bg))
                    .text_color(badge_fg)
                    .when(!effectively_active, |el| el.opacity(0.45))
                    .when_some(swatch_tooltip, |el, tip| {
                        el.tooltip(move |_window, cx| cx.new(|_| Tooltip::new(tip.clone())).into())
                    })
                    .child(div().text_color(break_mark_color).when(!break_before, |el| el.opacity(0.0)).child("↵"))
                    .child(div().font_semibold().child("Aa"))
                    .child(div().text_color(break_mark_color).when(!break_after, |el| el.opacity(0.0)).child("↵")),
            )
            .child(
                h_flex()
                    .id(SharedString::from(format!("pat-name-{}", rule.id)))
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_1()
                    .tooltip(move |_window, cx| cx.new(|_| Tooltip::new(rule_tooltip.clone())).into())
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .whitespace_nowrap()
                            .text_xs()
                            .font_semibold()
                            .text_color(if effectively_active { theme.foreground } else { theme.muted_foreground })
                            .child(rule.display_name().to_string()),
                    )
                    .when_some(syntax_error.clone(), |el, err_msg| {
                        let tip: SharedString = err_msg.into();
                        el.child(
                            div()
                                .id(SharedString::from(format!("pat-err-{}", rule.id)))
                                .flex_shrink_0()
                                .text_color(theme.danger)
                                .tooltip(move |_window, cx| cx.new(|_| Tooltip::new(tip.clone())).into())
                                .child(Icon::new(IconName::TriangleAlert).size(px(12.0))),
                        )
                    }),
            );

        let actions_row = h_flex()
            .when(is_horizontal, |el| el.flex_shrink_0())
            .when(!is_horizontal, |el| el.w_full().justify_end())
            .items_center()
            .gap_0p5()
            .child(
                Button::new(SharedString::from(format!("pat-prev-{}", rule.id)))
                    .ghost()
                    .icon(IconName::ChevronLeft)
                    .with_size(Size::XSmall)
                    .disabled(!has_editor || syntax_error.is_some())
                    .tooltip(t!("panel.pattern.prev_match_tooltip").into_owned())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.jump_rule_match(rule_for_prev.clone(), false, window, cx);
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("pat-next-{}", rule.id)))
                    .ghost()
                    .icon(IconName::ChevronRight)
                    .with_size(Size::XSmall)
                    .disabled(!has_editor || syntax_error.is_some())
                    .tooltip(t!("panel.pattern.next_match_tooltip").into_owned())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.jump_rule_match(rule_for_next.clone(), true, window, cx);
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("pat-up-{}", rule.id)))
                    .ghost()
                    .icon(IconName::ChevronUp)
                    .with_size(Size::XSmall)
                    .disabled(rule_idx == 0)
                    .tooltip(t!("panel.pattern.move_up_tooltip").into_owned())
                    .on_click(cx.listener({
                        let rid = rule_id.clone();
                        move |_, _, _, cx| {
                            PatternRegistry::mutate(cx, |col| {
                                col.move_rule_up(&rid);
                            });
                        }
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("pat-down-{}", rule.id)))
                    .ghost()
                    .icon(IconName::ChevronDown)
                    .with_size(Size::XSmall)
                    .disabled(rule_idx + 1 >= group_rule_count)
                    .tooltip(t!("panel.pattern.move_down_tooltip").into_owned())
                    .on_click(cx.listener({
                        let rid = rule_id.clone();
                        move |_, _, _, cx| {
                            PatternRegistry::mutate(cx, |col| {
                                col.move_rule_down(&rid);
                            });
                        }
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("pat-dup-{}", rule.id)))
                    .ghost()
                    .icon(IconName::Copy)
                    .with_size(Size::XSmall)
                    .tooltip(t!("panel.pattern.duplicate_tooltip").into_owned())
                    .on_click(cx.listener({
                        let rid = rule_id.clone();
                        move |_, _, _, cx| {
                            let suffix = t!("panel.pattern.copy_suffix").into_owned();
                            PatternRegistry::mutate(cx, |col| {
                                col.duplicate_rule(&rid, &suffix);
                            });
                        }
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("pat-edit-{}", rule.id)))
                    .ghost()
                    .selected(is_editing_this)
                    .icon(IconName::PenLine)
                    .with_size(Size::XSmall)
                    .tooltip(t!("panel.pattern.edit_tooltip").into_owned())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if is_editing_this {
                            this.cancel_edit(window, cx);
                        } else {
                            this.start_edit_rule(&group_id, &rule_for_edit, window, cx);
                        }
                    })),
            );

        let row_body = if is_horizontal {
            v_flex()
                .id(SharedString::from(format!("pat-row-{}", rule.id)))
                .px_2()
                .py_0p5()
                .gap_1()
                .border_b_1()
                .border_color(theme.border.opacity(0.45))
                .hover(|s| s.bg(theme.sidebar_accent.opacity(0.35)))
                .child(h_flex().w_full().min_w_0().items_center().gap_1p5().child(top_row).child(actions_row))
        } else {
            v_flex()
                .id(SharedString::from(format!("pat-row-{}", rule.id)))
                .px_2()
                .py_1()
                .gap_0p5()
                .border_b_1()
                .border_color(theme.border.opacity(0.45))
                .hover(|s| s.bg(theme.sidebar_accent.opacity(0.35)))
                .child(top_row)
                .child(actions_row)
        };

        let inline_draft = self
            .form_draft
            .as_ref()
            .filter(|d| d.editing_rule_id.as_deref() == Some(rule.id.as_str()))
            .cloned();
        let inline_form = inline_draft.map(|draft| {
            let form = self.render_editor_form(&draft, groups, cx);
            if is_horizontal {
                div().w_full().max_w(px(360.0)).min_w_0().child(form).into_any_element()
            } else {
                form.into_any_element()
            }
        });
        row_body.when_some(inline_form, |el, form| el.child(form))
    }
}

impl PatternRegistry {
    fn collection_ref(&self) -> &PatternCollection {
        &self.collection
    }
}

impl Focusable for PatternPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PatternPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let is_focused = self.focus_handle.contains_focused(window, cx);
        let has_editor = self.editor.is_some();
        let editor_encoding = self.current_encoding(cx);
        let breaks_truncated_key = self.editor.as_ref().and_then(|ed| {
            let st = &ed.read(cx).pattern_state;
            let ed_id = ed.entity_id();
            should_show_breaks_truncated_banner(
                st.is_scanning_breaks,
                st.breaks_truncated,
                &ed_id,
                st.generation,
                &self.dismissed_breaks_truncated,
            )
            .then_some((ed_id, st.generation))
        });
        let breaks_truncated_banner: Option<AnyElement> = breaks_truncated_key.map(|(ed_id, generation)| {
            let close_btn = crate::ui::panels::panel_banner_close_button(
                "dismiss-pattern-breaks-warning",
                cx.listener(move |this, _, _, cx| {
                    this.dismissed_breaks_truncated.insert(ed_id, generation);
                    cx.notify();
                }),
            )
            .into_any_element();
            crate::ui::panels::panel_warning_banner(
                t!("panel.pattern.breaks_truncated_warning", limit = MAX_PATTERN_LINE_BREAKS).into_owned(),
                &theme,
                None,
                Some(close_btn),
            )
            .into_any_element()
        });

        let collection = if cx.has_global::<PatternRegistry>() {
            self.collection(cx).clone()
        } else {
            PatternCollection::default()
        };

        let total_rules = collection.total_rules();
        let active_rules_count = collection.active_rules().count();
        let master_enabled = collection.master_enabled;
        let filter_query = self.filter_input.read(cx).value().to_string();

        let is_horizontal = self.orientation == crate::core::panel_layout::PanelOrientation::Horizontal;
        let badge = if total_rules > 0 {
            Some(crate::ui::panels::panel_badge(format!("{active_rules_count}/{total_rules}"), &theme).into_any_element())
        } else {
            None
        };

        let master_switch = Switch::new("pat-master-switch")
            .xsmall()
            .checked(master_enabled)
            .tooltip(t!("panel.pattern.master_switch_tooltip").into_owned())
            .on_change(cx.listener(|_, checked: &bool, _, cx| {
                let enabled = *checked;
                PatternRegistry::mutate(cx, |col| {
                    col.master_enabled = enabled;
                });
            }));

        let action_buttons = vec![
            Button::new("pat-add-rule")
                .ghost()
                .icon(IconName::Plus)
                .with_size(Size::XSmall)
                .tooltip(t!("panel.pattern.add_pattern_tooltip").into_owned())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.start_new_pattern(None, window, cx);
                }))
                .into_any_element(),
            Button::new("pat-add-group")
                .ghost()
                .icon(IconName::Folder)
                .with_size(Size::XSmall)
                .tooltip(t!("panel.pattern.add_group_tooltip").into_owned())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.add_new_group(window, cx);
                }))
                .into_any_element(),
            Button::new("pat-import")
                .ghost()
                .icon(IconName::Import)
                .with_size(Size::XSmall)
                .tooltip(t!("panel.pattern.import_tooltip").into_owned())
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.emit(PatternPanelEvent::Import);
                }))
                .into_any_element(),
            Button::new("pat-export")
                .ghost()
                .icon(IconName::HardDriveDownload)
                .with_size(Size::XSmall)
                .disabled(total_rules == 0)
                .tooltip(t!("panel.pattern.export_tooltip").into_owned())
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.emit(PatternPanelEvent::Export);
                }))
                .into_any_element(),
        ];

        let mut rail_actions_opt: Option<Vec<AnyElement>> = None;
        let mut bar_switch_opt = None;
        let mut bar_badge_opt: Option<AnyElement> = None;
        let header = if is_horizontal {
            rail_actions_opt = Some(action_buttons);
            bar_switch_opt = Some(master_switch);
            bar_badge_opt = badge;
            None
        } else {
            let header_actions = h_flex().items_center().gap_1().child(master_switch).children(action_buttons);
            Some(crate::ui::panels::panel_header_for(
                crate::core::panel_layout::PanelId::Patterns,
                t!("panel.pattern.header").into_owned(),
                is_focused,
                &theme,
                badge,
                Some(header_actions.into_any_element()),
            ))
        };

        let new_rule_draft = self.form_draft.as_ref().filter(|d| d.editing_rule_id.is_none()).cloned();
        let new_rule_form = new_rule_draft.map(|draft| self.render_editor_form(&draft, &collection.groups, cx).into_any_element());
        let active_edit_rule_id = self.form_draft.as_ref().and_then(|d| d.editing_rule_id.clone());

        let mut list_content = v_flex().w_full().min_w_0();

        let mut visible_rule_count = 0usize;
        for (group_idx, group) in collection.groups.iter().enumerate() {
            let matching_rules: Vec<(usize, &PatternRule)> = group
                .rules
                .iter()
                .enumerate()
                .filter(|(_, r)| pattern_rule_matches_filter(r, &group.name, &filter_query) || active_edit_rule_id.as_deref() == Some(r.id.as_str()))
                .collect();
            let group_has_active_edit = active_edit_rule_id.as_deref().is_some_and(|rid| group.rules.iter().any(|r| r.id == rid));

            if !filter_query.trim().is_empty() && matching_rules.is_empty() {
                continue;
            }
            visible_rule_count += matching_rules.len();

            let gid = group.id.clone();
            let gname = group.name.clone();
            let renaming_input = self.group_rename.as_ref().filter(|s| s.group_id == group.id).map(|s| s.input.clone());
            let can_delete_group = collection.groups.len() > 1;

            let group_header = h_flex()
                .id(SharedString::from(format!("pat-grp-hdr-{}", group.id)))
                .w_full()
                .min_w_0()
                .px_2()
                .py_1()
                .gap_1()
                .items_center()
                .bg(theme.secondary.opacity(0.6))
                .border_b_1()
                .border_color(theme.border.opacity(0.6))
                .child(
                    Button::new(SharedString::from(format!("pat-grp-fold-{}", group.id)))
                        .ghost()
                        .icon(if group.collapsed { IconName::ChevronRight } else { IconName::ChevronDown })
                        .with_size(Size::XSmall)
                        .on_click(cx.listener({
                            let gid = gid.clone();
                            move |_, _, _, cx| {
                                PatternRegistry::mutate(cx, |col| {
                                    col.toggle_group_collapsed(&gid);
                                });
                            }
                        })),
                )
                .child(
                    Switch::new(SharedString::from(format!("pat-grp-sw-{}", group.id)))
                        .xsmall()
                        .checked(group.enabled)
                        .disabled(!master_enabled)
                        .on_change(cx.listener({
                            let gid = gid.clone();
                            move |_, _, _, cx| {
                                PatternRegistry::mutate(cx, |col| {
                                    col.toggle_group(&gid);
                                });
                            }
                        })),
                )
                .child(if let Some(rename_input) = renaming_input {
                    let save_gid = gid.clone();
                    h_flex()
                        .id(SharedString::from(format!("pat-grp-rename-box-{}", group.id)))
                        .key_context("GroupRename")
                        .on_action(cx.listener(|this, _: &CancelEdit, window, cx| {
                            this.cancel_edit(window, cx);
                        }))
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(div().flex_1().min_w_0().child(Input::new(&rename_input).xsmall()))
                        .child(
                            Button::new(SharedString::from(format!("pat-grp-save-{}", group.id)))
                                .ghost()
                                .icon(IconName::Check)
                                .with_size(Size::XSmall)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.commit_group_rename(Some(&save_gid), window, cx);
                                })),
                        )
                        .into_any_element()
                } else {
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .font_semibold()
                                .text_color(if master_enabled && group.enabled {
                                    theme.foreground
                                } else {
                                    theme.muted_foreground
                                })
                                .child(format!("{} ({})", group.name, group.rules.len())),
                        )
                        .into_any_element()
                })
                .child(
                    h_flex()
                        .items_center()
                        .gap_0p5()
                        .child(
                            Button::new(SharedString::from(format!("pat-grp-add-{}", group.id)))
                                .ghost()
                                .icon(IconName::Plus)
                                .with_size(Size::XSmall)
                                .tooltip(t!("panel.pattern.add_pattern_to_group_tooltip").into_owned())
                                .on_click(cx.listener({
                                    let gid = gid.clone();
                                    move |this, _, window, cx| {
                                        this.start_new_pattern(Some(gid.clone()), window, cx);
                                    }
                                })),
                        )
                        .child(
                            Button::new(SharedString::from(format!("pat-grp-rename-{}", group.id)))
                                .ghost()
                                .icon(IconName::PenLine)
                                .with_size(Size::XSmall)
                                .tooltip(t!("panel.pattern.rename_group_tooltip").into_owned())
                                .on_click(cx.listener({
                                    let gid = gid.clone();
                                    let gname = gname.clone();
                                    move |this, _, window, cx| {
                                        this.start_rename_group(&gid, &gname, window, cx);
                                    }
                                })),
                        )
                        .when(group_idx > 0, |el| {
                            let gid = gid.clone();
                            el.child(
                                Button::new(SharedString::from(format!("pat-grp-up-{gid}")))
                                    .ghost()
                                    .icon(IconName::ChevronUp)
                                    .with_size(Size::XSmall)
                                    .tooltip(t!("panel.pattern.move_up_tooltip").into_owned())
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        PatternRegistry::mutate(cx, |col| {
                                            col.move_group_up(&gid);
                                        });
                                    })),
                            )
                        })
                        .when(group_idx + 1 < collection.groups.len(), |el| {
                            let gid = gid.clone();
                            el.child(
                                Button::new(SharedString::from(format!("pat-grp-down-{gid}")))
                                    .ghost()
                                    .icon(IconName::ChevronDown)
                                    .with_size(Size::XSmall)
                                    .tooltip(t!("panel.pattern.move_down_tooltip").into_owned())
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        PatternRegistry::mutate(cx, |col| {
                                            col.move_group_down(&gid);
                                        });
                                    })),
                            )
                        })
                        .when(can_delete_group, |el| {
                            let gid = gid.clone();
                            el.child(
                                Button::new(SharedString::from(format!("pat-grp-del-{gid}")))
                                    .ghost()
                                    .icon(IconName::Delete)
                                    .with_size(Size::XSmall)
                                    .tooltip(t!("panel.pattern.delete_group_tooltip").into_owned())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if this.group_rename.as_ref().is_some_and(|s| s.group_id == gid) {
                                            this.group_rename = None;
                                        }
                                        let fallback_gid = PatternRegistry::mutate(cx, |col| {
                                            col.remove_group(&gid);
                                            col.groups.first().map(|g| g.id.clone()).unwrap_or_default()
                                        });
                                        let had_draft = this.form_draft.is_some();
                                        let prev_editing = this.form_draft.as_ref().and_then(|d| d.editing_rule_id.clone());
                                        reconcile_form_draft_after_group_delete(&mut this.form_draft, &gid, &fallback_gid);
                                        if had_draft && this.form_draft.is_none() && prev_editing.is_some() {
                                            this.close_color_pickers(cx);
                                        }
                                        cx.notify();
                                    })),
                            )
                        }),
                );

            list_content = list_content.child(group_header);

            if !group.collapsed || group_has_active_edit {
                for (rule_idx, rule) in matching_rules {
                    if group.collapsed && active_edit_rule_id.as_deref() != Some(rule.id.as_str()) {
                        continue;
                    }
                    list_content = list_content.child(self.render_rule_row(
                        group,
                        rule,
                        rule_idx,
                        group.rules.len(),
                        master_enabled,
                        has_editor,
                        editor_encoding,
                        &collection.groups,
                        cx,
                    ));
                }
            }
        }

        let empty_hint = if total_rules == 0 && self.form_draft.is_none() {
            if is_horizontal {
                Some(
                    h_flex()
                        .flex_1()
                        .w_full()
                        .min_h_0()
                        .p_3()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(t!("panel.pattern.empty_state").into_owned()),
                        )
                        .child(
                            Button::new("pat-empty-add")
                                .outline()
                                .with_size(Size::XSmall)
                                .icon(IconName::Plus)
                                .label(t!("panel.pattern.add_pattern_tooltip").into_owned())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.start_new_pattern(None, window, cx);
                                })),
                        )
                        .into_any_element(),
                )
            } else {
                Some(
                    v_flex()
                        .p_4()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(t!("panel.pattern.empty_state").into_owned()),
                        )
                        .child(
                            Button::new("pat-empty-add")
                                .outline()
                                .with_size(Size::XSmall)
                                .icon(IconName::Plus)
                                .label(t!("panel.pattern.add_pattern_tooltip").into_owned())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.start_new_pattern(None, window, cx);
                                })),
                        )
                        .into_any_element(),
                )
            }
        } else if !filter_query.trim().is_empty() && visible_rule_count == 0 {
            Some(
                v_flex()
                    .p_4()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(t!("panel.pattern.no_filter_matches").into_owned()),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };

        let root = v_flex()
            .id("pattern-panel")
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.focus_handle.focus(window, cx);
                }),
            )
            .on_action(cx.listener(|_this, _: &Dismiss, window, cx| {
                window.dispatch_action(Box::new(crate::actions::FocusHexView), cx);
            }))
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(theme.sidebar);

        if is_horizontal {
            let top_bar = h_flex()
                .w_full()
                .flex_shrink_0()
                .px_2()
                .py_1()
                .gap_2()
                .items_center()
                .border_b_1()
                .border_color(theme.border)
                .child(
                    div()
                        .flex_1()
                        .max_w(px(320.0))
                        .min_w(px(140.0))
                        .child(Input::new(&self.filter_input).xsmall().cleanable(true)),
                )
                .child(div().flex_1())
                .when_some(bar_switch_opt, |el, sw| el.child(sw))
                .when_some(bar_badge_opt, |el, b| el.child(div().flex_shrink_0().child(b)));

            let list_scroll = v_flex()
                .id("pattern-panel-scroll")
                .flex_1()
                .w_full()
                .min_w_0()
                .min_h_0()
                .overflow_y_scroll()
                .child(list_content)
                .when_some(empty_hint, |el, hint| el.child(hint));

            let body: AnyElement = if let Some(form) = new_rule_form {
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .w_full()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .id("pattern-form-scroll")
                            .w(px(340.0))
                            .flex_shrink_0()
                            .h_full()
                            .overflow_y_scroll()
                            .p_2()
                            .border_r_1()
                            .border_color(theme.border)
                            .child(form),
                    )
                    .child(list_scroll.h_full())
                    .into_any_element()
            } else {
                list_scroll.into_any_element()
            };

            let main_col = v_flex()
                .flex_1()
                .w_full()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .child(top_bar)
                .children(breaks_truncated_banner)
                .child(body);

            root.child(crate::ui::panels::panel_with_action_rail(
                crate::core::panel_layout::PanelId::Patterns,
                &theme,
                main_col,
                rail_actions_opt.unwrap_or_default(),
            ))
        } else {
            root.children(header)
                .child(
                    div()
                        .px_2()
                        .py_1p5()
                        .border_b_1()
                        .border_color(theme.border)
                        .child(Input::new(&self.filter_input).xsmall().cleanable(true)),
                )
                .children(breaks_truncated_banner)
                .when_some(new_rule_form, |el, form| {
                    el.child(
                        div()
                            .id("pattern-new-form-scroll")
                            .max_h(px(280.0))
                            .flex_shrink_0()
                            .overflow_y_scroll()
                            .p_2()
                            .border_b_1()
                            .border_color(theme.border)
                            .child(form),
                    )
                })
                .child(
                    div()
                        .id("pattern-panel-scroll")
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_y_scroll()
                        .child(list_content)
                        .when_some(empty_hint, |el, hint| el.child(hint)),
                )
        }
    }
}
