use std::path::Path;

use crate::actions::{CommandPalette, NewEmptyFile, NewFile, OpenFile, OpenFileDialog, OpenFolder, QuickOpen, RemoveFileFromHistory};
use crate::core::format::FileFormat;
use crate::core::recent_history::RecentFileEntry;
use crate::ui::icon::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme, Icon, Sizable as _, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ParentElement, SharedString, StatefulInteractiveElement as _,
    Styled, div, px,
};

use super::Workspace;

/// Extracts the display file name from a path, falling back to the full path when no file name exists.
pub(crate) fn recent_entry_file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
}

/// Returns a localized format badge label only for import formats (omitting raw binary).
pub(crate) fn recent_entry_format_label(format: Option<FileFormat>) -> Option<String> {
    format.filter(FileFormat::is_import).map(crate::ui::i18n::labels::file_format_label)
}

fn render_action_card<F>(
    id: &'static str,
    icon: IconName,
    title: impl Into<SharedString>,
    shortcut: &'static str,
    on_trigger: F,
    cx: &Context<Workspace>,
) -> impl IntoElement
where
    F: Fn(&mut gpui_kit::Window, &mut App) + 'static,
{
    let theme = cx.theme();
    let hover_bg = theme.secondary.opacity(0.7);
    let hover_border = theme.primary.opacity(0.45);
    let title: SharedString = title.into();
    div()
        .id(id)
        .flex_1()
        .min_w(px(140.0))
        .px_3()
        .py_2p5()
        .rounded_lg()
        .bg(theme.secondary.opacity(0.35))
        .border_1()
        .border_color(theme.border)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .hover(move |s| s.bg(hover_bg).border_color(hover_border))
        .on_click(move |_, window, cx| {
            on_trigger(window, cx);
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .min_w_0()
                .child(Icon::new(icon).size(px(15.0)).text_color(theme.primary))
                .child(div().text_sm().font_medium().text_color(theme.foreground).truncate().child(title)),
        )
        .child(
            div()
                .px_1p5()
                .py(px(1.0))
                .rounded_sm()
                .bg(theme.background)
                .border_1()
                .border_color(theme.border)
                .text_xs()
                .text_color(theme.muted_foreground)
                .flex_shrink_0()
                .child(shortcut),
        )
}

/// Renders the Welcome screen shown when no editor tabs are open.
pub(crate) fn render_welcome_screen(recent_files: &[RecentFileEntry], cx: &Context<Workspace>) -> AnyElement {
    let theme = cx.theme();
    let is_macos = cfg!(target_os = "macos");

    let (sc_open_file, sc_open_folder, sc_new_file, sc_quick_open, sc_palette) = if is_macos {
        ("⌘O", "⇧⌘O", "⌘N", "⌘P", "⇧⌘P")
    } else {
        ("Ctrl+O", "Ctrl+Shift+O", "Ctrl+N", "Ctrl+P", "Ctrl+Shift+P")
    };

    let quick_actions = div()
        .flex()
        .flex_col()
        .gap_2()
        .w_full()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .w_full()
                .child(render_action_card(
                    "welcome-open-file",
                    IconName::FolderOpen,
                    rust_i18n::t!("welcome.open_file").into_owned(),
                    sc_open_file,
                    |window, cx| window.dispatch_action(Box::new(OpenFileDialog), cx),
                    cx,
                ))
                .child(render_action_card(
                    "welcome-open-folder",
                    IconName::Folder,
                    rust_i18n::t!("welcome.open_folder").into_owned(),
                    sc_open_folder,
                    |window, cx| window.dispatch_action(Box::new(OpenFolder), cx),
                    cx,
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .w_full()
                .child(render_action_card(
                    "welcome-new-file",
                    IconName::Plus,
                    rust_i18n::t!("welcome.new_file").into_owned(),
                    sc_new_file,
                    |window, cx| window.dispatch_action(Box::new(NewFile), cx),
                    cx,
                ))
                .child(render_action_card(
                    "welcome-command-palette",
                    IconName::Sparkles,
                    rust_i18n::t!("welcome.command_palette").into_owned(),
                    sc_palette,
                    |window, cx| window.dispatch_action(Box::new(CommandPalette), cx),
                    cx,
                )),
        );

    let recent_section = (!recent_files.is_empty()).then(|| {
        let hover_bg = theme.secondary.opacity(0.6);
        let remove_tip = rust_i18n::t!("welcome.remove_from_recent").into_owned();
        let rows = recent_files.iter().enumerate().map(|(ix, entry)| {
            let file_name = recent_entry_file_name(&entry.path);
            let full_path = entry.path.to_string_lossy().to_string();
            let open_path = full_path.clone();
            let tooltip_path = full_path.clone();
            let remove_path = full_path;
            let format = entry.format;
            let format_label = recent_entry_format_label(format);
            let row_group: SharedString = format!("welcome-recent-{ix}").into();

            div()
                .id(("welcome-recent-row", ix))
                .group(row_group.clone())
                .flex()
                .justify_between()
                .gap_2()
                .pr_3()
                .cursor_pointer()
                .when(ix > 0, |el| el.border_t_1().border_color(theme.border.opacity(0.6)))
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, window, cx| {
                    window.dispatch_action(Box::new(OpenFile::with_format(open_path.clone(), format)), cx);
                })
                .child(
                    div()
                        .id(("welcome-recent-item", ix))
                        .flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .flex_1()
                        .pl_3()
                        .py_1p5()
                        .tooltip(move |window, cx| Tooltip::new(tooltip_path.clone()).build(window, cx))
                        .child(Icon::new(IconName::Binary).size(px(14.0)).flex_shrink_0().text_color(theme.muted_foreground))
                        .child(div().min_w_0().text_sm().font_medium().text_color(theme.foreground).truncate().child(file_name))
                        .when_some(format_label, |el, label| {
                            el.child(
                                div()
                                    .px_1p5()
                                    .py(px(1.0))
                                    .rounded_sm()
                                    .flex_shrink_0()
                                    .bg(theme.secondary)
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(label),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .py_1p5()
                        .flex_shrink_0()
                        .invisible()
                        .group_hover(row_group, |s| s.visible())
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .child(
                            Button::new(("welcome-recent-remove", ix))
                                .ghost()
                                .xsmall()
                                .icon(IconName::Close)
                                .tooltip(remove_tip.clone())
                                .on_click(move |_, window, cx| {
                                    window.dispatch_action(Box::new(RemoveFileFromHistory { path: remove_path.clone() }), cx);
                                }),
                        ),
                )
        });

        div()
            .flex()
            .flex_col()
            .gap_1p5()
            .w_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_1()
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.muted_foreground)
                            .child(rust_i18n::t!("welcome.recent_files").into_owned()),
                    )
                    .child(
                        div()
                            .id("welcome-quick-open-link")
                            .cursor_pointer()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .hover(|s| s.text_color(theme.primary))
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(QuickOpen), cx);
                            })
                            .child(rust_i18n::t!("welcome.quick_open_hint", shortcut = sc_quick_open).into_owned()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .rounded_lg()
                    .bg(theme.secondary.opacity(0.2))
                    .border_1()
                    .border_color(theme.border)
                    .overflow_hidden()
                    .children(rows),
            )
    });

    div()
        .id("workspace-welcome-screen")
        .size_full()
        .min_w_0()
        .min_h_0()
        .overflow_y_scroll()
        .bg(theme.background)
        .flex()
        .items_center()
        .justify_center()
        .p_6()
        .on_mouse_down(MouseButton::Left, |event: &MouseDownEvent, window, cx| {
            if event.click_count == 2 {
                window.dispatch_action(Box::new(NewEmptyFile), cx);
            }
        })
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_6()
                .w_full()
                .max_w(px(540.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    // Prevent double-clicking cards/rows from creating an unintended empty buffer.
                    cx.stop_propagation();
                })
                .child(div().text_2xl().font_bold().text_color(theme.foreground).child("XVW"))
                .child(quick_actions)
                .children(recent_section)
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(rust_i18n::t!("welcome.drop_hint").into_owned()),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{recent_entry_file_name, recent_entry_format_label};
    use crate::core::format::FileFormat;
    use crate::ui::i18n::labels::file_format_label;
    use std::path::Path;

    #[test]
    fn test_recent_entry_file_name() {
        assert_eq!(recent_entry_file_name(Path::new("/home/alice/firmware/boot.bin")), "boot.bin");
        assert_eq!(recent_entry_file_name(Path::new("dump.hex")), "dump.hex");
        assert_eq!(recent_entry_file_name(Path::new("/")), "/");
    }

    #[test]
    fn test_recent_entry_format_label_omits_binary() {
        assert_eq!(recent_entry_format_label(None), None);
        assert_eq!(recent_entry_format_label(Some(FileFormat::Binary)), None);
        for format in [FileFormat::IntelHex, FileFormat::MotorolaSrec, FileFormat::HexOrMot, FileFormat::Base64] {
            assert_eq!(recent_entry_format_label(Some(format)), Some(file_format_label(format)));
        }
    }
}
