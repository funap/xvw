mod model;

#[cfg(test)]
mod tests;

use crate::core::checksum::{ChecksumAlgorithm, ChecksumCategory, ChecksumCompareStatus, ChecksumResults};
use crate::core::editor::Editor;
use crate::core::format::HexCase;
use crate::settings::appearance::Appearance;
use crate::settings::language::Language;
use crate::ui::i18n::labels::checksum_category_label;
use crate::ui::icon::IconName;
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::input::{self, Input, InputState};
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, button::Button, button::ButtonVariants, h_flex, v_flex};
use gpui_kit::component::{Disableable, Icon, Selectable, Sizable, Size, StyledExt as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub use model::ChecksumPanelEvent;
use model::{
    AUTO_CALC_MAX_BYTES, CachedChecksumState, CalculationRange, CalculationSignature, ChecksumStateCache, MAX_CACHED_CHECKSUM_STATES, SYNC_CALC_MAX_BYTES,
    format_byte_size, resolve_target_range, selected_range_for_checksum, should_auto_start_calculation, split_hex_chunks, step_algorithm_selection,
    truncate_menu_preview,
};

impl EventEmitter<ChecksumPanelEvent> for ChecksumPanel {}

const CONTEXT: &str = "ChecksumPanel";

actions!(checksum_panel, [Dismiss, FocusPanel, CopySelected, SelectPrevRow, SelectNextRow, ClearResults]);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", Dismiss, Some("ChecksumPanel && !Input")),
        KeyBinding::new("escape", FocusPanel, Some("ChecksumPanel && Input")),
        KeyBinding::new("up", SelectPrevRow, Some("ChecksumPanel && !Input")),
        KeyBinding::new("down", SelectNextRow, Some("ChecksumPanel && !Input")),
        KeyBinding::new("enter", CopySelected, Some("ChecksumPanel && !Input")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-c", CopySelected, Some("ChecksumPanel && !Input")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-c", CopySelected, Some("ChecksumPanel && !Input")),
    ]);
}

#[derive(Clone, PartialEq, Action)]
#[action(namespace = checksum_panel, no_json)]
struct CopyValue {
    algo: ChecksumAlgorithm,
    value: String,
}

#[derive(Clone, PartialEq, Action)]
#[action(namespace = checksum_panel, no_json)]
struct CopyRawHex {
    algo: ChecksumAlgorithm,
    value: String,
}

#[derive(Clone, PartialEq, Action)]
#[action(namespace = checksum_panel, no_json)]
struct CopyRow {
    algo: ChecksumAlgorithm,
    text: String,
}

#[derive(Clone, PartialEq, Action)]
#[action(namespace = checksum_panel, no_json)]
struct CopyAllChecksums {
    text: String,
}

pub struct ChecksumPanel {
    pub editor: Option<Entity<Editor>>,
    pub focus_handle: FocusHandle,
    pub compare_input: Entity<InputState>,
    pub calculation_range: CalculationRange,
    pub auto_calculate: bool,
    pub is_calculating: bool,
    pub results: Option<ChecksumResults>,
    pub selected_algorithm: Option<ChecksumAlgorithm>,
    is_panel_active: bool,
    orientation: crate::core::panel_layout::PanelOrientation,
    calculation_generation: usize,
    computed_signature: Option<CalculationSignature>,
    calculating_signature: Option<CalculationSignature>,
    last_observed_signature: Option<CalculationSignature>,
    suppressed_signature: Option<CalculationSignature>,
    cancel_flag: Option<Arc<AtomicBool>>,
    scroll_handle: ScrollHandle,
    cached_states: ChecksumStateCache,
    _editor_subscription: Option<Subscription>,
    _compare_subscription: Option<Subscription>,
    _hex_case_subscription: Subscription,
    _language_subscription: Subscription,
    calculation_task: Option<Task<()>>,
}

impl Drop for ChecksumPanel {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel_flag.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

impl ChecksumPanel {
    pub fn new(editor: Option<Entity<Editor>>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let compare_input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("panel.checksum.compare_placeholder").into_owned()));

        let compare_subscription = cx.subscribe_in(&compare_input, window, |_this, _, event: &input::InputEvent, _window, cx| {
            if matches!(event, input::InputEvent::Change | input::InputEvent::Focus | input::InputEvent::Blur) {
                cx.notify();
            }
        });

        let hex_case_subscription = cx.observe_global::<HexCase>(|this, cx| {
            if this.is_panel_active {
                cx.notify();
            }
        });

        let language_subscription = cx.observe_global_in::<Language>(window, |this, window, cx| {
            this.compare_input.update(cx, |input, cx| {
                input.set_placeholder(t!("panel.checksum.compare_placeholder").into_owned(), window, cx);
            });
            cx.notify();
        });

        let mut this = Self {
            editor: None,
            focus_handle,
            compare_input,
            calculation_range: CalculationRange::Selection,
            auto_calculate: true,
            is_calculating: false,
            results: None,
            selected_algorithm: None,
            is_panel_active: true,
            orientation: crate::core::panel_layout::PanelOrientation::Vertical,
            calculation_generation: 0,
            computed_signature: None,
            calculating_signature: None,
            last_observed_signature: None,
            suppressed_signature: None,
            cancel_flag: None,
            scroll_handle: ScrollHandle::new(),
            cached_states: ChecksumStateCache::new(MAX_CACHED_CHECKSUM_STATES),
            _editor_subscription: None,
            _compare_subscription: Some(compare_subscription),
            _hex_case_subscription: hex_case_subscription,
            _language_subscription: language_subscription,
            calculation_task: None,
        };
        this.set_editor(editor, cx);
        this
    }

    /// Sets whether this panel is the currently active tab in the side panel.
    /// When activated, any pending calculation for the current editor state is synchronized immediately.
    pub fn set_panel_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.is_panel_active == active {
            return;
        }
        self.is_panel_active = active;
        if active {
            self.sync_with_editor(cx);
        }
        cx.notify();
    }

    pub fn set_orientation(&mut self, orientation: crate::core::panel_layout::PanelOrientation, cx: &mut Context<Self>) {
        if self.orientation != orientation {
            self.orientation = orientation;
            cx.notify();
        }
    }

    pub fn set_editor(&mut self, editor: Option<Entity<Editor>>, cx: &mut Context<Self>) {
        let current_editor_id = self.editor.as_ref().map(Entity::entity_id);
        let next_editor_id = editor.as_ref().map(Entity::entity_id);
        if current_editor_id == next_editor_id {
            return;
        }

        self.cache_current_state();
        self._editor_subscription = None;
        self.cancel_in_flight_task();
        self.editor = editor.clone();
        self.results = None;
        self.computed_signature = None;
        self.last_observed_signature = None;
        self.suppressed_signature = None;
        self.selected_algorithm = None;

        if let Some(editor_id) = next_editor_id {
            self.restore_cached_state(editor_id);
        }

        if let Some(ed) = &editor {
            self._editor_subscription = Some(cx.observe(ed, |this, _, cx| {
                this.on_editor_changed(cx);
            }));
            if self.is_panel_active {
                self.sync_with_editor(cx);
            }
        }
        cx.notify();
    }

    fn cache_current_state(&mut self) {
        let Some(editor) = &self.editor else {
            return;
        };
        self.cached_states.insert(
            editor.entity_id(),
            CachedChecksumState {
                calculation_range: self.calculation_range,
                auto_calculate: self.auto_calculate,
                results: self.results.take(),
                computed_signature: self.computed_signature.take(),
                last_observed_signature: self.last_observed_signature.take(),
                suppressed_signature: self.suppressed_signature.take(),
                selected_algorithm: self.selected_algorithm,
            },
        );
    }

    fn restore_cached_state(&mut self, editor_id: EntityId) {
        let Some(cached) = self.cached_states.take(editor_id) else {
            return;
        };
        self.calculation_range = cached.calculation_range;
        self.auto_calculate = cached.auto_calculate;
        self.results = cached.results;
        self.computed_signature = cached.computed_signature;
        self.last_observed_signature = cached.last_observed_signature;
        self.suppressed_signature = cached.suppressed_signature;
        self.selected_algorithm = cached.selected_algorithm;
    }

    pub(crate) fn current_signature(&self, cx: &App) -> Option<CalculationSignature> {
        let editor_entity = self.editor.as_ref()?;
        let editor = editor_entity.read(cx);
        let doc = editor.document.read().expect("document read lock");
        let total_len = doc.buffer().len();
        let selected_range = if self.calculation_range == CalculationRange::Selection {
            selected_range_for_checksum(editor)
        } else {
            None
        };
        let byte_range = resolve_target_range(self.calculation_range, selected_range, total_len);
        Some(CalculationSignature {
            editor_id: editor_entity.entity_id(),
            content_state: doc.history().state_id(),
            total_len,
            range_mode: self.calculation_range,
            byte_range,
        })
    }

    /// Returns true if `self.results` is present, but was computed for a different range or older buffer state.
    pub(crate) fn is_results_outdated(&self, current_sig: Option<&CalculationSignature>) -> bool {
        if self.results.is_none() {
            return false;
        }
        match (&self.computed_signature, current_sig) {
            (Some(computed), Some(current)) => computed != current,
            _ => true,
        }
    }

    fn cancel_in_flight_task(&mut self) {
        self.calculation_generation = self.calculation_generation.wrapping_add(1);
        if let Some(cancel) = self.cancel_flag.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.calculation_task = None;
        self.calculating_signature = None;
        self.is_calculating = false;
    }

    fn cancel_calculation_by_user(&mut self, cx: &App) {
        self.cancel_in_flight_task();
        self.suppressed_signature = self.current_signature(cx);
    }

    fn invalidate_calculation(&mut self, cx: &App) {
        self.cancel_in_flight_task();
        self.results = None;
        self.computed_signature = None;
        self.last_observed_signature = self.current_signature(cx);
    }

    fn invalidate_calculation_by_user(&mut self, cx: &App) {
        self.invalidate_calculation(cx);
        self.suppressed_signature = self.last_observed_signature.clone();
    }

    fn dismiss(&mut self, _: &Dismiss, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(ChecksumPanelEvent::FocusEditor);
    }

    fn focus_panel(&mut self, _: &FocusPanel, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn clear_results_action(&mut self, _: &ClearResults, _: &mut Window, cx: &mut Context<Self>) {
        self.invalidate_calculation_by_user(cx);
        cx.notify();
    }

    fn scroll_to_algorithm(&self, algo: ChecksumAlgorithm) {
        let mut child_idx = 0usize;
        for &cat in ChecksumCategory::ALL {
            let mut has_any = false;
            for &candidate in ChecksumAlgorithm::ALL {
                if candidate.category() == cat {
                    if !has_any {
                        child_idx += 1;
                        has_any = true;
                    }
                    if candidate == algo {
                        self.scroll_handle.scroll_to_item(child_idx);
                        return;
                    }
                    child_idx += 1;
                }
            }
        }
    }

    fn select_prev_row(&mut self, _: &SelectPrevRow, _: &mut Window, cx: &mut Context<Self>) {
        if self.results.is_none() {
            return;
        }
        let next = step_algorithm_selection(self.selected_algorithm, false);
        if next != self.selected_algorithm {
            self.selected_algorithm = next;
            if let Some(algo) = next {
                self.scroll_to_algorithm(algo);
            }
            cx.notify();
        }
    }

    fn select_next_row(&mut self, _: &SelectNextRow, _: &mut Window, cx: &mut Context<Self>) {
        if self.results.is_none() {
            return;
        }
        let next = step_algorithm_selection(self.selected_algorithm, true);
        if next != self.selected_algorithm {
            self.selected_algorithm = next;
            if let Some(algo) = next {
                self.scroll_to_algorithm(algo);
            }
            cx.notify();
        }
    }

    fn copy_selected(&mut self, _: &CopySelected, window: &mut Window, cx: &mut Context<Self>) {
        let Some(algo) = self.selected_algorithm else {
            return;
        };
        let Some(res) = &self.results else {
            return;
        };
        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
        let value = res.format_hex_with_case(algo, hex_case);
        self.perform_copy_algorithm_value(algo, value, window, cx);
    }

    fn on_editor_changed(&mut self, cx: &mut Context<Self>) {
        if !self.is_panel_active {
            return;
        }
        self.sync_with_editor(cx);
    }

    fn sync_with_editor(&mut self, cx: &mut Context<Self>) {
        let current_sig = self.current_signature(cx);
        if current_sig == self.last_observed_signature {
            // Even if signature hasn't changed, if auto_calculate is enabled and we haven't computed yet
            // (and the user has not explicitly cleared/cancelled this signature), compute if needed.
            if should_auto_start_calculation(
                self.auto_calculate,
                current_sig.as_ref(),
                self.computed_signature.as_ref(),
                self.calculating_signature.as_ref(),
                self.suppressed_signature.as_ref(),
            ) {
                self.start_calculation(false, cx);
            }
            return;
        }

        self.last_observed_signature = current_sig;
        self.suppressed_signature = None;
        if self.auto_calculate {
            self.start_calculation(false, cx);
        } else {
            // When Auto is OFF, cancel any superseded background task, but keep existing results pinned
            // so the user can inspect or edit other regions while viewing the last computed checksums.
            if self.is_calculating && self.calculating_signature != self.last_observed_signature {
                self.cancel_in_flight_task();
            }
            cx.notify();
        }
    }

    /// Starts checksum calculation.
    /// When `force_manual` is true, the 1 MB automatic calculation limit is bypassed.
    pub fn start_calculation(&mut self, force_manual: bool, cx: &mut Context<Self>) {
        self.cancel_in_flight_task();
        if force_manual {
            self.suppressed_signature = None;
        }

        let (Some(sig), Some(editor_entity)) = (self.current_signature(cx), self.editor.clone()) else {
            self.results = None;
            self.computed_signature = None;
            self.last_observed_signature = None;
            cx.notify();
            return;
        };

        self.last_observed_signature = Some(sig.clone());
        let data_len = sig.byte_range.len();
        if data_len == 0 {
            self.results = None;
            self.computed_signature = None;
            cx.notify();
            return;
        }

        // If auto-calculating and data is > 1MB, skip automatic calculation unless already computed for this signature.
        if !force_manual && data_len > AUTO_CALC_MAX_BYTES {
            if self.computed_signature.as_ref() != Some(&sig) {
                self.results = None;
                self.computed_signature = None;
            }
            cx.notify();
            return;
        }

        let buffer = {
            let editor = editor_entity.read(cx);
            let doc = editor.document.read().expect("document read lock");
            doc.buffer().clone()
        };

        // Compute small ranges synchronously to avoid 1-frame async loading flashes and preserve scroll state.
        if data_len <= SYNC_CALC_MAX_BYTES {
            let slice = buffer.get_range(sig.byte_range.start, data_len);
            let results = ChecksumResults::compute(slice, sig.byte_range.start, sig.byte_range.end);
            self.results = Some(results);
            self.computed_signature = Some(sig);
            self.is_calculating = false;
            cx.notify();
            return;
        }

        let generation = self.calculation_generation;
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_bg = Arc::clone(&cancel);
        self.cancel_flag = Some(cancel);
        self.is_calculating = true;
        self.calculating_signature = Some(sig.clone());
        cx.notify();

        let range = sig.byte_range.clone();
        let sig_for_done = sig;

        let task = cx.spawn(async move |this, cx| {
            let results_opt = cx
                .background_executor()
                .spawn(async move {
                    let slice = buffer.get_range(range.start, range.len());
                    ChecksumResults::compute_cancellable(slice, range.start, range.end, &cancel_bg)
                })
                .await;

            let Some(results) = results_opt else {
                return;
            };

            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| {
                    if this.calculation_generation != generation {
                        return;
                    }
                    this.calculation_task = None;
                    this.cancel_flag = None;
                    this.calculating_signature = None;
                    this.is_calculating = false;
                    this.results = Some(results);
                    this.computed_signature = Some(sig_for_done);
                    cx.notify();
                });
            }
        });

        self.calculation_task = Some(task);
    }

    fn format_all_results(&self, hex_case: HexCase) -> Option<String> {
        self.results.as_ref().map(|res| res.format_all_with_case(hex_case))
    }

    fn perform_copy_algorithm_value(&mut self, algo: ChecksumAlgorithm, value: String, window: &mut Window, cx: &mut Context<Self>) {
        if value.is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(value));
        window.push_notification(Notification::info(t!("panel.checksum.copied_algo_value", algo = algo.label()).into_owned()), cx);
    }

    fn copy_value(&mut self, action: &CopyValue, window: &mut Window, cx: &mut Context<Self>) {
        self.perform_copy_algorithm_value(action.algo, action.value.clone(), window, cx);
    }

    fn copy_raw_hex(&mut self, action: &CopyRawHex, window: &mut Window, cx: &mut Context<Self>) {
        if !action.value.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(action.value.clone()));
            window.push_notification(
                Notification::info(t!("panel.checksum.copied_algo_raw_hex", algo = action.algo.label()).into_owned()),
                cx,
            );
        }
    }

    fn copy_row(&mut self, action: &CopyRow, window: &mut Window, cx: &mut Context<Self>) {
        if !action.text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(action.text.clone()));
            window.push_notification(Notification::info(t!("panel.checksum.copied_row").into_owned()), cx);
        }
    }

    fn copy_all_checksums(&mut self, action: &CopyAllChecksums, window: &mut Window, cx: &mut Context<Self>) {
        if !action.text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(action.text.clone()));
            window.push_notification(Notification::info(t!("panel.checksum.copied_all").into_owned()), cx);
        }
    }

    fn navigate_to_range(&mut self, range: Range<usize>, select_in_editor: bool, cx: &mut Context<Self>) {
        if range.is_empty() {
            return;
        }
        if select_in_editor && let Some(ed) = &self.editor {
            ed.update(cx, |editor, cx| {
                editor.set_selection_range(range.clone());
                cx.notify();
            });
        }
        cx.emit(ChecksumPanelEvent::NavigateTo {
            offset: range.start,
            len: range.len(),
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn render_row(
        &self,
        algo: ChecksumAlgorithm,
        res: &ChecksumResults,
        hex_case: HexCase,
        is_matched: bool,
        font_family: &str,
        view: &Entity<Self>,
        window: &mut Window,
        theme: &gpui_kit::component::Theme,
    ) -> Stateful<Div> {
        let label = algo.label();
        let val_str = res.format_hex_with_case(algo, hex_case);
        let copy_val_for_btn = val_str.clone();
        let copy_val_for_dblclick = val_str.clone();
        let is_selected = self.selected_algorithm == Some(algo);

        let mut label_el = h_flex().flex_shrink_0().items_center().gap_1p5().child(
            div()
                .text_xs()
                .font_medium()
                .whitespace_nowrap()
                .text_color(if is_matched {
                    theme.success
                } else if is_selected {
                    theme.foreground
                } else {
                    theme.muted_foreground
                })
                .child(label),
        );

        if is_matched {
            label_el = label_el.child(
                div()
                    .px_1()
                    .rounded_xs()
                    .bg(theme.success)
                    .text_color(theme.success_foreground)
                    .text_xs()
                    .font_semibold()
                    .child(t!("panel.checksum.match_badge").into_owned()),
            );
        }

        let value_text_el = div()
            .flex_1()
            .text_right()
            .font_family(font_family.to_string())
            .text_xs()
            .overflow_hidden()
            .text_ellipsis()
            .whitespace_nowrap()
            .text_color(if is_matched { theme.success } else { theme.foreground })
            .child(val_str);

        let view_handle = view.clone();
        let copy_button = Clipboard::new(SharedString::from(format!("checksum-copy-{}", label)))
            .value(copy_val_for_btn)
            .tooltip(t!("panel.common.copy_value").into_owned())
            .with_size(Size::XSmall)
            .on_copied(move |_, window, cx| {
                view_handle.update(cx, |this, cx| {
                    this.selected_algorithm = Some(algo);
                    cx.notify();
                });
                window.push_notification(Notification::info(t!("panel.checksum.copied_algo_value", algo = algo.label()).into_owned()), cx);
            });

        let right_container = h_flex()
            .flex_1()
            .justify_end()
            .items_center()
            .gap_1()
            .overflow_hidden()
            .min_w_0()
            .child(value_text_el)
            .child(copy_button);

        let row_bg = if is_matched {
            theme.secondary
        } else if is_selected {
            theme.list_active
        } else {
            transparent_black()
        };

        let row = h_flex()
            .id(label)
            .w_full()
            .justify_between()
            .items_center()
            .gap_2()
            .py_1()
            .pl_3()
            .pr_1()
            .rounded_sm()
            .bg(row_bg)
            .when(is_matched, |el| el.border_1().border_color(theme.success))
            .cursor_pointer()
            .hover(|style| style.bg(theme.list_hover))
            .on_click(window.listener_for(view, move |this, event: &ClickEvent, window, cx| {
                this.focus_handle.focus(window, cx);
                this.selected_algorithm = Some(algo);
                if event.click_count() >= 2 {
                    this.perform_copy_algorithm_value(algo, copy_val_for_dblclick.clone(), window, cx);
                } else {
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                window.listener_for(view, move |this, _, window, cx| {
                    this.focus_handle.focus(window, cx);
                    this.selected_algorithm = Some(algo);
                    cx.notify();
                }),
            );

        row.child(label_el).child(right_container)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_crypto_card(
        &self,
        algo: ChecksumAlgorithm,
        res: &ChecksumResults,
        hex_case: HexCase,
        is_matched: bool,
        font_family: &str,
        view: &Entity<Self>,
        window: &mut Window,
        theme: &gpui_kit::component::Theme,
    ) -> Stateful<Div> {
        let label = algo.label();
        let copy_str = res.format_hex_with_case(algo, hex_case);
        let copy_val_for_btn = copy_str.clone();
        let copy_val_for_dblclick = copy_str.clone();
        let is_selected = self.selected_algorithm == Some(algo);

        // Render 16-character hex blocks with flex_wrap so all digits remain visible without ellipsis
        // at narrow sidebar widths (140px-250px) and collapse to fewer lines when widened.
        let chunks = split_hex_chunks(&copy_str, 16);
        let hex_display = h_flex()
            .w_full()
            .min_w_0()
            .flex_wrap()
            .justify_end()
            .text_right()
            .gap_x_1p5()
            .gap_y_0p5()
            .children(chunks.into_iter().map(|chunk| div().whitespace_nowrap().child(chunk.to_string())));

        let mut label_el = h_flex().flex_shrink_0().items_center().gap_1p5().child(
            div()
                .text_xs()
                .font_medium()
                .whitespace_nowrap()
                .text_color(if is_matched {
                    theme.success
                } else if is_selected {
                    theme.foreground
                } else {
                    theme.muted_foreground
                })
                .child(label),
        );

        if is_matched {
            label_el = label_el.child(
                div()
                    .px_1()
                    .rounded_xs()
                    .bg(theme.success)
                    .text_color(theme.success_foreground)
                    .text_xs()
                    .font_semibold()
                    .child(t!("panel.checksum.match_badge").into_owned()),
            );
        }

        let view_handle = view.clone();
        let copy_button = Clipboard::new(SharedString::from(format!("checksum-copy-{}", label)))
            .value(copy_val_for_btn)
            .tooltip(t!("panel.common.copy_value").into_owned())
            .with_size(Size::XSmall)
            .on_copied(move |_, window, cx| {
                view_handle.update(cx, |this, cx| {
                    this.selected_algorithm = Some(algo);
                    cx.notify();
                });
                window.push_notification(Notification::info(t!("panel.checksum.copied_algo_value", algo = algo.label()).into_owned()), cx);
            });

        let header_row = h_flex().w_full().justify_between().items_center().child(label_el).child(copy_button);

        let card_bg = if is_matched {
            theme.secondary
        } else if is_selected {
            theme.list_active
        } else {
            transparent_black()
        };

        let card = v_flex()
            .id(label)
            .w_full()
            .min_w_0()
            .py_1()
            .pl_3()
            .pr_1()
            .gap_1()
            .rounded_sm()
            .bg(card_bg)
            .when(is_matched, |el| el.border_1().border_color(theme.success))
            .cursor_pointer()
            .hover(|style| style.bg(theme.list_hover))
            .on_click(window.listener_for(view, move |this, event: &ClickEvent, window, cx| {
                this.focus_handle.focus(window, cx);
                this.selected_algorithm = Some(algo);
                if event.click_count() >= 2 {
                    this.perform_copy_algorithm_value(algo, copy_val_for_dblclick.clone(), window, cx);
                } else {
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                window.listener_for(view, move |this, _, window, cx| {
                    this.focus_handle.focus(window, cx);
                    this.selected_algorithm = Some(algo);
                    cx.notify();
                }),
            );

        card.child(header_row)
            .child(
                hex_display
                    .font_family(font_family.to_string())
                    .text_xs()
                    .text_color(if is_matched { theme.success } else { theme.foreground }),
            )
    }
}

impl ChecksumPanel {
    fn render_header(
        &self,
        is_focused: bool,
        is_outdated: bool,
        all_formatted: Option<String>,
        theme: &gpui_kit::component::Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let can_clear = self.results.is_some() || self.is_calculating;
        let mut actions_row = h_flex().items_center().gap_1();

        if let Some(all_str) = all_formatted {
            actions_row = actions_row.child(
                Clipboard::new("copy_all_checksums_header")
                    .value(all_str)
                    .tooltip(t!("panel.checksum.copy_all_tooltip").into_owned())
                    .with_size(Size::XSmall)
                    .on_copied(|_, window, cx| {
                        window.push_notification(Notification::info(t!("panel.checksum.copied_all").into_owned()), cx);
                    }),
            );
        }

        actions_row = actions_row.child(
            Button::new("clear_checksums_header")
                .ghost()
                .icon(IconName::Eraser)
                .with_size(Size::XSmall)
                .tooltip(t!("panel.common.clear_results").into_owned())
                .disabled(!can_clear)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.invalidate_calculation_by_user(cx);
                    cx.notify();
                })),
        );

        let header_badge = if self.is_calculating {
            Some(crate::ui::panels::panel_badge(t!("panel.checksum.calculating_badge").into_owned(), theme).into_any_element())
        } else if is_outdated {
            Some(crate::ui::panels::panel_badge(t!("panel.checksum.pinned_badge").into_owned(), theme).into_any_element())
        } else {
            None
        };

        crate::ui::panels::panel_header_for(
            crate::core::panel_layout::PanelId::Checksum,
            t!("panel.checksum.header").into_owned(),
            is_focused,
            theme,
            header_badge,
            Some(actions_row.into_any_element()),
        )
    }

    fn render_segmented_control(&self, theme: &gpui_kit::component::Theme, cx: &mut Context<Self>) -> Div {
        let is_selection = self.calculation_range == CalculationRange::Selection;
        h_flex()
            .p_0p5()
            .rounded_md()
            .bg(theme.muted)
            .items_center()
            .gap_0p5()
            .child(
                div()
                    .id("seg_selection")
                    .px_2p5()
                    .py_1()
                    .rounded_sm()
                    .text_xs()
                    .cursor_pointer()
                    .when(is_selection, |this| {
                        this.bg(theme.background).text_color(theme.foreground).font_semibold().shadow_xs()
                    })
                    .when(!is_selection, |this| {
                        this.text_color(theme.muted_foreground).hover(|s| s.text_color(theme.foreground))
                    })
                    .child(t!("panel.checksum.range_selection").into_owned())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            if this.calculation_range != CalculationRange::Selection {
                                this.calculation_range = CalculationRange::Selection;
                                this.invalidate_calculation(cx);
                                if this.auto_calculate {
                                    this.start_calculation(false, cx);
                                } else {
                                    cx.notify();
                                }
                            }
                        }),
                    ),
            )
            .child(
                div()
                    .id("seg_entire_file")
                    .px_2p5()
                    .py_1()
                    .rounded_sm()
                    .text_xs()
                    .cursor_pointer()
                    .when(!is_selection, |this| {
                        this.bg(theme.background).text_color(theme.foreground).font_semibold().shadow_xs()
                    })
                    .when(is_selection, |this| {
                        this.text_color(theme.muted_foreground).hover(|s| s.text_color(theme.foreground))
                    })
                    .child(t!("panel.checksum.range_entire_file").into_owned())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            if this.calculation_range != CalculationRange::EntireFile {
                                this.calculation_range = CalculationRange::EntireFile;
                                this.invalidate_calculation(cx);
                                if this.auto_calculate {
                                    this.start_calculation(false, cx);
                                } else {
                                    cx.notify();
                                }
                            }
                        }),
                    ),
            )
    }

    fn render_action_controls(&self, data_len: usize, cx: &mut Context<Self>) -> Div {
        h_flex()
            .items_center()
            .gap_1p5()
            .child(
                Button::new("auto_calc_toggle")
                    .label(t!("panel.checksum.auto_btn").into_owned())
                    .ghost()
                    .selected(self.auto_calculate)
                    .with_size(Size::XSmall)
                    .tooltip(if self.auto_calculate {
                        t!("panel.checksum.auto_on_tooltip").into_owned()
                    } else {
                        t!("panel.checksum.auto_off_tooltip").into_owned()
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.auto_calculate = !this.auto_calculate;
                        if this.auto_calculate {
                            this.sync_with_editor(cx);
                        } else {
                            cx.notify();
                        }
                    })),
            )
            .child(if self.is_calculating {
                Button::new("calc_cancel_button")
                    .label(t!("common.cancel").into_owned())
                    .icon(IconName::Close)
                    .danger()
                    .with_size(Size::XSmall)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.cancel_calculation_by_user(cx);
                        cx.notify();
                    }))
            } else {
                Button::new("calc_button")
                    .label(t!("panel.checksum.calculate_btn").into_owned())
                    .icon(IconName::Calculator)
                    .primary()
                    .with_size(Size::XSmall)
                    .disabled(data_len == 0)
                    .tooltip(t!("panel.checksum.calculate_tooltip").into_owned())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.start_calculation(true, cx);
                    }))
            })
    }

    #[allow(clippy::too_many_arguments)]
    fn render_target_card(
        &self,
        total_len: usize,
        target_range: Range<usize>,
        start_addr: usize,
        end_addr: usize,
        is_outdated: bool,
        font_family: &str,
        theme: &gpui_kit::component::Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let data_len = target_range.len();
        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
        let primary_card = if self.editor.is_none() {
            h_flex()
                .w_full()
                .px_2p5()
                .py_1p5()
                .rounded_md()
                .bg(theme.secondary)
                .items_center()
                .gap_2()
                .child(Icon::new(IconName::Binary).size(px(14.0)).text_color(theme.muted_foreground))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(t!("panel.common.no_active_file_lower").into_owned()),
                )
                .into_any_element()
        } else if total_len == 0 {
            h_flex()
                .w_full()
                .px_2p5()
                .py_1p5()
                .rounded_md()
                .bg(theme.secondary)
                .items_center()
                .gap_2()
                .child(Icon::new(IconName::Binary).size(px(14.0)).text_color(theme.muted_foreground))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(t!("panel.common.empty_file_0b").into_owned()),
                )
                .into_any_element()
        } else if data_len == 0 {
            h_flex()
                .w_full()
                .px_2p5()
                .py_1p5()
                .rounded_md()
                .bg(theme.secondary)
                .justify_between()
                .items_center()
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(Icon::new(IconName::Binary).size(px(14.0)).text_color(theme.muted_foreground))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(t!("panel.checksum.no_bytes_selected").into_owned()),
                        ),
                )
                .child(
                    Button::new("switch_to_file")
                        .label(t!("panel.checksum.use_entire_file").into_owned())
                        .ghost()
                        .with_size(Size::XSmall)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.calculation_range = CalculationRange::EntireFile;
                            this.invalidate_calculation(cx);
                            if this.auto_calculate {
                                this.start_calculation(false, cx);
                            } else {
                                cx.notify();
                            }
                        })),
                )
                .into_any_element()
        } else {
            let nav_range = target_range.clone();
            let target_tooltip = t!("panel.checksum.target_range_tooltip").into_owned();
            h_flex()
                .id("checksum_target_range_card")
                .w_full()
                .px_2p5()
                .py_1p5()
                .rounded_md()
                .bg(theme.secondary)
                .border_1()
                .border_color(theme.border)
                .justify_between()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .hover(|style| style.bg(theme.muted))
                .tooltip(move |window, cx| Tooltip::new(target_tooltip.clone()).build(window, cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.navigate_to_range(nav_range.clone(), false, cx);
                }))
                .child(
                    h_flex()
                        .min_w_0()
                        .flex_1()
                        .items_center()
                        .gap_1p5()
                        .child(Icon::new(IconName::Binary).size(px(13.0)).text_color(theme.muted_foreground))
                        .child(
                            div()
                                .font_family(font_family.to_string())
                                .text_xs()
                                .text_color(theme.foreground)
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(format!(
                                    "{} .. {}",
                                    hex_case.format_prefixed_pad(start_addr, 8),
                                    hex_case.format_prefixed_pad(end_addr, 8)
                                )),
                        ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .px_1p5()
                        .py_0p5()
                        .rounded_xs()
                        .bg(theme.muted)
                        .font_family(font_family.to_string())
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format_byte_size(data_len)),
                )
                .into_any_element()
        };

        let mut container = v_flex().w_full().gap_1p5().child(primary_card);

        if is_outdated
            && let Some(res) = &self.results
            && let Some(editor_entity) = &self.editor
        {
            let editor = editor_entity.read(cx);
            let res_start_addr = editor.offset_to_address(res.range_start);
            let res_end_addr = editor.offset_to_address(res.range_end.saturating_sub(1));
            let res_range = res.range_start..res.range_end;
            let res_size = format_byte_size(res.data_len);
            let pinned_tooltip = t!("panel.checksum.pinned_range_tooltip").into_owned();

            container = container.child(
                h_flex()
                    .id("checksum_pinned_range_banner")
                    .w_full()
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .bg(theme.secondary)
                    .border_1()
                    .border_color(theme.border)
                    .justify_between()
                    .items_center()
                    .gap_1p5()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.secondary_hover))
                    .tooltip(move |window, cx| Tooltip::new(pinned_tooltip.clone()).build(window, cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.navigate_to_range(res_range.clone(), true, cx);
                    }))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .font_family(font_family.to_string())
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(
                                t!(
                                    "panel.checksum.showing_range",
                                    start = hex_case.format_prefixed_pad(res_start_addr, 8),
                                    end = hex_case.format_prefixed_pad(res_end_addr, 8),
                                    size = res_size
                                )
                                .into_owned(),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .font_medium()
                            .text_color(theme.link)
                            .child(t!("panel.checksum.jump").into_owned()),
                    ),
            );
        }

        container
    }

    fn render_compare_bar(&self, compare_status: &ChecksumCompareStatus, theme: &gpui_kit::component::Theme) -> Div {
        let mut container = v_flex()
            .px_2p5()
            .py_2()
            .gap_1p5()
            .border_b_1()
            .border_color(theme.border)
            .child(Input::new(&self.compare_input).prefix(IconName::Search).cleanable(true).with_size(Size::XSmall));

        match compare_status {
            ChecksumCompareStatus::Empty => {}
            ChecksumCompareStatus::InvalidHex => {
                container = container.child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .px_1()
                        .child(Icon::new(IconName::TriangleAlert).size(px(12.0)).text_color(theme.danger))
                        .child(div().text_xs().text_color(theme.danger).child(t!("panel.checksum.invalid_hex").into_owned())),
                );
            }
            ChecksumCompareStatus::NoMatch => {
                container = container.child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .px_1()
                        .child(Icon::new(IconName::Close).size(px(12.0)).text_color(theme.danger))
                        .child(div().text_xs().text_color(theme.danger).child(t!("panel.checksum.no_match").into_owned())),
                );
            }
            ChecksumCompareStatus::Matched(algos) => {
                let names = algos.iter().map(|a| a.label()).collect::<Vec<_>>().join(", ");
                container = container.child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .px_1()
                        .child(Icon::new(IconName::Check).size(px(12.0)).text_color(theme.success))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_xs()
                                .font_medium()
                                .text_color(theme.success)
                                .child(t!("panel.checksum.matched_prefix", algos = names).into_owned()),
                        ),
                );
            }
        }

        container
    }

    fn render_empty_state(&self, total_len: usize, data_len: usize, theme: &gpui_kit::component::Theme, cx: &mut Context<Self>) -> AnyElement {
        let (icon, title, msg, action) = if self.editor.is_none() {
            (
                IconName::Hash,
                t!("panel.common.no_active_file").into_owned(),
                Some(t!("panel.checksum.no_active_file_desc").into_owned()),
                None,
            )
        } else if total_len == 0 {
            (
                IconName::Binary,
                t!("panel.common.empty_file").into_owned(),
                Some(t!("panel.common.empty_file_desc").into_owned()),
                None,
            )
        } else if data_len == 0 {
            (
                IconName::SquareMousePointer,
                t!("panel.checksum.selection_empty_title").into_owned(),
                Some(t!("panel.checksum.selection_empty_desc").into_owned()),
                Some(
                    Button::new("empty_switch_file")
                        .label(t!("panel.checksum.switch_to_entire_file").into_owned())
                        .primary()
                        .with_size(Size::Small)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.calculation_range = CalculationRange::EntireFile;
                            this.invalidate_calculation(cx);
                            if this.auto_calculate {
                                this.start_calculation(false, cx);
                            } else {
                                cx.notify();
                            }
                        }))
                        .into_any_element(),
                ),
            )
        } else if self.auto_calculate && data_len > AUTO_CALC_MAX_BYTES {
            (
                IconName::SlidersHorizontal,
                t!("panel.checksum.large_range_title").into_owned(),
                Some(t!("panel.checksum.large_range_desc").into_owned()),
                Some(
                    Button::new("empty_calc_large")
                        .label(t!("panel.checksum.calculate_size", size = format_byte_size(data_len)).into_owned())
                        .primary()
                        .with_size(Size::Small)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.start_calculation(true, cx);
                        }))
                        .into_any_element(),
                ),
            )
        } else {
            (
                IconName::Calculator,
                t!("panel.checksum.ready_title").into_owned(),
                Some(t!("panel.checksum.ready_desc").into_owned()),
                Some(
                    Button::new("empty_calc_ready")
                        .label(t!("panel.checksum.calculate_checksums").into_owned())
                        .primary()
                        .with_size(Size::Small)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.start_calculation(true, cx);
                        }))
                        .into_any_element(),
                ),
            )
        };

        crate::ui::panels::panel_empty_state_for(self.orientation, icon, title, msg, action, theme).into_any_element()
    }
}

impl Render for ChecksumPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let is_input_focused = self.compare_input.read(cx).focus_handle(cx).is_focused(window);
        let is_focused = self.focus_handle.is_focused(window) || is_input_focused;

        let current_sig = self.current_signature(cx);
        let mut total_len = 0;
        let mut target_range = 0..0;
        let mut start_addr = 0;
        let mut end_addr = 0;

        if let (Some(editor_entity), Some(sig)) = (&self.editor, &current_sig) {
            let editor = editor_entity.read(cx);
            total_len = sig.total_len;
            target_range = sig.byte_range.clone();
            if !target_range.is_empty() {
                let end_inclusive = target_range.end.saturating_sub(1);
                start_addr = editor.offset_to_address(target_range.start);
                end_addr = editor.offset_to_address(end_inclusive);
            }
        }

        let data_len = target_range.len();
        let is_outdated = self.is_results_outdated(current_sig.as_ref());
        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
        let font_family = cx.global::<Appearance>().font_family.clone();

        let all_formatted = self.format_all_results(hex_case);
        let is_horizontal = self.orientation == crate::core::panel_layout::PanelOrientation::Horizontal;

        let compare_query = self.compare_input.read(cx).value().to_string();
        let compare_status = self
            .results
            .as_ref()
            .map(|res| res.compare_query(&compare_query))
            .unwrap_or(ChecksumCompareStatus::Empty);

        let view = cx.entity().clone();
        let context_view = view.clone();
        let context_focus_handle = self.focus_handle.clone();
        let container = crate::ui::panels::panel_container(is_focused, &theme);

        let results_body = if let Some(res) = &self.results {
            let matched_algos = match &compare_status {
                ChecksumCompareStatus::Matched(list) => list.as_slice(),
                _ => &[],
            };

            if is_horizontal {
                let mut render_col = |cat: ChecksumCategory, min_w: f32| {
                    let cat_algos: Vec<ChecksumAlgorithm> = ChecksumAlgorithm::ALL.iter().copied().filter(|a| a.category() == cat).collect();
                    let mut col = v_flex()
                        .flex_1()
                        .min_w(px(min_w))
                        .gap_0p5()
                        .child(crate::ui::panels::panel_section_header_compact(checksum_category_label(cat), true, &theme));
                    for algo in cat_algos {
                        let is_matched = matched_algos.contains(&algo);
                        if cat == ChecksumCategory::Crypto {
                            col = col.child(self.render_crypto_card(algo, res, hex_case, is_matched, &font_family, &view, window, &theme));
                        } else {
                            col = col.child(self.render_row(algo, res, hex_case, is_matched, &font_family, &view, window, &theme));
                        }
                    }
                    col
                };

                v_flex()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .min_w_0()
                    .overflow_y_scrollbar()
                    .px_2()
                    .py_1p5()
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .flex_wrap()
                            .items_start()
                            .gap_2()
                            .child(render_col(ChecksumCategory::Sums, 180.0))
                            .child(render_col(ChecksumCategory::Crc, 200.0))
                            .child(render_col(ChecksumCategory::Crypto, 260.0)),
                    )
                    .into_any_element()
            } else {
                let mut rows = v_flex()
                    .id("checksum-results-scroll")
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .py_2()
                    .pl_2()
                    .pr_1()
                    .gap_0p5()
                    .track_scroll(&self.scroll_handle);

                for &cat in ChecksumCategory::ALL {
                    let cat_algos: Vec<ChecksumAlgorithm> = ChecksumAlgorithm::ALL.iter().copied().filter(|a| a.category() == cat).collect();
                    if cat_algos.is_empty() {
                        continue;
                    }

                    rows = rows.child(crate::ui::panels::panel_section_header(checksum_category_label(cat), &theme));

                    for algo in cat_algos {
                        let is_matched = matched_algos.contains(&algo);
                        if cat == ChecksumCategory::Crypto {
                            rows = rows.child(self.render_crypto_card(algo, res, hex_case, is_matched, &font_family, &view, window, &theme));
                        } else {
                            rows = rows.child(self.render_row(algo, res, hex_case, is_matched, &font_family, &view, window, &theme));
                        }
                    }
                }

                rows.overflow_y_scrollbar().into_any_element()
            }
        } else if self.is_calculating {
            let cancel_btn = Button::new("cancel_checksum_calc")
                .label(t!("common.cancel").into_owned())
                .ghost()
                .with_size(Size::XSmall)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.cancel_calculation_by_user(cx);
                    cx.notify();
                }))
                .into_any_element();
            crate::ui::panels::panel_empty_state_for(
                self.orientation,
                IconName::LoaderCircle,
                t!("panel.checksum.computing_title").into_owned(),
                Some(t!("panel.checksum.computing_desc", size = format_byte_size(data_len)).into_owned()),
                Some(cancel_btn),
                &theme,
            )
            .into_any_element()
        } else {
            self.render_empty_state(total_len, data_len, &theme, cx)
        };

        let results_container = v_flex()
            .id("checksum-results-area")
            .flex_1()
            .w_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .context_menu(move |menu, _window, cx| {
                let (selected_algo, results_opt) = {
                    let this = context_view.read(cx);
                    (this.selected_algorithm, this.results.clone())
                };
                let Some(res) = results_opt else {
                    return menu;
                };
                let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
                let all_text = res.format_all_with_case(hex_case);
                let mut menu = menu.action_context(context_focus_handle.clone());

                if let Some(algo) = selected_algo {
                    let label = algo.label();
                    let copy_val = res.format_hex_with_case(algo, hex_case);
                    let raw_hex = res.format_raw_hex_with_case(algo, hex_case);
                    let val_preview = truncate_menu_preview(&copy_val, 20);
                    let row_copy = format!("{}: {}", label, copy_val);

                    menu = menu.menu_with_icon(
                        t!("panel.checksum.menu_copy_value", preview = &val_preview).into_owned(),
                        IconName::Copy,
                        Box::new(CopyValue { algo, value: copy_val.clone() }),
                    );

                    if copy_val.starts_with("0x") {
                        menu = menu.menu_with_icon(
                            t!("panel.checksum.menu_copy_raw_hex", preview = truncate_menu_preview(&raw_hex, 20)).into_owned(),
                            IconName::Copy,
                            Box::new(CopyRawHex { algo, value: raw_hex }),
                        );
                    }

                    menu = menu
                        .menu_with_icon(
                            t!("panel.checksum.menu_copy_row", label = label, preview = &val_preview).into_owned(),
                            IconName::Copy,
                            Box::new(CopyRow { algo, text: row_copy }),
                        )
                        .separator();
                }

                menu.menu_with_icon(
                    t!("panel.checksum.menu_copy_all").into_owned(),
                    IconName::Copy,
                    Box::new(CopyAllChecksums { text: all_text }),
                )
            })
            .child(results_body);

        let main_area = if is_horizontal {
            let compact_target: AnyElement = if self.editor.is_none() {
                h_flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_0p5()
                    .rounded_sm()
                    .bg(theme.secondary)
                    .child(Icon::new(IconName::Binary).size(px(12.0)).text_color(theme.muted_foreground))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .whitespace_nowrap()
                            .child(t!("panel.common.no_active_file_lower").into_owned()),
                    )
                    .into_any_element()
            } else if total_len == 0 {
                h_flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_0p5()
                    .rounded_sm()
                    .bg(theme.secondary)
                    .child(Icon::new(IconName::Binary).size(px(12.0)).text_color(theme.muted_foreground))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .whitespace_nowrap()
                            .child(t!("panel.common.empty_file_0b").into_owned()),
                    )
                    .into_any_element()
            } else if data_len == 0 {
                h_flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_0p5()
                    .rounded_sm()
                    .bg(theme.secondary)
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .whitespace_nowrap()
                            .child(t!("panel.checksum.no_bytes_selected").into_owned()),
                    )
                    .child(
                        Button::new("switch_to_file")
                            .label(t!("panel.checksum.use_entire_file").into_owned())
                            .ghost()
                            .with_size(Size::XSmall)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.calculation_range = CalculationRange::EntireFile;
                                this.invalidate_calculation(cx);
                                if this.auto_calculate {
                                    this.start_calculation(false, cx);
                                } else {
                                    cx.notify();
                                }
                            })),
                    )
                    .into_any_element()
            } else {
                let nav_range = target_range.clone();
                let target_tooltip = t!("panel.checksum.target_range_tooltip").into_owned();
                h_flex()
                    .id("checksum_target_range_card")
                    .px_2()
                    .py_0p5()
                    .rounded_sm()
                    .bg(theme.secondary)
                    .border_1()
                    .border_color(theme.border)
                    .items_center()
                    .gap_1p5()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.muted))
                    .tooltip(move |window, cx| Tooltip::new(target_tooltip.clone()).build(window, cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.navigate_to_range(nav_range.clone(), false, cx);
                    }))
                    .child(
                        div()
                            .font_family(font_family.to_string())
                            .text_xs()
                            .text_color(theme.foreground)
                            .whitespace_nowrap()
                            .child(format!(
                                "{} .. {}",
                                hex_case.format_prefixed_pad(start_addr, 8),
                                hex_case.format_prefixed_pad(end_addr, 8)
                            )),
                    )
                    .child(
                        div()
                            .font_family(font_family.to_string())
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .whitespace_nowrap()
                            .child(format_byte_size(data_len)),
                    )
                    .into_any_element()
            };

            let compare_inline_status: Option<AnyElement> = match &compare_status {
                ChecksumCompareStatus::Empty => None,
                ChecksumCompareStatus::InvalidHex => Some(
                    h_flex()
                        .items_center()
                        .gap_1()
                        .flex_shrink_0()
                        .child(Icon::new(IconName::TriangleAlert).size(px(12.0)).text_color(theme.danger))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.danger)
                                .whitespace_nowrap()
                                .child(t!("panel.checksum.invalid_hex").into_owned()),
                        )
                        .into_any_element(),
                ),
                ChecksumCompareStatus::NoMatch => Some(
                    h_flex()
                        .items_center()
                        .gap_1()
                        .flex_shrink_0()
                        .child(Icon::new(IconName::Close).size(px(12.0)).text_color(theme.danger))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.danger)
                                .whitespace_nowrap()
                                .child(t!("panel.checksum.no_match").into_owned()),
                        )
                        .into_any_element(),
                ),
                ChecksumCompareStatus::Matched(algos) => {
                    let names = algos.iter().map(|a| a.label()).collect::<Vec<_>>().join(", ");
                    Some(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .flex_shrink_0()
                            .child(Icon::new(IconName::Check).size(px(12.0)).text_color(theme.success))
                            .child(
                                div()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(theme.success)
                                    .whitespace_nowrap()
                                    .child(t!("panel.checksum.matched_prefix", algos = names).into_owned()),
                            )
                            .into_any_element(),
                    )
                }
            };

            let header_badge = if self.is_calculating {
                Some(crate::ui::panels::panel_badge(t!("panel.checksum.calculating_badge").into_owned(), &theme).into_any_element())
            } else if is_outdated {
                Some(crate::ui::panels::panel_badge(t!("panel.checksum.pinned_badge").into_owned(), &theme).into_any_element())
            } else {
                None
            };

            let top_bar = h_flex()
                .w_full()
                .flex_wrap()
                .px_2()
                .py_1()
                .gap_x_2()
                .gap_y_1()
                .items_center()
                .flex_shrink_0()
                .border_b_1()
                .border_color(theme.border)
                .child(self.render_segmented_control(&theme, cx))
                .child(compact_target)
                .child(self.render_action_controls(data_len, cx))
                .when(self.results.is_some(), |el| {
                    el.child(div().w_px().h_4().flex_shrink_0().bg(theme.border))
                        .child(
                            div()
                                .w(px(180.0))
                                .min_w(px(120.0))
                                .child(Input::new(&self.compare_input).prefix(IconName::Search).cleanable(true).with_size(Size::XSmall)),
                        )
                        .children(compare_inline_status)
                })
                .when_some(header_badge, |el, b| el.child(b));

            let pinned_banner = if is_outdated
                && let Some(res) = &self.results
                && let Some(editor_entity) = &self.editor
            {
                let editor = editor_entity.read(cx);
                let res_start_addr = editor.offset_to_address(res.range_start);
                let res_end_addr = editor.offset_to_address(res.range_end.saturating_sub(1));
                let res_range = res.range_start..res.range_end;
                let res_size = format_byte_size(res.data_len);
                let pinned_tooltip = t!("panel.checksum.pinned_range_tooltip").into_owned();
                Some(
                    h_flex()
                        .id("checksum_pinned_range_banner")
                        .w_full()
                        .flex_shrink_0()
                        .px_2()
                        .py_0p5()
                        .bg(theme.secondary)
                        .border_b_1()
                        .border_color(theme.border)
                        .justify_between()
                        .items_center()
                        .gap_1p5()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.secondary_hover))
                        .tooltip(move |window, cx| Tooltip::new(pinned_tooltip.clone()).build(window, cx))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.navigate_to_range(res_range.clone(), true, cx);
                        }))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .font_family(font_family.to_string())
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(
                                    t!(
                                        "panel.checksum.showing_range",
                                        start = hex_case.format_prefixed_pad(res_start_addr, 8),
                                        end = hex_case.format_prefixed_pad(res_end_addr, 8),
                                        size = res_size
                                    )
                                    .into_owned(),
                                ),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_xs()
                                .font_medium()
                                .text_color(theme.link)
                                .child(t!("panel.checksum.jump").into_owned()),
                        ),
                )
            } else {
                None
            };

            let can_clear = self.results.is_some() || self.is_calculating;
            let mut rail_actions = Vec::new();
            if let Some(all_str) = all_formatted {
                rail_actions.push(
                    Clipboard::new("copy_all_checksums_header")
                        .value(all_str)
                        .tooltip(t!("panel.checksum.copy_all_tooltip").into_owned())
                        .with_size(Size::XSmall)
                        .on_copied(|_, window, cx| {
                            window.push_notification(Notification::info(t!("panel.checksum.copied_all").into_owned()), cx);
                        })
                        .into_any_element(),
                );
            }
            rail_actions.push(
                Button::new("clear_checksums_header")
                    .ghost()
                    .icon(IconName::Eraser)
                    .with_size(Size::XSmall)
                    .tooltip(t!("panel.common.clear_results").into_owned())
                    .disabled(!can_clear)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.invalidate_calculation_by_user(cx);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
            crate::ui::panels::panel_with_action_rail(
                crate::core::panel_layout::PanelId::Checksum,
                &theme,
                v_flex()
                    .flex_1()
                    .w_full()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(top_bar)
                    .children(pinned_banner)
                    .child(results_container),
                rail_actions,
            )
            .into_any_element()
        } else {
            let header = self.render_header(is_focused, is_outdated, all_formatted, &theme, cx);
            let top_toolbar = h_flex()
                .w_full()
                .flex_wrap()
                .justify_between()
                .items_center()
                .gap_x_2()
                .gap_y_1p5()
                .child(self.render_segmented_control(&theme, cx))
                .child(self.render_action_controls(data_len, cx));

            let target_card = self.render_target_card(total_len, target_range, start_addr, end_addr, is_outdated, &font_family, &theme, cx);

            let control_card = v_flex()
                .p_2p5()
                .gap_2()
                .border_b_1()
                .border_color(theme.border)
                .child(top_toolbar)
                .child(target_card);

            let compare_bar = if self.results.is_some() {
                Some(self.render_compare_bar(&compare_status, &theme))
            } else {
                None
            };

            v_flex()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .child(header)
                .child(control_card)
                .children(compare_bar)
                .child(results_container)
                .into_any_element()
        };

        container
            .id("checksum-panel")
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::focus_panel))
            .on_action(cx.listener(Self::clear_results_action))
            .on_action(cx.listener(Self::select_prev_row))
            .on_action(cx.listener(Self::select_next_row))
            .on_action(cx.listener(Self::copy_selected))
            .on_action(cx.listener(Self::copy_value))
            .on_action(cx.listener(Self::copy_raw_hex))
            .on_action(cx.listener(Self::copy_row))
            .on_action(cx.listener(Self::copy_all_checksums))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if !this.compare_input.read(cx).focus_handle(cx).is_focused(window) {
                        this.focus_handle.focus(window, cx);
                    }
                }),
            )
            .child(main_area)
    }
}

impl Focusable for ChecksumPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
