use std::path::PathBuf;

use gpui_kit::component::WindowExt;
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::Workspace;
use crate::actions::*;
use crate::core::encoding::Encoding;
use crate::core::format::HexCase;
use crate::ui::pane::{SplitDirection, TabContent};
use crate::ui::panels::left_panel::LeftPanelTab;
use crate::ui::workspace::activity_bar::Activity;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScratchpadInsertMode {
    OffsetOnly,
    Text,
    HexBytes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PanelActivityTransition {
    pub(crate) target_tab: LeftPanelTab,
    pub(crate) should_change_tab: bool,
    pub(crate) should_open_panel: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PanelActivityToggleAction {
    OpenOrSwitch(PanelActivityTransition),
    Close,
}

#[derive(Clone)]
pub(crate) struct SelectionDecompressTarget {
    pub buffer: crate::core::buffer::Buffer,
    pub source_path: PathBuf,
    pub offset: usize,
    pub compressed_len: usize,
    pub address: usize,
}

pub(crate) fn extract_selection_decompress_target(editor: &crate::core::editor::Editor) -> Option<SelectionDecompressTarget> {
    let range = editor.selection_range().filter(|r| !r.is_empty())?;
    let doc = editor.document.read().ok()?;
    let offset = range.start;
    let compressed_len = range.len();
    let address = doc.address_map.offset_to_address(offset);
    Some(SelectionDecompressTarget {
        buffer: doc.buffer().clone(),
        source_path: doc.path().to_path_buf(),
        offset,
        compressed_len,
        address,
    })
}

impl Workspace {
    pub(crate) fn on_action_focus_hex_view(&mut self, _: &FocusHexView, window: &mut Window, cx: &mut Context<Self>) {
        self.restore_editor_focus(window, cx);
    }

    pub(crate) fn on_action_select_all(&mut self, action: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.select_all(action, window, cx);
            });
        } else if let Some(diff) = self.active_diff_view(cx) {
            diff.update(cx, |diff, cx| {
                diff.select_all(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_go_to_beginning(&mut self, action: &GoToBeginning, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.go_to_beginning(action, window, cx);
            });
        } else if let Some(diff) = self.active_diff_view(cx) {
            diff.update(cx, |diff, cx| {
                diff.go_to_beginning(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_go_to_end(&mut self, action: &GoToEnd, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.go_to_end(action, window, cx);
            });
        } else if let Some(diff) = self.active_diff_view(cx) {
            diff.update(cx, |diff, cx| {
                diff.go_to_end(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_navigate_back(&mut self, action: &NavigateBack, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.navigate_back(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_navigate_forward(&mut self, action: &NavigateForward, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.navigate_forward(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_toggle_edit_column(&mut self, action: &ToggleEditColumn, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.toggle_edit_column(action, window, cx);
            });
        } else if let Some(diff) = self.active_diff_view(cx) {
            diff.update(cx, |diff, cx| {
                diff.toggle_edit_column(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_toggle_search(&mut self, action: &ToggleSearch, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.toggle_search(action, window, cx);
            });
        } else if let Some(diff) = self.active_diff_view(cx) {
            diff.update(cx, |diff, cx| {
                diff.toggle_search(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_toggle_replace(&mut self, action: &ToggleReplace, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.toggle_replace(action, window, cx);
            });
        } else if let Some(diff) = self.active_diff_view(cx) {
            diff.update(cx, |diff, cx| {
                diff.toggle_replace(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_toggle_goto_address(&mut self, action: &ToggleGoToAddress, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.toggle_goto_address(action, window, cx);
            });
        } else if let Some(diff) = self.active_diff_view(cx) {
            diff.update(cx, |diff, cx| {
                diff.toggle_goto_address(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_search_next(&mut self, action: &SearchNext, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.search_next(action, window, cx);
            });
        } else if let Some(diff) = self.active_diff_view(cx) {
            diff.update(cx, |diff, cx| {
                diff.search_next(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_search_prev(&mut self, action: &SearchPrev, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.search_prev(action, window, cx);
            });
        } else if let Some(diff) = self.active_diff_view(cx) {
            diff.update(cx, |diff, cx| {
                diff.search_prev(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_undo(&mut self, action: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.undo(action, window, cx);
            });
        } else if let Some(diff) = self.active_diff_view(cx) {
            diff.update(cx, |diff, cx| {
                diff.undo(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_redo(&mut self, action: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.redo(action, window, cx);
            });
        } else if let Some(diff) = self.active_diff_view(cx) {
            diff.update(cx, |diff, cx| {
                diff.redo(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_cut(&mut self, action: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.cut(action, window, cx);
            });
        } else if let Some(diff) = self.active_diff_view(cx) {
            diff.update(cx, |diff, cx| {
                diff.cut(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_copy(&mut self, action: &Copy, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.copy(action, window, cx);
            });
        } else if let Some(diff) = self.active_diff_view(cx) {
            diff.update(cx, |diff, cx| {
                diff.copy(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_paste(&mut self, action: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.paste(action, window, cx);
            });
        } else if let Some(diff) = self.active_diff_view(cx) {
            diff.update(cx, |diff, cx| {
                diff.paste(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_copy_as_hexdump(&mut self, action: &CopyAsHexDump, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.copy_as_hexdump(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_copy_as_cpp_array(&mut self, action: &CopyAsCppArray, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.copy_as_cpp_array(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_copy_as_hex_stream(&mut self, action: &CopyAsHexStream, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.copy_as_hex_stream(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_copy_as_hex_spaces(&mut self, action: &CopyAsHexSpaces, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.copy_as_hex_spaces(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_copy_as_printable_text(&mut self, action: &CopyAsPrintableText, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.copy_as_printable_text(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_copy_as_base64(&mut self, action: &CopyAsBase64, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.copy_as_base64(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_copy_as_escaped_string(&mut self, action: &CopyAsEscapedString, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.copy_as_escaped_string(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_copy_as_binary(&mut self, action: &CopyAsBinary, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.copy_as_binary(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_copy_as_rust_array(&mut self, action: &CopyAsRustArray, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.copy_as_rust_array(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_copy_as_json_array(&mut self, action: &CopyAsJsonArray, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.copy_as_json_array(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_copy_path(&mut self, _: &CopyPath, _: &mut Window, cx: &mut Context<Self>) {
        let editor = self
            .active_editor(cx)
            .or_else(|| self.active_diff_view(cx).map(|diff| diff.read(cx).active_side_editor()));
        if let Some(editor) = editor {
            let path = editor.read(cx).document.read().ok().map(|d| d.path().to_path_buf());
            if let Some(path) = path {
                cx.write_to_clipboard(ClipboardItem::new_string(path.to_string_lossy().to_string()));
            }
        }
    }

    pub(crate) fn on_action_copy_file_name(&mut self, _: &CopyFileName, _: &mut Window, cx: &mut Context<Self>) {
        let editor = self
            .active_editor(cx)
            .or_else(|| self.active_diff_view(cx).map(|diff| diff.read(cx).active_side_editor()));
        if let Some(editor) = editor {
            let path = editor.read(cx).document.read().ok().map(|d| d.path().to_path_buf());
            if let Some(path) = path
                && let Some(name) = path.file_name()
            {
                cx.write_to_clipboard(ClipboardItem::new_string(name.to_string_lossy().to_string()));
            }
        }
    }

    pub(crate) fn on_action_bookmark_red(&mut self, action: &BookmarkRed, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.bookmark_red(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_bookmark_orange(&mut self, action: &BookmarkOrange, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.bookmark_orange(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_bookmark_yellow(&mut self, action: &BookmarkYellow, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.bookmark_yellow(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_bookmark_green(&mut self, action: &BookmarkGreen, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.bookmark_green(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_bookmark_cyan(&mut self, action: &BookmarkCyan, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.bookmark_cyan(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_bookmark_blue(&mut self, action: &BookmarkBlue, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.bookmark_blue(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_bookmark_purple(&mut self, action: &BookmarkPurple, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.bookmark_purple(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_bookmark_pink(&mut self, action: &BookmarkPink, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.bookmark_pink(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_clear_bookmark(&mut self, action: &ClearBookmark, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.clear_bookmark(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_clear_all_bookmarks(&mut self, action: &ClearAllBookmarks, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.clear_all_bookmarks(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_show_all_bookmarks(&mut self, action: &ShowAllBookmarks, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.show_all_bookmarks(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_hide_all_bookmarks(&mut self, action: &HideAllBookmarks, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.hide_all_bookmarks(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_toggle_hide_unbookmarked(&mut self, action: &ToggleHideUnbookmarked, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.toggle_hide_unbookmarked(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_unfold_bookmark_at_cursor(&mut self, action: &UnfoldBookmarkAtCursor, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.unfold_bookmark_at_cursor(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_toggle_bookmark_red(&mut self, action: &ToggleBookmarkRed, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.toggle_bookmark_red(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_toggle_bookmark_orange(&mut self, action: &ToggleBookmarkOrange, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.toggle_bookmark_orange(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_toggle_bookmark_yellow(&mut self, action: &ToggleBookmarkYellow, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.toggle_bookmark_yellow(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_toggle_bookmark_green(&mut self, action: &ToggleBookmarkGreen, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.toggle_bookmark_green(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_toggle_bookmark_cyan(&mut self, action: &ToggleBookmarkCyan, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.toggle_bookmark_cyan(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_toggle_bookmark_blue(&mut self, action: &ToggleBookmarkBlue, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.toggle_bookmark_blue(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_toggle_bookmark_purple(&mut self, action: &ToggleBookmarkPurple, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.toggle_bookmark_purple(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_toggle_bookmark_pink(&mut self, action: &ToggleBookmarkPink, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.toggle_bookmark_pink(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_show_only_bookmark_red(&mut self, action: &ShowOnlyBookmarkRed, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.show_only_bookmark_red(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_show_only_bookmark_orange(&mut self, action: &ShowOnlyBookmarkOrange, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.show_only_bookmark_orange(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_show_only_bookmark_yellow(&mut self, action: &ShowOnlyBookmarkYellow, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.show_only_bookmark_yellow(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_show_only_bookmark_green(&mut self, action: &ShowOnlyBookmarkGreen, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.show_only_bookmark_green(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_show_only_bookmark_cyan(&mut self, action: &ShowOnlyBookmarkCyan, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.show_only_bookmark_cyan(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_show_only_bookmark_blue(&mut self, action: &ShowOnlyBookmarkBlue, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.show_only_bookmark_blue(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_show_only_bookmark_purple(&mut self, action: &ShowOnlyBookmarkPurple, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.show_only_bookmark_purple(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_show_only_bookmark_pink(&mut self, action: &ShowOnlyBookmarkPink, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.show_only_bookmark_pink(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_add_custom_break(&mut self, action: &AddCustomBreak, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.add_custom_break(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_remove_custom_break_backward(&mut self, action: &RemoveCustomBreakBackward, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.remove_custom_break_backward(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_remove_custom_break_forward(&mut self, action: &RemoveCustomBreakForward, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.remove_custom_break_forward(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_remove_custom_breaks_in_range(&mut self, action: &RemoveCustomBreaksInRange, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.remove_custom_breaks_in_range(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_join_line(&mut self, action: &JoinLine, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.join_line(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_clear_all_custom_breaks(&mut self, action: &ClearAllCustomBreaks, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.clear_all_custom_breaks(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_set_encoding(&mut self, action: &SetEncoding, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.active_editor(cx) {
            editor.update(cx, |editor, cx| {
                editor.set_encoding(action.encoding);
                cx.notify();
            });
            if let Some(panel) = self.active_editor_view(cx) {
                panel.update(cx, |panel, cx| {
                    panel.focus_hex_view(&FocusHexView, window, cx);
                });
            }
        } else if let Some(diff_view) = self.active_diff_view(cx) {
            diff_view.update(cx, |diff_view, cx| {
                diff_view.set_encoding(action.encoding, cx);
                diff_view.focus_active_side(window, cx);
            });
        }
        cx.notify();
    }

    pub(crate) fn on_action_set_encoding_ascii(&mut self, _: &SetEncodingAscii, window: &mut Window, cx: &mut Context<Self>) {
        self.on_action_set_encoding(&SetEncoding { encoding: Encoding::Ascii }, window, cx);
    }

    pub(crate) fn on_action_set_encoding_utf8(&mut self, _: &SetEncodingUtf8, window: &mut Window, cx: &mut Context<Self>) {
        self.on_action_set_encoding(&SetEncoding { encoding: Encoding::Utf8 }, window, cx);
    }

    pub(crate) fn on_action_set_encoding_utf16le(&mut self, _: &SetEncodingUtf16Le, window: &mut Window, cx: &mut Context<Self>) {
        self.on_action_set_encoding(&SetEncoding { encoding: Encoding::Utf16Le }, window, cx);
    }

    pub(crate) fn on_action_set_encoding_utf16be(&mut self, _: &SetEncodingUtf16Be, window: &mut Window, cx: &mut Context<Self>) {
        self.on_action_set_encoding(&SetEncoding { encoding: Encoding::Utf16Be }, window, cx);
    }

    fn apply_radix(&mut self, radix: crate::core::radix::DisplayRadix, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.active_editor(cx) {
            editor.update(cx, |editor, cx| {
                editor.set_radix(radix);
                cx.notify();
            });
            if let Some(panel) = self.active_editor_view(cx) {
                panel.update(cx, |panel, cx| {
                    panel.focus_hex_view(&FocusHexView, window, cx);
                });
            }
        } else if let Some(diff_view) = self.active_diff_view(cx) {
            diff_view.update(cx, |diff_view, cx| {
                diff_view.set_radix(radix, cx);
                diff_view.focus_active_side(window, cx);
            });
        }
        cx.notify();
    }

    fn apply_group_size(&mut self, group_size: crate::core::radix::ByteGroupSize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.active_editor(cx) {
            editor.update(cx, |editor, cx| {
                editor.set_group_size(group_size);
                cx.notify();
            });
            if let Some(panel) = self.active_editor_view(cx) {
                panel.update(cx, |panel, cx| {
                    panel.focus_hex_view(&FocusHexView, window, cx);
                });
            }
        } else if let Some(diff_view) = self.active_diff_view(cx) {
            diff_view.update(cx, |diff_view, cx| {
                diff_view.set_group_size(group_size, cx);
                diff_view.focus_active_side(window, cx);
            });
        }
        cx.notify();
    }

    fn apply_byte_order(&mut self, is_big_endian: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.active_editor(cx) {
            editor.update(cx, |editor, cx| {
                editor.set_is_big_endian(is_big_endian);
                cx.notify();
            });
            if let Some(panel) = self.active_editor_view(cx) {
                panel.update(cx, |panel, cx| {
                    panel.focus_hex_view(&FocusHexView, window, cx);
                });
            }
        } else if let Some(diff_view) = self.active_diff_view(cx) {
            diff_view.update(cx, |diff_view, cx| {
                diff_view.set_is_big_endian(is_big_endian, cx);
                diff_view.focus_active_side(window, cx);
            });
        }
        cx.notify();
    }

    pub(crate) fn on_action_set_radix_hex(&mut self, _: &SetRadixHex, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_radix(crate::core::radix::DisplayRadix::Hexadecimal, window, cx);
    }

    pub(crate) fn on_action_set_radix_signed_dec(&mut self, _: &SetRadixSignedDec, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_radix(crate::core::radix::DisplayRadix::SignedDecimal, window, cx);
    }

    pub(crate) fn on_action_set_radix_dec(&mut self, _: &SetRadixDec, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_radix(crate::core::radix::DisplayRadix::Decimal, window, cx);
    }

    pub(crate) fn on_action_set_radix_oct(&mut self, _: &SetRadixOct, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_radix(crate::core::radix::DisplayRadix::Octal, window, cx);
    }

    pub(crate) fn on_action_set_radix_bin(&mut self, _: &SetRadixBin, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_radix(crate::core::radix::DisplayRadix::Binary, window, cx);
    }

    pub(crate) fn on_action_set_group_size_1(&mut self, _: &SetGroupSize1, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_group_size(crate::core::radix::ByteGroupSize::One, window, cx);
    }

    pub(crate) fn on_action_set_group_size_2(&mut self, _: &SetGroupSize2, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_group_size(crate::core::radix::ByteGroupSize::Two, window, cx);
    }

    pub(crate) fn on_action_set_group_size_4(&mut self, _: &SetGroupSize4, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_group_size(crate::core::radix::ByteGroupSize::Four, window, cx);
    }

    pub(crate) fn on_action_set_group_size_8(&mut self, _: &SetGroupSize8, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_group_size(crate::core::radix::ByteGroupSize::Eight, window, cx);
    }

    pub(crate) fn on_action_set_byte_order_le(&mut self, _: &SetByteOrderLittleEndian, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_byte_order(false, window, cx);
    }

    pub(crate) fn on_action_set_byte_order_be(&mut self, _: &SetByteOrderBigEndian, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_byte_order(true, window, cx);
    }

    pub(crate) fn on_action_toggle_byte_order(&mut self, _: &ToggleByteOrder, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.active_editor(cx) {
            editor.update(cx, |editor, cx| {
                editor.toggle_byte_order();
                cx.notify();
            });
            if let Some(panel) = self.active_editor_view(cx) {
                panel.update(cx, |panel, cx| {
                    panel.focus_hex_view(&FocusHexView, window, cx);
                });
            }
        } else if let Some(diff_view) = self.active_diff_view(cx) {
            diff_view.update(cx, |diff_view, cx| {
                diff_view.toggle_byte_order(cx);
                diff_view.focus_active_side(window, cx);
            });
        }
        cx.notify();
    }

    pub(crate) fn on_action_clear_structure_definition(&mut self, _: &ClearStructureDefinition, _: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor(cx) else {
            return;
        };
        let document_path = editor.read(cx).document.read().ok().map(|document| document.path().to_path_buf());
        editor.update(cx, |editor, cx| {
            editor.clear_structure_definition();
            cx.notify();
        });

        if let Some(path) = document_path {
            let service = crate::app_state::AppState::global(cx).document_service.clone();
            service.notify_document_changed(&path, cx);
        }

        // The panels observe the editor entity. Clearing and re-binding the
        // same editor here is redundant and can re-enter the Structure Panel
        // while its action handler is still being dispatched.
        cx.notify();
    }

    pub(crate) fn on_action_toggle_inline_structure_view(&mut self, _: &crate::actions::ToggleInlineStructureView, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.active_editor(cx) {
            editor.update(cx, |editor, cx| {
                editor.toggle_inline_structure_view();
                cx.notify();
            });
        }
    }

    pub(crate) fn on_action_expand_all_structure(&mut self, _: &ExpandAllStructure, _: &mut Window, cx: &mut Context<Self>) {
        let struct_tree = self.left_panel.read(cx).struct_tree.clone();
        struct_tree.update(cx, |panel, cx| {
            panel.expand_all(cx);
        });
    }

    pub(crate) fn on_action_collapse_all_structure(&mut self, _: &CollapseAllStructure, _: &mut Window, cx: &mut Context<Self>) {
        let struct_tree = self.left_panel.read(cx).struct_tree.clone();
        struct_tree.update(cx, |panel, cx| {
            panel.collapse_all(cx);
        });
    }

    pub(crate) fn on_action_swap_diff_files(&mut self, _: &SwapDiffFiles, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(diff_view) = self.active_diff_view(cx) {
            diff_view.update(cx, |view, cx| {
                view.swap_documents(window, cx);
            });
        }
    }

    pub(crate) fn on_action_refresh_diff(&mut self, _: &RefreshDiff, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(diff_view) = self.active_diff_view(cx) {
            diff_view.update(cx, |view, cx| {
                view.refresh_diff(window, cx);
            });
        }
    }

    pub(crate) fn on_action_next_difference(&mut self, action: &NextDifference, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(diff_view) = self.active_diff_view(cx) {
            diff_view.update(cx, |view, cx| {
                view.next_difference(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_prev_difference(&mut self, action: &PrevDifference, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(diff_view) = self.active_diff_view(cx) {
            diff_view.update(cx, |view, cx| {
                view.prev_difference(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_next_unsaved_change(&mut self, action: &NextUnsavedChange, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(diff_view) = self.active_diff_view(cx) {
            diff_view.update(cx, |view, cx| {
                view.next_unsaved_change(action, window, cx);
            });
        } else if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.next_unsaved_change(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_prev_unsaved_change(&mut self, action: &PrevUnsavedChange, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(diff_view) = self.active_diff_view(cx) {
            diff_view.update(cx, |view, cx| {
                view.prev_unsaved_change(action, window, cx);
            });
        } else if let Some(panel) = self.active_editor_view(cx) {
            panel.update(cx, |panel, cx| {
                panel.prev_unsaved_change(action, window, cx);
            });
        }
    }

    pub(crate) fn on_action_toggle_sync_scroll(&mut self, action: &ToggleSyncScroll, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(diff_view) = self.active_diff_view(cx) {
            diff_view.update(cx, |view, cx| {
                view.toggle_sync_scroll(action, window, cx);
            });
        }
    }

    pub(crate) fn request_close_tab(&mut self, group_id: usize, tab_id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.pane_tree.read(cx).find_group(group_id) else {
            return;
        };
        let Some(tab) = group.read(cx).tabs.iter().find(|t| t.id == tab_id).cloned() else {
            return;
        };
        self.confirm_close_tabs_excluding_open(&[tab], window, cx, move |workspace, window, cx| {
            if let Some(group) = workspace.pane_tree.read(cx).find_group(group_id) {
                group.update(cx, |g, cx| {
                    g.close_tab_now(tab_id, window, cx);
                });
            }
            workspace.sync_active_editor(window, cx);
            cx.notify();
        });
    }

    pub(crate) fn request_close_group(&mut self, group_id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.pane_tree.read(cx).find_group(group_id) else {
            return;
        };
        let group_tabs = group.read(cx).tabs.clone();
        self.confirm_close_tabs_excluding_open(&group_tabs, window, cx, move |workspace, window, cx| {
            workspace.pane_tree.update(cx, |tree, cx| {
                tree.remove_group(group_id, window, cx);
            });
            workspace.sync_active_editor(window, cx);
            cx.notify();
        });
    }

    pub(crate) fn request_close_other_tabs_in_group(&mut self, group_id: usize, keep_tab_id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.pane_tree.read(cx).find_group(group_id) else {
            return;
        };
        let other_tabs: Vec<crate::ui::pane::TabItem> = group.read(cx).tabs.iter().filter(|t| t.id != keep_tab_id).cloned().collect();
        if other_tabs.is_empty() {
            return;
        }
        self.confirm_close_tabs_excluding_open(&other_tabs, window, cx, move |workspace, window, cx| {
            if let Some(group) = workspace.pane_tree.read(cx).find_group(group_id) {
                group.update(cx, |g, cx| {
                    g.close_other_tabs(keep_tab_id, window, cx);
                });
            }
            workspace.sync_active_editor(window, cx);
            cx.notify();
        });
    }

    pub(crate) fn request_close_tabs_to_right_in_group(&mut self, group_id: usize, target_tab_id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.pane_tree.read(cx).find_group(group_id) else {
            return;
        };
        let right_tabs: Vec<crate::ui::pane::TabItem> = {
            let g = group.read(cx);
            if let Some(pos) = g.tabs.iter().position(|t| t.id == target_tab_id) {
                g.tabs[pos + 1..].to_vec()
            } else {
                Vec::new()
            }
        };
        if right_tabs.is_empty() {
            return;
        }
        self.confirm_close_tabs_excluding_open(&right_tabs, window, cx, move |workspace, window, cx| {
            if let Some(group) = workspace.pane_tree.read(cx).find_group(group_id) {
                group.update(cx, |g, cx| {
                    g.close_tabs_to_right(target_tab_id, window, cx);
                });
            }
            workspace.sync_active_editor(window, cx);
            cx.notify();
        });
    }

    pub(crate) fn request_close_saved_tabs_in_group(&mut self, group_id: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(group) = self.pane_tree.read(cx).find_group(group_id) {
            group.update(cx, |g, cx| {
                g.close_saved_tabs(window, cx);
            });
        }
        self.sync_active_editor(window, cx);
        cx.notify();
    }

    pub(crate) fn on_action_close_active_panel(&mut self, _: &CloseActivePanel, window: &mut Window, cx: &mut Context<Self>) {
        self.pane_tree.update(cx, |tree, cx| {
            tree.close_active_tab(window, cx);
        });
        self.sync_active_editor(window, cx);
        cx.notify();
    }

    pub(crate) fn on_action_activate_next_tab(&mut self, _: &ActivateNextTab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(group) = self.pane_tree.read(cx).active_group(cx) {
            group.update(cx, |g, cx| {
                g.activate_next_tab(window, cx);
            });
        }
    }

    pub(crate) fn on_action_activate_previous_tab(&mut self, _: &ActivatePreviousTab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(group) = self.pane_tree.read(cx).active_group(cx) {
            group.update(cx, |g, cx| {
                g.activate_previous_tab(window, cx);
            });
        }
    }

    pub(crate) fn on_action_activate_tab(&mut self, action: &ActivateTab, window: &mut Window, cx: &mut Context<Self>) {
        if action.index > 0 {
            let zero_based = action.index - 1;
            if let Some(group) = self.pane_tree.read(cx).active_group(cx) {
                group.update(cx, |g, cx| {
                    g.activate_tab(zero_based, window, cx);
                });
            }
        }
    }

    pub(crate) fn on_action_close_other_tabs(&mut self, _: &CloseOtherTabs, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(group) = self.pane_tree.read(cx).active_group(cx) {
            let (group_id, active_id) = {
                let g = group.read(cx);
                (g.id, g.active_tab().map(|t| t.id))
            };
            if let Some(active_id) = active_id {
                self.request_close_other_tabs_in_group(group_id, active_id, window, cx);
            }
        }
    }

    pub(crate) fn on_action_close_tabs_to_right(&mut self, _: &CloseTabsToRight, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(group) = self.pane_tree.read(cx).active_group(cx) {
            let (group_id, active_id) = {
                let g = group.read(cx);
                (g.id, g.active_tab().map(|t| t.id))
            };
            if let Some(active_id) = active_id {
                self.request_close_tabs_to_right_in_group(group_id, active_id, window, cx);
            }
        }
    }

    pub(crate) fn on_action_close_saved_tabs(&mut self, _: &CloseSavedTabs, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(group_id) = self.pane_tree.read(cx).active_group(cx).map(|g| g.read(cx).id) {
            self.request_close_saved_tabs_in_group(group_id, window, cx);
        }
    }

    pub(crate) fn on_action_close_all_tabs(&mut self, _: &CloseAllTabs, window: &mut Window, cx: &mut Context<Self>) {
        let all_tabs: Vec<crate::ui::pane::TabItem> = self.pane_tree.read(cx).all_groups().iter().flat_map(|g| g.read(cx).tabs.clone()).collect();
        self.confirm_close_tabs(&all_tabs, window, cx, |workspace, window, cx| {
            workspace.pane_tree.update(cx, |tree, cx| {
                tree.clear(cx);
            });
            workspace.sync_active_editor(window, cx);
            cx.notify();
        });
    }

    pub(crate) fn on_action_reveal_in_explorer(&mut self, _: &RevealInExplorer, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.active_editor(cx) {
            let path = editor.read(cx).document.read().ok().map(|d| d.path().to_path_buf());
            if let Some(path) = path {
                reveal_in_file_explorer(&path);
            }
        }
    }

    pub(crate) fn on_action_split_right(&mut self, _: &SplitRight, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(group) = self.pane_tree.read(cx).active_group(cx) {
            group.update(cx, |g, cx| {
                g.split_active_tab(SplitDirection::Horizontal, window, cx);
            });
        }
    }

    pub(crate) fn on_action_split_down(&mut self, _: &SplitDown, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(group) = self.pane_tree.read(cx).active_group(cx) {
            group.update(cx, |g, cx| {
                g.split_active_tab(SplitDirection::Vertical, window, cx);
            });
        }
    }

    pub(crate) fn on_action_focus_next_pane(&mut self, _: &FocusNextPane, window: &mut Window, cx: &mut Context<Self>) {
        self.pane_tree.update(cx, |tree, cx| {
            tree.focus_adjacent_group(true, window, cx);
        });
    }

    pub(crate) fn on_action_focus_prev_pane(&mut self, _: &FocusPrevPane, window: &mut Window, cx: &mut Context<Self>) {
        self.pane_tree.update(cx, |tree, cx| {
            tree.focus_adjacent_group(false, window, cx);
        });
    }

    pub(crate) fn on_action_open_settings(&mut self, _: &OpenSettings, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_view(window, cx);
    }

    pub(crate) fn on_action_open_about(&mut self, _: &OpenAbout, window: &mut Window, cx: &mut Context<Self>) {
        self.open_about_modal(window, cx);
    }

    pub(crate) fn open_settings_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_view_at(None, window, cx);
    }

    pub(crate) fn open_settings_view_at(
        &mut self,
        target: Option<crate::ui::views::settings_view::SettingsTarget>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::ui::views::settings_view::SettingsView;

        // Check if settings is already open in any group
        for group in self.pane_tree.read(cx).all_groups() {
            for (idx, tab) in group.read(cx).tabs.iter().enumerate() {
                if let Some(settings_view) = tab.content.downcast::<Entity<SettingsView>>() {
                    group.update(cx, |g, cx| {
                        g.activate_tab(idx, window, cx);
                    });
                    self.pane_tree.update(cx, |tree, cx| {
                        tree.set_active_group(group.read(cx).id, cx);
                    });
                    self.sync_active_editor(window, cx);
                    if let Some(target) = target {
                        settings_view.update(cx, |view, cx| {
                            view.jump_to_setting(target, window, cx);
                        });
                    }
                    cx.notify();
                    return;
                }
            }
        }

        let settings_view = cx.new(|cx| SettingsView::new(window, cx));
        let content = TabContent::new(settings_view.clone());
        self.pane_tree.update(cx, |tree, cx| {
            tree.open_tab(content, window, cx);
        });
        self.sync_active_editor(window, cx);
        if let Some(target) = target {
            settings_view.update(cx, |view, cx| {
                view.jump_to_setting(target, window, cx);
            });
        }
        cx.notify();
    }

    pub(crate) fn on_action_new_scratchpad(&mut self, _: &crate::actions::NewScratchpad, window: &mut Window, cx: &mut Context<Self>) {
        self.create_new_scratchpad(None, window, cx);
    }

    pub(crate) fn create_new_scratchpad(&mut self, custom_title: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        use crate::service::ScratchService;

        let current_path = self.scratchpad_panel.read(cx).file_path().to_path_buf();
        let (id, path) = if !current_path.exists() {
            let id = self.scratchpad_panel.read(cx).id();
            (id, current_path)
        } else {
            let open_ids: Vec<usize> = self.all_open_scratchpads(cx).iter().map(|sp| sp.read(cx).id()).collect();
            let id = ScratchService::next_available_id(&open_ids);
            let path = ScratchService::scratch_file_path(id).unwrap_or_else(|| PathBuf::from(format!("scratch_{id}.md")));
            (id, path)
        };

        let target_file = self.active_file_path(cx);
        let content = crate::ui::views::scratchpad_view::default_content_for_target(target_file.as_deref(), custom_title);

        // Persist initial scratch file immediately so it appears on disk and in menus
        if let Err(e) = ScratchService::save_scratch_atomic(&path, &content) {
            let detail = crate::ui::i18n::errors::format_scratch_service_error(&e);
            eprintln!("Failed to save initial scratchpad to {}: {}", path.display(), detail);
            window.push_notification(
                crate::ui::notification::error(rust_i18n::t!("workspace.notify_failed_create_scratchpad", detail = detail).into_owned()),
                cx,
            );
        }

        self.scratchpad_panel.update(cx, |sp, cx| {
            sp.load_file(id, path, content, window, cx);
        });
        crate::ui::menus::update_application_menus(cx);
        self.set_right_panel_visible(true, window, cx);
        self.scratchpad_panel.update(cx, |sp, cx| {
            sp.focus(window, cx);
        });
        cx.notify();
    }

    pub(crate) fn on_action_open_scratchpad_file(&mut self, action: &crate::actions::OpenScratchpadFile, window: &mut Window, cx: &mut Context<Self>) {
        self.open_scratchpad_file(action.path.clone(), window, cx);
    }

    pub(crate) fn on_action_quick_open(&mut self, _: &crate::actions::QuickOpen, window: &mut Window, cx: &mut Context<Self>) {
        self.open_quick_open(window, cx);
    }

    pub(crate) fn on_action_command_palette(&mut self, _: &crate::actions::CommandPalette, window: &mut Window, cx: &mut Context<Self>) {
        self.open_command_palette(window, cx);
    }

    pub(crate) fn on_action_open_scratchpad_palette(&mut self, _: &crate::actions::OpenScratchpadPalette, window: &mut Window, cx: &mut Context<Self>) {
        self.open_quick_open(window, cx);
    }

    pub(crate) fn on_action_toggle_scratchpad_mode(&mut self, _: &crate::actions::ToggleScratchpadMode, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(scratchpad) = self.active_scratchpad(cx) {
            scratchpad.update(cx, |sp, cx| {
                sp.cycle_mode(cx);
            });
            cx.notify();
        }
    }

    pub(crate) fn open_scratchpad_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        use crate::service::ScratchService;
        use crate::ui::views::scratchpad_view::{DEFAULT_SCRATCHPAD_CONTENT, ScratchpadView};

        let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());

        // Check if already open in central pane tree
        for group in self.pane_tree.read(cx).all_groups() {
            let g = group.read(cx);
            for (tab_ix, tab) in g.tabs.iter().enumerate() {
                if let Some(sp) = tab.content.downcast::<Entity<ScratchpadView>>() {
                    let sp_path = sp.read(cx).file_path().canonicalize().unwrap_or_else(|_| sp.read(cx).file_path().to_path_buf());
                    if sp_path == canonical {
                        let group_id = g.id;
                        group.update(cx, |g, cx| {
                            g.activate_tab(tab_ix, window, cx);
                        });
                        self.pane_tree.update(cx, |tree, cx| {
                            tree.set_active_group(group_id, cx);
                        });
                        self.sync_active_editor(window, cx);
                        if cx.has_global::<crate::settings::ScratchpadSettings>() {
                            cx.update_global::<crate::settings::ScratchpadSettings, _>(|settings, _| {
                                settings.set_last_open_file(Some(canonical));
                            });
                            crate::settings::save_current(cx);
                        }
                        sp.update(cx, |sp, cx| {
                            sp.focus(window, cx);
                        });
                        cx.notify();
                        return;
                    }
                }
            }
        }

        let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let id = ScratchService::extract_id_from_filename(filename).unwrap_or_else(|| {
            let open_ids = vec![self.scratchpad_panel.read(cx).id()];
            ScratchService::next_available_id(&open_ids)
        });
        let content = ScratchService::load_scratch(&path).unwrap_or_else(|_| DEFAULT_SCRATCHPAD_CONTENT.to_string());
        self.scratchpad_panel.update(cx, |sp, cx| {
            sp.load_file(id, path, content, window, cx);
        });
        self.set_right_panel_visible(true, window, cx);
        self.scratchpad_panel.update(cx, |sp, cx| {
            sp.focus(window, cx);
        });
        cx.notify();
    }

    pub(crate) fn on_action_reveal_scratches_in_explorer(&mut self, _: &crate::actions::RevealScratchesInExplorer, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(active_scratch) = self.active_scratchpad(cx) {
            let path = active_scratch.read(cx).file_path().to_path_buf();
            if path.exists() {
                reveal_in_file_explorer(&path);
                return;
            }
        }

        if let Ok(dir) = crate::service::ScratchService::ensure_scratches_dir() {
            reveal_directory_in_explorer(&dir);
        }
    }

    pub(crate) fn on_action_navigate_to_offset(&mut self, action: &crate::actions::NavigateToOffset, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = crate::core::offset_link::parse_offset_link(&action.target) else {
            return;
        };

        let target_file = action
            .target_file
            .clone()
            .or_else(|| self.active_scratchpad(cx).and_then(|sp| sp.read(cx).target_file()));

        if let Some(ref target_path) = target_file {
            if let Some(editor_view) = self.find_or_activate_editor_view_for_path(target_path, window, cx) {
                let focus_handle = editor_view.read(cx).focus_handle(cx);
                focus_handle.focus(window, cx);
                editor_view.update(cx, |view, cx| match target {
                    crate::core::offset_link::OffsetLinkTarget::Offset(off) => {
                        view.jump_to_offset(off, false, cx);
                    }
                    crate::core::offset_link::OffsetLinkTarget::Range(range) => {
                        view.jump_to_range(range, cx);
                    }
                });
                cx.notify();
                return;
            }

            // Target file is not open in any editor tab; open it anew
            let view = cx.entity().clone();
            let target_path_clone = target_path.clone();
            cx.spawn_in(window, async move |_, window| {
                let document_service_opt = window.update(|_, cx| crate::app_state::AppState::global(cx).document_service.clone()).ok();
                if let Some(document_service) = document_service_opt {
                    match document_service.open_file(target_path_clone.clone()).await {
                        Ok(document) => {
                            let canonical_recent = document
                                .read()
                                .ok()
                                .map(|d| d.path().to_path_buf())
                                .unwrap_or_else(|| target_path_clone.clone());
                            window
                                .update(|window, cx| {
                                    view.update(cx, |this, cx| {
                                        this.record_recent_file(canonical_recent, Some(crate::core::format::FileFormat::Binary), cx);
                                        let editor_view = this.open_editor_view(document, window, cx);
                                        let focus_handle = editor_view.read(cx).focus_handle(cx);
                                        focus_handle.focus(window, cx);
                                        editor_view.update(cx, |view, cx| match target {
                                            crate::core::offset_link::OffsetLinkTarget::Offset(off) => {
                                                view.jump_to_offset(off, false, cx);
                                            }
                                            crate::core::offset_link::OffsetLinkTarget::Range(range) => {
                                                view.jump_to_range(range, cx);
                                            }
                                        });
                                        cx.notify();
                                    });
                                })
                                .ok();
                        }
                        Err(e) => {
                            let detail = crate::ui::i18n::errors::format_document_service_error(&e);
                            window
                                .update(|window, cx| {
                                    window.push_notification(
                                        crate::ui::notification::error(
                                            rust_i18n::t!("workspace.notify_failed_open_target_file", path = target_path_clone.display(), detail = detail)
                                                .into_owned(),
                                        ),
                                        cx,
                                    );
                                })
                                .ok();
                        }
                    }
                }
            })
            .detach();
            return;
        }

        if let Some(editor_view) = self.find_or_activate_editor_view(window, cx) {
            let focus_handle = editor_view.read(cx).focus_handle(cx);
            focus_handle.focus(window, cx);
            editor_view.update(cx, |view, cx| match target {
                crate::core::offset_link::OffsetLinkTarget::Offset(off) => {
                    view.jump_to_offset(off, false, cx);
                }
                crate::core::offset_link::OffsetLinkTarget::Range(range) => {
                    view.jump_to_range(range, cx);
                }
            });
            cx.notify();
        }
    }

    pub(crate) fn on_action_insert_active_offset_only(&mut self, _: &crate::actions::InsertActiveOffsetOnly, window: &mut Window, cx: &mut Context<Self>) {
        self.insert_active_editor_content_into_scratchpad(ScratchpadInsertMode::OffsetOnly, window, cx);
    }

    pub(crate) fn on_action_insert_active_text(&mut self, _: &crate::actions::InsertActiveText, window: &mut Window, cx: &mut Context<Self>) {
        self.insert_active_editor_content_into_scratchpad(ScratchpadInsertMode::Text, window, cx);
    }

    pub(crate) fn on_action_insert_active_hex_bytes(&mut self, _: &crate::actions::InsertActiveHexBytes, window: &mut Window, cx: &mut Context<Self>) {
        self.insert_active_editor_content_into_scratchpad(ScratchpadInsertMode::HexBytes, window, cx);
    }

    pub(crate) fn insert_active_editor_content_into_scratchpad(&mut self, mode: ScratchpadInsertMode, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor_view) = self.effective_editor_view(cx).or_else(|| self.any_editor_view(cx)) else {
            window.push_notification(
                crate::ui::notification::warning(rust_i18n::t!("workspace.notify_no_editor_to_link").into_owned()),
                cx,
            );
            return;
        };

        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
        let (inserted_text, label) = {
            let ed_view = editor_view.read(cx);
            let editor = ed_view.editor().read(cx);
            let doc = editor.document.read().expect("document read lock");
            let total = doc.buffer().len();
            let selection = editor.cursor.selection_range(total);
            let cursor = editor.cursor.offset.min(total);

            let (text, label) = match mode {
                ScratchpadInsertMode::OffsetOnly => {
                    let formatted = if let Some(range) = selection {
                        let start_addr = doc.offset_to_address(range.start);
                        if range.len() > 1 {
                            let end_addr = doc.offset_to_address(range.end.saturating_sub(1));
                            crate::core::offset_link::format_address_range_plain(start_addr, end_addr, total, hex_case)
                        } else {
                            crate::core::offset_link::format_address_plain(start_addr, total, hex_case)
                        }
                    } else {
                        let addr = doc.offset_to_address(cursor);
                        crate::core::offset_link::format_address_plain(addr, total, hex_case)
                    };
                    (formatted, rust_i18n::t!("workspace.insert_kind_offset").into_owned())
                }
                ScratchpadInsertMode::Text => {
                    let (start, len) = if let Some(range) = selection {
                        (range.start, range.len())
                    } else if cursor < total {
                        (cursor, 1)
                    } else {
                        (0, 0)
                    };
                    let text = if len == 0 {
                        String::new()
                    } else {
                        let slice = doc.buffer().get_range(start, len);
                        if let Some(enc_rs) = editor.options.encoding.encoding_rs_ref() {
                            let (decoded, _, _) = enc_rs.decode(slice);
                            decoded.into_owned()
                        } else {
                            String::from_utf8_lossy(slice).into_owned()
                        }
                    };
                    (text, rust_i18n::t!("workspace.insert_kind_text").into_owned())
                }
                ScratchpadInsertMode::HexBytes => {
                    let (start, len) = if let Some(range) = selection {
                        (range.start, range.len())
                    } else if cursor < total {
                        (cursor, 1)
                    } else {
                        (0, 0)
                    };
                    let text = if len == 0 {
                        String::new()
                    } else {
                        let slice = doc.buffer().get_range(start, len);
                        crate::core::format::format_hex_spaces(slice, hex_case)
                    };
                    (text, rust_i18n::t!("workspace.insert_kind_hex_bytes").into_owned())
                }
            };
            (text, label)
        };

        if inserted_text.is_empty() {
            window.push_notification(
                crate::ui::notification::warning(rust_i18n::t!("workspace.notify_no_content_to_insert").into_owned()),
                cx,
            );
            return;
        }

        if let Some(scratchpad) = self.any_scratchpad(cx) {
            self.set_right_panel_visible(true, window, cx);
            scratchpad.update(cx, |sp, cx| {
                sp.insert_text(&inserted_text, window, cx);
            });
            window.push_notification(
                crate::ui::notification::info(rust_i18n::t!("workspace.notify_inserted_into_scratchpad", kind = label).into_owned()),
                cx,
            );
        } else {
            window.push_notification(
                crate::ui::notification::warning(rust_i18n::t!("workspace.notify_no_scratchpad_to_insert").into_owned()),
                cx,
            );
        }
    }

    pub(crate) fn on_action_open_visual_map(&mut self, _: &OpenVisualMap, window: &mut Window, cx: &mut Context<Self>) {
        self.select_activity(Activity::Map, window, cx);
    }

    pub(crate) fn on_action_toggle_left_panel(&mut self, _: &ToggleLeftPanel, window: &mut Window, cx: &mut Context<Self>) {
        self.set_left_panel_visible(!self.is_left_panel_visible, window, cx);
    }

    pub(crate) fn on_action_toggle_right_panel(&mut self, _: &crate::actions::ToggleRightPanel, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_right_panel_visible {
            self.update_scratchpad_for_active_file_if_untouched(window, cx);
        }
        self.set_right_panel_visible(!self.is_right_panel_visible, window, cx);
    }

    pub(crate) fn on_action_toggle_search_panel(&mut self, _: &crate::actions::ToggleSearchPanel, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_left_panel_visible || self.left_panel.read(cx).active_tab != LeftPanelTab::Search {
            self.left_panel.update(cx, |p, cx| {
                p.set_tab(LeftPanelTab::Search, cx);
            });
            self.set_left_panel_visible(true, window, cx);
        }
        let focus_handle = self.left_panel.read(cx).search_panel.read(cx).focus_handle(cx);
        focus_handle.focus(window, cx);
    }

    pub(crate) fn on_action_show_files_tab(&mut self, _: &ShowFilesTab, window: &mut Window, cx: &mut Context<Self>) {
        self.select_activity(Activity::Files, window, cx);
    }

    pub(crate) fn on_action_show_search_tab(&mut self, _: &ShowSearchTab, window: &mut Window, cx: &mut Context<Self>) {
        self.select_activity(Activity::Search, window, cx);
    }

    pub(crate) fn on_action_show_strings_tab(&mut self, _: &ShowStringsTab, window: &mut Window, cx: &mut Context<Self>) {
        self.select_activity(Activity::Strings, window, cx);
    }

    pub(crate) fn on_action_show_compression_tab(&mut self, _: &ShowCompressionTab, window: &mut Window, cx: &mut Context<Self>) {
        self.select_activity(Activity::Compression, window, cx);
    }

    pub(crate) fn on_action_decompress_selection(&mut self, action: &DecompressSelection, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor_entity) = self
            .active_editor(cx)
            .or_else(|| self.active_diff_view(cx).map(|diff| diff.read(cx).active_side_editor()))
        else {
            return;
        };

        let Some(target) = extract_selection_decompress_target(editor_entity.read(cx)) else {
            return;
        };

        if let Some(prev_cancel) = self.selection_decompress_cancel.take() {
            prev_cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.selection_decompress_task = None;
        self.selection_decompress_generation = self.selection_decompress_generation.wrapping_add(1);
        let generation = self.selection_decompress_generation;

        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.selection_decompress_cancel = Some(std::sync::Arc::clone(&cancel));

        let algorithm = action.algorithm;
        let service = crate::app_state::AppState::global(cx).compression_service.clone();
        let bg_task = service.decompress_stream(algorithm, target.buffer, target.offset, target.compressed_len, None, cancel, cx);
        let source_path = target.source_path;
        let address = target.address;

        let task = cx.spawn_in(window, async move |this, window| {
            let result = bg_task.await;
            let _ = window.update(|window, cx| {
                if let Some(this) = this.upgrade() {
                    this.update(cx, |this, cx| {
                        if this.selection_decompress_generation != generation {
                            return;
                        }
                        this.selection_decompress_task = None;
                        this.selection_decompress_cancel = None;
                        match result {
                            Ok(buffer) => {
                                this.open_decompressed_document(algorithm, &source_path, address, buffer, window, cx);
                            }
                            Err(crate::core::compression::CompressionError::Cancelled { .. }) => {}
                            Err(err) => {
                                let detail = crate::ui::i18n::errors::format_compression_error(&err);
                                let message = match algorithm {
                                    crate::core::compression::CompressionAlgorithm::Base64 => {
                                        rust_i18n::t!("workspace.notify_failed_decode_selection", algorithm = algorithm.label(), detail = detail).into_owned()
                                    }
                                    _ => rust_i18n::t!("workspace.notify_failed_decompress_selection", algorithm = algorithm.label(), detail = detail)
                                        .into_owned(),
                                };
                                window.push_notification(crate::ui::notification::error(message), cx);
                            }
                        }
                        cx.notify();
                    });
                }
            });
        });

        self.selection_decompress_task = Some(task);
    }

    pub(crate) fn on_action_show_structure_tab(&mut self, _: &ShowStructureTab, window: &mut Window, cx: &mut Context<Self>) {
        self.select_activity(Activity::Structure, window, cx);
    }

    pub(crate) fn on_action_show_inspector_tab(&mut self, _: &ShowInspectorTab, window: &mut Window, cx: &mut Context<Self>) {
        self.select_activity(Activity::Inspector, window, cx);
    }

    pub(crate) fn on_action_show_checksum_tab(&mut self, _: &ShowChecksumTab, window: &mut Window, cx: &mut Context<Self>) {
        self.select_activity(Activity::Checksum, window, cx);
    }

    pub(crate) fn on_action_show_bookmarks_tab(&mut self, _: &ShowBookmarksTab, window: &mut Window, cx: &mut Context<Self>) {
        self.select_activity(Activity::Bookmarks, window, cx);
    }

    pub(crate) fn on_action_show_patterns_tab(&mut self, _: &ShowPatternsTab, window: &mut Window, cx: &mut Context<Self>) {
        self.select_activity(Activity::Patterns, window, cx);
    }

    pub(crate) fn on_action_show_yara_tab(&mut self, _: &ShowYaraTab, window: &mut Window, cx: &mut Context<Self>) {
        self.select_activity(Activity::Yara, window, cx);
    }

    pub(crate) fn on_action_add_selection_to_patterns(&mut self, _: &AddSelectionToPatterns, window: &mut Window, cx: &mut Context<Self>) {
        let selected_bytes: Option<Vec<u8>> = self.active_editor(cx).and_then(|editor| {
            let ed = editor.read(cx);
            let range = ed.selection_range()?;
            if range.is_empty() {
                return None;
            }
            let doc = ed.document.read().ok()?;
            let len = range.len().min(crate::ui::panels::pattern_panel::model::MAX_SELECTION_PATTERN_BYTES);
            Some(doc.buffer().get_range(range.start, len).to_vec())
        });
        let Some(bytes) = selected_bytes else {
            return;
        };
        if bytes.is_empty() {
            return;
        }
        self.select_activity(Activity::Patterns, window, cx);
        let pattern_panel = self.left_panel.read(cx).pattern_panel.clone();
        pattern_panel.update(cx, |panel, cx| {
            panel.start_new_pattern_from_bytes(&bytes, window, cx);
        });
    }

    pub(crate) fn activity_to_tab(activity: Activity) -> LeftPanelTab {
        match activity {
            Activity::Files => LeftPanelTab::Files,
            Activity::Search => LeftPanelTab::Search,
            Activity::Strings => LeftPanelTab::Strings,
            Activity::Compression => LeftPanelTab::Compression,
            Activity::Structure => LeftPanelTab::Structure,
            Activity::Inspector => LeftPanelTab::Inspector,
            Activity::Map => LeftPanelTab::Map,
            Activity::Checksum => LeftPanelTab::Checksum,
            Activity::Bookmarks => LeftPanelTab::Bookmarks,
            Activity::Patterns => LeftPanelTab::Patterns,
            Activity::Yara => LeftPanelTab::Yara,
        }
    }

    pub(crate) fn compute_panel_activity_transition(is_left_panel_visible: bool, current_tab: LeftPanelTab, activity: Activity) -> PanelActivityTransition {
        let target_tab = Self::activity_to_tab(activity);
        let should_change_tab = current_tab != target_tab;
        let should_open_panel = !is_left_panel_visible;
        PanelActivityTransition {
            target_tab,
            should_change_tab,
            should_open_panel,
        }
    }

    pub(crate) fn compute_panel_activity_toggle_action(
        is_left_panel_visible: bool,
        current_tab: LeftPanelTab,
        activity: Activity,
    ) -> PanelActivityToggleAction {
        let target_tab = Self::activity_to_tab(activity);
        if is_left_panel_visible && current_tab == target_tab {
            PanelActivityToggleAction::Close
        } else {
            PanelActivityToggleAction::OpenOrSwitch(Self::compute_panel_activity_transition(is_left_panel_visible, current_tab, activity))
        }
    }

    pub(crate) fn toggle_activity(&mut self, activity: Activity, window: &mut Window, cx: &mut Context<Self>) {
        let current_tab = self.left_panel.read(cx).active_tab;
        match Self::compute_panel_activity_toggle_action(self.is_left_panel_visible, current_tab, activity) {
            PanelActivityToggleAction::Close => {
                self.set_left_panel_visible(false, window, cx);
            }
            PanelActivityToggleAction::OpenOrSwitch(_) => {
                self.select_activity(activity, window, cx);
            }
        }
    }
    pub(crate) fn select_activity(&mut self, activity: Activity, window: &mut Window, cx: &mut Context<Self>) {
        let current_tab = self.left_panel.read(cx).active_tab;
        let transition = Self::compute_panel_activity_transition(self.is_left_panel_visible, current_tab, activity);

        if transition.should_change_tab {
            self.left_panel.update(cx, |p, cx| {
                p.set_tab(transition.target_tab, cx);
            });
        }

        if transition.should_open_panel || transition.should_change_tab {
            self.set_left_panel_visible(true, window, cx);
        }

        let focus_handle = self.left_panel.read(cx).focus_handle(cx);
        focus_handle.focus(window, cx);
        cx.notify();
    }
}

/// Reveals a file in the platform's native file explorer (Explorer on Windows, Finder on macOS, xdg-open on Linux).
pub(crate) fn reveal_in_file_explorer(path: &std::path::Path) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.to_string_lossy()))
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg("-R").arg(path).spawn();
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let parent = path.parent().unwrap_or(path);
        let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
    }
}

/// Reveals a directory in the platform's native file explorer.
fn reveal_directory_in_explorer(dir: &std::path::Path) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(dir).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(dir).spawn();
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}
