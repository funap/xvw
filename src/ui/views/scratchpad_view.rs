use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::core::format::HexCase;
use crate::settings::language::Language;
use crate::settings::{DEFAULT_SCRATCHPAD_PANEL_WIDTH, DEFAULT_SPLIT_RATIO, MAX_SPLIT_RATIO, MIN_SPLIT_RATIO, ScratchpadSettings};
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable, StyledExt, WindowExt as _,
    button::{Button, ButtonVariants},
    dock::{Panel, PanelControl, PanelEvent},
    input::{self, DefinitionProvider, Editor, EditorState, Rope, RopeExt as _},
    menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu},
    resizable::{ResizablePanelEvent, ResizableState, h_resizable, resizable_panel},
    text::{FrontmatterPlugin, MarkdownExtensions, SelectionFormat, TextView, TextViewState},
    tooltip::Tooltip,
};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;

actions!(scratchpad_view, [Dismiss]);

/// Definition provider that recognizes offset-like tokens (e.g. `0x1040`, `0x1000..0x1040`, `@0x300`, `#0x300`)
/// and provides Go-to-Definition navigation and Cmd-hover pointing hand cursor.
struct ScratchpadOffsetDefinitionProvider;

impl DefinitionProvider for ScratchpadOffsetDefinitionProvider {
    fn definitions(&self, text: &Rope, offset: usize, _window: &mut Window, cx: &mut App) -> Task<anyhow::Result<Vec<lsp_types::LocationLink>>> {
        let (line_start, line_str, rel_offset) = extract_line_for_hover(text, offset);
        if let Some((rel_range, target)) = crate::core::offset_link::find_offset_token_at(&line_str, rel_offset) {
            let range = (line_start + rel_range.start)..(line_start + rel_range.end);
            let start_pos = text.offset_to_position(range.start);
            let end_pos = text.offset_to_position(range.end);
            let lsp_range = lsp_types::Range::new(start_pos, end_pos);
            let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();

            let target_str = match target {
                crate::core::offset_link::OffsetLinkTarget::Offset(off) => hex_case.format_prefixed(off),
                crate::core::offset_link::OffsetLinkTarget::Range(r) => {
                    let end_inclusive = r.end.saturating_sub(1);
                    format!("{}..{}", hex_case.format_prefixed(r.start), hex_case.format_prefixed(end_inclusive))
                }
            };

            let uri_str = format!("offset:{}", target_str);
            if let Ok(target_uri) = uri_str.parse::<lsp_types::Uri>() {
                let link = lsp_types::LocationLink {
                    origin_selection_range: Some(lsp_range),
                    target_uri,
                    target_range: lsp_range,
                    target_selection_range: lsp_range,
                };
                return Task::ready(Ok(vec![link]));
            }
        }

        Task::ready(Ok(vec![]))
    }
}

use crate::ui::icon::IconName;

const CONTEXT: &str = "ScratchpadView";
pub const DEFAULT_SCRATCHPAD_CONTENT: &str = "# Scratchpad\n";

/// Returns default scratchpad markdown content linking to `target_file` in its YAML frontmatter,
/// or simple markdown if `target_file` is None.
pub fn default_content_for_target(target_file: Option<&Path>, custom_title: Option<&str>) -> String {
    crate::service::ScratchService::format_scratch_content(target_file, custom_title)
}

/// Returns default scratchpad markdown content for the given file name,
/// or falls back to `# Scratchpad\n` if no file name is provided.
#[allow(dead_code)]
pub fn default_content_for(file_name: Option<&str>) -> String {
    if let Some(name) = file_name.map(str::trim).filter(|s| !s.is_empty()) {
        format!("# {name}\n")
    } else {
        DEFAULT_SCRATCHPAD_CONTENT.to_string()
    }
}

pub use crate::core::scratch::ScratchpadMode;

/// Pure helper calculating line count, word count, and character count for a text buffer.
pub fn calculate_text_stats(text: &str) -> (usize, usize, usize) {
    if text.is_empty() {
        return (0, 0, 0);
    }
    let lines = text.lines().count().max(1);
    let words = text.split_whitespace().count();
    let chars = text.chars().count();
    (lines, words, chars)
}

/// Formats a count with singular/plural noun labels for the scratchpad footer.
#[cfg(test)]
fn format_count_label(count: usize, singular: &'static str, plural: &'static str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

fn default_scratchpad_title(id: usize) -> String {
    t!("scratchpad.default_title", id = id).into_owned()
}

/// Returns whether an `InputEvent::Change` callback should process the update.
fn should_handle_editor_change(suppress_editor_change: bool) -> bool {
    !suppress_editor_change
}

/// Returns whether `load_file` may replace the active scratchpad contents.
fn can_proceed_with_load(is_dirty: bool, save_succeeded: bool) -> bool {
    !is_dirty || save_succeeded
}

/// Dropdown menu anchor used by the compact scratchpad switcher in horizontal dock mode.
fn horizontal_switcher_anchor() -> Anchor {
    Anchor::BottomRight
}

/// Builds the tooltip string for the scratchpad switcher button.
fn build_switcher_tooltip(title: &str, filename: &str, is_horizontal_docked: bool, target_file_tooltip: Option<&str>, switch_tooltip: &str) -> String {
    if is_horizontal_docked {
        if let Some(tt) = target_file_tooltip {
            format!("{title} ({filename}) — {tt} — {switch_tooltip}")
        } else {
            format!("{title} ({filename}) — {switch_tooltip}")
        }
    } else if let Some(tt) = target_file_tooltip {
        tt.to_string()
    } else {
        switch_tooltip.to_string()
    }
}

/// Computes the left pane width in Split mode from container width and `split_ratio`.
fn resolve_split_left_width(container_width: f32, split_ratio: f32, min_width: f32) -> f32 {
    let max_left = (container_width - min_width).max(min_width);
    (container_width * split_ratio).clamp(min_width, max_left)
}

/// Extracts only the hovered line from `text` along with its byte start offset and relative cursor offset.
fn extract_line_for_hover(text: &Rope, offset: usize) -> (usize, String, usize) {
    let safe_offset = offset.min(text.len());
    let point = text.offset_to_point(safe_offset);
    let line_start = text.line_start_offset(point.row);
    let line_str = text.slice_line(point.row).to_string();
    let rel_offset = safe_offset.saturating_sub(line_start).min(line_str.len());
    (line_start, line_str, rel_offset)
}

pub struct ScratchpadView {
    id: usize,
    file_path: PathBuf,
    title: String,
    target_file: Option<PathBuf>,
    cached_content: String,
    cached_stats: (usize, usize, usize),
    preview_dirty: bool,
    suppress_editor_change: bool,
    content_generation: u64,
    cached_scratches: Vec<crate::service::scratch_service::ScratchEntry>,
    scratches_refresh_task: Option<Task<()>>,
    debounce_task: Option<Task<()>>,
    is_dirty: bool,
    exists_on_disk: bool,
    save_error: Option<String>,
    focus_handle: FocusHandle,
    editor: Entity<EditorState>,
    text_view_state: Entity<TextViewState>,
    mode: ScratchpadMode,
    split_state: Entity<ResizableState>,
    split_ratio: f32,
    split_width: Option<f32>,
    is_docked: bool,
    orientation: crate::core::panel_layout::PanelOrientation,
    _subscriptions: Vec<Subscription>,
}

impl ScratchpadView {
    #[allow(dead_code)]
    pub fn new(id: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new_with_target_path(id, None, window, cx)
    }

    pub fn new_with_target_path(id: usize, target_path: Option<&Path>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let file_path = crate::service::ScratchService::scratch_file_path(id).unwrap_or_else(|| PathBuf::from(format!("scratch_{id}.md")));
        let content = if file_path.exists() {
            crate::service::ScratchService::load_scratch(&file_path).unwrap_or_else(|_| default_content_for_target(target_path, None))
        } else {
            default_content_for_target(target_path, None)
        };
        Self::new_with_file(id, file_path, content, window, cx)
    }

    #[deprecated(note = "Use new_with_target_path instead")]
    #[allow(dead_code)]
    pub fn new_with_target_file(id: usize, target_file: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new_with_target_path(id, target_file.map(Path::new), window, cx)
    }

    pub fn new_with_file(id: usize, file_path: PathBuf, content: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let title = crate::service::ScratchService::extract_title(&content).unwrap_or_else(|| default_scratchpad_title(id));
        let target_file = crate::service::ScratchService::extract_target_file(&content);
        let cached_stats = calculate_text_stats(&content);
        let cached_content = content.clone();
        let focus_handle = cx.focus_handle();
        let scratchpad_weak = cx.weak_entity();
        let editor = cx.new(|cx| {
            let mut state = EditorState::new(window, cx).language("markdown");
            state.set_value(content.clone(), window, cx);
            state.lsp_mut().definition_provider = Some(Rc::new(ScratchpadOffsetDefinitionProvider));
            let scratchpad_weak = scratchpad_weak.clone();
            state.lsp_mut().show_document = Some(Rc::new(move |params, window, cx| {
                let uri_str = params.uri.to_string();
                let target = uri_str.strip_prefix("offset:").unwrap_or(&uri_str);
                if crate::core::offset_link::parse_offset_link(target).is_some() {
                    let target_file = scratchpad_weak.upgrade().and_then(|sp| sp.read(cx).target_file());
                    window.dispatch_action(
                        Box::new(crate::actions::NavigateToOffset {
                            target: target.to_string(),
                            target_file,
                        }),
                        cx,
                    );
                    true
                } else {
                    false
                }
            }));
            state
        });
        let text_view_state = cx.new(|cx| TextViewState::markdown(&content, cx));

        let mut subscriptions = Vec::new();

        let sub_editor = cx.subscribe_in(&editor, window, |this, editor, event: &input::InputEvent, _window, cx| {
            if let input::InputEvent::Change = event {
                if !should_handle_editor_change(this.suppress_editor_change) {
                    return;
                }
                let content = editor.read(cx).value().to_string();
                this.cached_stats = calculate_text_stats(&content);
                this.cached_content = content.clone();
                this.title = crate::service::ScratchService::extract_title(&content).unwrap_or_else(|| default_scratchpad_title(this.id));
                this.target_file = crate::service::ScratchService::extract_target_file(&content);
                this.is_dirty = true;
                this.save_error = None;
                this.content_generation = this.content_generation.wrapping_add(1);
                if this.mode == ScratchpadMode::Edit {
                    this.preview_dirty = true;
                } else {
                    this.preview_dirty = false;
                    this.text_view_state.update(cx, |tv, cx| {
                        tv.set_text(&content, cx);
                    });
                }
                this.schedule_auto_save(cx);
                cx.notify();
            }
        });
        subscriptions.push(sub_editor);

        let (initial_mode, initial_split_ratio, initial_split_width) = if cx.has_global::<ScratchpadSettings>() {
            let settings = cx.global::<ScratchpadSettings>();
            (settings.mode, settings.split_ratio, settings.split_width)
        } else {
            (ScratchpadMode::default(), DEFAULT_SPLIT_RATIO, None)
        };
        let split_state = cx.new(|_| ResizableState::default());

        let sub_split = cx.subscribe(&split_state, |this, state, _: &ResizablePanelEvent, cx| {
            let sizes = state.read(cx).sizes();
            if sizes.len() >= 2 {
                let left = sizes[0].as_f32();
                let right = sizes[1].as_f32();
                let total = left + right;
                if total > 0.0 {
                    let ratio = (left / total).clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO);
                    this.on_split_resized(ratio, left, cx);
                }
            }
        });
        subscriptions.push(sub_split);

        let sub_language = cx.observe_global::<Language>(|this, cx| {
            this.title = crate::service::ScratchService::extract_title(&this.cached_content).unwrap_or_else(|| default_scratchpad_title(this.id));
            cx.notify();
        });
        subscriptions.push(sub_language);

        if cx.has_global::<ScratchpadSettings>() {
            let current = cx.global::<ScratchpadSettings>().last_open_file.clone();
            if current.as_ref() != Some(&file_path) {
                cx.update_global::<ScratchpadSettings, _>(|settings, _| {
                    settings.set_last_open_file(Some(file_path.clone()));
                });
                crate::settings::save_current(cx);
            }
        }

        let exists_on_disk = file_path.exists();

        let mut view = Self {
            id,
            file_path,
            title,
            target_file,
            cached_content,
            cached_stats,
            preview_dirty: false,
            suppress_editor_change: false,
            content_generation: 0,
            cached_scratches: Vec::new(),
            scratches_refresh_task: None,
            debounce_task: None,
            is_dirty: false,
            exists_on_disk,
            save_error: None,
            focus_handle,
            editor,
            text_view_state,
            mode: initial_mode,
            split_state,
            split_ratio: initial_split_ratio,
            split_width: initial_split_width,
            is_docked: false,
            orientation: crate::core::panel_layout::PanelOrientation::Vertical,
            _subscriptions: subscriptions,
        };
        view.refresh_scratches_async(cx);
        view
    }

    pub fn set_is_docked(&mut self, is_docked: bool) {
        self.is_docked = is_docked;
    }

    pub fn set_orientation(&mut self, orientation: crate::core::panel_layout::PanelOrientation, cx: &mut Context<Self>) {
        if self.orientation != orientation {
            self.orientation = orientation;
            cx.notify();
        }
    }

    #[allow(dead_code)]
    pub fn new_with_content(id: usize, content: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let file_path = crate::service::ScratchService::scratch_file_path(id).unwrap_or_else(|| PathBuf::from(format!("scratch_{id}.md")));
        Self::new_with_file(id, file_path, content, window, cx)
    }

    /// Loads a new scratchpad file into the active view, saving any unsaved changes first.
    pub fn load_file(&mut self, id: usize, file_path: PathBuf, content: String, window: &mut Window, cx: &mut Context<Self>) {
        let was_dirty = self.is_dirty;
        let saved = self.save_sync();
        if saved {
            crate::ui::menus::update_application_menus(cx);
        }
        if !can_proceed_with_load(was_dirty, saved) {
            if let Some(err) = &self.save_error {
                window.push_notification(
                    crate::ui::notification::error(t!("view.scratchpad.save_failed_notify", detail = err).into_owned()),
                    cx,
                );
            }
            cx.notify();
            return;
        }
        self.id = id;
        self.exists_on_disk = file_path.exists();
        self.file_path = file_path.clone();
        self.title = crate::service::ScratchService::extract_title(&content).unwrap_or_else(|| default_scratchpad_title(id));
        self.target_file = crate::service::ScratchService::extract_target_file(&content);
        self.cached_stats = calculate_text_stats(&content);
        self.cached_content = content.clone();
        self.content_generation = self.content_generation.wrapping_add(1);
        self.is_dirty = false;
        self.save_error = None;
        self.debounce_task = None;
        self.suppress_editor_change = true;
        self.editor.update(cx, |ed, cx| {
            ed.set_value(content.clone(), window, cx);
        });
        self.suppress_editor_change = false;
        if self.mode == ScratchpadMode::Edit {
            self.preview_dirty = true;
        } else {
            self.preview_dirty = false;
            self.text_view_state.update(cx, |tv, cx| {
                tv.set_text(&content, cx);
            });
        }

        if cx.has_global::<ScratchpadSettings>() {
            cx.update_global::<ScratchpadSettings, _>(|settings, _| {
                settings.set_last_open_file(Some(file_path));
            });
            crate::settings::save_current(cx);
        }

        self.refresh_scratches_async(cx);
        cx.notify();
    }

    #[allow(dead_code)]
    pub fn id(&self) -> usize {
        self.id
    }

    pub fn file_path(&self) -> &Path {
        &self.file_path
    }

    pub fn title_str(&self) -> &str {
        &self.title
    }

    /// Returns the target binary file linked to this scratchpad in its YAML frontmatter, if any.
    pub fn target_file(&self) -> Option<PathBuf> {
        self.target_file.clone()
    }

    /// Returns a reference to the target binary file path linked to this scratchpad, if any.
    pub fn target_file_path(&self) -> Option<&Path> {
        self.target_file.as_deref()
    }

    #[allow(dead_code)]
    pub fn is_dirty(&self) -> bool {
        self.is_dirty
    }

    /// Returns true if this scratchpad has not been modified and has not been saved to disk.
    pub fn is_untouched(&self) -> bool {
        !self.is_dirty && self.save_error.is_none() && !self.exists_on_disk
    }

    fn refresh_scratches_async(&mut self, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            let entries = cx
                .background_executor()
                .spawn(async move { crate::service::ScratchService::list_scratches() })
                .await;
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| {
                    this.scratches_refresh_task = None;
                    this.cached_scratches = entries;
                    cx.notify();
                });
            }
        });
        self.scratches_refresh_task = Some(task);
    }

    fn schedule_auto_save(&mut self, cx: &mut Context<Self>) {
        self.debounce_task = None;
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
            let Some(snapshot) = this.upgrade().and_then(|entity| {
                entity.read_with(cx, |this, _| {
                    if !this.is_dirty {
                        return None;
                    }
                    Some((this.file_path.clone(), this.cached_content.clone(), this.content_generation))
                })
            }) else {
                return;
            };
            let (path, content, generation) = snapshot;
            let save_path = path.clone();
            let result = cx
                .background_executor()
                .spawn(async move { crate::service::ScratchService::save_scratch_atomic(&save_path, &content) })
                .await;
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| {
                    if this.file_path != path {
                        return;
                    }
                    match result {
                        Ok(()) => {
                            this.exists_on_disk = true;
                            if this.content_generation == generation {
                                this.is_dirty = false;
                                this.save_error = None;
                            }
                            crate::ui::menus::update_application_menus(cx);
                            this.refresh_scratches_async(cx);
                        }
                        Err(e) => {
                            let detail = crate::ui::i18n::errors::format_scratch_service_error(&e);
                            eprintln!("Failed to save scratchpad to {}: {}", path.display(), detail);
                            if this.content_generation == generation {
                                this.save_error = Some(detail);
                            }
                        }
                    }
                    cx.notify();
                });
            }
        });
        self.debounce_task = Some(task);
    }

    pub fn save_sync(&mut self) -> bool {
        if !self.is_dirty {
            return false;
        }
        if let Err(e) = crate::service::ScratchService::save_scratch_atomic(&self.file_path, &self.cached_content) {
            let detail = crate::ui::i18n::errors::format_scratch_service_error(&e);
            eprintln!("Failed to save scratchpad to {}: {}", self.file_path.display(), detail);
            self.save_error = Some(detail);
            false
        } else {
            self.is_dirty = false;
            self.exists_on_disk = true;
            self.save_error = None;
            true
        }
    }

    pub fn mark_deleted(&mut self) {
        self.is_dirty = false;
        self.exists_on_disk = false;
        self.save_error = None;
        self.debounce_task = None;
        self.content_generation = self.content_generation.wrapping_add(1);
    }

    #[allow(dead_code)]
    pub fn mode(&self) -> ScratchpadMode {
        self.mode
    }

    #[allow(dead_code)]
    pub fn split_ratio(&self) -> f32 {
        self.split_ratio
    }

    #[allow(dead_code)]
    pub fn split_width(&self) -> Option<f32> {
        self.split_width
    }

    pub fn on_split_resized(&mut self, ratio: f32, left_px: f32, cx: &mut Context<Self>) {
        if (self.split_ratio - ratio).abs() < 1e-4 && self.split_width == Some(left_px) {
            return;
        }
        self.split_ratio = ratio;
        self.split_width = Some(left_px);
        if cx.has_global::<ScratchpadSettings>() {
            cx.update_global::<ScratchpadSettings, _>(|settings, _| {
                settings.set_split_ratio(ratio, Some(left_px));
            });
            crate::settings::save_current(cx);
        }
        cx.notify();
    }

    fn sync_preview_if_dirty(&mut self, cx: &mut Context<Self>) {
        if self.mode != ScratchpadMode::Edit && self.preview_dirty {
            let content = self.cached_content.clone();
            self.preview_dirty = false;
            self.text_view_state.update(cx, |tv, cx| {
                tv.set_text(&content, cx);
            });
        }
    }

    pub fn set_mode(&mut self, mode: ScratchpadMode, cx: &mut Context<Self>) {
        if self.mode != mode {
            self.mode = mode;
            self.sync_preview_if_dirty(cx);
            if cx.has_global::<ScratchpadSettings>() {
                cx.update_global::<ScratchpadSettings, _>(|settings, _| {
                    settings.set_mode(mode);
                });
                crate::settings::save_current(cx);
            }
            cx.notify();
        }
    }

    /// Switches scratchpad mode while preserving focus across `Edit`/`Split`/`Preview` transitions.
    pub fn set_mode_in(&mut self, mode: ScratchpadMode, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode == mode {
            return;
        }
        let had_focus = self.focus_handle.contains_focused(window, cx) || self.editor.read(cx).focus_handle(cx).is_focused(window);
        self.set_mode(mode, cx);
        if had_focus {
            self.focus(window, cx);
        }
    }

    /// Cycles the scratchpad mode between Edit, Split, and Preview.
    #[allow(dead_code)]
    pub fn cycle_mode(&mut self, cx: &mut Context<Self>) {
        let next_mode = self.mode.next();
        self.set_mode(next_mode, cx);
    }

    /// Cycles scratchpad mode while preserving focus so repeated `Cmd/Ctrl+E` round-trips work.
    pub fn cycle_mode_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next_mode = self.mode.next();
        self.set_mode_in(next_mode, window, cx);
    }

    /// Inserts text at the editor's current cursor position or replaces active selection,
    /// syncing cached content, preview, and triggering debounced auto-save.
    pub fn insert_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode == ScratchpadMode::Preview {
            self.set_mode_in(ScratchpadMode::Edit, window, cx);
        }

        self.suppress_editor_change = true;
        self.editor.update(cx, |ed, cx| {
            ed.insert(text, window, cx);
            ed.focus(window, cx);
        });
        self.suppress_editor_change = false;
        let content = self.editor.read(cx).value().to_string();
        self.cached_stats = calculate_text_stats(&content);
        self.cached_content = content.clone();
        self.title = crate::service::ScratchService::extract_title(&content).unwrap_or_else(|| default_scratchpad_title(self.id));
        self.target_file = crate::service::ScratchService::extract_target_file(&content);
        self.is_dirty = true;
        self.save_error = None;
        self.content_generation = self.content_generation.wrapping_add(1);
        if self.mode == ScratchpadMode::Edit {
            self.preview_dirty = true;
        } else {
            self.preview_dirty = false;
            self.text_view_state.update(cx, |tv, cx| {
                tv.set_text(&content, cx);
            });
        }
        self.schedule_auto_save(cx);
        cx.notify();
    }

    pub fn content(&self, cx: &App) -> String {
        self.editor.read(cx).value().to_string()
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode == ScratchpadMode::Preview {
            self.focus_handle.focus(window, cx);
        } else {
            self.editor.update(cx, |ed, cx| {
                ed.focus(window, cx);
            });
        }
    }

    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        window.dispatch_action(Box::new(crate::actions::FocusHexView), cx);
    }

    fn render_text_view(&self) -> TextView {
        let target_file = self.target_file();
        TextView::new(&self.text_view_state)
            .size_full()
            .selectable(true)
            .selection_format(SelectionFormat::Source)
            .scrollable(true)
            .markdown_extensions(MarkdownExtensions::default().frontmatter())
            .plugin(FrontmatterPlugin::new())
            .code_block_actions(|code_block, _window, _cx| {
                let code = code_block.code().to_string();
                Button::new("copy-code")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Copy)
                    .tooltip(t!("view.scratchpad.copy_code_tooltip").into_owned())
                    .on_click(move |_event, window, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(code.clone()));
                        window.push_notification(crate::ui::notification::info(t!("view.scratchpad.copied_code").into_owned()), cx);
                    })
            })
            .table_actions(|table, _window, _cx| {
                let md = table.markdown.clone();
                div().flex().justify_end().pt_1().child(
                    Button::new("copy-table")
                        .ghost()
                        .xsmall()
                        .icon(IconName::Copy)
                        .label(t!("view.scratchpad.copy_table_btn").into_owned())
                        .on_click(move |_event, window, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(md.clone()));
                            window.push_notification(crate::ui::notification::info(t!("view.scratchpad.copied_table").into_owned()), cx);
                        }),
                )
            })
            .on_link_click(move |url, _event, window, cx| {
                if crate::core::offset_link::parse_offset_link(url.as_ref()).is_some() {
                    window.dispatch_action(
                        Box::new(crate::actions::NavigateToOffset {
                            target: url.to_string(),
                            target_file: target_file.clone(),
                        }),
                        cx,
                    );
                } else {
                    cx.open_url(url.as_ref());
                }
            })
    }

    fn build_scratchpad_context_menu(
        &self,
        is_editable: bool,
        cx: &Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let action_focus = if is_editable {
            self.editor.read(cx).focus_handle(cx)
        } else {
            self.focus_handle.clone()
        };
        move |menu, window, cx| {
            let insert_disabled = !crate::ui::menus::last_menu_state().has_any_editor;
            let menu = menu.action_context(action_focus.clone());
            let menu = if is_editable {
                menu.menu(t!("menu.edit.cut").into_owned(), Box::new(input::Cut))
                    .menu(t!("menu.edit.copy").into_owned(), Box::new(input::Copy))
                    .menu(t!("menu.edit.paste").into_owned(), Box::new(input::Paste))
                    .menu(t!("menu.edit.select_all").into_owned(), Box::new(input::SelectAll))
                    .separator()
            } else {
                menu
            };
            menu.submenu(
                t!("view.scratchpad.menu_insert_from_editor").into_owned(),
                window,
                cx,
                move |menu, _window, _cx| {
                    menu.menu_with_icon_and_disabled(
                        t!("menu.scratch.as_offset").into_owned(),
                        IconName::Hash,
                        Box::new(crate::actions::InsertActiveOffsetOnly),
                        insert_disabled,
                    )
                    .menu_with_icon_and_disabled(
                        t!("menu.scratch.as_hex_bytes").into_owned(),
                        IconName::Binary,
                        Box::new(crate::actions::InsertActiveHexBytes),
                        insert_disabled,
                    )
                    .menu_with_icon_and_disabled(
                        t!("menu.scratch.as_text_string").into_owned(),
                        IconName::FileText,
                        Box::new(crate::actions::InsertActiveText),
                        insert_disabled,
                    )
                },
            )
            .separator()
            .menu_with_icon(
                t!("menu.scratch.new_scratchpad").into_owned(),
                IconName::Plus,
                Box::new(crate::actions::NewScratchpad),
            )
            .menu_with_icon(
                t!("menu.scratch.export_scratchpad_as").into_owned(),
                IconName::HardDriveDownload,
                Box::new(crate::actions::ExportScratchpadAs),
            )
        }
    }
}

impl Render for ScratchpadView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mode = self.mode;

        let filename_str = self.file_path.file_name().and_then(|n| n.to_str()).unwrap_or("scratch.md").to_string();
        let current_file_path = self.file_path.clone();

        let title_str = self.title.clone();
        let target_file_opt = self.target_file_path();
        let target_file_name = target_file_opt.and_then(|p| p.file_name()).and_then(|n| n.to_str()).map(|s| s.to_string());
        let target_file_tooltip = target_file_opt.map(|p| t!("view.scratchpad.linked_binary_tooltip", path = p.display()).into_owned());

        let switcher_shortcut = if cfg!(target_os = "macos") { "⌘P" } else { "Ctrl+P" };
        let mode_shortcut = if cfg!(target_os = "macos") { "⌘E" } else { "Ctrl+E" };

        let is_horizontal_docked = self.is_docked && self.orientation == crate::core::panel_layout::PanelOrientation::Horizontal;
        let switch_tooltip = t!("view.scratchpad.switch_tooltip", shortcut = switcher_shortcut).into_owned();
        let switcher_tooltip = build_switcher_tooltip(&title_str, &filename_str, is_horizontal_docked, target_file_tooltip.as_deref(), &switch_tooltip);

        let cached_recent = self.cached_scratches.clone();
        let view_weak = cx.weak_entity();
        let switcher_menu_builder = move |menu: PopupMenu, window: &mut Window, _cx: &mut Context<PopupMenu>| {
            let weak_for_refresh = view_weak.clone();
            window.defer(_cx, move |_, cx| {
                let _ = weak_for_refresh.update(cx, |this, cx| {
                    this.refresh_scratches_async(cx);
                });
            });
            let recent = cached_recent.clone();
            let mut menu = menu
                .menu_with_icon(
                    t!("view.scratchpad.switch_note_palette_shortcut", shortcut = switcher_shortcut).into_owned(),
                    IconName::Search,
                    Box::new(crate::actions::QuickOpen),
                )
                .separator()
                .menu_with_icon(
                    t!("menu.scratch.new_scratchpad").into_owned(),
                    IconName::Plus,
                    Box::new(crate::actions::NewScratchpad),
                );
            menu = menu.separator();
            if recent.is_empty() {
                menu = menu.label(t!("view.scratchpad.no_saved_yet").into_owned());
            } else {
                for entry in recent.into_iter().take(15) {
                    let is_current = entry.path == current_file_path;
                    let label = crate::ui::i18n::labels::scratch_entry_menu_label(&entry);
                    menu = menu.menu_with_check(label, is_current, Box::new(crate::actions::OpenScratchpadFile { path: entry.path }));
                }
            }
            menu = menu.separator();
            menu.menu_with_icon(
                if cfg!(target_os = "macos") {
                    t!("common.reveal_in_finder").into_owned()
                } else {
                    t!("common.reveal_in_file_manager").into_owned()
                },
                IconName::FolderSearch,
                Box::new(crate::actions::RevealScratchesInExplorer),
            )
            .menu_with_icon(
                t!("menu.scratch.export_scratchpad_as").into_owned(),
                IconName::HardDriveDownload,
                Box::new(crate::actions::ExportScratchpadAs),
            )
            .menu_with_icon(
                t!("menu.scratch.delete_current_scratchpad").into_owned(),
                IconName::Delete,
                Box::new(crate::actions::DeleteCurrentScratchpad),
            )
        };

        let make_mode_btn = |id: &'static str, icon: IconName, tooltip: String, target_mode: ScratchpadMode, cx: &mut Context<Self>| {
            Button::new(id)
                .icon(icon)
                .tooltip(tooltip)
                .xsmall()
                .when(mode == target_mode, |btn| btn.primary())
                .when(mode != target_mode, |btn| btn.ghost())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_mode_in(target_mode, window, cx);
                }))
        };

        let (toolbar_opt, horizontal_rail_opt): (Option<AnyElement>, Option<AnyElement>) = if is_horizontal_docked {
            let compact_switcher = Button::new("scratchpad-switcher")
                .ghost()
                .xsmall()
                .icon(IconName::FileText)
                .tooltip(switcher_tooltip)
                .dropdown_menu_with_anchor(horizontal_switcher_anchor(), switcher_menu_builder)
                .into_any_element();
            let edit_btn = make_mode_btn(
                "mode-edit",
                IconName::PenLine,
                t!("view.scratchpad.mode_edit_tooltip", shortcut = mode_shortcut).into_owned(),
                ScratchpadMode::Edit,
                cx,
            )
            .into_any_element();
            let split_btn = make_mode_btn(
                "mode-split",
                IconName::SplitPreview,
                t!("view.scratchpad.mode_split_tooltip", shortcut = mode_shortcut).into_owned(),
                ScratchpadMode::Split,
                cx,
            )
            .into_any_element();
            let preview_btn = make_mode_btn(
                "mode-preview",
                IconName::Eye,
                t!("view.scratchpad.mode_preview_tooltip", shortcut = mode_shortcut).into_owned(),
                ScratchpadMode::Preview,
                cx,
            )
            .into_any_element();
            let rail = crate::ui::panels::panel_action_rail(
                crate::core::panel_layout::PanelId::Scratchpad,
                &theme,
                [
                    compact_switcher,
                    div().w_4().h(px(1.0)).my_0p5().bg(theme.border).into_any_element(),
                    edit_btn,
                    split_btn,
                    preview_btn,
                ],
            );
            (None, Some(rail))
        } else {
            let switcher = Button::new("scratchpad-switcher")
                .ghost()
                .xsmall()
                .max_w_full()
                .tooltip(switcher_tooltip)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .overflow_hidden()
                        .gap_1p5()
                        .child(Icon::new(IconName::FileText).size_3p5().flex_shrink_0().text_color(theme.muted_foreground))
                        .child(
                            div()
                                .min_w_0()
                                .text_xs()
                                .font_semibold()
                                .text_color(theme.foreground)
                                .max_w(px(140.0))
                                .truncate()
                                .child(title_str),
                        )
                        .when_some(target_file_name, |el, target_name| {
                            el.child(
                                div()
                                    .min_w_0()
                                    .px_1()
                                    .py_0p5()
                                    .max_w(px(110.0))
                                    .truncate()
                                    .rounded_md()
                                    .bg(theme.secondary)
                                    .text_xs()
                                    .text_color(theme.primary)
                                    .child(target_name),
                            )
                        })
                        .child(
                            div()
                                .min_w_0()
                                .px_1()
                                .py_0p5()
                                .max_w(px(120.0))
                                .truncate()
                                .rounded_md()
                                .bg(theme.secondary)
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(filename_str),
                        )
                        .child(Icon::new(IconName::ChevronDown).size_3().flex_shrink_0().text_color(theme.muted_foreground)),
                )
                .dropdown_menu_with_anchor(Anchor::TopLeft, switcher_menu_builder);

            let mode_controls = div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .rounded_md()
                .bg(theme.muted)
                .p_0p5()
                .gap_0p5()
                .child(make_mode_btn(
                    "mode-edit",
                    IconName::PenLine,
                    t!("view.scratchpad.mode_edit_tooltip", shortcut = mode_shortcut).into_owned(),
                    ScratchpadMode::Edit,
                    cx,
                ))
                .child(make_mode_btn(
                    "mode-split",
                    IconName::SplitPreview,
                    t!("view.scratchpad.mode_split_tooltip", shortcut = mode_shortcut).into_owned(),
                    ScratchpadMode::Split,
                    cx,
                ))
                .child(make_mode_btn(
                    "mode-preview",
                    IconName::Eye,
                    t!("view.scratchpad.mode_preview_tooltip", shortcut = mode_shortcut).into_owned(),
                    ScratchpadMode::Preview,
                    cx,
                ));

            let toolbar_base = div()
                .id("scratchpad-toolbar")
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_1()
                .px_2()
                .py_1()
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.muted)
                .child(div().flex_1().min_w_0().overflow_hidden().child(switcher))
                .child(mode_controls);
            let toolbar: AnyElement = if self.is_docked {
                toolbar_base
                    .context_menu(|menu, _, cx| crate::ui::panels::build_panel_dock_context_menu(menu, crate::core::panel_layout::PanelId::Scratchpad, cx))
                    .into_any_element()
            } else {
                toolbar_base.into_any_element()
            };
            (Some(toolbar), None)
        };

        let container_w = {
            let measured = self.split_state.read(cx).container_size().as_f32();
            if measured > 0.0 {
                measured
            } else {
                cx.try_global::<ScratchpadSettings>()
                    .map(|s| s.panel_width)
                    .unwrap_or(DEFAULT_SCRATCHPAD_PANEL_WIDTH)
            }
        };
        let left_panel_size = px(resolve_split_left_width(container_w, self.split_ratio, 50.0));

        let content_view: AnyElement = match mode {
            ScratchpadMode::Split => {
                let editor_menu = self.build_scratchpad_context_menu(true, cx);
                let preview_menu = self.build_scratchpad_context_menu(false, cx);
                h_resizable("scratchpad-split")
                    .with_state(&self.split_state)
                    .child(
                        resizable_panel().size(left_panel_size).child(
                            div()
                                .id("scratchpad_split_editor")
                                .size_full()
                                .min_w_0()
                                .min_h_0()
                                .overflow_hidden()
                                .context_menu(editor_menu)
                                // Suppress Editor's native menu so ScratchpadView's unified PopupMenu handles right-click without duplicate menus.
                                .child(Editor::new(&self.editor).size_full().bordered(false).context_menu(|menu, _, _| menu)),
                        ),
                    )
                    .child(
                        resizable_panel().child(
                            div()
                                .id("scratchpad_split_preview")
                                .size_full()
                                .min_w_0()
                                .min_h_0()
                                .overflow_hidden()
                                .p_4()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, window, cx| {
                                        this.focus_handle.focus(window, cx);
                                    }),
                                )
                                .context_menu(preview_menu)
                                .child(self.render_text_view()),
                        ),
                    )
                    .into_any_element()
            }
            ScratchpadMode::Edit => {
                let editor_menu = self.build_scratchpad_context_menu(true, cx);
                div()
                    .id("scratchpad_edit_body")
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .context_menu(editor_menu)
                    // Suppress Editor's native menu so ScratchpadView's unified PopupMenu handles right-click without duplicate menus.
                    .child(Editor::new(&self.editor).size_full().bordered(false).context_menu(|menu, _, _| menu))
                    .into_any_element()
            }
            ScratchpadMode::Preview => {
                let preview_menu = self.build_scratchpad_context_menu(false, cx);
                div()
                    .id("scratchpad_preview")
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .p_4()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.focus_handle.focus(window, cx);
                        }),
                    )
                    .context_menu(preview_menu)
                    .child(self.render_text_view())
                    .into_any_element()
            }
        };

        let (lines, words, chars) = self.cached_stats;
        let save_status: AnyElement = if let Some(err) = &self.save_error {
            let tooltip_err = t!("view.scratchpad.save_error_tooltip", detail = err).into_owned();
            div()
                .id("scratchpad-save-error")
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap_1()
                .cursor_pointer()
                .text_color(theme.danger)
                .tooltip(move |window, cx| Tooltip::new(tooltip_err.clone()).build(window, cx))
                .on_click(cx.listener(|this, _, window, cx| {
                    if this.save_sync() {
                        crate::ui::menus::update_application_menus(cx);
                        this.refresh_scratches_async(cx);
                        window.push_notification(crate::ui::notification::success(t!("view.scratchpad.saved_notify").into_owned()), cx);
                    } else if let Some(err) = &this.save_error {
                        window.push_notification(
                            crate::ui::notification::error(t!("view.scratchpad.save_failed_notify", detail = err).into_owned()),
                            cx,
                        );
                    }
                    cx.notify();
                }))
                .child(Icon::new(IconName::TriangleAlert).size_3())
                .child(t!("view.scratchpad.status_save_failed").into_owned())
                .into_any_element()
        } else if self.is_dirty {
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap_1()
                .child(Icon::new(IconName::LoaderCircle).size_3())
                .child(t!("view.scratchpad.status_saving").into_owned())
                .into_any_element()
        } else if self.is_untouched() {
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap_1()
                .child(Icon::new(IconName::FileText).size_3())
                .child(t!("view.scratchpad.status_draft").into_owned())
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap_1()
                .child(Icon::new(IconName::Check).size_3())
                .child(t!("view.scratchpad.status_saved").into_owned())
                .into_any_element()
        };

        let lines_label = if lines == 1 {
            t!("view.scratchpad.line_one", count = lines).into_owned()
        } else {
            t!("view.scratchpad.line_other", count = lines).into_owned()
        };
        let words_label = if words == 1 {
            t!("view.scratchpad.word_one", count = words).into_owned()
        } else {
            t!("view.scratchpad.word_other", count = words).into_owned()
        };
        let chars_label = if chars == 1 {
            t!("view.scratchpad.char_one", count = chars).into_owned()
        } else {
            t!("view.scratchpad.char_other", count = chars).into_owned()
        };

        let footer = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_x_2()
            .gap_y_0p5()
            .px_2p5()
            .py_1()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.muted)
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(lines_label)
                    .child(div().w_px().h_3().bg(theme.border))
                    .child(words_label)
                    .child(div().w_px().h_3().bg(theme.border))
                    .child(chars_label),
            )
            .child(save_status);

        let body_with_menu = div().flex_1().w_full().min_w_0().min_h_0().overflow_hidden().child(content_view);

        let root = div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(theme.background)
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &crate::actions::ToggleScratchpadMode, window, cx| {
                this.cycle_mode_in(window, cx);
            }))
            .on_action(cx.listener(Self::dismiss));

        if let Some(rail) = horizontal_rail_opt {
            root.child(
                div()
                    .flex()
                    .flex_row()
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .h_full()
                            .min_w_0()
                            .min_h_0()
                            .overflow_hidden()
                            .child(body_with_menu)
                            .child(footer),
                    )
                    .child(rail),
            )
        } else {
            root.children(toolbar_opt).child(body_with_menu).child(footer)
        }
    }
}

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", Dismiss, Some("ScratchpadView && !Input")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-e", crate::actions::ToggleScratchpadMode, Some(CONTEXT)),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-e", crate::actions::ToggleScratchpadMode, Some(CONTEXT)),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-p", crate::actions::QuickOpen, Some(CONTEXT)),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-p", crate::actions::QuickOpen, Some(CONTEXT)),
    ]);
}

impl EventEmitter<PanelEvent> for ScratchpadView {}

impl Focusable for ScratchpadView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Drop for ScratchpadView {
    fn drop(&mut self) {
        self.save_sync();
    }
}

impl Panel for ScratchpadView {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.title.clone()
    }

    fn tab_name(&self, _: &App) -> Option<SharedString> {
        Some(self.title.clone().into())
    }

    fn zoom_control(&self, _: &App) -> Option<PanelControl> {
        None
    }
}

impl gpui_kit::base::dock::Panel for ScratchpadView {
    fn panel_name(&self) -> &'static str {
        "ScratchpadView"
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
            self.focus(window, cx);
        }
    }

    fn set_zoomed(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) {}
}

impl crate::ui::pane::WorkspaceTab for Entity<ScratchpadView> {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn title(&self, cx: &App) -> String {
        self.read(cx).title.clone()
    }

    fn is_dirty(&self, cx: &App) -> bool {
        self.read(cx).is_dirty
    }

    fn path(&self, cx: &App) -> Option<PathBuf> {
        Some(self.read(cx).file_path.clone())
    }

    fn icon(&self, _cx: &App) -> crate::ui::icon::IconName {
        crate::ui::icon::IconName::FileText
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.read(cx).focus_handle.clone()
    }

    fn render(&self) -> AnyElement {
        self.clone().into_any_element()
    }

    fn create_split(&self, window: &mut Window, cx: &mut App) -> Option<crate::ui::pane::TabContent> {
        let (id, file_path, content) = {
            let view = self.read(cx);
            (view.id, view.file_path.clone(), view.content(cx))
        };
        let new_view = cx.new(|cx| ScratchpadView::new_with_file(id, file_path, content, window, cx));
        Some(crate::ui::pane::TabContent::new(new_view))
    }
}

#[cfg(test)]
mod tests {
    use super::DEFAULT_SCRATCHPAD_CONTENT;

    #[test]
    fn test_default_scratchpad_content() {
        assert_eq!(DEFAULT_SCRATCHPAD_CONTENT, "# Scratchpad\n");
        let heading_count = DEFAULT_SCRATCHPAD_CONTENT.lines().filter(|line| line.trim_start().starts_with('#')).count();
        assert_eq!(heading_count, 1);
        assert_eq!(
            crate::service::ScratchService::extract_title(DEFAULT_SCRATCHPAD_CONTENT),
            Some("Scratchpad".to_string())
        );

        assert_eq!(super::default_content_for(Some("sample.bin")), "# sample.bin\n");
        assert_eq!(
            crate::service::ScratchService::extract_title(&super::default_content_for(Some("sample.bin"))),
            Some("sample.bin".to_string())
        );
        assert_eq!(super::default_content_for(None), "# Scratchpad\n");
        assert_eq!(super::default_content_for(Some("")), "# Scratchpad\n");
        assert_eq!(super::default_content_for(Some("   ")), "# Scratchpad\n");
    }

    #[test]
    fn test_default_content_for_target_frontmatter() {
        use std::path::PathBuf;

        let path = PathBuf::from("/path/to/firmware.bin");
        let content_with_title = super::default_content_for_target(Some(&path), Some("Firmware Bootloader Notes"));
        assert_eq!(
            content_with_title,
            "---\ntarget_file: /path/to/firmware.bin\n---\n# Firmware Bootloader Notes\n"
        );
        assert_eq!(
            crate::service::ScratchService::extract_target_file(&content_with_title),
            Some(PathBuf::from("/path/to/firmware.bin"))
        );
        assert_eq!(
            crate::service::ScratchService::extract_title(&content_with_title),
            Some("Firmware Bootloader Notes".to_string())
        );

        let content_default_title = super::default_content_for_target(Some(&path), None);
        assert_eq!(content_default_title, "---\ntarget_file: /path/to/firmware.bin\n---\n# firmware.bin\n");
        assert_eq!(
            crate::service::ScratchService::extract_target_file(&content_default_title),
            Some(PathBuf::from("/path/to/firmware.bin"))
        );
        assert_eq!(
            crate::service::ScratchService::extract_title(&content_default_title),
            Some("firmware.bin".to_string())
        );

        let content_no_target = super::default_content_for_target(None, None);
        assert_eq!(content_no_target, "# Scratchpad\n");
        assert_eq!(crate::service::ScratchService::extract_target_file(&content_no_target), None);
        assert_eq!(
            crate::service::ScratchService::extract_title(&content_no_target),
            Some("Scratchpad".to_string())
        );
    }

    #[test]
    fn test_markdown_syntax_highlighter() {
        use gpui_kit::component::highlighter::SyntaxHighlighter;
        use gpui_kit::component::input::Rope;
        let mut highlighter = SyntaxHighlighter::new("markdown");
        let rope = Rope::from("# Scratchpad\n\n## Notes\n- item\n");
        assert!(highlighter.update(None, &rope, None));
        assert!(highlighter.tree().is_some());
        let registry = crate::theme::load_themes_from_assets(&crate::assets::Assets);
        let default_dark = registry.themes().get("Default Dark").expect("Default Dark theme should be present");
        let theme: gpui_kit::component::highlighter::HighlightTheme = serde_json::from_value(serde_json::json!({
            "name": default_dark.name.to_string(),
            "appearance": default_dark.mode,
            "style": default_dark.highlight.clone().expect("Highlight style must exist"),
        }))
        .expect("deserialize HighlightTheme");
        let styles = highlighter.styles(&(0..rope.len()), &theme);
        // Verify that heading text "Scratchpad" receives the heading title style
        let scratchpad_range = "# Scratchpad".find("Scratchpad").unwrap();
        assert!(
            styles
                .iter()
                .any(|(range, style)| { range.contains(&scratchpad_range) && style.color.is_some() }),
            "Heading text should have a highlight style color"
        );

        // Verify that "#" marker receives a punctuation style
        let hash_range = 0;
        assert!(
            styles.iter().any(|(range, style)| { range.contains(&hash_range) && style.color.is_some() }),
            "Heading marker '#' should have a highlight style color"
        );
    }

    #[test]
    fn test_scratchpad_title_fallback_and_extraction() {
        use crate::service::ScratchService;
        let content_with_title = "# Project Architecture\n\nNotes here";
        assert_eq!(ScratchService::extract_title(content_with_title), Some("Project Architecture".to_string()));

        let content_without_title = "Just plain text notes";
        assert_eq!(ScratchService::extract_title(content_without_title), None);
    }

    #[test]
    fn test_scratchpad_offset_token_navigation_target() {
        use crate::core::offset_link::{OffsetLinkTarget, format_offset_plain, parse_offset_link};

        // Address range 0x200..0x220 includes byte 0x220, so buffer range is 0x200..0x221
        let target = parse_offset_link("0x200..0x220").expect("range must parse");
        assert_eq!(target, OffsetLinkTarget::Range(0x200..0x221));

        let single = parse_offset_link("0x1040").expect("offset must parse");
        assert_eq!(single, OffsetLinkTarget::Offset(0x1040));

        // When inserting a 32-byte selection [0x200..0x220) into scratchpad as offset,
        // it formats as 0x0200..0x021F. Jumping back to it via Command+Click must select
        // all 32 bytes [0x200..0x220) without being 1 byte short.
        let formatted = format_offset_plain(0x200, Some(32), 0x1000, crate::core::format::HexCase::Upper);
        assert_eq!(formatted, "0x0200..0x021F");
        let parsed = parse_offset_link(&formatted).expect("must parse formatted plain offset");
        assert_eq!(parsed, OffsetLinkTarget::Range(0x200..0x220));
        assert_eq!(parsed.as_range().unwrap().len(), 32);
    }

    #[test]
    fn test_scratchpad_srec_address_jump_resolution() {
        use crate::core::address_map::{AddressMap, MemorySegment};
        use crate::core::offset_link::{OffsetLinkTarget, format_address_range_plain, parse_offset_link};

        // Simulate an imported SREC document with base address 0x00FD_0000 and 64 bytes
        let srec_map = AddressMap::from_segments(vec![MemorySegment {
            buffer_offset: 0,
            address: 0x00FD_0000,
            length: 64,
        }]);

        // 1. Single address jump: user clicks or navigates to 0x00FD0010 in scratchpad
        let parsed_single = parse_offset_link("0x00FD0010").expect("single address must parse");
        assert_eq!(parsed_single, OffsetLinkTarget::Offset(0x00FD_0010));
        let resolved_offset = match parsed_single {
            OffsetLinkTarget::Offset(off) => srec_map.resolve_jump_offset(off),
            OffsetLinkTarget::Range(_) => panic!("expected offset"),
        };
        assert_eq!(resolved_offset, 16);

        // 2. Range jump: user clicks or navigates to 0x00FD0010..0x00FD001F in scratchpad
        let parsed_range = parse_offset_link("0x00FD0010..0x00FD001F").expect("range must parse");
        assert_eq!(parsed_range, OffsetLinkTarget::Range(0x00FD_0010..0x00FD_0020));
        let resolved_range = match parsed_range {
            OffsetLinkTarget::Range(r) => srec_map.resolve_jump_range(r, 64),
            OffsetLinkTarget::Offset(_) => panic!("expected range"),
        };
        assert_eq!(resolved_range, 16..32);
        assert_eq!(resolved_range.len(), 16);

        // 3. Selection formatting roundtrip: selection at buffer offset [0..32) (addresses 0x00FD0000..0x00FD001F)
        let start_addr = srec_map.offset_to_address(0);
        let end_addr = srec_map.offset_to_address(31);
        let formatted = format_address_range_plain(start_addr, end_addr, 64, crate::core::format::HexCase::Upper);
        assert_eq!(formatted, "0x00FD0000..0x00FD001F");
        let reparsed = parse_offset_link(&formatted).expect("reparsed range must parse");
        let roundtrip_range = match reparsed {
            OffsetLinkTarget::Range(r) => srec_map.resolve_jump_range(r, 64),
            OffsetLinkTarget::Offset(_) => panic!("expected range"),
        };
        assert_eq!(roundtrip_range, 0..32);
    }

    #[test]
    fn test_calculate_text_stats() {
        use super::calculate_text_stats;

        assert_eq!(calculate_text_stats(""), (0, 0, 0));
        assert_eq!(calculate_text_stats("Hello world"), (1, 2, 11));
        assert_eq!(calculate_text_stats("Line 1\nLine 2\nLine 3"), (3, 6, 20));
        assert_eq!(calculate_text_stats("# Title\n\n- item 1\n- item 2"), (4, 8, 26));
    }

    #[test]
    fn test_scratchpad_offset_token_detection_in_editor_text() {
        use crate::core::offset_link::{OffsetLinkTarget, find_offset_token_at};

        let note = "# Analysis Note\n\n- Header: 0x00001000\n- Payload: 0x2000..0x2080\n- Marker: @0x300";

        // Hover over 0x00001000
        let off1 = note.find("0x00001000").unwrap() + 2;
        let token1 = find_offset_token_at(note, off1).expect("must find token");
        assert_eq!(token1.1, OffsetLinkTarget::Offset(0x1000));

        // Hover over 0x2000..0x2080 (inclusive of 0x2080, so buffer range is 0x2000..0x2081)
        let off2 = note.find("0x2000..0x2080").unwrap() + 4;
        let token2 = find_offset_token_at(note, off2).expect("must find range token");
        assert_eq!(token2.1, OffsetLinkTarget::Range(0x2000..0x2081));

        // Hover over @0x300
        let off3 = note.find("@0x300").unwrap() + 1;
        let token3 = find_offset_token_at(note, off3).expect("must find @ token");
        assert_eq!(token3.1, OffsetLinkTarget::Offset(0x300));
    }

    #[test]
    fn test_format_count_label_singular_and_plural() {
        use super::format_count_label;

        assert_eq!(format_count_label(0, "line", "lines"), "0 lines");
        assert_eq!(format_count_label(1, "line", "lines"), "1 line");
        assert_eq!(format_count_label(2, "line", "lines"), "2 lines");
        assert_eq!(format_count_label(1, "word", "words"), "1 word");
        assert_eq!(format_count_label(1, "char", "chars"), "1 char");
    }

    #[test]
    fn test_should_handle_editor_change_respects_suppress_flag() {
        assert!(super::should_handle_editor_change(false));
        assert!(!super::should_handle_editor_change(true));
    }

    #[test]
    fn test_can_proceed_with_load_aborts_when_dirty_save_fails() {
        assert!(super::can_proceed_with_load(false, false));
        assert!(super::can_proceed_with_load(false, true));
        assert!(super::can_proceed_with_load(true, true));
        assert!(!super::can_proceed_with_load(true, false));
    }

    #[test]
    fn test_horizontal_switcher_anchor_opens_upward() {
        assert_eq!(super::horizontal_switcher_anchor(), gpui_kit::Anchor::BottomRight);
    }

    #[test]
    fn test_build_switcher_tooltip_keeps_title_and_filename_with_target_file() {
        let tip = super::build_switcher_tooltip("Header Notes", "scratch_2.md", true, Some("Linked: foo.bin"), "Switch note");
        assert!(tip.contains("Header Notes"), "missing title: {tip}");
        assert!(tip.contains("scratch_2.md"), "missing filename: {tip}");
        assert!(tip.contains("Linked: foo.bin"), "missing target tooltip: {tip}");

        let vertical_tip = super::build_switcher_tooltip("Header Notes", "scratch_2.md", false, Some("Linked: foo.bin"), "Switch note");
        assert_eq!(vertical_tip, "Linked: foo.bin");

        let plain_tip = super::build_switcher_tooltip("Header Notes", "scratch_2.md", false, None, "Switch note");
        assert_eq!(plain_tip, "Switch note");
    }

    #[test]
    fn test_resolve_split_left_width_uses_ratio_and_clamps_to_container() {
        assert!((super::resolve_split_left_width(240.0, 0.5, 50.0) - 120.0).abs() < 1e-3);
        assert!((super::resolve_split_left_width(240.0, 0.95, 50.0) - 190.0).abs() < 1e-3);
        assert!((super::resolve_split_left_width(240.0, 0.05, 50.0) - 50.0).abs() < 1e-3);
        assert!((super::resolve_split_left_width(80.0, 0.5, 50.0) - 50.0).abs() < 1e-3);
    }

    #[test]
    fn test_extract_line_for_hover_returns_only_hovered_line_and_exact_offsets() {
        use crate::core::offset_link::{OffsetLinkTarget, find_offset_token_at};
        use gpui_kit::component::input::Rope;

        let doc = "# メモ\nHeader: 0x1040\nPayload: 0x2000..0x2080\nEnd";
        let rope = Rope::from(doc);

        let offset = doc.find("0x2000..0x2080").unwrap() + 4;
        let (line_start, line_str, rel_offset) = super::extract_line_for_hover(&rope, offset);

        assert_eq!(line_str, "Payload: 0x2000..0x2080");
        assert!(!line_str.contains('\n'));
        assert_eq!(line_start, doc.find("Payload:").unwrap());
        assert_eq!(line_start + rel_offset, offset);

        let (rel_range, target) = find_offset_token_at(&line_str, rel_offset).expect("token found");
        assert_eq!(target, OffsetLinkTarget::Range(0x2000..0x2081));
        assert_eq!(&doc[line_start + rel_range.start..line_start + rel_range.end], "0x2000..0x2080");
    }
}
