use std::path::PathBuf;

use gpui_kit::{AnyElement, App, AppContext as _, Entity, FocusHandle, Focusable as _, IntoElement as _, Window};

use crate::core::editor::Editor;
use crate::core::panel_layout::{PanelId, PanelLayoutSettings};
use crate::core::recent_history::RecentFileEntry;
use crate::ui::panels::bookmark_panel::BookmarkPanel;
use crate::ui::panels::checksum_panel::ChecksumPanel;
use crate::ui::panels::compression_panel::CompressionPanel;
use crate::ui::panels::data_inspector_panel::DataInspectorPanel;
use crate::ui::panels::file_tree_panel::FileTreePanel;
use crate::ui::panels::pattern_panel::PatternPanel;
use crate::ui::panels::search_panel::SearchPanel;
use crate::ui::panels::strings_panel::StringsPanel;
use crate::ui::panels::struct_tree_panel::StructTreePanel;
use crate::ui::panels::visual_map_panel::VisualMapPanel;
use crate::ui::panels::yara_panel::YaraPanel;
use crate::ui::views::scratchpad_view::ScratchpadView;

/// Owns all dockable workspace tool panel entities independently of which dock displays them.
pub struct PanelRegistry {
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
    pub scratchpad_panel: Entity<ScratchpadView>,
}

impl PanelRegistry {
    pub fn new(file_tree: Entity<FileTreePanel>, scratchpad_panel: Entity<ScratchpadView>, window: &mut Window, cx: &mut App) -> Self {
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

        Self {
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
            scratchpad_panel,
        }
    }

    pub fn render_panel(&self, id: PanelId) -> AnyElement {
        match id {
            PanelId::Files => self.file_tree.clone().into_any_element(),
            PanelId::Search => self.search_panel.clone().into_any_element(),
            PanelId::Strings => self.strings_panel.clone().into_any_element(),
            PanelId::Compression => self.compression_panel.clone().into_any_element(),
            PanelId::Structure => self.struct_tree.clone().into_any_element(),
            PanelId::Inspector => self.data_inspector.clone().into_any_element(),
            PanelId::Map => self.visual_map.clone().into_any_element(),
            PanelId::Checksum => self.checksum_panel.clone().into_any_element(),
            PanelId::Bookmarks => self.bookmark_panel.clone().into_any_element(),
            PanelId::Patterns => self.pattern_panel.clone().into_any_element(),
            PanelId::Yara => self.yara_panel.clone().into_any_element(),
            PanelId::Scratchpad => self.scratchpad_panel.clone().into_any_element(),
        }
    }

    pub fn focus_handle(&self, id: PanelId, cx: &App) -> FocusHandle {
        match id {
            PanelId::Files => self.file_tree.read(cx).focus_handle(cx),
            PanelId::Search => self.search_panel.read(cx).focus_handle(cx),
            PanelId::Strings => self.strings_panel.read(cx).focus_handle(cx),
            PanelId::Compression => self.compression_panel.read(cx).focus_handle(cx),
            PanelId::Structure => self.struct_tree.read(cx).focus_handle(cx),
            PanelId::Inspector => self.data_inspector.read(cx).focus_handle(cx),
            PanelId::Map => self.visual_map.read(cx).focus_handle(cx),
            PanelId::Checksum => self.checksum_panel.read(cx).focus_handle(cx),
            PanelId::Bookmarks => self.bookmark_panel.read(cx).focus_handle(cx),
            PanelId::Patterns => self.pattern_panel.read(cx).focus_handle(cx),
            PanelId::Yara => self.yara_panel.read(cx).focus_handle(cx),
            PanelId::Scratchpad => self.scratchpad_panel.read(cx).focus_handle(cx),
        }
    }

    pub fn focus_panel(&self, id: PanelId, window: &mut Window, cx: &mut App) {
        if id == PanelId::Scratchpad {
            self.scratchpad_panel.update(cx, |sp, cx| {
                sp.focus(window, cx);
            });
        } else if id == PanelId::Search {
            let input_handle = self.search_panel.read(cx).input.read(cx).focus_handle(cx);
            input_handle.focus(window, cx);
        } else {
            let handle = self.focus_handle(id, cx);
            handle.focus(window, cx);
        }
    }

    pub fn all_focus_handles(&self, cx: &App) -> Vec<FocusHandle> {
        vec![
            self.file_tree.read(cx).focus_handle(cx),
            self.search_panel.read(cx).focus_handle(cx),
            self.strings_panel.read(cx).focus_handle(cx),
            self.compression_panel.read(cx).focus_handle(cx),
            self.struct_tree.read(cx).focus_handle(cx),
            self.data_inspector.read(cx).focus_handle(cx),
            self.visual_map.read(cx).focus_handle(cx),
            self.checksum_panel.read(cx).focus_handle(cx),
            self.checksum_panel.read(cx).compare_input.read(cx).focus_handle(cx),
            self.bookmark_panel.read(cx).focus_handle(cx),
            self.pattern_panel.read(cx).focus_handle(cx),
            self.yara_panel.read(cx).focus_handle(cx),
            self.scratchpad_panel.read(cx).focus_handle(cx),
        ]
    }

    pub fn set_editor(&self, editor: Option<Entity<Editor>>, cx: &mut App) {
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

    pub fn set_structure_definition_history(&self, paths: &[PathBuf], cx: &mut App) {
        self.struct_tree.update(cx, |panel, cx| {
            panel.set_definition_history(paths, cx);
        });
    }

    pub fn set_file_history(&self, entries: &[RecentFileEntry], cx: &mut App) {
        self.file_tree.update(cx, |panel, cx| {
            panel.set_recent_file_history(entries, cx);
        });
    }

    pub fn sync_active_states(&self, layout: &PanelLayoutSettings, cx: &mut App) {
        self.file_tree.update(cx, |panel, cx| {
            panel.set_orientation(layout.dock_of(PanelId::Files).orientation(), cx);
        });
        self.search_panel.update(cx, |panel, cx| {
            panel.set_panel_active(layout.is_panel_visible(PanelId::Search), cx);
            panel.set_orientation(layout.dock_of(PanelId::Search).orientation(), cx);
        });
        self.strings_panel.update(cx, |panel, cx| {
            panel.set_panel_active(layout.is_panel_visible(PanelId::Strings), cx);
            panel.set_orientation(layout.dock_of(PanelId::Strings).orientation(), cx);
        });
        self.compression_panel.update(cx, |panel, cx| {
            panel.set_panel_active(layout.is_panel_visible(PanelId::Compression), cx);
            panel.set_orientation(layout.dock_of(PanelId::Compression).orientation(), cx);
        });
        self.struct_tree.update(cx, |panel, cx| {
            panel.set_panel_active(layout.is_panel_visible(PanelId::Structure), cx);
            panel.set_orientation(layout.dock_of(PanelId::Structure).orientation(), cx);
        });
        self.data_inspector.update(cx, |panel, cx| {
            panel.set_panel_active(layout.is_panel_visible(PanelId::Inspector), cx);
            panel.set_orientation(layout.dock_of(PanelId::Inspector).orientation(), cx);
        });
        self.visual_map.update(cx, |panel, cx| {
            panel.set_panel_active(layout.is_panel_visible(PanelId::Map), cx);
            panel.set_orientation(layout.dock_of(PanelId::Map).orientation(), cx);
        });
        self.checksum_panel.update(cx, |panel, cx| {
            panel.set_panel_active(layout.is_panel_visible(PanelId::Checksum), cx);
            panel.set_orientation(layout.dock_of(PanelId::Checksum).orientation(), cx);
        });
        self.bookmark_panel.update(cx, |panel, cx| {
            panel.set_panel_active(layout.is_panel_visible(PanelId::Bookmarks), cx);
            panel.set_orientation(layout.dock_of(PanelId::Bookmarks).orientation(), cx);
        });
        self.pattern_panel.update(cx, |panel, cx| {
            panel.set_panel_active(layout.is_panel_visible(PanelId::Patterns), cx);
            panel.set_orientation(layout.dock_of(PanelId::Patterns).orientation(), cx);
        });
        self.yara_panel.update(cx, |panel, cx| {
            panel.set_panel_active(layout.is_panel_visible(PanelId::Yara), cx);
            panel.set_orientation(layout.dock_of(PanelId::Yara).orientation(), cx);
        });
        self.scratchpad_panel.update(cx, |panel, cx| {
            panel.set_orientation(layout.dock_of(PanelId::Scratchpad).orientation(), cx);
        });
    }
}

/// Panels whose focus-dependent visuals must refresh when workspace focus changes.
pub(crate) const FOCUS_NOTIFY_PANELS: &[PanelId] = &[
    PanelId::Files,
    PanelId::Search,
    PanelId::Strings,
    PanelId::Compression,
    PanelId::Structure,
    PanelId::Inspector,
    PanelId::Map,
    PanelId::Checksum,
    PanelId::Bookmarks,
    PanelId::Patterns,
    PanelId::Yara,
];

impl PanelRegistry {
    fn notify_panel(&self, id: PanelId, cx: &mut App) {
        match id {
            PanelId::Files => self.file_tree.update(cx, |_, cx| cx.notify()),
            PanelId::Search => self.search_panel.update(cx, |_, cx| cx.notify()),
            PanelId::Strings => self.strings_panel.update(cx, |_, cx| cx.notify()),
            PanelId::Compression => self.compression_panel.update(cx, |_, cx| cx.notify()),
            PanelId::Structure => self.struct_tree.update(cx, |_, cx| cx.notify()),
            PanelId::Inspector => self.data_inspector.update(cx, |_, cx| cx.notify()),
            PanelId::Map => self.visual_map.update(cx, |_, cx| cx.notify()),
            PanelId::Checksum => self.checksum_panel.update(cx, |_, cx| cx.notify()),
            PanelId::Bookmarks => self.bookmark_panel.update(cx, |_, cx| cx.notify()),
            PanelId::Patterns => self.pattern_panel.update(cx, |_, cx| cx.notify()),
            PanelId::Yara => self.yara_panel.update(cx, |_, cx| cx.notify()),
            PanelId::Scratchpad => self.scratchpad_panel.update(cx, |_, cx| cx.notify()),
        }
    }

    pub fn notify_focus_change(&self, cx: &mut App) {
        for &panel in FOCUS_NOTIFY_PANELS {
            self.notify_panel(panel, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::FOCUS_NOTIFY_PANELS;
    use crate::core::panel_layout::PanelId;

    #[test]
    fn focus_notify_panels_covers_all_tool_panels() {
        for panel in PanelId::ALL {
            if panel == PanelId::Scratchpad {
                continue;
            }
            assert!(FOCUS_NOTIFY_PANELS.contains(&panel), "missing {panel:?} in FOCUS_NOTIFY_PANELS");
        }
    }
}
