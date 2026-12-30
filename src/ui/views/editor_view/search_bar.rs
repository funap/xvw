use crate::core::encoding::Encoding;
use crate::core::format::HexCase;
use crate::core::search::{SearchMode, TextSearchFlags};
use crate::settings::SearchSettings;
use crate::settings::language::Language;
use crate::ui::components::EventInterceptionExt;
use crate::ui::icon::IconName;
use crate::ui::panels::search_panel::SearchModeExt;
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, Sizable, Size,
    button::{Button, ButtonVariants},
    input::{self, Input, InputState},
};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, KeyBinding, Render, Subscription, Task, Window, actions, div, px};
use rust_i18n::t;

use super::history::InputHistory;

const MAX_HISTORY_ENTRIES: usize = 30;
pub(super) const MAX_PREFILL_SELECTION_BYTES: usize = 64;

actions!(
    search_bar,
    [
        SearchBarEnter,
        SearchBarShiftEnter,
        SearchBarSwitchFocus,
        SearchDismiss,
        SearchHistoryPrev,
        SearchHistoryNext
    ]
);

fn is_search_nav_disabled(is_query_empty: bool, status: &SearchMatchStatus) -> bool {
    is_query_empty || matches!(status, SearchMatchStatus::Error(_) | SearchMatchStatus::Count { total: 0, .. })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchWrappedNotice {
    Top,
    Bottom,
}

impl SearchWrappedNotice {
    fn label(self) -> String {
        match self {
            Self::Top => t!("view.search_bar.wrapped_to_top").into_owned(),
            Self::Bottom => t!("view.search_bar.wrapped_to_bottom").into_owned(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SearchMatchStatus {
    #[default]
    None,
    Scanning,
    Count {
        current: Option<usize>,
        total: usize,
        truncated: bool,
    },
    Error(String),
}

pub enum SearchBarEvent {
    IncrementalSearch {
        query: String,
        mode: SearchMode,
        flags: TextSearchFlags,
    },
    Next {
        query: String,
        mode: SearchMode,
        flags: TextSearchFlags,
    },
    Prev {
        query: String,
        mode: SearchMode,
        flags: TextSearchFlags,
    },
    Replace {
        query: String,
        mode: SearchMode,
        flags: TextSearchFlags,
        replacement: String,
    },
    ReplaceAll {
        query: String,
        mode: SearchMode,
        flags: TextSearchFlags,
        replacement: String,
    },
    Dismiss,
}

/// Formats selected document bytes for pre-filling the Find input (capped at `MAX_PREFILL_SELECTION_BYTES`).
pub(crate) fn format_selection_for_find(bytes: &[u8], mode: SearchMode, encoding: Encoding, hex_case: HexCase) -> Option<String> {
    if bytes.is_empty() || bytes.len() > MAX_PREFILL_SELECTION_BYTES {
        return None;
    }
    match mode {
        SearchMode::Hex => {
            let digits = hex_case.digits();
            let mut out = String::with_capacity(bytes.len() * 3);
            for (i, &b) in bytes.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                out.push(digits[(b >> 4) as usize] as char);
                out.push(digits[(b & 0x0F) as usize] as char);
            }
            Some(out)
        }
        SearchMode::Text => {
            let mut decoded = String::new();
            let mut pos = 0;
            while pos < bytes.len() {
                let (ch, len) = encoding.decode_char_at(bytes, pos)?;
                if len == 0 || ch.is_control() || ch == '\u{FFFD}' {
                    return None;
                }
                decoded.push(ch);
                pos += len;
            }
            if decoded.is_empty() { None } else { Some(decoded) }
        }
    }
}

/// Formats a compact match counter label for the Find bar.
pub(super) fn format_match_status_label(status: &SearchMatchStatus) -> Option<String> {
    match status {
        SearchMatchStatus::None | SearchMatchStatus::Error(_) => None,
        SearchMatchStatus::Scanning => Some("...".to_string()),
        SearchMatchStatus::Count { total: 0, .. } => Some(t!("view.search_bar.no_results").into_owned()),
        SearchMatchStatus::Count {
            current: Some(idx),
            total,
            truncated: false,
        } => Some(format!("{}/{}", idx + 1, total)),
        SearchMatchStatus::Count {
            current: Some(idx),
            total,
            truncated: true,
        } => Some(format!("{}/{}+", idx + 1, total)),
        SearchMatchStatus::Count {
            current: None,
            total,
            truncated: false,
        } => Some(t!("view.search_bar.found_count", total = total).into_owned()),
        SearchMatchStatus::Count {
            current: None,
            total,
            truncated: true,
        } => Some(format!("{total}+")),
    }
}

fn replace_placeholder(mode: SearchMode) -> String {
    match mode {
        SearchMode::Hex => t!("view.search_bar.replace_placeholder_hex").into_owned(),
        SearchMode::Text => t!("view.search_bar.replace_placeholder_text").into_owned(),
    }
}

pub struct SearchBar {
    focus_handle: FocusHandle,
    input: Entity<InputState>,
    replace_input: Entity<InputState>,
    mode: SearchMode,
    flags: TextSearchFlags,
    replace_visible: bool,
    is_read_only: bool,
    match_status: SearchMatchStatus,
    wrapped_notice: Option<SearchWrappedNotice>,
    replace_error: Option<String>,
    find_history: InputHistory,
    replace_history: InputHistory,
    suppress_find_history_reset: bool,
    suppress_replace_history_reset: bool,
    debounce_task: Option<Task<()>>,
    _language_subscription: Subscription,
    _search_settings_subscription: Subscription,
}

impl EventEmitter<SearchBarEvent> for SearchBar {}

impl SearchBar {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(SearchMode::Hex.placeholder()));
        let replace_input = cx.new(|cx| InputState::new(window, cx).placeholder(replace_placeholder(SearchMode::Hex)));

        // Subscribe to find input changes with debouncing
        cx.subscribe(&input, |this, input, event: &input::InputEvent, cx| {
            if let input::InputEvent::Change = event {
                if !this.suppress_find_history_reset {
                    this.find_history.reset_navigation();
                }
                this.wrapped_notice = None;
                this.replace_error = None;
                let query = input.read(cx).value().to_string();
                let mode = this.mode;
                let flags = this.flags;

                // Cancel previous debounce task
                this.debounce_task = None;

                // Empty query updates immediately without waiting for debounce
                if query.is_empty() {
                    this.match_status = SearchMatchStatus::None;
                    cx.emit(SearchBarEvent::IncrementalSearch { query, mode, flags });
                    cx.notify();
                    return;
                }

                // Start new debounce task (200ms)
                let task = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(200)).await;
                    if let Some(this) = this.upgrade() {
                        this.update(cx, |_this, cx| {
                            cx.emit(SearchBarEvent::IncrementalSearch { query, mode, flags });
                            cx.notify();
                        });
                    }
                });
                this.debounce_task = Some(task);
                cx.notify();
            }
        })
        .detach();

        cx.subscribe(&replace_input, |this, _input, event: &input::InputEvent, cx| {
            if let input::InputEvent::Change = event {
                if !this.suppress_replace_history_reset {
                    this.replace_history.reset_navigation();
                }
                this.replace_error = None;
                cx.notify();
            }
        })
        .detach();

        let _language_subscription = cx.observe_global_in::<Language>(window, |this, window, cx| {
            let find_ph = this.mode.placeholder();
            let replace_ph = replace_placeholder(this.mode);
            this.input.update(cx, |input, cx| {
                input.set_placeholder(find_ph, window, cx);
            });
            this.replace_input.update(cx, |input, cx| {
                input.set_placeholder(replace_ph, window, cx);
            });
            cx.notify();
        });

        let _search_settings_subscription = cx.observe_global::<SearchSettings>(|this, cx| {
            if this.mode != SearchMode::Text || this.input.read(cx).value().is_empty() {
                let case_insensitive = SearchSettings::case_insensitive_from(cx);
                if this.flags.case_insensitive != case_insensitive {
                    this.flags.case_insensitive = case_insensitive;
                    cx.notify();
                }
            }
        });

        Self {
            focus_handle,
            input,
            replace_input,
            mode: SearchMode::Hex,
            flags: TextSearchFlags {
                case_insensitive: SearchSettings::case_insensitive_from(cx),
                ..TextSearchFlags::default()
            },
            replace_visible: false,
            is_read_only: false,
            match_status: SearchMatchStatus::None,
            wrapped_notice: None,
            replace_error: None,
            find_history: InputHistory::new(MAX_HISTORY_ENTRIES),
            replace_history: InputHistory::new(MAX_HISTORY_ENTRIES),
            suppress_find_history_reset: false,
            suppress_replace_history_reset: false,
            debounce_task: None,
            _language_subscription,
            _search_settings_subscription,
        }
    }

    pub fn focus_and_select_all(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    pub fn focus_replace_and_select_all(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    fn toggle_input_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.replace_visible {
            return;
        }
        if self.is_replace_focused(window, cx) {
            self.focus_and_select_all(window, cx);
        } else {
            self.focus_replace_and_select_all(window, cx);
        }
    }

    pub fn set_query_and_select_all(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.debounce_task = None;
        self.wrapped_notice = None;
        self.replace_error = None;
        self.suppress_find_history_reset = true;
        self.input.update(cx, |input, cx| {
            input.set_value(query.to_string(), window, cx);
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        self.suppress_find_history_reset = false;
        self.find_history.reset_navigation();
        // Cancel the debounced timer started by set_value's Change event and emit immediately.
        self.debounce_task = None;
        cx.emit(SearchBarEvent::IncrementalSearch {
            query: query.to_string(),
            mode: self.mode,
            flags: self.flags,
        });
        cx.notify();
    }

    pub fn is_find_focused(&self, window: &Window, cx: &App) -> bool {
        self.input.read(cx).focus_handle(cx).is_focused(window)
    }

    pub fn is_replace_focused(&self, window: &Window, cx: &App) -> bool {
        self.replace_input.read(cx).focus_handle(cx).is_focused(window)
    }

    pub fn query(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    pub fn mode(&self) -> SearchMode {
        self.mode
    }

    pub fn flags(&self) -> TextSearchFlags {
        self.flags
    }

    pub fn replace_visible(&self) -> bool {
        self.replace_visible
    }

    pub fn set_replace_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.replace_visible != visible {
            self.replace_visible = visible;
            if !visible {
                self.replace_error = None;
            }
            cx.notify();
        }
    }

    pub fn set_read_only(&mut self, is_read_only: bool, cx: &mut Context<Self>) {
        if self.is_read_only != is_read_only {
            self.is_read_only = is_read_only;
            cx.notify();
        }
    }

    pub fn set_match_status(&mut self, status: SearchMatchStatus, cx: &mut Context<Self>) {
        if self.match_status != status {
            self.match_status = status;
            cx.notify();
        }
    }

    pub fn set_wrapped_notice(&mut self, notice: Option<SearchWrappedNotice>, cx: &mut Context<Self>) {
        if self.wrapped_notice != notice {
            self.wrapped_notice = notice;
            cx.notify();
        }
    }

    pub fn set_replace_error(&mut self, error: Option<String>, cx: &mut Context<Self>) {
        if self.replace_error != error {
            self.replace_error = error;
            cx.notify();
        }
    }

    fn emit_next(&mut self, cx: &mut Context<Self>) {
        self.debounce_task = None;
        let query = self.input.read(cx).value().to_string();
        self.find_history.push(&query);
        cx.emit(SearchBarEvent::Next {
            query,
            mode: self.mode,
            flags: self.flags,
        });
    }

    fn emit_prev(&mut self, cx: &mut Context<Self>) {
        self.debounce_task = None;
        let query = self.input.read(cx).value().to_string();
        self.find_history.push(&query);
        cx.emit(SearchBarEvent::Prev {
            query,
            mode: self.mode,
            flags: self.flags,
        });
    }

    fn emit_replace(&mut self, cx: &mut Context<Self>) {
        if self.is_read_only {
            return;
        }
        self.debounce_task = None;
        let query = self.input.read(cx).value().to_string();
        let replacement = self.replace_input.read(cx).value().to_string();
        self.find_history.push(&query);
        self.replace_history.push(&replacement);
        cx.emit(SearchBarEvent::Replace {
            query,
            mode: self.mode,
            flags: self.flags,
            replacement,
        });
    }

    fn emit_replace_all(&mut self, cx: &mut Context<Self>) {
        if self.is_read_only {
            return;
        }
        self.debounce_task = None;
        let query = self.input.read(cx).value().to_string();
        let replacement = self.replace_input.read(cx).value().to_string();
        self.find_history.push(&query);
        self.replace_history.push(&replacement);
        cx.emit(SearchBarEvent::ReplaceAll {
            query,
            mode: self.mode,
            flags: self.flags,
            replacement,
        });
    }

    fn on_mode_change(&mut self, mode: SearchMode, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = mode;
        self.debounce_task = None;
        self.wrapped_notice = None;
        self.replace_error = None;
        self.input.update(cx, |input, cx| {
            input.set_placeholder(mode.placeholder(), window, cx);
        });
        self.replace_input.update(cx, |input, cx| {
            input.set_placeholder(replace_placeholder(mode), window, cx);
        });
        let query = self.input.read(cx).value().to_string();
        cx.emit(SearchBarEvent::IncrementalSearch {
            query,
            mode: self.mode,
            flags: self.flags,
        });
        cx.notify();
    }

    pub fn sync_case_sensitivity_from_settings(&mut self, cx: &mut Context<Self>) {
        let case_insensitive = SearchSettings::case_insensitive_from(cx);
        if self.flags.case_insensitive != case_insensitive {
            self.flags.case_insensitive = case_insensitive;
            self.debounce_task = None;
            self.wrapped_notice = None;
            cx.notify();
        }
    }

    fn toggle_case_insensitive(&mut self, cx: &mut Context<Self>) {
        self.flags.case_insensitive = !self.flags.case_insensitive;
        SearchSettings::persist_case_insensitive(self.flags.case_insensitive, cx);
        self.debounce_task = None;
        self.wrapped_notice = None;
        let query = self.input.read(cx).value().to_string();
        cx.emit(SearchBarEvent::IncrementalSearch {
            query,
            mode: self.mode,
            flags: self.flags,
        });
        cx.notify();
    }

    fn toggle_regex(&mut self, cx: &mut Context<Self>) {
        self.flags.regex = !self.flags.regex;
        self.debounce_task = None;
        self.wrapped_notice = None;
        let query = self.input.read(cx).value().to_string();
        cx.emit(SearchBarEvent::IncrementalSearch {
            query,
            mode: self.mode,
            flags: self.flags,
        });
        cx.notify();
    }

    fn navigate_history(&mut self, older: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_find_focused(window, cx) {
            let current = self.input.read(cx).value().to_string();
            let entry = if older { self.find_history.prev(&current) } else { self.find_history.next() }.map(str::to_string);
            if let Some(value) = entry {
                self.suppress_find_history_reset = true;
                self.input.update(cx, |input, cx| {
                    input.set_value(value.clone(), window, cx);
                });
                self.suppress_find_history_reset = false;
                self.debounce_task = None;
                cx.emit(SearchBarEvent::IncrementalSearch {
                    query: value,
                    mode: self.mode,
                    flags: self.flags,
                });
                cx.notify();
            }
        } else if self.is_replace_focused(window, cx) {
            let current = self.replace_input.read(cx).value().to_string();
            let entry = if older {
                self.replace_history.prev(&current)
            } else {
                self.replace_history.next()
            }
            .map(str::to_string);
            if let Some(value) = entry {
                self.suppress_replace_history_reset = true;
                self.replace_input.update(cx, |input, cx| {
                    input.set_value(value, window, cx);
                });
                self.suppress_replace_history_reset = false;
                cx.notify();
            }
        }
    }
}

impl Focusable for SearchBar {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

const GUTTER_WIDTH: f32 = 24.0;
const ACTION_COL_WIDTH: f32 = 128.0;
const REPLACE_ALL_WIDTH: f32 = 44.0;
const COL_GAP: f32 = 6.0;

impl Render for SearchBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let is_query_empty = self.input.read(cx).value().is_empty();
        let match_label = format_match_status_label(&self.match_status);
        let is_zero_matches = matches!(self.match_status, SearchMatchStatus::Count { total: 0, .. });
        let query_error = match &self.match_status {
            SearchMatchStatus::Error(msg) => Some(msg.clone()),
            _ => None,
        };
        let replace_disabled = self.is_read_only || is_query_empty || query_error.is_some();
        let nav_disabled = is_search_nav_disabled(is_query_empty, &self.match_status);
        let replace_shortcut = if cfg!(target_os = "macos") { "Option+Cmd+F" } else { "Ctrl+H" };
        let replace_toggle_tooltip = t!("view.search_bar.toggle_replace_tooltip", shortcut = replace_shortcut).into_owned();

        let header_strip = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_2()
            .py_1()
            .bg(theme.secondary.opacity(0.35))
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .p(px(2.0))
                            .rounded_md()
                            .bg(theme.background)
                            .border_1()
                            .border_color(theme.border)
                            .child(
                                if self.mode == SearchMode::Hex {
                                    Button::new("hex_mode")
                                        .label(t!("panel.search.mode_hex").into_owned())
                                        .primary()
                                        .with_size(Size::XSmall)
                                } else {
                                    Button::new("hex_mode")
                                        .label(t!("panel.search.mode_hex").into_owned())
                                        .ghost()
                                        .with_size(Size::XSmall)
                                }
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.on_mode_change(SearchMode::Hex, window, cx);
                                })),
                            )
                            .child(
                                if self.mode == SearchMode::Text {
                                    Button::new("text_mode")
                                        .label(t!("panel.search.mode_text").into_owned())
                                        .primary()
                                        .with_size(Size::XSmall)
                                } else {
                                    Button::new("text_mode")
                                        .label(t!("panel.search.mode_text").into_owned())
                                        .ghost()
                                        .with_size(Size::XSmall)
                                }
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.on_mode_change(SearchMode::Text, window, cx);
                                })),
                            ),
                    )
                    .when(self.mode == SearchMode::Text, |el| {
                        let match_case = !self.flags.case_insensitive;
                        let regex_enabled = self.flags.regex;
                        el.child(div().w(px(1.0)).h(px(14.0)).bg(theme.border))
                            .child(
                                if match_case {
                                    Button::new("match_case").label("Aa").primary().with_size(Size::XSmall)
                                } else {
                                    Button::new("match_case").label("Aa").ghost().with_size(Size::XSmall)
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
                                    Button::new("regex_mode").label(".*").primary().with_size(Size::XSmall)
                                } else {
                                    Button::new("regex_mode").label(".*").ghost().with_size(Size::XSmall)
                                }
                                .tooltip(t!("panel.search.regex_tooltip").into_owned())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_regex(cx);
                                })),
                            )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .when_some(self.wrapped_notice, |el, notice| {
                        el.child(
                            div()
                                .px_1p5()
                                .py(px(1.0))
                                .rounded_sm()
                                .bg(theme.secondary)
                                .text_xs()
                                .whitespace_nowrap()
                                .text_color(theme.muted_foreground)
                                .child(notice.label()),
                        )
                    })
                    .when_some(match_label, |el, label| {
                        el.child(
                            div()
                                .px_1p5()
                                .py(px(1.0))
                                .rounded_sm()
                                .when(is_zero_matches, |d| d.bg(theme.danger.opacity(0.12)))
                                .text_xs()
                                .whitespace_nowrap()
                                .text_color(if is_zero_matches { theme.danger } else { theme.muted_foreground })
                                .child(label),
                        )
                    })
                    .child(
                        Button::new("close")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Close)
                            .tooltip(t!("view.search_bar.close_tooltip").into_owned())
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.emit(SearchBarEvent::Dismiss);
                            })),
                    ),
            );

        let find_row = div()
            .flex()
            .items_center()
            .gap(px(COL_GAP))
            .child(
                div().w(px(GUTTER_WIDTH)).flex_shrink_0().flex().items_center().justify_center().child(
                    Button::new("toggle_replace")
                        .ghost()
                        .xsmall()
                        .icon(if self.replace_visible {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .tooltip(replace_toggle_tooltip)
                        .on_click(cx.listener(|this, _, window, cx| {
                            let next = !this.replace_visible;
                            this.set_replace_visible(next, cx);
                            if next {
                                this.focus_replace_and_select_all(window, cx);
                            } else {
                                this.focus_and_select_all(window, cx);
                            }
                        })),
                ),
            )
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.input)
                        .small()
                        .prefix(Icon::new(IconName::Search).size_3p5().text_color(theme.muted_foreground))
                        .cleanable(true),
                ),
            )
            .child(
                div()
                    .w(px(ACTION_COL_WIDTH))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div().flex_1().child(
                            Button::new("prev")
                                .w_full()
                                .small()
                                .icon(IconName::ChevronUp)
                                .disabled(nav_disabled)
                                .tooltip(t!("view.search_bar.prev_match_tooltip").into_owned())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.emit_prev(cx);
                                })),
                        ),
                    )
                    .child(
                        div().flex_1().child(
                            Button::new("next")
                                .w_full()
                                .small()
                                .icon(IconName::ChevronDown)
                                .disabled(nav_disabled)
                                .tooltip(t!("view.search_bar.next_match_tooltip").into_owned())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.emit_next(cx);
                                })),
                        ),
                    ),
            );

        let replace_row = self.replace_visible.then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(COL_GAP))
                .child(div().w(px(GUTTER_WIDTH)).flex_shrink_0())
                .child(
                    div().flex_1().min_w_0().child(
                        Input::new(&self.replace_input)
                            .small()
                            .prefix(Icon::new(IconName::Replace).size_3p5().text_color(theme.muted_foreground))
                            .cleanable(true),
                    ),
                )
                .child(
                    div()
                        .w(px(ACTION_COL_WIDTH))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            div().flex_1().child(
                                Button::new("replace_one")
                                    .w_full()
                                    .label(t!("view.search_bar.replace_btn").into_owned())
                                    .small()
                                    .disabled(replace_disabled)
                                    .tooltip(if self.is_read_only {
                                        t!("view.search_bar.file_read_only").into_owned()
                                    } else {
                                        t!("view.search_bar.replace_one_tooltip").into_owned()
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.emit_replace(cx);
                                    })),
                            ),
                        )
                        .child(
                            div().w(px(REPLACE_ALL_WIDTH)).flex_shrink_0().child(
                                Button::new("replace_all")
                                    .w_full()
                                    .label(t!("view.search_bar.replace_all_btn").into_owned())
                                    .small()
                                    .disabled(replace_disabled)
                                    .tooltip(if self.is_read_only {
                                        t!("view.search_bar.file_read_only").into_owned()
                                    } else {
                                        t!("view.search_bar.replace_all_tooltip").into_owned()
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.emit_replace_all(cx);
                                    })),
                            ),
                        ),
                )
        });

        let feedback_row = if let Some(err) = query_error.or_else(|| self.replace_error.clone()) {
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .pl(px(GUTTER_WIDTH + COL_GAP))
                    .text_xs()
                    .text_color(theme.danger)
                    .child(Icon::new(IconName::CircleAlert).size_3().text_color(theme.danger))
                    .child(err),
            )
        } else if self.replace_visible && self.is_read_only {
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .pl(px(GUTTER_WIDTH + COL_GAP))
                    .text_xs()
                    .text_color(theme.warning)
                    .child(Icon::new(IconName::TriangleAlert).size_3().text_color(theme.warning))
                    .child(t!("view.search_bar.read_only_banner").into_owned()),
            )
        } else {
            None
        };

        div()
            .flex()
            .flex_col()
            .w(px(500.0))
            .max_w_full()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .rounded_lg()
            .shadow_xl()
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .key_context("SearchBar")
            .occlude_and_block_input()
            .on_action(cx.listener(|this, _: &SearchBarEnter, window, cx| {
                if this.is_replace_focused(window, cx) {
                    this.emit_replace(cx);
                } else {
                    this.emit_next(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SearchBarShiftEnter, _, cx| {
                this.emit_prev(cx);
            }))
            .on_action(cx.listener(|this, _: &crate::actions::SearchNext, _, cx| {
                this.emit_next(cx);
            }))
            .on_action(cx.listener(|this, _: &crate::actions::SearchPrev, _, cx| {
                this.emit_prev(cx);
            }))
            .on_action(cx.listener(|_, _: &SearchDismiss, _, cx| {
                cx.emit(SearchBarEvent::Dismiss);
            }))
            .on_action(cx.listener(|this, _: &SearchHistoryPrev, window, cx| {
                this.navigate_history(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SearchHistoryNext, window, cx| {
                this.navigate_history(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SearchBarSwitchFocus, window, cx| {
                this.toggle_input_focus(window, cx);
            }))
            .child(header_strip)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .p_2()
                    .child(find_row)
                    .children(replace_row)
                    .children(feedback_row),
            )
    }
}

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", SearchBarEnter, Some("SearchBar")),
        KeyBinding::new("shift-enter", SearchBarShiftEnter, Some("SearchBar")),
        KeyBinding::new("escape", SearchDismiss, Some("SearchBar")),
        KeyBinding::new("tab", SearchBarSwitchFocus, Some("SearchBar > Input")),
        KeyBinding::new("shift-tab", SearchBarSwitchFocus, Some("SearchBar > Input")),
        KeyBinding::new("tab", SearchBarSwitchFocus, Some("SearchBar")),
        KeyBinding::new("shift-tab", SearchBarSwitchFocus, Some("SearchBar")),
        KeyBinding::new("up", SearchHistoryPrev, Some("SearchBar > Input")),
        KeyBinding::new("down", SearchHistoryNext, Some("SearchBar > Input")),
    ]);
}

#[cfg(test)]
mod tests {
    use super::{SearchMatchStatus, is_search_nav_disabled};

    #[test]
    fn test_is_search_nav_disabled() {
        assert!(is_search_nav_disabled(true, &SearchMatchStatus::None));
        assert!(is_search_nav_disabled(
            true,
            &SearchMatchStatus::Count {
                current: Some(1),
                total: 3,
                truncated: false,
            }
        ));
        assert!(is_search_nav_disabled(false, &SearchMatchStatus::Error("bad regex".into())));
        assert!(is_search_nav_disabled(
            false,
            &SearchMatchStatus::Count {
                current: None,
                total: 0,
                truncated: false,
            }
        ));
        assert!(!is_search_nav_disabled(false, &SearchMatchStatus::None));
        assert!(!is_search_nav_disabled(false, &SearchMatchStatus::Scanning));
        assert!(!is_search_nav_disabled(
            false,
            &SearchMatchStatus::Count {
                current: Some(1),
                total: 3,
                truncated: false,
            }
        ));
    }
}
