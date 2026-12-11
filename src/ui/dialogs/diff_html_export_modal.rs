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

use crate::core::diff_export::{
    DiffHtmlDisplayConfig, DiffHtmlExportSettings, DiffHtmlLayout, DiffHtmlScope, MAX_DIFF_HTML_CONTEXT_ROWS, MAX_DIFF_HTML_MAX_ROWS,
};
use crate::ui::icon::IconName;
use crate::ui::notification;

pub fn init(_cx: &mut App) {}

/// Active display configuration passed from `DiffView` into the Diff HTML export options modal.
#[derive(Clone, Debug)]
pub struct DiffHtmlExportDialogContext {
    pub view_display: DiffHtmlDisplayConfig,
}

pub enum DiffHtmlExportModalEvent {
    Submit(DiffHtmlExportSettings),
}

pub(crate) fn parse_context_rows_input(value: &str) -> Result<usize, String> {
    let parsed = value
        .trim()
        .parse::<usize>()
        .map_err(|_| rust_i18n::t!("dialog.diff_html_export.err_ctx_int", max = MAX_DIFF_HTML_CONTEXT_ROWS).into_owned())?;
    if parsed > MAX_DIFF_HTML_CONTEXT_ROWS {
        Err(rust_i18n::t!("dialog.diff_html_export.err_ctx_max", max = MAX_DIFF_HTML_CONTEXT_ROWS).into_owned())
    } else {
        Ok(parsed)
    }
}

pub(crate) fn parse_max_rows_input(value: &str) -> Result<usize, String> {
    let parsed = value
        .trim()
        .parse::<usize>()
        .map_err(|_| rust_i18n::t!("dialog.diff_html_export.err_max_int", max = MAX_DIFF_HTML_MAX_ROWS).into_owned())?;
    if parsed > MAX_DIFF_HTML_MAX_ROWS {
        Err(rust_i18n::t!("dialog.diff_html_export.err_max_max", max = MAX_DIFF_HTML_MAX_ROWS).into_owned())
    } else {
        Ok(parsed)
    }
}

const FORM_LABEL_WIDTH: f32 = 124.0;
const NUMBER_INPUT_WIDTH: f32 = 88.0;
const CONTEXT_ROW_PRESETS: &[(&str, &str, usize)] = &[("ctx-0", "0", 0), ("ctx-2", "2", 2), ("ctx-4", "4", 4), ("ctx-8", "8", 8), ("ctx-16", "16", 16)];
const MAX_ROW_PRESETS: &[(&str, Option<&str>, usize)] = &[
    ("max-5k", Some("5,000"), 5_000),
    ("max-10k", Some("10,000"), 10_000),
    ("max-50k", Some("50,000"), 50_000),
    ("max-unlim", None, 0),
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
    pub theme_select: Entity<SelectState<SearchableVec<crate::theme::DiffHtmlThemeOption>>>,
    pub context_rows_input: Entity<InputState>,
    pub max_rows_input: Entity<InputState>,
    pub parsed_context_rows: Result<usize, String>,
    pub parsed_max_rows: Result<usize, String>,
}

impl EventEmitter<DiffHtmlExportModalEvent> for DiffHtmlExportModal {}

impl DiffHtmlExportModal {
    pub fn new(context: DiffHtmlExportDialogContext, defaults: DiffHtmlExportSettings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let defaults = defaults.sanitized();
        let follow_label = rust_i18n::t!("common.follow_app_theme").into_owned();
        let theme_options = crate::theme::diff_html_theme_items(&crate::theme::all_theme_names(cx), &follow_label);
        let initial_theme_idx = theme_options.iter().position(|opt| opt.theme == defaults.theme).unwrap_or(0);
        let theme_select =
            cx.new(|cx| SelectState::new(SearchableVec::new(theme_options), Some(IndexPath::new(initial_theme_idx)), window, cx).searchable(true));

        let context_rows_input = cx.new(|cx| InputState::new(window, cx).placeholder("0–64"));
        let max_rows_placeholder = rust_i18n::t!("dialog.diff_html_export.max_rows_placeholder").into_owned();
        let max_rows_input = cx.new(|cx| InputState::new(window, cx).placeholder(max_rows_placeholder));

        context_rows_input.update(cx, |input, cx| {
            input.set_value(defaults.context_rows.to_string(), window, cx);
        });
        max_rows_input.update(cx, |input, cx| {
            input.set_value(defaults.max_rows.to_string(), window, cx);
        });

        let parsed_context_rows = Ok(defaults.context_rows);
        let parsed_max_rows = Ok(defaults.max_rows);

        cx.subscribe(
            &theme_select,
            |this, _, event: &SelectEvent<SearchableVec<crate::theme::DiffHtmlThemeOption>>, cx| {
                if let SelectEvent::Confirm(Some(selected)) = event {
                    this.settings.theme = selected.clone();
                    cx.notify();
                }
            },
        )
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

    fn render_section_header(title: impl Into<SharedString>, theme: &gpui_kit::component::Theme) -> Div {
        div()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.muted_foreground)
            .child(title.into())
    }

    fn render_form_row(label: impl Into<SharedString>, control: AnyElement, muted_label: bool, align_top: bool, theme: &gpui_kit::component::Theme) -> Div {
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
                    .child(label.into()),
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

        let view_disp = &self.context.view_display;
        let view_disp_summary = rust_i18n::t!(
            "dialog.diff_html_export.current_diff_view",
            encoding = view_disp.encoding.label(),
            radix = view_disp.radix.short_label(),
            bpr = view_disp.bytes_per_row
        )
        .into_owned();

        let is_context_scope = self.settings.scope == DiffHtmlScope::Context;
        let current_ctx = self.parsed_context_rows.as_ref().ok().copied();
        let current_max = self.parsed_max_rows.as_ref().ok().copied();
        let master_interactive = self.settings.interactive;

        v_flex()
            .w_full()
            .gap_3()
            .pt_1()
            // Range & Limits
            .child(
                v_flex()
                    .gap_2p5()
                    .child(Self::render_section_header(
                        rust_i18n::t!("dialog.diff_html_export.section_range").into_owned(),
                        &theme,
                    ))
                    .child(Self::render_form_row(
                        rust_i18n::t!("dialog.diff_html_export.scope").into_owned(),
                        RadioGroup::horizontal("modal-scope-group")
                            .selected_index(Some(scope_to_radio_index(self.settings.scope)))
                            .child(
                                Radio::new("modal-scope-context")
                                    .label(crate::ui::i18n::labels::diff_html_scope_label(DiffHtmlScope::Context))
                                    .small()
                                    .flex_1()
                                    .min_w_0(),
                            )
                            .child(
                                Radio::new("modal-scope-all")
                                    .label(crate::ui::i18n::labels::diff_html_scope_label(DiffHtmlScope::All))
                                    .small()
                                    .flex_1()
                                    .min_w_0(),
                            )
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
                        rust_i18n::t!("dialog.diff_html_export.context_rows").into_owned(),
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
                        rust_i18n::t!("dialog.diff_html_export.max_rows").into_owned(),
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
                                    .children(MAX_ROW_PRESETS.iter().map(|&(id, count_label, val)| {
                                        let active = current_max == Some(val);
                                        let (label, tip) = match count_label {
                                            Some(count) => (
                                                count.to_string(),
                                                rust_i18n::t!("dialog.diff_html_export.max_preset_cap", count = count).into_owned(),
                                            ),
                                            None => (
                                                rust_i18n::t!("dialog.diff_html_export.max_preset_no_cap").into_owned(),
                                                rust_i18n::t!("dialog.diff_html_export.max_preset_unlimited_tip").into_owned(),
                                            ),
                                        };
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
                    .child(Self::render_section_header(
                        rust_i18n::t!("dialog.diff_html_export.section_appearance").into_owned(),
                        &theme,
                    ))
                    .child(Self::render_form_row(
                        rust_i18n::t!("dialog.diff_html_export.initial_layout").into_owned(),
                        RadioGroup::horizontal("modal-layout-group")
                            .selected_index(Some(layout_to_radio_index(self.settings.layout)))
                            .child(
                                Radio::new("modal-layout-sbs")
                                    .label(crate::ui::i18n::labels::diff_html_layout_label(DiffHtmlLayout::SideBySide))
                                    .small()
                                    .flex_1()
                                    .min_w_0(),
                            )
                            .child(
                                Radio::new("modal-layout-unified")
                                    .label(crate::ui::i18n::labels::diff_html_layout_label(DiffHtmlLayout::Unified))
                                    .small()
                                    .flex_1()
                                    .min_w_0(),
                            )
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
                        rust_i18n::t!("dialog.diff_html_export.theme").into_owned(),
                        v_flex()
                            .w_full()
                            .gap_1()
                            .child(Select::new(&self.theme_select).w_full().with_size(Size::Small))
                            .when(self.settings.theme.is_follow_app(), |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(rust_i18n::t!("dialog.diff_html_export.follows_app_theme", name = theme.theme_name()).into_owned()),
                                )
                            })
                            .into_any_element(),
                        false,
                        self.settings.theme.is_follow_app(),
                        &theme,
                    ))
                    .child(Self::render_form_row(
                        rust_i18n::t!("dialog.diff_html_export.byte_display").into_owned(),
                        RadioGroup::vertical("modal-display-group")
                            .selected_index(Some(display_mode_to_radio_index(self.settings.inherit_view_display)))
                            .child(Radio::new("modal-disp-inherit").label(view_disp_summary).small())
                            .child(
                                Radio::new("modal-disp-std")
                                    .label(rust_i18n::t!("dialog.diff_html_export.standard_16b_hex").into_owned())
                                    .small(),
                            )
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
                    .child(Self::render_section_header(
                        rust_i18n::t!("dialog.diff_html_export.section_content").into_owned(),
                        &theme,
                    ))
                    .child(Self::render_checkbox_pair(
                        Checkbox::new("modal-opt-text")
                            .label(rust_i18n::t!("dialog.diff_html_export.text_column").into_owned())
                            .small()
                            .checked(self.settings.include_text_column)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.settings.include_text_column = *checked;
                                cx.notify();
                            })),
                        Some(
                            Checkbox::new("modal-opt-checksums")
                                .label(rust_i18n::t!("dialog.diff_html_export.checksums").into_owned())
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
                            .label(rust_i18n::t!("dialog.diff_html_export.full_file_paths").into_owned())
                            .small()
                            .checked(self.settings.include_full_paths)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.settings.include_full_paths = *checked;
                                cx.notify();
                            })),
                        Some(
                            Checkbox::new("modal-opt-open")
                                .label(rust_i18n::t!("dialog.diff_html_export.open_after_export").into_owned())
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
                            .child(Self::render_section_header(
                                rust_i18n::t!("dialog.diff_html_export.section_interactive").into_owned(),
                                &theme,
                            ))
                            .child(
                                Switch::new("modal-js-switch")
                                    .small()
                                    .checked(master_interactive)
                                    .label(rust_i18n::t!("dialog.diff_html_export.inline_js").into_owned())
                                    .label_side(Side::Left)
                                    .tooltip(rust_i18n::t!("dialog.diff_html_export.inline_js_tooltip").into_owned())
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        this.settings.interactive = *checked;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(Self::render_checkbox_pair(
                        Checkbox::new("modal-js-nav")
                            .label(rust_i18n::t!("dialog.diff_html_export.diff_nav_filter").into_owned())
                            .small()
                            .checked(self.settings.interactive_navigation)
                            .disabled(!master_interactive)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.settings.interactive_navigation = *checked;
                                cx.notify();
                            })),
                        Some(
                            Checkbox::new("modal-js-toggles")
                                .label(rust_i18n::t!("dialog.diff_html_export.layout_switcher").into_owned())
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
                            .label(rust_i18n::t!("dialog.diff_html_export.hover_sync_inspector").into_owned())
                            .small()
                            .checked(self.settings.interactive_inspector)
                            .disabled(!master_interactive)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.settings.interactive_inspector = *checked;
                                cx.notify();
                            })),
                        None,
                    )),
            )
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
                            .child(rust_i18n::t!("dialog.diff_html_export.title").into_owned()),
                    ),
            )
            .child(view_for_content.clone())
            .footer(
                DialogFooter::new()
                    .child(h_flex().flex_1().min_w_0().child(if let Some(err) = error_msg {
                        div().text_xs().text_color(theme.danger).child(err).into_any_element()
                    } else {
                        Button::new("save-diff-html-defaults")
                            .label(rust_i18n::t!("dialog.diff_html_export.save_as_default").into_owned())
                            .ghost()
                            .with_size(Size::Small)
                            .tooltip(rust_i18n::t!("dialog.diff_html_export.save_as_default_tooltip").into_owned())
                            .on_click(move |_, window, cx| {
                                if let Ok(settings) = view_save_default.read(cx).current_settings() {
                                    cx.update_global::<DiffHtmlExportSettings, _>(|current, _| {
                                        *current = settings;
                                    });
                                    crate::settings::save_current(cx);
                                    window.push_notification(notification::info(rust_i18n::t!("dialog.diff_html_export.saved_defaults").into_owned()), cx);
                                }
                            })
                            .into_any_element()
                    }))
                    .child(
                        Button::new("cancel-diff-html-btn")
                            .label(rust_i18n::t!("common.cancel").into_owned())
                            .ghost()
                            .with_size(Size::Small)
                            .on_click(|_, window, cx| {
                                window.close_dialog(cx);
                            }),
                    )
                    .child(
                        Button::new("export-diff-html-btn")
                            .label(rust_i18n::t!("dialog.diff_html_export.export_html_btn").into_owned())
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
        CONTEXT_ROW_PRESETS, DiffHtmlLayout, DiffHtmlScope, MAX_ROW_PRESETS, display_mode_to_radio_index, layout_to_radio_index, parse_context_rows_input,
        parse_max_rows_input, radio_index_to_display_mode, radio_index_to_layout, radio_index_to_scope, scope_to_radio_index,
    };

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
        for &(_, _, val) in MAX_ROW_PRESETS {
            assert_eq!(parse_max_rows_input(&val.to_string()), Ok(val));
        }
    }
}
