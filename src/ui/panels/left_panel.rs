use gpui_kit::*;

use crate::core::editor::Editor;
use crate::ui::panels::bookmark_panel::BookmarkPanel;
use crate::ui::panels::checksum_panel::{ChecksumPanel, ChecksumPanelEvent};
use crate::ui::panels::compression_panel::{CompressionPanel, CompressionPanelEvent};
use crate::ui::panels::data_inspector_panel::DataInspectorPanel;
use crate::ui::panels::file_tree_panel::{FileTreePanel, FileTreePanelEvent};
use crate::ui::panels::pattern_panel::PatternPanel;
use crate::ui::panels::search_panel::{SearchPanel, SearchPanelEvent};
use crate::ui::panels::strings_panel::{StringsPanel, StringsPanelEvent};
use crate::ui::panels::struct_tree_panel::StructTreePanel;
use crate::ui::panels::visual_map_panel::{VisualMapPanel, VisualMapPanelEvent};
use crate::ui::panels::yara_panel::{YaraPanel, YaraPanelEvent};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LeftPanelTab {
    Files,
    Search,
    Strings,
    Compression,
    Structure,
    Inspector,
    Map,
    Checksum,
    Bookmarks,
    Patterns,
    Yara,
}

pub struct LeftPanel {
    pub file_tree: Entity<FileTreePanel>,
    pub search_panel: Entity<SearchPanel>,
    pub strings_panel: Entity<StringsPanel>,
    pub compression_panel: Entity<CompressionPanel>,
    pub struct_tree: Entity<StructTreePanel>,
    pub data_inspector: Entity<DataInspectorPanel>,
    pub visual_map: Entity<VisualMapPanel>,
    pub checksum_panel: Entity<ChecksumPanel>,
    pub bookmark_panel: Entity<BookmarkPanel>,
    pub pattern_panel: Entity<PatternPanel>,
    pub yara_panel: Entity<YaraPanel>,
    pub active_tab: LeftPanelTab,
    is_panel_visible: bool,
}

impl EventEmitter<FileTreePanelEvent> for LeftPanel {}
impl EventEmitter<SearchPanelEvent> for LeftPanel {}
impl EventEmitter<StringsPanelEvent> for LeftPanel {}
impl EventEmitter<CompressionPanelEvent> for LeftPanel {}
impl EventEmitter<VisualMapPanelEvent> for LeftPanel {}
impl EventEmitter<ChecksumPanelEvent> for LeftPanel {}
impl EventEmitter<YaraPanelEvent> for LeftPanel {}

impl LeftPanel {
    pub fn new(file_tree: Entity<FileTreePanel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_panel = cx.new(|cx| SearchPanel::new(None, window, cx));
        let strings_panel = cx.new(|cx| StringsPanel::new(None, window, cx));
        let compression_panel = cx.new(|cx| CompressionPanel::new(None, window, cx));
        let struct_tree = cx.new(|cx| StructTreePanel::new(None, None, window, cx));
        let data_inspector = cx.new(|cx| DataInspectorPanel::new(None, window, cx));
        let visual_map = cx.new(|cx| VisualMapPanel::new(None, cx));
        let checksum_panel = cx.new(|cx| ChecksumPanel::new(None, window, cx));
        let bookmark_panel = cx.new(|cx| BookmarkPanel::new(None, window, cx));
        let pattern_panel = cx.new(|cx| PatternPanel::new(None, window, cx));
        let yara_panel = cx.new(|cx| YaraPanel::new(None, window, cx));

        cx.subscribe(&file_tree, |_, _, event: &FileTreePanelEvent, cx| match event {
            FileTreePanelEvent::OpenFile { path, format, record_recent } => cx.emit(FileTreePanelEvent::OpenFile {
                path: path.clone(),
                format: *format,
                record_recent: *record_recent,
            }),
        })
        .detach();

        cx.subscribe(&search_panel, |_, _, event: &SearchPanelEvent, cx| {
            cx.emit(event.clone());
        })
        .detach();

        cx.subscribe(&strings_panel, |_, _, event: &StringsPanelEvent, cx| {
            cx.emit(event.clone());
        })
        .detach();

        cx.subscribe(&compression_panel, |_, _, event: &CompressionPanelEvent, cx| {
            cx.emit(event.clone());
        })
        .detach();

        cx.subscribe(&visual_map, |_, _, event: &VisualMapPanelEvent, cx| {
            cx.emit(event.clone());
        })
        .detach();

        cx.subscribe(&checksum_panel, |_, _, event: &ChecksumPanelEvent, cx| {
            cx.emit(event.clone());
        })
        .detach();

        cx.subscribe(&yara_panel, |_, _, event: &YaraPanelEvent, cx| {
            cx.emit(event.clone());
        })
        .detach();

        let this = Self {
            file_tree,
            search_panel,
            strings_panel,
            compression_panel,
            struct_tree,
            data_inspector,
            visual_map,
            checksum_panel,
            bookmark_panel,
            pattern_panel,
            yara_panel,
            active_tab: LeftPanelTab::Files,
            is_panel_visible: true,
        };
        this.sync_active_panels(cx);
        this
    }

    pub fn set_editor(&mut self, editor: Option<Entity<Editor>>, cx: &mut Context<Self>) {
        self.search_panel.update(cx, |panel, cx| {
            panel.set_editor(editor.clone(), cx);
        });
        self.strings_panel.update(cx, |panel, cx| {
            panel.set_editor(editor.clone(), cx);
        });
        self.compression_panel.update(cx, |panel, cx| {
            panel.set_editor(editor.clone(), cx);
        });
        self.struct_tree.update(cx, |panel, cx| {
            panel.set_editor(editor.clone(), cx);
        });
        self.data_inspector.update(cx, |panel, cx| {
            panel.set_editor(editor.clone(), cx);
        });
        self.visual_map.update(cx, |panel, cx| {
            panel.set_editor(editor.clone(), cx);
        });
        self.checksum_panel.update(cx, |panel, cx| {
            panel.set_editor(editor.clone(), cx);
        });
        self.bookmark_panel.update(cx, |panel, cx| {
            panel.set_editor(editor.clone(), cx);
        });
        self.pattern_panel.update(cx, |panel, cx| {
            panel.set_editor(editor.clone(), cx);
        });
        self.yara_panel.update(cx, |panel, cx| {
            panel.set_editor(editor, cx);
        });
    }

    /// Updates the recent structure definition paths shown by the Structure panel.
    pub fn set_structure_definition_history(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        self.struct_tree.update(cx, |panel, cx| {
            panel.set_definition_history(paths, cx);
        });
    }

    /// Updates the recent binary file entries shown by the Files panel.
    pub fn set_file_history(&mut self, entries: &[crate::core::recent_history::RecentFileEntry], cx: &mut Context<Self>) {
        self.file_tree.update(cx, |panel, cx| {
            panel.set_recent_file_history(entries, cx);
        });
    }

    pub fn set_panel_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.is_panel_visible == visible {
            return;
        }
        self.is_panel_visible = visible;
        self.sync_active_panels(cx);
    }

    fn sync_active_panels(&self, cx: &mut Context<Self>) {
        let active_tab = self.active_tab;
        let visible = self.is_panel_visible;
        self.search_panel.update(cx, |panel, cx| {
            panel.set_panel_active(visible && active_tab == LeftPanelTab::Search, cx);
        });
        self.struct_tree.update(cx, |panel, cx| {
            panel.set_panel_active(visible && active_tab == LeftPanelTab::Structure, cx);
        });
        self.data_inspector.update(cx, |panel, cx| {
            panel.set_panel_active(visible && active_tab == LeftPanelTab::Inspector, cx);
        });
        self.visual_map.update(cx, |panel, cx| {
            panel.set_panel_active(visible && active_tab == LeftPanelTab::Map, cx);
        });
        self.checksum_panel.update(cx, |panel, cx| {
            panel.set_panel_active(visible && active_tab == LeftPanelTab::Checksum, cx);
        });
        self.bookmark_panel.update(cx, |panel, cx| {
            panel.set_panel_active(visible && active_tab == LeftPanelTab::Bookmarks, cx);
        });
        self.pattern_panel.update(cx, |panel, cx| {
            panel.set_panel_active(visible && active_tab == LeftPanelTab::Patterns, cx);
        });
        self.yara_panel.update(cx, |panel, cx| {
            panel.set_panel_active(visible && active_tab == LeftPanelTab::Yara, cx);
        });
    }

    pub fn set_tab(&mut self, tab: LeftPanelTab, cx: &mut Context<Self>) {
        self.active_tab = tab;
        self.sync_active_panels(cx);
        cx.notify();
    }
}

impl Render for LeftPanel {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .min_w_0()
            .min_h_0()
            .child(match self.active_tab {
                LeftPanelTab::Files => self.file_tree.clone().into_any_element(),
                LeftPanelTab::Search => self.search_panel.clone().into_any_element(),
                LeftPanelTab::Strings => self.strings_panel.clone().into_any_element(),
                LeftPanelTab::Compression => self.compression_panel.clone().into_any_element(),
                LeftPanelTab::Structure => self.struct_tree.clone().into_any_element(),
                LeftPanelTab::Inspector => self.data_inspector.clone().into_any_element(),
                LeftPanelTab::Map => self.visual_map.clone().into_any_element(),
                LeftPanelTab::Checksum => self.checksum_panel.clone().into_any_element(),
                LeftPanelTab::Bookmarks => self.bookmark_panel.clone().into_any_element(),
                LeftPanelTab::Patterns => self.pattern_panel.clone().into_any_element(),
                LeftPanelTab::Yara => self.yara_panel.clone().into_any_element(),
            })
    }
}

impl Focusable for LeftPanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.active_tab {
            LeftPanelTab::Files => self.file_tree.read(cx).focus_handle(cx),
            LeftPanelTab::Search => self.search_panel.read(cx).focus_handle(cx),
            LeftPanelTab::Strings => self.strings_panel.read(cx).focus_handle(cx),
            LeftPanelTab::Compression => self.compression_panel.read(cx).focus_handle(cx),
            LeftPanelTab::Structure => self.struct_tree.read(cx).focus_handle(cx),
            LeftPanelTab::Inspector => self.data_inspector.read(cx).focus_handle(cx),
            LeftPanelTab::Map => self.visual_map.read(cx).focus_handle(cx),
            LeftPanelTab::Checksum => self.checksum_panel.read(cx).focus_handle(cx),
            LeftPanelTab::Bookmarks => self.bookmark_panel.read(cx).focus_handle(cx),
            LeftPanelTab::Patterns => self.pattern_panel.read(cx).focus_handle(cx),
            LeftPanelTab::Yara => self.yara_panel.read(cx).focus_handle(cx),
        }
    }
}
