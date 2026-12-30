use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::ScrollBounce;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{ActiveTheme as _, Icon, VirtualListScrollHandle, h_flex, v_flex, v_virtual_list};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::fuzzy_matcher::FuzzyMatcher;
use crate::ui::dialogs::common::{
    PALETTE_LIST_HEIGHT, PALETTE_WIDTH, highlighted_styled_text, render_palette_empty_message, render_palette_footer_hints, render_shortcut_badge,
};
use crate::ui::icon::IconName;
use crate::ui::menus::{MenuEditorState, PaletteCommand};

actions!(command_palette, [SelectUp, SelectDown, PageUp, PageDown, Confirm, Cancel]);

const CONTEXT: &str = "CommandPalette";
const SINGLE_LINE_ROW_REM: f32 = 2.25;
const TWO_LINE_ROW_REM: f32 = 3.375;
const LIST_PADDING_REM: f32 = 0.25;

/// Registers keybindings for the command palette modal context.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", SelectUp, Some(CONTEXT)),
        KeyBinding::new("down", SelectDown, Some(CONTEXT)),
        KeyBinding::new("pageup", PageUp, Some(CONTEXT)),
        KeyBinding::new("pagedown", PageDown, Some(CONTEXT)),
        KeyBinding::new("enter", Confirm, Some(CONTEXT)),
        KeyBinding::new("escape", Cancel, Some(CONTEXT)),
    ]);
}

/// Filtered and scored item ready for display in the command palette.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandPaletteItem {
    pub command_index: usize,
    pub category: String,
    pub label: String,
    pub title: String,
    pub english_title: Option<String>,
    pub shortcut: Option<String>,
    pub is_executable: bool,
    pub score: i32,
    pub title_matches: Vec<usize>,
    pub english_title_matches: Vec<usize>,
}

#[derive(Clone)]
pub enum CommandPaletteEvent {
    Execute(Arc<dyn Fn() -> Box<dyn Action> + Send + Sync>),
    Cancel,
}

/// Pure helper that filters and ranks commands by query using fuzzy matching
/// against both the localized command title/label and any attached English alias.
pub fn filter_commands(commands: &[PaletteCommand], query: &str, state: &MenuEditorState) -> Vec<CommandPaletteItem> {
    let trimmed = query.trim();

    if trimmed.is_empty() {
        return commands
            .iter()
            .enumerate()
            .map(|(idx, cmd)| {
                let is_executable = cmd.is_executable(state);
                CommandPaletteItem {
                    command_index: idx,
                    category: cmd.category.to_string(),
                    label: cmd.label.to_string(),
                    title: cmd.title.to_string(),
                    english_title: cmd.english_title.as_ref().map(|s| s.to_string()),
                    shortcut: cmd.shortcut.as_ref().map(|s| s.to_string()),
                    is_executable,
                    score: if is_executable { 1 } else { 0 },
                    title_matches: Vec::new(),
                    english_title_matches: Vec::new(),
                }
            })
            .collect();
    }

    let mut matcher = FuzzyMatcher::new(trimmed);
    let mut scored: Vec<(i32, bool, usize, CommandPaletteItem)> = Vec::with_capacity(commands.len());

    for (idx, cmd) in commands.iter().enumerate() {
        let is_executable = cmd.is_executable(state);
        let title_str = cmd.title.as_ref();
        let label_str = cmd.label.as_ref();

        let title_match = matcher.score_match_with_positions(title_str);
        let label_match = matcher.score_match_with_positions(label_str);

        let (primary_score, title_matches) = match title_match {
            Some((score, positions)) => {
                // Extra bonus if the command label itself matched directly
                let label_bonus = if label_match.is_some() { 5 } else { 0 };
                (Some(score + label_bonus), positions)
            }
            None => (None, Vec::new()),
        };

        let (alias_score, english_title_matches) = if let Some(en_title) = cmd.english_title.as_deref() {
            let en_title_match = matcher.score_match_with_positions(en_title);
            let en_label_match = cmd.english_label.as_deref().and_then(|lbl| matcher.score_match_with_positions(lbl));
            match en_title_match {
                Some((score, positions)) => {
                    let label_bonus = if en_label_match.is_some() { 5 } else { 0 };
                    (Some(score + label_bonus), positions)
                }
                None => (None, Vec::new()),
            }
        } else {
            (None, Vec::new())
        };

        let Some((base_score, matched_primary)) = (match (primary_score, alias_score) {
            (Some(primary), Some(alias)) => Some((primary.max(alias), primary >= alias)),
            (Some(primary), None) => Some((primary, true)),
            (None, Some(alias)) => Some((alias, false)),
            (None, None) => None,
        }) else {
            continue;
        };

        let bonus = if is_executable { 10 } else { -20 };
        let final_score = base_score + bonus;

        scored.push((
            final_score,
            matched_primary,
            idx,
            CommandPaletteItem {
                command_index: idx,
                category: cmd.category.to_string(),
                label: cmd.label.to_string(),
                title: cmd.title.to_string(),
                english_title: cmd.english_title.as_ref().map(|s| s.to_string()),
                shortcut: cmd.shortcut.as_ref().map(|s| s.to_string()),
                is_executable,
                score: final_score,
                title_matches,
                english_title_matches,
            },
        ));
    }

    // Sort descending by score; prefer localized match on exact tie, then preserve declaration order
    scored.sort_by(|(s_a, p_a, idx_a, _), (s_b, p_b, idx_b, _)| s_b.cmp(s_a).then_with(|| p_b.cmp(p_a)).then_with(|| idx_a.cmp(idx_b)));

    scored.into_iter().map(|(_, _, _, item)| item).collect()
}

pub(crate) fn item_row_height_px(item: &CommandPaletteItem, rem_size: f32) -> f32 {
    if item.english_title.is_some() {
        rem_size * TWO_LINE_ROW_REM
    } else {
        rem_size * SINGLE_LINE_ROW_REM
    }
}

pub(crate) fn snap_to_device_pixel(value: f32, scale_factor: f32) -> f32 {
    if scale_factor <= 0.0 || !scale_factor.is_finite() {
        return value.round();
    }
    (value * scale_factor).round() / scale_factor
}

pub(crate) fn compute_row_heights(items: &[CommandPaletteItem], rem_size: f32, scale_factor: f32) -> Vec<f32> {
    items
        .iter()
        .map(|item| snap_to_device_pixel(item_row_height_px(item, rem_size), scale_factor))
        .collect()
}

pub(crate) fn compute_list_container_height(row_heights: &[f32], rem_size: f32, scale_factor: f32) -> f32 {
    let pad = snap_to_device_pixel(rem_size * LIST_PADDING_REM, scale_factor);
    let total = row_heights.iter().sum::<f32>() + pad * 2.0;
    total.min(PALETTE_LIST_HEIGHT)
}

pub(crate) fn first_enabled_index(items: &[CommandPaletteItem]) -> Option<usize> {
    items.iter().position(|item| item.is_executable)
}

pub(crate) fn step_executable_index(items: &[CommandPaletteItem], current: Option<usize>, step: isize) -> Option<usize> {
    let len = items.len();
    if len == 0 || step == 0 {
        return None;
    }

    let mut idx = current.unwrap_or_else(|| if step >= 0 { len.saturating_sub(1) } else { 0 }).min(len - 1);
    for _ in 0..len {
        idx = (idx as isize + step).rem_euclid(len as isize) as usize;
        if items[idx].is_executable {
            return Some(idx);
        }
    }
    None
}

pub(crate) fn page_executable_index(
    items: &[CommandPaletteItem],
    row_heights: &[f32],
    current: Option<usize>,
    viewport_height: f32,
    direction: isize,
) -> Option<usize> {
    let len = items.len();
    if len == 0 || direction == 0 {
        return None;
    }

    let start = match current {
        Some(idx) if idx < len => idx,
        _ => return first_enabled_index(items),
    };

    let target_distance = viewport_height.max(0.0);
    let mut distance = 0.0;
    let mut candidate = start;

    if direction > 0 {
        let mut cursor = start;
        while cursor + 1 < len {
            cursor += 1;
            distance += row_heights.get(cursor).copied().unwrap_or(0.0);
            if items[cursor].is_executable {
                candidate = cursor;
            }
            if distance >= target_distance {
                break;
            }
        }
        if !items[candidate].is_executable {
            // If no executable row fell within the page span, continue to the next executable row below.
            candidate = (start + 1..len).find(|&i| items[i].is_executable).unwrap_or(start);
        }
        // If we stopped inside a disabled block past candidate, advance to the last executable row only if none further.
        if candidate == start {
            candidate = (start + 1..len).find(|&i| items[i].is_executable).unwrap_or(start);
        }
    } else {
        let mut cursor = start;
        while cursor > 0 {
            cursor -= 1;
            distance += row_heights.get(cursor).copied().unwrap_or(0.0);
            if items[cursor].is_executable {
                candidate = cursor;
            }
            if distance >= target_distance {
                break;
            }
        }
        if candidate == start || !items[candidate].is_executable {
            candidate = (0..start).rev().find(|&i| items[i].is_executable).unwrap_or(start);
        }
    }

    items.get(candidate).is_some_and(|item| item.is_executable).then_some(candidate)
}

#[cfg(test)]
pub(crate) fn nearest_scroll_offset(row_heights: &[f32], target: usize, current_scroll_y: f32, viewport_height: f32) -> f32 {
    if target >= row_heights.len() {
        return current_scroll_y;
    }

    let mut top = 0.0;
    for &h in &row_heights[..target] {
        top += h;
    }
    let bottom = top + row_heights[target];
    let total: f32 = row_heights.iter().sum();

    let mut scroll_y = current_scroll_y;
    if top + scroll_y < 0.0 {
        scroll_y = -top;
    } else if bottom + scroll_y > viewport_height {
        scroll_y = viewport_height - bottom;
    }

    let min_scroll = (viewport_height - total).min(0.0);
    scroll_y.clamp(min_scroll, 0.0)
}

pub struct CommandPaletteModal {
    focus_handle: FocusHandle,
    query_input: Entity<InputState>,
    scroll_handle: VirtualListScrollHandle,
    all_commands: Vec<PaletteCommand>,
    filtered_items: Vec<CommandPaletteItem>,
    selected_index: Option<usize>,
    row_heights: Vec<f32>,
    row_sizes: Rc<Vec<Size<Pixels>>>,
    row_sizes_key: Option<(Pixels, f32)>,
    row_sizes_dirty: bool,
    last_mouse_position: Option<Point<Pixels>>,
    editor_state: MenuEditorState,
    query: String,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<CommandPaletteEvent> for CommandPaletteModal {}

impl Focusable for CommandPaletteModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.query_input.focus_handle(cx)
    }
}

impl CommandPaletteModal {
    pub fn new(commands: Vec<PaletteCommand>, editor_state: MenuEditorState, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = rust_i18n::t!("dialog.command_palette.placeholder").into_owned();
        let query_input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription = cx.subscribe_in(&query_input, window, |this, input, event: &InputEvent, _window, cx| {
            if matches!(event, InputEvent::Change) {
                let query = input.read(cx).value();
                this.update_query(query.as_ref(), cx);
            }
        });
        let filtered_items = filter_commands(&commands, "", &editor_state);
        let selected_index = first_enabled_index(&filtered_items);

        Self {
            focus_handle: cx.focus_handle(),
            query_input,
            scroll_handle: VirtualListScrollHandle::new(),
            all_commands: commands,
            filtered_items,
            selected_index,
            row_heights: Vec::new(),
            row_sizes: Rc::new(Vec::new()),
            row_sizes_key: None,
            row_sizes_dirty: true,
            last_mouse_position: None,
            editor_state,
            query: String::new(),
            _subscriptions: vec![subscription],
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.query_input.focus_handle(cx).focus(window, cx);
    }

    pub fn update_query(&mut self, query: &str, cx: &mut Context<Self>) {
        if self.query == query {
            return;
        }
        self.query = query.to_string();
        self.filtered_items = filter_commands(&self.all_commands, query, &self.editor_state);
        self.selected_index = first_enabled_index(&self.filtered_items);
        self.row_sizes_dirty = true;
        self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    pub fn confirm_index(&mut self, row_ix: usize, cx: &mut Context<Self>) {
        if let Some(item) = self.filtered_items.get(row_ix)
            && let Some(cmd) = self.all_commands.get(item.command_index)
            && item.is_executable
        {
            cx.emit(CommandPaletteEvent::Execute(cmd.action.clone()));
        }
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.emit(CommandPaletteEvent::Cancel);
    }

    fn ensure_row_sizes(&mut self, window: &Window) {
        let rem_size = window.rem_size();
        let scale_factor = window.scale_factor();
        let key = (rem_size, scale_factor);
        if !self.row_sizes_dirty && self.row_sizes_key == Some(key) {
            return;
        }

        let rem_px = rem_size.as_f32();
        let heights: Vec<f32> = self
            .filtered_items
            .iter()
            .map(|item| window.pixel_snap(px(item_row_height_px(item, rem_px))).as_f32())
            .collect();
        let sizes: Vec<Size<Pixels>> = heights.iter().map(|&h| size(px(0.0), px(h))).collect();

        self.row_heights = heights;
        self.row_sizes = Rc::new(sizes);
        self.row_sizes_key = Some(key);
        self.row_sizes_dirty = false;

        if let Some(selected) = self.selected_index {
            self.scroll_handle.scroll_to_item(selected, ScrollStrategy::Nearest);
        }
    }

    fn select_by(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(next) = step_executable_index(&self.filtered_items, self.selected_index, step) else {
            return;
        };
        self.selected_index = Some(next);
        // Always scroll even when `next` equals the prior index so a single enabled item scrolled off-screen is revealed.
        self.scroll_handle.scroll_to_item(next, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn page_by(&mut self, direction: isize, window: &Window, cx: &mut Context<Self>) {
        let rem_px = window.rem_size().as_f32();
        let scale_factor = window.scale_factor();
        let pad = window.pixel_snap(px(rem_px * LIST_PADDING_REM)).as_f32();

        let fallback_heights;
        let row_heights: &[f32] = if self.row_sizes_dirty || self.row_heights.len() != self.filtered_items.len() {
            fallback_heights = compute_row_heights(&self.filtered_items, rem_px, scale_factor);
            &fallback_heights
        } else {
            &self.row_heights
        };

        let bounds_height = self.scroll_handle.base_handle().bounds().size.height.as_f32();
        let viewport_height = if bounds_height > 0.0 {
            (bounds_height - pad * 2.0).max(0.0)
        } else {
            (PALETTE_LIST_HEIGHT - pad * 2.0).max(0.0)
        };

        let Some(next) = page_executable_index(&self.filtered_items, row_heights, self.selected_index, viewport_height, direction) else {
            return;
        };
        self.selected_index = Some(next);
        self.scroll_handle.scroll_to_item(next, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn on_action_select_up(&mut self, _: &SelectUp, _window: &mut Window, cx: &mut Context<Self>) {
        self.select_by(-1, cx);
    }

    fn on_action_select_down(&mut self, _: &SelectDown, _window: &mut Window, cx: &mut Context<Self>) {
        self.select_by(1, cx);
    }

    fn on_action_page_up(&mut self, _: &PageUp, window: &mut Window, cx: &mut Context<Self>) {
        self.page_by(-1, window, cx);
    }

    fn on_action_page_down(&mut self, _: &PageDown, window: &mut Window, cx: &mut Context<Self>) {
        self.page_by(1, window, cx);
    }

    fn on_action_confirm(&mut self, _: &Confirm, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(row_ix) = self.selected_index {
            self.confirm_index(row_ix, cx);
        }
    }

    fn on_action_cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if !self.query.is_empty() {
            self.query_input.update(cx, |input, cx| {
                input.set_value("", window, cx);
            });
            self.update_query("", cx);
            return;
        }
        self.cancel(cx);
    }

    fn on_row_mouse_move(&mut self, row_ix: usize, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.last_mouse_position == Some(position) {
            return;
        }
        self.last_mouse_position = Some(position);

        if self.filtered_items.get(row_ix).is_some_and(|item| item.is_executable) && self.selected_index != Some(row_ix) {
            self.selected_index = Some(row_ix);
            cx.notify();
        }
    }

    fn render_row(&self, row_ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(item) = self.filtered_items.get(row_ix) else {
            return div().into_any_element();
        };

        let theme = cx.theme();
        let is_executable = item.is_executable;
        let is_selected = is_executable && self.selected_index == Some(row_ix);
        let row_height = self
            .row_sizes
            .get(row_ix)
            .map(|s| s.height)
            .unwrap_or_else(|| window.pixel_snap(px(item_row_height_px(item, window.rem_size().as_f32()))));

        let (display_label, cat_matches, label_matches) = strip_category_prefix(&item.title, &item.category, &item.title_matches);
        let title_color = if is_executable {
            if is_selected { theme.accent_foreground } else { theme.foreground }
        } else {
            theme.muted_foreground
        };
        let highlight_color = if is_executable { theme.primary } else { theme.muted_foreground };
        let category_color = if is_executable { theme.primary } else { theme.muted_foreground };

        let primary_row = h_flex()
            .w_full()
            .min_w_0()
            .items_center()
            .gap_2()
            .overflow_hidden()
            .child(
                div()
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .text_xs()
                    .px_1p5()
                    .py_0p5()
                    .rounded_sm()
                    .bg(theme.secondary)
                    .text_color(category_color)
                    .child(highlighted_styled_text(&item.category, &cat_matches, highlight_color)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(title_color)
                    .truncate()
                    .child(highlighted_styled_text(display_label, &label_matches, highlight_color)),
            );

        let left_content = if let Some(en_title) = item.english_title.as_deref() {
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .overflow_hidden()
                .child(primary_row)
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .truncate()
                        .child(highlighted_styled_text(en_title, &item.english_title_matches, highlight_color)),
                )
                .into_any_element()
        } else {
            primary_row.flex_1().into_any_element()
        };

        div()
            .id(("command-palette-row", row_ix))
            .role(Role::ListBoxOption)
            .aria_selected(is_selected)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_2()
            .w_full()
            .h(row_height)
            .px_2()
            .rounded(theme.radius)
            .overflow_hidden()
            .when(is_selected, |el| el.bg(theme.accent).text_color(theme.accent_foreground))
            .when(is_executable, |el| {
                el.cursor_default()
                    .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _window, cx| {
                        this.on_row_mouse_move(row_ix, event.position, cx);
                    }))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.confirm_index(row_ix, cx);
                    }))
            })
            .child(left_content)
            .child(
                h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .when_some(item.shortcut.as_ref(), |el, sc| el.child(render_shortcut_badge(sc)))
                    .when(!is_executable, |el| {
                        el.child(
                            div()
                                .whitespace_nowrap()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(rust_i18n::t!("dialog.command_palette.unavailable").into_owned()),
                        )
                    }),
            )
            .into_any_element()
    }
}

/// Splits a command `title` of the form `"{category}: {rest}"` into `(rest, category_matches, rest_matches)`
/// so the category badge and command label can be highlighted independently without repeating the category text.
pub(crate) fn strip_category_prefix<'a>(title: &'a str, category: &str, title_matches: &[usize]) -> (&'a str, Vec<usize>, Vec<usize>) {
    let prefix_len = category.len();
    if title.starts_with(category) && title[prefix_len..].starts_with(": ") {
        let rest_offset = prefix_len + 2;
        let mut cat_matches = Vec::new();
        let mut rest_matches = Vec::new();
        for &pos in title_matches {
            if pos < prefix_len {
                cat_matches.push(pos);
            } else if pos >= rest_offset {
                rest_matches.push(pos - rest_offset);
            }
        }
        (&title[rest_offset..], cat_matches, rest_matches)
    } else {
        (title, Vec::new(), title_matches.to_vec())
    }
}

impl Render for CommandPaletteModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_row_sizes(window);

        let theme = cx.theme().clone();
        let count = self.filtered_items.len();
        let count_label = if count == 1 {
            rust_i18n::t!("dialog.command_palette.count_one").into_owned()
        } else {
            rust_i18n::t!("dialog.command_palette.count_other", count = count).into_owned()
        };

        let list_section = if self.filtered_items.is_empty() {
            div()
                .w_full()
                .h(px(PALETTE_LIST_HEIGHT))
                .child(render_palette_empty_message(&rust_i18n::t!("dialog.command_palette.empty"), &theme))
                .into_any_element()
        } else {
            let list_height = compute_list_container_height(&self.row_heights, window.rem_size().as_f32(), window.scale_factor());
            let row_sizes = self.row_sizes.clone();
            v_flex()
                .id("command-palette-list-container")
                .role(Role::ListBox)
                .relative()
                .w_full()
                .h(px(list_height))
                .overflow_hidden()
                .child(
                    v_virtual_list(cx.entity(), "command-palette-list", row_sizes, |this, visible_range, window, cx| {
                        visible_range.map(|row_ix| this.render_row(row_ix, window, cx)).collect::<Vec<_>>()
                    })
                    .p_1()
                    .with_sizing_behavior(ListSizingBehavior::Auto)
                    .track_scroll(&self.scroll_handle)
                    .map(|list| ScrollBounce::new("command-palette-scroll-bounce", &self.scroll_handle, list)),
                )
                .child(Scrollbar::vertical(&self.scroll_handle))
                .into_any_element()
        };

        div()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_event, _window, cx| {
                cx.stop_propagation();
            })
            .child(
                v_flex()
                    .id("command-palette")
                    .key_context(CONTEXT)
                    .track_focus(&self.focus_handle)
                    .on_action(cx.listener(Self::on_action_select_up))
                    .on_action(cx.listener(Self::on_action_select_down))
                    .on_action(cx.listener(Self::on_action_page_up))
                    .on_action(cx.listener(Self::on_action_page_down))
                    .on_action(cx.listener(Self::on_action_confirm))
                    .on_action(cx.listener(Self::on_action_cancel))
                    .w(px(PALETTE_WIDTH))
                    .overflow_hidden()
                    .bg(theme.popover)
                    .text_color(theme.popover_foreground)
                    .rounded(theme.radius_lg)
                    .border_1()
                    .border_color(theme.border)
                    .child(
                        div().flex_none().px_3().border_b_1().border_color(theme.border).child(
                            Input::new(&self.query_input)
                                .prefix(Icon::new(IconName::Search).text_color(theme.muted_foreground))
                                .appearance(false)
                                .p_0(),
                        ),
                    )
                    .child(list_section)
                    .child(
                        h_flex()
                            .flex_none()
                            .items_center()
                            .justify_between()
                            .w_full()
                            .px_3()
                            .py_1p5()
                            .border_t_1()
                            .border_color(theme.border)
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(render_palette_footer_hints())
                            .child(count_label),
                    ),
            )
    }
}

#[cfg(test)]
mod tests;
