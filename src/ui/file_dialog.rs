use crate::settings::{DialogDirectories, DialogDirectoryKind};
use gpui_kit::{App, Window};
use std::future::Future;
use std::path::PathBuf;

fn build_dialog_for_kind(kind: DialogDirectoryKind, title: impl Into<String>, window: &Window, cx: &App) -> rfd::AsyncFileDialog {
    let mut dialog = rfd::AsyncFileDialog::new().set_title(title).set_parent(window);
    if let Some(dir) = DialogDirectories::starting_directory_for(kind, cx) {
        dialog = dialog.set_directory(dir);
    }
    dialog
}

/// Opens a native single-file picker starting in the persisted directory for `kind`.
///
/// The underlying `rfd::AsyncFileDialog::pick_file` call must run synchronously on
/// the UI/main thread (required for macOS `ModalFuture`), so it is started here
/// before returning the awaited path future.
pub fn pick_file_for_kind(kind: DialogDirectoryKind, title: impl Into<String>, window: &Window, cx: &App) -> impl Future<Output = Option<PathBuf>> + 'static {
    let handle_future = build_dialog_for_kind(kind, title, window, cx).pick_file();
    async move { handle_future.await.map(|handle| handle.path().to_path_buf()) }
}

/// Opens a native single-folder picker starting in the persisted directory for `kind`.
///
/// The underlying `rfd::AsyncFileDialog::pick_folder` call must run synchronously on
/// the UI/main thread (required for macOS `ModalFuture`), so it is started here
/// before returning the awaited path future.
pub fn pick_folder_for_kind(kind: DialogDirectoryKind, title: impl Into<String>, window: &Window, cx: &App) -> impl Future<Output = Option<PathBuf>> + 'static {
    let handle_future = build_dialog_for_kind(kind, title, window, cx).pick_folder();
    async move { handle_future.await.map(|handle| handle.path().to_path_buf()) }
}
