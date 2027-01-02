//! YARA sidebar panel for managing rule sources/toggles, executing scans, and jumping to matches.

pub mod model;
#[cfg(test)]
mod tests;

use self::model::{
    CachedYaraState, MAX_CACHED_STATES, RESULT_PAGE_STEP, ResultRowItem, RuleTreeCacheKey, RuleTreeViewCache, ScanSignature, YaraDismissedBanners,
    YaraStateCache, build_visible_result_rows, format_elapsed, format_yara_address, should_cache_yara_state, should_show_stale_banner, step_selection,
    step_selection_by, sync_stale_dismissal,
};
use crate::app_state::AppState;
use crate::core::dealloc::discard_in_background;
use crate::core::editor::Editor;
use crate::core::format::HexCase;
use crate::core::yara::{
    FolderToggleState, YaraCompileDiagnostic, YaraDiagnosticSeverity, YaraResultSort, YaraRuleNode, YaraScanResult, YaraScanScope, YaraSettings,
    collect_enabled_files, format_yara_cache_size,
};
use crate::service::YaraRegistry;
use crate::service::yara_service::{YaraScanPhase, YaraScanProgress};
use crate::settings::appearance::Appearance;
use crate::settings::language::Language;
use crate::ui::icon::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{self, Input, InputState};
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::scroll::{ScrollableElement, ScrollbarHandle};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Disableable, Icon, Sizable, Size, StyledExt as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

actions!(
    yara_panel,
    [Dismiss, MoveUp, MoveDown, MoveTop, MoveBottom, PageUp, PageDown, ConfirmSelect, ToggleExpand]
);

const CONTEXT: &str = "YaraPanel";
const RESULT_ROW_HEIGHT: Pixels = px(24.0);

/// Registers keybindings for the YARA sidebar panel.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", Dismiss, Some("YaraPanel && !Input")),
        KeyBinding::new("up", MoveUp, Some("YaraPanel && !Input")),
        KeyBinding::new("down", MoveDown, Some("YaraPanel && !Input")),
        KeyBinding::new("k", MoveUp, Some("YaraPanel && !Input")),
        KeyBinding::new("j", MoveDown, Some("YaraPanel && !Input")),
        KeyBinding::new("home", MoveTop, Some("YaraPanel && !Input")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-home", MoveTop, Some("YaraPanel && !Input")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-home", MoveTop, Some("YaraPanel && !Input")),
        KeyBinding::new("end", MoveBottom, Some("YaraPanel && !Input")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-end", MoveBottom, Some("YaraPanel && !Input")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-end", MoveBottom, Some("YaraPanel && !Input")),
        KeyBinding::new("pageup", PageUp, Some("YaraPanel && !Input")),
        KeyBinding::new("pagedown", PageDown, Some("YaraPanel && !Input")),
        KeyBinding::new("enter", ConfirmSelect, Some("YaraPanel && !Input")),
        KeyBinding::new("space", ToggleExpand, Some("YaraPanel && !Input")),
    ]);
}

/// Events emitted by [`YaraPanel`] to coordinate editor navigation and settings access.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum YaraPanelEvent {
    NavigateTo { offset: usize, len: usize },
    FocusEditor,
    OpenSettings(Option<crate::ui::views::settings_view::SettingsTarget>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ScanScopeMode {
    Full,
    Selection,
}

/// Resolves the effective scan scope without discarding the user's preferred `Selection` mode
/// when the editor temporarily has no active selection.
pub(super) fn effective_scan_scope(preferred: ScanScopeMode, has_selection: bool) -> ScanScopeMode {
    if preferred == ScanScopeMode::Selection && has_selection {
        ScanScopeMode::Selection
    } else {
        ScanScopeMode::Full
    }
}

/// Sidebar panel for configuring active YARA rules, running scans, and jumping to match locations.
pub struct YaraPanel {
    editor: Option<Entity<Editor>>,
    focus_handle: FocusHandle,
    rule_filter_input: Entity<InputState>,
    result_filter_input: Entity<InputState>,
    rules_section_expanded: bool,
    expanded_folders: HashSet<PathBuf>,
    expanded_folders_version: u64,
    rule_tree_cache: RuleTreeViewCache,
    diagnostics_expanded: bool,
    scope_mode: ScanScopeMode,
    sort_mode: YaraResultSort,
    // Active scan state
    is_scanning: bool,
    scan_task: Option<Task<()>>,
    scan_progress_task: Option<Task<()>>,
    scan_cancel: Option<Arc<AtomicBool>>,
    scan_progress: Arc<YaraScanProgress>,
    scan_generation: usize,
    // Rule discovery state
    discover_task: Option<Task<()>>,
    discover_generation: usize,
    last_rule_sources: Vec<PathBuf>,
    has_loaded_rules_once: bool,
    // Current editor results
    result: Option<Arc<YaraScanResult>>,
    scan_signature: Option<ScanSignature>,
    last_observed_editor_sig: Option<ScanSignature>,
    has_scanned: bool,
    expanded_rules: HashSet<usize>,
    expanded_patterns: HashSet<(usize, usize)>,
    selected_row: Option<usize>,
    results_scroll_handle: UniformListScrollHandle,
    cached_result_rows: Vec<ResultRowItem>,
    result_rows_dirty: bool,
    cached_states: YaraStateCache,
    // Diagnostics indexed by canonical path from the latest scan
    diagnostics_by_path: HashMap<PathBuf, Vec<YaraCompileDiagnostic>>,
    dismissed_banners: YaraDismissedBanners,
    is_panel_active: bool,
    orientation: crate::core::panel_layout::PanelOrientation,
    _editor_subscription: Option<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl Drop for YaraPanel {
    fn drop(&mut self) {
        if let Some(cancel) = self.scan_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

impl EventEmitter<YaraPanelEvent> for YaraPanel {}

impl YaraPanel {
    /// Creates a new [`YaraPanel`] optionally bound to an initial [`Editor`].
    pub fn new(editor: Option<Entity<Editor>>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let rule_filter_input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("panel.yara.rule_filter_placeholder").into_owned()));
        let result_filter_input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("panel.yara.result_filter_placeholder").into_owned()));

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(&rule_filter_input, window, |_, _, event: &input::InputEvent, _, cx| {
            if matches!(event, input::InputEvent::Change) {
                cx.notify();
            }
        }));
        subscriptions.push(cx.subscribe_in(&result_filter_input, window, |this, _, event: &input::InputEvent, _, cx| {
            if matches!(event, input::InputEvent::Change) {
                this.selected_row = None;
                this.invalidate_result_rows();
                this.set_results_scroll_offset(point(px(0.), px(0.)));
                cx.notify();
            }
        }));
        subscriptions.push(cx.observe_global::<YaraRegistry>(|this, cx| {
            if this.is_panel_active {
                cx.notify();
            }
        }));
        subscriptions.push(cx.observe_global::<YaraSettings>(|this, cx| {
            let sources = cx.try_global::<YaraSettings>().map(|s| s.rule_sources.clone()).unwrap_or_default();
            if sources != this.last_rule_sources {
                this.last_rule_sources = sources;
                if this.has_loaded_rules_once || this.is_panel_active {
                    this.refresh_rule_tree(cx);
                }
            } else if this.is_panel_active {
                cx.notify();
            }
        }));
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
            this.rule_filter_input.update(cx, |input, cx| {
                input.set_placeholder(t!("panel.yara.rule_filter_placeholder").into_owned(), window, cx);
            });
            this.result_filter_input.update(cx, |input, cx| {
                input.set_placeholder(t!("panel.yara.result_filter_placeholder").into_owned(), window, cx);
            });
            cx.notify();
        }));

        let initial_sources = cx.try_global::<YaraSettings>().map(|s| s.rule_sources.clone()).unwrap_or_default();

        let mut panel = Self {
            editor: None,
            focus_handle,
            rule_filter_input,
            result_filter_input,
            rules_section_expanded: true,
            expanded_folders: HashSet::new(),
            expanded_folders_version: 0,
            rule_tree_cache: RuleTreeViewCache::default(),
            diagnostics_expanded: false,
            scope_mode: ScanScopeMode::Full,
            sort_mode: YaraResultSort::default(),
            is_scanning: false,
            scan_task: None,
            scan_progress_task: None,
            scan_cancel: None,
            scan_progress: Arc::new(YaraScanProgress::default()),
            scan_generation: 0,
            discover_task: None,
            discover_generation: 0,
            last_rule_sources: initial_sources,
            has_loaded_rules_once: false,
            result: None,
            scan_signature: None,
            last_observed_editor_sig: None,
            has_scanned: false,
            expanded_rules: HashSet::new(),
            expanded_patterns: HashSet::new(),
            selected_row: None,
            results_scroll_handle: UniformListScrollHandle::new(),
            cached_result_rows: Vec::new(),
            result_rows_dirty: true,
            cached_states: YaraStateCache::new(MAX_CACHED_STATES),
            diagnostics_by_path: HashMap::new(),
            dismissed_banners: YaraDismissedBanners::default(),
            is_panel_active: false,
            orientation: crate::core::panel_layout::PanelOrientation::Vertical,
            _editor_subscription: None,
            _subscriptions: subscriptions,
        };
        panel.set_editor(editor, cx);
        panel
    }

    fn bump_expanded_folders_version(&mut self) {
        self.expanded_folders_version = self.expanded_folders_version.wrapping_add(1);
    }

    fn ensure_rule_tree_cache(&mut self, cx: &App) {
        let filter_query = self.rule_filter_input.read(cx).value().to_string();
        if let Some(reg) = cx.try_global::<YaraRegistry>() {
            let key = RuleTreeCacheKey {
                registry_revision: reg.revision,
                expanded_version: self.expanded_folders_version,
                filter_query,
            };
            self.rule_tree_cache.ensure_fresh(key, &reg.rule_tree, &reg.selection, &self.expanded_folders);
        } else {
            let key = RuleTreeCacheKey {
                registry_revision: 0,
                expanded_version: self.expanded_folders_version,
                filter_query,
            };
            let empty_selection = crate::core::yara::YaraRuleSelectionState::default();
            self.rule_tree_cache.ensure_fresh(key, &[], &empty_selection, &self.expanded_folders);
        }
    }

    pub fn set_panel_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.is_panel_active == active {
            return;
        }
        self.is_panel_active = active;
        if active && !self.has_loaded_rules_once {
            self.refresh_rule_tree(cx);
            self.refresh_cache_stats(cx);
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
        let same_editor = match (&self.editor, &editor) {
            (Some(a), Some(b)) => a.entity_id() == b.entity_id(),
            (None, None) => true,
            _ => false,
        };
        if same_editor {
            return;
        }

        // Save current editor state into LRU cache before switching.
        if let Some(prev_editor) = self.editor.take() {
            let prev_id = prev_editor.entity_id();
            self.cancel_scan_silently();
            if should_cache_yara_state(self.has_scanned, self.result.is_some()) {
                let snapshot = CachedYaraState {
                    result: self.result.take(),
                    scan_signature: self.scan_signature.take(),
                    has_scanned: self.has_scanned,
                    expanded_rules: std::mem::take(&mut self.expanded_rules),
                    expanded_patterns: std::mem::take(&mut self.expanded_patterns),
                    selected_row: self.selected_row.take(),
                    scroll_offset: self.results_scroll_offset(),
                    dismissed_banners: std::mem::take(&mut self.dismissed_banners),
                };
                self.cached_states.insert(prev_id, snapshot);
            } else {
                if let Some(res) = self.result.take() {
                    discard_in_background(res);
                }
                self.scan_signature = None;
                self.expanded_rules.clear();
                self.expanded_patterns.clear();
                self.selected_row = None;
                self.dismissed_banners = YaraDismissedBanners::default();
            }
        }

        self.editor = editor.clone();
        self.has_scanned = false;
        self.diagnostics_expanded = false;
        self.dismissed_banners = YaraDismissedBanners::default();
        self.cached_result_rows.clear();
        self.invalidate_result_rows();
        self.rebuild_diagnostics_index();

        if let Some(next_editor) = &editor {
            if let Some(cached) = self.cached_states.take(next_editor.entity_id()) {
                self.result = cached.result;
                self.scan_signature = cached.scan_signature;
                self.has_scanned = cached.has_scanned;
                self.expanded_rules = cached.expanded_rules;
                self.expanded_patterns = cached.expanded_patterns;
                self.selected_row = cached.selected_row;
                self.dismissed_banners = cached.dismissed_banners;
                self.set_results_scroll_offset(cached.scroll_offset);
                self.rebuild_diagnostics_index();
            } else {
                self.set_results_scroll_offset(point(px(0.), px(0.)));
            }
            self.last_observed_editor_sig = self.current_signature(cx);
            self._editor_subscription = Some(cx.observe(next_editor, |this, _, cx| {
                let curr_sig = this.current_signature(cx);
                if curr_sig != this.last_observed_editor_sig {
                    this.last_observed_editor_sig = curr_sig.clone();
                    let is_stale = this.has_scanned
                        && match (&this.scan_signature, &curr_sig) {
                            (Some(prev), Some(curr)) => prev != curr,
                            _ => false,
                        };
                    sync_stale_dismissal(&mut this.dismissed_banners, is_stale);
                    if this.is_panel_active {
                        cx.notify();
                    }
                }
            }));
        } else {
            self.last_observed_editor_sig = None;
            self.set_results_scroll_offset(point(px(0.), px(0.)));
            self._editor_subscription = None;
        }
        cx.notify();
    }

    fn cancel_scan_silently(&mut self) {
        self.scan_generation = self.scan_generation.wrapping_add(1);
        if let Some(cancel) = self.scan_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.scan_task = None;
        self.scan_progress_task = None;
        self.is_scanning = false;
        self.scan_progress.set_phase(YaraScanPhase::Idle, 0, 0);
    }

    fn cancel_scan(&mut self, cx: &mut Context<Self>) {
        self.cancel_scan_silently();
        cx.notify();
    }

    fn rescan(&mut self, cx: &mut Context<Self>) {
        if self.is_scanning {
            return;
        }
        self.start_scan(cx);
    }

    fn refresh_rule_tree(&mut self, cx: &mut Context<Self>) {
        let sources = cx.try_global::<YaraSettings>().map(|s| s.rule_sources.clone()).unwrap_or_default();
        self.last_rule_sources = sources.clone();
        self.has_loaded_rules_once = true;
        self.discover_generation = self.discover_generation.wrapping_add(1);
        let generation = self.discover_generation;

        let service = AppState::global(cx).yara_service.clone();
        YaraRegistry::set_loading(cx, true);

        let bg_task = service.discover_rule_tree(sources, cx);
        let task = cx.spawn(async move |this, cx| {
            let tree = bg_task.await;
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| {
                    if this.discover_generation != generation {
                        return;
                    }
                    this.discover_task = None;
                    // Auto-expand root folders on first discovery when none are expanded yet.
                    if this.expanded_folders.is_empty() {
                        let mut expanded_any = false;
                        for node in &tree {
                            if let YaraRuleNode::Folder { path, .. } = node {
                                expanded_any |= this.expanded_folders.insert(path.clone());
                            }
                        }
                        if expanded_any {
                            this.bump_expanded_folders_version();
                        }
                    }
                    YaraRegistry::set_rule_tree(cx, tree);
                    cx.notify();
                });
            }
        });
        self.discover_task = Some(task);
        cx.notify();
    }

    fn refresh_cache_stats(&self, cx: &mut Context<Self>) {
        let bg_task = AppState::global(cx).yara_service.inspect_cache_stats(cx);
        cx.spawn(async move |_, cx| {
            let stats = bg_task.await;
            cx.update(|cx| {
                YaraRegistry::set_cache_stats(cx, stats);
            });
        })
        .detach();
    }

    fn clear_compile_cache(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let bg_task = AppState::global(cx).yara_service.clear_cache_async(cx);
        cx.spawn_in(window, async move |_, window| {
            let stats = bg_task.await;
            window
                .update(|window, cx| {
                    YaraRegistry::set_cache_stats(cx, stats);
                    window.push_notification(Notification::info(t!("panel.yara.cache_cleared").into_owned()), cx);
                })
                .ok();
        })
        .detach();
    }

    fn prompt_add_source(&mut self, directories: bool, window: &mut Window, cx: &mut Context<Self>) {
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
        let bg_executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |_, window| {
            if let Some(paths) = prompt.await.ok().and_then(|r| r.ok()).flatten() {
                let canonical_paths = bg_executor
                    .spawn(async move { paths.into_iter().map(|path| path.canonicalize().unwrap_or(path)).collect::<Vec<_>>() })
                    .await;
                window
                    .update(|_, cx| {
                        let mut changed = false;
                        cx.update_global::<YaraSettings, _>(|settings, _| {
                            for canonical in canonical_paths {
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

    fn current_scope(&self, cx: &App) -> YaraScanScope {
        if self.scope_mode == ScanScopeMode::Selection
            && let Some(editor) = &self.editor
            && let Some(range) = editor.read(cx).selection_range()
            && !range.is_empty()
        {
            return YaraScanScope::Selection(range);
        }
        YaraScanScope::FullDocument
    }

    fn current_signature(&self, cx: &App) -> Option<ScanSignature> {
        let editor = self.editor.as_ref()?.read(cx);
        let doc = editor.document.read().ok()?;
        Some(ScanSignature {
            content_state: doc.history().state_id(),
            byte_len: doc.len(),
            scope: self.current_scope(cx),
        })
    }

    fn start_scan(&mut self, cx: &mut Context<Self>) {
        if self.is_scanning {
            self.cancel_scan(cx);
            return;
        }
        let Some(editor_entity) = self.editor.clone() else {
            return;
        };
        let enabled_files = cx
            .try_global::<YaraRegistry>()
            .map(|reg| collect_enabled_files(&reg.rule_tree, &reg.selection))
            .unwrap_or_default();
        if enabled_files.is_empty() {
            return;
        }

        let scope = self.current_scope(cx);
        let signature = self.current_signature(cx);
        let (buffer, doc_path) = {
            let ed = editor_entity.read(cx);
            let doc = ed.document.read().expect("document read lock");
            (doc.buffer().clone(), doc.path().to_path_buf())
        };
        let settings = cx.try_global::<YaraSettings>().cloned().unwrap_or_default();

        self.cancel_scan_silently();
        let generation = self.scan_generation;
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(YaraScanProgress::default());
        self.scan_cancel = Some(Arc::clone(&cancel));
        self.scan_progress = Arc::clone(&progress);
        self.is_scanning = true;

        let service = AppState::global(cx).yara_service.clone();
        let bg_task = service.scan_document(enabled_files, buffer, scope, doc_path, settings, cancel, progress, cx);

        let task = cx.spawn(async move |this, cx| {
            let scan_result = bg_task.await;
            let result_arc = Arc::new(scan_result);
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| {
                    if this.scan_generation != generation {
                        discard_in_background(result_arc);
                        return;
                    }
                    this.scan_task = None;
                    this.scan_progress_task = None;
                    this.scan_cancel = None;
                    this.is_scanning = false;
                    if result_arc.cancelled {
                        discard_in_background(result_arc);
                        cx.notify();
                        return;
                    }
                    // Auto-expand rules and their first few patterns when hit count is modest.
                    this.expanded_rules.clear();
                    this.expanded_patterns.clear();
                    if result_arc.rules.len() <= 20 {
                        for (r_idx, rule) in result_arc.rules.iter().enumerate() {
                            this.expanded_rules.insert(r_idx);
                            if rule.patterns.len() <= 5 {
                                for p_idx in 0..rule.patterns.len() {
                                    this.expanded_patterns.insert((r_idx, p_idx));
                                }
                            }
                        }
                    }
                    this.selected_row = None;
                    this.invalidate_result_rows();
                    this.set_results_scroll_offset(point(px(0.), px(0.)));
                    this.scan_signature = signature;
                    this.has_scanned = true;
                    this.dismissed_banners = YaraDismissedBanners::default();
                    if let Some(old) = this.result.replace(result_arc) {
                        discard_in_background(old);
                    }
                    this.rebuild_diagnostics_index();
                    this.refresh_cache_stats(cx);
                    cx.notify();
                });
            } else {
                discard_in_background(result_arc);
            }
        });
        self.scan_task = Some(task);
        let progress_for_poll = Arc::clone(&self.scan_progress);
        let poll_task = cx.spawn(async move |this, cx| {
            let mut last_snapshot = progress_for_poll.snapshot();
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
                let Some(this) = this.upgrade() else {
                    break;
                };
                let current_snapshot = progress_for_poll.snapshot();
                let keep_polling = this.update(cx, |this, cx| {
                    if !this.is_scanning || this.scan_generation != generation {
                        return false;
                    }
                    if current_snapshot != last_snapshot {
                        last_snapshot = current_snapshot;
                        cx.notify();
                    }
                    true
                });
                if !keep_polling {
                    break;
                }
            }
        });
        self.scan_progress_task = Some(poll_task);
        cx.notify();
    }

    fn rebuild_diagnostics_index(&mut self) {
        self.diagnostics_by_path.clear();
        if let Some(result) = &self.result {
            for diag in &result.diagnostics {
                self.diagnostics_by_path.entry(diag.path.clone()).or_default().push(diag.clone());
            }
        }
    }

    fn results_scroll_offset(&self) -> Point<Pixels> {
        ScrollbarHandle::offset(&self.results_scroll_handle)
    }

    fn set_results_scroll_offset(&self, offset: Point<Pixels>) {
        self.results_scroll_handle.0.borrow_mut().deferred_scroll_to_item = None;
        ScrollbarHandle::set_offset(&self.results_scroll_handle, offset);
    }

    fn invalidate_result_rows(&mut self) {
        self.result_rows_dirty = true;
    }

    fn ensure_result_rows(&mut self, cx: &App) {
        if !self.result_rows_dirty {
            return;
        }
        if let Some(result) = &self.result {
            let query = self.result_filter_input.read(cx).value();
            self.cached_result_rows = build_visible_result_rows(result, &query, self.sort_mode, &self.expanded_rules, &self.expanded_patterns);
        } else {
            self.cached_result_rows.clear();
        }
        self.result_rows_dirty = false;
    }

    fn jump_to_match(&mut self, offset: usize, len: usize, focus_editor: bool, cx: &mut Context<Self>) {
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
        cx.emit(YaraPanelEvent::NavigateTo { offset, len });
        if focus_editor {
            cx.emit(YaraPanelEvent::FocusEditor);
        }
    }

    fn activate_row(&mut self, row: ResultRowItem, focus_editor: bool, cx: &mut Context<Self>) {
        match row {
            ResultRowItem::Rule { rule_idx } => {
                if !self.expanded_rules.remove(&rule_idx) {
                    self.expanded_rules.insert(rule_idx);
                }
                self.invalidate_result_rows();
                cx.notify();
            }
            ResultRowItem::Pattern { rule_idx, pattern_idx } => {
                let key = (rule_idx, pattern_idx);
                if !self.expanded_patterns.remove(&key) {
                    self.expanded_patterns.insert(key);
                }
                self.invalidate_result_rows();
                cx.notify();
            }
            ResultRowItem::Match {
                rule_idx,
                pattern_idx,
                match_idx,
            } => {
                let span = self
                    .result
                    .as_ref()
                    .and_then(|r| r.rules.get(rule_idx))
                    .and_then(|r| r.patterns.get(pattern_idx))
                    .and_then(|p| p.matches.get(match_idx))
                    .map(|m| (m.offset, m.len));
                if let Some((offset, len)) = span {
                    self.jump_to_match(offset, len, focus_editor, cx);
                }
            }
            ResultRowItem::Meta { .. } => {}
        }
    }

    fn on_action_dismiss(&mut self, _: &Dismiss, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(YaraPanelEvent::FocusEditor);
    }

    fn select_result_row(&mut self, next: Option<usize>, cx: &mut Context<Self>) {
        let Some(idx) = next else {
            return;
        };
        let changed = self.selected_row != Some(idx);
        self.selected_row = Some(idx);
        self.results_scroll_handle.scroll_to_item(idx, ScrollStrategy::Nearest);
        if changed && let Some(row @ ResultRowItem::Match { .. }) = self.cached_result_rows.get(idx).copied() {
            self.activate_row(row, false, cx);
        }
        cx.notify();
    }

    fn on_action_move(&mut self, down: bool, cx: &mut Context<Self>) {
        self.ensure_result_rows(cx);
        let next = step_selection(self.selected_row, self.cached_result_rows.len(), down);
        self.select_result_row(next, cx);
    }

    fn on_action_page_move(&mut self, down: bool, cx: &mut Context<Self>) {
        self.ensure_result_rows(cx);
        let delta = if down { RESULT_PAGE_STEP as isize } else { -(RESULT_PAGE_STEP as isize) };
        let next = step_selection_by(self.selected_row, self.cached_result_rows.len(), delta);
        self.select_result_row(next, cx);
    }

    fn on_action_move_top(&mut self, _: &MoveTop, _window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_result_rows(cx);
        let next = (!self.cached_result_rows.is_empty()).then_some(0);
        self.select_result_row(next, cx);
    }

    fn on_action_move_bottom(&mut self, _: &MoveBottom, _window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_result_rows(cx);
        let next = self.cached_result_rows.len().checked_sub(1);
        self.select_result_row(next, cx);
    }

    fn on_action_confirm(&mut self, _: &ConfirmSelect, _window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_result_rows(cx);
        if let Some(idx) = self.selected_row
            && let Some(row) = self.cached_result_rows.get(idx).copied()
        {
            if matches!(row, ResultRowItem::Rule { .. } | ResultRowItem::Pattern { .. }) {
                self.results_scroll_handle.scroll_to_item(idx, ScrollStrategy::Nearest);
            }
            self.activate_row(row, true, cx);
        }
    }

    fn on_action_toggle_expand(&mut self, _: &ToggleExpand, _window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_result_rows(cx);
        if let Some(idx) = self.selected_row
            && let Some(row) = self.cached_result_rows.get(idx).copied()
            && matches!(row, ResultRowItem::Rule { .. } | ResultRowItem::Pattern { .. })
        {
            self.results_scroll_handle.scroll_to_item(idx, ScrollStrategy::Nearest);
            self.activate_row(row, false, cx);
        }
    }

    fn render_rules_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        self.ensure_rule_tree_cache(cx);
        let (rule_tree, selection, is_loading) = cx
            .try_global::<YaraRegistry>()
            .map(|reg| (Arc::clone(&reg.rule_tree), reg.selection.clone(), reg.is_loading_rules))
            .unwrap_or_default();

        let total_files = self.rule_tree_cache.total_files;
        let enabled_files_count = self.rule_tree_cache.enabled_files_count;
        let visible_rows = self.rule_tree_cache.visible_rows.clone();
        let has_sources = cx.try_global::<YaraSettings>().is_some_and(|s| !s.rule_sources.is_empty());

        let is_horizontal = self.orientation == crate::core::panel_layout::PanelOrientation::Horizontal;
        let header = h_flex()
            .w_full()
            .flex_shrink_0()
            .px_2()
            .when(is_horizontal, |el| el.py_1())
            .when(!is_horizontal, |el| el.py_1p5())
            .items_center()
            .justify_between()
            .gap_1()
            .bg(theme.sidebar_accent.opacity(0.35))
            .border_y_1()
            .border_color(theme.border)
            .child(
                div()
                    .id("yara-rules-toggle")
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap_1()
                    .min_w_0()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.rules_section_expanded = !this.rules_section_expanded;
                        cx.notify();
                    }))
                    .child(
                        Icon::new(if self.rules_section_expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size_3p5()
                        .text_color(theme.muted_foreground),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .child(t!("panel.yara.rules_title").into_owned()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("{enabled_files_count}/{total_files}")),
                    ),
            )
            .child(h_flex().items_center().gap_1().when(total_files > 0, |el| {
                let tree_on = Arc::clone(&rule_tree);
                let tree_off = Arc::clone(&rule_tree);
                el.child(
                    Button::new("yara-all-on")
                        .label(t!("panel.yara.all_on").into_owned())
                        .ghost()
                        .with_size(Size::XSmall)
                        .on_click(move |_, _, cx| {
                            YaraRegistry::mutate_selection(cx, |state| state.set_all_enabled(true, &tree_on));
                        }),
                )
                .child(
                    Button::new("yara-all-off")
                        .label(t!("panel.yara.all_off").into_owned())
                        .ghost()
                        .with_size(Size::XSmall)
                        .on_click(move |_, _, cx| {
                            YaraRegistry::mutate_selection(cx, |state| state.set_all_enabled(false, &tree_off));
                        }),
                )
            }));

        if !self.rules_section_expanded {
            return v_flex().w_full().flex_shrink_0().child(header).into_any_element();
        }

        let body = if is_loading {
            div()
                .px_3()
                .py_3()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(t!("panel.yara.loading_rules").into_owned())
                .into_any_element()
        } else if !has_sources {
            v_flex()
                .id("yara-empty-sources-scroll")
                .when(is_horizontal, |el| el.flex_1().min_h_0().overflow_y_scroll())
                .px_3()
                .py_3()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(t!("panel.yara.empty_sources").into_owned()),
                )
                .child(
                    h_flex()
                        .gap_1p5()
                        .flex_wrap()
                        .child(
                            Button::new("yara-empty-add-folder")
                                .label(t!("settings.yara.rule_sources.add_folder").into_owned())
                                .icon(IconName::FolderOpen)
                                .outline()
                                .with_size(Size::XSmall)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.prompt_add_source(true, window, cx);
                                })),
                        )
                        .child(
                            Button::new("yara-empty-add-file")
                                .label(t!("settings.yara.rule_sources.add_file").into_owned())
                                .icon(IconName::FileCode)
                                .outline()
                                .with_size(Size::XSmall)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.prompt_add_source(false, window, cx);
                                })),
                        )
                        .child(
                            Button::new("yara-empty-open-settings")
                                .label(t!("panel.yara.open_settings").into_owned())
                                .icon(IconName::Settings)
                                .ghost()
                                .with_size(Size::XSmall)
                                .on_click(cx.listener(|_, _, _, cx| {
                                    cx.emit(YaraPanelEvent::OpenSettings(Some(
                                        crate::ui::views::settings_view::SettingsTarget::YaraRuleSources,
                                    )));
                                })),
                        ),
                )
                .into_any_element()
        } else {
            let mut rows_el = v_flex().w_full().py_1();
            if visible_rows.is_empty() {
                rows_el = rows_el.child(
                    div()
                        .px_3()
                        .py_2()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(t!("panel.yara.no_matching_rules").into_owned()),
                );
            }
            for (idx, row) in visible_rows.into_iter().enumerate() {
                let indent_px = (row.depth as f32) * 14.0 + 6.0;
                let row_path = row.path.clone();
                let is_root = row.is_root;
                let is_missing = row.is_missing;
                let is_folder = row.is_folder;

                if is_folder {
                    let toggle_state = self.rule_tree_cache.folder_states.get(&row_path).copied().unwrap_or(FolderToggleState::Empty);
                    let (en, tot) = toggle_state.counts();
                    let is_partial = matches!(toggle_state, FolderToggleState::Partial { .. });
                    let checked = toggle_state.switch_checked();
                    let next_target = toggle_state.next_toggle_target();
                    let desc_files = row.descendant_files.clone();
                    let desc_folders = row.descendant_folders.clone();
                    let path_for_toggle = row_path.clone();
                    let path_for_expand = row_path.clone();
                    let path_for_copy = row_path.clone();
                    let path_for_remove = row_path.clone();

                    let row_el = h_flex()
                        .id(SharedString::from(format!("yara-rule-folder-{idx}")))
                        .w_full()
                        .min_w_0()
                        .h(px(24.0))
                        .pl(px(indent_px))
                        .pr_2()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .hover(|s| s.bg(theme.sidebar_accent.opacity(0.55)))
                        .child(
                            h_flex()
                                .id(SharedString::from(format!("yara-rule-folder-label-{idx}")))
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap_1()
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if !this.expanded_folders.remove(&path_for_expand) {
                                        this.expanded_folders.insert(path_for_expand.clone());
                                    }
                                    this.bump_expanded_folders_version();
                                    cx.notify();
                                }))
                                .child(
                                    Icon::new(if row.is_expanded { IconName::ChevronDown } else { IconName::ChevronRight })
                                        .size_3p5()
                                        .flex_shrink_0()
                                        .text_color(theme.muted_foreground),
                                )
                                .child(
                                    Icon::new(if row.is_expanded { IconName::FolderOpen } else { IconName::FolderClosed })
                                        .size_3p5()
                                        .flex_shrink_0()
                                        .text_color(if is_missing { theme.warning } else { theme.muted_foreground }),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_medium()
                                        .truncate()
                                        .text_color(if is_missing { theme.warning } else { theme.foreground })
                                        .child(row.name),
                                )
                                .when(tot > 0, |el| {
                                    el.child(
                                        div()
                                            .px_1()
                                            .rounded_sm()
                                            .text_xs()
                                            .flex_shrink_0()
                                            .when(is_partial, |b| b.bg(theme.warning.opacity(0.18)).text_color(theme.warning))
                                            .when(!is_partial, |b| b.text_color(theme.muted_foreground))
                                            .child(format!("{en}/{tot}")),
                                    )
                                }),
                        )
                        .child(
                            Switch::new(SharedString::from(format!("yara-sw-folder-{idx}")))
                                .xsmall()
                                .checked(checked)
                                .disabled(tot == 0)
                                .on_change(move |_, _, cx| {
                                    YaraRegistry::mutate_selection(cx, |state| {
                                        state.set_folder_enabled(&path_for_toggle, next_target, &desc_files, &desc_folders);
                                    });
                                }),
                        )
                        .context_menu(move |menu, _window, _cx| {
                            let copy_str = path_for_copy.to_string_lossy().into_owned();
                            let remove_path = path_for_remove.clone();
                            let mut m = menu.item(PopupMenuItem::new(t!("panel.yara.copy_path").into_owned()).on_click(move |_, window, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy_str.clone()));
                                window.push_notification(Notification::info(t!("panel.yara.copied_path").into_owned()), cx);
                            }));
                            if is_root {
                                m = m.item(PopupMenuItem::new(t!("panel.yara.remove_source").into_owned()).on_click(move |_, _, cx| {
                                    let target = remove_path.clone();
                                    let mut removed = false;
                                    cx.update_global::<YaraSettings, _>(|s, _| {
                                        removed = s.remove_rule_source(&target);
                                    });
                                    if removed {
                                        crate::settings::save_current(cx);
                                    }
                                }));
                            }
                            m
                        });
                    rows_el = rows_el.child(row_el);
                } else {
                    let is_enabled = !is_missing && selection.is_file_enabled(&row_path);
                    let diags = self.diagnostics_by_path.get(&row_path);
                    let has_error = diags.is_some_and(|list| list.iter().any(|d| d.severity == YaraDiagnosticSeverity::Error));
                    let has_warning = !has_error && diags.is_some_and(|list| !list.is_empty());
                    let diag_tip: Option<SharedString> = diags.and_then(|list| {
                        let first = list.first()?;
                        Some(SharedString::from(first.message.clone()))
                    });

                    let path_for_toggle = row_path.clone();
                    let path_for_copy = row_path.clone();
                    let path_for_only = row_path.clone();
                    let path_for_remove = row_path.clone();
                    let tree_for_only = Arc::clone(&rule_tree);

                    let row_el = h_flex()
                        .id(SharedString::from(format!("yara-rule-file-{idx}")))
                        .w_full()
                        .min_w_0()
                        .h(px(24.0))
                        .pl(px(indent_px + 14.0))
                        .pr_2()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .hover(|s| s.bg(theme.sidebar_accent.opacity(0.55)))
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap_1()
                                .child(Icon::new(IconName::FileCode).size_3p5().flex_shrink_0().text_color(if is_missing {
                                    theme.warning
                                } else {
                                    theme.muted_foreground
                                }))
                                .child(
                                    div()
                                        .text_xs()
                                        .truncate()
                                        .text_color(if is_missing {
                                            theme.warning
                                        } else if is_enabled {
                                            theme.foreground
                                        } else {
                                            theme.muted_foreground
                                        })
                                        .child(row.name),
                                )
                                .when(is_missing, |el| {
                                    el.child(
                                        div()
                                            .text_xs()
                                            .flex_shrink_0()
                                            .text_color(theme.warning)
                                            .child(t!("settings.yara.rule_sources.missing").into_owned()),
                                    )
                                })
                                .when(has_error || has_warning, |el| {
                                    let icon_color = if has_error { theme.danger } else { theme.warning };
                                    let icon_el = div().id(SharedString::from(format!("yara-diag-icon-{idx}"))).flex_shrink_0().child(
                                        Icon::new(if has_error { IconName::CircleAlert } else { IconName::TriangleAlert })
                                            .size_3p5()
                                            .text_color(icon_color),
                                    );
                                    if let Some(tip) = diag_tip {
                                        el.child(icon_el.tooltip(move |_, cx| cx.new(|_| Tooltip::new(tip.clone())).into()))
                                    } else {
                                        el.child(icon_el)
                                    }
                                }),
                        )
                        .child(
                            Switch::new(SharedString::from(format!("yara-sw-file-{idx}")))
                                .xsmall()
                                .checked(is_enabled)
                                .disabled(is_missing)
                                .on_change(move |checked, _, cx| {
                                    YaraRegistry::mutate_selection(cx, |state| {
                                        state.set_file_enabled(&path_for_toggle, *checked);
                                    });
                                }),
                        )
                        .context_menu(move |menu, _window, _cx| {
                            let copy_str = path_for_copy.to_string_lossy().into_owned();
                            let only_path = path_for_only.clone();
                            let only_tree = Arc::clone(&tree_for_only);
                            let remove_path = path_for_remove.clone();
                            let mut m = menu.item(PopupMenuItem::new(t!("panel.yara.copy_path").into_owned()).on_click(move |_, window, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy_str.clone()));
                                window.push_notification(Notification::info(t!("panel.yara.copied_path").into_owned()), cx);
                            }));
                            if !is_missing {
                                m = m.item(PopupMenuItem::new(t!("panel.yara.enable_only_file").into_owned()).on_click(move |_, _, cx| {
                                    YaraRegistry::mutate_selection(cx, |state| {
                                        state.enable_only_file(&only_path, &only_tree);
                                    });
                                }));
                            }
                            if is_root {
                                m = m.item(PopupMenuItem::new(t!("panel.yara.remove_source").into_owned()).on_click(move |_, _, cx| {
                                    let target = remove_path.clone();
                                    let mut removed = false;
                                    cx.update_global::<YaraSettings, _>(|s, _| {
                                        removed = s.remove_rule_source(&target);
                                    });
                                    if removed {
                                        crate::settings::save_current(cx);
                                    }
                                }));
                            }
                            m
                        });
                    rows_el = rows_el.child(row_el);
                }
            }

            let _ = window;
            let rules_scroll = div()
                .id("yara-rules-scroll")
                .w_full()
                .overflow_y_scroll()
                .when(is_horizontal, |el| el.flex_1().min_h_0())
                .when(!is_horizontal, |el| el.max_h(px(220.0)))
                .child(rows_el);
            v_flex()
                .w_full()
                .when(is_horizontal, |el| el.flex_1().min_h_0())
                .child(
                    div().px_2().pt_1p5().pb_1().flex_shrink_0().child(
                        Input::new(&self.rule_filter_input)
                            .xsmall()
                            .prefix(Icon::new(IconName::Search).size_3p5().text_color(theme.muted_foreground))
                            .cleanable(true),
                    ),
                )
                .child(rules_scroll)
                .into_any_element()
        };

        v_flex()
            .w_full()
            .when(is_horizontal, |el| el.flex_1().min_h_0().overflow_hidden())
            .when(!is_horizontal, |el| el.flex_shrink_0())
            .child(header)
            .child(body)
            .into_any_element()
    }

    fn render_results_section(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();

        let current_sig = self.current_signature(cx);
        let is_stale = self.has_scanned
            && match (&self.scan_signature, &current_sig) {
                (Some(prev), Some(curr)) => prev != curr,
                _ => false,
            };
        sync_stale_dismissal(&mut self.dismissed_banners, is_stale);
        let enabled_files_count = self.rule_tree_cache.enabled_files_count;

        let mut container = v_flex().w_full().flex_1().min_h_0().overflow_hidden();

        // Stale banner
        if should_show_stale_banner(
            self.has_scanned,
            self.is_scanning,
            self.scan_signature.as_ref(),
            current_sig.as_ref(),
            self.dismissed_banners.stale_signature.as_ref(),
        ) {
            let dismissed_sig = current_sig.clone();
            container = container.child(
                h_flex()
                    .w_full()
                    .flex_shrink_0()
                    .px_2()
                    .py_1()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .bg(theme.warning.opacity(0.14))
                    .border_b_1()
                    .border_color(theme.warning.opacity(0.4))
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(theme.warning)
                            .min_w_0()
                            .truncate()
                            .child(t!("panel.yara.stale_results").into_owned()),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new("yara-rescan-stale")
                                    .label(t!("panel.yara.rescan").into_owned())
                                    .outline()
                                    .with_size(Size::XSmall)
                                    .disabled(enabled_files_count == 0)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.rescan(cx);
                                    })),
                            )
                            .child(crate::ui::panels::panel_banner_close_button(
                                "dismiss-yara-stale-banner",
                                cx.listener(move |this, _, _, cx| {
                                    this.dismissed_banners.stale_signature = dismissed_sig.clone();
                                    cx.notify();
                                }),
                            )),
                    ),
            );
        }

        let Some(result) = self.result.clone() else {
            return container
                .child(
                    div()
                        .px_3()
                        .py_4()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(t!("panel.yara.results_empty_prompt").into_owned()),
                )
                .into_any_element();
        };

        // Skipped-files diagnostics banner
        let error_count = result.error_count();
        if (result.skipped_file_count > 0 || error_count > 0) && !self.dismissed_banners.diagnostics {
            container =
                container.child(
                    v_flex()
                        .w_full()
                        .flex_shrink_0()
                        .bg(theme.danger.opacity(0.10))
                        .border_b_1()
                        .border_color(theme.danger.opacity(0.35))
                        .child(
                            h_flex()
                                .w_full()
                                .flex_shrink_0()
                                .px_2()
                                .py_1()
                                .items_center()
                                .gap_1()
                                .child(
                                    h_flex()
                                        .id("yara-diag-banner")
                                        .flex_1()
                                        .min_w_0()
                                        .items_center()
                                        .justify_between()
                                        .gap_1()
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.diagnostics_expanded = !this.diagnostics_expanded;
                                            cx.notify();
                                        }))
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_1()
                                                .min_w_0()
                                                .child(Icon::new(IconName::TriangleAlert).size_3p5().flex_shrink_0().text_color(theme.danger))
                                                .child(div().text_xs().text_color(theme.danger).truncate().child(
                                                    t!("panel.yara.skipped_files_banner", count = result.skipped_file_count.max(error_count)).into_owned(),
                                                )),
                                        )
                                        .child(
                                            Icon::new(if self.diagnostics_expanded {
                                                IconName::ChevronDown
                                            } else {
                                                IconName::ChevronRight
                                            })
                                            .size_3p5()
                                            .flex_shrink_0()
                                            .text_color(theme.danger),
                                        ),
                                )
                                .child(div().flex_shrink_0().child(crate::ui::panels::panel_banner_close_button(
                                    "dismiss-yara-diag-banner",
                                    cx.listener(|this, _, _, cx| {
                                        this.dismissed_banners.diagnostics = true;
                                        this.diagnostics_expanded = false;
                                        cx.notify();
                                    }),
                                ))),
                        )
                        .when(self.diagnostics_expanded, |el| {
                            let mut list = v_flex()
                                .id("yara-diag-list")
                                .w_full()
                                .max_h(px(120.0))
                                .overflow_y_scroll()
                                .px_2()
                                .pb_1p5()
                                .gap_1();
                            for diag in result.diagnostics.iter().filter(|d| d.severity == YaraDiagnosticSeverity::Error) {
                                let file_name = diag.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                                list = list.child(
                                    v_flex()
                                        .p_1p5()
                                        .rounded_sm()
                                        .bg(theme.background)
                                        .border_1()
                                        .border_color(theme.border)
                                        .child(div().text_xs().font_semibold().text_color(theme.danger).child(file_name))
                                        .child(div().text_xs().text_color(theme.muted_foreground).child(diag.message.clone())),
                                );
                            }
                            el.child(list)
                        }),
                );
        }

        if result.timed_out && !self.dismissed_banners.timed_out {
            let settings_btn = crate::ui::panels::panel_banner_settings_button(
                "yara-timeout-settings",
                t!("panel.yara.open_timeout_settings_tooltip").into_owned(),
                cx.listener(|_, _, _, cx| {
                    cx.emit(YaraPanelEvent::OpenSettings(Some(
                        crate::ui::views::settings_view::SettingsTarget::YaraScanTimeout,
                    )));
                }),
            )
            .into_any_element();
            let close_btn = crate::ui::panels::panel_banner_close_button(
                "dismiss-yara-timeout-banner",
                cx.listener(|this, _, _, cx| {
                    this.dismissed_banners.timed_out = true;
                    cx.notify();
                }),
            )
            .into_any_element();
            container = container.child(crate::ui::panels::panel_warning_banner(
                t!("panel.yara.timed_out").into_owned(),
                &theme,
                Some(settings_btn),
                Some(close_btn),
            ));
        }

        if result.has_truncated_patterns() && !self.dismissed_banners.truncated {
            let settings_btn = crate::ui::panels::panel_banner_settings_button(
                "yara-truncation-settings",
                t!("panel.common.open_limit_settings_tooltip").into_owned(),
                cx.listener(|_, _, _, cx| {
                    cx.emit(YaraPanelEvent::OpenSettings(Some(
                        crate::ui::views::settings_view::SettingsTarget::YaraMaxMatches,
                    )));
                }),
            )
            .into_any_element();
            let close_btn = crate::ui::panels::panel_banner_close_button(
                "dismiss-yara-truncation-banner",
                cx.listener(|this, _, _, cx| {
                    this.dismissed_banners.truncated = true;
                    cx.notify();
                }),
            )
            .into_any_element();
            container = container.child(crate::ui::panels::panel_warning_banner(
                t!("panel.yara.truncated_notice").into_owned(),
                &theme,
                Some(settings_btn),
                Some(close_btn),
            ));
        }

        // Results header + filter + sort
        let total_matches = result.total_matches();
        let sort_label = match self.sort_mode {
            YaraResultSort::RuleName => t!("panel.yara.sort_name").into_owned(),
            YaraResultSort::MatchCount => t!("panel.yara.sort_matches").into_owned(),
            YaraResultSort::FirstOffset => t!("panel.yara.sort_offset").into_owned(),
        };

        let is_horizontal = self.orientation == crate::core::panel_layout::PanelOrientation::Horizontal;
        let sort_btn = Button::new("yara-sort-cycle")
            .label(sort_label)
            .ghost()
            .with_size(Size::XSmall)
            .on_click(cx.listener(|this, _, _, cx| {
                this.sort_mode = this.sort_mode.next();
                this.selected_row = None;
                this.invalidate_result_rows();
                this.set_results_scroll_offset(point(px(0.), px(0.)));
                cx.notify();
            }));
        let result_filter = Input::new(&self.result_filter_input)
            .xsmall()
            .prefix(Icon::new(IconName::Search).size_3p5().text_color(theme.muted_foreground))
            .cleanable(true);

        if is_horizontal {
            container = container.child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .flex_shrink_0()
                    .px_2()
                    .py_1()
                    .items_center()
                    .gap_1p5()
                    .bg(theme.sidebar_accent.opacity(0.35))
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .flex_shrink_0()
                            .text_color(theme.foreground)
                            .whitespace_nowrap()
                            .child(
                                t!(
                                    "panel.yara.results_summary",
                                    rules = result.rules.len(),
                                    matches = total_matches,
                                    elapsed = format_elapsed(result.elapsed_ms)
                                )
                                .into_owned(),
                            ),
                    )
                    .child(div().flex_1().min_w_0().max_w(px(280.0)).child(result_filter))
                    .child(div().flex_shrink_0().child(sort_btn)),
            );
        } else {
            container = container
                .child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1p5()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .bg(theme.sidebar_accent.opacity(0.35))
                        .border_b_1()
                        .border_color(theme.border)
                        .child(
                            div().text_xs().font_semibold().text_color(theme.foreground).truncate().child(
                                t!(
                                    "panel.yara.results_summary",
                                    rules = result.rules.len(),
                                    matches = total_matches,
                                    elapsed = format_elapsed(result.elapsed_ms)
                                )
                                .into_owned(),
                            ),
                        )
                        .child(sort_btn),
                )
                .child(div().px_2().py_1().border_b_1().border_color(theme.border).child(result_filter));
        }

        self.ensure_result_rows(cx);
        let row_count = self.cached_result_rows.len();
        if row_count == 0 {
            return container
                .child(
                    div()
                        .px_3()
                        .py_4()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(if result.rules.is_empty() {
                            t!("panel.yara.no_matches_found").into_owned()
                        } else {
                            t!("panel.yara.no_filtered_results").into_owned()
                        }),
                )
                .into_any_element();
        }

        let list_el = uniform_list(
            "yara-results-scroll",
            row_count,
            cx.processor(move |this, visible_range: Range<usize>, _window, cx| {
                let Some(result) = this.result.clone() else {
                    return Vec::new();
                };
                let theme = cx.theme().clone();
                let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
                let font_family = cx
                    .try_global::<Appearance>()
                    .map(|a| a.font_family.clone())
                    .unwrap_or_else(|| "monospace".to_string());
                let doc_arc = this.editor.as_ref().map(|e| Arc::clone(&e.read(cx).document));
                let doc_guard = doc_arc.as_ref().and_then(|d| d.read().ok());

                let mut items = Vec::with_capacity(visible_range.len());
                for row_idx in visible_range {
                    let Some(row) = this.cached_result_rows.get(row_idx).copied() else {
                        continue;
                    };
                    items.push(this.render_result_row(row_idx, row, &result, doc_guard.as_deref(), hex_case, &font_family, &theme, cx));
                }
                items
            }),
        )
        .flex_grow_1()
        .size_full()
        .with_sizing_behavior(ListSizingBehavior::Auto)
        .track_scroll(&self.results_scroll_handle);

        container
            .child(
                v_flex()
                    .relative()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(list_el)
                    .vertical_scrollbar(&self.results_scroll_handle),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_result_row(
        &self,
        row_idx: usize,
        row: ResultRowItem,
        result: &YaraScanResult,
        doc: Option<&crate::core::document::Document>,
        hex_case: HexCase,
        font_family: &str,
        theme: &gpui_kit::component::Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_selected = self.selected_row == Some(row_idx);
        let bg = if is_selected { theme.list_active } else { gpui_kit::transparent_black() };

        match row {
            ResultRowItem::Rule { rule_idx } => {
                let rule = &result.rules[rule_idx];
                let is_expanded = self.expanded_rules.contains(&rule_idx);
                let rule_name = rule.identifier.clone();
                let rule_name_copy = rule_name.clone();
                let match_count = rule.total_matches();
                let badge_text = if rule.patterns.is_empty() {
                    t!("panel.yara.condition_only").into_owned()
                } else {
                    match_count.to_string()
                };
                let ns_label = rule
                    .source_path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| rule.namespace.clone());
                let tags = rule.tags.clone();

                h_flex()
                    .id(SharedString::from(format!("yara-res-rule-{row_idx}")))
                    .w_full()
                    .h(RESULT_ROW_HEIGHT)
                    .min_w_0()
                    .pl_2()
                    .pr_3()
                    .bg(bg)
                    .cursor_pointer()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .hover(|s| s.bg(theme.sidebar_accent.opacity(0.6)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.selected_row = Some(row_idx);
                        window.focus(&this.focus_handle, cx);
                        this.activate_row(ResultRowItem::Rule { rule_idx }, false, cx);
                    }))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_1()
                            .child(
                                Icon::new(if is_expanded { IconName::ChevronDown } else { IconName::ChevronRight })
                                    .size_3p5()
                                    .flex_shrink_0()
                                    .text_color(theme.muted_foreground),
                            )
                            .child(div().text_xs().font_semibold().text_color(theme.foreground).truncate().child(rule_name))
                            .child(div().text_xs().text_color(theme.muted_foreground).truncate().child(ns_label))
                            .children(tags.into_iter().take(2).map(|tag| {
                                div()
                                    .px_1()
                                    .rounded_sm()
                                    .bg(theme.accent.opacity(0.18))
                                    .text_xs()
                                    .flex_shrink_0()
                                    .text_color(theme.accent_foreground)
                                    .child(format!("#{tag}"))
                            })),
                    )
                    .child(
                        div()
                            .px_1p5()
                            .rounded_sm()
                            .bg(theme.muted)
                            .text_xs()
                            .flex_shrink_0()
                            .text_color(theme.muted_foreground)
                            .child(badge_text),
                    )
                    .context_menu(move |menu, _, _| {
                        let name = rule_name_copy.clone();
                        menu.item(PopupMenuItem::new(t!("panel.yara.copy_rule_name").into_owned()).on_click(move |_, window, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
                            window.push_notification(Notification::info(t!("panel.yara.copied_rule_name").into_owned()), cx);
                        }))
                    })
                    .into_any_element()
            }
            ResultRowItem::Meta { rule_idx, meta_idx } => {
                let meta_bg = if is_selected { theme.list_active } else { theme.background.opacity(0.5) };
                let Some((k, v)) = result.rules[rule_idx].metadata.get(meta_idx) else {
                    return div().w_full().h(RESULT_ROW_HEIGHT).into_any_element();
                };
                h_flex()
                    .id(SharedString::from(format!("yara-res-meta-{row_idx}")))
                    .w_full()
                    .h(RESULT_ROW_HEIGHT)
                    .min_w_0()
                    .pl(px(26.0))
                    .pr_3()
                    .items_center()
                    .gap_1p5()
                    .bg(meta_bg)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.selected_row = Some(row_idx);
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_xs()
                            .font_medium()
                            .flex_shrink_0()
                            .text_color(theme.muted_foreground)
                            .child(format!("{k}:")),
                    )
                    .child(div().text_xs().truncate().text_color(theme.foreground).child(v.format_display()))
                    .into_any_element()
            }
            ResultRowItem::Pattern { rule_idx, pattern_idx } => {
                let pattern = &result.rules[rule_idx].patterns[pattern_idx];
                let is_expanded = self.expanded_patterns.contains(&(rule_idx, pattern_idx));
                let count_text = if pattern.truncated {
                    format!("{}+", pattern.matches.len())
                } else {
                    pattern.matches.len().to_string()
                };
                h_flex()
                    .id(SharedString::from(format!("yara-res-pat-{row_idx}")))
                    .w_full()
                    .h(RESULT_ROW_HEIGHT)
                    .min_w_0()
                    .pl(px(20.0))
                    .pr_3()
                    .bg(bg)
                    .cursor_pointer()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .hover(|s| s.bg(theme.sidebar_accent.opacity(0.55)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.selected_row = Some(row_idx);
                        window.focus(&this.focus_handle, cx);
                        this.activate_row(ResultRowItem::Pattern { rule_idx, pattern_idx }, false, cx);
                    }))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_1()
                            .child(
                                Icon::new(if is_expanded { IconName::ChevronDown } else { IconName::ChevronRight })
                                    .size_3p5()
                                    .flex_shrink_0()
                                    .text_color(theme.muted_foreground),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(theme.foreground)
                                    .truncate()
                                    .child(pattern.identifier.clone()),
                            ),
                    )
                    .child(div().text_xs().flex_shrink_0().text_color(theme.muted_foreground).child(count_text))
                    .into_any_element()
            }
            ResultRowItem::Match {
                rule_idx,
                pattern_idx,
                match_idx,
            } => {
                let span = &result.rules[rule_idx].patterns[pattern_idx].matches[match_idx];
                let phys_addr = doc.map(|d| d.address_map.offset_to_address(span.offset)).unwrap_or(span.offset);
                let addr_str = format_yara_address(phys_addr, hex_case);
                let addr_copy = addr_str.clone();
                let preview_copy = span.preview.clone();
                let len = span.len;

                h_flex()
                    .id(SharedString::from(format!("yara-res-match-{row_idx}")))
                    .w_full()
                    .h(RESULT_ROW_HEIGHT)
                    .min_w_0()
                    .pl(px(36.0))
                    .pr_3()
                    .bg(bg)
                    .cursor_pointer()
                    .items_center()
                    .gap_2()
                    .hover(|s| s.bg(theme.sidebar_accent.opacity(0.6)))
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        this.selected_row = Some(row_idx);
                        let focus = event.click_count() >= 2;
                        if !focus {
                            window.focus(&this.focus_handle, cx);
                        }
                        this.activate_row(
                            ResultRowItem::Match {
                                rule_idx,
                                pattern_idx,
                                match_idx,
                            },
                            focus,
                            cx,
                        );
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_xs()
                            .font_family(font_family.to_string())
                            .flex_shrink_0()
                            .text_color(theme.link)
                            .child(addr_str),
                    )
                    .child(div().text_xs().flex_shrink_0().text_color(theme.muted_foreground).child(format!("({len} B)")))
                    .child(
                        div()
                            .text_xs()
                            .font_family(font_family.to_string())
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(theme.foreground)
                            .child(span.preview.clone()),
                    )
                    .context_menu(move |menu, _, _| {
                        let a = addr_copy.clone();
                        let v = preview_copy.clone();
                        menu.item(PopupMenuItem::new(t!("panel.yara.copy_address").into_owned()).on_click(move |_, window, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(a.clone()));
                            window.push_notification(Notification::info(t!("panel.common.copied_address", addr = &a).into_owned()), cx);
                        }))
                        .item(PopupMenuItem::new(t!("panel.yara.copy_value").into_owned()).on_click(move |_, window, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(v.clone()));
                            window.push_notification(Notification::info(t!("panel.yara.copied_value").into_owned()), cx);
                        }))
                    })
                    .into_any_element()
            }
        }
    }
}

impl Focusable for YaraPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for YaraPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let has_editor = self.editor.is_some();
        let selection_len = self
            .editor
            .as_ref()
            .and_then(|e| e.read(cx).selection_range())
            .filter(|r| !r.is_empty())
            .map(|r| r.len());
        let has_selection = selection_len.is_some();
        let effective_scope = effective_scan_scope(self.scope_mode, has_selection);

        self.ensure_rule_tree_cache(cx);
        let enabled_files_count = self.rule_tree_cache.enabled_files_count;
        let can_scan = has_editor && enabled_files_count > 0;

        let (phase, done, total) = self.scan_progress.snapshot();
        let progress_label = if self.is_scanning {
            match phase {
                YaraScanPhase::Reading => Some(t!("panel.yara.phase_reading", done = done, total = total).into_owned()),
                YaraScanPhase::LoadingCache => Some(t!("panel.yara.phase_loading_cache").into_owned()),
                YaraScanPhase::Compiling => Some(t!("panel.yara.phase_compiling", total = total).into_owned()),
                YaraScanPhase::Scanning => Some(t!("panel.yara.phase_scanning").into_owned()),
                YaraScanPhase::Idle => Some(t!("panel.yara.scanning").into_owned()),
            }
        } else {
            None
        };

        let is_horizontal = self.orientation == crate::core::panel_layout::PanelOrientation::Horizontal;
        let is_focused = self.focus_handle.contains_focused(window, cx);
        let build_header_icons = |cx: &mut Context<Self>| -> Vec<AnyElement> {
            let cache_tooltip = cx
                .try_global::<YaraRegistry>()
                .and_then(|reg| reg.cache_stats)
                .filter(|stats| stats.disk_bytes > 0)
                .map(|stats| t!("panel.yara.clear_cache_tooltip_with_size", size = format_yara_cache_size(stats.disk_bytes)).into_owned())
                .unwrap_or_else(|| t!("panel.yara.clear_cache_tooltip").into_owned());
            vec![
                Button::new("yara-reload")
                    .icon(IconName::RefreshCw)
                    .ghost()
                    .with_size(Size::XSmall)
                    .tooltip(t!("panel.yara.reload_tooltip").into_owned())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.refresh_rule_tree(cx);
                    }))
                    .into_any_element(),
                Button::new("yara-clear-cache")
                    .icon(IconName::Eraser)
                    .ghost()
                    .with_size(Size::XSmall)
                    .tooltip(cache_tooltip)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.clear_compile_cache(window, cx);
                    }))
                    .into_any_element(),
                Button::new("yara-add-folder")
                    .icon(IconName::FolderOpen)
                    .ghost()
                    .with_size(Size::XSmall)
                    .tooltip(t!("settings.yara.rule_sources.add_folder").into_owned())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.prompt_add_source(true, window, cx);
                    }))
                    .into_any_element(),
                Button::new("yara-add-file")
                    .icon(IconName::FileCode)
                    .ghost()
                    .with_size(Size::XSmall)
                    .tooltip(t!("settings.yara.rule_sources.add_file").into_owned())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.prompt_add_source(false, window, cx);
                    }))
                    .into_any_element(),
                Button::new("yara-open-settings")
                    .icon(IconName::Settings)
                    .ghost()
                    .with_size(Size::XSmall)
                    .tooltip(t!("panel.yara.open_settings").into_owned())
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.emit(YaraPanelEvent::OpenSettings(Some(
                            crate::ui::views::settings_view::SettingsTarget::YaraRuleSources,
                        )));
                    }))
                    .into_any_element(),
            ]
        };

        let root = v_flex()
            .id("yara-panel")
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus_handle, cx);
                }),
            )
            .on_action(cx.listener(Self::on_action_dismiss))
            .on_action(cx.listener(|this, _: &gpui_kit::base::actions::Cancel, window, cx| {
                this.on_action_dismiss(&Dismiss, window, cx);
            }))
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| this.on_action_move(false, cx)))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| this.on_action_move(true, cx)))
            .on_action(cx.listener(Self::on_action_move_top))
            .on_action(cx.listener(Self::on_action_move_bottom))
            .on_action(cx.listener(|this, _: &PageUp, _, cx| this.on_action_page_move(false, cx)))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| this.on_action_page_move(true, cx)))
            .on_action(cx.listener(Self::on_action_confirm))
            .on_action(cx.listener(Self::on_action_toggle_expand))
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(theme.sidebar);

        if is_horizontal {
            let scan_bar = h_flex()
                .w_full()
                .min_w_0()
                .flex_shrink_0()
                .px_2()
                .py_1()
                .gap_1()
                .items_center()
                .child(
                    Button::new("yara-scan-btn")
                        .flex_shrink_0()
                        .label(if self.is_scanning {
                            t!("panel.yara.cancel").into_owned()
                        } else {
                            t!("panel.yara.scan").into_owned()
                        })
                        .icon(if self.is_scanning { IconName::Close } else { IconName::Search })
                        .primary()
                        .with_size(Size::XSmall)
                        .disabled(!self.is_scanning && !can_scan)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.start_scan(cx);
                        })),
                )
                .child(
                    Button::new("yara-scope-full")
                        .flex_1()
                        .min_w_0()
                        .label(t!("panel.yara.scope_full").into_owned())
                        .with_size(Size::XSmall)
                        .when(effective_scope == ScanScopeMode::Full, |b| b.primary())
                        .when(effective_scope != ScanScopeMode::Full, |b| b.outline())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.scope_mode = ScanScopeMode::Full;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("yara-scope-selection")
                        .flex_1()
                        .min_w_0()
                        .label(match selection_len {
                            Some(n) => t!("panel.yara.scope_selection_len", len = n).into_owned(),
                            None => t!("panel.yara.scope_selection").into_owned(),
                        })
                        .with_size(Size::XSmall)
                        .disabled(!has_selection)
                        .when(effective_scope == ScanScopeMode::Selection, |b| b.primary())
                        .when(effective_scope != ScanScopeMode::Selection, |b| b.outline())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.scope_mode = ScanScopeMode::Selection;
                            cx.notify();
                        })),
                );

            let left_col_width = if self.rules_section_expanded { px(270.0) } else { px(210.0) };
            let left_col = v_flex()
                .w(left_col_width)
                .flex_shrink_0()
                .h_full()
                .min_h_0()
                .overflow_hidden()
                .border_r_1()
                .border_color(theme.border)
                .child(scan_bar)
                .when_some(progress_label, |el, label| {
                    el.child(
                        h_flex()
                            .flex_shrink_0()
                            .px_2()
                            .pb_1()
                            .items_center()
                            .gap_1p5()
                            .child(Icon::new(IconName::LoaderCircle).size_3p5().text_color(theme.muted_foreground))
                            .child(div().text_xs().text_color(theme.muted_foreground).truncate().child(label)),
                    )
                })
                .child(self.render_rules_section(window, cx));

            let split_body = div()
                .flex()
                .flex_row()
                .flex_1()
                .w_full()
                .min_w_0()
                .h_full()
                .min_h_0()
                .overflow_hidden()
                .child(left_col)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .min_h_0()
                        .overflow_hidden()
                        .child(self.render_results_section(cx)),
                );

            root.child(crate::ui::panels::panel_with_action_rail(
                crate::core::panel_layout::PanelId::Yara,
                &theme,
                split_body,
                build_header_icons(cx),
            ))
        } else {
            let header_icons = build_header_icons(cx);
            let header = crate::ui::panels::panel_header_for(
                crate::core::panel_layout::PanelId::Yara,
                t!("panel.yara.title").into_owned(),
                is_focused,
                &theme,
                None,
                Some(h_flex().items_center().gap_0p5().children(header_icons).into_any_element()),
            );
            let toolbar = v_flex()
                .w_full()
                .px_2()
                .py_2()
                .gap_1p5()
                .child(
                    h_flex().w_full().items_center().gap_1p5().child(
                        Button::new("yara-scan-btn")
                            .flex_1()
                            .label(if self.is_scanning {
                                t!("panel.yara.cancel").into_owned()
                            } else {
                                t!("panel.yara.scan").into_owned()
                            })
                            .icon(if self.is_scanning { IconName::Close } else { IconName::Search })
                            .primary()
                            .with_size(Size::Small)
                            .disabled(!self.is_scanning && !can_scan)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.start_scan(cx);
                            })),
                    ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_1()
                        .child(
                            Button::new("yara-scope-full")
                                .flex_1()
                                .label(t!("panel.yara.scope_full").into_owned())
                                .with_size(Size::XSmall)
                                .when(effective_scope == ScanScopeMode::Full, |b| b.primary())
                                .when(effective_scope != ScanScopeMode::Full, |b| b.outline())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.scope_mode = ScanScopeMode::Full;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("yara-scope-selection")
                                .flex_1()
                                .label(match selection_len {
                                    Some(n) => t!("panel.yara.scope_selection_len", len = n).into_owned(),
                                    None => t!("panel.yara.scope_selection").into_owned(),
                                })
                                .with_size(Size::XSmall)
                                .disabled(!has_selection)
                                .when(effective_scope == ScanScopeMode::Selection, |b| b.primary())
                                .when(effective_scope != ScanScopeMode::Selection, |b| b.outline())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.scope_mode = ScanScopeMode::Selection;
                                    cx.notify();
                                })),
                        ),
                )
                .when_some(progress_label, |el, label| {
                    el.child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .child(Icon::new(IconName::LoaderCircle).size_3p5().text_color(theme.muted_foreground))
                            .child(div().text_xs().text_color(theme.muted_foreground).child(label)),
                    )
                });

            root.child(header)
                .child(toolbar)
                .child(self.render_rules_section(window, cx))
                .child(self.render_results_section(cx))
        }
    }
}
