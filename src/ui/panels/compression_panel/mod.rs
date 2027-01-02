mod model;
mod table;
#[cfg(test)]
mod tests;

pub use table::CompressionTableDelegate;

use self::model::{
    CachedCompressionState, CompressionResultRow, CompressionStateCache, MAX_CACHED_STATES, ScanSignature, build_compression_rows, should_apply_table_sort,
    sort_compression_indices,
};
use self::table::{CopyAddress, CopyPreview, DecompressEntry};
use crate::app_state::AppState;
use crate::core::buffer::Buffer;
use crate::core::compression::{CompressionAlgorithm, CompressionError};
use crate::core::dealloc::discard_in_background;
use crate::core::editor::Editor;
use crate::core::format::HexCase;
use crate::settings::language::Language;
use crate::ui::i18n::labels::{compression_algorithm_description, compression_algorithm_scanning_hint};
use crate::ui::icon::IconName;
use gpui_kit::base::actions::Cancel;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::table::{ColumnSort, DataTable, TableEvent, TableState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Disableable, Sizable, Size, StyledExt as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

actions!(compression_panel, [ClearResults, ConfirmSelect, DismissTable]);

const CONTEXT: &str = "CompressionPanel";

/// Maximum number of compressed stream matches displayed per scan.
pub const MAX_COMPRESSION_RESULTS: usize = crate::settings::DEFAULT_COMPRESSION_MAX_RESULTS;

/// Registers keybindings for the Compression search panel.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", DismissTable, Some("CompressionPanel")),
        KeyBinding::new("escape", DismissTable, Some("CompressionPanel > DataTable")),
        KeyBinding::new("enter", ConfirmSelect, Some("CompressionPanel > DataTable")),
    ]);
}

/// Events emitted by [`CompressionPanel`] to coordinate editor navigation and new decompressed tabs.
#[derive(Clone)]
pub enum CompressionPanelEvent {
    NavigateTo {
        offset: usize,
        len: usize,
    },
    FocusEditor,
    OpenDecompressedDocument {
        algorithm: CompressionAlgorithm,
        source_path: PathBuf,
        address: usize,
        buffer: Buffer,
    },
    OpenSettings(crate::ui::views::settings_view::SettingsTarget),
}

impl fmt::Debug for CompressionPanelEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NavigateTo { offset, len } => f.debug_struct("NavigateTo").field("offset", offset).field("len", len).finish(),
            Self::FocusEditor => write!(f, "FocusEditor"),
            Self::OpenDecompressedDocument {
                algorithm,
                source_path,
                address,
                buffer,
            } => f
                .debug_struct("OpenDecompressedDocument")
                .field("algorithm", algorithm)
                .field("source_path", source_path)
                .field("address", address)
                .field("byte_len", &buffer.len())
                .finish(),
            Self::OpenSettings(target) => f.debug_tuple("OpenSettings").field(target).finish(),
        }
    }
}

/// Sidebar panel for finding embedded compressed streams (Zlib / Gzip / Zstd) and opening decompressed payloads in new tabs.
pub struct CompressionPanel {
    editor: Option<Entity<Editor>>,
    focus_handle: FocusHandle,
    table_state: Entity<TableState<CompressionTableDelegate>>,
    algorithm: CompressionAlgorithm,
    is_scanning: bool,
    is_decompressing: bool,
    rows: Arc<[CompressionResultRow]>,
    results_id: u64,
    next_results_id: u64,
    is_truncated: bool,
    truncation_notice_dismissed: bool,
    scan_max_results: usize,
    selected_index: Option<usize>,
    has_scanned: bool,
    scan_task: Option<Task<()>>,
    scan_cancel: Option<Arc<AtomicBool>>,
    decompress_task: Option<Task<()>>,
    decompress_cancel: Option<Arc<AtomicBool>>,
    sort_column: Option<(usize, ColumnSort)>,
    scan_generation: usize,
    decompress_generation: usize,
    scan_signature: Option<ScanSignature>,
    cached_states: CompressionStateCache,
    is_panel_active: bool,
    orientation: crate::core::panel_layout::PanelOrientation,
    _table_subscription: Option<Subscription>,
    _editor_subscription: Option<Subscription>,
    _hex_case_subscription: Subscription,
    _language_subscription: Subscription,
}

impl Drop for CompressionPanel {
    fn drop(&mut self) {
        if let Some(cancel) = self.scan_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        if let Some(cancel) = self.decompress_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

impl EventEmitter<CompressionPanelEvent> for CompressionPanel {}

impl CompressionPanel {
    /// Creates a new [`CompressionPanel`] optionally bound to an initial [`Editor`].
    pub fn new(editor: Option<Entity<Editor>>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let delegate = CompressionTableDelegate::new(cx.entity().downgrade(), focus_handle.clone());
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
                if let Some(index) = this.resolve_visible_row_index(*row_ix, cx)
                    && this.selected_index != Some(index)
                {
                    this.select_item_at_row(index, Some(*row_ix), true, cx);
                }
            }
            TableEvent::DoubleClickedRow(row_ix) => {
                if let Some(index) = this.resolve_visible_row_index(*row_ix, cx) {
                    this.select_item_at_row(index, Some(*row_ix), false, cx);
                    cx.emit(CompressionPanelEvent::FocusEditor);
                }
            }
            _ => {}
        });

        let hex_case_subscription = cx.observe_global::<HexCase>(|this, cx| {
            this.table_state.update(cx, |table, cx| {
                table.refresh(cx);
            });
            if this.is_panel_active {
                cx.notify();
            }
        });

        let language_subscription = cx.observe_global::<Language>(|this, cx| {
            this.table_state.update(cx, |table, cx| {
                table.refresh(cx);
            });
            cx.notify();
        });

        let mut this = Self {
            editor: None,
            focus_handle,
            table_state,
            algorithm: CompressionAlgorithm::default(),
            is_scanning: false,
            is_decompressing: false,
            rows: Arc::default(),
            results_id: 0,
            next_results_id: 1,
            is_truncated: false,
            truncation_notice_dismissed: false,
            scan_max_results: MAX_COMPRESSION_RESULTS,
            selected_index: None,
            has_scanned: false,
            scan_task: None,
            scan_cancel: None,
            decompress_task: None,
            decompress_cancel: None,
            sort_column: None,
            scan_generation: 0,
            decompress_generation: 0,
            scan_signature: None,
            cached_states: CompressionStateCache::new(MAX_CACHED_STATES),
            is_panel_active: false,
            orientation: crate::core::panel_layout::PanelOrientation::Vertical,
            _table_subscription: Some(table_subscription),
            _editor_subscription: None,
            _hex_case_subscription: hex_case_subscription,
            _language_subscription: language_subscription,
        };

        this.set_editor(editor, cx);
        this
    }

    pub(super) fn is_scanning(&self) -> bool {
        self.is_scanning
    }

    pub(super) fn is_decompressing(&self) -> bool {
        self.is_decompressing
    }

    pub fn set_panel_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.is_panel_active == active {
            return;
        }
        self.is_panel_active = active;
        if active {
            cx.notify();
        }
    }

    pub fn set_orientation(&mut self, orientation: crate::core::panel_layout::PanelOrientation, cx: &mut Context<Self>) {
        if self.orientation != orientation {
            self.orientation = orientation;
            cx.notify();
        }
    }

    /// Selects the active compression algorithm before scanning, preserving per-(editor, algorithm) cached results.
    pub fn set_algorithm(&mut self, algorithm: CompressionAlgorithm, cx: &mut Context<Self>) {
        if !algorithm.supports_scan() || self.algorithm == algorithm || self.is_scanning || self.is_decompressing {
            return;
        }
        self.cache_current_state();
        self.algorithm = algorithm;
        self.invalidate_scan();

        let restored = self
            .editor
            .as_ref()
            .map(Entity::entity_id)
            .is_some_and(|editor_id| self.restore_cached_state(editor_id, algorithm, cx));
        if !restored {
            self.sync_table_state(cx);
        }
        cx.notify();
    }

    /// Rebinds the panel to `editor`, caching previous scanned results per `(editor, algorithm)` pair.
    pub fn set_editor(&mut self, editor: Option<Entity<Editor>>, cx: &mut Context<Self>) {
        let current_editor_id = self.editor.as_ref().map(Entity::entity_id);
        let next_editor_id = editor.as_ref().map(Entity::entity_id);
        if current_editor_id == next_editor_id {
            return;
        }

        self.cache_current_state();
        self._editor_subscription = None;
        self.invalidate_scan();
        self.editor = editor.clone();
        self.scan_signature = self.current_signature(cx);

        if let Some(ed) = &editor {
            self._editor_subscription = Some(cx.observe(ed, |this, _, cx| {
                this.invalidate_if_content_changed(cx);
            }));
        }

        let algorithm = self.algorithm;
        let restored = next_editor_id.is_some_and(|editor_id| self.restore_cached_state(editor_id, algorithm, cx));
        if !restored {
            self.sync_table_state(cx);
        }
        cx.notify();
    }

    fn alloc_results_id(&mut self) -> u64 {
        let id = self.next_results_id;
        self.next_results_id = self.next_results_id.wrapping_add(1).max(1);
        id
    }

    fn cache_current_state(&mut self) {
        if !self.has_scanned {
            return;
        }
        let Some(editor) = &self.editor else {
            return;
        };

        self.cached_states.insert(
            (editor.entity_id(), self.algorithm),
            CachedCompressionState {
                results_id: self.results_id,
                rows: std::mem::take(&mut self.rows),
                is_truncated: self.is_truncated,
                truncation_notice_dismissed: self.truncation_notice_dismissed,
                scan_max_results: self.scan_max_results,
                selected_index: self.selected_index,
                scan_signature: self.scan_signature,
            },
        );
    }

    fn restore_cached_state(&mut self, editor_id: EntityId, algorithm: CompressionAlgorithm, cx: &mut Context<Self>) -> bool {
        let Some(cached) = self.cached_states.take((editor_id, algorithm)) else {
            return false;
        };

        if cached.scan_signature != self.scan_signature {
            discard_in_background(cached.rows);
            return false;
        }

        self.results_id = cached.results_id;
        self.rows = cached.rows;
        self.is_truncated = cached.is_truncated;
        self.truncation_notice_dismissed = cached.truncation_notice_dismissed;
        self.scan_max_results = cached.scan_max_results;
        self.selected_index = cached.selected_index;
        self.has_scanned = true;
        self.sync_table_state(cx);
        true
    }

    fn current_signature(&self, cx: &App) -> Option<ScanSignature> {
        let editor = self.editor.as_ref()?.read(cx);
        let document = editor.document.read().expect("document read lock");
        Some(ScanSignature {
            content_state: document.history().state_id(),
            byte_len: document.buffer().len(),
        })
    }

    fn invalidate_if_content_changed(&mut self, cx: &mut Context<Self>) {
        let signature = self.current_signature(cx);
        if signature == self.scan_signature {
            return;
        }
        self.invalidate_scan();
        if let Some(editor_id) = self.editor.as_ref().map(Entity::entity_id) {
            self.cached_states.remove_for_editor(editor_id);
        }
        self.scan_signature = signature;
        self.sync_table_state(cx);
        if self.is_panel_active {
            cx.notify();
        }
    }

    fn invalidate_scan(&mut self) {
        self.scan_generation = self.scan_generation.wrapping_add(1);
        if let Some(cancel) = self.scan_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.scan_task = None;
        self.is_scanning = false;

        self.decompress_generation = self.decompress_generation.wrapping_add(1);
        if let Some(cancel) = self.decompress_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.decompress_task = None;
        self.is_decompressing = false;

        self.results_id = self.alloc_results_id();
        let old_rows = std::mem::take(&mut self.rows);
        if !old_rows.is_empty() {
            discard_in_background(old_rows);
        }
        self.is_truncated = false;
        self.truncation_notice_dismissed = false;
        self.selected_index = None;
        self.has_scanned = false;
    }

    fn reset_results(&mut self, cx: &mut Context<Self>) {
        self.invalidate_scan();
        if let Some(editor_id) = self.editor.as_ref().map(Entity::entity_id) {
            self.cached_states.remove((editor_id, self.algorithm));
        }
        self.sync_table_state(cx);
        cx.notify();
    }

    /// Scans the active document on a background thread via [`crate::service::CompressionService`].
    pub fn trigger_scan(&mut self, cx: &mut Context<Self>) {
        self.invalidate_scan();
        self.sync_table_state(cx);
        let generation = self.scan_generation;
        let algorithm = self.algorithm;
        self.scan_signature = self.current_signature(cx);

        let Some(editor_entity) = &self.editor else {
            cx.notify();
            return;
        };

        let (buffer_data, segment_ranges) = {
            let editor = editor_entity.read(cx);
            let document = editor.document.read().expect("document read lock");
            (document.buffer().clone(), document.address_map.segment_ranges())
        };

        let cancel = Arc::new(AtomicBool::new(false));
        self.scan_cancel = Some(Arc::clone(&cancel));
        self.is_scanning = true;
        let configured_limit = crate::settings::ScanLimitsSettings::compression_max_results_from(cx);
        let effective_limit = if configured_limit == 0 { usize::MAX } else { configured_limit };
        self.scan_max_results = configured_limit;

        let service = AppState::global(cx).compression_service.clone();
        let bg_task = service.scan_document_with(
            algorithm,
            buffer_data,
            segment_ranges,
            effective_limit,
            cancel,
            |scan| {
                if scan.cancelled {
                    return (Arc::default(), false, true);
                }
                let rows = build_compression_rows(&scan.matches);
                (rows, scan.is_truncated, false)
            },
            cx,
        );

        let task = cx.spawn(async move |this, cx| {
            let (rows, is_truncated, cancelled) = bg_task.await;

            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| {
                    if this.scan_generation != generation {
                        discard_in_background(rows);
                        return;
                    }

                    this.scan_task = None;
                    this.scan_cancel = None;
                    this.is_scanning = false;
                    if cancelled {
                        discard_in_background(rows);
                        cx.notify();
                        return;
                    }

                    this.is_truncated = is_truncated;
                    this.results_id = this.alloc_results_id();
                    this.rows = rows;
                    this.has_scanned = true;
                    this.sync_table_state(cx);
                    cx.notify();
                });
            } else {
                discard_in_background(rows);
            }
        });

        self.scan_task = Some(task);
        cx.notify();
    }

    /// Decompresses the currently selected compressed stream result on a background thread and emits
    /// [`CompressionPanelEvent::OpenDecompressedDocument`].
    pub fn decompress_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.selected_index {
            self.decompress_index(index, window, cx);
        }
    }

    fn decompress_index(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_scanning || self.is_decompressing {
            return;
        }
        let Some(editor_entity) = self.editor.clone() else {
            return;
        };
        let Some(row) = self.rows.get(index) else {
            return;
        };
        let algorithm = row.algorithm;
        let offset = row.offset;
        let compressed_len = row.compressed_len;
        let expected_decompressed_len = row.decompressed_len;

        let (buffer_data, source_path, address) = {
            let editor = editor_entity.read(cx);
            let document = editor.document.read().expect("document read lock");
            (
                document.buffer().clone(),
                document.path().to_path_buf(),
                document.address_map.offset_to_address(offset),
            )
        };

        self.decompress_generation = self.decompress_generation.wrapping_add(1);
        let generation = self.decompress_generation;
        let cancel = Arc::new(AtomicBool::new(false));
        self.decompress_cancel = Some(Arc::clone(&cancel));
        self.is_decompressing = true;

        let service = AppState::global(cx).compression_service.clone();
        let bg_task = service.decompress_stream(algorithm, buffer_data, offset, compressed_len, Some(expected_decompressed_len), cancel, cx);

        let task = cx.spawn_in(window, async move |this, window| {
            let result = bg_task.await;
            let _ = window.update(|window, cx| {
                if let Some(this) = this.upgrade() {
                    this.update(cx, |this, cx| {
                        if this.decompress_generation != generation {
                            if let Ok(buffer) = result {
                                discard_in_background(buffer);
                            }
                            return;
                        }
                        this.decompress_task = None;
                        this.decompress_cancel = None;
                        this.is_decompressing = false;
                        match result {
                            Ok(buffer) => {
                                cx.emit(CompressionPanelEvent::OpenDecompressedDocument {
                                    algorithm,
                                    source_path,
                                    address,
                                    buffer,
                                });
                            }
                            Err(CompressionError::Cancelled { .. }) => {}
                            Err(err) => {
                                let detail = crate::ui::i18n::errors::format_compression_error(&err);
                                window.push_notification(
                                    Notification::error(t!("panel.compression.decompress_error", algo = algorithm.tag(), detail = detail).into_owned()),
                                    cx,
                                );
                            }
                        }
                        cx.notify();
                    });
                }
            });
        });

        self.decompress_task = Some(task);
        cx.notify();
    }

    pub fn cancel_decompress(&mut self, cx: &mut Context<Self>) {
        if !self.is_decompressing {
            return;
        }
        self.decompress_generation = self.decompress_generation.wrapping_add(1);
        if let Some(cancel) = self.decompress_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.decompress_task = None;
        self.is_decompressing = false;
        cx.notify();
    }

    pub(super) fn on_table_sorted(&mut self, results_id: u64, sort_col: Option<(usize, ColumnSort)>, selected_row: Option<usize>, cx: &mut Context<Self>) {
        if !should_apply_table_sort(results_id, self.results_id) {
            return;
        }
        self.sort_column = sort_col;
        self.table_state.update(cx, |table, cx| {
            if let Some(row_ix) = selected_row {
                if table.selected_row() != Some(row_ix) {
                    table.set_selected_row(row_ix, cx);
                    table.scroll_to_row(row_ix, cx);
                }
            } else {
                table.clear_selection(cx);
            }
        });
        cx.notify();
    }

    fn sorted_indices(&self) -> Vec<usize> {
        let mut indices: Vec<usize> = (0..self.rows.len()).collect();
        if self.sort_column.is_some_and(|(_, sort)| sort != ColumnSort::Default) {
            sort_compression_indices(&self.rows, &mut indices, self.sort_column);
        }
        indices
    }

    fn resolve_visible_row_index(&self, row_ix: usize, cx: &App) -> Option<usize> {
        self.table_state.read(cx).delegate().visible_indices().get(row_ix).copied()
    }

    /// Cancels an active stream scan without resetting cached signature state.
    pub fn cancel_scan(&mut self, cx: &mut Context<Self>) {
        if !self.is_scanning {
            return;
        }
        self.scan_generation = self.scan_generation.wrapping_add(1);
        if let Some(cancel) = self.scan_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.scan_task = None;
        self.is_scanning = false;
        cx.notify();
    }

    fn sync_table_state(&mut self, cx: &mut Context<Self>) {
        let visible_indices = self.sorted_indices();
        if let Some(index) = self.selected_index {
            if !visible_indices.contains(&index) {
                self.selected_index = visible_indices.first().copied();
            }
        } else {
            self.selected_index = visible_indices.first().copied();
        }

        let row_ix = self.selected_index.and_then(|idx| visible_indices.iter().position(|&i| i == idx));
        let results_id = self.results_id;
        let rows = Arc::clone(&self.rows);
        let editor = self.editor.clone();
        let sort_column = self.sort_column;
        let selected_index = self.selected_index;

        self.table_state.update(cx, |table, cx| {
            table
                .delegate_mut()
                .sync_state(results_id, rows, visible_indices, sort_column, editor, selected_index);
            table.refresh(cx);
            if let Some(row_ix) = row_ix {
                table.set_selected_row(row_ix, cx);
                table.scroll_to_row(row_ix, cx);
            } else {
                table.clear_selection(cx);
            }
        });
    }

    fn select_item_at_row(&mut self, index: usize, known_row_ix: Option<usize>, from_table_selection: bool, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get(index) {
            let selection_changed = self.selected_index != Some(index);
            self.selected_index = Some(index);
            let offset = row.offset;
            let len = row.compressed_len;

            self.table_state.update(cx, |table, cx| {
                let delegate = table.delegate_mut();
                delegate.set_selected_index(Some(index));
                if !from_table_selection {
                    let row_ix = known_row_ix
                        .filter(|&row| delegate.visible_indices().get(row) == Some(&index))
                        .or_else(|| delegate.visible_indices().iter().position(|&i| i == index));
                    if let Some(row_ix) = row_ix
                        && table.selected_row() != Some(row_ix)
                    {
                        table.set_selected_row(row_ix, cx);
                        table.scroll_to_row(row_ix, cx);
                    }
                }
            });

            if let Some(ed) = &self.editor {
                ed.update(cx, |editor, cx| {
                    let prev_cursor = editor.cursor.offset;
                    let prev_selection = editor.selection_range();
                    if len > 0 {
                        editor.set_selection_range(offset..offset.saturating_add(len));
                    } else {
                        editor.set_cursor_offset(offset);
                    }
                    if editor.cursor.offset != prev_cursor || editor.selection_range() != prev_selection {
                        cx.notify();
                    }
                });
            }
            cx.emit(CompressionPanelEvent::NavigateTo { offset, len });
            if selection_changed {
                cx.notify();
            }
        } else if !from_table_selection {
            cx.notify();
        }
    }

    fn copy_address(&mut self, action: &CopyAddress, window: &mut Window, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(action.value.clone()));
        window.push_notification(Notification::info(t!("panel.common.copied_address", addr = &action.value).into_owned()), cx);
    }

    fn copy_preview(&mut self, action: &CopyPreview, window: &mut Window, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(action.value.clone()));
        window.push_notification(Notification::info(t!("panel.compression.copied_preview").into_owned()), cx);
    }

    fn decompress_entry(&mut self, action: &DecompressEntry, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_scanning || self.is_decompressing {
            return;
        }
        let Some(row) = self.rows.get(action.index) else {
            return;
        };
        if row.offset != action.offset || row.compressed_len != action.compressed_len || row.algorithm != action.algorithm {
            return;
        }
        self.select_item_at_row(action.index, None, false, cx);
        self.decompress_index(action.index, window, cx);
    }

    fn confirm_select(&mut self, _: &ConfirmSelect, _window: &mut Window, cx: &mut Context<Self>) {
        let target = {
            let table = self.table_state.read(cx);
            let visible_indices = table.delegate().visible_indices();
            self.selected_index
                .and_then(|index| visible_indices.iter().position(|&i| i == index).map(|row| (index, row)))
                .or_else(|| visible_indices.first().copied().map(|index| (index, 0)))
        };
        if let Some((index, row_ix)) = target {
            self.select_item_at_row(index, Some(row_ix), false, cx);
        }
        cx.emit(CompressionPanelEvent::FocusEditor);
    }

    fn dismiss_table(&mut self, _: &DismissTable, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(CompressionPanelEvent::FocusEditor);
    }

    fn clear_results(&mut self, _: &ClearResults, _: &mut Window, cx: &mut Context<Self>) {
        self.reset_results(cx);
    }

    fn render_algorithm_selector(&self, theme: &gpui_kit::component::Theme, controls_disabled: bool, is_horizontal: bool, cx: &mut Context<Self>) -> Div {
        let pills = h_flex()
            .p_0p5()
            .rounded_md()
            .bg(theme.muted)
            .items_center()
            .gap_0p5()
            .children(CompressionAlgorithm::SCANNABLE.into_iter().map(|algo| {
                let is_active = self.algorithm == algo;
                let pill_id = match algo {
                    CompressionAlgorithm::Zlib => "seg_algo_zlib",
                    CompressionAlgorithm::Gzip => "seg_algo_gzip",
                    CompressionAlgorithm::RawDeflate => "seg_algo_deflate",
                    CompressionAlgorithm::Zstd => "seg_algo_zstd",
                    CompressionAlgorithm::Base64 => "seg_algo_base64",
                };
                let tooltip_text = compression_algorithm_description(algo);
                div()
                    .id(pill_id)
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .text_xs()
                    .whitespace_nowrap()
                    .when(!controls_disabled, |el| el.cursor_pointer())
                    .when(controls_disabled, |el| el.opacity(0.5))
                    .when(is_active, |el| el.bg(theme.background).text_color(theme.foreground).font_semibold().shadow_xs())
                    .when(!is_active, |el| {
                        el.text_color(theme.muted_foreground)
                            .when(!controls_disabled, |s| s.hover(|h| h.text_color(theme.foreground)))
                    })
                    .tooltip(move |_window, cx| cx.new(|_| Tooltip::new(tooltip_text.clone())).into())
                    .child(algo.label())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.set_algorithm(algo, cx);
                        }),
                    )
            }));

        h_flex()
            .when(!is_horizontal, |el| el.w_full().flex_wrap().justify_between())
            .items_center()
            .gap_2()
            .child(
                div()
                    .text_xs()
                    .font_medium()
                    .whitespace_nowrap()
                    .text_color(theme.muted_foreground)
                    .child(t!("panel.compression.algorithm_label").into_owned()),
            )
            .child(pills)
    }
}

impl Render for CompressionPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let is_table_focused = self.table_state.read(cx).focus_handle(cx).is_focused(window);
        let is_focused = self.focus_handle.contains_focused(window, cx) || is_table_focused;
        let has_editor = self.editor.is_some();
        let controls_disabled = self.is_scanning || self.is_decompressing;
        let can_decompress_selected = has_editor && self.selected_index.is_some() && !controls_disabled;

        let badge = if self.is_scanning {
            Some(crate::ui::panels::panel_badge(t!("panel.common.scanning").into_owned(), &theme).into_any_element())
        } else if self.has_scanned {
            let text = if self.is_truncated {
                format!("{}+", self.scan_max_results)
            } else {
                let total = self.rows.len();
                if total == 1 {
                    t!("panel.compression.stream_one", count = total).into_owned()
                } else {
                    t!("panel.compression.stream_other", count = total).into_owned()
                }
            };
            Some(crate::ui::panels::panel_badge(text, &theme).into_any_element())
        } else {
            None
        };

        let actions = Button::new("clear-compression")
            .ghost()
            .icon(IconName::Eraser)
            .with_size(Size::XSmall)
            .tooltip(t!("panel.common.clear_results").into_owned())
            .disabled(!self.has_scanned && !self.is_scanning)
            .on_click(cx.listener(|this, _, _window, cx| {
                this.reset_results(cx);
            }));
        let is_horizontal = self.orientation == crate::core::panel_layout::PanelOrientation::Horizontal;

        let scan_button = if self.is_scanning {
            Button::new("cancel-compression-scan")
                .label(t!("panel.common.cancel_scan").into_owned())
                .danger()
                .with_size(Size::Small)
                .when(!is_horizontal, |b| b.w_full())
                .tooltip(t!("panel.compression.cancel_scan_tooltip", algo = self.algorithm.tag()).into_owned())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.cancel_scan(cx);
                }))
        } else {
            Button::new("search-compression")
                .label(t!("panel.common.scan_btn").into_owned())
                .icon(IconName::Search)
                .primary()
                .with_size(Size::Small)
                .when(!is_horizontal, |b| b.w_full())
                .tooltip(t!("panel.compression.search_tooltip", algo = self.algorithm.tag()).into_owned())
                .disabled(!has_editor || self.is_decompressing)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.trigger_scan(cx);
                }))
        };

        let show_footer = !self.is_scanning && !self.rows.is_empty();
        let algo_selector = self.render_algorithm_selector(&theme, controls_disabled, is_horizontal, cx);
        let (header_opt, scan_controls): (Option<AnyElement>, AnyElement) = if is_horizontal {
            let bar = h_flex()
                .id("compression-horizontal-toolbar")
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
                .child(div().flex_shrink_0().child(algo_selector))
                .child(div().flex_shrink_0().child(scan_button))
                .when(show_footer, |el| {
                    let action_btn = if self.is_decompressing {
                        Button::new("cancel-compression-decompress")
                            .label(t!("common.cancel").into_owned())
                            .icon(IconName::Close)
                            .danger()
                            .with_size(Size::XSmall)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cancel_decompress(cx);
                            }))
                    } else {
                        Button::new("open-decompressed-stream")
                            .label(t!("panel.compression.open_decompressed_btn").into_owned())
                            .icon(IconName::ExternalLink)
                            .outline()
                            .with_size(Size::XSmall)
                            .tooltip(t!("panel.compression.open_decompressed_tooltip").into_owned())
                            .disabled(!can_decompress_selected)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.decompress_selected(window, cx);
                            }))
                    };
                    el.child(div().w_px().h_4().mx_0p5().flex_shrink_0().bg(theme.border))
                        .child(div().flex_shrink_0().child(action_btn))
                })
                .child(div().flex_1())
                .when_some(badge, |el, b| el.child(div().flex_shrink_0().child(b)))
                .child(div().flex_shrink_0().child(actions))
                .context_menu(|menu, _, cx| crate::ui::panels::build_panel_dock_context_menu(menu, crate::core::panel_layout::PanelId::Compression, cx))
                .into_any_element();
            (None, bar)
        } else {
            let header = crate::ui::panels::panel_header_for(
                crate::core::panel_layout::PanelId::Compression,
                t!("panel.compression.header").into_owned(),
                is_focused,
                &theme,
                badge,
                Some(actions.into_any_element()),
            );
            let controls = v_flex()
                .p_2()
                .gap_2()
                .border_b_1()
                .border_color(theme.border)
                .child(algo_selector)
                .child(div().w_full().min_w_0().child(scan_button))
                .into_any_element();
            (Some(header), controls)
        };

        let truncation_notice = (self.has_scanned && !self.is_scanning && self.is_truncated && !self.truncation_notice_dismissed).then(|| {
            let settings_btn = crate::ui::panels::panel_banner_settings_button(
                "compression-truncation-settings",
                t!("panel.common.open_limit_settings_tooltip").into_owned(),
                cx.listener(|_, _, _, cx| {
                    cx.emit(CompressionPanelEvent::OpenSettings(
                        crate::ui::views::settings_view::SettingsTarget::CompressionMaxResults,
                    ));
                }),
            )
            .into_any_element();
            let close_btn = crate::ui::panels::panel_banner_close_button(
                "dismiss-compression-truncation-notice",
                cx.listener(|this, _, _, cx| {
                    this.truncation_notice_dismissed = true;
                    cx.notify();
                }),
            )
            .into_any_element();
            crate::ui::panels::panel_warning_banner(
                t!("panel.compression.truncated_notice", max = self.scan_max_results).into_owned(),
                &theme,
                Some(settings_btn),
                Some(close_btn),
            )
        });

        let body = if !has_editor {
            crate::ui::panels::panel_empty_state_for(
                self.orientation,
                IconName::PackageSearch,
                t!("panel.common.no_active_file").into_owned(),
                Some(t!("panel.compression.no_active_file_desc").into_owned()),
                None,
                &theme,
            )
            .into_any_element()
        } else if self.is_scanning {
            let cancel_btn = Button::new("empty-cancel-compression-scan")
                .label(t!("panel.common.cancel_scan").into_owned())
                .ghost()
                .with_size(Size::Small)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.cancel_scan(cx);
                }));
            crate::ui::panels::panel_empty_state_for(
                self.orientation,
                IconName::LoaderCircle,
                t!("panel.compression.scanning_title", algo = self.algorithm.label()).into_owned(),
                Some(compression_algorithm_scanning_hint(self.algorithm)),
                Some(cancel_btn.into_any_element()),
                &theme,
            )
            .into_any_element()
        } else if self.rows.is_empty() {
            if self.has_scanned {
                crate::ui::panels::panel_empty_state_for(
                    self.orientation,
                    IconName::PackageSearch,
                    t!("panel.compression.not_found_title", algo = self.algorithm.label()).into_owned(),
                    Some(t!("panel.compression.not_found_desc", algo = self.algorithm.tag()).into_owned()),
                    None,
                    &theme,
                )
                .into_any_element()
            } else {
                crate::ui::panels::panel_empty_state_for(
                    self.orientation,
                    IconName::PackageSearch,
                    t!("panel.common.ready_to_scan").into_owned(),
                    Some(t!("panel.compression.ready_desc", algo = self.algorithm.tag()).into_owned()),
                    None,
                    &theme,
                )
                .into_any_element()
            }
        } else {
            div()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .child(DataTable::new(&self.table_state).bordered(false))
                .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        this.dismiss_table(&DismissTable, window, cx);
                        cx.stop_propagation();
                    }
                }))
                .into_any_element()
        };

        crate::ui::panels::panel_container(is_focused, &theme)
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
            .on_action(cx.listener(Self::confirm_select))
            .on_action(cx.listener(Self::dismiss_table))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.dismiss_table(&DismissTable, window, cx);
            }))
            .on_action(cx.listener(Self::copy_address))
            .on_action(cx.listener(Self::copy_preview))
            .on_action(cx.listener(Self::decompress_entry))
            .on_action(cx.listener(Self::clear_results))
            .children(header_opt)
            .child(scan_controls)
            .children(truncation_notice)
            .child(body)
            .when(show_footer && !is_horizontal, |this| {
                let footer = h_flex()
                    .p_2()
                    .gap_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .bg(theme.sidebar)
                    .items_center()
                    .child(div().flex_1().min_w_0().child(if self.is_decompressing {
                        Button::new("cancel-compression-decompress")
                            .label(t!("common.cancel").into_owned())
                            .icon(IconName::Close)
                            .danger()
                            .with_size(Size::Small)
                            .w_full()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cancel_decompress(cx);
                            }))
                    } else {
                        Button::new("open-decompressed-stream")
                            .label(t!("panel.compression.open_decompressed_btn").into_owned())
                            .icon(IconName::ExternalLink)
                            .primary()
                            .with_size(Size::Small)
                            .w_full()
                            .tooltip(t!("panel.compression.open_decompressed_tooltip").into_owned())
                            .disabled(!can_decompress_selected)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.decompress_selected(window, cx);
                            }))
                    }));
                this.child(footer)
            })
    }
}

impl Focusable for CompressionPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
