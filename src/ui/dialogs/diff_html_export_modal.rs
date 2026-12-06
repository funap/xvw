use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{self, Input, InputState};
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Disableable, Icon, IndexPath, Selectable as _, Side, Sizable, Size, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::diff::DiffResult;
use crate::core::diff_export::{
    DiffHtmlDisplayConfig, DiffHtmlExportSettings, DiffHtmlLayout, DiffHtmlScope, MAX_DIFF_HTML_CONTEXT_ROWS, MAX_DIFF_HTML_MAX_ROWS, estimate_diff_html_plan,
    resolve_effective_display,
};
use crate::core::format::format_with_commas;
use crate::ui::icon::IconName;
use crate::ui::notification;

pub fn init(_cx: &mut App) {}

/// Snapshot metadata passed from `DiffView` into the Diff HTML export options modal.
#[derive(Clone, Debug)]
pub struct DiffHtmlExportDialogContext {
    pub left_name: String,
    pub right_name: String,
    pub left_len: usize,
    pub right_len: usize,
    pub diff_result: Option<DiffResult>,
    pub view_display: DiffHtmlDisplayConfig,
}

pub enum DiffHtmlExportModalEvent {
    Submit(DiffHtmlExportSettings),
}

pub(crate) fn parse_context_rows_input(value: &str) -> Result<usize, String> {
    let parsed = value
        .trim()
        .parse::<usize>()
        .map_err(|_| format!("Context rows: enter an integer (0–{})", MAX_DIFF_HTML_CONTEXT_ROWS))?;
    if parsed > MAX_DIFF_HTML_CONTEXT_ROWS {
        Err(format!("Context rows must be at most {}", MAX_DIFF_HTML_CONTEXT_ROWS))
    } else {
        Ok(parsed)
    }
}

pub(crate) fn parse_max_rows_input(value: &str) -> Result<usize, String> {
    let parsed = value
        .trim()
        .parse::<usize>()
        .map_err(|_| format!("Max rows: enter an integer (0–{})", MAX_DIFF_HTML_MAX_ROWS))?;
    if parsed > MAX_DIFF_HTML_MAX_ROWS {
        Err(format!("Max rows must be at most {}", MAX_DIFF_HTML_MAX_ROWS))
    } else {
        Ok(parsed)
    }
}

pub(crate) fn format_diff_export_estimate_text(ctx: &DiffHtmlExportDialogContext, settings: &DiffHtmlExportSettings) -> (String, bool) {
    let Some(diff) = ctx.diff_result.as_ref() else {
        return ("Diff calculation in progress — final comparison will be computed on export.".to_string(), false);
    };

    let display = resolve_effective_display(ctx.view_display, settings);
    let plan = estimate_diff_html_plan(ctx.left_len, ctx.right_len, diff, settings, display.bytes_per_row);

    if plan.total_diff_bytes == 0 {
        return (
            format!(
                "Identical ({} B · {} rows planned)",
                format_with_commas(ctx.left_len.max(ctx.right_len)),
                format_with_commas(plan.exported_rows)
            ),
            false,
        );
    }

    let chunk_word = if plan.diff_chunk_count == 1 { "chunk" } else { "chunks" };
    if plan.truncated {
        let omitted_word = if plan.omitted_diff_chunks == 1 { "chunk" } else { "chunks" };
        (
            format!(
                "{} {chunk_word} ({} B differ) · Export capped at {} / {} planned rows ({} {omitted_word} omitted)",
                format_with_commas(plan.diff_chunk_count),
                format_with_commas(plan.total_diff_bytes),
                format_with_commas(plan.exported_rows),
                format_with_commas(plan.planned_rows),
                format_with_commas(plan.omitted_diff_chunks),
            ),
            true,
        )
    } else {
        (
            format!(
                "{} differing {chunk_word} ({} B) · ~{} rows to export",
                format_with_commas(plan.diff_chunk_count),
                format_with_commas(plan.total_diff_bytes),
                format_with_commas(plan.exported_rows),
            ),
            false,
        )
    }
}

const FORM_LABEL_WIDTH: f32 = 124.0;
const NUMBER_INPUT_WIDTH: f32 = 88.0;
const CONTEXT_ROW_PRESETS: &[(&str, &str, usize)] = &[("ctx-0", "0", 0), ("ctx-2", "2", 2), ("ctx-4", "4", 4), ("ctx-8", "8", 8), ("ctx-16", "16", 16)];
const MAX_ROW_PRESETS: &[(&str, &str, &str, usize)] = &[
    ("max-5k", "5,000", "Cap at 5,000 rows", 5_000),
    ("max-10k", "10,000", "Cap at 10,000 rows", 10_000),
    ("max-50k", "50,000", "Cap at 50,000 rows", 50_000),
    ("max-unlim", "No cap", "Unlimited (0)", 0),
];

pub(crate) fn scope_to_radio_index(scope: DiffHtmlScope) -> usize {
    match scope {
        DiffHtmlScope::Context => 0,
        DiffHtmlScope::All => 1,
    }
}

pub(crate) fn radio_index_to_scope(index: usize) -> Option<DiffHtmlScope> {
    match index {
        0 => Some(DiffHtmlScope::Context),
        1 => Some(DiffHtmlScope::All),
        _ => None,
    }
}

pub(crate) fn layout_to_radio_index(layout: DiffHtmlLayout) -> usize {
    match layout {
        DiffHtmlLayout::SideBySide => 0,
        DiffHtmlLayout::Unified => 1,
    }
}

pub(crate) fn radio_index_to_layout(index: usize) -> Option<DiffHtmlLayout> {
    match index {
        0 => Some(DiffHtmlLayout::SideBySide),
        1 => Some(DiffHtmlLayout::Unified),
        _ => None,
    }
}

pub(crate) fn display_mode_to_radio_index(inherit_view_display: bool) -> usize {
    if inherit_view_display { 0 } else { 1 }
}

pub(crate) fn radio_index_to_display_mode(index: usize) -> Option<bool> {
    match index {
        0 => Some(true),
        1 => Some(false),
        _ => None,
    }
}

pub struct DiffHtmlExportModal {
    pub context: DiffHtmlExportDialogContext,
    pub settings: DiffHtmlExportSettings,
    pub theme_select: Entity<SelectState<SearchableVec<SharedString>>>,
    pub context_rows_input: Entity<InputState>,
    pub max_rows_input: Entity<InputState>,
    pub parsed_context_rows: Result<usize, String>,
    pub parsed_max_rows: Result<usize, String>,
}

impl EventEmitter<DiffHtmlExportModalEvent> for DiffHtmlExportModal {}

impl DiffHtmlExportModal {
    pub fn new(context: DiffHtmlExportDialogContext, defaults: DiffHtmlExportSettings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let defaults = defaults.sanitized();
        let theme_options = crate::theme::diff_html_theme_options(&crate::theme::all_theme_names(cx));
        let initial_theme_opt = crate::theme::diff_html_theme_to_option(&defaults.theme);
        let initial_theme_idx = theme_options.iter().position(|t| t == &initial_theme_opt).unwrap_or(0);
        let theme_select =
            cx.new(|cx| SelectState::new(SearchableVec::new(theme_options), Some(IndexPath::new(initial_theme_idx)), window, cx).searchable(true));

        let context_rows_input = cx.new(|cx| InputState::new(window, cx).placeholder("0–64"));
        let max_rows_input = cx.new(|cx| InputState::new(window, cx).placeholder("0 = unlimited"));

        context_rows_input.update(cx, |input, cx| {
            input.set_value(defaults.context_rows.to_string(), window, cx);
        });
        max_rows_input.update(cx, |input, cx| {
            input.set_value(defaults.max_rows.to_string(), window, cx);
        });

        let parsed_context_rows = Ok(defaults.context_rows);
        let parsed_max_rows = Ok(defaults.max_rows);

        cx.subscribe(&theme_select, |this, _, event: &SelectEvent<SearchableVec<SharedString>>, cx| {
            if let SelectEvent::Confirm(Some(selected)) = event {
                this.settings.theme = crate::theme::diff_html_theme_from_option(selected.as_ref());
                cx.notify();
            }
        })
        .detach();

        cx.subscribe(&context_rows_input, |this, input, event: &input::InputEvent, cx| match event {
            input::InputEvent::Change => {
                let val = input.read(cx).value().to_string();
                this.parsed_context_rows = parse_context_rows_input(&val);
                if let Ok(rows) = this.parsed_context_rows {
                    this.settings.context_rows = rows;
                }
                cx.notify();
            }
            input::InputEvent::PressEnter { .. } => {
                this.try_submit(cx);
            }
            _ => {}
        })
        .detach();

        cx.subscribe(&max_rows_input, |this, input, event: &input::InputEvent, cx| match event {
            input::InputEvent::Change => {
                let val = input.read(cx).value().to_string();
                this.parsed_max_rows = parse_max_rows_input(&val);
                if let Ok(rows) = this.parsed_max_rows {
                    this.settings.max_rows = rows;
                }
                cx.notify();
            }
            input::InputEvent::PressEnter { .. } => {
                this.try_submit(cx);
            }
            _ => {}
        })
        .detach();

        Self {
            context,
            settings: defaults,
            theme_select,
            context_rows_input,
            max_rows_input,
            parsed_context_rows,
            parsed_max_rows,
        }
    }

    pub fn is_valid(&self) -> bool {
        self.parsed_context_rows.is_ok() && self.parsed_max_rows.is_ok()
    }

    pub fn current_error_message(&self) -> Option<String> {
        if let Err(err) = &self.parsed_context_rows {
            return Some(err.clone());
        }
        if let Err(err) = &self.parsed_max_rows {
            return Some(err.clone());
        }
        None
    }

    pub fn current_settings(&self) -> Result<DiffHtmlExportSettings, String> {
        let context_rows = self.parsed_context_rows.clone()?;
        let max_rows = self.parsed_max_rows.clone()?;
        let mut settings = self.settings.clone();
        settings.context_rows = context_rows;
        settings.max_rows = max_rows;
        Ok(settings.sanitized())
    }

    fn try_submit(&mut self, cx: &mut Context<Self>) {
        if let Ok(settings) = self.current_settings() {
            cx.emit(DiffHtmlExportModalEvent::Submit(settings));
        }
    }

    fn set_context_rows_preset(&mut self, rows: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.context_rows_input.update(cx, |input, cx| {
            input.set_value(rows.to_string(), window, cx);
        });
        self.parsed_context_rows = Ok(rows);
        self.settings.context_rows = rows;
        cx.notify();
    }

    fn set_max_rows_preset(&mut self, rows: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.max_rows_input.update(cx, |input, cx| {
            input.set_value(rows.to_string(), window, cx);
        });
        self.parsed_max_rows = Ok(rows);
        self.settings.max_rows = rows;
        cx.notify();
    }

    fn render_section_header(title: &'static str, theme: &gpui_kit::component::Theme) -> Div {
        div()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.muted_foreground)
            .child(title)
    }

    fn render_form_row(label: &'static str, control: AnyElement, muted_label: bool, align_top: bool, theme: &gpui_kit::component::Theme) -> Div {
        h_flex()
            .w_full()
            .gap_3()
            .when(align_top, |el| el.items_start())
            .when(!align_top, |el| el.items_center())
            .child(
                div()
                    .w(px(FORM_LABEL_WIDTH))
                    .flex_shrink_0()
                    .text_sm()
                    .when(align_top, |el| el.pt_0p5())
                    .text_color(if muted_label { theme.muted_foreground } else { theme.foreground })
                    .child(label),
            )
            .child(div().flex_1().min_w_0().child(control))
    }

    fn render_checkbox_pair(left: Checkbox, right: Option<Checkbox>) -> Div {
        h_flex()
            .w_full()
            .gap_4()
            .items_center()
            .child(div().flex_1().min_w_0().child(left))
            .child(div().flex_1().min_w_0().when_some(right, |el, cb| el.child(cb)))
    }
}

impl Render for DiffHtmlExportModal {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (estimate_text, is_truncated) = format_diff_export_estimate_text(&self.context, &self.settings);

        let view_disp = &self.context.view_display;
        let view_disp_summary = format!(
            "Current Diff View ({}, {}, {} B/row)",
            view_disp.encoding.label(),
            view_disp.radix.short_label(),
            view_disp.bytes_per_row
        );

        let is_context_scope = self.settings.scope == DiffHtmlScope::Context;
        let current_ctx = self.parsed_context_rows.as_ref().ok().copied();
        let current_max = self.parsed_max_rows.as_ref().ok().copied();
        let master_interactive = self.settings.interactive;

        let body = v_flex()
            .gap_3()
            // Live Estimate Banner
            .child(
                v_flex()
                    .gap_1()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .border_1()
                    .border_color(if is_truncated { theme.warning } else { theme.border })
                    .bg(if is_truncated {
                        theme.warning.opacity(0.10)
                    } else {
                        theme.muted.opacity(0.5)
                    })
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .truncate()
                            .child(format!("{} ↔ {}", self.context.left_name, self.context.right_name)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(if is_truncated { theme.warning } else { theme.muted_foreground })
                            .child(estimate_text),
                    ),
            )
            // Range & Limits
            .child(
                v_flex()
                    .gap_2p5()
                    .child(Self::render_section_header("RANGE & LIMITS", &theme))
                    .child(Self::render_form_row(
                        "Scope",
                        RadioGroup::horizontal("modal-scope-group")
                            .selected_index(Some(scope_to_radio_index(self.settings.scope)))
                            .child(Radio::new("modal-scope-context").label("Diff with Context").small().flex_1().min_w_0())
                            .child(Radio::new("modal-scope-all").label("All Rows").small().flex_1().min_w_0())
                            .on_change(cx.listener(|this, ix: &usize, _, cx| {
                                if let Some(scope) = radio_index_to_scope(*ix) {
                                    this.settings.scope = scope;
                                    cx.notify();
                                }
                            }))
                            .into_any_element(),
                        false,
                        false,
                        &theme,
                    ))
                    .child(Self::render_form_row(
                        "Context Rows",
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .w(px(NUMBER_INPUT_WIDTH))
                                    .flex_shrink_0()
                                    .child(Input::new(&self.context_rows_input).small().disabled(!is_context_scope)),
                            )
                            .child(
                                ButtonGroup::new("modal-ctx-presets")
                                    .flex_1()
                                    .outline()
                                    .compact()
                                    .with_size(Size::Small)
                                    .disabled(!is_context_scope)
                                    .children(CONTEXT_ROW_PRESETS.iter().map(|&(id, label, val)| {
                                        let active = current_ctx == Some(val);
                                        Button::new(id)
                                            .label(label)
                                            .flex_1()
                                            .min_w_0()
                                            .selected(active && is_context_scope)
                                            .when(active && is_context_scope, |b| b.primary())
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.set_context_rows_preset(val, window, cx);
                                            }))
                                    })),
                            )
                            .into_any_element(),
                        !is_context_scope,
                        false,
                        &theme,
                    ))
                    .child(Self::render_form_row(
                        "Max Rows",
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .child(div().w(px(NUMBER_INPUT_WIDTH)).flex_shrink_0().child(Input::new(&self.max_rows_input).small()))
                            .child(
                                ButtonGroup::new("modal-max-presets")
                                    .flex_1()
                                    .outline()
                                    .compact()
                                    .with_size(Size::Small)
                                    .children(MAX_ROW_PRESETS.iter().map(|&(id, label, tip, val)| {
                                        let active = current_max == Some(val);
                                        Button::new(id)
                                            .label(label)
                                            .tooltip(tip)
                                            .flex_1()
                                            .min_w_0()
                                            .selected(active)
                                            .when(active, |b| b.primary())
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.set_max_rows_preset(val, window, cx);
                                            }))
                                    })),
                            )
                            .into_any_element(),
                        false,
                        false,
                        &theme,
                    )),
            )
            // Appearance & Display
            .child(
                v_flex()
                    .gap_2p5()
                    .pt_3()
                    .border_t_1()
                    .border_color(theme.border.opacity(0.6))
                    .child(Self::render_section_header("APPEARANCE & DISPLAY", &theme))
                    .child(Self::render_form_row(
                        "Initial Layout",
                        RadioGroup::horizontal("modal-layout-group")
                            .selected_index(Some(layout_to_radio_index(self.settings.layout)))
                            .child(Radio::new("modal-layout-sbs").label("Side-by-Side").small().flex_1().min_w_0())
                            .child(Radio::new("modal-layout-unified").label("Unified").small().flex_1().min_w_0())
                            .on_change(cx.listener(|this, ix: &usize, _, cx| {
                                if let Some(layout) = radio_index_to_layout(*ix) {
                                    this.settings.layout = layout;
                                    cx.notify();
                                }
                            }))
                            .into_any_element(),
                        false,
                        false,
                        &theme,
                    ))
                    .child(Self::render_form_row(
                        "Theme",
                        v_flex()
                            .w_full()
                            .gap_1()
                            .child(Select::new(&self.theme_select).w_full().with_size(Size::Small))
                            .when(self.settings.theme.is_follow_app(), |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(format!("Follows active app theme: {}", theme.theme_name())),
                                )
                            })
                            .into_any_element(),
                        false,
                        self.settings.theme.is_follow_app(),
                        &theme,
                    ))
                    .child(Self::render_form_row(
                        "Byte Display",
                        RadioGroup::vertical("modal-display-group")
                            .selected_index(Some(display_mode_to_radio_index(self.settings.inherit_view_display)))
                            .child(Radio::new("modal-disp-inherit").label(view_disp_summary).small())
                            .child(Radio::new("modal-disp-std").label("Standard 16B Hex").small())
                            .on_change(cx.listener(|this, ix: &usize, _, cx| {
                                if let Some(inherit) = radio_index_to_display_mode(*ix) {
                                    this.settings.inherit_view_display = inherit;
                                    cx.notify();
                                }
                            }))
                            .into_any_element(),
                        false,
                        true,
                        &theme,
                    )),
            )
            // Report Content
            .child(
                v_flex()
                    .gap_2()
                    .pt_3()
                    .border_t_1()
                    .border_color(theme.border.opacity(0.6))
                    .child(Self::render_section_header("REPORT CONTENT", &theme))
                    .child(Self::render_checkbox_pair(
                        Checkbox::new("modal-opt-text")
                            .label("Text Column")
                            .small()
                            .checked(self.settings.include_text_column)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.settings.include_text_column = *checked;
                                cx.notify();
                            })),
                        Some(
                            Checkbox::new("modal-opt-checksums")
                                .label("Checksums (SHA-256 / CRC32)")
                                .small()
                                .checked(self.settings.include_checksums)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    this.settings.include_checksums = *checked;
                                    cx.notify();
                                })),
                        ),
                    ))
                    .child(Self::render_checkbox_pair(
                        Checkbox::new("modal-opt-full-paths")
                            .label("Full File Paths")
                            .small()
                            .checked(self.settings.include_full_paths)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.settings.include_full_paths = *checked;
                                cx.notify();
                            })),
                        Some(
                            Checkbox::new("modal-opt-open")
                                .label("Open in Browser After Export")
                                .small()
                                .checked(self.settings.open_after_export)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    this.settings.open_after_export = *checked;
                                    cx.notify();
                                })),
                        ),
                    )),
            )
            // Interactive Features
            .child(
                v_flex()
                    .gap_2()
                    .pt_3()
                    .border_t_1()
                    .border_color(theme.border.opacity(0.6))
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(Self::render_section_header("INTERACTIVE FEATURES", &theme))
                            .child(
                                Switch::new("modal-js-switch")
                                    .small()
                                    .checked(master_interactive)
                                    .label("Inline JS")
                                    .label_side(Side::Left)
                                    .tooltip(
                                        "Embed standalone JavaScript for navigation, layout switching, and byte inspection. Turn off for pure static HTML.",
                                    )
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        this.settings.interactive = *checked;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(Self::render_checkbox_pair(
                        Checkbox::new("modal-js-nav")
                            .label("Diff Navigation & Filter")
                            .small()
                            .checked(self.settings.interactive_navigation)
                            .disabled(!master_interactive)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.settings.interactive_navigation = *checked;
                                cx.notify();
                            })),
                        Some(
                            Checkbox::new("modal-js-toggles")
                                .label("Layout Switcher")
                                .small()
                                .checked(self.settings.interactive_view_toggles)
                                .disabled(!master_interactive)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    this.settings.interactive_view_toggles = *checked;
                                    cx.notify();
                                })),
                        ),
                    ))
                    .child(Self::render_checkbox_pair(
                        Checkbox::new("modal-js-inspector")
                            .label("Hover Sync & Byte Inspector")
                            .small()
                            .checked(self.settings.interactive_inspector)
                            .disabled(!master_interactive)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.settings.interactive_inspector = *checked;
                                cx.notify();
                            })),
                        None,
                    )),
            );

        div().id("diff-html-export-scroll").max_h(px(560.0)).overflow_y_scroll().pr_1().child(body)
    }
}

/// Displays the Diff HTML Export configuration modal.
pub fn open_diff_html_export_dialog(
    context: DiffHtmlExportDialogContext,
    defaults: DiffHtmlExportSettings,
    window: &mut Window,
    cx: &mut App,
    on_confirm: impl Fn(DiffHtmlExportSettings, &mut Window, &mut App) + 'static,
) {
    if window.has_active_dialog(cx) {
        return;
    }

    let on_confirm = std::rc::Rc::new(on_confirm);
    let view = cx.new(|cx| DiffHtmlExportModal::new(context, defaults, window, cx));

    let on_confirm_enter = on_confirm.clone();
    window
        .subscribe(&view, cx, move |_, event: &DiffHtmlExportModalEvent, window, cx| {
            let DiffHtmlExportModalEvent::Submit(settings) = event;
            let settings = settings.clone();
            window.close_dialog(cx);
            on_confirm_enter(settings, window, cx);
        })
        .detach();

    let on_confirm_click = on_confirm.clone();
    let on_confirm_ok = on_confirm;
    let view_for_dialog = view.clone();
    let view_for_content = view.clone();
    let view_for_ok = view;

    window.open_dialog(cx, move |dialog, _window, cx| {
        let theme = cx.theme();
        let is_valid = view_for_dialog.read(cx).is_valid();
        let error_msg = view_for_dialog.read(cx).current_error_message();

        let view_save_default = view_for_dialog.clone();
        let view_export_btn = view_for_dialog.clone();
        let on_confirm_btn = on_confirm_click.clone();

        dialog
            .w(px(600.0))
            .title(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Icon::new(IconName::FileCode).size(px(18.0)).text_color(theme.primary))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .child("Export Diff as HTML"),
                    ),
            )
            .content({
                let view = view_for_content.clone();
                move |content, _window, _cx| content.child(view.clone())
            })
            .footer(
                DialogFooter::new()
                    .child(h_flex().flex_1().min_w_0().child(if let Some(err) = error_msg {
                        div().text_xs().text_color(theme.danger).child(err).into_any_element()
                    } else {
                        Button::new("save-diff-html-defaults")
                            .label("Save as Default")
                            .ghost()
                            .with_size(Size::Small)
                            .tooltip("Save current options as default for future GUI & CLI exports")
                            .on_click(move |_, window, cx| {
                                if let Ok(settings) = view_save_default.read(cx).current_settings() {
                                    cx.update_global::<DiffHtmlExportSettings, _>(|current, _| {
                                        *current = settings;
                                    });
                                    crate::settings::save_current(cx);
                                    window.push_notification(notification::info("Saved Diff HTML export defaults"), cx);
                                }
                            })
                            .into_any_element()
                    }))
                    .child(
                        Button::new("cancel-diff-html-btn")
                            .label("Cancel")
                            .ghost()
                            .with_size(Size::Small)
                            .on_click(|_, window, cx| {
                                window.close_dialog(cx);
                            }),
                    )
                    .child(
                        Button::new("export-diff-html-btn")
                            .label("Export HTML...")
                            .primary()
                            .with_size(Size::Small)
                            .disabled(!is_valid)
                            .on_click(move |_, window, cx| {
                                let Ok(settings) = view_export_btn.read(cx).current_settings() else {
                                    return;
                                };
                                window.close_dialog(cx);
                                on_confirm_btn(settings, window, cx);
                            }),
                    ),
            )
            .on_ok({
                let on_confirm_ok = on_confirm_ok.clone();
                let view_ok = view_for_ok.clone();
                move |_, window, cx| {
                    if let Ok(settings) = view_ok.read(cx).current_settings() {
                        on_confirm_ok(settings, window, cx);
                        true
                    } else {
                        false
                    }
                }
            })
    });
}

#[cfg(test)]
mod tests {
    use super::{
        CONTEXT_ROW_PRESETS, DiffHtmlDisplayConfig, DiffHtmlExportDialogContext, DiffHtmlExportSettings, DiffHtmlLayout, DiffHtmlScope, MAX_ROW_PRESETS,
        display_mode_to_radio_index, format_diff_export_estimate_text, layout_to_radio_index, parse_context_rows_input, parse_max_rows_input,
        radio_index_to_display_mode, radio_index_to_layout, radio_index_to_scope, scope_to_radio_index,
    };
    use crate::core::diff::compute_simple_diff;
    use crate::core::format::HexCase;

    #[test]
    fn test_modal_row_validators() {
        assert_eq!(parse_context_rows_input("0"), Ok(0));
        assert_eq!(parse_context_rows_input(" 4 "), Ok(4));
        assert_eq!(parse_context_rows_input("64"), Ok(64));
        assert!(parse_context_rows_input("65").is_err());
        assert!(parse_context_rows_input("-1").is_err());
        assert!(parse_context_rows_input("abc").is_err());

        assert_eq!(parse_max_rows_input("0"), Ok(0));
        assert_eq!(parse_max_rows_input("10000"), Ok(10_000));
        assert_eq!(parse_max_rows_input("1000000"), Ok(1_000_000));
        assert!(parse_max_rows_input("1000001").is_err());
        assert!(parse_max_rows_input("nope").is_err());
    }

    #[test]
    fn test_modal_radio_index_mappings_and_presets() {
        assert_eq!(scope_to_radio_index(DiffHtmlScope::Context), 0);
        assert_eq!(scope_to_radio_index(DiffHtmlScope::All), 1);
        assert_eq!(radio_index_to_scope(0), Some(DiffHtmlScope::Context));
        assert_eq!(radio_index_to_scope(1), Some(DiffHtmlScope::All));
        assert_eq!(radio_index_to_scope(2), None);

        assert_eq!(layout_to_radio_index(DiffHtmlLayout::SideBySide), 0);
        assert_eq!(layout_to_radio_index(DiffHtmlLayout::Unified), 1);
        assert_eq!(radio_index_to_layout(0), Some(DiffHtmlLayout::SideBySide));
        assert_eq!(radio_index_to_layout(1), Some(DiffHtmlLayout::Unified));
        assert_eq!(radio_index_to_layout(2), None);

        assert_eq!(display_mode_to_radio_index(true), 0);
        assert_eq!(display_mode_to_radio_index(false), 1);
        assert_eq!(radio_index_to_display_mode(0), Some(true));
        assert_eq!(radio_index_to_display_mode(1), Some(false));
        assert_eq!(radio_index_to_display_mode(2), None);

        for &(_, _, val) in CONTEXT_ROW_PRESETS {
            assert_eq!(parse_context_rows_input(&val.to_string()), Ok(val));
        }
        for &(_, _, _, val) in MAX_ROW_PRESETS {
            assert_eq!(parse_max_rows_input(&val.to_string()), Ok(val));
        }
    }

    #[test]
    fn test_format_diff_export_estimate_text() {
        let mut left = vec![0u8; 16 * 10];
        let mut right = vec![0u8; 16 * 10];

        // 1. Identical
        let ctx_identical = DiffHtmlExportDialogContext {
            left_name: "a.bin".into(),
            right_name: "b.bin".into(),
            left_len: left.len(),
            right_len: right.len(),
            diff_result: Some(compute_simple_diff(&left, &right)),
            view_display: DiffHtmlDisplayConfig::standard_hex(HexCase::Lower),
        };
        let (msg_id, trunc_id) = format_diff_export_estimate_text(&ctx_identical, &DiffHtmlExportSettings::default());
        assert!(!trunc_id);
        assert!(msg_id.contains("Identical"));

        // 2. Differing without truncation
        left[0] = 1;
        right[0] = 2;
        left[150] = 3;
        right[150] = 4;
        let ctx_diff = DiffHtmlExportDialogContext {
            left_name: "a.bin".into(),
            right_name: "b.bin".into(),
            left_len: left.len(),
            right_len: right.len(),
            diff_result: Some(compute_simple_diff(&left, &right)),
            view_display: DiffHtmlDisplayConfig::standard_hex(HexCase::Lower),
        };
        let (msg_diff, trunc_diff) = format_diff_export_estimate_text(&ctx_diff, &DiffHtmlExportSettings::default());
        assert!(!trunc_diff);
        assert!(msg_diff.contains("2 differing chunks"));

        // 3. Truncated at max_rows = 3 with scope = All
        let settings = DiffHtmlExportSettings {
            scope: DiffHtmlScope::All,
            max_rows: 3,
            ..Default::default()
        };
        let (msg_trunc, trunc_flag) = format_diff_export_estimate_text(&ctx_diff, &settings);
        assert!(trunc_flag);
        assert!(msg_trunc.contains("Export capped at 3 / 10 planned rows"));
        assert!(msg_trunc.contains("1 chunk omitted"));

        // 4. Computing (None)
        let mut ctx_pending = ctx_diff;
        ctx_pending.diff_result = None;
        let (msg_pending, trunc_pending) = format_diff_export_estimate_text(&ctx_pending, &settings);
        assert!(!trunc_pending);
        assert!(msg_pending.contains("Diff calculation in progress"));
    }
}
