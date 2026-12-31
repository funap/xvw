mod theme_selector;

#[cfg(test)]
mod tests;

use crate::app_state::AppState;
use crate::core::diff_export::{
    DEFAULT_DIFF_HTML_CONTEXT_ROWS, DEFAULT_DIFF_HTML_MAX_ROWS, DiffHtmlExportSettings, DiffHtmlLayout, DiffHtmlScope, DiffHtmlTheme,
    MAX_DIFF_HTML_CONTEXT_ROWS, MAX_DIFF_HTML_MAX_ROWS,
};
use crate::core::editor::OverwriteDeleteBehavior;
use crate::core::encoding::Encoding;
use crate::core::layout::{BytesPerRow, DEFAULT_BYTES_PER_ROW, MAX_BYTES_PER_ROW, MIN_BYTES_PER_ROW};
use crate::core::radix::{ByteCategoryColors, ByteColoring, ByteGroupSize, ByteOrder, CategoryColor, DisplayRadix, HexByteCategory, HexCase};
use crate::core::structure::{MAX_STRUCTURE_YAML_SHA_THRESHOLD, StructureYamlIncludeOffsets, StructureYamlShaThreshold};
use crate::core::yara::{
    DEFAULT_YARA_DISK_CACHE_MAX_MB, DEFAULT_YARA_MAX_MATCHES_PER_PATTERN, DEFAULT_YARA_SCAN_TIMEOUT_SECS, MAX_YARA_DISK_CACHE_MAX_MB,
    MAX_YARA_MAX_MATCHES_PER_PATTERN, MAX_YARA_SCAN_TIMEOUT_SECS, MIN_YARA_MAX_MATCHES_PER_PATTERN, YaraSettings, format_yara_cache_size,
};
use crate::service::YaraRegistry;
use crate::settings::appearance::{Appearance, MAX_FONT_SIZE, MIN_FONT_SIZE};
use crate::settings::language::Language;
use crate::settings::{
    DEFAULT_COMPRESSION_MAX_RESULTS, DEFAULT_SEARCH_MAX_RESULTS, DEFAULT_SHOW_UNSAVED_CHANGE_MARKERS, DEFAULT_STRINGS_MAX_RESULTS, MAX_PANEL_MAX_RESULTS,
    MIN_PANEL_MAX_RESULTS, ScanLimitsSettings, ShowUnsavedChangeMarkers,
};
use crate::ui::i18n;
use crate::ui::icon::IconName;
use crate::ui::views::hex_view::resolve_category_color;
use gpui_kit::component::{
    ActiveTheme, Disableable as _, Icon, IndexPath, Sizable as _, Size, StyledExt, WindowExt as _,
    button::{Button, ButtonVariants as _},
    dialog::DialogFooter,
    dock::{Panel, PanelEvent},
    input::{self, Input, InputState, NumberInput},
    menu::{DropdownMenu as _, PopupMenuItem},
    notification::Notification,
    select::{SearchableVec, Select, SelectEvent, SelectState},
    theme::Theme,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, KeyDownEvent, ParentElement, PathPromptOptions,
    Render, ScrollHandle, SharedString, Subscription, Task, Window, div, px,
};
use rust_i18n::t;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use theme_selector::{ThemeListDelegate, ThemePreviewState, cycle_theme_index};

const CONTROL_WIDTH: f32 = 220.0;
const RESET_SLOT_WIDTH: f32 = 28.0;

pub(crate) fn validate_font_family(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        Err(t!("settings.validation.font_family_empty").into_owned())
    } else {
        Ok(trimmed.to_string())
    }
}

pub(crate) fn validate_font_size(value: &str) -> Result<f32, String> {
    let parsed = value
        .trim()
        .parse::<f32>()
        .map_err(|_| t!("settings.validation.enter_number", min = MIN_FONT_SIZE, max = MAX_FONT_SIZE).into_owned())?;
    if !parsed.is_finite() || !(MIN_FONT_SIZE..=MAX_FONT_SIZE).contains(&parsed) {
        Err(t!("settings.validation.between", min = MIN_FONT_SIZE, max = MAX_FONT_SIZE).into_owned())
    } else {
        Ok(parsed)
    }
}

pub(crate) fn validate_bytes_per_row(value: &str) -> Result<usize, String> {
    let parsed = value
        .trim()
        .parse::<usize>()
        .map_err(|_| t!("settings.validation.enter_integer", min = MIN_BYTES_PER_ROW, max = MAX_BYTES_PER_ROW).into_owned())?;
    if !(MIN_BYTES_PER_ROW..=MAX_BYTES_PER_ROW).contains(&parsed) {
        Err(t!("settings.validation.between", min = MIN_BYTES_PER_ROW, max = MAX_BYTES_PER_ROW).into_owned())
    } else {
        Ok(parsed)
    }
}

pub(crate) fn validate_yaml_sha_threshold(value: &str) -> Result<usize, String> {
    let parsed = value
        .trim()
        .parse::<usize>()
        .map_err(|_| t!("settings.validation.enter_integer", min = 0, max = MAX_STRUCTURE_YAML_SHA_THRESHOLD).into_owned())?;
    if parsed > MAX_STRUCTURE_YAML_SHA_THRESHOLD {
        Err(t!("settings.validation.at_most", max = MAX_STRUCTURE_YAML_SHA_THRESHOLD).into_owned())
    } else {
        Ok(parsed)
    }
}

pub(crate) fn validate_diff_html_context_rows(value: &str) -> Result<usize, String> {
    let parsed = value
        .trim()
        .parse::<usize>()
        .map_err(|_| t!("settings.validation.enter_integer", min = 0, max = MAX_DIFF_HTML_CONTEXT_ROWS).into_owned())?;
    if parsed > MAX_DIFF_HTML_CONTEXT_ROWS {
        Err(t!("settings.validation.at_most", max = MAX_DIFF_HTML_CONTEXT_ROWS).into_owned())
    } else {
        Ok(parsed)
    }
}

pub(crate) fn validate_diff_html_max_rows(value: &str) -> Result<usize, String> {
    let parsed = value
        .trim()
        .parse::<usize>()
        .map_err(|_| t!("settings.validation.enter_integer", min = 0, max = MAX_DIFF_HTML_MAX_ROWS).into_owned())?;
    if parsed > MAX_DIFF_HTML_MAX_ROWS {
        Err(t!("settings.validation.at_most", max = MAX_DIFF_HTML_MAX_ROWS).into_owned())
    } else {
        Ok(parsed)
    }
}

pub(crate) fn validate_yara_scan_timeout(value: &str) -> Result<u64, String> {
    let parsed = value
        .trim()
        .parse::<u64>()
        .map_err(|_| t!("settings.validation.enter_integer", min = 0, max = MAX_YARA_SCAN_TIMEOUT_SECS).into_owned())?;
    if parsed > MAX_YARA_SCAN_TIMEOUT_SECS {
        Err(t!("settings.validation.at_most", max = MAX_YARA_SCAN_TIMEOUT_SECS).into_owned())
    } else {
        Ok(parsed)
    }
}

pub(crate) fn validate_yara_max_matches(value: &str) -> Result<usize, String> {
    let parsed = value.trim().parse::<usize>().map_err(|_| {
        t!(
            "settings.validation.enter_integer",
            min = MIN_YARA_MAX_MATCHES_PER_PATTERN,
            max = MAX_YARA_MAX_MATCHES_PER_PATTERN
        )
        .into_owned()
    })?;
    if !(MIN_YARA_MAX_MATCHES_PER_PATTERN..=MAX_YARA_MAX_MATCHES_PER_PATTERN).contains(&parsed) {
        Err(t!(
            "settings.validation.between",
            min = MIN_YARA_MAX_MATCHES_PER_PATTERN,
            max = MAX_YARA_MAX_MATCHES_PER_PATTERN
        )
        .into_owned())
    } else {
        Ok(parsed)
    }
}

pub(crate) fn validate_yara_cache_max_mb(value: &str) -> Result<u64, String> {
    let parsed = value
        .trim()
        .parse::<u64>()
        .map_err(|_| t!("settings.validation.enter_integer", min = 0, max = MAX_YARA_DISK_CACHE_MAX_MB).into_owned())?;
    if parsed > MAX_YARA_DISK_CACHE_MAX_MB {
        Err(t!("settings.validation.at_most", max = MAX_YARA_DISK_CACHE_MAX_MB).into_owned())
    } else {
        Ok(parsed)
    }
}

/// Identifies a specific setting row that panels can jump to directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTarget {
    SearchMaxResults,
    StringsMaxResults,
    CompressionMaxResults,
    YaraRuleSources,
    YaraScanTimeout,
    YaraMaxMatches,
}

pub(crate) fn validate_panel_max_results(value: &str) -> Result<usize, String> {
    let parsed = value
        .trim()
        .parse::<usize>()
        .map_err(|_| t!("settings.validation.enter_integer", min = MIN_PANEL_MAX_RESULTS, max = MAX_PANEL_MAX_RESULTS).into_owned())?;
    if !(MIN_PANEL_MAX_RESULTS..=MAX_PANEL_MAX_RESULTS).contains(&parsed) {
        Err(t!("settings.validation.between", min = MIN_PANEL_MAX_RESULTS, max = MAX_PANEL_MAX_RESULTS).into_owned())
    } else {
        Ok(parsed)
    }
}

pub(crate) fn matches_settings_filter(query: &str, section: &str, label: &str, description: &str) -> bool {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return true;
    }
    let haystack = format!("{section} {label} {description}").to_lowercase();
    trimmed.split_whitespace().all(|term| haystack.contains(&term.to_lowercase()))
}

pub struct SettingsView {
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    pending_scroll_target: Option<SettingsTarget>,
    highlighted_target: Option<SettingsTarget>,
    highlight_clear_task: Option<Task<()>>,
    filter_input: Entity<InputState>,
    theme_select: Entity<SelectState<ThemeListDelegate>>,
    diff_html_theme_select: Entity<SelectState<SearchableVec<crate::theme::DiffHtmlThemeOption>>>,
    font_family_input: Entity<InputState>,
    font_size_input: Entity<InputState>,
    bytes_per_row_input: Entity<InputState>,
    search_max_results_input: Entity<InputState>,
    strings_max_results_input: Entity<InputState>,
    compression_max_results_input: Entity<InputState>,
    structure_yaml_sha_threshold_input: Entity<InputState>,
    diff_html_context_rows_input: Entity<InputState>,
    diff_html_max_rows_input: Entity<InputState>,
    yara_timeout_input: Entity<InputState>,
    yara_max_matches_input: Entity<InputState>,
    yara_cache_max_mb_input: Entity<InputState>,
    font_family_error: Option<String>,
    font_size_error: Option<String>,
    bytes_per_row_error: Option<String>,
    search_max_results_error: Option<String>,
    strings_max_results_error: Option<String>,
    compression_max_results_error: Option<String>,
    yaml_sha_threshold_error: Option<String>,
    diff_html_context_rows_error: Option<String>,
    diff_html_max_rows_error: Option<String>,
    yara_timeout_error: Option<String>,
    yara_max_matches_error: Option<String>,
    yara_cache_max_mb_error: Option<String>,
    is_clearing_yara_cache: bool,
    yara_cache_prune_task: Option<Task<()>>,
    yara_cache_action_task: Option<Task<()>>,
    yara_source_states: HashMap<PathBuf, (bool, bool)>,
    last_probed_yara_sources: Vec<PathBuf>,
    yara_source_probe_task: Option<Task<()>>,
    save_debounce_task: Option<Task<()>>,
    theme_preview_state: Rc<RefCell<ThemePreviewState>>,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let theme_preview_state = Rc::new(RefCell::new(ThemePreviewState::default()));

        let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("settings.filter_placeholder").into_owned()));

        let all_themes = crate::theme::all_theme_names(cx);
        let active_theme_name = cx.theme().theme_name().clone();
        let current_idx = all_themes.iter().position(|t| t == &active_theme_name).unwrap_or(0);
        let select_handle = Rc::new(RefCell::new(None));
        let delegate = ThemeListDelegate::new(all_themes.clone(), theme_preview_state.clone()).with_select_handle(select_handle.clone());
        let theme_select = cx.new(|cx| SelectState::new(delegate, Some(IndexPath::new(current_idx)), window, cx).searchable(true));
        *select_handle.borrow_mut() = Some(theme_select.downgrade());

        let diff_theme_options = crate::theme::diff_html_theme_items(&all_themes, t!("common.follow_app_theme").into_owned());
        let current_diff_theme = &cx.global::<DiffHtmlExportSettings>().theme;
        let current_diff_theme_idx = diff_theme_options.iter().position(|opt| &opt.theme == current_diff_theme).unwrap_or(0);
        let diff_html_theme_select =
            cx.new(|cx| SelectState::new(SearchableVec::new(diff_theme_options), Some(IndexPath::new(current_diff_theme_idx)), window, cx).searchable(true));

        let font_family_input = cx.new(|cx| InputState::new(window, cx));
        let font_size_input = cx.new(|cx| InputState::new(window, cx).step(1.0).min(MIN_FONT_SIZE as f64).max(MAX_FONT_SIZE as f64));
        let bytes_per_row_input = cx.new(|cx| {
            InputState::new(window, cx)
                .step(1.0)
                .min(MIN_BYTES_PER_ROW as f64)
                .max(MAX_BYTES_PER_ROW as f64)
        });
        let search_max_results_input = cx.new(|cx| {
            InputState::new(window, cx)
                .step(1000.0)
                .min(MIN_PANEL_MAX_RESULTS as f64)
                .max(MAX_PANEL_MAX_RESULTS as f64)
        });
        let strings_max_results_input = cx.new(|cx| {
            InputState::new(window, cx)
                .step(1000.0)
                .min(MIN_PANEL_MAX_RESULTS as f64)
                .max(MAX_PANEL_MAX_RESULTS as f64)
        });
        let compression_max_results_input = cx.new(|cx| {
            InputState::new(window, cx)
                .step(1000.0)
                .min(MIN_PANEL_MAX_RESULTS as f64)
                .max(MAX_PANEL_MAX_RESULTS as f64)
        });
        let structure_yaml_sha_threshold_input = cx.new(|cx| InputState::new(window, cx).step(1.0).min(0.0).max(MAX_STRUCTURE_YAML_SHA_THRESHOLD as f64));
        let diff_html_context_rows_input = cx.new(|cx| InputState::new(window, cx).step(1.0).min(0.0).max(MAX_DIFF_HTML_CONTEXT_ROWS as f64));
        let diff_html_max_rows_input = cx.new(|cx| InputState::new(window, cx).step(500.0).min(0.0).max(MAX_DIFF_HTML_MAX_ROWS as f64));
        let yara_timeout_input = cx.new(|cx| InputState::new(window, cx).step(5.0).min(0.0).max(MAX_YARA_SCAN_TIMEOUT_SECS as f64));
        let yara_max_matches_input = cx.new(|cx| {
            InputState::new(window, cx)
                .step(100.0)
                .min(MIN_YARA_MAX_MATCHES_PER_PATTERN as f64)
                .max(MAX_YARA_MAX_MATCHES_PER_PATTERN as f64)
        });
        let yara_cache_max_mb_input = cx.new(|cx| InputState::new(window, cx).step(32.0).min(0.0).max(MAX_YARA_DISK_CACHE_MAX_MB as f64));

        // The global must be retrieved after the entities have been created.
        let (
            family,
            size,
            bytes_per_row,
            search_max_results,
            strings_max_results,
            compression_max_results,
            yaml_sha_threshold,
            diff_ctx_rows,
            diff_max_rows,
            yara_timeout,
            yara_max_matches,
            yara_cache_max_mb,
        ) = {
            let appearance = cx.global::<Appearance>();
            let bytes_per_row = cx.global::<BytesPerRow>().0;
            let scan_limits = cx.global::<ScanLimitsSettings>();
            let yaml_sha_threshold = cx.global::<StructureYamlShaThreshold>().0;
            let diff_export = cx.global::<DiffHtmlExportSettings>();
            let yara = cx.global::<YaraSettings>();
            (
                appearance.font_family.clone(),
                appearance.font_size.to_string(),
                bytes_per_row.to_string(),
                scan_limits.search_max_results.to_string(),
                scan_limits.strings_max_results.to_string(),
                scan_limits.compression_max_results.to_string(),
                yaml_sha_threshold.to_string(),
                diff_export.context_rows.to_string(),
                diff_export.max_rows.to_string(),
                yara.scan_timeout_secs.to_string(),
                yara.max_matches_per_pattern.to_string(),
                yara.disk_cache_max_mb.to_string(),
            )
        };

        // Set initial values
        font_family_input.update(cx, |input: &mut InputState, cx| {
            input.set_value(family, window, cx);
        });

        font_size_input.update(cx, |input: &mut InputState, cx| {
            input.set_value(size, window, cx);
        });

        bytes_per_row_input.update(cx, |input: &mut InputState, cx| {
            input.set_value(bytes_per_row, window, cx);
        });

        search_max_results_input.update(cx, |input: &mut InputState, cx| {
            input.set_value(search_max_results, window, cx);
        });

        strings_max_results_input.update(cx, |input: &mut InputState, cx| {
            input.set_value(strings_max_results, window, cx);
        });

        compression_max_results_input.update(cx, |input: &mut InputState, cx| {
            input.set_value(compression_max_results, window, cx);
        });

        structure_yaml_sha_threshold_input.update(cx, |input: &mut InputState, cx| {
            input.set_value(yaml_sha_threshold, window, cx);
        });

        diff_html_context_rows_input.update(cx, |input: &mut InputState, cx| {
            input.set_value(diff_ctx_rows, window, cx);
        });

        diff_html_max_rows_input.update(cx, |input: &mut InputState, cx| {
            input.set_value(diff_max_rows, window, cx);
        });

        yara_timeout_input.update(cx, |input: &mut InputState, cx| {
            input.set_value(yara_timeout, window, cx);
        });

        yara_max_matches_input.update(cx, |input: &mut InputState, cx| {
            input.set_value(yara_max_matches, window, cx);
        });

        yara_cache_max_mb_input.update(cx, |input: &mut InputState, cx| {
            input.set_value(yara_cache_max_mb, window, cx);
        });

        let mut subscriptions = Vec::new();

        subscriptions.push(cx.subscribe(&filter_input, |_, _, event: &input::InputEvent, cx| {
            if let input::InputEvent::Change = event {
                cx.notify();
            }
        }));

        subscriptions.push(cx.observe_global_in::<Appearance>(window, |this, window, cx| {
            this.sync_inputs_from_globals(window, cx);
        }));

        subscriptions.push(cx.observe_global_in::<BytesPerRow>(window, |this, window, cx| {
            this.sync_inputs_from_globals(window, cx);
        }));

        subscriptions.push(cx.observe_global_in::<ScanLimitsSettings>(window, |this, window, cx| {
            this.sync_inputs_from_globals(window, cx);
            cx.notify();
        }));

        subscriptions.push(cx.observe_global::<Theme>(|_, cx| {
            cx.notify();
        }));

        subscriptions.push(cx.observe_global_in::<Language>(window, |this, window, cx| {
            this.filter_input.update(cx, |input, cx| {
                input.set_placeholder(t!("settings.filter_placeholder").into_owned(), window, cx);
            });
            let all_themes = crate::theme::all_theme_names(cx);
            let options = crate::theme::diff_html_theme_items(&all_themes, t!("common.follow_app_theme").into_owned());
            let current_diff_theme = cx.global::<DiffHtmlExportSettings>().theme.clone();
            let idx = options.iter().position(|opt| opt.theme == current_diff_theme).unwrap_or(0);
            this.diff_html_theme_select.update(cx, |select, cx| {
                select.set_items(SearchableVec::new(options), window, cx);
                select.set_selected_index(Some(IndexPath::new(idx)), window, cx);
            });
            this.revalidate_errors(cx);
            cx.notify();
        }));

        subscriptions.push(cx.observe_global::<Encoding>(|_, cx| {
            cx.notify();
        }));

        subscriptions.push(cx.observe_global::<DisplayRadix>(|_, cx| {
            cx.notify();
        }));

        subscriptions.push(cx.observe_global::<HexCase>(|_, cx| {
            cx.notify();
        }));

        subscriptions.push(cx.observe_global::<ByteGroupSize>(|_, cx| {
            cx.notify();
        }));

        subscriptions.push(cx.observe_global::<ByteOrder>(|_, cx| {
            cx.notify();
        }));

        subscriptions.push(cx.observe_global::<ByteColoring>(|_, cx| {
            cx.notify();
        }));

        subscriptions.push(cx.observe_global::<ByteCategoryColors>(|_, cx| {
            cx.notify();
        }));

        subscriptions.push(cx.observe_global_in::<StructureYamlShaThreshold>(window, |this, window, cx| {
            this.sync_inputs_from_globals(window, cx);
        }));

        subscriptions.push(cx.observe_global::<StructureYamlIncludeOffsets>(|_, cx| {
            cx.notify();
        }));

        subscriptions.push(cx.observe_global::<OverwriteDeleteBehavior>(|_, cx| {
            cx.notify();
        }));

        subscriptions.push(cx.observe_global::<ShowUnsavedChangeMarkers>(|_, cx| {
            cx.notify();
        }));

        subscriptions.push(cx.observe_global_in::<DiffHtmlExportSettings>(window, |this, window, cx| {
            this.sync_inputs_from_globals(window, cx);
            cx.notify();
        }));

        subscriptions.push(cx.observe_global_in::<YaraSettings>(window, |this, window, cx| {
            this.refresh_yara_source_states(cx);
            this.sync_inputs_from_globals(window, cx);
            cx.notify();
        }));

        subscriptions.push(cx.observe_global::<YaraRegistry>(|_, cx| {
            cx.notify();
        }));

        subscriptions.push(cx.subscribe(
            &font_family_input,
            |this, input: Entity<InputState>, event: &input::InputEvent, cx| match event {
                input::InputEvent::Change => {
                    let value = input.read(cx).value().to_string();
                    match validate_font_family(&value) {
                        Ok(valid) => {
                            this.font_family_error = None;
                            cx.update_global::<Appearance, _>(|appearance, _| {
                                appearance.font_family = valid;
                            });
                            this.schedule_debounced_save(cx);
                        }
                        Err(err) => {
                            this.font_family_error = Some(err);
                        }
                    }
                    cx.notify();
                }
                input::InputEvent::Blur | input::InputEvent::PressEnter { .. } => {
                    this.flush_debounced_save(cx);
                }
                _ => {}
            },
        ));

        subscriptions.push(
            cx.subscribe(&font_size_input, |this, input: Entity<InputState>, event: &input::InputEvent, cx| match event {
                input::InputEvent::Change => {
                    let value = input.read(cx).value().to_string();
                    match validate_font_size(&value) {
                        Ok(size) => {
                            this.font_size_error = None;
                            cx.update_global::<Appearance, _>(|appearance, _| {
                                appearance.font_size = size;
                            });
                            this.schedule_debounced_save(cx);
                        }
                        Err(err) => {
                            this.font_size_error = Some(err);
                        }
                    }
                    cx.notify();
                }
                input::InputEvent::Blur | input::InputEvent::PressEnter { .. } => {
                    this.flush_debounced_save(cx);
                }
                _ => {}
            }),
        );

        subscriptions.push(cx.subscribe(
            &bytes_per_row_input,
            |this, input: Entity<InputState>, event: &input::InputEvent, cx| match event {
                input::InputEvent::Change => {
                    let value = input.read(cx).value().to_string();
                    match validate_bytes_per_row(&value) {
                        Ok(bpr) => {
                            this.bytes_per_row_error = None;
                            cx.update_global::<BytesPerRow, _>(|bytes_per_row, _| {
                                bytes_per_row.0 = bpr;
                            });
                            this.schedule_debounced_save(cx);
                        }
                        Err(err) => {
                            this.bytes_per_row_error = Some(err);
                        }
                    }
                    cx.notify();
                }
                input::InputEvent::Blur | input::InputEvent::PressEnter { .. } => {
                    this.flush_debounced_save(cx);
                }
                _ => {}
            },
        ));

        subscriptions.push(cx.subscribe(
            &structure_yaml_sha_threshold_input,
            |this, input: Entity<InputState>, event: &input::InputEvent, cx| match event {
                input::InputEvent::Change => {
                    let value = input.read(cx).value().to_string();
                    match validate_yaml_sha_threshold(&value) {
                        Ok(threshold) => {
                            this.yaml_sha_threshold_error = None;
                            cx.update_global::<StructureYamlShaThreshold, _>(|current, _| {
                                current.0 = threshold;
                            });
                            this.schedule_debounced_save(cx);
                        }
                        Err(err) => {
                            this.yaml_sha_threshold_error = Some(err);
                        }
                    }
                    cx.notify();
                }
                input::InputEvent::Blur | input::InputEvent::PressEnter { .. } => {
                    this.flush_debounced_save(cx);
                }
                _ => {}
            },
        ));

        subscriptions.push(cx.subscribe(
            &diff_html_context_rows_input,
            |this, input: Entity<InputState>, event: &input::InputEvent, cx| match event {
                input::InputEvent::Change => {
                    let value = input.read(cx).value().to_string();
                    match validate_diff_html_context_rows(&value) {
                        Ok(rows) => {
                            this.diff_html_context_rows_error = None;
                            cx.update_global::<DiffHtmlExportSettings, _>(|current, _| {
                                current.context_rows = rows;
                            });
                            this.schedule_debounced_save(cx);
                        }
                        Err(err) => {
                            this.diff_html_context_rows_error = Some(err);
                        }
                    }
                    cx.notify();
                }
                input::InputEvent::Blur | input::InputEvent::PressEnter { .. } => {
                    this.flush_debounced_save(cx);
                }
                _ => {}
            },
        ));

        subscriptions.push(cx.subscribe(
            &diff_html_max_rows_input,
            |this, input: Entity<InputState>, event: &input::InputEvent, cx| match event {
                input::InputEvent::Change => {
                    let value = input.read(cx).value().to_string();
                    match validate_diff_html_max_rows(&value) {
                        Ok(rows) => {
                            this.diff_html_max_rows_error = None;
                            cx.update_global::<DiffHtmlExportSettings, _>(|current, _| {
                                current.max_rows = rows;
                            });
                            this.schedule_debounced_save(cx);
                        }
                        Err(err) => {
                            this.diff_html_max_rows_error = Some(err);
                        }
                    }
                    cx.notify();
                }
                input::InputEvent::Blur | input::InputEvent::PressEnter { .. } => {
                    this.flush_debounced_save(cx);
                }
                _ => {}
            },
        ));

        subscriptions.push(cx.subscribe(
            &yara_timeout_input,
            |this, input: Entity<InputState>, event: &input::InputEvent, cx| match event {
                input::InputEvent::Change => {
                    let value = input.read(cx).value().to_string();
                    match validate_yara_scan_timeout(&value) {
                        Ok(secs) => {
                            this.yara_timeout_error = None;
                            cx.update_global::<YaraSettings, _>(|current, _| {
                                current.scan_timeout_secs = secs;
                            });
                            this.schedule_debounced_save(cx);
                        }
                        Err(err) => {
                            this.yara_timeout_error = Some(err);
                        }
                    }
                    cx.notify();
                }
                input::InputEvent::Blur | input::InputEvent::PressEnter { .. } => {
                    this.flush_debounced_save(cx);
                }
                _ => {}
            },
        ));

        subscriptions.push(cx.subscribe(
            &yara_max_matches_input,
            |this, input: Entity<InputState>, event: &input::InputEvent, cx| match event {
                input::InputEvent::Change => {
                    let value = input.read(cx).value().to_string();
                    match validate_yara_max_matches(&value) {
                        Ok(max_matches) => {
                            this.yara_max_matches_error = None;
                            cx.update_global::<YaraSettings, _>(|current, _| {
                                current.max_matches_per_pattern = max_matches;
                            });
                            this.schedule_debounced_save(cx);
                        }
                        Err(err) => {
                            this.yara_max_matches_error = Some(err);
                        }
                    }
                    cx.notify();
                }
                input::InputEvent::Blur | input::InputEvent::PressEnter { .. } => {
                    this.flush_debounced_save(cx);
                }
                _ => {}
            },
        ));

        subscriptions.push(cx.subscribe(
            &search_max_results_input,
            |this, input: Entity<InputState>, event: &input::InputEvent, cx| match event {
                input::InputEvent::Change => {
                    let value = input.read(cx).value().to_string();
                    match validate_panel_max_results(&value) {
                        Ok(limit) => {
                            this.search_max_results_error = None;
                            cx.update_global::<ScanLimitsSettings, _>(|current, _| {
                                current.search_max_results = limit;
                            });
                            this.schedule_debounced_save(cx);
                        }
                        Err(err) => {
                            this.search_max_results_error = Some(err);
                        }
                    }
                    cx.notify();
                }
                input::InputEvent::Blur | input::InputEvent::PressEnter { .. } => {
                    this.flush_debounced_save(cx);
                }
                _ => {}
            },
        ));

        subscriptions.push(cx.subscribe(
            &strings_max_results_input,
            |this, input: Entity<InputState>, event: &input::InputEvent, cx| match event {
                input::InputEvent::Change => {
                    let value = input.read(cx).value().to_string();
                    match validate_panel_max_results(&value) {
                        Ok(limit) => {
                            this.strings_max_results_error = None;
                            cx.update_global::<ScanLimitsSettings, _>(|current, _| {
                                current.strings_max_results = limit;
                            });
                            this.schedule_debounced_save(cx);
                        }
                        Err(err) => {
                            this.strings_max_results_error = Some(err);
                        }
                    }
                    cx.notify();
                }
                input::InputEvent::Blur | input::InputEvent::PressEnter { .. } => {
                    this.flush_debounced_save(cx);
                }
                _ => {}
            },
        ));

        subscriptions.push(cx.subscribe(
            &compression_max_results_input,
            |this, input: Entity<InputState>, event: &input::InputEvent, cx| match event {
                input::InputEvent::Change => {
                    let value = input.read(cx).value().to_string();
                    match validate_panel_max_results(&value) {
                        Ok(limit) => {
                            this.compression_max_results_error = None;
                            cx.update_global::<ScanLimitsSettings, _>(|current, _| {
                                current.compression_max_results = limit;
                            });
                            this.schedule_debounced_save(cx);
                        }
                        Err(err) => {
                            this.compression_max_results_error = Some(err);
                        }
                    }
                    cx.notify();
                }
                input::InputEvent::Blur | input::InputEvent::PressEnter { .. } => {
                    this.flush_debounced_save(cx);
                }
                _ => {}
            },
        ));

        subscriptions.push(cx.subscribe(
            &yara_cache_max_mb_input,
            |this, input: Entity<InputState>, event: &input::InputEvent, cx| match event {
                input::InputEvent::Change => {
                    let value = input.read(cx).value().to_string();
                    match validate_yara_cache_max_mb(&value) {
                        Ok(max_mb) => {
                            this.yara_cache_max_mb_error = None;
                            cx.update_global::<YaraSettings, _>(|current, _| {
                                current.disk_cache_max_mb = max_mb;
                            });
                            this.schedule_debounced_save(cx);
                            this.schedule_yara_cache_prune(max_mb, 600, cx);
                        }
                        Err(err) => {
                            this.yara_cache_max_mb_error = Some(err);
                        }
                    }
                    cx.notify();
                }
                input::InputEvent::Blur | input::InputEvent::PressEnter { .. } => {
                    this.flush_debounced_save(cx);
                    if this.yara_cache_max_mb_error.is_none() {
                        let max_mb = cx.global::<YaraSettings>().disk_cache_max_mb;
                        this.schedule_yara_cache_prune(max_mb, 0, cx);
                    }
                }
                _ => {}
            },
        ));

        if let Some(service) = cx.try_global::<AppState>().map(|s| s.yara_service.clone()) {
            let bg_task = service.inspect_cache_stats(cx);
            cx.spawn(async move |_, cx| {
                let stats = bg_task.await;
                cx.update(|cx| {
                    YaraRegistry::set_cache_stats(cx, stats);
                });
            })
            .detach();
        }

        subscriptions.push(cx.subscribe(&theme_select, |this, _, event: &SelectEvent<ThemeListDelegate>, cx| {
            if let SelectEvent::Confirm(Some(theme_name)) = event {
                this.theme_preview_state.borrow_mut().confirm();
                crate::theme::apply_theme_by_name(theme_name, None, cx);
                crate::settings::save_current(cx);
                cx.notify();
            }
        }));

        subscriptions.push(cx.subscribe(
            &diff_html_theme_select,
            |_, _, event: &SelectEvent<SearchableVec<crate::theme::DiffHtmlThemeOption>>, cx| {
                if let SelectEvent::Confirm(Some(selected)) = event {
                    let next_theme = selected.clone();
                    cx.update_global::<DiffHtmlExportSettings, _>(|s, _| s.theme = next_theme);
                    crate::settings::save_current(cx);
                    cx.notify();
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(&theme_select, window, |this, _, _event: &DismissEvent, window, cx| {
            let origin = this.theme_preview_state.borrow_mut().cancel();
            if let Some(origin) = origin {
                crate::theme::apply_theme_by_name(&origin, None, cx);
                this.sync_inputs_from_globals(window, cx);
                cx.notify();
            }
        }));

        let preview_state = theme_preview_state.clone();
        let sub = cx.observe_keystrokes(move |_this, event, window, cx| {
            if !preview_state.borrow().is_open() {
                return;
            }
            let is_list = event.context_stack.iter().any(|c| c.contains("List"));
            if is_list && !event.keystroke.modifiers.modified() {
                let is_nav = event.keystroke.key == "down"
                    || event.keystroke.key == "up"
                    || event
                        .action
                        .as_ref()
                        .map(|a| a.name() == "SelectDown" || a.name() == "SelectUp")
                        .unwrap_or(false);

                if is_nav
                    && let Some(selected_ix) = _this.theme_select.read(cx).selected_index(cx)
                    && let Some(theme_name) = preview_state.borrow().visible_theme_at(selected_ix.row).cloned()
                {
                    let need_apply = {
                        let mut state = preview_state.borrow_mut();
                        state.start_preview(cx.theme().theme_name().clone());
                        state.set_hover_index(selected_ix.row);
                        cx.theme().theme_name() != theme_name.as_ref()
                    };
                    if need_apply {
                        crate::theme::apply_theme_by_name(&theme_name, Some(window), cx);
                    }
                }
            }
        });
        subscriptions.push(sub);

        let mut this = Self {
            focus_handle,
            scroll_handle: ScrollHandle::new(),
            pending_scroll_target: None,
            highlighted_target: None,
            highlight_clear_task: None,
            filter_input,
            theme_select,
            diff_html_theme_select,
            font_family_input,
            font_size_input,
            bytes_per_row_input,
            search_max_results_input,
            strings_max_results_input,
            compression_max_results_input,
            structure_yaml_sha_threshold_input,
            diff_html_context_rows_input,
            diff_html_max_rows_input,
            yara_timeout_input,
            yara_max_matches_input,
            yara_cache_max_mb_input,
            font_family_error: None,
            font_size_error: None,
            bytes_per_row_error: None,
            search_max_results_error: None,
            strings_max_results_error: None,
            compression_max_results_error: None,
            yaml_sha_threshold_error: None,
            diff_html_context_rows_error: None,
            diff_html_max_rows_error: None,
            yara_timeout_error: None,
            yara_max_matches_error: None,
            yara_cache_max_mb_error: None,
            is_clearing_yara_cache: false,
            yara_cache_prune_task: None,
            yara_cache_action_task: None,
            yara_source_states: HashMap::new(),
            last_probed_yara_sources: Vec::new(),
            yara_source_probe_task: None,
            save_debounce_task: None,
            theme_preview_state,
            _subscriptions: subscriptions,
        };
        this.refresh_yara_source_states(cx);
        this
    }

    fn schedule_debounced_save(&mut self, cx: &mut Context<Self>) {
        self.save_debounce_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
            let _ = this.update(cx, |this, cx| {
                this.save_debounce_task = None;
                crate::settings::save_current(cx);
            });
        }));
    }

    fn flush_debounced_save(&mut self, cx: &mut Context<Self>) {
        if self.save_debounce_task.take().is_some() {
            crate::settings::save_current(cx);
        }
    }

    fn refresh_yara_source_states(&mut self, cx: &mut Context<Self>) {
        let sources = cx.global::<YaraSettings>().rule_sources.clone();
        if sources == self.last_probed_yara_sources {
            return;
        }
        self.last_probed_yara_sources = sources.clone();
        if sources.is_empty() {
            self.yara_source_states.clear();
            self.yara_source_probe_task = None;
            return;
        }
        self.yara_source_probe_task = Some(cx.spawn(async move |this, cx| {
            let probed = cx
                .background_executor()
                .spawn(async move {
                    let mut map = HashMap::with_capacity(sources.len());
                    for path in sources {
                        let exists = path.exists();
                        let is_dir = exists && path.is_dir();
                        map.insert(path, (exists, is_dir));
                    }
                    map
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.yara_source_states = probed;
                this.yara_source_probe_task = None;
                cx.notify();
            });
        }));
    }

    /// Clears any active settings filter, scrolls directly to `target`, briefly highlights the row,
    /// and focuses its numeric input when applicable.
    pub fn jump_to_setting(&mut self, target: SettingsTarget, window: &mut Window, cx: &mut Context<Self>) {
        if !self.filter_input.read(cx).value().is_empty() {
            self.filter_input.update(cx, |input, cx| {
                input.set_value("", window, cx);
            });
        }

        self.pending_scroll_target = Some(target);
        self.highlighted_target = Some(target);

        match target {
            SettingsTarget::SearchMaxResults => {
                self.search_max_results_input.update(cx, |input, cx| input.focus(window, cx));
            }
            SettingsTarget::StringsMaxResults => {
                self.strings_max_results_input.update(cx, |input, cx| input.focus(window, cx));
            }
            SettingsTarget::CompressionMaxResults => {
                self.compression_max_results_input.update(cx, |input, cx| input.focus(window, cx));
            }
            SettingsTarget::YaraScanTimeout => {
                self.yara_timeout_input.update(cx, |input, cx| input.focus(window, cx));
            }
            SettingsTarget::YaraMaxMatches => {
                self.yara_max_matches_input.update(cx, |input, cx| input.focus(window, cx));
            }
            SettingsTarget::YaraRuleSources => {
                self.focus_handle.focus(window, cx);
            }
        }

        self.highlight_clear_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(2500)).await;
            let _ = this.update(cx, |this, cx| {
                this.highlighted_target = None;
                this.highlight_clear_task = None;
                cx.notify();
            });
        }));

        cx.notify();
    }

    fn sync_inputs_from_globals(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let appearance = cx.global::<Appearance>();
        let family = appearance.font_family.clone();
        let size_str = appearance.font_size.to_string();
        let bytes_per_row_str = cx.global::<BytesPerRow>().0.to_string();
        let scan_limits = cx.global::<ScanLimitsSettings>();
        let search_max_results_str = scan_limits.search_max_results.to_string();
        let strings_max_results_str = scan_limits.strings_max_results.to_string();
        let compression_max_results_str = scan_limits.compression_max_results.to_string();
        let yaml_sha_threshold_str = cx.global::<StructureYamlShaThreshold>().0.to_string();
        let diff_export = cx.global::<DiffHtmlExportSettings>();
        let diff_ctx_str = diff_export.context_rows.to_string();
        let diff_max_str = diff_export.max_rows.to_string();
        let diff_theme = diff_export.theme.clone();
        let yara = cx.global::<YaraSettings>();
        let yara_timeout_str = yara.scan_timeout_secs.to_string();
        let yara_max_matches_str = yara.max_matches_per_pattern.to_string();
        let yara_cache_max_mb_str = yara.disk_cache_max_mb.to_string();

        let active_theme = cx.theme().theme_name().clone();
        self.theme_select.update(cx, |select, cx| {
            if select.selected_value() != Some(&active_theme) {
                select.set_selected_value(&active_theme, window, cx);
            }
        });
        self.diff_html_theme_select.update(cx, |select, cx| {
            if select.selected_value() != Some(&diff_theme) {
                select.set_selected_value(&diff_theme, window, cx);
                if select.selected_value().is_none() {
                    select.set_selected_index(Some(IndexPath::new(0)), window, cx);
                }
            }
        });

        self.font_family_input.update(cx, |input, cx| {
            if input.value() != family.as_str() {
                input.set_value(family, window, cx);
            }
        });
        self.font_size_input.update(cx, |input, cx| {
            if input.value() != size_str.as_str() {
                input.set_value(size_str, window, cx);
            }
        });
        self.bytes_per_row_input.update(cx, |input, cx| {
            if input.value() != bytes_per_row_str.as_str() {
                input.set_value(bytes_per_row_str, window, cx);
            }
        });
        self.search_max_results_input.update(cx, |input, cx| {
            if input.value() != search_max_results_str.as_str() {
                input.set_value(search_max_results_str, window, cx);
            }
        });
        self.strings_max_results_input.update(cx, |input, cx| {
            if input.value() != strings_max_results_str.as_str() {
                input.set_value(strings_max_results_str, window, cx);
            }
        });
        self.compression_max_results_input.update(cx, |input, cx| {
            if input.value() != compression_max_results_str.as_str() {
                input.set_value(compression_max_results_str, window, cx);
            }
        });
        self.structure_yaml_sha_threshold_input.update(cx, |input, cx| {
            if input.value() != yaml_sha_threshold_str.as_str() {
                input.set_value(yaml_sha_threshold_str, window, cx);
            }
        });
        self.diff_html_context_rows_input.update(cx, |input, cx| {
            if input.value() != diff_ctx_str.as_str() {
                input.set_value(diff_ctx_str, window, cx);
            }
        });
        self.diff_html_max_rows_input.update(cx, |input, cx| {
            if input.value() != diff_max_str.as_str() {
                input.set_value(diff_max_str, window, cx);
            }
        });
        self.yara_timeout_input.update(cx, |input, cx| {
            if input.value() != yara_timeout_str.as_str() {
                input.set_value(yara_timeout_str, window, cx);
            }
        });
        self.yara_max_matches_input.update(cx, |input, cx| {
            if input.value() != yara_max_matches_str.as_str() {
                input.set_value(yara_max_matches_str, window, cx);
            }
        });
        self.yara_cache_max_mb_input.update(cx, |input, cx| {
            if input.value() != yara_cache_max_mb_str.as_str() {
                input.set_value(yara_cache_max_mb_str, window, cx);
            }
        });
        self.font_family_error = None;
        self.font_size_error = None;
        self.bytes_per_row_error = None;
        self.search_max_results_error = None;
        self.strings_max_results_error = None;
        self.compression_max_results_error = None;
        self.yaml_sha_threshold_error = None;
        self.diff_html_context_rows_error = None;
        self.diff_html_max_rows_error = None;
        self.yara_timeout_error = None;
        self.yara_max_matches_error = None;
        self.yara_cache_max_mb_error = None;
    }

    fn revalidate_errors(&mut self, cx: &App) {
        if self.font_family_error.is_some() {
            self.font_family_error = validate_font_family(&self.font_family_input.read(cx).value()).err();
        }
        if self.font_size_error.is_some() {
            self.font_size_error = validate_font_size(&self.font_size_input.read(cx).value()).err();
        }
        if self.bytes_per_row_error.is_some() {
            self.bytes_per_row_error = validate_bytes_per_row(&self.bytes_per_row_input.read(cx).value()).err();
        }
        if self.search_max_results_error.is_some() {
            self.search_max_results_error = validate_panel_max_results(&self.search_max_results_input.read(cx).value()).err();
        }
        if self.strings_max_results_error.is_some() {
            self.strings_max_results_error = validate_panel_max_results(&self.strings_max_results_input.read(cx).value()).err();
        }
        if self.compression_max_results_error.is_some() {
            self.compression_max_results_error = validate_panel_max_results(&self.compression_max_results_input.read(cx).value()).err();
        }
        if self.yaml_sha_threshold_error.is_some() {
            self.yaml_sha_threshold_error = validate_yaml_sha_threshold(&self.structure_yaml_sha_threshold_input.read(cx).value()).err();
        }
        if self.diff_html_context_rows_error.is_some() {
            self.diff_html_context_rows_error = validate_diff_html_context_rows(&self.diff_html_context_rows_input.read(cx).value()).err();
        }
        if self.diff_html_max_rows_error.is_some() {
            self.diff_html_max_rows_error = validate_diff_html_max_rows(&self.diff_html_max_rows_input.read(cx).value()).err();
        }
        if self.yara_timeout_error.is_some() {
            self.yara_timeout_error = validate_yara_scan_timeout(&self.yara_timeout_input.read(cx).value()).err();
        }
        if self.yara_max_matches_error.is_some() {
            self.yara_max_matches_error = validate_yara_max_matches(&self.yara_max_matches_input.read(cx).value()).err();
        }
        if self.yara_cache_max_mb_error.is_some() {
            self.yara_cache_max_mb_error = validate_yara_cache_max_mb(&self.yara_cache_max_mb_input.read(cx).value()).err();
        }
    }

    fn has_any_modified_setting(&self, cx: &App) -> bool {
        let active_theme = cx.theme().theme_name().clone();
        let saved_theme = self.theme_preview_state.borrow().origin().cloned().unwrap_or(active_theme);
        let appearance = cx.global::<Appearance>();
        let default_appearance = Appearance::default();

        *cx.global::<Language>() != Language::default()
            || saved_theme != crate::settings::DEFAULT_LIGHT_THEME
            || appearance.font_family != default_appearance.font_family
            || (appearance.font_size - default_appearance.font_size).abs() > f32::EPSILON
            || cx.global::<BytesPerRow>().0 != DEFAULT_BYTES_PER_ROW
            || *cx.global::<ScanLimitsSettings>() != ScanLimitsSettings::default()
            || *cx.global::<Encoding>() != Encoding::default()
            || *cx.global::<DisplayRadix>() != DisplayRadix::default()
            || *cx.global::<HexCase>() != HexCase::default()
            || *cx.global::<ByteGroupSize>() != ByteGroupSize::default()
            || *cx.global::<ByteOrder>() != ByteOrder::default()
            || *cx.global::<OverwriteDeleteBehavior>() != OverwriteDeleteBehavior::default()
            || *cx.global::<ByteColoring>() != ByteColoring::default()
            || *cx.global::<ByteCategoryColors>() != ByteCategoryColors::default()
            || cx.global::<StructureYamlShaThreshold>().0 != crate::settings::DEFAULT_STRUCTURE_YAML_SHA_THRESHOLD
            || cx.global::<StructureYamlIncludeOffsets>().0 != crate::settings::DEFAULT_STRUCTURE_YAML_INCLUDE_OFFSETS
            || cx.global::<ShowUnsavedChangeMarkers>().0 != DEFAULT_SHOW_UNSAVED_CHANGE_MARKERS
            || *cx.global::<DiffHtmlExportSettings>() != DiffHtmlExportSettings::default()
            || *cx.global::<YaraSettings>() != YaraSettings::default()
    }

    fn reset_all_to_defaults(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let default_appearance = Appearance::default();
        let default_theme = SharedString::from(crate::settings::DEFAULT_LIGHT_THEME);
        self.theme_select.update(cx, |select, cx| {
            select.set_selected_value(&default_theme, window, cx);
        });
        crate::theme::apply_theme_by_name(crate::settings::DEFAULT_LIGHT_THEME, Some(window), cx);
        self.theme_preview_state.borrow_mut().confirm();

        cx.update_global::<Appearance, _>(|current, _| {
            *current = default_appearance.clone();
        });
        cx.update_global::<BytesPerRow, _>(|current, _| {
            current.0 = DEFAULT_BYTES_PER_ROW;
        });
        cx.update_global::<ScanLimitsSettings, _>(|current, _| {
            *current = ScanLimitsSettings::default();
        });
        cx.update_global::<Encoding, _>(|current, _| {
            *current = Encoding::default();
        });
        cx.update_global::<DisplayRadix, _>(|current, _| {
            *current = DisplayRadix::default();
        });
        cx.update_global::<HexCase, _>(|current, _| {
            *current = HexCase::default();
        });
        cx.update_global::<ByteGroupSize, _>(|current, _| {
            *current = ByteGroupSize::default();
        });
        cx.update_global::<ByteOrder, _>(|current, _| {
            *current = ByteOrder::default();
        });
        cx.update_global::<OverwriteDeleteBehavior, _>(|current, _| {
            *current = OverwriteDeleteBehavior::default();
        });
        cx.update_global::<ByteColoring, _>(|current, _| {
            *current = ByteColoring::default();
        });
        cx.update_global::<ByteCategoryColors, _>(|current, _| {
            current.reset_all();
        });
        cx.update_global::<StructureYamlShaThreshold, _>(|current, _| {
            current.0 = crate::settings::DEFAULT_STRUCTURE_YAML_SHA_THRESHOLD;
        });
        cx.update_global::<StructureYamlIncludeOffsets, _>(|current, _| {
            current.0 = crate::settings::DEFAULT_STRUCTURE_YAML_INCLUDE_OFFSETS;
        });
        cx.update_global::<ShowUnsavedChangeMarkers, _>(|current, _| {
            current.0 = DEFAULT_SHOW_UNSAVED_CHANGE_MARKERS;
        });
        cx.update_global::<DiffHtmlExportSettings, _>(|current, _| {
            *current = DiffHtmlExportSettings::default();
        });
        cx.update_global::<YaraSettings, _>(|current, _| {
            *current = YaraSettings::default();
        });
        self.diff_html_theme_select.update(cx, |select, cx| {
            select.set_selected_index(Some(IndexPath::new(0)), window, cx);
        });

        self.font_family_input.update(cx, |input, cx| {
            input.set_value(default_appearance.font_family, window, cx);
        });
        self.font_size_input.update(cx, |input, cx| {
            input.set_value(default_appearance.font_size.to_string(), window, cx);
        });
        self.bytes_per_row_input.update(cx, |input, cx| {
            input.set_value(DEFAULT_BYTES_PER_ROW.to_string(), window, cx);
        });
        self.search_max_results_input.update(cx, |input, cx| {
            input.set_value(DEFAULT_SEARCH_MAX_RESULTS.to_string(), window, cx);
        });
        self.strings_max_results_input.update(cx, |input, cx| {
            input.set_value(DEFAULT_STRINGS_MAX_RESULTS.to_string(), window, cx);
        });
        self.compression_max_results_input.update(cx, |input, cx| {
            input.set_value(DEFAULT_COMPRESSION_MAX_RESULTS.to_string(), window, cx);
        });
        self.structure_yaml_sha_threshold_input.update(cx, |input, cx| {
            input.set_value(crate::settings::DEFAULT_STRUCTURE_YAML_SHA_THRESHOLD.to_string(), window, cx);
        });
        self.diff_html_context_rows_input.update(cx, |input, cx| {
            input.set_value(DEFAULT_DIFF_HTML_CONTEXT_ROWS.to_string(), window, cx);
        });
        self.diff_html_max_rows_input.update(cx, |input, cx| {
            input.set_value(DEFAULT_DIFF_HTML_MAX_ROWS.to_string(), window, cx);
        });
        self.yara_timeout_input.update(cx, |input, cx| {
            input.set_value(DEFAULT_YARA_SCAN_TIMEOUT_SECS.to_string(), window, cx);
        });
        self.yara_max_matches_input.update(cx, |input, cx| {
            input.set_value(DEFAULT_YARA_MAX_MATCHES_PER_PATTERN.to_string(), window, cx);
        });
        self.yara_cache_max_mb_input.update(cx, |input, cx| {
            input.set_value(DEFAULT_YARA_DISK_CACHE_MAX_MB.to_string(), window, cx);
        });
        self.schedule_yara_cache_prune(DEFAULT_YARA_DISK_CACHE_MAX_MB, 0, cx);
        self.font_family_error = None;
        self.font_size_error = None;
        self.bytes_per_row_error = None;
        self.search_max_results_error = None;
        self.strings_max_results_error = None;
        self.compression_max_results_error = None;
        self.yaml_sha_threshold_error = None;
        self.diff_html_context_rows_error = None;
        self.diff_html_max_rows_error = None;
        self.yara_timeout_error = None;
        self.yara_max_matches_error = None;
        self.yara_cache_max_mb_error = None;

        i18n::set_language(Language::default(), cx);
        window.push_notification(Notification::info(t!("settings.reset_all_done").into_owned()), cx);
        cx.notify();
    }

    fn schedule_yara_cache_prune(&mut self, max_mb: u64, debounce_ms: u64, cx: &mut Context<Self>) {
        let Some(service) = cx.try_global::<AppState>().map(|s| s.yara_service.clone()) else {
            return;
        };
        let task = cx.spawn(async move |this, cx| {
            if debounce_ms > 0 {
                cx.background_executor().timer(std::time::Duration::from_millis(debounce_ms)).await;
            }
            let bg_task = cx.update(|cx| service.prune_disk_cache_to_limit(max_mb, cx));
            let stats = bg_task.await;
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| {
                    this.yara_cache_prune_task = None;
                    YaraRegistry::set_cache_stats(cx, stats);
                    cx.notify();
                });
            }
        });
        self.yara_cache_prune_task = Some(task);
    }

    fn clear_yara_cache(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(service) = cx.try_global::<AppState>().map(|s| s.yara_service.clone()) else {
            return;
        };
        self.yara_cache_prune_task = None;
        self.is_clearing_yara_cache = true;
        let bg_task = service.clear_cache_async(cx);
        let task = cx.spawn_in(window, async move |this, window| {
            let stats = bg_task.await;
            window
                .update(|window, cx| {
                    YaraRegistry::set_cache_stats(cx, stats);
                    window.push_notification(Notification::info(t!("panel.yara.cache_cleared").into_owned()), cx);
                    if let Some(this) = this.upgrade() {
                        this.update(cx, |this, cx| {
                            this.is_clearing_yara_cache = false;
                            this.yara_cache_action_task = None;
                            cx.notify();
                        });
                    }
                })
                .ok();
        });
        self.yara_cache_action_task = Some(task);
        cx.notify();
    }

    fn prompt_add_yara_source(&mut self, directories: bool, window: &mut Window, cx: &mut Context<Self>) {
        let prompt_key = if directories {
            "settings.yara.rule_sources.select_folder_prompt"
        } else {
            "settings.yara.rule_sources.select_file_prompt"
        };
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: !directories,
            directories,
            multiple: true,
            prompt: Some(t!(prompt_key).into_owned().into()),
        });
        cx.spawn_in(window, async move |_, window| {
            if let Some(paths) = prompt.await.ok().and_then(|r| r.ok()).flatten() {
                window
                    .update(|_, cx| {
                        let mut changed = false;
                        cx.update_global::<YaraSettings, _>(|settings, _| {
                            for path in paths {
                                let canonical = path.canonicalize().unwrap_or(path);
                                if settings.add_rule_source(canonical) {
                                    changed = true;
                                }
                            }
                        });
                        if changed {
                            crate::settings::save_current(cx);
                        }
                    })
                    .ok();
            }
        })
        .detach();
    }

    fn open_reset_all_confirmation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        let view = cx.entity().clone();
        window.open_dialog(cx, move |dialog, _window, cx| {
            let theme = cx.theme();
            let view_for_confirm = view.clone();
            let view_for_ok = view.clone();
            dialog
                .w(px(420.0))
                .title(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(Icon::new(IconName::TriangleAlert).size(px(18.0)).text_color(theme.warning))
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(theme.foreground)
                                .child(t!("settings.reset_dialog.title").into_owned()),
                        ),
                )
                .content(|content, _window, cx| {
                    content.child(
                        div()
                            .py_2()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(t!("settings.reset_dialog.message").into_owned()),
                    )
                })
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("reset-all-cancel")
                                .label(t!("common.cancel").into_owned())
                                .ghost()
                                .with_size(Size::Small)
                                .on_click(|_, window, cx| {
                                    window.close_dialog(cx);
                                }),
                        )
                        .child(
                            Button::new("reset-all-confirm")
                                .label(t!("settings.reset_all").into_owned())
                                .danger()
                                .with_size(Size::Small)
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    view_for_confirm.update(cx, |this, cx| {
                                        this.reset_all_to_defaults(window, cx);
                                    });
                                }),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    view_for_ok.update(cx, |this, cx| {
                        this.reset_all_to_defaults(window, cx);
                    });
                    true
                })
        });
    }
}

fn render_setting_row(
    label: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: AnyElement,
    error: Option<&str>,
    reset_button: Option<AnyElement>,
    theme: &Theme,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .px_4()
        .py_3()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(div().text_sm().font_medium().text_color(theme.foreground).child(label.into()))
                .child(div().text_xs().text_color(theme.muted_foreground).child(description.into())),
        )
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .items_end()
                .gap_1()
                .child(
                    div().flex().items_center().gap_1p5().child(div().w(px(CONTROL_WIDTH)).child(control)).child(
                        div()
                            .w(px(RESET_SLOT_WIDTH))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .children(reset_button),
                    ),
                )
                .when_some(error, |el, msg| {
                    el.child(
                        div()
                            .w(px(CONTROL_WIDTH + RESET_SLOT_WIDTH + 6.0))
                            .text_xs()
                            .text_color(theme.danger)
                            .child(msg.to_string()),
                    )
                }),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn push_settings_section(
    out: &mut Vec<AnyElement>,
    title: impl Into<SharedString>,
    rows: impl IntoIterator<Item = (Option<SettingsTarget>, AnyElement)>,
    pending_scroll_target: Option<SettingsTarget>,
    highlighted_target: Option<SettingsTarget>,
    scroll_to_index: &mut Option<usize>,
    has_prev_section: &mut bool,
    theme: &Theme,
) {
    let rows: Vec<(Option<SettingsTarget>, AnyElement)> = rows.into_iter().collect();
    if rows.is_empty() {
        return;
    }

    let add_top_gap = *has_prev_section;
    *has_prev_section = true;

    let border_subtle = theme.border.opacity(0.5);
    let row_count = rows.len();

    out.push(
        div()
            .w_full()
            .flex_shrink_0()
            .max_w(px(780.0))
            .mx_auto()
            .px_6()
            .when(add_top_gap, |el| el.pt_5())
            .child(
                div()
                    .px_4()
                    .py_2()
                    .rounded_t_lg()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary.opacity(0.4))
                    .text_xs()
                    .font_semibold()
                    .text_color(theme.muted_foreground)
                    .child(title.into()),
            )
            .into_any_element(),
    );

    for (row_ix, (row_target, row_element)) in rows.into_iter().enumerate() {
        let is_last = row_ix + 1 == row_count;
        let is_highlighted = row_target.is_some() && row_target == highlighted_target;
        if row_target.is_some() && row_target == pending_scroll_target {
            *scroll_to_index = Some(out.len());
        }

        out.push(
            div()
                .w_full()
                .flex_shrink_0()
                .max_w(px(780.0))
                .mx_auto()
                .px_6()
                .child(
                    div()
                        .overflow_hidden()
                        .border_l_1()
                        .border_r_1()
                        .border_color(theme.border)
                        .bg(theme.tab_bar.opacity(0.4))
                        .when(is_last, |el| el.rounded_b_lg().border_b_1())
                        .child(
                            div().when(row_ix > 0, |el| el.border_t_1().border_color(border_subtle)).child(
                                div()
                                    .when(is_highlighted, |el| el.bg(theme.primary.opacity(0.12)).border_l_2().border_color(theme.primary))
                                    .child(row_element),
                            ),
                        ),
                )
                .into_any_element(),
        );
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.theme_preview_state.borrow().is_open() {
            let active_theme = cx.theme().theme_name().clone();
            self.theme_select.update(cx, |select, cx| {
                if select.selected_value() != Some(&active_theme) {
                    select.set_selected_value(&active_theme, window, cx);
                }
            });
        }

        let theme = cx.theme().clone();
        let filter_query = self.filter_input.read(cx).value().to_string();
        let any_modified = self.has_any_modified_setting(cx);

        let sec_appearance = t!("settings.section.appearance").into_owned();
        let sec_editor = t!("settings.section.editor").into_owned();
        let sec_search_scan = t!("settings.section.search_scan").into_owned();
        let sec_structure = t!("settings.section.structure").into_owned();
        let sec_diff_html = t!("settings.section.diff_html").into_owned();
        let sec_yara = t!("settings.section.yara").into_owned();
        let enabled_label = t!("settings.enabled").into_owned();
        let disabled_label = t!("settings.disabled").into_owned();

        // --- Section 1: Appearance ---
        let mut appearance_rows: Vec<AnyElement> = Vec::new();
        {
            let label = t!("settings.language.label").into_owned();
            let desc = t!("settings.language.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_appearance, &label, &desc) {
                let current_language = *cx.global::<Language>();
                let is_modified = current_language != Language::default();
                let control = Button::new("ui-language")
                    .w_full()
                    .label(i18n::language_label(current_language))
                    .outline()
                    .dropdown_caret(true)
                    .with_size(Size::Small)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
                        Language::ALL.iter().copied().fold(menu, |menu, lang| {
                            menu.item(
                                PopupMenuItem::new(i18n::language_label(lang))
                                    .checked(lang == current_language)
                                    .on_click(move |_, _, cx| {
                                        i18n::set_language(lang, cx);
                                    }),
                            )
                        })
                    })
                    .into_any_element();
                let reset = is_modified.then(|| {
                    Button::new("reset-language")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default").into_owned())
                        .on_click(cx.listener(|_, _, window, cx| {
                            i18n::set_language(Language::default(), cx);
                            let name = t!("settings.language.label").into_owned();
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                appearance_rows.push(render_setting_row(label, desc, control, None, reset, &theme));
            }
        }

        {
            let label = t!("settings.theme.label").into_owned();
            let desc = t!("settings.theme.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_appearance, &label, &desc) {
                let active_theme_name = cx.theme().theme_name().clone();
                let all_themes = crate::theme::all_theme_names(cx);
                let preview_state = self.theme_preview_state.clone();
                let saved_theme_name = preview_state.borrow().origin().cloned().unwrap_or_else(|| active_theme_name.clone());
                let is_modified = saved_theme_name != crate::settings::DEFAULT_LIGHT_THEME;

                let control = div()
                    .w_full()
                    .capture_key_down(cx.listener({
                        let all_themes = all_themes.clone();
                        move |this, event: &KeyDownEvent, window, cx| {
                            let is_popup_open = this.theme_preview_state.borrow().is_open();
                            if is_popup_open || event.keystroke.modifiers.modified() {
                                return;
                            }
                            let step_down = if event.keystroke.key == "down" {
                                Some(true)
                            } else if event.keystroke.key == "up" {
                                Some(false)
                            } else {
                                None
                            };

                            if let Some(step_down) = step_down {
                                window.prevent_default();
                                cx.stop_propagation();

                                let current_name = cx.theme().theme_name().clone();
                                let current_idx = all_themes.iter().position(|t| t == &current_name).unwrap_or(0);
                                let next_idx = cycle_theme_index(current_idx, step_down, all_themes.len());

                                if let Some(next_theme) = all_themes.get(next_idx) {
                                    let next_theme = next_theme.clone();
                                    this.theme_select.update(cx, |select, cx| {
                                        select.set_selected_index(Some(IndexPath::new(next_idx)), window, cx);
                                    });
                                    crate::theme::apply_theme_by_name(&next_theme, Some(window), cx);
                                    crate::settings::save_current(cx);
                                    this.theme_preview_state.borrow_mut().confirm();
                                    cx.notify();
                                }
                            }
                        }
                    }))
                    .child(Select::new(&self.theme_select).w_full().with_size(Size::Small))
                    .into_any_element();

                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-theme")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default").into_owned())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let default_theme = SharedString::from(crate::settings::DEFAULT_LIGHT_THEME);
                            this.theme_select.update(cx, |select, cx| {
                                select.set_selected_value(&default_theme, window, cx);
                                select.focus(window, cx);
                            });
                            crate::theme::apply_theme_by_name(crate::settings::DEFAULT_LIGHT_THEME, Some(window), cx);
                            crate::settings::save_current(cx);
                            this.theme_preview_state.borrow_mut().confirm();
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });

                appearance_rows.push(render_setting_row(label, desc, control, None, reset, &theme));
            }
        }

        // --- Section 2: Editor ---
        let mut editor_rows: Vec<AnyElement> = Vec::new();

        {
            let label = t!("settings.font_family.label").into_owned();
            let desc = t!("settings.font_family.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_editor, &label, &desc) {
                let default_family = Appearance::default().font_family;
                let is_modified = cx.global::<Appearance>().font_family != default_family;
                let control = Input::new(&self.font_family_input).small().into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-font-family")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default").into_owned())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let default_family = Appearance::default().font_family;
                            this.font_family_error = None;
                            cx.update_global::<Appearance, _>(|appearance, _| {
                                appearance.font_family = default_family.clone();
                            });
                            this.font_family_input.update(cx, |input, cx| {
                                input.set_value(default_family, window, cx);
                            });
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                editor_rows.push(render_setting_row(label, desc, control, self.font_family_error.as_deref(), reset, &theme));
            }
        }

        {
            let label = t!("settings.font_size.label").into_owned();
            let desc = t!("settings.font_size.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_editor, &label, &desc) {
                let default_size = Appearance::default().font_size;
                let is_modified = (cx.global::<Appearance>().font_size - default_size).abs() > f32::EPSILON;
                let control = NumberInput::new(&self.font_size_input).small().into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-font-size")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default").into_owned())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let default_size = Appearance::default().font_size;
                            this.font_size_error = None;
                            cx.update_global::<Appearance, _>(|appearance, _| {
                                appearance.font_size = default_size;
                            });
                            this.font_size_input.update(cx, |input, cx| {
                                input.set_value(default_size.to_string(), window, cx);
                            });
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                editor_rows.push(render_setting_row(label, desc, control, self.font_size_error.as_deref(), reset, &theme));
            }
        }

        {
            let label = t!("settings.bytes_per_row.label").into_owned();
            let desc = t!("settings.bytes_per_row.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_editor, &label, &desc) {
                let default_bytes = DEFAULT_BYTES_PER_ROW;
                let is_modified = cx.global::<BytesPerRow>().0 != default_bytes;
                let control = NumberInput::new(&self.bytes_per_row_input).small().into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-bytes-per-row")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default").into_owned())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.bytes_per_row_error = None;
                            cx.update_global::<BytesPerRow, _>(|bytes_per_row, _| {
                                bytes_per_row.0 = DEFAULT_BYTES_PER_ROW;
                            });
                            this.bytes_per_row_input.update(cx, |input, cx| {
                                input.set_value(DEFAULT_BYTES_PER_ROW.to_string(), window, cx);
                            });
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                editor_rows.push(render_setting_row(label, desc, control, self.bytes_per_row_error.as_deref(), reset, &theme));
            }
        }

        {
            let label = t!("settings.default_encoding.label").into_owned();
            let desc = t!("settings.default_encoding.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_editor, &label, &desc) {
                let default_encoding = *cx.global::<Encoding>();
                let is_modified = default_encoding != Encoding::default();
                let control = Button::new("default-encoding")
                    .w_full()
                    .label(default_encoding.label())
                    .outline()
                    .dropdown_caret(true)
                    .with_size(Size::Small)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, window, cx| {
                        let menu = Encoding::primary_encodings().iter().copied().fold(menu, |menu, encoding| {
                            menu.item(
                                PopupMenuItem::new(encoding.label())
                                    .checked(encoding == default_encoding)
                                    .on_click(move |_, _, cx| {
                                        cx.update_global::<Encoding, _>(|current, _| {
                                            *current = encoding;
                                        });
                                        crate::settings::save_current(cx);
                                    }),
                            )
                        });
                        let menu = menu.separator();
                        Encoding::secondary_categories().iter().fold(menu, |menu, (cat, encs)| {
                            menu.submenu(i18n::labels::encoding_category_label(*cat), window, cx, move |menu, _window, _cx| {
                                encs.iter().copied().fold(menu, |menu, encoding| {
                                    menu.item(
                                        PopupMenuItem::new(encoding.label())
                                            .checked(encoding == default_encoding)
                                            .on_click(move |_, _, cx| {
                                                cx.update_global::<Encoding, _>(|current, _| {
                                                    *current = encoding;
                                                });
                                                crate::settings::save_current(cx);
                                            }),
                                    )
                                })
                            })
                        })
                    })
                    .into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-encoding")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default").into_owned())
                        .on_click(cx.listener(move |_, _, window, cx| {
                            cx.update_global::<Encoding, _>(|current, _| {
                                *current = Encoding::default();
                            });
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                editor_rows.push(render_setting_row(label, desc, control, None, reset, &theme));
            }
        }

        {
            let label = t!("settings.default_radix.label").into_owned();
            let desc = t!("settings.default_radix.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_editor, &label, &desc) {
                let default_radix = *cx.global::<DisplayRadix>();
                let is_modified = default_radix != DisplayRadix::default();
                let control = Button::new("default-radix")
                    .w_full()
                    .label(i18n::labels::display_radix_label(default_radix))
                    .outline()
                    .dropdown_caret(true)
                    .with_size(Size::Small)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
                        DisplayRadix::ALL.iter().copied().fold(menu, |menu, radix| {
                            menu.item(
                                PopupMenuItem::new(i18n::labels::display_radix_label(radix))
                                    .checked(radix == default_radix)
                                    .on_click(move |_, _, cx| {
                                        cx.update_global::<DisplayRadix, _>(|current, _| {
                                            *current = radix;
                                        });
                                        crate::settings::save_current(cx);
                                    }),
                            )
                        })
                    })
                    .into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-radix")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default").into_owned())
                        .on_click(cx.listener(move |_, _, window, cx| {
                            cx.update_global::<DisplayRadix, _>(|current, _| {
                                *current = DisplayRadix::default();
                            });
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                editor_rows.push(render_setting_row(label, desc, control, None, reset, &theme));
            }
        }

        {
            let label = t!("settings.hex_case.label").into_owned();
            let desc = t!("settings.hex_case.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_editor, &label, &desc) {
                let hex_case = *cx.global::<HexCase>();
                let is_modified = hex_case != HexCase::default();
                let control = Button::new("hex-case")
                    .w_full()
                    .label(i18n::labels::hex_case_label(hex_case))
                    .outline()
                    .dropdown_caret(true)
                    .with_size(Size::Small)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
                        HexCase::ALL.iter().copied().fold(menu, |menu, case| {
                            menu.item(
                                PopupMenuItem::new(i18n::labels::hex_case_label(case))
                                    .checked(case == hex_case)
                                    .on_click(move |_, _, cx| {
                                        cx.update_global::<HexCase, _>(|current, _| {
                                            *current = case;
                                        });
                                        crate::settings::save_current(cx);
                                    }),
                            )
                        })
                    })
                    .into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-hex-case")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default").into_owned())
                        .on_click(cx.listener(move |_, _, window, cx| {
                            cx.update_global::<HexCase, _>(|current, _| {
                                *current = HexCase::default();
                            });
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                editor_rows.push(render_setting_row(label, desc, control, None, reset, &theme));
            }
        }

        {
            let label = t!("settings.default_grouping.label").into_owned();
            let desc = t!("settings.default_grouping.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_editor, &label, &desc) {
                let default_group_size = *cx.global::<ByteGroupSize>();
                let is_modified = default_group_size != ByteGroupSize::default();
                let control = Button::new("default-grouping")
                    .w_full()
                    .label(i18n::labels::byte_group_size_label(default_group_size))
                    .outline()
                    .dropdown_caret(true)
                    .with_size(Size::Small)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
                        ByteGroupSize::ALL.iter().copied().fold(menu, |menu, group_size| {
                            menu.item(
                                PopupMenuItem::new(i18n::labels::byte_group_size_label(group_size))
                                    .checked(group_size == default_group_size)
                                    .on_click(move |_, _, cx| {
                                        cx.update_global::<ByteGroupSize, _>(|current, _| {
                                            *current = group_size;
                                        });
                                        crate::settings::save_current(cx);
                                    }),
                            )
                        })
                    })
                    .into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-grouping")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default").into_owned())
                        .on_click(cx.listener(move |_, _, window, cx| {
                            cx.update_global::<ByteGroupSize, _>(|current, _| {
                                *current = ByteGroupSize::default();
                            });
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                editor_rows.push(render_setting_row(label, desc, control, None, reset, &theme));
            }
        }

        {
            let label = t!("settings.default_byte_order.label").into_owned();
            let desc = t!("settings.default_byte_order.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_editor, &label, &desc) {
                let default_byte_order = *cx.global::<ByteOrder>();
                let is_modified = default_byte_order != ByteOrder::default();
                let control = Button::new("default-byte-order")
                    .w_full()
                    .label(i18n::labels::byte_order_label(default_byte_order))
                    .outline()
                    .dropdown_caret(true)
                    .with_size(Size::Small)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
                        ByteOrder::ALL.iter().copied().fold(menu, |menu, byte_order| {
                            menu.item(
                                PopupMenuItem::new(i18n::labels::byte_order_label(byte_order))
                                    .checked(byte_order == default_byte_order)
                                    .on_click(move |_, _, cx| {
                                        cx.update_global::<ByteOrder, _>(|current, _| {
                                            *current = byte_order;
                                        });
                                        crate::settings::save_current(cx);
                                    }),
                            )
                        })
                    })
                    .into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-byte-order")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default").into_owned())
                        .on_click(cx.listener(move |_, _, window, cx| {
                            cx.update_global::<ByteOrder, _>(|current, _| {
                                *current = ByteOrder::default();
                            });
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                editor_rows.push(render_setting_row(label, desc, control, None, reset, &theme));
            }
        }

        {
            let label = t!("settings.overwrite_delete.label").into_owned();
            let desc = t!("settings.overwrite_delete.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_editor, &label, &desc) {
                let overwrite_delete = *cx.global::<OverwriteDeleteBehavior>();
                let is_modified = overwrite_delete != OverwriteDeleteBehavior::default();
                let control = Button::new("overwrite-delete-behavior")
                    .w_full()
                    .label(i18n::labels::overwrite_delete_behavior_label(overwrite_delete))
                    .outline()
                    .dropdown_caret(true)
                    .with_size(Size::Small)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
                        OverwriteDeleteBehavior::ALL.iter().copied().fold(menu, |menu, behavior| {
                            menu.item(
                                PopupMenuItem::new(i18n::labels::overwrite_delete_behavior_label(behavior))
                                    .checked(behavior == overwrite_delete)
                                    .on_click(move |_, _, cx| {
                                        cx.update_global::<OverwriteDeleteBehavior, _>(|current, _| {
                                            *current = behavior;
                                        });
                                        crate::settings::save_current(cx);
                                    }),
                            )
                        })
                    })
                    .into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-overwrite-delete")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default").into_owned())
                        .on_click(cx.listener(move |_, _, window, cx| {
                            cx.update_global::<OverwriteDeleteBehavior, _>(|current, _| {
                                *current = OverwriteDeleteBehavior::default();
                            });
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                editor_rows.push(render_setting_row(label, desc, control, None, reset, &theme));
            }
        }

        {
            let label = t!("settings.byte_coloring.label").into_owned();
            let desc = t!("settings.byte_coloring.description").into_owned();
            let cat_colors_title = t!("settings.byte_coloring.category_colors").into_owned();
            let filter_label = format!("{label} {cat_colors_title}");
            if matches_settings_filter(&filter_query, &sec_editor, &filter_label, &desc) {
                let byte_coloring = *cx.global::<ByteColoring>();
                let category_colors = *cx.global::<ByteCategoryColors>();
                let default_colors = ByteCategoryColors::default();
                let is_modified = byte_coloring != ByteColoring::default() || category_colors != default_colors;
                let is_custom = byte_coloring == ByteColoring::Custom;
                let status_text = if is_custom {
                    SharedString::from(t!("settings.byte_coloring.custom_overrides").into_owned())
                } else {
                    SharedString::from(t!("settings.byte_coloring.preset", name = i18n::labels::byte_coloring_label(byte_coloring)).into_owned())
                };
                let border_accent = if is_custom { theme.primary } else { theme.border };

                let control = Button::new("byte-coloring")
                    .w_full()
                    .label(i18n::labels::byte_coloring_label(byte_coloring))
                    .outline()
                    .dropdown_caret(true)
                    .with_size(Size::Small)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
                        let menu = ByteColoring::PRESETS.iter().copied().fold(menu, |menu, coloring| {
                            menu.item(
                                PopupMenuItem::new(i18n::labels::byte_coloring_label(coloring))
                                    .checked(coloring == byte_coloring)
                                    .on_click(move |_, _, cx| {
                                        cx.update_global::<ByteColoring, _>(|current, _| {
                                            *current = coloring;
                                        });
                                        if let Some(colors) = coloring.colors() {
                                            cx.update_global::<ByteCategoryColors, _>(|current, _| {
                                                *current = colors;
                                            });
                                        }
                                        crate::settings::save_current(cx);
                                    }),
                            )
                        });
                        if is_custom {
                            menu.separator()
                                .item(PopupMenuItem::new(i18n::labels::byte_coloring_label(ByteColoring::Custom)).checked(true))
                        } else {
                            menu
                        }
                    })
                    .into_any_element();

                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-byte-coloring")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_byte_coloring_tooltip").into_owned())
                        .on_click(cx.listener(move |_, _, window, cx| {
                            cx.update_global::<ByteColoring, _>(|current, _| {
                                *current = ByteColoring::default();
                            });
                            cx.update_global::<ByteCategoryColors, _>(|current, _| {
                                current.reset_all();
                            });
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });

                let category_panel = div()
                    .mx_4()
                    .mb_3()
                    .px_3()
                    .py_2p5()
                    .border_l_2()
                    .border_color(border_accent)
                    .bg(theme.secondary.opacity(0.45))
                    .rounded_md()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .pb_1()
                            .child(div().text_xs().font_semibold().text_color(theme.muted_foreground).child(cat_colors_title))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if is_custom { theme.primary } else { theme.muted_foreground })
                                    .child(status_text),
                            ),
                    )
                    .children(HexByteCategory::ALL.iter().copied().map(|cat| {
                        let color = category_colors.color_for(Some(cat));
                        let default_cat_color = default_colors.color_for(Some(cat));
                        let is_cat_modified = color != default_cat_color;
                        let swatch_color = resolve_category_color(color, &theme);
                        let cat_label = i18n::labels::hex_byte_category_label(cat);

                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_4()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .w(px(10.0))
                                            .h(px(10.0))
                                            .rounded_full()
                                            .flex_shrink_0()
                                            .bg(swatch_color)
                                            .border_1()
                                            .border_color(theme.border),
                                    )
                                    .child(div().text_xs().text_color(theme.foreground).child(cat_label.clone())),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        div().w(px(CONTROL_WIDTH)).child(
                                            Button::new(format!("cat-color-{}", cat.id()))
                                                .w_full()
                                                .label(i18n::labels::category_color_label(color))
                                                .outline()
                                                .dropdown_caret(true)
                                                .with_size(Size::Small)
                                                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
                                                    CategoryColor::ALL.iter().copied().fold(menu, |menu, choice| {
                                                        menu.item(
                                                            PopupMenuItem::new(i18n::labels::category_color_label(choice))
                                                                .checked(choice == color)
                                                                .on_click(move |_, _, cx| {
                                                                    let mut next_colors = *cx.global::<ByteCategoryColors>();
                                                                    next_colors.set(cat, choice);
                                                                    let next_coloring = ByteColoring::from_colors(next_colors);
                                                                    cx.update_global::<ByteCategoryColors, _>(|current, _| {
                                                                        *current = next_colors;
                                                                    });
                                                                    cx.update_global::<ByteColoring, _>(|current, _| {
                                                                        *current = next_coloring;
                                                                    });
                                                                    crate::settings::save_current(cx);
                                                                }),
                                                        )
                                                    })
                                                }),
                                        ),
                                    )
                                    .child(div().w(px(RESET_SLOT_WIDTH)).flex_shrink_0().flex().items_center().justify_center().when(
                                        is_cat_modified,
                                        |slot| {
                                            slot.child(
                                                Button::new(format!("reset-cat-color-{}", cat.id()))
                                                    .icon(IconName::Undo2)
                                                    .ghost()
                                                    .with_size(Size::Small)
                                                    .tooltip(t!("settings.reset_category_color").into_owned())
                                                    .on_click(cx.listener(move |_, _, window, cx| {
                                                        let mut next_colors = *cx.global::<ByteCategoryColors>();
                                                        next_colors.set(cat, default_cat_color);
                                                        let next_coloring = ByteColoring::from_colors(next_colors);
                                                        cx.update_global::<ByteCategoryColors, _>(|current, _| {
                                                            *current = next_colors;
                                                        });
                                                        cx.update_global::<ByteColoring, _>(|current, _| {
                                                            *current = next_coloring;
                                                        });
                                                        crate::settings::save_current(cx);
                                                        window.push_notification(
                                                            Notification::info(t!("settings.reset_category_color_done", category = cat_label).into_owned()),
                                                            cx,
                                                        );
                                                    })),
                                            )
                                        },
                                    )),
                            )
                    }));

                editor_rows.push(
                    div()
                        .flex()
                        .flex_col()
                        .child(render_setting_row(label, desc, control, None, reset, &theme))
                        .child(category_panel)
                        .into_any_element(),
                );
            }
        }

        {
            let label = t!("settings.unsaved_markers.label").into_owned();
            let desc = t!("settings.unsaved_markers.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_editor, &label, &desc) {
                let show_markers = cx.global::<ShowUnsavedChangeMarkers>().0;
                let is_modified = show_markers != DEFAULT_SHOW_UNSAVED_CHANGE_MARKERS;
                let enabled_opt = enabled_label.clone();
                let disabled_opt = disabled_label.clone();
                let control = Button::new("show-unsaved-change-markers")
                    .w_full()
                    .label(if show_markers { enabled_opt.clone() } else { disabled_opt.clone() })
                    .outline()
                    .dropdown_caret(true)
                    .with_size(Size::Small)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
                        menu.item(PopupMenuItem::new(enabled_opt.clone()).checked(show_markers).on_click(move |_, _, cx| {
                            cx.update_global::<ShowUnsavedChangeMarkers, _>(|current, _| {
                                current.0 = true;
                            });
                            crate::settings::save_current(cx);
                        }))
                        .item(PopupMenuItem::new(disabled_opt.clone()).checked(!show_markers).on_click(move |_, _, cx| {
                            cx.update_global::<ShowUnsavedChangeMarkers, _>(|current, _| {
                                current.0 = false;
                            });
                            crate::settings::save_current(cx);
                        }))
                    })
                    .into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-show-unsaved-change-markers")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default_value", value = &enabled_label).into_owned())
                        .on_click(cx.listener(move |_, _, window, cx| {
                            cx.update_global::<ShowUnsavedChangeMarkers, _>(|current, _| {
                                current.0 = DEFAULT_SHOW_UNSAVED_CHANGE_MARKERS;
                            });
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                editor_rows.push(render_setting_row(label, desc, control, None, reset, &theme));
            }
        }

        // --- Section 3: Search & Scan ---
        let mut search_scan_rows: Vec<(Option<SettingsTarget>, AnyElement)> = Vec::new();
        let scan_limits = *cx.global::<ScanLimitsSettings>();
        let scan_limits_defaults = ScanLimitsSettings::default();
        {
            let label = t!("settings.scan_limits.search_max_results.label").into_owned();
            let desc = t!("settings.scan_limits.search_max_results.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_search_scan, &label, &desc) {
                let is_modified = scan_limits.search_max_results != scan_limits_defaults.search_max_results;
                let control = NumberInput::new(&self.search_max_results_input).small().w_full().into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-search-max-results")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default_value", value = scan_limits_defaults.search_max_results).into_owned())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.update_global::<ScanLimitsSettings, _>(|s, _| {
                                s.search_max_results = DEFAULT_SEARCH_MAX_RESULTS;
                            });
                            this.search_max_results_input.update(cx, |input, cx| {
                                input.set_value(DEFAULT_SEARCH_MAX_RESULTS.to_string(), window, cx);
                            });
                            this.search_max_results_error = None;
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                search_scan_rows.push((
                    Some(SettingsTarget::SearchMaxResults),
                    render_setting_row(label, desc, control, self.search_max_results_error.as_deref(), reset, &theme),
                ));
            }
        }
        {
            let label = t!("settings.scan_limits.strings_max_results.label").into_owned();
            let desc = t!("settings.scan_limits.strings_max_results.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_search_scan, &label, &desc) {
                let is_modified = scan_limits.strings_max_results != scan_limits_defaults.strings_max_results;
                let control = NumberInput::new(&self.strings_max_results_input).small().w_full().into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-strings-max-results")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default_value", value = scan_limits_defaults.strings_max_results).into_owned())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.update_global::<ScanLimitsSettings, _>(|s, _| {
                                s.strings_max_results = DEFAULT_STRINGS_MAX_RESULTS;
                            });
                            this.strings_max_results_input.update(cx, |input, cx| {
                                input.set_value(DEFAULT_STRINGS_MAX_RESULTS.to_string(), window, cx);
                            });
                            this.strings_max_results_error = None;
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                search_scan_rows.push((
                    Some(SettingsTarget::StringsMaxResults),
                    render_setting_row(label, desc, control, self.strings_max_results_error.as_deref(), reset, &theme),
                ));
            }
        }
        {
            let label = t!("settings.scan_limits.compression_max_results.label").into_owned();
            let desc = t!("settings.scan_limits.compression_max_results.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_search_scan, &label, &desc) {
                let is_modified = scan_limits.compression_max_results != scan_limits_defaults.compression_max_results;
                let control = NumberInput::new(&self.compression_max_results_input).small().w_full().into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-compression-max-results")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default_value", value = scan_limits_defaults.compression_max_results).into_owned())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.update_global::<ScanLimitsSettings, _>(|s, _| {
                                s.compression_max_results = DEFAULT_COMPRESSION_MAX_RESULTS;
                            });
                            this.compression_max_results_input.update(cx, |input, cx| {
                                input.set_value(DEFAULT_COMPRESSION_MAX_RESULTS.to_string(), window, cx);
                            });
                            this.compression_max_results_error = None;
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                search_scan_rows.push((
                    Some(SettingsTarget::CompressionMaxResults),
                    render_setting_row(label, desc, control, self.compression_max_results_error.as_deref(), reset, &theme),
                ));
            }
        }

        // --- Section 4: Structure Analysis ---
        let mut structure_rows: Vec<AnyElement> = Vec::new();

        {
            let label = t!("settings.yaml_sha_threshold.label").into_owned();
            let desc = t!("settings.yaml_sha_threshold.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_structure, &label, &desc) {
                let default_threshold = crate::settings::DEFAULT_STRUCTURE_YAML_SHA_THRESHOLD;
                let is_modified = cx.global::<StructureYamlShaThreshold>().0 != default_threshold;
                let control = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(NumberInput::new(&self.structure_yaml_sha_threshold_input).small()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(t!("settings.unit_bytes").into_owned()),
                    )
                    .into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    let default_hint = t!("settings.yaml_sha_threshold.default_hint").into_owned();
                    Button::new("reset-yaml-sha-threshold")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default_value", value = default_hint).into_owned())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.yaml_sha_threshold_error = None;
                            cx.update_global::<StructureYamlShaThreshold, _>(|current, _| {
                                current.0 = crate::settings::DEFAULT_STRUCTURE_YAML_SHA_THRESHOLD;
                            });
                            this.structure_yaml_sha_threshold_input.update(cx, |input, cx| {
                                input.set_value(crate::settings::DEFAULT_STRUCTURE_YAML_SHA_THRESHOLD.to_string(), window, cx);
                            });
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                structure_rows.push(render_setting_row(
                    label,
                    desc,
                    control,
                    self.yaml_sha_threshold_error.as_deref(),
                    reset,
                    &theme,
                ));
            }
        }

        {
            let label = t!("settings.yaml_include_offsets.label").into_owned();
            let desc = t!("settings.yaml_include_offsets.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_structure, &label, &desc) {
                let include_offsets = cx.global::<StructureYamlIncludeOffsets>().0;
                let default_include_offsets = crate::settings::DEFAULT_STRUCTURE_YAML_INCLUDE_OFFSETS;
                let is_modified = include_offsets != default_include_offsets;
                let enabled_opt = enabled_label.clone();
                let disabled_opt = disabled_label.clone();
                let control = Button::new("yaml-include-offsets")
                    .w_full()
                    .label(if include_offsets { enabled_opt.clone() } else { disabled_opt.clone() })
                    .outline()
                    .dropdown_caret(true)
                    .with_size(Size::Small)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
                        menu.item(PopupMenuItem::new(enabled_opt.clone()).checked(include_offsets).on_click(move |_, _, cx| {
                            cx.update_global::<StructureYamlIncludeOffsets, _>(|current, _| {
                                current.0 = true;
                            });
                            crate::settings::save_current(cx);
                        }))
                        .item(PopupMenuItem::new(disabled_opt.clone()).checked(!include_offsets).on_click(move |_, _, cx| {
                            cx.update_global::<StructureYamlIncludeOffsets, _>(|current, _| {
                                current.0 = false;
                            });
                            crate::settings::save_current(cx);
                        }))
                    })
                    .into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-yaml-include-offsets")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default_value", value = &enabled_label).into_owned())
                        .on_click(cx.listener(move |_, _, window, cx| {
                            cx.update_global::<StructureYamlIncludeOffsets, _>(|current, _| {
                                current.0 = crate::settings::DEFAULT_STRUCTURE_YAML_INCLUDE_OFFSETS;
                            });
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                structure_rows.push(render_setting_row(label, desc, control, None, reset, &theme));
            }
        }

        // --- Section 4: Diff HTML Export ---
        let mut diff_html_rows: Vec<AnyElement> = Vec::new();
        let diff_export = cx.global::<DiffHtmlExportSettings>().clone();
        let diff_defaults = DiffHtmlExportSettings::default();

        {
            let label = t!("settings.diff_html.scope.label").into_owned();
            let desc = t!("settings.diff_html.scope.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_diff_html, &label, &desc) {
                let current = diff_export.scope;
                let is_modified = current != diff_defaults.scope;
                let control = Button::new("diff-html-scope")
                    .w_full()
                    .label(i18n::labels::diff_html_scope_label(current))
                    .outline()
                    .dropdown_caret(true)
                    .with_size(Size::Small)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
                        DiffHtmlScope::ALL.into_iter().fold(menu, |menu, choice| {
                            menu.item(
                                PopupMenuItem::new(i18n::labels::diff_html_scope_label(choice))
                                    .checked(choice == current)
                                    .on_click(move |_, _, cx| {
                                        cx.update_global::<DiffHtmlExportSettings, _>(|s, _| s.scope = choice);
                                        crate::settings::save_current(cx);
                                    }),
                            )
                        })
                    })
                    .into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    let default_val = i18n::labels::diff_html_scope_label(DiffHtmlScope::default());
                    Button::new("reset-diff-html-scope")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default_value", value = default_val).into_owned())
                        .on_click(cx.listener(move |_, _, window, cx| {
                            cx.update_global::<DiffHtmlExportSettings, _>(|s, _| s.scope = DiffHtmlScope::default());
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                diff_html_rows.push(render_setting_row(label, desc, control, None, reset, &theme));
            }
        }

        {
            let label = t!("settings.diff_html.context_rows.label").into_owned();
            let desc = t!("settings.diff_html.context_rows.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_diff_html, &label, &desc) {
                let is_modified = diff_export.context_rows != DEFAULT_DIFF_HTML_CONTEXT_ROWS;
                let control = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .child(div().flex_1().min_w_0().child(NumberInput::new(&self.diff_html_context_rows_input).small()))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(t!("settings.unit_rows").into_owned()),
                    )
                    .into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    let default_hint = t!("settings.diff_html.context_rows.default_hint").into_owned();
                    Button::new("reset-diff-html-context-rows")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default_value", value = default_hint).into_owned())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.diff_html_context_rows_error = None;
                            cx.update_global::<DiffHtmlExportSettings, _>(|s, _| s.context_rows = DEFAULT_DIFF_HTML_CONTEXT_ROWS);
                            this.diff_html_context_rows_input.update(cx, |input, cx| {
                                input.set_value(DEFAULT_DIFF_HTML_CONTEXT_ROWS.to_string(), window, cx);
                            });
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                diff_html_rows.push(render_setting_row(
                    label,
                    desc,
                    control,
                    self.diff_html_context_rows_error.as_deref(),
                    reset,
                    &theme,
                ));
            }
        }

        {
            let label = t!("settings.diff_html.max_rows.label").into_owned();
            let desc = t!("settings.diff_html.max_rows.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_diff_html, &label, &desc) {
                let is_modified = diff_export.max_rows != DEFAULT_DIFF_HTML_MAX_ROWS;
                let control = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .child(div().flex_1().min_w_0().child(NumberInput::new(&self.diff_html_max_rows_input).small()))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(t!("settings.unit_rows").into_owned()),
                    )
                    .into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    let default_hint = t!("settings.diff_html.max_rows.default_hint").into_owned();
                    Button::new("reset-diff-html-max-rows")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default_value", value = default_hint).into_owned())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.diff_html_max_rows_error = None;
                            cx.update_global::<DiffHtmlExportSettings, _>(|s, _| s.max_rows = DEFAULT_DIFF_HTML_MAX_ROWS);
                            this.diff_html_max_rows_input.update(cx, |input, cx| {
                                input.set_value(DEFAULT_DIFF_HTML_MAX_ROWS.to_string(), window, cx);
                            });
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                diff_html_rows.push(render_setting_row(
                    label,
                    desc,
                    control,
                    self.diff_html_max_rows_error.as_deref(),
                    reset,
                    &theme,
                ));
            }
        }

        {
            let label = t!("settings.diff_html.layout.label").into_owned();
            let desc = t!("settings.diff_html.layout.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_diff_html, &label, &desc) {
                let current = diff_export.layout;
                let is_modified = current != diff_defaults.layout;
                let control = Button::new("diff-html-layout")
                    .w_full()
                    .label(i18n::labels::diff_html_layout_label(current))
                    .outline()
                    .dropdown_caret(true)
                    .with_size(Size::Small)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
                        DiffHtmlLayout::ALL.into_iter().fold(menu, |menu, choice| {
                            menu.item(
                                PopupMenuItem::new(i18n::labels::diff_html_layout_label(choice))
                                    .checked(choice == current)
                                    .on_click(move |_, _, cx| {
                                        cx.update_global::<DiffHtmlExportSettings, _>(|s, _| s.layout = choice);
                                        crate::settings::save_current(cx);
                                    }),
                            )
                        })
                    })
                    .into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    let default_val = i18n::labels::diff_html_layout_label(DiffHtmlLayout::default());
                    Button::new("reset-diff-html-layout")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default_value", value = default_val).into_owned())
                        .on_click(cx.listener(move |_, _, window, cx| {
                            cx.update_global::<DiffHtmlExportSettings, _>(|s, _| s.layout = DiffHtmlLayout::default());
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                diff_html_rows.push(render_setting_row(label, desc, control, None, reset, &theme));
            }
        }

        {
            let label = t!("settings.diff_html.theme.label").into_owned();
            let desc = t!("settings.diff_html.theme.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_diff_html, &label, &desc) {
                let is_modified = diff_export.theme != diff_defaults.theme;
                let control = Select::new(&self.diff_html_theme_select).w_full().with_size(Size::Small).into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    let follow_label = t!("common.follow_app_theme").into_owned();
                    Button::new("reset-diff-html-theme")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default_value", value = follow_label).into_owned())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.update_global::<DiffHtmlExportSettings, _>(|s, _| s.theme = DiffHtmlTheme::default());
                            this.diff_html_theme_select.update(cx, |select, cx| {
                                select.set_selected_index(Some(IndexPath::new(0)), window, cx);
                            });
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                diff_html_rows.push(render_setting_row(label, desc, control, None, reset, &theme));
            }
        }

        #[allow(clippy::too_many_arguments)]
        let mut push_diff_bool_row = |id: &'static str,
                                      label: String,
                                      description: String,
                                      true_label: String,
                                      false_label: String,
                                      current_val: bool,
                                      default_val: bool,
                                      setter: fn(&mut DiffHtmlExportSettings, bool)| {
            if !matches_settings_filter(&filter_query, &sec_diff_html, &label, &description) {
                return;
            }
            let is_modified = current_val != default_val;
            let true_opt = true_label.clone();
            let false_opt = false_label.clone();
            let control = Button::new(id)
                .w_full()
                .label(if current_val { true_label.clone() } else { false_label.clone() })
                .outline()
                .dropdown_caret(true)
                .with_size(Size::Small)
                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
                    menu.item(PopupMenuItem::new(true_opt.clone()).checked(current_val).on_click(move |_, _, cx| {
                        cx.update_global::<DiffHtmlExportSettings, _>(|s, _| setter(s, true));
                        crate::settings::save_current(cx);
                    }))
                    .item(PopupMenuItem::new(false_opt.clone()).checked(!current_val).on_click(move |_, _, cx| {
                        cx.update_global::<DiffHtmlExportSettings, _>(|s, _| setter(s, false));
                        crate::settings::save_current(cx);
                    }))
                })
                .into_any_element();
            let default_hint = if default_val { true_label } else { false_label };
            let reset = is_modified.then(|| {
                let reset_name = label.clone();
                Button::new(format!("reset-{id}"))
                    .icon(IconName::Undo2)
                    .ghost()
                    .with_size(Size::Small)
                    .tooltip(t!("settings.reset_to_default_value", value = default_hint).into_owned())
                    .on_click(cx.listener(move |_, _, window, cx| {
                        cx.update_global::<DiffHtmlExportSettings, _>(|s, _| setter(s, default_val));
                        crate::settings::save_current(cx);
                        window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                    }))
                    .into_any_element()
            });
            diff_html_rows.push(render_setting_row(label, description, control, None, reset, &theme));
        };

        push_diff_bool_row(
            "diff-html-inherit-display",
            t!("settings.diff_html.inherit_display.label").into_owned(),
            t!("settings.diff_html.inherit_display.description").into_owned(),
            enabled_label.clone(),
            disabled_label.clone(),
            diff_export.inherit_view_display,
            diff_defaults.inherit_view_display,
            |s, v| s.inherit_view_display = v,
        );
        push_diff_bool_row(
            "diff-html-include-text",
            t!("settings.diff_html.include_text.label").into_owned(),
            t!("settings.diff_html.include_text.description").into_owned(),
            enabled_label.clone(),
            disabled_label.clone(),
            diff_export.include_text_column,
            diff_defaults.include_text_column,
            |s, v| s.include_text_column = v,
        );
        push_diff_bool_row(
            "diff-html-include-checksums",
            t!("settings.diff_html.include_checksums.label").into_owned(),
            t!("settings.diff_html.include_checksums.description").into_owned(),
            enabled_label.clone(),
            disabled_label.clone(),
            diff_export.include_checksums,
            diff_defaults.include_checksums,
            |s, v| s.include_checksums = v,
        );
        push_diff_bool_row(
            "diff-html-include-full-paths",
            t!("settings.diff_html.include_full_paths.label").into_owned(),
            t!("settings.diff_html.include_full_paths.description").into_owned(),
            enabled_label.clone(),
            disabled_label.clone(),
            diff_export.include_full_paths,
            diff_defaults.include_full_paths,
            |s, v| s.include_full_paths = v,
        );
        push_diff_bool_row(
            "diff-html-open-after-export",
            t!("settings.diff_html.open_after_export.label").into_owned(),
            t!("settings.diff_html.open_after_export.description").into_owned(),
            enabled_label.clone(),
            disabled_label.clone(),
            diff_export.open_after_export,
            diff_defaults.open_after_export,
            |s, v| s.open_after_export = v,
        );
        push_diff_bool_row(
            "diff-html-interactive",
            t!("settings.diff_html.interactive.label").into_owned(),
            t!("settings.diff_html.interactive.description").into_owned(),
            enabled_label.clone(),
            t!("settings.disabled_static_html").into_owned(),
            diff_export.interactive,
            diff_defaults.interactive,
            |s, v| s.interactive = v,
        );
        push_diff_bool_row(
            "diff-html-interactive-nav",
            t!("settings.diff_html.interactive_nav.label").into_owned(),
            t!("settings.diff_html.interactive_nav.description").into_owned(),
            enabled_label.clone(),
            disabled_label.clone(),
            diff_export.interactive_navigation,
            diff_defaults.interactive_navigation,
            |s, v| s.interactive_navigation = v,
        );
        push_diff_bool_row(
            "diff-html-interactive-toggles",
            t!("settings.diff_html.interactive_toggles.label").into_owned(),
            t!("settings.diff_html.interactive_toggles.description").into_owned(),
            enabled_label.clone(),
            disabled_label.clone(),
            diff_export.interactive_view_toggles,
            diff_defaults.interactive_view_toggles,
            |s, v| s.interactive_view_toggles = v,
        );
        push_diff_bool_row(
            "diff-html-interactive-inspector",
            t!("settings.diff_html.interactive_inspector.label").into_owned(),
            t!("settings.diff_html.interactive_inspector.description").into_owned(),
            enabled_label.clone(),
            disabled_label.clone(),
            diff_export.interactive_inspector,
            diff_defaults.interactive_inspector,
            |s, v| s.interactive_inspector = v,
        );

        // --- Section 6: YARA ---
        let mut yara_rows: Vec<(Option<SettingsTarget>, AnyElement)> = Vec::new();
        let yara = cx.global::<YaraSettings>().clone();
        let yara_defaults = YaraSettings::default();
        {
            let label = t!("settings.yara.rule_sources.label").into_owned();
            let desc = t!("settings.yara.rule_sources.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_yara, &label, &desc) {
                let is_modified = !yara.rule_sources.is_empty();
                let add_buttons = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("yara-add-folder")
                            .label(t!("settings.yara.rule_sources.add_folder").into_owned())
                            .icon(IconName::FolderOpen)
                            .outline()
                            .with_size(Size::Small)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.prompt_add_yara_source(true, window, cx);
                            })),
                    )
                    .child(
                        Button::new("yara-add-file")
                            .label(t!("settings.yara.rule_sources.add_file").into_owned())
                            .icon(IconName::FileCode)
                            .outline()
                            .with_size(Size::Small)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.prompt_add_yara_source(false, window, cx);
                            })),
                    );
                let control = add_buttons.into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-yara-rule-sources")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default").into_owned())
                        .on_click(cx.listener(move |_, _, window, cx| {
                            cx.update_global::<YaraSettings, _>(|s, _| {
                                s.rule_sources.clear();
                            });
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                yara_rows.push((
                    Some(SettingsTarget::YaraRuleSources),
                    render_setting_row(label, desc, control, None, reset, &theme),
                ));

                let sources_list = if yara.rule_sources.is_empty() {
                    div()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .border_1()
                        .border_color(theme.border)
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(t!("settings.yara.rule_sources.empty").into_owned())
                        .into_any_element()
                } else {
                    let mut list_el = div().flex().flex_col().gap_1();
                    for (idx, path) in yara.rule_sources.iter().enumerate() {
                        let (exists, is_dir) = self.yara_source_states.get(path).copied().unwrap_or((true, false));
                        let path_text = path.to_string_lossy().into_owned();
                        let path_for_remove = path.clone();
                        let icon = if !exists {
                            IconName::TriangleAlert
                        } else if is_dir {
                            IconName::Folder
                        } else {
                            IconName::FileCode
                        };
                        let icon_color = if !exists { theme.warning } else { theme.muted_foreground };
                        list_el = list_el.child(
                            div()
                                .id(SharedString::from(format!("yara-source-row-{idx}")))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .px_2()
                                .py_1()
                                .rounded_sm()
                                .border_1()
                                .border_color(theme.border)
                                .bg(theme.background)
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .min_w_0()
                                        .flex_1()
                                        .child(Icon::new(icon).size_3p5().flex_shrink_0().text_color(icon_color))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(if exists { theme.foreground } else { theme.warning })
                                                .truncate()
                                                .child(path_text),
                                        )
                                        .when(!exists, |el| {
                                            el.child(
                                                div()
                                                    .text_xs()
                                                    .flex_shrink_0()
                                                    .text_color(theme.warning)
                                                    .child(t!("settings.yara.rule_sources.missing").into_owned()),
                                            )
                                        }),
                                )
                                .child(
                                    Button::new(SharedString::from(format!("yara-remove-source-{idx}")))
                                        .icon(IconName::Delete)
                                        .ghost()
                                        .with_size(Size::XSmall)
                                        .tooltip(t!("settings.yara.rule_sources.remove").into_owned())
                                        .on_click(cx.listener(move |_, _, _, cx| {
                                            let target = path_for_remove.clone();
                                            cx.update_global::<YaraSettings, _>(|s, _| {
                                                s.remove_rule_source(&target);
                                            });
                                            crate::settings::save_current(cx);
                                        })),
                                ),
                        );
                    }
                    list_el.into_any_element()
                };
                yara_rows.push((None, div().px_1().pb_1().child(sources_list).into_any_element()));
            }
        }
        {
            let label = t!("settings.yara.scan_timeout.label").into_owned();
            let desc = t!("settings.yara.scan_timeout.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_yara, &label, &desc) {
                let is_modified = yara.scan_timeout_secs != yara_defaults.scan_timeout_secs;
                let control = NumberInput::new(&self.yara_timeout_input).small().w_full().into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-yara-timeout")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default_value", value = yara_defaults.scan_timeout_secs).into_owned())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.update_global::<YaraSettings, _>(|s, _| {
                                s.scan_timeout_secs = DEFAULT_YARA_SCAN_TIMEOUT_SECS;
                            });
                            this.yara_timeout_input.update(cx, |input, cx| {
                                input.set_value(DEFAULT_YARA_SCAN_TIMEOUT_SECS.to_string(), window, cx);
                            });
                            this.yara_timeout_error = None;
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                yara_rows.push((
                    Some(SettingsTarget::YaraScanTimeout),
                    render_setting_row(label, desc, control, self.yara_timeout_error.as_deref(), reset, &theme),
                ));
            }
        }
        {
            let label = t!("settings.yara.max_matches.label").into_owned();
            let desc = t!("settings.yara.max_matches.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_yara, &label, &desc) {
                let is_modified = yara.max_matches_per_pattern != yara_defaults.max_matches_per_pattern;
                let control = NumberInput::new(&self.yara_max_matches_input).small().w_full().into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-yara-max-matches")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default_value", value = yara_defaults.max_matches_per_pattern).into_owned())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.update_global::<YaraSettings, _>(|s, _| {
                                s.max_matches_per_pattern = DEFAULT_YARA_MAX_MATCHES_PER_PATTERN;
                            });
                            this.yara_max_matches_input.update(cx, |input, cx| {
                                input.set_value(DEFAULT_YARA_MAX_MATCHES_PER_PATTERN.to_string(), window, cx);
                            });
                            this.yara_max_matches_error = None;
                            crate::settings::save_current(cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                yara_rows.push((
                    Some(SettingsTarget::YaraMaxMatches),
                    render_setting_row(label, desc, control, self.yara_max_matches_error.as_deref(), reset, &theme),
                ));
            }
        }
        #[allow(clippy::too_many_arguments)]
        let mut push_yara_bool_row = |id: &'static str,
                                      label: String,
                                      description: String,
                                      true_label: String,
                                      false_label: String,
                                      current_val: bool,
                                      default_val: bool,
                                      setter: fn(&mut YaraSettings, bool)| {
            if !matches_settings_filter(&filter_query, &sec_yara, &label, &description) {
                return;
            }
            let is_modified = current_val != default_val;
            let true_opt = true_label.clone();
            let false_opt = false_label.clone();
            let control = Button::new(id)
                .w_full()
                .label(if current_val { true_label.clone() } else { false_label.clone() })
                .outline()
                .dropdown_caret(true)
                .with_size(Size::Small)
                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
                    menu.item(PopupMenuItem::new(true_opt.clone()).checked(current_val).on_click(move |_, _, cx| {
                        cx.update_global::<YaraSettings, _>(|s, _| setter(s, true));
                        crate::settings::save_current(cx);
                    }))
                    .item(PopupMenuItem::new(false_opt.clone()).checked(!current_val).on_click(move |_, _, cx| {
                        cx.update_global::<YaraSettings, _>(|s, _| setter(s, false));
                        crate::settings::save_current(cx);
                    }))
                })
                .into_any_element();
            let default_hint = if default_val { true_label } else { false_label };
            let reset = is_modified.then(|| {
                let reset_name = label.clone();
                Button::new(format!("reset-{id}"))
                    .icon(IconName::Undo2)
                    .ghost()
                    .with_size(Size::Small)
                    .tooltip(t!("settings.reset_to_default_value", value = default_hint).into_owned())
                    .on_click(cx.listener(move |_, _, window, cx| {
                        cx.update_global::<YaraSettings, _>(|s, _| setter(s, default_val));
                        crate::settings::save_current(cx);
                        window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                    }))
                    .into_any_element()
            });
            yara_rows.push((None, render_setting_row(label, description, control, None, reset, &theme)));
        };
        push_yara_bool_row(
            "yara-relaxed-re-syntax",
            t!("settings.yara.relaxed_re_syntax.label").into_owned(),
            t!("settings.yara.relaxed_re_syntax.description").into_owned(),
            enabled_label.clone(),
            disabled_label.clone(),
            yara.relaxed_re_syntax,
            yara_defaults.relaxed_re_syntax,
            |s, v| s.relaxed_re_syntax = v,
        );
        push_yara_bool_row(
            "yara-inject-file-ext-vars",
            t!("settings.yara.inject_file_ext_vars.label").into_owned(),
            t!("settings.yara.inject_file_ext_vars.description").into_owned(),
            enabled_label,
            disabled_label,
            yara.inject_file_ext_vars,
            yara_defaults.inject_file_ext_vars,
            |s, v| s.inject_file_ext_vars = v,
        );
        {
            let label = t!("settings.yara.cache_max_size.label").into_owned();
            let desc = t!("settings.yara.cache_max_size.description").into_owned();
            if matches_settings_filter(&filter_query, &sec_yara, &label, &desc) {
                let is_modified = yara.disk_cache_max_mb != yara_defaults.disk_cache_max_mb;
                let control = NumberInput::new(&self.yara_cache_max_mb_input).small().w_full().into_any_element();
                let reset = is_modified.then(|| {
                    let reset_name = label.clone();
                    Button::new("reset-yara-cache-max-mb")
                        .icon(IconName::Undo2)
                        .ghost()
                        .with_size(Size::Small)
                        .tooltip(t!("settings.reset_to_default_value", value = yara_defaults.disk_cache_max_mb).into_owned())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.update_global::<YaraSettings, _>(|s, _| {
                                s.disk_cache_max_mb = DEFAULT_YARA_DISK_CACHE_MAX_MB;
                            });
                            this.yara_cache_max_mb_input.update(cx, |input, cx| {
                                input.set_value(DEFAULT_YARA_DISK_CACHE_MAX_MB.to_string(), window, cx);
                            });
                            this.yara_cache_max_mb_error = None;
                            crate::settings::save_current(cx);
                            this.schedule_yara_cache_prune(DEFAULT_YARA_DISK_CACHE_MAX_MB, 0, cx);
                            window.push_notification(Notification::info(t!("settings.reset_setting_done", name = reset_name).into_owned()), cx);
                        }))
                        .into_any_element()
                });
                yara_rows.push((
                    None,
                    render_setting_row(label, desc, control, self.yara_cache_max_mb_error.as_deref(), reset, &theme),
                ));
            }
        }
        {
            let label = t!("settings.yara.cache_usage.label").into_owned();
            let cache_stats = cx.try_global::<YaraRegistry>().and_then(|reg| reg.cache_stats);
            let desc = match cache_stats {
                Some(stats) => t!(
                    "settings.yara.cache_usage.summary",
                    size = format_yara_cache_size(stats.disk_bytes),
                    count = stats.disk_files
                )
                .into_owned(),
                None => t!("settings.yara.cache_usage.calculating").into_owned(),
            };
            if matches_settings_filter(&filter_query, &sec_yara, &label, &desc) {
                let is_empty = cache_stats.is_some_and(|s| s.disk_bytes == 0 && s.disk_files == 0 && !s.has_memory_cache);
                let control = Button::new("yara-clear-cache-settings")
                    .w_full()
                    .label(t!("settings.yara.cache_usage.clear").into_owned())
                    .icon(IconName::Eraser)
                    .outline()
                    .with_size(Size::Small)
                    .disabled(self.is_clearing_yara_cache || is_empty)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.clear_yara_cache(window, cx);
                    }))
                    .into_any_element();
                yara_rows.push((None, render_setting_row(label, desc, control, None, None, &theme)));
            }
        }

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .pb_2()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(
                        div()
                            .text_xl()
                            .font_bold()
                            .text_color(theme.foreground)
                            .child(t!("settings.title").into_owned()),
                    )
                    .child(div().text_xs().text_color(theme.muted_foreground).child(t!("settings.subtitle").into_owned())),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div().w(px(220.0)).child(
                            Input::new(&self.filter_input)
                                .small()
                                .prefix(Icon::new(IconName::Search).size_3p5().text_color(theme.muted_foreground))
                                .cleanable(true),
                        ),
                    )
                    .child(
                        Button::new("reset-all-settings")
                            .label(t!("settings.reset_all").into_owned())
                            .icon(IconName::Undo2)
                            .ghost()
                            .with_size(Size::Small)
                            .disabled(!any_modified)
                            .tooltip(t!("settings.reset_all_tooltip").into_owned())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_reset_all_confirmation(window, cx);
                            })),
                    ),
            );

        let mut scroll_items: Vec<AnyElement> = Vec::new();
        scroll_items.push(
            div()
                .w_full()
                .flex_shrink_0()
                .max_w(px(780.0))
                .mx_auto()
                .px_6()
                .pt_5()
                .pb_5()
                .child(header)
                .into_any_element(),
        );

        let mut scroll_to_index: Option<usize> = None;
        let mut has_prev_section = false;
        let pending_scroll_target = self.pending_scroll_target;
        let highlighted_target = self.highlighted_target;

        push_settings_section(
            &mut scroll_items,
            sec_appearance,
            appearance_rows.into_iter().map(|el| (None, el)),
            pending_scroll_target,
            highlighted_target,
            &mut scroll_to_index,
            &mut has_prev_section,
            &theme,
        );
        push_settings_section(
            &mut scroll_items,
            sec_editor,
            editor_rows.into_iter().map(|el| (None, el)),
            pending_scroll_target,
            highlighted_target,
            &mut scroll_to_index,
            &mut has_prev_section,
            &theme,
        );
        push_settings_section(
            &mut scroll_items,
            sec_search_scan,
            search_scan_rows,
            pending_scroll_target,
            highlighted_target,
            &mut scroll_to_index,
            &mut has_prev_section,
            &theme,
        );
        push_settings_section(
            &mut scroll_items,
            sec_structure,
            structure_rows.into_iter().map(|el| (None, el)),
            pending_scroll_target,
            highlighted_target,
            &mut scroll_to_index,
            &mut has_prev_section,
            &theme,
        );
        push_settings_section(
            &mut scroll_items,
            sec_diff_html,
            diff_html_rows.into_iter().map(|el| (None, el)),
            pending_scroll_target,
            highlighted_target,
            &mut scroll_to_index,
            &mut has_prev_section,
            &theme,
        );
        push_settings_section(
            &mut scroll_items,
            sec_yara,
            yara_rows,
            pending_scroll_target,
            highlighted_target,
            &mut scroll_to_index,
            &mut has_prev_section,
            &theme,
        );

        if !has_prev_section {
            scroll_items.push(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .max_w(px(780.0))
                    .mx_auto()
                    .px_6()
                    .child(
                        div()
                            .py_12()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_2()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(Icon::new(IconName::Search).size(px(24.0)).text_color(theme.muted_foreground))
                            .child(t!("settings.no_matching", query = filter_query.trim()).into_owned()),
                    )
                    .into_any_element(),
            );
        }

        scroll_items.push(div().h_5().flex_shrink_0().into_any_element());

        if let Some(item_ix) = scroll_to_index {
            self.pending_scroll_target = None;
            self.scroll_handle.scroll_to_item(item_ix);
        }

        div()
            .id("settings-view-scroll")
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll_handle)
            .bg(theme.background)
            .track_focus(&self.focus_handle)
            .children(scroll_items)
    }
}

impl EventEmitter<PanelEvent> for SettingsView {}
impl Focusable for SettingsView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
impl Panel for SettingsView {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        t!("settings.title").into_owned()
    }
    fn tab_name(&self, _: &App) -> Option<SharedString> {
        Some(t!("settings.title").into_owned().into())
    }
    fn zoom_control(&self, _: &App) -> Option<gpui_kit::component::dock::PanelControl> {
        None
    }
}

impl gpui_kit::base::dock::Panel for SettingsView {
    fn panel_name(&self) -> &'static str {
        "SettingsView"
    }
    fn closable(&self, _: &App) -> bool {
        true
    }
    fn zoomable(&self, _: &App) -> bool {
        false
    }
    fn visible(&self, _: &App) -> bool {
        true
    }
    fn set_active(&mut self, active: bool, window: &mut Window, cx: &mut Context<Self>) {
        if active {
            self.focus_handle.focus(window, cx);
        }
    }
    fn set_zoomed(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) {}
}

impl crate::ui::pane::WorkspaceTab for Entity<SettingsView> {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn title(&self, _cx: &App) -> String {
        t!("settings.title").into_owned()
    }

    fn icon(&self, _cx: &App) -> crate::ui::icon::IconName {
        crate::ui::icon::IconName::Settings
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.read(cx).focus_handle(cx)
    }

    fn render(&self) -> AnyElement {
        self.clone().into_any_element()
    }

    fn create_split(&self, window: &mut Window, cx: &mut App) -> Option<crate::ui::pane::TabContent> {
        let new_settings = cx.new(|cx| SettingsView::new(window, cx));
        Some(crate::ui::pane::TabContent::new(new_settings))
    }
}
