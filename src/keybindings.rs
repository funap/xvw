use gpui_kit::{App, KeyBinding};

#[cfg(target_os = "macos")]
macro_rules! primary_key {
    ($key:literal) => {
        concat!("cmd-", $key)
    };
}
#[cfg(not(target_os = "macos"))]
macro_rules! primary_key {
    ($key:literal) => {
        concat!("ctrl-", $key)
    };
}

#[cfg(target_os = "macos")]
macro_rules! alt_primary_key {
    ($key:literal) => {
        concat!("alt-cmd-", $key)
    };
}
#[cfg(not(target_os = "macos"))]
macro_rules! alt_primary_key {
    ($key:literal) => {
        concat!("alt-ctrl-", $key)
    };
}

/// Registers global keybindings for window, tab, and document actions.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        // File / Folder dialogs
        KeyBinding::new(primary_key!("n"), crate::actions::NewFile, None),
        KeyBinding::new(primary_key!("shift-n"), crate::actions::NewScratchpad, None),
        KeyBinding::new(primary_key!("o"), crate::actions::OpenFileDialog, None),
        KeyBinding::new(primary_key!("shift-o"), crate::actions::OpenFolder, None),
        KeyBinding::new(primary_key!("p"), crate::actions::QuickOpen, None),
        KeyBinding::new(primary_key!("shift-p"), crate::actions::CommandPalette, None),
        // Save
        KeyBinding::new(primary_key!("s"), crate::actions::Save, None),
        KeyBinding::new(primary_key!("shift-s"), crate::actions::SaveAs, None),
        // Panels & Views
        KeyBinding::new(primary_key!("b"), crate::actions::ToggleLeftPanel, None),
        KeyBinding::new(primary_key!("j"), crate::actions::ToggleBottomPanel, None),
        KeyBinding::new(alt_primary_key!("b"), crate::actions::ToggleRightPanel, None),
        KeyBinding::new(primary_key!("shift-f"), crate::actions::ToggleSearchPanel, None),
        // Scratchpad insertion shortcuts
        KeyBinding::new(alt_primary_key!("o"), crate::actions::InsertActiveOffsetOnly, None),
        KeyBinding::new(alt_primary_key!("h"), crate::actions::InsertActiveHexBytes, None),
        KeyBinding::new(alt_primary_key!("t"), crate::actions::InsertActiveText, None),
        // Tab switching
        KeyBinding::new("ctrl-tab", crate::actions::ActivateNextTab, None),
        KeyBinding::new("ctrl-shift-tab", crate::actions::ActivatePreviousTab, None),
        KeyBinding::new(alt_primary_key!("right"), crate::actions::ActivateNextTab, None),
        KeyBinding::new(alt_primary_key!("left"), crate::actions::ActivatePreviousTab, None),
        // Split pane switching
        KeyBinding::new(alt_primary_key!("]"), crate::actions::FocusNextPane, None),
        KeyBinding::new(alt_primary_key!("["), crate::actions::FocusPrevPane, None),
        // Direct Tab Selection (1..9)
        KeyBinding::new(primary_key!("1"), crate::actions::ActivateTab { index: 1 }, None),
        KeyBinding::new(primary_key!("2"), crate::actions::ActivateTab { index: 2 }, None),
        KeyBinding::new(primary_key!("3"), crate::actions::ActivateTab { index: 3 }, None),
        KeyBinding::new(primary_key!("4"), crate::actions::ActivateTab { index: 4 }, None),
        KeyBinding::new(primary_key!("5"), crate::actions::ActivateTab { index: 5 }, None),
        KeyBinding::new(primary_key!("6"), crate::actions::ActivateTab { index: 6 }, None),
        KeyBinding::new(primary_key!("7"), crate::actions::ActivateTab { index: 7 }, None),
        KeyBinding::new(primary_key!("8"), crate::actions::ActivateTab { index: 8 }, None),
        KeyBinding::new(primary_key!("9"), crate::actions::ActivateTab { index: 9 }, None),
        // Close & Quit
        KeyBinding::new(primary_key!("w"), crate::actions::CloseActivePanel, None),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-f4", crate::actions::CloseActivePanel, None),
        KeyBinding::new(primary_key!("q"), crate::actions::Quit, None),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("alt-f4", crate::actions::Quit, None),
        // Settings
        KeyBinding::new(primary_key!(","), crate::actions::OpenSettings, None),
        // Zoom (font size)
        KeyBinding::new(primary_key!("="), crate::actions::ZoomIn, None),
        KeyBinding::new(primary_key!("+"), crate::actions::ZoomIn, None),
        KeyBinding::new(primary_key!("-"), crate::actions::ZoomOut, None),
        KeyBinding::new(primary_key!("0"), crate::actions::ResetZoom, None),
        // Jump history navigation
        #[cfg(target_os = "macos")]
        KeyBinding::new("ctrl--", crate::actions::NavigateBack, None),
        #[cfg(target_os = "macos")]
        KeyBinding::new("ctrl-shift--", crate::actions::NavigateForward, None),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("alt-left", crate::actions::NavigateBack, None),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("alt-right", crate::actions::NavigateForward, None),
        // Unsaved change navigation
        KeyBinding::new("alt-f5", crate::actions::NextUnsavedChange, None),
        KeyBinding::new("shift-alt-f5", crate::actions::PrevUnsavedChange, None),
        // Compare / Diff
        KeyBinding::new(alt_primary_key!("d"), crate::actions::CompareOpenFiles, None),
        // Standard text input shortcuts on non-macOS platforms
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-home", gpui_kit::component::input::MoveToStart, Some("Input")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-end", gpui_kit::component::input::MoveToEnd, Some("Input")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-shift-home", gpui_kit::component::input::SelectToStart, Some("Input")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-shift-end", gpui_kit::component::input::SelectToEnd, Some("Input")),
    ]);
}
