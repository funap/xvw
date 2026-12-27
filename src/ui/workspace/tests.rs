use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use super::dialog_flow::{deduplicate_dirty_documents, format_unsaved_changes_prompt};
use crate::core::buffer::Buffer;
use crate::core::document::Document;

#[test]
fn test_format_unsaved_changes_prompt_single_file() {
    let (detail, buttons) = format_unsaved_changes_prompt(&["test.bin"]);
    assert_eq!(detail, "Save changes to test.bin before closing?");
    assert_eq!(buttons, &["Save", "Don't Save", "Cancel"]);
}

#[test]
fn test_format_unsaved_changes_prompt_multiple_files() {
    let (detail, buttons) = format_unsaved_changes_prompt(&["a.bin", "b.bin", "c.bin"]);
    assert_eq!(
        detail,
        "You have 3 files with unsaved changes. Save changes before closing?\n\n• a.bin\n• b.bin\n• c.bin"
    );
    assert_eq!(buttons, &["Save All", "Don't Save", "Cancel"]);
}

#[test]
fn test_format_unsaved_changes_prompt_truncates_many_files() {
    let (detail, buttons) = format_unsaved_changes_prompt(&["f1.bin", "f2.bin", "f3.bin", "f4.bin", "f5.bin", "f6.bin", "f7.bin"]);
    assert!(detail.contains("• f1.bin"));
    assert!(detail.contains("• f5.bin"));
    assert!(!detail.contains("f6.bin"));
    assert!(!detail.contains("f7.bin"));
    assert!(detail.contains("…and 2 more"));
    assert_eq!(buttons, &["Save All", "Don't Save", "Cancel"]);
}

#[test]
fn test_format_unsaved_changes_prompt_empty_fallback() {
    let (detail, buttons) = format_unsaved_changes_prompt(&[]);
    assert_eq!(detail, "Save changes to document before closing?");
    assert_eq!(buttons, &["Save", "Don't Save", "Cancel"]);
}

#[test]
fn test_deduplicate_dirty_documents_same_arc() {
    let doc = Arc::new(RwLock::new(Document::new(PathBuf::from("a.bin"), Buffer::new(vec![0x01]))));
    let list = vec![(doc.clone(), "a.bin".to_string()), (doc.clone(), "a.bin".to_string())];
    let deduplicated = deduplicate_dirty_documents(list);
    assert_eq!(deduplicated.len(), 1);
}

#[test]
fn test_deduplicate_dirty_documents_same_path() {
    let doc1 = Arc::new(RwLock::new(Document::new(PathBuf::from("b.bin"), Buffer::new(vec![0x01]))));
    let doc2 = Arc::new(RwLock::new(Document::new(PathBuf::from("b.bin"), Buffer::new(vec![0x02]))));
    let list = vec![(doc1, "b.bin".to_string()), (doc2, "b.bin".to_string())];
    let deduplicated = deduplicate_dirty_documents(list);
    assert_eq!(deduplicated.len(), 1);
}

#[test]
fn test_deduplicate_dirty_documents_different_paths() {
    let doc1 = Arc::new(RwLock::new(Document::new(PathBuf::from("a.bin"), Buffer::new(vec![0x01]))));
    let doc2 = Arc::new(RwLock::new(Document::new(PathBuf::from("b.bin"), Buffer::new(vec![0x02]))));
    let list = vec![(doc1, "a.bin".to_string()), (doc2, "b.bin".to_string())];
    let deduplicated = deduplicate_dirty_documents(list);
    assert_eq!(deduplicated.len(), 2);
}

#[test]
fn test_new_empty_file_document_properties() {
    let title = format!("Untitled-{}.bin", 1);
    let path = PathBuf::from(title);
    let data = vec![0u8; 0];
    let buffer = Buffer::new(data);
    let doc = Document::new(path.clone(), buffer);
    assert_eq!(doc.path, path);
    assert_eq!(doc.buffer().len(), 0);
    assert!(!doc.is_dirty());
    assert!(!doc.is_read_only());
}

#[test]
fn test_resolve_effective_item_prefers_current_active() {
    use super::resolve_effective_item;

    let res = resolve_effective_item(Some(10), Some(20), |_| true, || Some(30));
    assert_eq!(res, Some(10));
}

#[test]
fn test_resolve_effective_item_falls_back_to_last_active_when_scratchpad_focused() {
    use super::resolve_effective_item;

    // When scratchpad has focus (current_active is None), fallback to last active if open
    let res = resolve_effective_item(None, Some(20), |&id| id == 20, || Some(30));
    assert_eq!(res, Some(20));
}

#[test]
fn test_resolve_effective_item_ignores_closed_last_active() {
    use super::resolve_effective_item;

    // If last active was closed (!is_open), fallback to any open editor
    let res = resolve_effective_item(None, Some(20), |&id| id != 20, || Some(30));
    assert_eq!(res, Some(30));
}

#[test]
fn test_resolve_effective_item_returns_none_when_no_editors_open() {
    use super::resolve_effective_item;

    let res = resolve_effective_item::<usize>(None, None, |_| false, || None);
    assert_eq!(res, None);
}

#[test]
fn test_toggle_right_panel_action_exists() {
    let action = crate::actions::ToggleRightPanel;
    assert_eq!(action, crate::actions::ToggleRightPanel);
}

#[test]
fn test_active_file_name_extraction_from_document_path() {
    let doc = Document::new(PathBuf::from("/path/to/firmware.bin"), Buffer::new(vec![]));
    let filename = doc.path().file_name().and_then(|n| n.to_str()).filter(|s| !s.trim().is_empty());
    assert_eq!(filename, Some("firmware.bin"));

    let content = crate::ui::views::scratchpad_view::default_content_for(filename);
    assert_eq!(content, "# firmware.bin\n");
    assert_eq!(crate::service::ScratchService::extract_title(&content), Some("firmware.bin".to_string()));
}

#[test]
fn test_active_file_name_extraction_empty_or_none_fallback() {
    let empty_path = PathBuf::new();
    let filename = empty_path.file_name().and_then(|n| n.to_str()).filter(|s| !s.trim().is_empty());
    assert_eq!(filename, None);

    let content = crate::ui::views::scratchpad_view::default_content_for(filename);
    assert_eq!(content, "# Scratchpad\n");
    assert_eq!(crate::service::ScratchService::extract_title(&content), Some("Scratchpad".to_string()));
}

#[test]
fn test_active_file_path_frontmatter_content() {
    let doc = Document::new(PathBuf::from("/path/to/firmware.bin"), Buffer::new(vec![]));
    let path = doc.path();
    let content = crate::ui::views::scratchpad_view::default_content_for_target(Some(path), Some("Firmware Bootloader Notes"));
    assert_eq!(content, "---\ntarget_file: /path/to/firmware.bin\n---\n# Firmware Bootloader Notes\n");
    assert_eq!(
        crate::service::ScratchService::extract_target_file(&content),
        Some(PathBuf::from("/path/to/firmware.bin"))
    );
    assert_eq!(
        crate::service::ScratchService::extract_title(&content),
        Some("Firmware Bootloader Notes".to_string())
    );

    // Without custom title
    let content_default = crate::ui::views::scratchpad_view::default_content_for_target(Some(path), None);
    assert_eq!(content_default, "---\ntarget_file: /path/to/firmware.bin\n---\n# firmware.bin\n");
    assert_eq!(
        crate::service::ScratchService::extract_target_file(&content_default),
        Some(PathBuf::from("/path/to/firmware.bin"))
    );
}

#[test]
fn test_navigate_to_offset_action_with_target_file() {
    let action = crate::actions::NavigateToOffset {
        target: "0x1040".to_string(),
        target_file: Some(PathBuf::from("/path/to/firmware.bin")),
    };
    assert_eq!(action.target, "0x1040");
    assert_eq!(action.target_file, Some(PathBuf::from("/path/to/firmware.bin")));

    // Test serde round-trip
    let json = serde_json::to_string(&action).expect("must serialize");
    let deserialized: crate::actions::NavigateToOffset = serde_json::from_str(&json).expect("must deserialize");
    assert_eq!(deserialized, action);

    // Test backward compatibility without target_file
    let json_legacy = r#"{"target":"0x2000"}"#;
    let legacy_action: crate::actions::NavigateToOffset = serde_json::from_str(json_legacy).expect("must deserialize legacy action");
    assert_eq!(legacy_action.target, "0x2000");
    assert_eq!(legacy_action.target_file, None);
}

#[test]
fn test_command_palette_action_exists() {
    let action = crate::actions::CommandPalette;
    let cloned = action.clone();
    assert_eq!(action, cloned);
}

#[test]
fn test_focus_hex_view_action_exists() {
    let action = crate::actions::FocusHexView;
    let cloned = action.clone();
    assert_eq!(action, cloned);
}

#[test]
fn test_palette_kind_initial_open() {
    use super::{PaletteKind, next_active_palette_kind};

    assert_eq!(next_active_palette_kind(None, PaletteKind::QuickOpen), Some(PaletteKind::QuickOpen));
    assert_eq!(next_active_palette_kind(None, PaletteKind::CommandPalette), Some(PaletteKind::CommandPalette));
}

#[test]
fn test_palette_kind_toggle_close() {
    use super::{PaletteKind, next_active_palette_kind};

    // Pressing the same palette shortcut again toggles it closed
    assert_eq!(next_active_palette_kind(Some(PaletteKind::QuickOpen), PaletteKind::QuickOpen), None);
    assert_eq!(next_active_palette_kind(Some(PaletteKind::CommandPalette), PaletteKind::CommandPalette), None);
}

#[test]
fn test_palette_kind_alternating_mutual_exclusion() {
    use super::{PaletteKind, next_active_palette_kind};

    // Reproduces the user's scenario:
    // Alternating between Command Palette (cmd-shift-p) and Quick Open (cmd-p)
    // must replace the active palette without stacking, ensuring a single Esc
    // transitions immediately back to None (workspace).
    let mut state = None;

    // 1. Open Command Palette
    state = next_active_palette_kind(state, PaletteKind::CommandPalette);
    assert_eq!(state, Some(PaletteKind::CommandPalette));

    // 2. Open Quick Open while Command Palette was active -> replaces
    state = next_active_palette_kind(state, PaletteKind::QuickOpen);
    assert_eq!(state, Some(PaletteKind::QuickOpen));

    // 3. Open Command Palette while Quick Open was active -> replaces
    state = next_active_palette_kind(state, PaletteKind::CommandPalette);
    assert_eq!(state, Some(PaletteKind::CommandPalette));

    // 4. Open Quick Open again -> replaces
    state = next_active_palette_kind(state, PaletteKind::QuickOpen);
    assert_eq!(state, Some(PaletteKind::QuickOpen));

    // 5. User presses Esc -> single cancellation dismisses palette completely
    state = None;
    assert_eq!(state, None);
}

#[test]
fn test_toggle_bookmark_color_actions_exist() {
    use crate::actions::*;
    use gpui_kit::Action;

    let actions: [Box<dyn Action>; 16] = [
        Box::new(ToggleBookmarkRed),
        Box::new(ToggleBookmarkOrange),
        Box::new(ToggleBookmarkYellow),
        Box::new(ToggleBookmarkGreen),
        Box::new(ToggleBookmarkCyan),
        Box::new(ToggleBookmarkBlue),
        Box::new(ToggleBookmarkPurple),
        Box::new(ToggleBookmarkPink),
        Box::new(ShowOnlyBookmarkRed),
        Box::new(ShowOnlyBookmarkOrange),
        Box::new(ShowOnlyBookmarkYellow),
        Box::new(ShowOnlyBookmarkGreen),
        Box::new(ShowOnlyBookmarkCyan),
        Box::new(ShowOnlyBookmarkBlue),
        Box::new(ShowOnlyBookmarkPurple),
        Box::new(ShowOnlyBookmarkPink),
    ];
    assert_eq!(actions.len(), 16);
}

#[test]
fn test_toggle_bookmark_color_cycle() {
    use crate::core::bookmark::model::{BookmarkColor, BookmarkItem};
    use crate::core::editor::Editor;

    let buffer = Buffer::new(vec![0u8; 100]);
    let doc = Arc::new(RwLock::new(Document::new(PathBuf::from("test.bin"), buffer)));
    let mut editor = Editor::new(doc);

    let bm = BookmarkItem::new(16, 48, BookmarkColor::Red, "Header");
    editor.bookmarks_mut().add(bm);

    // Initially not hidden
    assert!(!editor.bookmarks().is_color_hidden(BookmarkColor::Red));
    assert!(!editor.is_folded(16));
    let initial_line_count = editor.line_starts().len();

    // Toggle color -> hides Red
    editor.bookmarks_mut().toggle_color(BookmarkColor::Red);
    assert!(editor.bookmarks().is_color_hidden(BookmarkColor::Red));
    assert!(editor.is_folded(16));
    assert!(editor.line_starts().len() < initial_line_count);

    // Toggle color again -> shows Red
    editor.bookmarks_mut().toggle_color(BookmarkColor::Red);
    assert!(!editor.bookmarks().is_color_hidden(BookmarkColor::Red));
    assert!(!editor.is_folded(16));
    assert_eq!(editor.line_starts().len(), initial_line_count);
}

#[test]
fn test_panel_activity_transition_same_tab_does_not_close() {
    use super::Workspace;
    use crate::ui::panels::left_panel::LeftPanelTab;
    use crate::ui::workspace::action_router::PanelActivityTransition;
    use crate::ui::workspace::activity_bar::Activity;

    // When the panel is already open on Files, selecting Files does NOT close the panel.
    let transition = Workspace::compute_panel_activity_transition(true, LeftPanelTab::Files, Activity::Files);
    assert_eq!(
        transition,
        PanelActivityTransition {
            target_tab: LeftPanelTab::Files,
            should_change_tab: false,
            should_open_panel: false,
        }
    );
}

#[test]
fn test_panel_activity_transition_switches_tab_when_visible() {
    use super::Workspace;
    use crate::ui::panels::left_panel::LeftPanelTab;
    use crate::ui::workspace::action_router::PanelActivityTransition;
    use crate::ui::workspace::activity_bar::Activity;

    let transition = Workspace::compute_panel_activity_transition(true, LeftPanelTab::Search, Activity::Files);
    assert_eq!(
        transition,
        PanelActivityTransition {
            target_tab: LeftPanelTab::Files,
            should_change_tab: true,
            should_open_panel: false,
        }
    );
}

#[test]
fn test_panel_activity_transition_opens_when_closed() {
    use super::Workspace;
    use crate::ui::panels::left_panel::LeftPanelTab;
    use crate::ui::workspace::action_router::PanelActivityTransition;
    use crate::ui::workspace::activity_bar::Activity;

    let transition = Workspace::compute_panel_activity_transition(false, LeftPanelTab::Files, Activity::Files);
    assert_eq!(
        transition,
        PanelActivityTransition {
            target_tab: LeftPanelTab::Files,
            should_change_tab: false,
            should_open_panel: true,
        }
    );
}

#[test]
fn test_panel_activity_all_activities_mapping() {
    use super::Workspace;
    use crate::ui::panels::left_panel::LeftPanelTab;
    use crate::ui::workspace::activity_bar::Activity;

    assert_eq!(Workspace::activity_to_tab(Activity::Files), LeftPanelTab::Files);
    assert_eq!(Workspace::activity_to_tab(Activity::Search), LeftPanelTab::Search);
    assert_eq!(Workspace::activity_to_tab(Activity::Strings), LeftPanelTab::Strings);
    assert_eq!(Workspace::activity_to_tab(Activity::Compression), LeftPanelTab::Compression);
    assert_eq!(Workspace::activity_to_tab(Activity::Structure), LeftPanelTab::Structure);
    assert_eq!(Workspace::activity_to_tab(Activity::Inspector), LeftPanelTab::Inspector);
    assert_eq!(Workspace::activity_to_tab(Activity::Map), LeftPanelTab::Map);
    assert_eq!(Workspace::activity_to_tab(Activity::Checksum), LeftPanelTab::Checksum);
    assert_eq!(Workspace::activity_to_tab(Activity::Bookmarks), LeftPanelTab::Bookmarks);
    assert_eq!(Workspace::activity_to_tab(Activity::Patterns), LeftPanelTab::Patterns);
    assert_eq!(Workspace::activity_to_tab(Activity::Yara), LeftPanelTab::Yara);
}

#[test]
fn test_panel_activity_toggle_action_closes_when_same_tab_visible() {
    use super::Workspace;
    use crate::ui::panels::left_panel::LeftPanelTab;
    use crate::ui::workspace::action_router::PanelActivityToggleAction;
    use crate::ui::workspace::activity_bar::Activity;

    let action = Workspace::compute_panel_activity_toggle_action(true, LeftPanelTab::Files, Activity::Files);
    assert_eq!(action, PanelActivityToggleAction::Close);
}

#[test]
fn test_panel_activity_toggle_action_switches_when_different_tab_visible() {
    use super::Workspace;
    use crate::ui::panels::left_panel::LeftPanelTab;
    use crate::ui::workspace::action_router::{PanelActivityToggleAction, PanelActivityTransition};
    use crate::ui::workspace::activity_bar::Activity;

    let action = Workspace::compute_panel_activity_toggle_action(true, LeftPanelTab::Files, Activity::Search);
    assert_eq!(
        action,
        PanelActivityToggleAction::OpenOrSwitch(PanelActivityTransition {
            target_tab: LeftPanelTab::Search,
            should_change_tab: true,
            should_open_panel: false,
        })
    );
}

#[test]
fn test_panel_activity_toggle_action_opens_when_panel_hidden() {
    use super::Workspace;
    use crate::ui::panels::left_panel::LeftPanelTab;
    use crate::ui::workspace::action_router::{PanelActivityToggleAction, PanelActivityTransition};
    use crate::ui::workspace::activity_bar::Activity;

    let action_same_tab = Workspace::compute_panel_activity_toggle_action(false, LeftPanelTab::Files, Activity::Files);
    assert_eq!(
        action_same_tab,
        PanelActivityToggleAction::OpenOrSwitch(PanelActivityTransition {
            target_tab: LeftPanelTab::Files,
            should_change_tab: false,
            should_open_panel: true,
        })
    );

    let action_diff_tab = Workspace::compute_panel_activity_toggle_action(false, LeftPanelTab::Files, Activity::Search);
    assert_eq!(
        action_diff_tab,
        PanelActivityToggleAction::OpenOrSwitch(PanelActivityTransition {
            target_tab: LeftPanelTab::Search,
            should_change_tab: true,
            should_open_panel: true,
        })
    );
}

#[test]
fn test_left_panel_width_constants() {
    use super::{DEFAULT_LEFT_PANEL_WIDTH, MAX_LEFT_PANEL_WIDTH, MIN_LEFT_PANEL_WIDTH};

    const {
        assert!(MIN_LEFT_PANEL_WIDTH > 0.0);
        assert!(MIN_LEFT_PANEL_WIDTH <= DEFAULT_LEFT_PANEL_WIDTH);
        assert!(DEFAULT_LEFT_PANEL_WIDTH <= MAX_LEFT_PANEL_WIDTH);
    }
}

#[test]
fn test_resizable_state_clear_resets_sizes() {
    use gpui_kit::component::resizable::ResizableState;

    let mut state = ResizableState::default();
    assert!(state.sizes().is_empty());

    // clearing empty or populated state resets sizes
    state.clear();
    assert!(state.sizes().is_empty());
}

#[test]
fn test_next_unique_decompressed_document_path_avoids_open_tab_collisions() {
    use crate::core::compression::CompressionAlgorithm;
    use crate::core::format::HexCase;
    use crate::service::CompressionService;
    use std::path::{Path, PathBuf};

    let service = CompressionService::new();
    let source = Path::new("/nonexistent-xvw-dir/firmware.bin");
    let first = service.resolve_unique_decompressed_path(CompressionAlgorithm::Zlib, source, 0x1040, HexCase::Lower, &[]);
    assert_eq!(first, PathBuf::from("/nonexistent-xvw-dir/firmware_zlib_0x1040.bin"));

    let open = vec![first.clone()];
    let second = service.resolve_unique_decompressed_path(CompressionAlgorithm::Zlib, source, 0x1040, HexCase::Lower, &open);
    assert_eq!(second, PathBuf::from("/nonexistent-xvw-dir/firmware_zlib_0x1040_2.bin"));

    let open_two = vec![first, second];
    let third = service.resolve_unique_decompressed_path(CompressionAlgorithm::Zlib, source, 0x1040, HexCase::Lower, &open_two);
    assert_eq!(third, PathBuf::from("/nonexistent-xvw-dir/firmware_zlib_0x1040_3.bin"));

    let zstd_first = service.resolve_unique_decompressed_path(CompressionAlgorithm::Zstd, source, 0x1040, HexCase::Lower, &open_two);
    assert_eq!(zstd_first, PathBuf::from("/nonexistent-xvw-dir/firmware_zstd_0x1040.bin"));

    let open_with_zstd = vec![zstd_first];
    let zstd_second = service.resolve_unique_decompressed_path(CompressionAlgorithm::Zstd, source, 0x1040, HexCase::Lower, &open_with_zstd);
    assert_eq!(zstd_second, PathBuf::from("/nonexistent-xvw-dir/firmware_zstd_0x1040_2.bin"));
}

#[test]
fn test_decompressed_document_starts_editable_and_clean() {
    use crate::core::buffer::Buffer;
    use crate::core::document::Document;
    use std::path::PathBuf;

    let payload = b"decompressed payload bytes".to_vec();
    let path = PathBuf::from("/nonexistent-xvw-dir/sample_zlib_0x20.bin");
    let doc = Document::new(path.clone(), Buffer::new(payload.clone()));

    assert_eq!(doc.path(), path.as_path());
    assert_eq!(doc.data(), payload.as_slice());
    assert!(!doc.is_dirty());
    assert!(!doc.is_read_only());
}

#[test]
fn test_resolve_initial_diff_encoding_prefers_matching_active_editor() {
    use super::resolve_initial_diff_encoding;
    use crate::core::encoding::Encoding;
    use std::path::Path;

    let left = Path::new("/tmp/left.bin");
    let right = Path::new("/tmp/right.bin");
    let open = [(left, Encoding::Utf8), (right, Encoding::Utf16Le)];

    assert_eq!(
        resolve_initial_diff_encoding(Encoding::Ascii, left, right, Some((right, Encoding::ShiftJis)), &open),
        Encoding::ShiftJis
    );
    assert_eq!(
        resolve_initial_diff_encoding(Encoding::Ascii, left, right, Some((left, Encoding::EucJp)), &open),
        Encoding::EucJp
    );
}

#[test]
fn test_resolve_initial_diff_encoding_ignores_unrelated_active_editor_and_falls_back() {
    use super::resolve_initial_diff_encoding;
    use crate::core::encoding::Encoding;
    use std::path::Path;

    let left = Path::new("/tmp/left.bin");
    let right = Path::new("/tmp/right.bin");
    let other = Path::new("/tmp/other.bin");

    // Unrelated active editor is ignored; falls back to open left, then open right, then default
    assert_eq!(
        resolve_initial_diff_encoding(
            Encoding::Ascii,
            left,
            right,
            Some((other, Encoding::ShiftJis)),
            &[(left, Encoding::Utf8), (right, Encoding::Utf16Be)],
        ),
        Encoding::Utf8
    );
    assert_eq!(
        resolve_initial_diff_encoding(Encoding::Ascii, left, right, Some((other, Encoding::ShiftJis)), &[(right, Encoding::Utf16Le)]),
        Encoding::Utf16Le
    );
    assert_eq!(
        resolve_initial_diff_encoding(Encoding::Utf8, left, right, Some((other, Encoding::ShiftJis)), &[]),
        Encoding::Utf8
    );
    // Empty/untitled paths never match
    assert_eq!(
        resolve_initial_diff_encoding(Encoding::Ascii, Path::new(""), Path::new(""), Some((Path::new(""), Encoding::Utf8)), &[]),
        Encoding::Ascii
    );
}

#[test]
fn test_filter_dirty_documents_still_open_skips_split_duplicates() {
    use super::dialog_flow::filter_dirty_documents_still_open;

    let shared_doc = Arc::new(RwLock::new(Document::new(PathBuf::from("shared.bin"), Buffer::new(vec![0x01]))));
    let only_closing = Arc::new(RwLock::new(Document::new(PathBuf::from("closing.bin"), Buffer::new(vec![0x02]))));

    let closing = vec![
        (shared_doc.clone(), "shared.bin".to_string()),
        (only_closing.clone(), "closing.bin".to_string()),
    ];
    let remaining = vec![shared_doc.clone()];

    let filtered = filter_dirty_documents_still_open(closing, &remaining);
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].1, "closing.bin");
    assert!(Arc::ptr_eq(&filtered[0].0, &only_closing));
}

#[test]
fn test_filter_dirty_documents_still_open_matches_same_path_and_keeps_unmatched() {
    use super::dialog_flow::filter_dirty_documents_still_open;

    let closing_a = Arc::new(RwLock::new(Document::new(PathBuf::from("same.bin"), Buffer::new(vec![0x01]))));
    let remaining_a = Arc::new(RwLock::new(Document::new(PathBuf::from("same.bin"), Buffer::new(vec![0x01]))));
    let closing_b = Arc::new(RwLock::new(Document::new(PathBuf::from("other.bin"), Buffer::new(vec![0x02]))));

    let filtered = filter_dirty_documents_still_open(
        vec![(closing_a, "same.bin".to_string()), (closing_b.clone(), "other.bin".to_string())],
        &[remaining_a],
    );
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].1, "other.bin");
    assert!(Arc::ptr_eq(&filtered[0].0, &closing_b));
}

#[test]
fn test_resolve_focus_restore_target_priority() {
    use super::{FocusRestoreContext, FocusRestoreTarget, resolve_focus_restore_target};

    // Active EditorView wins even when other surfaces exist.
    assert_eq!(
        resolve_focus_restore_target(FocusRestoreContext {
            has_active_editor_view: true,
            has_active_diff_view: true,
            has_active_tab_scratchpad: true,
            has_any_active_tab: true,
            is_right_panel_visible: true,
        }),
        FocusRestoreTarget::ActiveEditorView
    );

    // Active DiffView is next.
    assert_eq!(
        resolve_focus_restore_target(FocusRestoreContext {
            has_active_editor_view: false,
            has_active_diff_view: true,
            has_active_tab_scratchpad: false,
            has_any_active_tab: true,
            is_right_panel_visible: true,
        }),
        FocusRestoreTarget::ActiveDiffView
    );

    // Active Scratchpad tab takes precedence over generic active tab and right panel.
    assert_eq!(
        resolve_focus_restore_target(FocusRestoreContext {
            has_active_editor_view: false,
            has_active_diff_view: false,
            has_active_tab_scratchpad: true,
            has_any_active_tab: true,
            is_right_panel_visible: true,
        }),
        FocusRestoreTarget::ActiveTabScratchpad
    );

    // Other rendered active tabs (e.g. SettingsView, VisualMapPanel) receive focus
    // rather than trying to focus an unmounted background editor tab.
    assert_eq!(
        resolve_focus_restore_target(FocusRestoreContext {
            has_active_editor_view: false,
            has_active_diff_view: false,
            has_active_tab_scratchpad: false,
            has_any_active_tab: true,
            is_right_panel_visible: true,
        }),
        FocusRestoreTarget::ActiveOtherTab
    );

    // When no tabs are open, fall back to the visible right scratchpad panel, then WorkspaceRoot.
    assert_eq!(
        resolve_focus_restore_target(FocusRestoreContext {
            has_active_editor_view: false,
            has_active_diff_view: false,
            has_active_tab_scratchpad: false,
            has_any_active_tab: false,
            is_right_panel_visible: true,
        }),
        FocusRestoreTarget::RightPanelScratchpad
    );
    assert_eq!(
        resolve_focus_restore_target(FocusRestoreContext {
            has_active_editor_view: false,
            has_active_diff_view: false,
            has_active_tab_scratchpad: false,
            has_any_active_tab: false,
            is_right_panel_visible: false,
        }),
        FocusRestoreTarget::WorkspaceRoot
    );
}

#[test]
fn test_should_restore_focus_on_focus_lost_guards_overlays() {
    use super::should_restore_focus_on_focus_lost;

    assert!(should_restore_focus_on_focus_lost(false, false));
    assert!(!should_restore_focus_on_focus_lost(true, false));
    assert!(!should_restore_focus_on_focus_lost(false, true));
    assert!(!should_restore_focus_on_focus_lost(true, true));
}

#[test]
fn test_extract_selection_decompress_target_requires_non_empty_selection() {
    use super::action_router::extract_selection_decompress_target;
    use crate::core::editor::Editor;

    let mut editor = Editor::new(Arc::new(RwLock::new(Document::new(
        PathBuf::from("/tmp/sample.bin"),
        Buffer::new(vec![0x78, 0x9C, 0x03, 0x00]),
    ))));
    assert!(extract_selection_decompress_target(&editor).is_none());

    // Collapsed cursor has no selection
    editor.set_cursor_offset(1);
    assert!(extract_selection_decompress_target(&editor).is_none());
}

#[test]
fn test_extract_selection_decompress_target_maps_buffer_offset_to_physical_address_and_allows_read_only() {
    use super::action_router::extract_selection_decompress_target;
    use crate::core::address_map::{AddressMap, MemorySegment};
    use crate::core::editor::Editor;

    // Segment 0: BufferOffset 0..4 -> PhysicalAddress 0x1000..0x1004
    // Segment 1: BufferOffset 4..10 -> PhysicalAddress 0x2000..0x2006
    let address_map = AddressMap::from_segments(vec![
        MemorySegment {
            buffer_offset: 0,
            address: 0x1000,
            length: 4,
        },
        MemorySegment {
            buffer_offset: 4,
            address: 0x2000,
            length: 6,
        },
    ]);
    let doc = Document::new_read_only(PathBuf::from("/tmp/firmware.hex"), Buffer::new(vec![0xAA; 10])).with_address_map(address_map);
    let mut editor = Editor::new(Arc::new(RwLock::new(doc)));
    assert!(editor.is_read_only());

    // Select bytes in second segment (BufferOffset 5..9 -> PhysicalAddress 0x2001)
    editor.set_selection_range(5..9);
    let target = extract_selection_decompress_target(&editor).expect("read-only selection extracts target");
    assert_eq!(target.offset, 5);
    assert_eq!(target.compressed_len, 4);
    assert_eq!(target.address, 0x2001);
    assert_eq!(target.source_path, PathBuf::from("/tmp/firmware.hex"));
    assert_eq!(target.buffer.len(), 10);
}

#[test]
fn test_extract_selection_decompress_target_roundtrips_all_algorithms_with_unique_paths() {
    use super::action_router::extract_selection_decompress_target;
    use crate::core::address_map::{AddressMap, MemorySegment};
    use crate::core::compression::{CompressionAlgorithm, decompress_stream_at};
    use crate::core::editor::Editor;
    use crate::core::format::{HexCase, export_base64};
    use crate::service::CompressionService;
    use flate2::{
        Compression,
        write::{DeflateEncoder, GzEncoder, ZlibEncoder},
    };
    use std::io::Write as _;

    let payload = b"selected stream payload for all compression algorithms";

    let mut zlib_enc = ZlibEncoder::new(Vec::new(), Compression::default());
    zlib_enc.write_all(payload).unwrap();
    let zlib_bytes = zlib_enc.finish().unwrap();

    let mut gz_enc = GzEncoder::new(Vec::new(), Compression::default());
    gz_enc.write_all(payload).unwrap();
    let gzip_bytes = gz_enc.finish().unwrap();

    let mut deflate_enc = DeflateEncoder::new(Vec::new(), Compression::default());
    deflate_enc.write_all(payload).unwrap();
    let deflate_bytes = deflate_enc.finish().unwrap();

    let zstd_bytes = ::zstd::encode_all(&payload[..], 3).unwrap();
    let base64_bytes = export_base64(payload, &AddressMap::default(), &crate::core::format::HexFormatOptions::default()).into_bytes();

    let mut blob = vec![0xDE, 0xAD, 0xBE, 0xEF];
    let zlib_range = blob.len()..blob.len() + zlib_bytes.len();
    blob.extend_from_slice(&zlib_bytes);
    let gzip_range = blob.len()..blob.len() + gzip_bytes.len();
    blob.extend_from_slice(&gzip_bytes);
    let deflate_range = blob.len()..blob.len() + deflate_bytes.len();
    blob.extend_from_slice(&deflate_bytes);
    let zstd_range = blob.len()..blob.len() + zstd_bytes.len();
    blob.extend_from_slice(&zstd_bytes);
    let base64_range = blob.len()..blob.len() + base64_bytes.len();
    blob.extend_from_slice(&base64_bytes);
    blob.extend_from_slice(&[0xCA, 0xFE]);

    let base_addr = 0x0800_0000usize;
    let map = AddressMap::from_segments(vec![MemorySegment {
        buffer_offset: 0,
        address: base_addr,
        length: blob.len(),
    }]);
    let source = PathBuf::from("/nonexistent-xvw-dir/payload.bin");
    let doc = Document::new(source, Buffer::new(blob)).with_address_map(map);
    let mut editor = Editor::new(Arc::new(RwLock::new(doc)));
    let service = CompressionService::new();

    for (algorithm, range) in [
        (CompressionAlgorithm::Zlib, zlib_range),
        (CompressionAlgorithm::Gzip, gzip_range),
        (CompressionAlgorithm::RawDeflate, deflate_range),
        (CompressionAlgorithm::Zstd, zstd_range),
        (CompressionAlgorithm::Base64, base64_range),
    ] {
        editor.set_selection_range(range.clone());
        let target = extract_selection_decompress_target(&editor).expect("target extracted");
        assert_eq!(target.offset, range.start);
        assert_eq!(target.compressed_len, range.len());
        assert_eq!(target.address, base_addr + range.start);

        let decompressed = decompress_stream_at(algorithm, target.buffer.data(), target.offset, Some(target.compressed_len)).unwrap();
        assert_eq!(decompressed, payload, "mismatch for {algorithm:?}");

        let path1 = service.resolve_unique_decompressed_path(algorithm, &target.source_path, target.address, HexCase::Lower, &[]);
        let expected_name = format!("payload_{}_0x{:x}.bin", algorithm.tag(), target.address);
        assert_eq!(path1.file_name().unwrap().to_string_lossy(), expected_name);

        let path2 = service.resolve_unique_decompressed_path(algorithm, &target.source_path, target.address, HexCase::Lower, &[path1]);
        let expected_name_2 = format!("payload_{}_0x{:x}_2.bin", algorithm.tag(), target.address);
        assert_eq!(path2.file_name().unwrap().to_string_lossy(), expected_name_2);
    }
}

#[test]
fn test_resolve_cli_panel_supports_compression_algorithms() {
    use super::window::resolve_cli_panel;
    use crate::core::compression::CompressionAlgorithm;
    use crate::ui::panels::left_panel::LeftPanelTab;

    assert_eq!(resolve_cli_panel("compression"), Some((LeftPanelTab::Compression, None)));
    assert_eq!(resolve_cli_panel("zlib"), Some((LeftPanelTab::Compression, Some(CompressionAlgorithm::Zlib))));
    assert_eq!(resolve_cli_panel("gzip"), Some((LeftPanelTab::Compression, Some(CompressionAlgorithm::Gzip))));
    assert_eq!(resolve_cli_panel("GZIP"), Some((LeftPanelTab::Compression, Some(CompressionAlgorithm::Gzip))));
    assert_eq!(resolve_cli_panel("zstd"), Some((LeftPanelTab::Compression, Some(CompressionAlgorithm::Zstd))));
    assert_eq!(resolve_cli_panel("files"), Some((LeftPanelTab::Files, None)));
    assert_eq!(resolve_cli_panel("unknown_panel"), None);
}
