use std::collections::{HashSet, VecDeque};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use autocorrect::ignorer::Ignorer;
use gpui_kit::base::ScrollBounce;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{ActiveTheme as _, Icon, VirtualListScrollHandle, h_flex, v_flex, v_virtual_list};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::format::FileFormat;
use crate::core::fuzzy_scorer::{ItemFuzzyScorer, PreparedQuery, ScoredItemKey, compare_scored_items};
use crate::service::scratch_service::ScratchEntry;
use crate::ui::dialogs::common::{
    PALETTE_LIST_HEIGHT, PALETTE_LIST_PADDING_REM, PALETTE_SINGLE_LINE_ROW_REM, PALETTE_WIDTH, compute_palette_list_height, highlighted_styled_text,
    page_selectable_index, render_palette_empty_message, render_palette_footer_hints, snap_to_device_pixel, step_selectable_index,
};
use crate::ui::icon::IconName;

actions!(quick_open, [SelectUp, SelectDown, PageUp, PageDown, Confirm, Cancel]);

const CONTEXT: &str = "QuickOpen";

/// Registers keybindings for the quick open modal context.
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

const IGNORED_DIR_NAMES: &[&str] = &[
    ".git",
    ".svn",
    ".hg",
    "node_modules",
    "target",
    "vendor",
    "venv",
    ".venv",
    "env",
    ".env",
    "__pycache__",
    ".cache",
    "dist",
    "build",
    "out",
    ".next",
    ".nuxt",
    ".turbo",
    ".cargo",
    ".rustup",
    "Library",
    ".Trash",
];

/// Maximum directory depth for workspace file collection.
const MAX_DIRECTORY_DEPTH: usize = 16;

/// Default maximum number of workspace files scanned for Quick Open.
pub const MAX_WORKSPACE_FILES: usize = 10_000;

/// Walks the workspace directory breadth-first up to `max_files`, ignoring VCS, common bulky directories,
/// and gitignored files. Returns a vector of `(absolute_path, relative_path, file_name)`.
pub fn collect_workspace_files(root: &Path, max_files: usize) -> Vec<(PathBuf, String, String)> {
    let mut results = Vec::new();
    if max_files == 0 {
        return results;
    }

    let ignorer = Ignorer::new(&root.to_string_lossy());
    let mut queue = VecDeque::from([(root.to_path_buf(), 0usize)]);
    let mut visited_dirs = HashSet::new();
    visited_dirs.insert(root.canonicalize().unwrap_or_else(|_| root.to_path_buf()));

    while let Some((dir, depth)) = queue.pop_front() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };

        let mut dir_entries: Vec<_> = entries.flatten().collect();
        dir_entries.sort_by_key(|entry| entry.file_name());

        for entry in dir_entries {
            let file_type = match entry.file_type() {
                Ok(ft) => ft,
                Err(_) => continue,
            };

            let path = entry.path();
            let (is_dir, is_file) = if file_type.is_symlink() {
                match std::fs::metadata(&path) {
                    Ok(meta) => (meta.is_dir(), meta.is_file()),
                    Err(_) => continue,
                }
            } else {
                (file_type.is_dir(), file_type.is_file())
            };
            if !is_dir && !is_file {
                continue;
            }

            let file_name_os = entry.file_name();
            let file_name_str = match file_name_os.to_str() {
                Some(s) => s,
                None => continue,
            };

            if is_dir {
                if IGNORED_DIR_NAMES.contains(&file_name_str) {
                    continue;
                }
            } else if is_file
                && (file_name_str == ".DS_Store"
                    || file_name_str.ends_with(".crdownload")
                    || file_name_str.ends_with(".part")
                    || file_name_str.ends_with(".download"))
            {
                continue;
            }

            let relative_path = path.strip_prefix(root).unwrap_or(&path);
            let rel_str = relative_path.to_string_lossy();

            if ignorer.is_ignored(&rel_str) {
                continue;
            }

            if is_dir {
                if depth < MAX_DIRECTORY_DEPTH {
                    let canonical_dir = path.canonicalize().unwrap_or_else(|_| path.clone());
                    if visited_dirs.insert(canonical_dir) {
                        queue.push_back((path, depth + 1));
                    }
                }
            } else {
                let relative_path_str = rel_str.into_owned();
                results.push((path, relative_path_str, file_name_str.to_string()));
                if results.len() >= max_files {
                    return results;
                }
            }
        }
    }

    results
}

/// Returns the parent directory portion of a path string (without trailing separator,
/// except `"/"` for root), or an empty string for root-level file names.
pub fn parent_dir_of_path(path: &str) -> &str {
    match path.rfind(['/', '\\']) {
        Some(0) => &path[..1],
        Some(idx) => &path[..idx],
        None => "",
    }
}

/// Computes the folder description shown next to a recent file in Quick Open.
///
/// For files inside `workspace_root`, returns the parent directory relative to the workspace
/// (or empty string if at the workspace root). For files outside the workspace, returns the
/// file's parent directory path.
pub fn recent_file_detail(path: &Path, canonical_path: &Path, workspace_root: Option<&Path>, canonical_root: Option<&Path>) -> String {
    if let Some(root) = workspace_root
        && let Some(rel) = path
            .strip_prefix(root)
            .ok()
            .or_else(|| canonical_root.and_then(|cr| canonical_path.strip_prefix(cr).ok()))
    {
        return rel.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    }

    path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Converts scanned workspace files into [`QuickOpenCandidate::WorkspaceFile`] entries,
/// omitting only exact files already present in `seen_recent` while preserving distinct
/// files that share the same filename in different folders.
pub fn deduplicate_workspace_files(files: Vec<(PathBuf, String, String)>, seen_recent: &HashSet<PathBuf>) -> Vec<QuickOpenCandidate> {
    let seen_file_names: HashSet<OsString> = seen_recent.iter().filter_map(|p| p.file_name().map(OsString::from)).collect();

    let mut ws_candidates = Vec::with_capacity(files.len());
    for (path, rel_path, file_name) in files {
        if seen_recent.contains(&path) {
            continue;
        }
        if seen_file_names.contains(OsStr::new(&file_name)) && path.canonicalize().ok().is_some_and(|canonical| seen_recent.contains(&canonical)) {
            continue;
        }
        ws_candidates.push(QuickOpenCandidate::WorkspaceFile {
            path,
            file_name,
            relative_path: rel_path,
        });
    }
    ws_candidates
}

/// Input candidate for Quick Open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickOpenCandidate {
    /// A file from recent history (opened or imported)
    RecentFile {
        path: PathBuf,
        file_name: String,
        detail: String,
        format: Option<FileFormat>,
    },
    /// A file in the currently opened workspace folder in FILES
    WorkspaceFile { path: PathBuf, file_name: String, relative_path: String },
    /// A scratchpad note
    Note(ScratchEntry),
}

/// Filtered and scored item ready for display.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickOpenItem {
    RecentFile {
        path: PathBuf,
        file_name: String,
        detail: String,
        format: Option<FileFormat>,
        score: i32,
        name_matches: Vec<usize>,
        detail_matches: Vec<usize>,
    },
    WorkspaceFile {
        path: PathBuf,
        file_name: String,
        relative_path: String,
        dir_path: String,
        score: i32,
        name_matches: Vec<usize>,
        path_matches: Vec<usize>,
    },
    Note {
        entry: ScratchEntry,
        score: i32,
        title_matches: Vec<usize>,
        filename_matches: Vec<usize>,
    },
    NewNote {
        query: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickOpenEvent {
    OpenFile { path: PathBuf, format: Option<FileFormat> },
    OpenNote(PathBuf),
    NewNote(Option<String>),
    Cancel,
}

/// Maximum number of candidate items to display in the modal at once to prevent layout stalls.
pub const MAX_FILTERED_RESULTS: usize = 100;

/// Small recency preference for recently opened files within the same match tier.
const RECENT_FILE_BONUS: i32 = 2;

/// Pure helper that fuzzy matches candidates (recent files, workspace folder files, and scratch notes)
/// using VS Code-style label/path scoring, ranks candidates deterministically, and appends a "Create new note" entry.
pub fn filter_items(candidates: &[QuickOpenCandidate], query: &str) -> Vec<QuickOpenItem> {
    let prepared = PreparedQuery::new(query);

    if prepared.is_empty() {
        let count = candidates.len().min(MAX_FILTERED_RESULTS);
        let mut items = Vec::with_capacity(count + 1);
        for candidate in candidates.iter().take(MAX_FILTERED_RESULTS) {
            match candidate {
                QuickOpenCandidate::RecentFile {
                    path,
                    file_name,
                    detail,
                    format,
                } => {
                    items.push(QuickOpenItem::RecentFile {
                        path: path.clone(),
                        file_name: file_name.clone(),
                        detail: detail.clone(),
                        format: *format,
                        score: 0,
                        name_matches: Vec::new(),
                        detail_matches: Vec::new(),
                    });
                }
                QuickOpenCandidate::WorkspaceFile {
                    path,
                    file_name,
                    relative_path,
                } => {
                    items.push(QuickOpenItem::WorkspaceFile {
                        path: path.clone(),
                        file_name: file_name.clone(),
                        dir_path: parent_dir_of_path(relative_path).to_string(),
                        relative_path: relative_path.clone(),
                        score: 0,
                        name_matches: Vec::new(),
                        path_matches: Vec::new(),
                    });
                }
                QuickOpenCandidate::Note(entry) => {
                    items.push(QuickOpenItem::Note {
                        entry: entry.clone(),
                        score: 0,
                        title_matches: Vec::new(),
                        filename_matches: Vec::new(),
                    });
                }
            }
        }
        items.push(QuickOpenItem::NewNote { query: String::new() });
        return items;
    }

    struct ScoredEntry {
        score: i32,
        has_label_match: bool,
        sort_label: String,
        sort_desc: String,
        item: QuickOpenItem,
    }

    let mut scorer = ItemFuzzyScorer::new();
    let mut scored_items: Vec<ScoredEntry> = Vec::with_capacity(candidates.len().min(MAX_FILTERED_RESULTS * 4));

    for candidate in candidates {
        match candidate {
            QuickOpenCandidate::RecentFile {
                path,
                file_name,
                detail,
                format,
            } => {
                if let Some(res) = scorer.score_item(file_name, Some(detail.as_str()), &prepared, true) {
                    let score = res.score.saturating_add(RECENT_FILE_BONUS);
                    let has_label_match = !res.label_matches.is_empty();
                    scored_items.push(ScoredEntry {
                        score,
                        has_label_match,
                        sort_label: file_name.clone(),
                        sort_desc: detail.clone(),
                        item: QuickOpenItem::RecentFile {
                            path: path.clone(),
                            file_name: file_name.clone(),
                            detail: detail.clone(),
                            format: *format,
                            score,
                            name_matches: res.label_matches,
                            detail_matches: res.description_matches,
                        },
                    });
                }
            }
            QuickOpenCandidate::WorkspaceFile {
                path,
                file_name,
                relative_path,
            } => {
                let dir_path = parent_dir_of_path(relative_path);
                if let Some(res) = scorer.score_item(file_name, Some(dir_path), &prepared, true) {
                    let has_label_match = !res.label_matches.is_empty();
                    scored_items.push(ScoredEntry {
                        score: res.score,
                        has_label_match,
                        sort_label: file_name.clone(),
                        sort_desc: dir_path.to_string(),
                        item: QuickOpenItem::WorkspaceFile {
                            path: path.clone(),
                            file_name: file_name.clone(),
                            relative_path: relative_path.clone(),
                            dir_path: dir_path.to_string(),
                            score: res.score,
                            name_matches: res.label_matches,
                            path_matches: res.description_matches,
                        },
                    });
                }
            }
            QuickOpenCandidate::Note(entry) => {
                let title = crate::ui::i18n::labels::scratch_entry_title(entry);
                if let Some(res) = scorer.score_item(&title, Some(entry.filename.as_str()), &prepared, false) {
                    let has_label_match = !res.label_matches.is_empty();
                    scored_items.push(ScoredEntry {
                        score: res.score,
                        has_label_match,
                        sort_label: title,
                        sort_desc: entry.filename.clone(),
                        item: QuickOpenItem::Note {
                            entry: entry.clone(),
                            score: res.score,
                            title_matches: res.label_matches,
                            filename_matches: res.description_matches,
                        },
                    });
                }
            }
        }
    }

    scored_items.sort_by(|a, b| {
        let key_a = ScoredItemKey {
            score: a.score,
            has_label_match: a.has_label_match,
            label: &a.sort_label,
            description: &a.sort_desc,
        };
        let key_b = ScoredItemKey {
            score: b.score,
            has_label_match: b.has_label_match,
            label: &b.sort_label,
            description: &b.sort_desc,
        };
        compare_scored_items(&key_a, &key_b)
    });

    let count = scored_items.len().min(MAX_FILTERED_RESULTS);
    let mut items = Vec::with_capacity(count + 1);
    for entry in scored_items.into_iter().take(MAX_FILTERED_RESULTS) {
        items.push(entry.item);
    }
    items.push(QuickOpenItem::NewNote { query: prepared.original });

    items
}

/// Convenience helper for filtering scratches directly (used in tests).
#[cfg(test)]
pub fn filter_items_from_scratches(entries: &[ScratchEntry], query: &str) -> Vec<QuickOpenItem> {
    let candidates: Vec<QuickOpenCandidate> = entries.iter().cloned().map(QuickOpenCandidate::Note).collect();
    filter_items(&candidates, query)
}

/// Formats a `SystemTime` as a human-readable relative time string.
pub fn format_relative_time(time: SystemTime) -> String {
    if let Ok(elapsed) = time.elapsed() {
        let secs = elapsed.as_secs();
        if secs < 60 {
            rust_i18n::t!("dialog.quick_open.time_just_now").into_owned()
        } else if secs < 3600 {
            let mins = secs / 60;
            rust_i18n::t!("dialog.quick_open.time_mins_ago", n = mins).into_owned()
        } else if secs < 86400 {
            let hours = secs / 3600;
            rust_i18n::t!("dialog.quick_open.time_hours_ago", n = hours).into_owned()
        } else {
            let days = secs / 86400;
            rust_i18n::t!("dialog.quick_open.time_days_ago", n = days).into_owned()
        }
    } else {
        rust_i18n::t!("dialog.quick_open.time_recently").into_owned()
    }
}
pub(crate) fn compute_quick_open_row_heights(count: usize, rem_size: f32, scale_factor: f32) -> Vec<f32> {
    vec![snap_to_device_pixel(rem_size * PALETTE_SINGLE_LINE_ROW_REM, scale_factor); count]
}

pub(crate) fn clamp_selection_for_len(current: Option<usize>, len: usize) -> Option<usize> {
    if len == 0 { None } else { Some(current.map_or(0, |idx| idx.min(len - 1))) }
}

pub struct QuickOpenModal {
    focus_handle: FocusHandle,
    query_input: Entity<InputState>,
    scroll_handle: VirtualListScrollHandle,
    all_candidates: Vec<QuickOpenCandidate>,
    filtered_items: Vec<QuickOpenItem>,
    selected_index: Option<usize>,
    row_heights: Vec<f32>,
    row_sizes: Rc<Vec<Size<Pixels>>>,
    row_sizes_key: Option<(Pixels, f32)>,
    row_sizes_dirty: bool,
    last_mouse_position: Option<Point<Pixels>>,
    query: String,
    is_loading: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<QuickOpenEvent> for QuickOpenModal {}

impl Focusable for QuickOpenModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.query_input.focus_handle(cx)
    }
}

impl QuickOpenModal {
    pub fn new(candidates: Vec<QuickOpenCandidate>, is_loading: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = rust_i18n::t!("dialog.quick_open.placeholder").into_owned();
        let query_input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription = cx.subscribe_in(&query_input, window, |this, input, event: &InputEvent, _window, cx| {
            if matches!(event, InputEvent::Change) {
                let query = input.read(cx).value();
                this.update_query(query.as_ref(), cx);
            }
        });
        let filtered_items = filter_items(&candidates, "");
        let selected_index = clamp_selection_for_len(None, filtered_items.len());

        Self {
            focus_handle: cx.focus_handle(),
            query_input,
            scroll_handle: VirtualListScrollHandle::new(),
            all_candidates: candidates,
            filtered_items,
            selected_index,
            row_heights: Vec::new(),
            row_sizes: Rc::new(Vec::new()),
            row_sizes_key: None,
            row_sizes_dirty: true,
            last_mouse_position: None,
            query: String::new(),
            is_loading,
            _subscriptions: vec![subscription],
        }
    }

    /// Appends asynchronously discovered candidates, updating the filtered list seamlessly.
    pub fn append_candidates(&mut self, new_candidates: Vec<QuickOpenCandidate>, cx: &mut Context<Self>) {
        self.is_loading = false;
        if new_candidates.is_empty() {
            cx.notify();
            return;
        }
        self.all_candidates.extend(new_candidates);
        self.filtered_items = filter_items(&self.all_candidates, &self.query);
        self.selected_index = clamp_selection_for_len(self.selected_index, self.filtered_items.len());
        self.row_sizes_dirty = true;
        cx.notify();
    }

    /// Updates the loading indicator state.
    #[allow(dead_code)]
    pub fn set_loading(&mut self, is_loading: bool, cx: &mut Context<Self>) {
        if self.is_loading != is_loading {
            self.is_loading = is_loading;
            cx.notify();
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
        self.filtered_items = filter_items(&self.all_candidates, query);
        self.selected_index = clamp_selection_for_len(None, self.filtered_items.len());
        self.row_sizes_dirty = true;
        self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    pub fn confirm_index(&mut self, row_ix: usize, cx: &mut Context<Self>) {
        if let Some(item) = self.filtered_items.get(row_ix) {
            match item {
                QuickOpenItem::RecentFile { path, format, .. } => {
                    cx.emit(QuickOpenEvent::OpenFile {
                        path: path.clone(),
                        format: *format,
                    });
                }
                QuickOpenItem::WorkspaceFile { path, .. } => {
                    cx.emit(QuickOpenEvent::OpenFile {
                        path: path.clone(),
                        format: None,
                    });
                }
                QuickOpenItem::Note { entry, .. } => {
                    cx.emit(QuickOpenEvent::OpenNote(entry.path.clone()));
                }
                QuickOpenItem::NewNote { query } => {
                    let title = if query.trim().is_empty() { None } else { Some(query.trim().to_string()) };
                    cx.emit(QuickOpenEvent::NewNote(title));
                }
            }
        }
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.emit(QuickOpenEvent::Cancel);
    }

    fn ensure_row_sizes(&mut self, window: &Window) {
        let rem_size = window.rem_size();
        let scale_factor = window.scale_factor();
        let key = (rem_size, scale_factor);
        if !self.row_sizes_dirty && self.row_sizes_key == Some(key) {
            return;
        }

        let row_height = window.pixel_snap(px(rem_size.as_f32() * PALETTE_SINGLE_LINE_ROW_REM));
        let count = self.filtered_items.len();

        self.row_heights = vec![row_height.as_f32(); count];
        self.row_sizes = Rc::new(vec![size(px(0.0), row_height); count]);
        self.row_sizes_key = Some(key);
        self.row_sizes_dirty = false;

        if let Some(selected) = self.selected_index {
            self.scroll_handle.scroll_to_item(selected, ScrollStrategy::Nearest);
        }
    }

    fn select_by(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(next) = step_selectable_index(self.filtered_items.len(), self.selected_index, step, |_| true) else {
            return;
        };
        self.selected_index = Some(next);
        // Always scroll even when `next` equals the prior index so a single item scrolled off-screen is revealed.
        self.scroll_handle.scroll_to_item(next, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn page_by(&mut self, direction: isize, window: &Window, cx: &mut Context<Self>) {
        let rem_px = window.rem_size().as_f32();
        let scale_factor = window.scale_factor();
        let pad = window.pixel_snap(px(rem_px * PALETTE_LIST_PADDING_REM)).as_f32();

        let fallback_heights;
        let row_heights: &[f32] = if self.row_sizes_dirty || self.row_heights.len() != self.filtered_items.len() {
            fallback_heights = compute_quick_open_row_heights(self.filtered_items.len(), rem_px, scale_factor);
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

        let Some(next) = page_selectable_index(row_heights, self.selected_index, viewport_height, direction, |_| true) else {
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

        if row_ix < self.filtered_items.len() && self.selected_index != Some(row_ix) {
            self.selected_index = Some(row_ix);
            cx.notify();
        }
    }

    fn render_row(&self, row_ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(item) = self.filtered_items.get(row_ix) else {
            return div().into_any_element();
        };

        let theme = cx.theme();
        let is_selected = self.selected_index == Some(row_ix);
        let row_height = self
            .row_sizes
            .get(row_ix)
            .map(|s| s.height)
            .unwrap_or_else(|| window.pixel_snap(px(window.rem_size().as_f32() * PALETTE_SINGLE_LINE_ROW_REM)));

        let content = match item {
            QuickOpenItem::RecentFile {
                file_name,
                detail,
                name_matches,
                detail_matches,
                ..
            } => {
                let badge_recent = rust_i18n::t!("dialog.quick_open.badge_recent").into_owned();
                render_file_row(
                    IconName::Binary,
                    file_name,
                    name_matches,
                    detail,
                    detail_matches,
                    &badge_recent,
                    is_selected,
                    theme,
                )
            }
            QuickOpenItem::WorkspaceFile {
                file_name,
                dir_path,
                name_matches,
                path_matches,
                ..
            } => {
                let badge_file = rust_i18n::t!("dialog.quick_open.badge_file").into_owned();
                render_file_row(IconName::File, file_name, name_matches, dir_path, path_matches, &badge_file, is_selected, theme)
            }
            QuickOpenItem::Note {
                entry,
                title_matches,
                filename_matches,
                ..
            } => {
                let badge_note = rust_i18n::t!("dialog.quick_open.badge_note").into_owned();
                let rel_time = entry.modified.map(format_relative_time).unwrap_or_default();
                let target_name_opt = entry
                    .target_file
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .map(|s| s.to_string());
                let display_title = crate::ui::i18n::labels::scratch_entry_title(entry);
                let filename_label = format!("({})", entry.filename);
                let shifted_filename_matches: Vec<usize> = filename_matches.iter().filter_map(|&idx| idx.checked_add(1)).collect();
                let title_color = if is_selected { theme.accent_foreground } else { theme.foreground };

                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .w_full()
                    .min_w_0()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_2()
                            .overflow_hidden()
                            .child(Icon::new(IconName::FileText).size(px(14.0)).flex_shrink_0().text_color(theme.muted_foreground))
                            .child(
                                h_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .items_center()
                                    .gap_2()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .max_w_full()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(title_color)
                                            .truncate()
                                            .child(highlighted_styled_text(&display_title, title_matches, theme.primary)),
                                    )
                                    .child(
                                        div()
                                            .min_w_0()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .truncate()
                                            .child(highlighted_styled_text(&filename_label, &shifted_filename_matches, theme.primary)),
                                    )
                                    .when_some(target_name_opt.as_ref(), |el, target_name| {
                                        el.child(
                                            div()
                                                .flex_shrink_0()
                                                .max_w(px(160.0))
                                                .px_1()
                                                .py_0p5()
                                                .rounded_md()
                                                .bg(theme.secondary)
                                                .text_xs()
                                                .text_color(theme.primary)
                                                .truncate()
                                                .child(target_name.clone()),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap_2()
                            .when(!rel_time.is_empty(), |el| {
                                el.child(div().whitespace_nowrap().text_xs().text_color(theme.muted_foreground).child(rel_time))
                            })
                            .child(
                                div()
                                    .whitespace_nowrap()
                                    .text_xs()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded_sm()
                                    .bg(theme.secondary)
                                    .text_color(theme.muted_foreground)
                                    .child(badge_note),
                            ),
                    )
                    .into_any_element()
            }
            QuickOpenItem::NewNote { query } => {
                let badge_new = rust_i18n::t!("dialog.quick_open.badge_new").into_owned();
                let label = if query.is_empty() {
                    rust_i18n::t!("dialog.quick_open.create_note").into_owned()
                } else {
                    rust_i18n::t!("dialog.quick_open.create_note_named", query = query).into_owned()
                };

                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .w_full()
                    .min_w_0()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_2()
                            .overflow_hidden()
                            .child(Icon::new(IconName::Plus).size(px(14.0)).flex_shrink_0().text_color(theme.primary))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.primary)
                                    .truncate()
                                    .child(label),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .text_xs()
                            .px_1p5()
                            .py_0p5()
                            .rounded_sm()
                            .bg(theme.secondary)
                            .text_color(theme.primary)
                            .child(badge_new),
                    )
                    .into_any_element()
            }
        };

        div()
            .id(("quick-open-row", row_ix))
            .role(Role::ListBoxOption)
            .aria_selected(is_selected)
            .flex()
            .flex_row()
            .items_center()
            .w_full()
            .h(row_height)
            .px_2()
            .rounded(theme.radius)
            .overflow_hidden()
            .cursor_default()
            .when(is_selected, |el| el.bg(theme.accent).text_color(theme.accent_foreground))
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _window, cx| {
                this.on_row_mouse_move(row_ix, event.position, cx);
            }))
            .on_click(cx.listener(move |this, _event, _window, cx| {
                this.confirm_index(row_ix, cx);
            }))
            .child(content)
            .into_any_element()
    }
}

#[allow(clippy::too_many_arguments)]
fn render_file_row(
    icon: IconName,
    file_name: &str,
    name_matches: &[usize],
    path_detail: &str,
    path_matches: &[usize],
    badge: &str,
    is_selected: bool,
    theme: &gpui_kit::component::theme::Theme,
) -> AnyElement {
    let name_color = if is_selected { theme.accent_foreground } else { theme.foreground };

    h_flex()
        .items_center()
        .justify_between()
        .gap_2()
        .w_full()
        .min_w_0()
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2()
                .overflow_hidden()
                .child(Icon::new(icon).size(px(14.0)).flex_shrink_0().text_color(theme.muted_foreground))
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap_2()
                        .overflow_hidden()
                        .child(
                            div()
                                .flex_shrink_0()
                                .max_w_full()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(name_color)
                                .truncate()
                                .child(highlighted_styled_text(file_name, name_matches, theme.primary)),
                        )
                        .when(!path_detail.is_empty(), |el| {
                            el.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .truncate()
                                    .child(highlighted_styled_text(path_detail, path_matches, theme.primary)),
                            )
                        }),
                ),
        )
        .child(
            div()
                .flex_shrink_0()
                .whitespace_nowrap()
                .text_xs()
                .px_1p5()
                .py_0p5()
                .rounded_sm()
                .bg(theme.secondary)
                .text_color(theme.muted_foreground)
                .child(badge.to_string()),
        )
        .into_any_element()
}

impl Render for QuickOpenModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_row_sizes(window);

        let theme = cx.theme().clone();
        let count = self.filtered_items.len();
        let count_label = if count == 1 {
            rust_i18n::t!("dialog.quick_open.count_one").into_owned()
        } else {
            rust_i18n::t!("dialog.quick_open.count_other", count = count).into_owned()
        };
        let is_loading = self.is_loading;

        let list_section = if self.filtered_items.is_empty() {
            div()
                .w_full()
                .h(px(PALETTE_LIST_HEIGHT))
                .child(render_palette_empty_message(&rust_i18n::t!("dialog.quick_open.empty"), &theme))
                .into_any_element()
        } else {
            let list_height = compute_palette_list_height(&self.row_heights, window.rem_size().as_f32(), window.scale_factor());
            let row_sizes = self.row_sizes.clone();
            v_flex()
                .id("quick-open-list-container")
                .role(Role::ListBox)
                .relative()
                .w_full()
                .h(px(list_height))
                .overflow_hidden()
                .child(
                    v_virtual_list(cx.entity(), "quick-open-list", row_sizes, |this, visible_range, window, cx| {
                        visible_range.map(|row_ix| this.render_row(row_ix, window, cx)).collect::<Vec<_>>()
                    })
                    .p_1()
                    .with_sizing_behavior(ListSizingBehavior::Auto)
                    .track_scroll(&self.scroll_handle)
                    .map(|list| ScrollBounce::new("quick-open-scroll-bounce", &self.scroll_handle, list)),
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
                    .id("quick-open")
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
                            .child(h_flex().items_center().gap_3().child(render_palette_footer_hints()).when(is_loading, |el| {
                                el.child(
                                    h_flex()
                                        .items_center()
                                        .gap_1()
                                        .text_color(theme.primary)
                                        .child(Icon::new(IconName::LoaderCircle).size(px(12.0)))
                                        .child(rust_i18n::t!("dialog.quick_open.scanning").into_owned()),
                                )
                            }))
                            .child(count_label),
                    ),
            )
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{
        QuickOpenCandidate, QuickOpenItem, collect_workspace_files, deduplicate_workspace_files, filter_items, filter_items_from_scratches,
        format_relative_time, parent_dir_of_path, recent_file_detail,
    };
    use crate::core::format::FileFormat;
    use crate::service::scratch_service::ScratchEntry;
    use std::collections::HashSet;
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime};

    #[test]
    fn test_format_relative_time() {
        let now = SystemTime::now();
        assert_eq!(format_relative_time(now), "just now");

        let five_mins_ago = now - Duration::from_secs(300);
        assert_eq!(format_relative_time(five_mins_ago), "5m ago");

        let two_hours_ago = now - Duration::from_secs(7200);
        assert_eq!(format_relative_time(two_hours_ago), "2h ago");

        let two_days_ago = now - Duration::from_secs(172800);
        assert_eq!(format_relative_time(two_days_ago), "2d ago");
    }

    #[test]
    fn test_filter_items_empty_query() {
        let candidates = vec![
            QuickOpenCandidate::RecentFile {
                path: PathBuf::from("data.bin"),
                file_name: "data.bin".to_string(),
                detail: "testdata".to_string(),
                format: Some(FileFormat::Binary),
            },
            QuickOpenCandidate::WorkspaceFile {
                path: PathBuf::from("src/main.rs"),
                file_name: "main.rs".to_string(),
                relative_path: "src/main.rs".to_string(),
            },
            QuickOpenCandidate::Note(ScratchEntry {
                id: Some(1),
                filename: "scratch_1.md".to_string(),
                path: PathBuf::from("scratch_1.md"),
                title: Some("Rust Notes".to_string()),
                modified: None,
                target_file: None,
            }),
        ];

        let items = filter_items(&candidates, "");
        assert_eq!(items.len(), 4);
        match &items[0] {
            QuickOpenItem::RecentFile { file_name, .. } => assert_eq!(file_name, "data.bin"),
            _ => panic!("expected recent file"),
        }
        match &items[1] {
            QuickOpenItem::WorkspaceFile { file_name, .. } => assert_eq!(file_name, "main.rs"),
            _ => panic!("expected workspace file"),
        }
        match &items[2] {
            QuickOpenItem::Note { entry, .. } => assert_eq!(entry.title.as_deref(), Some("Rust Notes")),
            _ => panic!("expected note"),
        }
        assert_eq!(items[3], QuickOpenItem::NewNote { query: String::new() });
    }

    #[test]
    fn test_filter_items_fuzzy_matching_and_ranking() {
        let entries = vec![
            ScratchEntry {
                id: Some(1),
                filename: "scratch_1.md".to_string(),
                path: PathBuf::from("scratch_1.md"),
                title: Some("format_table".to_string()),
                modified: None,
                target_file: None,
            },
            ScratchEntry {
                id: Some(2),
                filename: "scratch_2.md".to_string(),
                path: PathBuf::from("scratch_2.md"),
                title: Some("file_management_tool".to_string()),
                modified: None,
                target_file: None,
            },
            ScratchEntry {
                id: Some(3),
                filename: "scratch_3.md".to_string(),
                path: PathBuf::from("scratch_3.md"),
                title: Some("FastMessageThread".to_string()),
                modified: None,
                target_file: None,
            },
        ];

        let items = filter_items_from_scratches(&entries, "fmt");
        assert_eq!(items.len(), 4);
        match &items[0] {
            QuickOpenItem::Note {
                entry, score, title_matches, ..
            } => {
                assert_eq!(entry.title.as_deref(), Some("file_management_tool"));
                assert_eq!(*score, crate::core::fuzzy_scorer::LABEL_SCORE_THRESHOLD + 22);
                assert!(!title_matches.is_empty());
            }
            _ => panic!("expected note"),
        }
        match &items[1] {
            QuickOpenItem::Note {
                entry, score, title_matches, ..
            } => {
                assert_eq!(entry.title.as_deref(), Some("FastMessageThread"));
                assert_eq!(*score, crate::core::fuzzy_scorer::LABEL_SCORE_THRESHOLD + 19);
                assert!(!title_matches.is_empty());
            }
            _ => panic!("expected note"),
        }
        match &items[2] {
            QuickOpenItem::Note {
                entry, score, title_matches, ..
            } => {
                assert_eq!(entry.title.as_deref(), Some("format_table"));
                assert_eq!(*score, crate::core::fuzzy_scorer::LABEL_SCORE_THRESHOLD + 18);
                assert!(!title_matches.is_empty());
            }
            _ => panic!("expected note"),
        }
        assert_eq!(items[3], QuickOpenItem::NewNote { query: "fmt".to_string() });
    }

    #[test]
    fn test_filter_items_matching_by_filename() {
        let candidates = vec![
            QuickOpenCandidate::WorkspaceFile {
                path: PathBuf::from("src/fuzzy_matcher.rs"),
                file_name: "fuzzy_matcher.rs".to_string(),
                relative_path: "src/fuzzy_matcher.rs".to_string(),
            },
            QuickOpenCandidate::RecentFile {
                path: PathBuf::from("testdata/sample.bin"),
                file_name: "sample.bin".to_string(),
                detail: "testdata".to_string(),
                format: None,
            },
        ];

        let items = filter_items(&candidates, "fuzzy");
        assert_eq!(items.len(), 2);
        match &items[0] {
            QuickOpenItem::WorkspaceFile {
                file_name,
                name_matches,
                path_matches,
                ..
            } => {
                assert_eq!(file_name, "fuzzy_matcher.rs");
                assert_eq!(name_matches, &vec![0, 1, 2, 3, 4]);
                assert!(path_matches.is_empty());
            }
            _ => panic!("expected workspace file"),
        }
    }

    #[test]
    fn test_filter_items_matching_by_relative_path() {
        let candidates = vec![QuickOpenCandidate::WorkspaceFile {
            path: PathBuf::from("src/ui/dialogs/quick_open_modal.rs"),
            file_name: "quick_open_modal.rs".to_string(),
            relative_path: "src/ui/dialogs/quick_open_modal.rs".to_string(),
        }];

        let items = filter_items(&candidates, "dialogs");
        assert_eq!(items.len(), 2);
        match &items[0] {
            QuickOpenItem::WorkspaceFile {
                relative_path,
                dir_path,
                name_matches,
                path_matches,
                ..
            } => {
                assert_eq!(relative_path, "src/ui/dialogs/quick_open_modal.rs");
                assert_eq!(dir_path, "src/ui/dialogs");
                assert!(name_matches.is_empty());
                assert_eq!(path_matches, &vec![7, 8, 9, 10, 11, 12, 13]);
            }
            _ => panic!("expected workspace file"),
        }
    }

    #[test]
    fn test_filter_items_filename_match_outranks_folder_match() {
        let candidates = vec![
            QuickOpenCandidate::WorkspaceFile {
                path: PathBuf::from("dialogs/helper.rs"),
                file_name: "helper.rs".to_string(),
                relative_path: "dialogs/helper.rs".to_string(),
            },
            QuickOpenCandidate::WorkspaceFile {
                path: PathBuf::from("src/ui/my_dialogs.rs"),
                file_name: "my_dialogs.rs".to_string(),
                relative_path: "src/ui/my_dialogs.rs".to_string(),
            },
            QuickOpenCandidate::WorkspaceFile {
                path: PathBuf::from("src/ui/dialogs.rs"),
                file_name: "dialogs.rs".to_string(),
                relative_path: "src/ui/dialogs.rs".to_string(),
            },
        ];

        let items = filter_items(&candidates, "dialogs");
        assert_eq!(items.len(), 4);
        let paths: Vec<&str> = items[..3]
            .iter()
            .map(|item| match item {
                QuickOpenItem::WorkspaceFile { relative_path, .. } => relative_path.as_str(),
                _ => panic!("expected workspace file"),
            })
            .collect();
        assert_eq!(paths, vec!["src/ui/dialogs.rs", "src/ui/my_dialogs.rs", "dialogs/helper.rs"]);
    }

    #[test]
    fn test_filter_items_same_name_files_in_different_folders() {
        let candidates = vec![
            QuickOpenCandidate::WorkspaceFile {
                path: PathBuf::from("gamma/config.bin"),
                file_name: "config.bin".to_string(),
                relative_path: "gamma/config.bin".to_string(),
            },
            QuickOpenCandidate::WorkspaceFile {
                path: PathBuf::from("alpha/config.bin"),
                file_name: "config.bin".to_string(),
                relative_path: "alpha/config.bin".to_string(),
            },
            QuickOpenCandidate::WorkspaceFile {
                path: PathBuf::from("delta/other.bin"),
                file_name: "other.bin".to_string(),
                relative_path: "delta/other.bin".to_string(),
            },
        ];

        // Searching by filename returns BOTH same-named files in deterministic order.
        let by_name = filter_items(&candidates, "config");
        assert_eq!(by_name.len(), 3); // 2 files + NewNote
        let rels: Vec<&str> = by_name[..2]
            .iter()
            .map(|item| match item {
                QuickOpenItem::WorkspaceFile { relative_path, .. } => relative_path.as_str(),
                _ => panic!("expected workspace file"),
            })
            .collect();
        assert_eq!(rels, vec!["alpha/config.bin", "gamma/config.bin"]);

        // Searching with folder/file targets the exact folder and highlights both parts.
        let by_slash = filter_items(&candidates, "gamma/config");
        assert_eq!(by_slash.len(), 2);
        match &by_slash[0] {
            QuickOpenItem::WorkspaceFile {
                relative_path,
                name_matches,
                path_matches,
                ..
            } => {
                assert_eq!(relative_path, "gamma/config.bin");
                assert_eq!(path_matches, &vec![0, 1, 2, 3, 4]);
                assert_eq!(name_matches, &vec![0, 1, 2, 3, 4, 5]);
            }
            _ => panic!("expected workspace file"),
        }

        // Space-separated folder + filename (in either order) narrows to the exact file.
        let by_space = filter_items(&candidates, "alpha config");
        assert_eq!(by_space.len(), 2);
        match &by_space[0] {
            QuickOpenItem::WorkspaceFile { relative_path, .. } => assert_eq!(relative_path, "alpha/config.bin"),
            _ => panic!("expected workspace file"),
        }

        let by_space_rev = filter_items(&candidates, "config gamma");
        assert_eq!(by_space_rev.len(), 2);
        match &by_space_rev[0] {
            QuickOpenItem::WorkspaceFile { relative_path, .. } => assert_eq!(relative_path, "gamma/config.bin"),
            _ => panic!("expected workspace file"),
        }
    }

    #[test]
    fn test_filter_items_same_name_recent_and_workspace_files() {
        let candidates = vec![
            QuickOpenCandidate::RecentFile {
                path: PathBuf::from("/ws/dir_a/data.bin"),
                file_name: "data.bin".to_string(),
                detail: "dir_a".to_string(),
                format: None,
            },
            QuickOpenCandidate::WorkspaceFile {
                path: PathBuf::from("/ws/dir_b/data.bin"),
                file_name: "data.bin".to_string(),
                relative_path: "dir_b/data.bin".to_string(),
            },
        ];

        // Both files appear on filename query, with recent file ranked first on tie.
        let by_name = filter_items(&candidates, "data.bin");
        assert_eq!(by_name.len(), 3);
        assert!(matches!(&by_name[0], QuickOpenItem::RecentFile { detail, .. } if detail == "dir_a"));
        assert!(matches!(&by_name[1], QuickOpenItem::WorkspaceFile { dir_path, .. } if dir_path == "dir_b"));

        // Folder + name query works for both RecentFile and WorkspaceFile.
        let by_recent_folder = filter_items(&candidates, "dir_a/data");
        assert_eq!(by_recent_folder.len(), 2);
        match &by_recent_folder[0] {
            QuickOpenItem::RecentFile {
                detail,
                name_matches,
                detail_matches,
                ..
            } => {
                assert_eq!(detail, "dir_a");
                assert_eq!(detail_matches, &vec![0, 1, 2, 3, 4]);
                assert_eq!(name_matches, &vec![0, 1, 2, 3]);
            }
            _ => panic!("expected recent file"),
        }

        let by_ws_folder = filter_items(&candidates, "dir_b/data");
        assert_eq!(by_ws_folder.len(), 2);
        assert!(matches!(&by_ws_folder[0], QuickOpenItem::WorkspaceFile { dir_path, .. } if dir_path == "dir_b"));
    }

    #[test]
    fn test_filter_items_recent_folder_only_does_not_outrank_workspace_filename() {
        let candidates = vec![
            QuickOpenCandidate::RecentFile {
                path: PathBuf::from("/ws/dialogs/notes.bin"),
                file_name: "notes.bin".to_string(),
                detail: "dialogs".to_string(),
                format: None,
            },
            QuickOpenCandidate::WorkspaceFile {
                path: PathBuf::from("/ws/src/my_dialogs.bin"),
                file_name: "my_dialogs.bin".to_string(),
                relative_path: "src/my_dialogs.bin".to_string(),
            },
        ];

        let items = filter_items(&candidates, "dialogs");
        assert_eq!(items.len(), 3);
        assert!(matches!(&items[0], QuickOpenItem::WorkspaceFile { file_name, .. } if file_name == "my_dialogs.bin"));
        assert!(matches!(&items[1], QuickOpenItem::RecentFile { file_name, .. } if file_name == "notes.bin"));
    }

    #[test]
    fn test_collect_workspace_files() {
        let temp_dir = std::env::temp_dir().join(format!("xvw_test_quick_open_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(temp_dir.join("sub")).unwrap();
        std::fs::create_dir_all(temp_dir.join(".git")).unwrap();

        std::fs::write(temp_dir.join("root.txt"), "hello").unwrap();
        std::fs::write(temp_dir.join("sub/child.rs"), "fn main() {}").unwrap();
        std::fs::write(temp_dir.join(".git/config"), "git config").unwrap();

        let files = collect_workspace_files(&temp_dir, 100);
        assert_eq!(files.len(), 2);
        let names: Vec<String> = files.into_iter().map(|(_, _, name)| name).collect();
        assert!(names.contains(&"root.txt".to_string()));
        assert!(names.contains(&"child.rs".to_string()));
        assert!(!names.contains(&"config".to_string()));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_collect_workspace_files_preserves_same_name_across_folders_and_depth() {
        let temp_dir = std::env::temp_dir().join(format!("xvw_test_quick_open_dup_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        let deep_dir = temp_dir.join("a/b/c/d/e/f/g/h");
        std::fs::create_dir_all(temp_dir.join("dir_a")).unwrap();
        std::fs::create_dir_all(temp_dir.join("dir_b")).unwrap();
        std::fs::create_dir_all(&deep_dir).unwrap();

        std::fs::write(temp_dir.join("dir_a/config.bin"), "a").unwrap();
        std::fs::write(temp_dir.join("dir_b/config.bin"), "b").unwrap();
        std::fs::write(deep_dir.join("config.bin"), "deep").unwrap();

        let files = collect_workspace_files(&temp_dir, 100);
        let rel_paths: Vec<String> = files.into_iter().map(|(_, rel, _)| rel.replace('\\', "/")).collect();
        assert_eq!(rel_paths.len(), 3);
        assert!(rel_paths.contains(&"dir_a/config.bin".to_string()));
        assert!(rel_paths.contains(&"dir_b/config.bin".to_string()));
        assert!(rel_paths.contains(&"a/b/c/d/e/f/g/h/config.bin".to_string()));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_collect_workspace_files_bfs_reaches_sibling_folders_before_deep_subtree() {
        let temp_dir = std::env::temp_dir().join(format!("xvw_test_quick_open_bfs_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(temp_dir.join("a_folder/nested/deeper")).unwrap();
        std::fs::create_dir_all(temp_dir.join("z_folder")).unwrap();

        std::fs::write(temp_dir.join("a_folder/shared.bin"), "a").unwrap();
        for i in 0..5 {
            std::fs::write(temp_dir.join(format!("a_folder/nested/deeper/deep_{i}.bin")), "d").unwrap();
        }
        std::fs::write(temp_dir.join("z_folder/shared.bin"), "z").unwrap();

        // With BFS and max_files = 2, both shallow sibling files are found before deeper files.
        let files = collect_workspace_files(&temp_dir, 2);
        let rel_paths: Vec<String> = files.into_iter().map(|(_, rel, _)| rel.replace('\\', "/")).collect();
        assert_eq!(rel_paths, vec!["a_folder/shared.bin".to_string(), "z_folder/shared.bin".to_string()]);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_deduplicate_workspace_files_keeps_same_name_in_different_folders() {
        let temp_dir = std::env::temp_dir().join(format!("xvw_test_quick_open_dedup_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(temp_dir.join("dir_a")).unwrap();
        std::fs::create_dir_all(temp_dir.join("dir_b")).unwrap();

        let file_a = temp_dir.join("dir_a/data.bin");
        let file_b = temp_dir.join("dir_b/data.bin");
        std::fs::write(&file_a, "a").unwrap();
        std::fs::write(&file_b, "b").unwrap();

        let canonical_a = file_a.canonicalize().unwrap();
        let mut seen_recent = HashSet::new();
        seen_recent.insert(canonical_a);

        let files = collect_workspace_files(&temp_dir, 100);
        let ws_candidates = deduplicate_workspace_files(files, &seen_recent);
        assert_eq!(ws_candidates.len(), 1);
        match &ws_candidates[0] {
            QuickOpenCandidate::WorkspaceFile { file_name, relative_path, .. } => {
                assert_eq!(file_name, "data.bin");
                assert_eq!(relative_path.replace('\\', "/"), "dir_b/data.bin");
            }
            _ => panic!("expected workspace file"),
        }

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_parent_dir_of_path_and_recent_file_detail() {
        assert_eq!(parent_dir_of_path("main.rs"), "");
        assert_eq!(parent_dir_of_path("src/ui/dialogs/quick_open_modal.rs"), "src/ui/dialogs");
        assert_eq!(parent_dir_of_path(r"src\ui\mod.rs"), r"src\ui");
        assert_eq!(parent_dir_of_path("/hosts"), "/");

        let root = PathBuf::from("/workspace");
        let nested = PathBuf::from("/workspace/src/ui/mod.rs");
        let at_root = PathBuf::from("/workspace/Cargo.toml");
        let outside = PathBuf::from("/other/dir/sample.bin");

        assert_eq!(recent_file_detail(&nested, &nested, Some(&root), Some(&root)).replace('\\', "/"), "src/ui");
        assert_eq!(recent_file_detail(&at_root, &at_root, Some(&root), Some(&root)), "");
        assert_eq!(
            recent_file_detail(&outside, &outside, Some(&root), Some(&root)).replace('\\', "/"),
            "/other/dir"
        );
        assert_eq!(recent_file_detail(&outside, &outside, None, None).replace('\\', "/"), "/other/dir");
    }

    #[test]
    fn test_quick_open_row_heights_and_container_height_snapping() {
        use super::compute_quick_open_row_heights;
        use crate::ui::dialogs::common::{PALETTE_LIST_HEIGHT, PALETTE_LIST_PADDING_REM, compute_palette_list_height, snap_to_device_pixel};

        for scale in [1.0_f32, 1.25, 1.5, 2.0] {
            let heights = compute_quick_open_row_heights(3, 16.0, scale);
            assert_eq!(heights.len(), 3);
            let expected_row = snap_to_device_pixel(36.0, scale);
            assert!(heights.iter().all(|&h| h == expected_row));

            let expected_pad = snap_to_device_pixel(16.0 * PALETTE_LIST_PADDING_REM, scale);
            let container_h = compute_palette_list_height(&heights, 16.0, scale);
            assert!((container_h - (expected_row * 3.0 + expected_pad * 2.0)).abs() < 1e-4);
        }

        // Large lists cap at PALETTE_LIST_HEIGHT
        let many_heights = compute_quick_open_row_heights(60, 16.0, 1.0);
        assert_eq!(compute_palette_list_height(&many_heights, 16.0, 1.0), PALETTE_LIST_HEIGHT);
    }

    #[test]
    fn test_clamp_selection_for_len() {
        use super::clamp_selection_for_len;

        assert_eq!(clamp_selection_for_len(None, 0), None);
        assert_eq!(clamp_selection_for_len(Some(0), 0), None);
        assert_eq!(clamp_selection_for_len(Some(5), 0), None);

        assert_eq!(clamp_selection_for_len(None, 10), Some(0));
        // Preserves in-bounds selection when async candidates append
        assert_eq!(clamp_selection_for_len(Some(4), 10), Some(4));
        assert_eq!(clamp_selection_for_len(Some(4), 25), Some(4));
        // Clamps out-of-bounds selection when filtered list shrinks
        assert_eq!(clamp_selection_for_len(Some(9), 3), Some(2));
    }

    #[test]
    fn test_quick_open_navigation_visibility_and_zero_drift() {
        use super::{clamp_selection_for_len, compute_quick_open_row_heights};
        use crate::ui::dialogs::common::{
            PALETTE_LIST_HEIGHT, PALETTE_LIST_PADDING_REM, nearest_scroll_offset, page_selectable_index, snap_to_device_pixel, step_selectable_index,
        };

        let assert_visible = |row_heights: &[f32], target: usize, scroll_y: f32, viewport_height: f32, ctx: &str| {
            let top: f32 = row_heights[..target].iter().sum();
            let bottom = top + row_heights[target];
            let screen_top = top + scroll_y;
            let screen_bottom = bottom + scroll_y;
            assert!(
                screen_top >= -1e-3 && screen_bottom <= viewport_height + 1e-3,
                "{ctx}: row {target} [{screen_top}, {screen_bottom}] out of viewport [0, {viewport_height}] (scroll_y={scroll_y})"
            );
        };

        let rem_size = 16.0;
        let scale = 1.0;
        let pad = snap_to_device_pixel(rem_size * PALETTE_LIST_PADDING_REM, scale);
        let viewport_height = PALETTE_LIST_HEIGHT - pad * 2.0;

        let count = 60;
        let row_heights = compute_quick_open_row_heights(count, rem_size, scale);
        let mut selected = clamp_selection_for_len(None, count).expect("initial selection");
        let mut scroll_y = nearest_scroll_offset(&row_heights, selected, 0.0, viewport_height);
        assert_visible(&row_heights, selected, scroll_y, viewport_height, "initial");

        // Walk UP through all 60 items (starting with wrap from 0 -> 59)
        for step in 0..=count {
            selected = step_selectable_index(count, Some(selected), -1, |_| true).expect("step up");
            scroll_y = nearest_scroll_offset(&row_heights, selected, scroll_y, viewport_height);
            let ctx = format!("up#{step}");
            assert_visible(&row_heights, selected, scroll_y, viewport_height, &ctx);

            // Simulate repeated idle redraws (e.g. 500ms caret blink): zero drift
            let idle_scroll_y = nearest_scroll_offset(&row_heights, selected, scroll_y, viewport_height);
            assert_eq!(idle_scroll_y, scroll_y, "{ctx}: scroll offset drifted on idle redraw");
        }

        // Walk DOWN through all 60 items
        for step in 0..=count {
            selected = step_selectable_index(count, Some(selected), 1, |_| true).expect("step down");
            scroll_y = nearest_scroll_offset(&row_heights, selected, scroll_y, viewport_height);
            assert_visible(&row_heights, selected, scroll_y, viewport_height, &format!("down#{step}"));
        }

        // PageDown to bottom then PageUp to top
        for _ in 0..20 {
            selected = page_selectable_index(&row_heights, Some(selected), viewport_height, 1, |_| true).expect("page down");
            scroll_y = nearest_scroll_offset(&row_heights, selected, scroll_y, viewport_height);
            assert_visible(&row_heights, selected, scroll_y, viewport_height, "page_down");
        }
        assert_eq!(selected, count - 1);

        for _ in 0..20 {
            selected = page_selectable_index(&row_heights, Some(selected), viewport_height, -1, |_| true).expect("page up");
            scroll_y = nearest_scroll_offset(&row_heights, selected, scroll_y, viewport_height);
            assert_visible(&row_heights, selected, scroll_y, viewport_height, "page_up");
        }
        assert_eq!(selected, 0);

        // Wheel away while a single item is selected, then press Up to recover it into view
        let single_heights = compute_quick_open_row_heights(1, rem_size, scale);
        let recovered = step_selectable_index(1, Some(0), -1, |_| true).expect("single item");
        assert_eq!(recovered, 0);
        let recovered_scroll = nearest_scroll_offset(&single_heights, recovered, -100.0, viewport_height);
        assert_visible(&single_heights, recovered, recovered_scroll, viewport_height, "single_recovery");
    }
}
